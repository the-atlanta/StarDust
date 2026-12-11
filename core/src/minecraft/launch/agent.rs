//! authlib-injector StarDust: без него игра идёт с нашим токеном на серверы
//! Mojang и сервер сборки отвергает вход. Jar исполняется как `-javaagent`,
//! поэтому принимается только с совпадающим sha256 из метаданных.

use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;

use crate::backend::{classify_http_status, BackendClient};
use crate::downloader::{DownloadPriority, DownloadSpec, Downloader, ExpectedHash};
use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::file_system::FileSystem;

const MAX_META_BYTES: u64 = 64 * 1024;
const MAX_JAR_BYTES: u64 = 16 * 1024 * 1024;

pub struct YggAgent {
    pub backend: Arc<BackendClient>,
    pub downloader: Arc<Downloader>,
    pub fs: Arc<dyn FileSystem>,
    pub server_url: String,
    pub auth_url: String,
    pub dir: PathBuf,
}

fn unavailable() -> DomainError {
    DomainError::new(ErrorKind::Unspecified, "launch.agent_unavailable", true)
}

impl YggAgent {
    async fn get(&self, url: String) -> Result<Vec<u8>> {
        let resp = self
            .backend
            .execute(crate::ports::http::HttpRequest {
                method: "GET".to_string(),
                url,
                headers: vec![],
                body: None,
            })
            .await?;
        let (status, headers) = (resp.status, resp.headers.clone());
        let bytes = crate::ports::http::collect_limited(resp, MAX_META_BYTES).await?;
        if !(200..300).contains(&status) {
            return Err(classify_http_status(status, &headers));
        }
        Ok(bytes)
    }

    /// Скачивает (при необходимости) инжектор и возвращает JVM-аргументы.
    pub async fn jvm_args(&self) -> Result<Vec<String>> {
        let server = self.server_url.trim_end_matches('/');
        let auth = self.auth_url.trim_end_matches('/');
        let latest: serde_json::Value = serde_json::from_slice(
            &self.get(format!("{server}/authlib-injector/latest.json")).await?,
        )
        .map_err(|_| unavailable())?;
        let sha256 = latest
            .get("sha256")
            .and_then(|v| v.as_str())
            .map(str::to_ascii_lowercase)
            .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(unavailable)?;
        // Имя по хешу: новый релиз — новый файл, проверенный при скачивании.
        let jar = self.dir.join(format!("authlib-injector-{}.jar", &sha256[..16]));
        if !self.fs.exists(&jar).await {
            let _ = self.fs.create_private_dir(&self.dir).await;
            self.downloader
                .download(
                    DownloadSpec {
                        url: format!("{server}/authlib-injector.jar?sha256={sha256}"),
                        dest_path: jar.clone(),
                        expected: ExpectedHash::Sha256(sha256),
                        max_bytes: MAX_JAR_BYTES,
                    },
                    DownloadPriority::Launch,
                    &|_| {},
                )
                .await?;
        }
        let meta = self.get(format!("{auth}/")).await?;
        let profile_keys = serde_json::from_slice::<serde_json::Value>(&meta)
            .map_err(|_| unavailable())?["meta"]["feature.enable_profile_key"]
            .as_bool()
            .unwrap_or(false);
        Ok(vec![
            format!("-javaagent:{}={auth}", jar.display()),
            format!(
                "-Dauthlibinjector.yggdrasil.prefetched={}",
                base64::engine::general_purpose::STANDARD.encode(&meta)
            ),
            format!(
                "-Dauthlibinjector.profileKey={}",
                if profile_keys { "enabled" } else { "disabled" }
            ),
        ])
    }
}
