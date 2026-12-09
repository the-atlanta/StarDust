//! Доменные ошибки: зеркало proto `ErrorInfo` (design §6.3).
//!
//! Доменный слой не знает proto; маппинг в `tonic::Status` живёт в
//! `services/error_map.rs`. Текст сырого исключения наружу не уходит:
//! статус несёт только `code`.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    Unspecified,
    InvalidInput,
    Unauthorized,
    Banned,
    NotFound,
    Conflict,
    IntegrityMismatch,
    DiskFull,
    PermissionDenied,
    NetworkTransient,
    NetworkPermanent,
    RateLimited,
    UnsupportedLoader,
    CorruptState,
    Cancelled,
    Busy,
    CoreDegradedSecretStore,
    OfflineStaleCache,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainError {
    pub kind: ErrorKind,
    pub code: &'static str,
    pub phase: String,
    pub retryable: bool,
    pub operation_id: Option<String>,
    pub debug_ref: Option<String>,
}

impl DomainError {
    pub fn new(kind: ErrorKind, code: &'static str, retryable: bool) -> Self {
        Self {
            kind,
            code,
            phase: String::new(),
            retryable,
            operation_id: None,
            debug_ref: None,
        }
    }

    pub fn with_phase(self, phase: &str) -> Self {
        Self {
            phase: phase.to_string(),
            ..self
        }
    }

    pub fn with_operation(self, operation_id: String) -> Self {
        Self {
            operation_id: Some(operation_id),
            ..self
        }
    }

    /// Маппинг `std::io::Error` в доменную ошибку (для портов поверх `std::fs`).
    pub fn from_io(err: &std::io::Error) -> Self {
        // ENOSPC=28, EDQUOT=122, EROFS=30 на macOS/Linux.
        if matches!(err.raw_os_error(), Some(28) | Some(122)) {
            return Self::new(ErrorKind::DiskFull, "fs.disk_full", false);
        }
        if err.raw_os_error() == Some(30) {
            return Self::new(ErrorKind::PermissionDenied, "fs.read_only", false);
        }
        match err.kind() {
            std::io::ErrorKind::NotFound => {
                Self::new(ErrorKind::NotFound, "fs.not_found", false)
            }
            std::io::ErrorKind::PermissionDenied => {
                Self::new(ErrorKind::PermissionDenied, "fs.permission_denied", false)
            }
            std::io::ErrorKind::AlreadyExists => {
                Self::new(ErrorKind::Conflict, "fs.already_exists", false)
            }
            std::io::ErrorKind::StorageFull => {
                Self::new(ErrorKind::DiskFull, "fs.disk_full", false)
            }
            _ => Self::new(ErrorKind::Unspecified, "fs.io_error", false),
        }
    }
}

impl Default for DomainError {
    fn default() -> Self {
        Self::new(ErrorKind::Unspecified, "error.unspecified", false)
    }
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({:?})", self.code, self.kind)
    }
}

impl std::error::Error for DomainError {}

pub type Result<T> = std::result::Result<T, DomainError>;
