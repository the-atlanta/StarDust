//! Выбор секрет-стора по платформе (Task 7):
//! macOS — Keychain, Windows — DPAPI, Linux — Secret Service;
//! любая ошибка инициализации — честный degraded-файл 0600 в data_dir.
//! Factory никогда не возвращает `Unavailable`-стаб без degraded-файла.

use std::sync::Arc;

use crate::error::{DomainError, ErrorKind, Result};
use crate::paths::DataPaths;
use crate::ports::file_system::FileSystem;
use crate::ports::secret::{DegradedFileSecretStore, SecretStore, SecretStoreStrength};

pub fn degraded_store(fs: Arc<dyn FileSystem>, paths: &DataPaths) -> Arc<dyn SecretStore> {
    Arc::new(DegradedFileSecretStore::new(
        fs,
        paths.session_dir().join("secrets.json"),
    ))
}

/// Factory с инъекцией попытки: `None` (платформенная инициализация упала)
/// → degraded-файл. Тестируется без касания реальных Keychain/DPAPI/D-Bus.
pub fn secret_store_with_attempt(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    attempt: Option<Arc<dyn SecretStore>>,
) -> Arc<dyn SecretStore> {
    match attempt {
        Some(store) => store,
        None => degraded_store(fs, paths),
    }
}

#[allow(unused_variables)]
fn platform_attempt(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
) -> Option<Arc<dyn SecretStore>> {
    #[cfg(target_os = "macos")]
    {
        match KeychainSecretStore::new(keychain_service(paths)) {
            Ok(store) => return Some(Arc::new(store)),
            Err(()) => {
                tracing::warn!(
                    "Keychain недоступен при инициализации, использую degraded secret store"
                );
                return None;
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        // DPAPI всегда доступен текущему пользователю Windows; ошибки
        // проявятся на операциях. Файл — secrets.dpapi.json рядом с сессией.
        return Some(Arc::new(crate::auth::secret_store_windows::DpapiSecretStore::new(
            fs.clone(),
            paths.session_dir().join("secrets.dpapi.json"),
        )));
    }
    #[cfg(target_os = "linux")]
    {
        return match crate::auth::secret_store_linux::SecretServiceStore::new() {
            Ok(store) => Some(Arc::new(store)),
            Err(()) => {
                tracing::warn!(
                    "Secret Service недоступен при инициализации, использую degraded secret store"
                );
                None
            }
        };
    }
    #[allow(unreachable_code)]
    None
}

/// Имя сервиса Keychain для data_dir. Только штатный каталог пишет в общий
/// сервис: тестовое/временное ядро не должно перетирать чужую сессию.
pub fn keychain_service(paths: &DataPaths) -> String {
    use sha1::{Digest, Sha1};
    let default = directories::ProjectDirs::from("com", "stardust", "launcher")
        .map(|dirs| dirs.data_dir().to_path_buf());
    if default.as_deref() == Some(paths.root.as_path()) {
        return "com.stardust.launcher".to_string();
    }
    let hash = Sha1::digest(paths.root.to_string_lossy().as_bytes());
    let suffix: String = hash.iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!("com.stardust.launcher.{suffix}")
}

pub fn secret_store_for_platform(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
) -> Arc<dyn SecretStore> {
    let attempt = platform_attempt(fs.clone(), paths);
    secret_store_with_attempt(fs, paths, attempt)
}

// ---------- base64 (для DPAPI-хранилища; без внешней зависимости) ----------

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64_ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(B64_ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64_ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64_ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

pub(crate) fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            b'=' => Some(0),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let padding = chunk.iter().filter(|&&c| c == b'=').count();
        let n = (val(chunk[0])? << 18) | (val(chunk[1])? << 12) | (val(chunk[2])? << 6) | val(chunk[3])?;
        out.push((n >> 16) as u8);
        if padding < 2 {
            out.push((n >> 8) as u8);
        }
        if padding < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(target_os = "macos")]
pub struct KeychainSecretStore {
    service: String,
}

#[cfg(target_os = "macos")]
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

#[cfg(target_os = "macos")]
impl KeychainSecretStore {
    pub fn new(service: String) -> std::result::Result<Self, ()> {
        let store = Self { service };
        // Проба при инициализации: отсутствующий элемент — норма,
        // остальные ошибки Keychain означают недоступность стора.
        match security_framework::passwords::get_generic_password(&store.service, "__probe__") {
            Ok(_) => Ok(store),
            Err(err) if err.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(store),
            Err(_) => Err(()),
        }
    }
}

#[cfg(target_os = "macos")]
#[async_trait::async_trait]
impl SecretStore for KeychainSecretStore {
    fn strength(&self) -> SecretStoreStrength {
        SecretStoreStrength::Strong
    }

    async fn get(&self, key: &str) -> Result<Option<String>> {
        match security_framework::passwords::get_generic_password(&self.service, key) {
            Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| {
                DomainError::new(ErrorKind::CoreDegradedSecretStore, "secret.keychain_read", false)
            }),
            Err(err) if err.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(_) => Err(DomainError::new(
                ErrorKind::CoreDegradedSecretStore,
                "secret.keychain_read",
                false,
            )),
        }
    }

    async fn set(&self, key: &str, value: &str) -> Result<()> {
        use security_framework::passwords::{delete_generic_password, set_generic_password};
        // Элемент, записанный другой сборкой неподписанного ядра, Keychain не
        // даёт обновить: пересоздаём его (старое значение всё равно нечитаемо).
        set_generic_password(&self.service, key, value.as_bytes())
            .or_else(|_| {
                let _ = delete_generic_password(&self.service, key);
                set_generic_password(&self.service, key, value.as_bytes())
            })
            .map_err(|_| {
                DomainError::new(ErrorKind::CoreDegradedSecretStore, "secret.keychain_write", false)
            })
    }

    async fn delete(&self, key: &str) -> Result<()> {
        match security_framework::passwords::delete_generic_password(&self.service, key) {
            Ok(()) => Ok(()),
            Err(err) if err.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            Err(_) => Err(DomainError::new(
                ErrorKind::CoreDegradedSecretStore,
                "secret.keychain_delete",
                false,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fake::{FakeFileSystem, InMemorySecretStore};
    use std::path::PathBuf;

    #[test]
    fn factory_injected_failure_falls_back_to_degraded() {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let paths = DataPaths::new(PathBuf::from("data"));
        let store = secret_store_with_attempt(fs, &paths, None);
        assert_eq!(store.strength(), SecretStoreStrength::DegradedFile);
    }

    #[tokio::test]
    async fn factory_injected_store_is_used_and_roundtrips() {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let paths = DataPaths::new(PathBuf::from("data"));
        let injected: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::default());
        let store = secret_store_with_attempt(fs, &paths, Some(injected));
        assert_eq!(store.strength(), SecretStoreStrength::Strong);
        store.set("k", "v").await.unwrap();
        assert_eq!(store.get("k").await.unwrap(), Some("v".to_string()));
    }

    #[tokio::test]
    async fn degraded_fallback_roundtrips_through_file() {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let paths = DataPaths::new(PathBuf::from("data"));
        let store = secret_store_with_attempt(fs, &paths, None);
        store.set("token", "secret-value").await.unwrap();
        assert_eq!(store.get("token").await.unwrap(), Some("secret-value".to_string()));
        store.delete("token").await.unwrap();
        assert_eq!(store.get("token").await.unwrap(), None);
    }

    #[test]
    fn only_the_default_data_dir_uses_the_shared_keychain_service() {
        let temp = keychain_service(&DataPaths::new(PathBuf::from("/tmp/a")));
        assert_ne!(temp, "com.stardust.launcher");
        assert_ne!(temp, keychain_service(&DataPaths::new(PathBuf::from("/tmp/b"))));
        let default = directories::ProjectDirs::from("com", "stardust", "launcher").unwrap();
        let paths = DataPaths::new(default.data_dir().to_path_buf());
        assert_eq!(keychain_service(&paths), "com.stardust.launcher");
    }

    #[test]
    fn base64_roundtrip() {
        for data in [&b""[..], &b"f"[..], &b"fo"[..], &b"foo"[..], &b"hello world"[..], &[0u8, 255, 128][..]] {
            let encoded = b64_encode(data);
            assert_eq!(b64_decode(&encoded).unwrap(), data);
        }
        assert_eq!(b64_encode(b"foo"), "Zm9v");
        assert_eq!(b64_decode("!!!not-base64!!!"), None);
    }
}
