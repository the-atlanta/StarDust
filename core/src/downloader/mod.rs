//! Загрузщик файлов сборки: стрим во временный файл в том же каталоге,
//! потоковый хэш (blake3 всегда, sha1 по ожидаемому), resume по Range,
//! ретраи с backoff через Clock. STUB Step 1 — реализация в Step 2.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};

use crate::backend::{classify_http_status, BackendClient};
use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::http::HttpRequest;
use crate::ports::idgen::IdGen;

pub const DOWNLOAD_MAX_ATTEMPTS: u32 = 4;
pub const DOWNLOAD_READ_CHUNK_LIMIT_RETRIES: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpectedHash {
    Blake3(String),
    Sha1(String),
    Sha256(String),
    Sha512(String),
    Blake3AndSha1 { blake3: String, sha1: String },
}

#[derive(Debug, Clone)]
pub struct DownloadSpec {
    pub url: String,
    pub dest_path: PathBuf,
    pub expected: ExpectedHash,
    pub max_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadOutcome {
    pub bytes_written: u64,
    pub blake3: Option<String>,
    pub sha1: Option<String>,
    pub sha256: Option<String>,
    pub sha512: Option<String>,
    pub resumed: bool,
    pub attempts: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadPriority {
    Launch,
    Sync,
    Background,
}

impl DownloadPriority {
    fn rank(&self) -> u8 {
        match self {
            DownloadPriority::Launch => 0,
            DownloadPriority::Sync => 1,
            DownloadPriority::Background => 2,
        }
    }
}

#[derive(Clone)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self { flag: Arc::new(AtomicBool::new(false)) }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// Токен поверх чужого флага (операция реестра/актора).
    pub fn from_flag(flag: Arc<AtomicBool>) -> Self {
        Self { flag }
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

struct PoolWaiter {
    priority: DownloadPriority,
    seq: u64,
    tx: tokio::sync::oneshot::Sender<()>,
}

#[derive(Default)]
struct PoolState {
    limit: usize,
    in_use: usize,
    next_seq: u64,
    waiters: Vec<PoolWaiter>,
}

struct PoolInner {
    state: Mutex<PoolState>,
}

fn pool_try_grant(state: &mut PoolState) {
    while state.in_use < state.limit && !state.waiters.is_empty() {
        // Приоритет Launch > Sync > Background; внутри приоритета — LIFO.
        let best_rank = state
            .waiters
            .iter()
            .map(|w| w.priority.rank())
            .min()
            .unwrap_or(0);
        let Some(pos) = state
            .waiters
            .iter()
            .enumerate()
            .filter(|(_, w)| w.priority.rank() == best_rank)
            .max_by_key(|(_, w)| w.seq)
            .map(|(i, _)| i)
        else {
            break;
        };
        let waiter = state.waiters.remove(pos);
        state.in_use += 1;
        if waiter.tx.send(()).is_err() {
            state.in_use -= 1;
        }
    }
}

#[derive(Clone)]
pub struct DownloadPool {
    inner: Arc<PoolInner>,
}

pub struct DownloadPermit {
    pool: Arc<PoolInner>,
}

impl Drop for DownloadPermit {
    fn drop(&mut self) {
        let mut state = self.pool.state.lock().expect("DownloadPool mutex отравлен");
        state.in_use = state.in_use.saturating_sub(1);
        pool_try_grant(&mut state);
    }
}

impl DownloadPool {
    pub fn new(limit: usize) -> Self {
        Self {
            inner: Arc::new(PoolInner {
                state: Mutex::new(PoolState {
                    limit: limit.max(1),
                    ..Default::default()
                }),
            }),
        }
    }

    pub async fn acquire(&self, priority: DownloadPriority) -> DownloadPermit {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        {
            let mut state = self.inner.state.lock().expect("DownloadPool mutex отравлен");
            if state.waiters.is_empty() && state.in_use < state.limit {
                state.in_use += 1;
                return DownloadPermit { pool: self.inner.clone() };
            }
            let seq = state.next_seq;
            state.next_seq += 1;
            state.waiters.push(PoolWaiter { priority, seq, tx });
        }
        let _ = rx.await;
        DownloadPermit { pool: self.inner.clone() }
    }

    pub fn resize(&self, limit: usize) {
        let mut state = self.inner.state.lock().expect("DownloadPool mutex отравлен");
        state.limit = limit.max(1);
        pool_try_grant(&mut state);
    }

    pub fn limit(&self) -> usize {
        self.inner.state.lock().expect("DownloadPool mutex отравлен").limit
    }

    pub(crate) fn waiters_len(&self) -> usize {
        self.inner.state.lock().expect("DownloadPool mutex отравлен").waiters.len()
    }
}


impl ExpectedHash {
    fn matches(&self, blake3_hex: &str, sha1_hex: &str, sha256_hex: &str, sha512_hex: &str) -> bool {
        match self {
            ExpectedHash::Blake3(expected) => blake3_hex == expected.as_str(),
            ExpectedHash::Sha1(expected) => sha1_hex == expected.as_str(),
            // Пустой ожидаемый sha256 = checksum не запинен в каталоге
            // (до прогона матрицы вендоров): проверка — TLS + --version probe.
            ExpectedHash::Sha256(expected) => {
                expected.is_empty() || sha256_hex == expected.as_str()
            }
            ExpectedHash::Sha512(expected) => {
                expected.is_empty() || sha512_hex == expected.as_str()
            }
            ExpectedHash::Blake3AndSha1 { blake3, sha1 } => {
                blake3_hex == blake3.as_str() && sha1_hex == sha1.as_str()
            }
        }
    }
}

mod download;

pub use download::Downloader;

#[cfg(test)]
mod tests;
