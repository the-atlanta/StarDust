//! Локальная история крашей из `crash-reports/` инстансов: источник,
//! работающий без серверного `/api/crash-history` (эндпоинта на живом
//! Admin-хосте нет). Дата — mtime файла (fallback: timestamp в имени
//! `crash-YYYY-MM-DD_HH.MM.SS-…`, трактуется как UTC); severity у
//! локальных записей пустая — AI-разбора нет, выдумывать нечего.

use std::path::PathBuf;

use super::*;

const MAX_LOCAL_ENTRIES: usize = 50;
const MAX_EXCERPT_CHARS: usize = 4000;
const MAX_SUMMARY_CHARS: usize = 200;
const MAX_REPORT_SCAN_BYTES: usize = 64 * 1024;

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn two_digits(bytes: &[u8], at: usize) -> Option<i64> {
    let pair = bytes.get(at..at + 2)?;
    let text = std::str::from_utf8(pair).ok()?;
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// RFC 3339 (`2026-12-08T14:20:00+03:00`, `…Z`, дробные секунды) → epoch ms.
pub(crate) fn parse_rfc3339_ms(text: &str) -> Option<i64> {
    let bytes = text.trim().as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let num = |at: usize, len: usize| -> Option<i64> {
        std::str::from_utf8(bytes.get(at..at + len)?).ok()?.parse().ok()
    };
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if !matches!(bytes.get(10), Some(b'T' | b' ' | b't')) || bytes.get(13) != Some(&b':') {
        return None;
    }
    let (hour, minute, second) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut rest = &text.trim()[19..];
    let mut frac_ms = 0i64;
    if let Some(stripped) = rest.strip_prefix('.') {
        let digits: String = stripped.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return None;
        }
        let padded = format!("{digits:0<3}").chars().take(3).collect::<String>();
        frac_ms = padded.parse().ok()?;
        rest = &stripped[digits.len()..];
    }
    let offset_ms = match rest {
        "" | "Z" | "z" => 0,
        sign_and_time => {
            let sign = match sign_and_time.as_bytes().first() {
                Some(b'+') => 1i64,
                Some(b'-') => -1i64,
                _ => return None,
            };
            let body = &sign_and_time[1..];
            let bb = body.as_bytes();
            if bb.get(2) != Some(&b':') {
                return None;
            }
            let oh = two_digits(bb, 0)?;
            let om = two_digits(bb, 3)?;
            if oh > 23 || om > 59 {
                return None;
            }
            sign * (oh * 3_600_000 + om * 60_000)
        }
    };
    let days = days_from_civil(year, month, day);
    Some((days * 86_400 + hour * 3600 + minute * 60 + second) * 1000 + frac_ms - offset_ms)
}

/// Timestamp из имени `crash-2026-12-08_14.20.33-client.txt` как UTC ms.
fn crash_filename_ms(name: &str) -> Option<i64> {
    let body = name.strip_prefix("crash-")?;
    let date = body.get(..10)?;
    let mut time = body.get(11..19)?.to_string();
    time.replace_first('.', ":");
    let as_time = format!("{}T{}Z", date, time);
    parse_rfc3339_ms(&as_time)
}

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Сводка: первая строка с Exception/Error, иначе первая непустая.
fn summarize_report(text: &str) -> String {
    let mut first_non_empty = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if first_non_empty.is_empty() {
            first_non_empty = line.to_string();
        }
        if line.contains("Exception") || line.contains("Error") {
            return truncate_chars(line, MAX_SUMMARY_CHARS);
        }
    }
    truncate_chars(&first_non_empty, MAX_SUMMARY_CHARS)
}

fn excerpt_report(text: &str) -> String {
    crate::logs::redact(&truncate_chars(text, MAX_EXCERPT_CHARS))
}

impl CrashCollector {
    /// Записи из локальных crash-reports всех инстансов, свежие сверху.
    /// Ошибок чтения отдельных файлов не пробрасываем: битый/пропавший
    /// файл просто пропускается (история — best-effort витрина).
    pub async fn local_crash_history(&self) -> Vec<CrashAnalysisRecord> {
        let instances = self.paths.instances_dir();
        let mut candidates: Vec<(i64, PathBuf, String)> = Vec::new();
        for server in self.fs.read_dir(&instances).await.unwrap_or_default() {
            for build in self.fs.read_dir(&instances.join(&server)).await.unwrap_or_default() {
                let build_dir = instances.join(&server).join(&build);
                for loader in self.fs.read_dir(&build_dir).await.unwrap_or_default() {
                    let reports = build_dir.join(&loader).join("crash-reports");
                    let key = format!("{server}/{build}/{loader}");
                    for name in self.fs.read_dir(&reports).await.unwrap_or_default() {
                        if name.starts_with('.') {
                            continue;
                        }
                        let full = reports.join(&name);
                        let mtime = match self.fs.metadata(&full).await {
                            Ok(Some(meta)) if !meta.is_dir => meta.mtime_ms,
                            _ => continue,
                        };
                        let recorded = if mtime > 0 {
                            mtime
                        } else {
                            crash_filename_ms(&name).unwrap_or(0)
                        };
                        candidates.push((recorded, full, format!("local:{key}/{name}")));
                    }
                }
            }
        }
        candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        candidates.truncate(MAX_LOCAL_ENTRIES);
        let mut out = Vec::new();
        for (recorded_at_ms, path, crash_id) in candidates {
            let Ok(bytes) = self.fs.read(&path).await else {
                continue;
            };
            let head = &bytes[..bytes.len().min(MAX_REPORT_SCAN_BYTES)];
            let text = String::from_utf8_lossy(head);
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "crash-report".to_string());
            let summary = summarize_report(&text);
            out.push(CrashAnalysisRecord {
                summary: if summary.is_empty() { file_name } else { summary },
                text: excerpt_report(&text),
                crash_id,
                status: "local".to_string(),
                recorded_at_ms,
                severity: String::new(),
                source: "local".to_string(),
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::queue::PendingQueues;
    use crate::diagnostics::telemetry::TelemetryUploader;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeFileSystem, InMemoryLocalStore};
    use std::sync::Arc;

    #[test]
    fn rfc3339_offsets_and_fractions() {
        // 2026-12-08T14:20:00+03:00 == 11:20 UTC
        assert_eq!(
            parse_rfc3339_ms("2026-12-08T14:20:00+03:00"),
            parse_rfc3339_ms("2026-12-08T11:20:00Z")
        );
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00.500Z"), Some(500));
        assert_eq!(parse_rfc3339_ms("1970-01-01T01:00:00+01:00"), Some(0));
        assert_eq!(parse_rfc3339_ms("1969-12-31T23:00:00-01:00"), Some(0));
        assert_eq!(parse_rfc3339_ms("не дата"), None);
        assert_eq!(parse_rfc3339_ms("2026-13-01T00:00:00Z"), None);
        assert_eq!(parse_rfc3339_ms("2026-12-08"), None);
    }

    #[test]
    fn summarize_prefers_exception_line_and_redacts() {
        let report = "---- Minecraft Crash Report ----\nTime: 08.12\njava.lang.OutOfMemoryError: Java heap space\n\ttoken=secret123\n";
        assert_eq!(summarize_report(report), "java.lang.OutOfMemoryError: Java heap space");
        let excerpt = excerpt_report(report);
        assert!(!excerpt.contains("secret123"), "секреты вырезаны: {excerpt}");
        assert_eq!(crash_filename_ms("crash-1970-01-01_00.00.01-client.txt"), Some(1000));
        assert_eq!(crash_filename_ms("other.txt"), None);
    }

    #[tokio::test]
    async fn local_history_scans_instances_newest_first() {
        let fs = Arc::new(FakeFileSystem::new());
        let dir = DataPaths::new(PathBuf::from("data"))
            .instance_dir(&crate::paths::InstanceKey {
                server_id: "s1".to_string(),
                build_key: "main".to_string(),
                loader: "fabric".to_string(),
            })
            .join("crash-reports");
        fs.seed_file(
            &dir.join("crash-2026-12-08_14.20.33-client.txt"),
            b"boom\njava.lang.IllegalStateException: broken\n".to_vec(),
        );
        fs.seed_file(
            &dir.join("crash-2026-12-09_10.00.00-client.txt"),
            b"java.lang.OutOfMemoryError: heap\n".to_vec(),
        );
        let backend = Arc::new(crate::backend::BackendClient::new(
            Arc::new(crate::ports::fake::FakeHttpClient::new()),
            crate::backend::AllowlistPolicy { allowed_hosts: vec![], allow_private_dev: true },
            Arc::new(crate::ports::fake::FakeDnsResolver::new()),
        ));
        let collector = CrashCollector::new(
            Arc::new(PendingQueues::new(Arc::new(InMemoryLocalStore::new()))),
            fs,
            DataPaths::new(PathBuf::from("data")),
            Arc::new(TelemetryUploader::new(
                Arc::new(InMemoryLocalStore::new()),
                backend,
                Arc::new(ManualClock::new(0)),
            )),
        );
        let entries = collector.local_crash_history().await;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].source, "local");
        assert_eq!(entries[0].severity, "");
        assert_eq!(entries[0].status, "local");
        assert_eq!(entries[0].summary, "java.lang.OutOfMemoryError: heap");
        assert!(entries[0].recorded_at_ms > entries[1].recorded_at_ms, "свежие сверху");
        assert!(entries[0].crash_id.starts_with("local:s1/main/fabric/"), "{}", entries[0].crash_id);
        assert_eq!(entries[1].summary, "java.lang.IllegalStateException: broken");
    }
}
