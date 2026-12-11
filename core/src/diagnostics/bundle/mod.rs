//! Сборка crash/support бандлов (zip на диск, капы размеров).
//! STUB Step 1 — реализация в Step 2.

#[cfg(test)]
use crate::diagnostics::queue::PENDING_BUNDLE_MAX_BYTES;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, ErrorKind, Result};
use crate::paths::DataPaths;
use crate::ports::file_system::FileSystem;

pub const LATEST_LOG_TAIL_BYTES: usize = 900 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleEnv {
    pub os: String,
    pub java_version: String,
    pub mc_version: String,
    pub loader: String,
    pub mods: Vec<String>,
    pub choices: Vec<(String, bool)>,
    pub manifest_cache_blake3: String,
    pub server_id: String,
    /// Добавка сверх сигнатуры плана: legacy report-crash ждёт exit_code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct CrashArtifacts {
    pub latest_log_tail: Vec<u8>,
    pub crash_reports: Vec<PathBuf>,
    pub debug_log: Option<PathBuf>,
    pub hs_err: Vec<PathBuf>,
    pub env: BundleEnv,
}

fn normalize_stack(log_tail: &[u8]) -> String {
    let text = String::from_utf8_lossy(log_tail);
    let mut lines: Vec<String> = Vec::new();
    for raw_line in text.lines() {
        let keep = raw_line.contains(".java:")
            || raw_line.contains("Exception")
            || raw_line.contains("Error")
            || raw_line.contains("Caused by")
            || raw_line.contains("at ");
        if !keep {
            continue;
        }
        // Срезаем префикс [время] для стабильности между запусками.
        let without_ts = match raw_line.find(']') {
            Some(idx) if raw_line.starts_with('[') => raw_line[idx + 1..].trim(),
            _ => raw_line.trim(),
        };
        // Адреса 0x... и длинные числа маскируем.
        let mut masked = String::with_capacity(without_ts.len());
        let bytes = without_ts.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
                masked.push_str("0xADDR");
                i += 2;
                while i < bytes.len() && (bytes[i] as char).is_ascii_hexdigit() {
                    i += 1;
                }
                continue;
            }
            masked.push(bytes[i] as char);
            i += 1;
        }
        lines.push(masked.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    if lines.is_empty() {
        // Фолбэк: весь текст построчно без масок времени в начале строк.
        return text
            .lines()
            .map(|l| l.trim().to_string())
            .collect::<Vec<_>>()
            .join("\n");
    }
    lines.join("\n")
}

pub fn crash_fingerprint(log_tail: &[u8], mods: &[String]) -> String {
    let normalized = normalize_stack(log_tail);
    let mut sorted_mods = mods.to_vec();
    sorted_mods.sort();
    let input = format!("{normalized}\n--mods--\n{}", sorted_mods.join(","));
    blake3::hash(input.as_bytes()).to_hex().to_string()
}

pub fn artifact_is_fresh(started_at_ms: i64, artifact_mtime_ms: i64) -> bool {
    artifact_mtime_ms >= started_at_ms.saturating_sub(5_000)
}

fn bundle_too_large() -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, "diagnostics.bundle_too_large", false)
}

async fn zip_entries_to_bytes(entries: Vec<(String, Vec<u8>)>) -> Result<Vec<u8>> {
    use std::io::Write as _;
    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, content) in &entries {
            zip.start_file(name, options).map_err(|_| {
                DomainError::new(ErrorKind::Unspecified, "diagnostics.zip_write", false)
            })?;
            zip.write_all(content).map_err(|_| {
                DomainError::new(ErrorKind::Unspecified, "diagnostics.zip_write", false)
            })?;
        }
        zip.finish().map_err(|_| {
            DomainError::new(ErrorKind::Unspecified, "diagnostics.zip_write", false)
        })?;
    }
    Ok(buf)
}

fn tail_bytes(data: &[u8], max: usize) -> &[u8] {
    if data.len() > max {
        &data[data.len() - max..]
    } else {
        data
    }
}

pub async fn build_crash_bundle(
    fs: Arc<dyn FileSystem>,
    artifacts: &CrashArtifacts,
    dest_zip: &Path,
) -> Result<()> {
    let env_json = serde_json::to_vec(&artifacts.env).expect("BundleEnv сериализуется");
    let latest_tail = tail_bytes(&artifacts.latest_log_tail, LATEST_LOG_TAIL_BYTES).to_vec();

    // Пре-чек суммарного размера по метаданным (без чтения больших файлов).
    let mut total = latest_tail.len() as u64 + env_json.len() as u64;
    let mut file_entries: Vec<(String, PathBuf)> = Vec::new();
    for path in &artifacts.crash_reports {
        file_entries.push((format!("crash-reports/{}", file_name_of(path)), path.clone()));
    }
    if let Some(debug_log) = &artifacts.debug_log {
        file_entries.push(("debug.log".to_string(), debug_log.clone()));
    }
    for path in &artifacts.hs_err {
        file_entries.push((format!("hs_err/{}", file_name_of(path)), path.clone()));
    }
    for (_name, path) in &file_entries {
        let meta = fs.metadata(path).await?.ok_or_else(|| {
            DomainError::new(ErrorKind::NotFound, "diagnostics.artifact_missing", false)
        })?;
        total += meta.size;
        if total > crate::diagnostics::queue::PENDING_BUNDLE_MAX_BYTES {
            return Err(bundle_too_large());
        }
    }

    let mut entries: Vec<(String, Vec<u8>)> = vec![
        ("latest.log".to_string(), latest_tail),
        ("env.json".to_string(), env_json),
    ];
    for (name, path) in file_entries {
        entries.push((name, fs.read(&path).await?));
    }
    let zip_bytes = zip_entries_to_bytes(entries).await?;
    if zip_bytes.len() as u64 > crate::diagnostics::queue::PENDING_BUNDLE_MAX_BYTES {
        return Err(bundle_too_large());
    }
    if let Some(parent) = dest_zip.parent() {
        let _ = fs.create_private_dir(parent).await;
    }
    fs.write_atomic(dest_zip, &zip_bytes, 0o600).await
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "artifact".to_string())
}

/// Support-bundle: env.json с версиями и счётчиками очередей + обрезанный и
/// отредактированный core.log + список pending-крашей. Секреты не включаются:
/// только whitelist записей, текстовые логи проходят редакцию LogHub.
/// Сигнатура расширена queues/telemetry (в плане параметры свёрнуты в `...`).
pub async fn build_support_bundle(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    dest_zip: &Path,
    queues: &crate::diagnostics::queue::PendingQueues,
    telemetry: &crate::diagnostics::telemetry::TelemetryUploader,
) -> Result<()> {
    let crashes = queues.list_crashes().await?;
    let sessions = queues.list_sessions().await?;
    let pending_crashes = crashes
        .iter()
        .filter(|c| c.state == crate::diagnostics::queue::PendingState::Queued)
        .count();
    let pending_sessions = sessions
        .iter()
        .filter(|c| c.state == crate::diagnostics::queue::PendingState::Queued)
        .count();
    let telemetry_queue = telemetry.queue_len().await?;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let env = serde_json::json!({
        "core_version": crate::CORE_VERSION,
        "protocol_version": crate::PROTOCOL_VERSION,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "data_dir": paths.root.display().to_string(),
        "generated_at_ms": now_ms,
        "pending_crashes": pending_crashes,
        "pending_sessions": pending_sessions,
        "telemetry_queue": telemetry_queue,
    });
    let mut entries: Vec<(String, Vec<u8>)> = vec![
        ("env.json".to_string(), serde_json::to_vec_pretty(&env).expect("env сериализуется")),
    ];
    if let Ok(bytes) = fs.read(&paths.core_log()).await {
        let tail = tail_bytes(&bytes, LATEST_LOG_TAIL_BYTES);
        let text = crate::logs::redact(&String::from_utf8_lossy(tail));
        entries.push(("logs/core.log".to_string(), text.into_bytes()));
    }
    let pending_list: Vec<serde_json::Value> = crashes
        .iter()
        .map(|c| {
            serde_json::json!({
                "crash_id": c.crash_id,
                "fingerprint": c.fingerprint,
                "state": c.state,
                "attempts": c.attempts,
                "created_at_ms": c.created_at_ms,
                "server_id": c.server_id,
                "instance_key": c.instance_key,
            })
        })
        .collect();
    entries.push((
        "pending-crashes.json".to_string(),
        serde_json::to_vec_pretty(&pending_list).expect("список сериализуется"),
    ));
    let zip_bytes = zip_entries_to_bytes(entries).await?;
    if zip_bytes.len() as u64 > crate::diagnostics::queue::PENDING_BUNDLE_MAX_BYTES {
        return Err(bundle_too_large());
    }
    if let Some(parent) = dest_zip.parent() {
        let _ = fs.create_private_dir(parent).await;
    }
    fs.write_atomic(dest_zip, &zip_bytes, 0o600).await
}


#[cfg(test)]
mod tests;
