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

struct TempGuard {
    fs: Arc<dyn FileSystem>,
    path: PathBuf,
    committed: bool,
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let fs = self.fs.clone();
            let path = self.path.clone();
            handle.spawn(async move {
                let _ = fs.remove(&path).await;
            });
        }
    }
}

fn temp_path_for(dest: &std::path::Path, suffix: &str) -> PathBuf {
    let file_name = dest
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let temp_name = format!("{file_name}.download-{suffix}");
    match dest.parent() {
        Some(parent) => parent.join(temp_name),
        None => PathBuf::from(temp_name),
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

pub struct Downloader {
    http: Arc<BackendClient>,
    fs: Arc<dyn FileSystem>,
    clock: Arc<dyn Clock>,
    idgen: Arc<dyn IdGen>,
    pool: Arc<DownloadPool>,
}

impl Downloader {
    pub fn new(
        http: Arc<BackendClient>,
        fs: Arc<dyn FileSystem>,
        clock: Arc<dyn Clock>,
        idgen: Arc<dyn IdGen>,
        pool: Arc<DownloadPool>,
    ) -> Self {
        Self { http, fs, clock, idgen, pool }
    }

    pub async fn download(
        &self,
        spec: DownloadSpec,
        priority: DownloadPriority,
        progress: &(dyn Fn(u64) + Send + Sync),
    ) -> Result<DownloadOutcome> {
        self.download_with_token(spec, priority, progress, None).await
    }

    async fn backoff(&self, attempt: u32, retry_after_secs: Option<u64>) {
        let delay = match retry_after_secs {
            Some(secs) => Duration::from_secs(secs.min(30)),
            None => {
                let base = Duration::from_millis(500u64 * (1u64 << (attempt.saturating_sub(1))));
                base + Duration::from_millis(self.idgen.jitter_ms(250))
            }
        };
        self.clock.sleep(delay).await;
    }

    pub async fn download_with_token(
        &self,
        spec: DownloadSpec,
        priority: DownloadPriority,
        progress: &(dyn Fn(u64) + Send + Sync),
        token: Option<CancelToken>,
    ) -> Result<DownloadOutcome> {
        use futures_util::StreamExt as _;

        let _permit = self.pool.acquire(priority).await;
        let cancelled = || token.as_ref().map(|t| t.is_cancelled()).unwrap_or(false);
        if cancelled() {
            return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
        }
        if let Some(parent) = spec.dest_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = self.fs.create_private_dir(parent).await;
            }
        }
        let suffix = self.idgen.random_suffix();
        let temp_path = temp_path_for(&spec.dest_path, &suffix);
        let mut guard = TempGuard {
            fs: self.fs.clone(),
            path: temp_path.clone(),
            committed: false,
        };
        self.fs.create_new_file_nofollow(&temp_path, 0o600).await?;

        let mut have: u64 = 0;
        let mut attempts: u32 = 0;
        let mut resumed = false;
        let mut stream_aborts: u32 = 0;
        let mut blake_hasher = blake3::Hasher::new();
        let mut sha_hasher = Sha1::new();
        let mut sha256_hasher = Sha256::new();
        let mut sha512_hasher = Sha512::new();
        let mut last_err: Option<DomainError> = None;

        while attempts < DOWNLOAD_MAX_ATTEMPTS {
            attempts += 1;
            if cancelled() {
                return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
            }
            let mut headers = vec![("accept".to_string(), "*/*".to_string())];
            if have > 0 {
                headers.push(("range".to_string(), format!("bytes={have}-")));
            }
            let req = HttpRequest {
                method: "GET".to_string(),
                url: spec.url.clone(),
                headers,
                body: None,
            };
            let resp = match self.http.execute(req).await {
                Ok(resp) => resp,
                Err(err) => {
                    let retryable = err.retryable || err.kind == ErrorKind::NetworkTransient;
                    last_err = Some(err.clone());
                    if !retryable || attempts >= DOWNLOAD_MAX_ATTEMPTS {
                        return Err(err);
                    }
                    self.backoff(attempts, None).await;
                    continue;
                }
            };
            let status = resp.status;
            let resp_headers = resp.headers.clone();
            match status {
                206 if have > 0 => {
                    resumed = true;
                }
                200..=299 => {
                    if have > 0 {
                        // Сервер проигнорировал Range: начинаем сначала.
                        self.fs.remove(&temp_path).await?;
                        self.fs.create_new_file_nofollow(&temp_path, 0o600).await?;
                        blake_hasher = blake3::Hasher::new();
                        sha_hasher = Sha1::new();
                        sha256_hasher = Sha256::new();
                        sha512_hasher = Sha512::new();
                        have = 0;
                    }
                }
                404 => {
                    return Err(DomainError::new(
                        ErrorKind::NetworkPermanent,
                        "download.not_found",
                        false,
                    ));
                }
                429 | 408 | 500..=599 => {
                    let err = classify_http_status(status, &resp_headers);
                    let retry_after = resp_headers
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
                        .and_then(|(_, v)| v.trim().parse::<u64>().ok());
                    last_err = Some(err.clone());
                    if attempts >= DOWNLOAD_MAX_ATTEMPTS {
                        return Err(err);
                    }
                    self.backoff(attempts, retry_after).await;
                    continue;
                }
                _ => return Err(classify_http_status(status, &resp_headers)),
            }

            let mut body = resp.body;
            let mut stream_err: Option<DomainError> = None;
            while let Some(item) = body.next().await {
                if cancelled() {
                    return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
                }
                let chunk = match item {
                    Ok(chunk) => chunk,
                    Err(err) => {
                        stream_err = Some(err);
                        break;
                    }
                };
                if have + chunk.len() as u64 > spec.max_bytes {
                    return Err(DomainError::new(
                        ErrorKind::NetworkPermanent,
                        "download.too_large",
                        false,
                    ));
                }
                self.fs.append(&temp_path, &chunk).await?;
                blake_hasher.update(&chunk);
                sha_hasher.update(&chunk);
                sha256_hasher.update(&chunk);
                sha512_hasher.update(&chunk);
                have += chunk.len() as u64;
                progress(have);
                if cancelled() {
                    return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
                }
            }
            if let Some(err) = stream_err {
                stream_aborts += 1;
                last_err = Some(err.clone());
                if stream_aborts > DOWNLOAD_READ_CHUNK_LIMIT_RETRIES
                    || attempts >= DOWNLOAD_MAX_ATTEMPTS
                {
                    return Err(err);
                }
                self.backoff(attempts, None).await;
                continue;
            }

            let blake_hex = blake_hasher.finalize().to_hex().to_string();
            let sha_hex = {
                let digest = sha_hasher.clone().finalize();
                digest.iter().map(|b| format!("{b:02x}")).collect::<String>()
            };
            let sha256_hex = {
                let digest = sha256_hasher.clone().finalize();
                digest.iter().map(|b| format!("{b:02x}")).collect::<String>()
            };
            let sha512_hex = {
                let digest = sha512_hasher.clone().finalize();
                digest.iter().map(|b| format!("{b:02x}")).collect::<String>()
            };
            if !spec.expected.matches(&blake_hex, &sha_hex, &sha256_hex, &sha512_hex) {
                last_err = Some(DomainError::new(
                    ErrorKind::IntegrityMismatch,
                    "download.hash_mismatch",
                    false,
                ));
                // Битый temp не.resume'им: пересоздаём с нуля на ретрае.
                let _ = self.fs.remove(&temp_path).await;
                self.fs.create_new_file_nofollow(&temp_path, 0o600).await?;
                blake_hasher = blake3::Hasher::new();
                sha_hasher = Sha1::new();
                sha256_hasher = Sha256::new();
                sha512_hasher = Sha512::new();
                have = 0;
                resumed = false;
                if attempts >= DOWNLOAD_MAX_ATTEMPTS {
                    return Err(last_err.unwrap());
                }
                self.backoff(attempts, None).await;
                continue;
            }

            self.fs.rename(&temp_path, &spec.dest_path).await?;
            guard.committed = true;
            return Ok(DownloadOutcome {
                bytes_written: have,
                blake3: Some(blake_hex),
                sha1: Some(sha_hex),
                sha256: Some(sha256_hex),
                sha512: Some(sha512_hex),
                resumed,
                attempts,
            });
        }
        Err(last_err.unwrap_or_else(|| {
            DomainError::new(ErrorKind::NetworkTransient, "download.failed", true)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};
    use crate::ports::idgen::DeterministicIdGen;
    use std::net::IpAddr;
    use std::path::PathBuf;

    fn setup(fake: FakeHttpClient, cdn_ip: &str) -> (Downloader, FakeFileSystem) {
        let resolver = FakeDnsResolver::new();
        resolver.add("cdn.example", vec![cdn_ip.parse::<IpAddr>().unwrap()]);
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake),
            AllowlistPolicy {
                allowed_hosts: vec!["cdn.example".to_string()],
                allow_private_dev: false,
            },
            Arc::new(resolver),
        ));
        let fs = FakeFileSystem::new();
        let downloader = Downloader::new(
            backend,
            Arc::new(fs.clone()),
            Arc::new(ManualClock::new(0)),
            Arc::new(DeterministicIdGen::new(9)),
            Arc::new(DownloadPool::new(2)),
        );
        (downloader, fs)
    }

    fn full_content() -> Vec<u8> {
        let mut v = vec![b'A'; 60];
        v.extend(vec![b'B'; 40]);
        v
    }

    fn spec_for(url: &str, content: &[u8], max_bytes: u64) -> DownloadSpec {
        DownloadSpec {
            url: url.to_string(),
            dest_path: PathBuf::from("mods/file.jar"),
            expected: ExpectedHash::Blake3(blake3::hash(content).to_hex().to_string()),
            max_bytes,
        }
    }

    #[tokio::test]
    async fn download_resumes_with_range() {
        let fake = FakeHttpClient::new();
        let first = vec![b'A'; 60];
        let rest = vec![b'B'; 40];
        fake.add_route_sequence_failing(
            "GET",
            "https://cdn.example/file.jar",
            vec![
                (200, vec![], vec![first.clone(), rest.clone()], Some(1)),
                (206, vec![], vec![rest.clone()], None),
            ],
        );
        let (dl, fs) = setup(fake.clone(), "93.184.216.34");
        let content = full_content();
        let outcome = dl
            .download(spec_for("https://cdn.example/file.jar", &content, 1_000_000), DownloadPriority::Sync, &|_| {})
            .await
            .unwrap();
        assert_eq!(outcome.bytes_written, 100);
        assert!(outcome.resumed, "вторая попытка должна продолжить по Range");
        assert_eq!(outcome.attempts, 2);
        assert_eq!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).unwrap(), content);
        let requests = fake.requests();
        assert_eq!(requests.len(), 2);
        assert!(
            requests[1].headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("range") && v == "bytes=60-"),
            "Range-заголовок: {:?}",
            requests[1].headers
        );
        assert!(!fs.has_tmp_keys());
    }

    #[tokio::test]
    async fn range_ignored_by_server_restarts_from_zero() {
        let fake = FakeHttpClient::new();
        let first = vec![b'A'; 60];
        fake.add_route_sequence_failing(
            "GET",
            "https://cdn.example/file.jar",
            vec![
                (200, vec![], vec![first, vec![b'B'; 40]], Some(1)),
                (200, vec![], vec![full_content()], None),
            ],
        );
        let (dl, fs) = setup(fake, "93.184.216.34");
        let content = full_content();
        let outcome = dl
            .download(spec_for("https://cdn.example/file.jar", &content, 1_000_000), DownloadPriority::Sync, &|_| {})
            .await
            .unwrap();
        assert!(!outcome.resumed);
        assert_eq!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).unwrap(), content);
        assert!(!fs.has_tmp_keys());
    }

    #[tokio::test]
    async fn integrity_mismatch_deletes_temp_and_retries() {
        let fake = FakeHttpClient::new();
        fake.add_route_sequence(
            "GET",
            "https://cdn.example/file.jar",
            vec![
                (200, vec![], vec![vec![b'Z'; 100]]),
                (200, vec![], vec![full_content()]),
            ],
        );
        let (dl, fs) = setup(fake, "93.184.216.34");
        let content = full_content();
        let outcome = dl
            .download(spec_for("https://cdn.example/file.jar", &content, 1_000_000), DownloadPriority::Sync, &|_| {})
            .await
            .unwrap();
        assert_eq!(outcome.attempts, 2);
        assert_eq!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).unwrap(), content);
        assert!(!fs.has_tmp_keys(), "temp от битой попытки не должен остаться");
    }

    #[tokio::test]
    async fn too_large_body_aborts_at_limit() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "https://cdn.example/file.jar",
            200,
            vec![],
            vec![vec![b'x'; 30], vec![b'x'; 30]],
        );
        let (dl, fs) = setup(fake, "93.184.216.34");
        let err = dl
            .download(spec_for("https://cdn.example/file.jar", &[b'x'; 60], 50), DownloadPriority::Sync, &|_| {})
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::NetworkPermanent);
        assert_eq!(err.code, "download.too_large");
        assert!(!fs.has_tmp_keys());
        assert!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).is_none());
    }

    #[tokio::test]
    async fn download_blocked_when_host_resolves_private() {
        let fake = FakeHttpClient::new();
        fake.add_route("GET", "https://cdn.example/file.jar", 200, vec![], vec![b"x".to_vec()]);
        let (dl, _fs) = setup(fake.clone(), "10.0.0.5");
        let err = dl
            .download(spec_for("https://cdn.example/file.jar", b"x", 100), DownloadPriority::Sync, &|_| {})
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::NetworkPermanent);
        assert_eq!(err.code, "net.private_address");
        assert!(fake.requests().is_empty(), "запрос на private-хост не должен уйти");
    }

    #[tokio::test]
    async fn cancel_leaves_no_temp_files() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "https://cdn.example/file.jar",
            200,
            vec![],
            vec![vec![b'A'; 30], vec![b'B'; 30], vec![b'C'; 40]],
        );
        let (dl, fs) = setup(fake, "93.184.216.34");
        let token = CancelToken::new();
        let token_in_progress = token.clone();
        let content = full_content();
        let err = dl
            .download_with_token(
                spec_for("https://cdn.example/file.jar", &content, 1_000_000),
                DownloadPriority::Sync,
                &move |_written| token_in_progress.cancel(),
                Some(token),
            )
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Cancelled);
        assert!(!fs.has_tmp_keys(), "после отмены не должно остаться .download-*: {:?}", fs.keys());
        assert!(fs.file_bytes(PathBuf::from("mods/file.jar").as_path()).is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn pool_grants_launch_before_background() {
        let pool = DownloadPool::new(1);
        let first = pool.acquire(DownloadPriority::Sync).await;
        let bg_pool = pool.clone();
        let bg_granted = Arc::new(AtomicBool::new(false));
        let bg_flag = bg_granted.clone();
        let bg_task = tokio::spawn(async move {
            let _permit = bg_pool.acquire(DownloadPriority::Background).await;
            bg_flag.store(true, Ordering::SeqCst);
        });
        let launch_pool = pool.clone();
        let launch_granted = Arc::new(AtomicBool::new(false));
        let launch_flag = launch_granted.clone();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let launch_task = tokio::spawn(async move {
            let _permit = launch_pool.acquire(DownloadPriority::Launch).await;
            launch_flag.store(true, Ordering::SeqCst);
            let _ = release_rx.await; // держим слот, пока тест не отпустит
        });
        // Детерминированно: сначала ждём, что ОБА waiter в очереди
        // (иначе Background мог получить слот единственным в очереди),
        // затем Launch держит слот до release-сигнала.
        for _ in 0..400 {
            if pool.waiters_len() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(pool.waiters_len(), 2, "обе задачи должны стоять в очереди");
        assert!(!bg_granted.load(Ordering::SeqCst));
        assert!(!launch_granted.load(Ordering::SeqCst));
        drop(first);
        for _ in 0..400 {
            if launch_granted.load(Ordering::SeqCst) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(launch_granted.load(Ordering::SeqCst), "Launch должен получить слот раньше Background");
        assert!(!bg_granted.load(Ordering::SeqCst), "Background не должен обогнать Launch");
        let _ = release_tx.send(());
        let _ = launch_task.await;
        let _ = bg_task.await;
        assert!(bg_granted.load(Ordering::SeqCst));
    }
}
