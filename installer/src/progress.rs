//! Pipe-протокол установщика/апдейтера: NDJSON-события прогресса в stdout
//! и команды отмены из stdin. Вне pipe-режима события рендерит `CliSink`
//! прежними консольными текстами.

use std::io::{BufRead, BufReader, Read, Stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Откуда пришёл пакет компонента.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallSource {
    Embedded,
    Remote,
}

/// Событие прогресса установки/обновления. Тег `t` — контракт с GUI.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ProgressEvent {
    ComponentStarted { name: String, version: String },
    Downloading { name: String, downloaded: u64, total: u64 },
    Verifying { name: String },
    Installed { name: String, version: String, source: InstallSource },
    AlreadyCurrent { name: String, version: String },
    UpToDate,
    Migrating,
    Done,
    Failed { name: Option<String>, message: String },
}

/// Куда уходят события прогресса.
pub trait ProgressSink: Send + Sync {
    fn on_event(&self, e: &ProgressEvent);
}

/// Консольный рендер: прежние тексты установщика/апдейтера.
pub struct CliSink;

impl ProgressSink for CliSink {
    fn on_event(&self, e: &ProgressEvent) {
        match e {
            ProgressEvent::ComponentStarted { name, version } => {
                println!("{name}: скачиваем версию {version}…");
            }
            ProgressEvent::Installed { name, version, .. } => {
                println!("{name}: установлена версия {version}");
            }
            ProgressEvent::AlreadyCurrent { name, version } => {
                println!("{name}: уже актуальная версия {version}");
            }
            ProgressEvent::Migrating => {
                println!("Миграция старого входа…");
            }
            ProgressEvent::Failed { name, message } => match name {
                Some(name) => eprintln!("{name}: {message}"),
                None => eprintln!("{message}"),
            },
            // Downloading/Verifying в консоли не печатались, UpToDate/Done —
            // служебные для тихого режима GUI.
            ProgressEvent::Downloading { .. }
            | ProgressEvent::Verifying { .. }
            | ProgressEvent::UpToDate
            | ProgressEvent::Done => {}
        }
    }
}

/// NDJSON-строки в stdout: строка — `serde_json::to_string(e)`.
pub struct NdjsonSink {
    out: Mutex<Stdout>,
}

impl NdjsonSink {
    pub fn new() -> Self {
        Self { out: Mutex::new(std::io::stdout()) }
    }
}

impl Default for NdjsonSink {
    fn default() -> Self {
        Self::new()
    }
}

impl ProgressSink for NdjsonSink {
    fn on_event(&self, e: &ProgressEvent) {
        let Ok(line) = serde_json::to_string(e) else {
            return;
        };
        if let Ok(mut out) = self.out.lock() {
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    }
}

/// События игнорируются (тесты, тихие вызовы).
pub struct NoopSink;

impl ProgressSink for NoopSink {
    fn on_event(&self, _e: &ProgressEvent) {}
}

/// Флаг отмены: GUI пишет `{"cmd":"cancel"}` в stdin модуля, reader-поток
/// ставит токен, скачивание/установка проверяют его по ходу работы.
#[derive(Debug, Clone)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

/// В отдельном потоке построчно читать NDJSON-команды из `reader`;
/// `{"cmd":"cancel"}` отменяет токен. Остальные строки игнорируются.
pub fn spawn_stdin_cancel_reader<R: Read + Send + 'static>(reader: R, token: CancelToken) {
    std::thread::spawn(move || {
        let lines = BufReader::new(reader).lines();
        for line in lines {
            let Ok(line) = line else {
                break;
            };
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            if value.get("cmd").and_then(|cmd| cmd.as_str()) == Some("cancel") {
                token.cancel();
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn golden_ndjson_for_each_event() {
        let cases: Vec<(ProgressEvent, &str)> = vec![
            (
                ProgressEvent::ComponentStarted {
                    name: "core".to_string(),
                    version: "0.2.0".to_string(),
                },
                r#"{"t":"component_started","name":"core","version":"0.2.0"}"#,
            ),
            (
                ProgressEvent::Downloading {
                    name: "winui".to_string(),
                    downloaded: 12,
                    total: 34,
                },
                r#"{"t":"downloading","name":"winui","downloaded":12,"total":34}"#,
            ),
            (
                ProgressEvent::Verifying { name: "gpui".to_string() },
                r#"{"t":"verifying","name":"gpui"}"#,
            ),
            (
                ProgressEvent::Installed {
                    name: "core".to_string(),
                    version: "0.2.0".to_string(),
                    source: InstallSource::Embedded,
                },
                r#"{"t":"installed","name":"core","version":"0.2.0","source":"embedded"}"#,
            ),
            (
                ProgressEvent::Installed {
                    name: "core".to_string(),
                    version: "0.2.0".to_string(),
                    source: InstallSource::Remote,
                },
                r#"{"t":"installed","name":"core","version":"0.2.0","source":"remote"}"#,
            ),
            (
                ProgressEvent::AlreadyCurrent {
                    name: "winui".to_string(),
                    version: "0.2.0".to_string(),
                },
                r#"{"t":"already_current","name":"winui","version":"0.2.0"}"#,
            ),
            (ProgressEvent::UpToDate, r#"{"t":"up_to_date"}"#),
            (ProgressEvent::Migrating, r#"{"t":"migrating"}"#),
            (ProgressEvent::Done, r#"{"t":"done"}"#),
            (
                ProgressEvent::Failed {
                    name: Some("core".to_string()),
                    message: "boom".to_string(),
                },
                r#"{"t":"failed","name":"core","message":"boom"}"#,
            ),
            (
                ProgressEvent::Failed { name: None, message: "cancelled".to_string() },
                r#"{"t":"failed","name":null,"message":"cancelled"}"#,
            ),
        ];
        for (event, expected) in cases {
            assert_eq!(
                serde_json::to_string(&event).expect("сериализация события"),
                expected,
                "событие {event:?}"
            );
        }
    }

    #[test]
    fn stdin_reader_cancels_token_on_cancel_command() {
        let token = CancelToken::new();
        spawn_stdin_cancel_reader(
            std::io::Cursor::new(br#"{"cmd":"cancel"}"#.to_vec()),
            token.clone(),
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while !token.is_cancelled() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(token.is_cancelled(), "токен должен отмениться по команде cancel");
    }

    #[test]
    fn stdin_reader_ignores_other_commands() {
        let token = CancelToken::new();
        spawn_stdin_cancel_reader(
            std::io::Cursor::new(br#"{"cmd":"ping"}"#.to_vec()),
            token.clone(),
        );
        std::thread::sleep(Duration::from_millis(100));
        assert!(!token.is_cancelled());
    }
}
