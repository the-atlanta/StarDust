//! Лог-хаб ядра (design §10): ring-buffer в памяти + JSON-строки в файл,
//! единый поток источников core/game/installer, редакция секретов на входе.
//!
//! Файловый sink: append через порт `FileSystem`, ротация `core.log.1`
//! при `LOG_FILE_MAX_BYTES`. Если файл недоступен (read-only data_dir) —
//! fallback: записи остаются в памяти, а в ring пишется диагностическая
//! запись «log fallback: …» (никогда не молчаливый stdout-only режим).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;

pub const LOG_RING_CAPACITY: usize = 5000;
pub const LOG_FILE_MAX_BYTES: u64 = 10 * 1024 * 1024;
const MAX_QUERY_BYTES: usize = 512;
const CHANNEL_CAPACITY: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevelDomain {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogSourceDomain {
    Core,
    Game,
    Installer,
    Launcher,
    Protocol,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRecordInput {
    pub level: LogLevelDomain,
    pub source: LogSourceDomain,
    pub target: String,
    pub message: String,
    pub operation_id: Option<String>,
    pub instance_key: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogRecord {
    pub seq: u64,
    pub timestamp_ms: i64,
    pub level: LogLevelDomain,
    pub source: LogSourceDomain,
    pub target: String,
    pub message: String,
    pub operation_id: Option<String>,
    pub instance_key: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogFilter {
    pub min_level: Option<LogLevelDomain>,
    pub source: Option<LogSourceDomain>,
    pub query: Option<String>,
    pub regex: bool,
}

#[derive(Debug, Clone)]
pub struct CompiledFilter {
    min_level: Option<LogLevelDomain>,
    source: Option<LogSourceDomain>,
    text_query_lower: Option<String>,
    regex: Option<regex::Regex>,
}

fn invalid_filter() -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, "logs.invalid_filter", false)
}

impl LogFilter {
    /// Валидирует длину запроса (≤512 байт) и компилирует regex
    /// (подмножество PCRE2 синтаксиса, дефолтные лимиты крейта `regex`)
    /// до подписки. Ошибка — `InvalidInput/logs.invalid_filter`,
    /// никогда не пустой результат/поток.
    pub fn compile(&self) -> Result<CompiledFilter> {
        if let Some(query) = &self.query {
            if query.len() > MAX_QUERY_BYTES {
                return Err(invalid_filter());
            }
        }
        let (text_query_lower, compiled_regex) = match &self.query {
            Some(query) if self.regex => {
                let re = regex::Regex::new(query).map_err(|_| invalid_filter())?;
                (None, Some(re))
            }
            Some(query) => (Some(query.to_lowercase()), None),
            None => (None, None),
        };
        Ok(CompiledFilter {
            min_level: self.min_level,
            source: self.source,
            text_query_lower,
            regex: compiled_regex,
        })
    }
}

impl CompiledFilter {
    pub fn matches(&self, record: &LogRecord) -> bool {
        if let Some(min_level) = self.min_level {
            if record.level < min_level {
                return false;
            }
        }
        if let Some(source) = self.source {
            if record.source != source {
                return false;
            }
        }
        if self.text_query_lower.is_some() || self.regex.is_some() {
            let haystack = format!("{}: {}", record.target, record.message);
            if let Some(re) = &self.regex {
                if !re.is_match(&haystack) {
                    return false;
                }
            } else if let Some(query) = &self.text_query_lower {
                if !haystack.to_lowercase().contains(query.as_str()) {
                    return false;
                }
            }
        }
        true
    }
}

// ---------- Редакция секретов ----------


mod hub;
mod text;

use self::hub::rotated_path;
use self::text::{find_ascii_ci, is_value_terminator};
pub mod trace_layer;

pub use hub::LogHub;
pub use text::redact;
pub use trace_layer::{set_global_hub, HubForwardLayer};

#[cfg(test)]
mod tests;
