//! Вывод игры в LogHub (source=game): хвост `logs/latest.log` во время игры,
//! а после выхода — stdout/stderr процесса и свежий crash report. Берутся
//! только файлы не старше запуска: чужие прошлые краши не показываются.

use std::path::{Path, PathBuf};

use crate::logs::{LogHub, LogLevelDomain, LogRecordInput, LogSourceDomain};
use crate::ports::file_system::FileSystem;

/// Куда процесс игры пишет stdout и stderr.
pub(super) const PROCESS_OUTPUT: &str = "logs/process-output.log";
const MAX_REPORT_LINES: usize = 400;
const OUTPUT_TAIL_LINES: usize = 100;

pub(super) struct GameLog {
    dir: PathBuf,
    started_at_ms: i64,
    session: String,
    offset: usize,
}

impl GameLog {
    pub(super) fn new(dir: &Path, started_at_ms: i64, session: &str) -> Self {
        Self { dir: dir.to_path_buf(), started_at_ms, session: session.to_string(), offset: 0 }
    }

    /// Файл этого запуска (mtime не раньше старта, с запасом на округление).
    async fn fresh(&self, fs: &dyn FileSystem, path: &Path) -> Option<Vec<u8>> {
        let meta = fs.metadata(path).await.ok().flatten()?;
        if meta.mtime_ms + 1000 < self.started_at_ms {
            return None;
        }
        fs.read(path).await.ok()
    }

    fn push(&self, hub: &LogHub, level: LogLevelDomain, target: &str, line: &str) {
        hub.record(LogRecordInput {
            level,
            source: LogSourceDomain::Game,
            target: target.to_string(),
            message: line.to_string(),
            operation_id: None,
            instance_key: None,
            session_id: Some(self.session.clone()),
        });
    }

    /// Новые полные строки `latest.log`.
    pub(super) async fn poll(&mut self, fs: &dyn FileSystem, hub: &LogHub) {
        let Some(bytes) = self.fresh(fs, &self.dir.join("logs/latest.log")).await else {
            return;
        };
        if bytes.len() < self.offset {
            self.offset = 0;
        }
        let Some(end) = bytes[self.offset..].iter().rposition(|b| *b == b'\n') else {
            return;
        };
        let chunk = &bytes[self.offset..self.offset + end];
        for line in String::from_utf8_lossy(chunk).lines() {
            self.push(hub, level_of(line), "latest.log", line);
        }
        self.offset += end + 1;
    }

    /// После выхода: остаток лога, а при крахе — вывод процесса и отчёты.
    pub(super) async fn finish(&mut self, fs: &dyn FileSystem, hub: &LogHub, crashed: bool) {
        self.poll(fs, hub).await;
        let reports = self.crash_files(fs).await;
        if !crashed && reports.is_empty() {
            return;
        }
        if let Some(bytes) = self.fresh(fs, &self.dir.join(PROCESS_OUTPUT)).await {
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.lines().collect();
            for line in &lines[lines.len().saturating_sub(OUTPUT_TAIL_LINES)..] {
                self.push(hub, level_of(line), "process-output", line);
            }
        }
        for path in reports {
            if let Some(bytes) = self.fresh(fs, &path).await {
                for line in String::from_utf8_lossy(&bytes).lines().take(MAX_REPORT_LINES) {
                    self.push(hub, LogLevelDomain::Error, "crash-report", line);
                }
            }
        }
    }

    async fn crash_files(&self, fs: &dyn FileSystem) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for (dir, prefix) in [(self.dir.join("crash-reports"), "crash-"), (self.dir.clone(), "hs_err_pid")] {
            for name in fs.read_dir(&dir).await.unwrap_or_default() {
                let path = dir.join(&name);
                let ours = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix));
                if !ours {
                    continue;
                }
                if let Ok(Some(meta)) = fs.metadata(&path).await {
                    if meta.mtime_ms + 1000 >= self.started_at_ms {
                        found.push(path);
                    }
                }
            }
        }
        found
    }
}

fn level_of(line: &str) -> LogLevelDomain {
    if line.contains("/ERROR]") || line.contains("/FATAL]") {
        LogLevelDomain::Error
    } else if line.contains("/WARN]") {
        LogLevelDomain::Warn
    } else {
        LogLevelDomain::Info
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logs::LogFilter;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::FakeFileSystem;
    use std::sync::Arc;

    #[tokio::test]
    async fn streams_new_lines_once_and_current_crash_only() {
        let fs = Arc::new(FakeFileSystem::new());
        let hub = LogHub::new(Arc::new(ManualClock::new(0)), fs.clone(), PathBuf::from("hub.log"));
        let dir = Path::new("game");
        let log = dir.join("logs/latest.log");
        fs.write_atomic(&log, b"[main/INFO]: one\n[main/WARN]: tw", 0o600).await.unwrap();
        let mut tail = GameLog::new(dir, 0, "s");
        tail.poll(&*fs, &hub).await;
        fs.write_atomic(&log, b"[main/INFO]: one\n[main/WARN]: two\n", 0o600).await.unwrap();
        fs.write_atomic(&dir.join("crash-reports/crash-now.txt"), b"boom token=abc\n", 0o600).await.unwrap();
        tail.finish(&*fs, &hub, true).await;
        let all = hub.snapshot(&LogFilter::default().compile().unwrap(), 100);
        let lines: Vec<&str> = all.iter().map(|r| r.message.as_str()).collect();
        assert_eq!(lines, ["[main/INFO]: one", "[main/WARN]: two", "boom token=[REDACTED]"]);
        assert!(all.iter().all(|r| r.source == LogSourceDomain::Game));
    }
}
