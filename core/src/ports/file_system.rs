//! Порт файловой системы (design §5, инвариант И-2).
//!
//! Реальная реализация: каждая запись служебных файлов — tmp в том же
//! каталоге → запись → `sync_all` файла → rename → fsync каталога.
//! Окна отсутствия файла нет; битый файл чинит вызывающий через `.bak`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;

use crate::error::{DomainError, ErrorKind, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMetadata {
    pub size: u64,
    pub mtime_ms: i64,
    pub is_dir: bool,
    pub is_symlink: bool,
}

#[async_trait]
pub trait FileSystem: Send + Sync {
    async fn read(&self, path: &Path) -> Result<Vec<u8>>;
    async fn write_atomic(&self, path: &Path, bytes: &[u8], mode: u32) -> Result<()>;
    async fn append(&self, path: &Path, bytes: &[u8]) -> Result<()>;
    async fn rename(&self, from: &Path, to: &Path) -> Result<()>;
    async fn remove(&self, path: &Path) -> Result<()>;
    async fn metadata(&self, path: &Path) -> Result<Option<FileMetadata>>;
    async fn exists(&self, path: &Path) -> bool;
    async fn create_private_dir(&self, path: &Path) -> Result<()>;
    async fn create_new_file_nofollow(&self, path: &Path, mode: u32) -> Result<()>;
    /// Имена непосредственных записей каталога (Task 3b: sweep темпов,
    /// скан внешних файлов в mods/). Default — честный unsupported для
    /// адаптеров, которые не умеют перечисление.
    async fn read_dir(&self, path: &Path) -> Result<Vec<String>> {
        let _ = path;
        Err(DomainError::new(ErrorKind::Unspecified, "fs.read_dir_unsupported", false))
    }
}

fn not_found() -> DomainError {
    DomainError::new(ErrorKind::NotFound, "fs.not_found", false)
}

// Windows не даёт открыть каталог как файл (access denied), а отдельного
// fsync каталога там нет: rename журналируется самой NTFS.
#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> Result<()> {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let file = std::fs::File::open(dir).map_err(|e| DomainError::from_io(&e))?;
    file.sync_all().map_err(|e| DomainError::from_io(&e))
}

fn ensure_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| DomainError::from_io(&e))?;
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct RealFileSystem;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

impl RealFileSystem {
    pub fn new() -> Self {
        Self
    }

    fn tmp_path(path: &Path) -> PathBuf {
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_string());
        let name = format!("{file_name}.tmp-{}-{n}", std::process::id());
        match path.parent() {
            Some(parent) => parent.join(name),
            None => PathBuf::from(name),
        }
    }
}

#[async_trait]
impl FileSystem for RealFileSystem {
    async fn read(&self, path: &Path) -> Result<Vec<u8>> {
        std::fs::read(path).map_err(|e| DomainError::from_io(&e))
    }

    async fn write_atomic(&self, path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
        ensure_parent(path)?;
        let tmp = Self::tmp_path(path);
        let result = (|| -> Result<()> {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(mode);
            }
            let mut file = opts.open(&tmp).map_err(|e| DomainError::from_io(&e))?;
            file.write_all(bytes)
                .map_err(|e| DomainError::from_io(&e))?;
            file.sync_all().map_err(|e| DomainError::from_io(&e))?;
            drop(file);
            std::fs::rename(&tmp, path).map_err(|e| DomainError::from_io(&e))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
            return result;
        }
        if let Some(parent) = path.parent() {
            sync_dir(parent)?;
        }
        Ok(())
    }

    async fn append(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        ensure_parent(path)?;
        let mut opts = std::fs::OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(path).map_err(|e| DomainError::from_io(&e))?;
        file.write_all(bytes)
            .map_err(|e| DomainError::from_io(&e))?;
        file.sync_all().map_err(|e| DomainError::from_io(&e))
    }

    async fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        ensure_parent(to)?;
        std::fs::rename(from, to).map_err(|e| DomainError::from_io(&e))
    }

    async fn remove(&self, path: &Path) -> Result<()> {
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_dir() => {
                std::fs::remove_dir(path).map_err(|e| DomainError::from_io(&e))
            }
            Ok(_) => std::fs::remove_file(path).map_err(|e| DomainError::from_io(&e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(not_found()),
            Err(e) => Err(DomainError::from_io(&e)),
        }
    }

    async fn metadata(&self, path: &Path) -> Result<Option<FileMetadata>> {
        match std::fs::symlink_metadata(path) {
            Ok(meta) => {
                let mtime_ms = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                Ok(Some(FileMetadata {
                    size: meta.len(),
                    mtime_ms,
                    is_dir: meta.is_dir(),
                    is_symlink: meta.file_type().is_symlink(),
                }))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(DomainError::from_io(&e)),
        }
    }

    async fn exists(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok()
    }

    async fn create_private_dir(&self, path: &Path) -> Result<()> {
        std::fs::create_dir_all(path).map_err(|e| DomainError::from_io(&e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| DomainError::from_io(&e))?;
        }
        Ok(())
    }

    async fn create_new_file_nofollow(&self, path: &Path, mode: u32) -> Result<()> {
        ensure_parent(path)?;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(mode).custom_flags(libc::O_NOFOLLOW);
        }
        opts.open(path).map_err(|e| DomainError::from_io(&e))?;
        Ok(())
    }

    async fn read_dir(&self, path: &Path) -> Result<Vec<String>> {
        let mut out = Vec::new();
        let entries = std::fs::read_dir(path).map_err(|e| DomainError::from_io(&e))?;
        for entry in entries {
            let entry = entry.map_err(|e| DomainError::from_io(&e))?;
            out.push(entry.file_name().to_string_lossy().into_owned());
        }
        out.sort();
        Ok(out)
    }
}
