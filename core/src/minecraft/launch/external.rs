//! Сторонние файлы при запуске: поведение оригинального лаунчера.
//!
//! Перед запуском JVM: совпавшие с block rules сервера моды и паки убираются;
//! при персональном режиме очистки (`/api/external-policy`) убираются все
//! сторонние моды и паки. После spawn оставшиеся уходят в
//! `/api/report-external-mods`. Отличие от оригинала: файлы не удаляются,
//! а переносятся в `<инстанс>/removed-mods/`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::{Digest as _, Sha256};

use super::external_scan::{jar_files, mod_meta, pack_files, Found};
use crate::backend::BackendClient;
use crate::error::Result;
use crate::modpack::manifest::{FileSide, Manifest, ManifestTokenSource};
use crate::ports::file_system::FileSystem;
use crate::ports::http::{collect_limited, HttpRequest, HttpResponse};

pub struct ExternalMods {
    pub backend: Arc<BackendClient>,
    pub auth_url: String,
    pub token: Arc<dyn ManifestTokenSource>,
    pub fs: Arc<dyn FileSystem>,
    pub data_dir: PathBuf,
}

/// Имена файлов сборки в `mods/` (нижний регистр).
fn managed_names(manifest: &Manifest) -> HashSet<String> {
    manifest
        .files
        .iter()
        .filter(|f| f.side != FileSide::Server && f.path.starts_with("mods/"))
        .filter_map(|f| Path::new(&f.path).file_name())
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .collect()
}

impl ExternalMods {
    /// Убирает запрещённое до запуска игры.
    pub async fn enforce(&self, instance: &Path, manifest: &Manifest) -> Result<()> {
        let managed = managed_names(manifest);
        let purge = self.purge_requested().await;
        for (name, path) in jar_files(&*self.fs, instance).await {
            let base = name.strip_suffix(".dis").unwrap_or(&name);
            if managed.contains(&base.to_ascii_lowercase()) {
                continue;
            }
            // Block rules, как в оригинале, смотрят только на включённые jar.
            let blocked = !name.ends_with(".dis")
                && !manifest.block_rules.is_empty()
                && self.is_blocked(manifest, &name, &path).await?;
            if blocked || purge {
                self.set_aside(instance, "mods", &name, &path).await?;
            }
        }
        // Паки блокируются только по sha256: по имени опасно.
        for (dir, _, name, path) in pack_files(&*self.fs, instance, &self.data_dir).await {
            let sha = hex_sha256(&self.fs.read(&path).await?);
            let blocked = manifest.block_rules.iter().any(|r| r.sha256.as_deref() == Some(&sha));
            if blocked || purge {
                self.set_aside(instance, dir, &name, &path).await?;
            }
        }
        Ok(())
    }

    async fn is_blocked(&self, manifest: &Manifest, name: &str, path: &Path) -> Result<bool> {
        let bytes = self.fs.read(path).await?;
        let sha = hex_sha256(&bytes);
        let meta = mod_meta(&bytes);
        let names = [Some(name), meta.mod_id.as_deref(), meta.name.as_deref()];
        Ok(manifest
            .block_rules
            .iter()
            .any(|rule| names.iter().flatten().any(|n| rule.matches(n, &sha))))
    }

    async fn set_aside(&self, instance: &Path, dir: &str, name: &str, path: &Path) -> Result<()> {
        let target = instance.join("removed-mods").join(dir);
        self.fs.create_private_dir(&target).await?;
        self.fs.rename(path, &target.join(name)).await?;
        tracing::warn!("сторонний файл убран в removed-mods: {dir}/{name}");
        Ok(())
    }

    async fn authorized(&self, method: &str, route: &str, body: Option<Vec<u8>>) -> Option<HttpResponse> {
        let token = self.token.launcher_token().await.ok().flatten()?;
        let mut headers = vec![("authorization".to_string(), format!("Bearer {token}"))];
        if body.is_some() {
            headers.push(("content-type".to_string(), "application/json".to_string()));
        }
        let body = body.map(|bytes| {
            let chunk = bytes::Bytes::from(bytes);
            Box::pin(futures_util::stream::once(async move { Ok(chunk) })) as _
        });
        let url = format!("{}{route}", self.auth_url.trim_end_matches('/'));
        let request = HttpRequest { method: method.to_string(), url, headers, body };
        self.backend.execute(request).await.ok().filter(|r| (200..300).contains(&r.status))
    }

    /// Персональный режим очистки; без связи действует последний ответ.
    async fn purge_requested(&self) -> bool {
        let cache = self.data_dir.join("cached-external-policy.json");
        let parse = |bytes: &[u8]| {
            serde_json::from_slice::<serde_json::Value>(bytes)
                .ok()
                .and_then(|v| v.get("purgeExternal")?.as_bool())
        };
        if let Some(response) = self.authorized("GET", "/api/external-policy", None).await {
            if let Some(purge) = collect_limited(response, 64 * 1024).await.ok().and_then(|b| parse(&b)) {
                let body = serde_json::json!({ "purgeExternal": purge }).to_string();
                let _ = self.fs.write_atomic(&cache, body.as_bytes(), 0o600).await;
                return purge;
            }
        }
        self.fs.read(&cache).await.ok().and_then(|b| parse(&b)).unwrap_or(false)
    }

    /// Отчёт о сторонних файлах (имя, метаданные, sha256, образец).
    pub async fn report(&self, instance: &Path, manifest: &Manifest) {
        let managed = managed_names(manifest);
        let mut budget = SAMPLE_MAX_TOTAL_BYTES;
        let mut mods = Vec::new();
        for (name, path) in jar_files(&*self.fs, instance).await {
            if name.ends_with(".dis") || managed.contains(&name.to_ascii_lowercase()) {
                continue;
            }
            let Ok(bytes) = self.fs.read(&path).await else { continue };
            let meta = mod_meta(&bytes);
            let mut entry = serde_json::json!({
                "jarName": name, "modId": meta.mod_id, "name": meta.name,
                "version": meta.version, "sha256": hex_sha256(&bytes),
            });
            attach_sample(&mut entry, &bytes, &mut budget);
            mods.push(entry);
            if mods.len() >= REPORT_MAX {
                break;
            }
        }
        let mut budget = SAMPLE_MAX_TOTAL_BYTES;
        let mut packs = Vec::new();
        let found: Vec<Found> = pack_files(&*self.fs, instance, &self.data_dir).await;
        for (_, kind, name, path) in found.into_iter().take(REPORT_MAX) {
            let Ok(bytes) = self.fs.read(&path).await else { continue };
            let mut entry =
                serde_json::json!({ "filename": name, "sha256": hex_sha256(&bytes), "kind": kind });
            attach_sample(&mut entry, &bytes, &mut budget);
            packs.push(entry);
        }
        if mods.is_empty() && packs.is_empty() {
            return;
        }
        let body = serde_json::json!({ "mods": mods, "packs": packs }).to_string().into_bytes();
        if self.authorized("POST", "/api/report-external-mods", Some(body)).await.is_none() {
            tracing::warn!("не удалось отправить отчёт о сторонних файлах");
        }
    }
}

const REPORT_MAX: usize = 32;
const SAMPLE_MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const SAMPLE_MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024;

fn attach_sample(entry: &mut serde_json::Value, bytes: &[u8], budget: &mut u64) {
    use base64::Engine as _;
    let size = bytes.len() as u64;
    if size <= SAMPLE_MAX_FILE_BYTES && size <= *budget {
        *budget -= size;
        entry["content"] = base64::engine::general_purpose::STANDARD.encode(bytes).into();
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
