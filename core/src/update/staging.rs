//! Приватный staging: каталог 0700 со случайным суффиксом, файлы только
//! через `create_new_file_nofollow`, проверка хэша по файлу внутри каталога.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::file_system::FileSystem;
use crate::ports::idgen::IdGen;

pub struct SecureStagingDir {
    pub path: PathBuf,
}

impl SecureStagingDir {
    pub async fn create(fs: Arc<dyn FileSystem>, parent: &Path, idgen: &Arc<dyn IdGen>) -> Result<Self> {
        let path = parent.join(format!("staging-{}", idgen.random_suffix()));
        fs.create_private_dir(&path).await?;
        Ok(Self { path })
    }

    pub async fn create_file(&self, fs: &Arc<dyn FileSystem>, name: &str, mode: u32) -> Result<PathBuf> {
        if name.is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name.contains("\0")
            || name == ".."
            || name == "."
        {
            return Err(DomainError::new(ErrorKind::InvalidInput, "staging.bad_name", false));
        }
        let path = self.path.join(name);
        // O_EXCL|O_NOFOLLOW: существующий файл или симлинк — отказ, не следовать.
        fs.create_new_file_nofollow(&path, mode).await?;
        Ok(path)
    }

    pub async fn verify_opened(
        &self,
        fs: &Arc<dyn FileSystem>,
        path: &Path,
        expected_sha256: &str,
    ) -> Result<()> {
        if !path.starts_with(&self.path) {
            return Err(DomainError::new(ErrorKind::InvalidInput, "staging.outside_dir", false));
        }
        let meta = fs.metadata(path).await?.ok_or_else(|| {
            DomainError::new(ErrorKind::NotFound, "staging.missing", false)
        })?;
        if meta.is_symlink {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "staging.symlink_refused",
                false,
            ));
        }
        let bytes = fs.read(path).await?;
        let actual: String = {
            use sha2::{Digest as _, Sha256};
            Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        };
        if expected_sha256.is_empty() || actual != expected_sha256 {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "update.sha256_mismatch",
                false,
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fake::FakeFileSystem;
    use crate::ports::file_system::RealFileSystem;
    use crate::ports::idgen::DeterministicIdGen;
    use std::sync::Arc;

    #[tokio::test]
    async fn staging_dir_mode_is_0700() {
        let fs = Arc::new(FakeFileSystem::new());
        let idgen: Arc<dyn IdGen> = Arc::new(DeterministicIdGen::new(1));
        let staging = SecureStagingDir::create(fs.clone(), Path::new("updates"), &idgen).await.unwrap();
        assert!(staging.path.to_string_lossy().contains("staging-"));
        assert_eq!(fs.dir_mode(&staging.path), Some(0o700));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn staging_symlink_is_not_followed() {
        let dir = std::env::temp_dir().join(format!("stardust-staging-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.txt");
        std::fs::write(&victim, b"victim-content").unwrap();
        let staging_path = dir.join("staging-fixed");
        std::fs::create_dir_all(&staging_path).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            let fs_real: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
            let idgen: Arc<dyn IdGen> = Arc::new(DeterministicIdGen::new(5));
            let created = SecureStagingDir::create(fs_real, &dir, &idgen).await.unwrap();
            let mode = std::fs::metadata(&created.path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "staging-каталог обязан быть 0700");
        }
        std::os::unix::fs::symlink(&victim, staging_path.join("evil")).unwrap();

        let fs: Arc<dyn FileSystem> = Arc::new(RealFileSystem::new());
        let staging = SecureStagingDir { path: staging_path.clone() };
        let result = staging.create_file(&fs, "evil", 0o600).await;
        assert!(result.is_err(), "create_file по симлинку обязан падать");
        assert_eq!(std::fs::read(&victim).unwrap(), b"victim-content", "victim не перезаписан");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn verify_detects_tamper_after_download() {
        let fs = Arc::new(FakeFileSystem::new());
        let idgen: Arc<dyn IdGen> = Arc::new(DeterministicIdGen::new(2));
        let staging = SecureStagingDir::create(fs.clone(), Path::new("updates"), &idgen).await.unwrap();
        let fs_dyn: Arc<dyn FileSystem> = fs.clone();
        let file = staging.create_file(&fs_dyn, "core.bin", 0o600).await.unwrap();
        fs.write_atomic(&file, b"downloaded-bytes", 0o600).await.unwrap();
        let expected: String = {
            use sha2::{Digest as _, Sha256};
            Sha256::digest(b"downloaded-bytes").iter().map(|b| format!("{b:02x}")).collect()
        };
        staging.verify_opened(&fs_dyn, &file, &expected).await.unwrap();
        fs.write_atomic(&file, b"tampered-bytes!!", 0o600).await.unwrap();
        let err = staging.verify_opened(&fs_dyn, &file, &expected).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
        assert_eq!(err.code, "update.sha256_mismatch");
    }
}
