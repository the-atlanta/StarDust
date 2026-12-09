//! Windows: DPAPI (`CryptProtectData` текущего пользователя), результат —
//! base64 в JSON-файле через `write_atomic` 0600. FFI объявлен вручную
//! (без `windows`-крейта): три экспортируемые функции kernel32/advapi32.
//! Компилируется только под Windows; на хосте macOS не собирается (CI).

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;

use crate::auth::secret_store::{b64_decode, b64_encode};
use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::file_system::FileSystem;
use crate::ports::secret::{SecretStore, SecretStoreStrength};

#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[link(name = "advapi32")]
extern "system" {
    fn CryptProtectData(
        data_in: *const DataBlob,
        data_descr: *const u16,
        optional_entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt_struct: *mut c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        data_in: *const DataBlob,
        data_descr: *mut *mut u16,
        optional_entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt_struct: *mut c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
}

fn protect(data: &[u8]) -> Option<Vec<u8>> {
    let input = DataBlob {
        cb_data: data.len() as u32,
        pb_data: data.as_ptr() as *mut u8,
    };
    let mut out = DataBlob { cb_data: 0, pb_data: std::ptr::null_mut() };
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
            &mut out,
        )
    };
    if ok == 0 || out.pb_data.is_null() {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.pb_data, out.cb_data as usize) }.to_vec();
    unsafe {
        LocalFree(out.pb_data as *mut c_void);
    }
    Some(bytes)
}

fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    let input = DataBlob {
        cb_data: data.len() as u32,
        pb_data: data.as_ptr() as *mut u8,
    };
    let mut out = DataBlob { cb_data: 0, pb_data: std::ptr::null_mut() };
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
            &mut out,
        )
    };
    if ok == 0 || out.pb_data.is_null() {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.pb_data, out.cb_data as usize) }.to_vec();
    unsafe {
        LocalFree(out.pb_data as *mut c_void);
    }
    Some(bytes)
}

pub struct DpapiSecretStore {
    fs: Arc<dyn FileSystem>,
    path: PathBuf,
    lock: tokio::sync::Mutex<()>,
}

impl DpapiSecretStore {
    pub fn new(fs: Arc<dyn FileSystem>, path: PathBuf) -> Self {
        Self { fs, path, lock: tokio::sync::Mutex::new(()) }
    }

    async fn load_map(&self) -> Result<HashMap<String, String>> {
        match self.fs.read(&self.path).await {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
                DomainError::new(ErrorKind::CorruptState, "secret.dpapi_corrupt", false)
            }),
            Err(err) if err.kind == ErrorKind::NotFound => Ok(HashMap::new()),
            Err(err) => Err(err),
        }
    }

    async fn save_map(&self, map: &HashMap<String, String>) -> Result<()> {
        let bytes = serde_json::to_vec(map).expect("dpapi map сериализуется");
        self.fs.write_atomic(&self.path, &bytes, 0o600).await
    }
}

#[async_trait::async_trait]
impl SecretStore for DpapiSecretStore {
    fn strength(&self) -> SecretStoreStrength {
        SecretStoreStrength::Strong
    }

    async fn get(&self, key: &str) -> Result<Option<String>> {
        let _guard = self.lock.lock().await;
        let map = self.load_map().await?;
        let Some(encoded) = map.get(key) else {
            return Ok(None);
        };
        let encrypted = b64_decode(encoded).ok_or_else(|| {
            DomainError::new(ErrorKind::CoreDegradedSecretStore, "secret.dpapi_read", false)
        })?;
        let plain = unprotect(&encrypted).ok_or_else(|| {
            DomainError::new(ErrorKind::CoreDegradedSecretStore, "secret.dpapi_read", false)
        })?;
        String::from_utf8(plain).map(Some).map_err(|_| {
            DomainError::new(ErrorKind::CoreDegradedSecretStore, "secret.dpapi_read", false)
        })
    }

    async fn set(&self, key: &str, value: &str) -> Result<()> {
        let _guard = self.lock.lock().await;
        let encrypted = protect(value.as_bytes()).ok_or_else(|| {
            DomainError::new(ErrorKind::CoreDegradedSecretStore, "secret.dpapi_write", false)
        })?;
        let mut map = self.load_map().await?;
        map.insert(key.to_string(), b64_encode(&encrypted));
        self.save_map(&map).await
    }

    async fn delete(&self, key: &str) -> Result<()> {
        let _guard = self.lock.lock().await;
        let mut map = self.load_map().await?;
        map.remove(key);
        self.save_map(&map).await
    }
}
