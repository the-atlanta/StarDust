//! Linux: Secret Service (D-Bus `org.freedesktop.Secret.Service`,
//! атрибуты `{application: "com.stardust.launcher", key: <ключ>}`).
//! Компилируется только под Linux (CI platforms-e2e); на macOS-хосте
//! собирается только degraded-путь factory.

use std::collections::HashMap;
use secret_service::{Encryption, SecretService};

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::secret::{SecretStore, SecretStoreStrength};

const APPLICATION: &str = "com.stardust.launcher";

fn attributes(key: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    attrs.insert("application".to_string(), APPLICATION.to_string());
    attrs.insert("key".to_string(), key.to_string());
    attrs
}

fn degraded(code: &'static str) -> DomainError {
    DomainError::new(ErrorKind::CoreDegradedSecretStore, code, false)
}

async fn connect() -> Result<SecretService> {
    #[allow(unused_mut)]
    let mut encryption = Encryption::Plain;
    secret_service::SecretService::connect(encryption)
        .await
        .map_err(|_| degraded("secret.service_unavailable"))
}

pub struct SecretServiceStore;

impl SecretServiceStore {
    /// Проба инициализации в отдельном потоке со своим runtime:
    /// factory синхронна и может вызываться из async-контекста.
    pub fn new() -> std::result::Result<Self, ()> {
        let probe = std::thread::spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| ())?;
            runtime
                .block_on(async {
                    let service = connect().await?;
                    service
                        .get_default_collection()
                        .await
                        .map_err(|_| degraded("secret.service_unavailable"))?;
                    Ok::<(), DomainError>(())
                })
                .map_err(|_| ())
        });
        match probe.join() {
            Ok(Ok(())) => Ok(Self),
            _ => Err(()),
        }
    }
}

#[async_trait::async_trait]
impl SecretStore for SecretServiceStore {
    fn strength(&self) -> SecretStoreStrength {
        SecretStoreStrength::Strong
    }

    async fn get(&self, key: &str) -> Result<Option<String>> {
        let attrs = attributes(key);
        let found = async {
            let service = connect().await?;
            let collection = service
                .get_default_collection()
                .await
                .map_err(|_| degraded("secret.service_read"))?;
            let result = collection
                .search_items(attrs)
                .await
                .map_err(|_| degraded("secret.service_read"))?;
            match result.unlocked.first() {
                Some(item) => {
                    let secret = item
                        .get_secret()
                        .await
                        .map_err(|_| degraded("secret.service_read"))?;
                    Ok(Some(
                        String::from_utf8_lossy(&secret).into_owned(),
                    ))
                }
                None => Ok(None),
            }
        }
        .await;
        found
    }

    async fn set(&self, key: &str, value: &str) -> Result<()> {
        let attrs = attributes(key);
        let value = value.to_string();
        let key_label = key.to_string();
        async move {
            let service = connect().await?;
            let collection = service
                .get_default_collection()
                .await
                .map_err(|_| degraded("secret.service_write"))?;
            collection
                .create_item(key_label, attrs, value.as_bytes(), true)
                .await
                .map_err(|_| degraded("secret.service_write"))?;
            Ok(())
        }
        .spawn_blocking_via_current()
        .await
    }

    async fn delete(&self, key: &str) -> Result<()> {
        let attrs = attributes(key);
        async move {
            let service = connect().await?;
            let collection = service
                .get_default_collection()
                .await
                .map_err(|_| degraded("secret.service_delete"))?;
            let result = collection
                .search_items(attrs)
                .await
                .map_err(|_| degraded("secret.service_delete"))?;
            if let Some(item) = result.unlocked.first() {
                item.delete()
                    .await
                    .map_err(|_| degraded("secret.service_delete"))?;
            }
            Ok(())
        }
        .spawn_blocking_via_current()
        .await
    }
}

