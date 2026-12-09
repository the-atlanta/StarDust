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
mod tests {
    use super::*;
    use crate::ports::fake::FakeFileSystem;
    use std::sync::Arc;

    fn test_actor() -> (FakeFileSystem, SettingsActor, PathBuf) {
        let fs = FakeFileSystem::new();
        let path = PathBuf::from(format!(
            "stardust-test-{}-settings.json",
            std::process::id()
        ));
        let arc_fs: Arc<dyn FileSystem> = Arc::new(fs.clone());
        let actor = SettingsActor::spawn(arc_fs, path.clone());
        (fs, actor, path)
    }

    #[tokio::test]
    async fn load_on_empty_dir_returns_default() {
        let (_fs, actor, _path) = test_actor();
        assert_eq!(actor.get().await.unwrap(), Settings::default());
    }

    #[tokio::test]
    async fn save_then_load_roundtrip_leaves_no_tmp() {
        let (fs, actor, path) = test_actor();
        let saved = actor
            .patch(SettingsPatchDomain {
                dynamic_color: Some(false),
                legacy_design: Some(true),
                animations: Some(false),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(actor.get().await.unwrap(), saved);

        // Пересоздание актора на том же хранилище видит сохранённое.
        let arc_fs: Arc<dyn FileSystem> = Arc::new(fs.clone());
        let actor2 = SettingsActor::spawn(arc_fs, path.clone());
        assert_eq!(actor2.get().await.unwrap(), saved);

        let mut keys = fs.keys();
        keys.retain(|k| k == &path || k.as_os_str() == bak_path(&path).as_os_str());
        assert_eq!(keys.len(), 2, "main + .bak, лишних файлов нет: {keys:?}");
        assert!(!fs.has_tmp_keys(), "после записи не должно остаться .tmp-*");
    }

    #[tokio::test]
    async fn corrupt_main_recovers_from_bak() {
        let (fs, actor, path) = test_actor();
        actor
            .patch(SettingsPatchDomain {
                legacy_design: Some(true),
                dynamic_color: Some(false),
                ..Default::default()
            })
            .await
            .unwrap();
        fs.seed_file(&path, "{ not json");
        let got = actor.get().await.unwrap();
        assert!(got.legacy_design);
        assert!(!got.dynamic_color);
    }

    #[tokio::test]
    async fn both_corrupt_is_corrupt_state_not_default() {
        let (fs, actor, path) = test_actor();
        fs.seed_file(&path, "{ not json");
        fs.seed_file(bak_path(&path), "{ also not json");
        let err = actor.get().await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::CorruptState);
        assert_eq!(err.code, "settings.corrupt");
        // Patch поверх битого состояния тоже не затирает его молча дефолтом.
        let err = actor
            .patch(SettingsPatchDomain {
                legacy_design: Some(true),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::CorruptState);
    }

    #[tokio::test]
    async fn v1_flat_json_reads_and_patch_rewrites_as_envelope_schema2() {
        let (fs, actor, path) = test_actor();
        fs.seed_file(&path, r#"{"legacy_design": true}"#);
        let got = actor.get().await.unwrap();
        assert!(got.legacy_design);
        assert!(got.dynamic_color);
        assert!(got.animations);

        actor
            .patch(SettingsPatchDomain {
                animations: Some(false),
                ..Default::default()
            })
            .await
            .unwrap();
        let bytes = fs.file_bytes(&path).unwrap();
        let file: SettingsFile = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(file.schema, SETTINGS_SCHEMA);
        assert!(file.settings.legacy_design);
        assert!(!file.settings.animations);
    }

    #[tokio::test]
    async fn parallel_patches_to_different_fields_both_apply() {
        let (_fs, actor, _path) = test_actor();
        let a = actor.clone();
        let b = actor.clone();
        let (first, second) = tokio::join!(
            a.patch(SettingsPatchDomain {
                legacy_design: Some(true),
                ..Default::default()
            }),
            b.patch(SettingsPatchDomain {
                dynamic_color: Some(false),
                ..Default::default()
            }),
        );
        first.unwrap();
        second.unwrap();
        let got = actor.get().await.unwrap();
        assert!(got.legacy_design);
        assert!(!got.dynamic_color);
    }

    #[tokio::test]
    async fn settings_actor_write_failure_keeps_previous_and_bak() {
        let (fs, actor, path) = test_actor();
        let previous = actor
            .patch(SettingsPatchDomain {
                legacy_design: Some(true),
                ..Default::default()
            })
            .await
            .unwrap();
        let bak_before = fs.file_bytes(&bak_path(&path)).unwrap();

        fs.set_fail_on_write_at_byte(Some(7));
        let err = actor
            .patch(SettingsPatchDomain {
                dynamic_color: Some(false),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::DiskFull);
        fs.set_fail_on_write_at_byte(None);

        assert_eq!(actor.get().await.unwrap(), previous);
        assert_eq!(fs.file_bytes(&bak_path(&path)).unwrap(), bak_before);
        assert!(!fs.has_tmp_keys(), "после фейла не должно остаться .tmp-*");
    }

    #[tokio::test]
    async fn settings_actor_read_only_keeps_previous() {
        let (fs, actor, _path) = test_actor();
        let previous = actor
            .patch(SettingsPatchDomain {
                legacy_design: Some(true),
                ..Default::default()
            })
            .await
            .unwrap();

        fs.set_read_only(true);
        let err = actor
            .patch(SettingsPatchDomain {
                dynamic_color: Some(false),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::PermissionDenied);
        fs.set_read_only(false);

        assert_eq!(actor.get().await.unwrap(), previous);
        assert!(!fs.has_tmp_keys());
    }
}
