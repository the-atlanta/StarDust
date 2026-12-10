//! Пользовательские настройки: доменный тип + `SettingsActor`.
//!
//! Инвариант И-2: битый `settings.json` — не молчаливый default.
//! Порядок чтения: основной файл → last-good `.bak` → явная ошибка
//! `CORRUPT_STATE` (`settings.corrupt`). Файла нет — defaults.
//! Гонка `load→patch→save` прототипа устранена конструкцией: весь
//! read-modify-write сериализуется актором-владельцем.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::file_system::FileSystem;

pub const SETTINGS_FILE: &str = "settings.json";
pub const SETTINGS_BAK_FILE: &str = "settings.json.bak";

/// Текущая схема файла настроек (envelope `SettingsFile`).
pub const SETTINGS_SCHEMA: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dynamic_color: bool,
    pub legacy_design: bool,
    pub animations: bool,
    pub download_concurrency: u32,
    pub preload_disabled_mods: bool,
    pub jvm_collector: String,
    pub jvm_preset: String,
    pub jvm_custom_args: Vec<String>,
    pub update_channel: String,
    /// Апстрим веб-карты (только ядро знает; клиент ходит в локальный
    /// прокси карты). `None` — дефолт ядра (`map::DEFAULT_MAP_URL`),
    /// `Some("")` — карта отключена.
    pub map_url: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dynamic_color: true,
            legacy_design: false,
            animations: true,
            download_concurrency: 4,
            preload_disabled_mods: false,
            jvm_collector: "g1gc".to_string(),
            jvm_preset: "balanced".to_string(),
            jvm_custom_args: Vec::new(),
            update_channel: "stable".to_string(),
            map_url: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsPatchDomain {
    pub dynamic_color: Option<bool>,
    pub legacy_design: Option<bool>,
    pub animations: Option<bool>,
    pub download_concurrency: Option<u32>,
    pub preload_disabled_mods: Option<bool>,
    pub jvm_collector: Option<String>,
    pub jvm_preset: Option<String>,
    pub jvm_custom_args: Option<Vec<String>>,
    pub update_channel: Option<String>,
    pub map_url: Option<String>,
}

/// Envelope файла: `schema` позволяет будущим слайсам расширять формат,
/// плоский v1-JSON прототипа читается как v1 и переписывается в envelope
/// при первом patch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsFile {
    pub schema: u32,
    pub settings: Settings,
}

fn bak_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

fn corrupt_error() -> DomainError {
    DomainError::new(ErrorKind::CorruptState, "settings.corrupt", false)
}

/// Парсит байты файла настроек: envelope (schema ≤ 2) или плоский v1.
/// `None` = повреждён (неизвестная схема, битый JSON, не-объект).
pub fn parse_settings_bytes(bytes: &[u8]) -> Option<Settings> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    if object.contains_key("schema") || object.contains_key("settings") {
        let file: SettingsFile = serde_json::from_value(value).ok()?;
        if file.schema == 0 || file.schema > SETTINGS_SCHEMA {
            return None;
        }
        return Some(file.settings);
    }
    serde_json::from_slice::<Settings>(bytes).ok()
}

fn serialize_settings(settings: &Settings) -> Vec<u8> {
    let file = SettingsFile {
        schema: SETTINGS_SCHEMA,
        settings: settings.clone(),
    };
    serde_json::to_vec_pretty(&file).expect("Settings сериализуются всегда")
}

fn apply_patch(current: Settings, patch: &SettingsPatchDomain) -> Settings {
    Settings {
        dynamic_color: patch.dynamic_color.unwrap_or(current.dynamic_color),
        legacy_design: patch.legacy_design.unwrap_or(current.legacy_design),
        animations: patch.animations.unwrap_or(current.animations),
        download_concurrency: patch
            .download_concurrency
            .unwrap_or(current.download_concurrency),
        preload_disabled_mods: patch
            .preload_disabled_mods
            .unwrap_or(current.preload_disabled_mods),
        jvm_collector: patch.jvm_collector.clone().unwrap_or(current.jvm_collector),
        jvm_preset: patch.jvm_preset.clone().unwrap_or(current.jvm_preset),
        jvm_custom_args: patch.jvm_custom_args.clone().unwrap_or(current.jvm_custom_args),
        update_channel: patch.update_channel.clone().unwrap_or(current.update_channel),
        map_url: patch.map_url.clone().or(current.map_url),
    }
}

enum ReadOutcome {
    Missing,
    Parsed(Settings),
    Corrupt,
    Failed(DomainError),
}

async fn attempt_read(fs: &Arc<dyn FileSystem>, path: &Path) -> ReadOutcome {
    match fs.read(path).await {
        Ok(bytes) => match parse_settings_bytes(&bytes) {
            Some(settings) => ReadOutcome::Parsed(settings),
            None => ReadOutcome::Corrupt,
        },
        Err(err) if err.kind == ErrorKind::NotFound => ReadOutcome::Missing,
        Err(err) => ReadOutcome::Failed(err),
    }
}

/// Чтение с last-good: main → `.bak` → defaults (только если файлов нет)
/// или `settings.corrupt`.
async fn load_settings(fs: &Arc<dyn FileSystem>, path: &Path) -> Result<Settings> {
    let bak = bak_path(path);
    match attempt_read(fs, path).await {
        ReadOutcome::Parsed(settings) => Ok(settings),
        ReadOutcome::Missing => match attempt_read(fs, &bak).await {
            ReadOutcome::Parsed(settings) => Ok(settings),
            ReadOutcome::Missing => Ok(Settings::default()),
            ReadOutcome::Corrupt => Err(corrupt_error()),
            ReadOutcome::Failed(err) => Err(err),
        },
        ReadOutcome::Corrupt => match attempt_read(fs, &bak).await {
            ReadOutcome::Parsed(settings) => Ok(settings),
            // Файл существовал, но битый, а годного `.bak` нет — не default.
            _ => Err(corrupt_error()),
        },
        ReadOutcome::Failed(err) => match attempt_read(fs, &bak).await {
            ReadOutcome::Parsed(settings) => Ok(settings),
            _ => Err(err),
        },
    }
}

enum SettingsCommand {
    Get {
        reply: oneshot::Sender<Result<Settings>>,
    },
    Patch {
        patch: SettingsPatchDomain,
        reply: oneshot::Sender<Result<Settings>>,
    },
}

/// Единственный владелец мутаций `settings.json` (+ `.bak`).
#[derive(Clone)]
pub struct SettingsActor {
    tx: mpsc::Sender<SettingsCommand>,
}

impl SettingsActor {
    /// Спавнит актор. Требует активного tokio runtime (вызывать из async-контекста).
    pub fn spawn(fs: Arc<dyn FileSystem>, path: PathBuf) -> Self {
        let (tx, mut rx) = mpsc::channel::<SettingsCommand>(64);
        tokio::spawn(async move {
            while let Some(command) = rx.recv().await {
                match command {
                    SettingsCommand::Get { reply } => {
                        let _ = reply.send(load_settings(&fs, &path).await);
                    }
                    SettingsCommand::Patch { patch, reply } => {
                        let result = match load_settings(&fs, &path).await {
                            Ok(current) => {
                                let updated = apply_patch(current, &patch);
                                let bytes = serialize_settings(&updated);
                                match fs.write_atomic(&path, &bytes, 0o600).await {
                                    Ok(()) => match fs
                                        .write_atomic(&bak_path(&path), &bytes, 0o600)
                                        .await
                                    {
                                        Ok(()) => Ok(updated),
                                        Err(err) => Err(err),
                                    },
                                    Err(err) => Err(err),
                                }
                            }
                            Err(err) => Err(err),
                        };
                        let _ = reply.send(result);
                    }
                }
            }
        });
        Self { tx }
    }

    pub async fn get(&self) -> Result<Settings> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(SettingsCommand::Get { reply: reply_tx })
            .await
            .map_err(|_| actor_closed())?;
        reply_rx.await.map_err(|_| actor_closed())?
    }

    pub async fn patch(&self, patch: SettingsPatchDomain) -> Result<Settings> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(SettingsCommand::Patch {
                patch,
                reply: reply_tx,
            })
            .await
            .map_err(|_| actor_closed())?;
        reply_rx.await.map_err(|_| actor_closed())?
    }
}

fn actor_closed() -> DomainError {
    DomainError::new(ErrorKind::Unspecified, "settings.actor_closed", false)
}


#[cfg(test)]
mod tests;
