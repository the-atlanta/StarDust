//! Снимок состояния ядра, из которого рисуется UI.

use std::sync::Arc;

#[derive(Clone, Default, PartialEq, Debug)]
pub enum LinkStatus {
    #[default]
    Connecting,
    /// Причина недоступности текстом для пользователя.
    Down(String),
    Up,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct CoreState {
    pub link: LinkStatus,
    pub version: String,
    pub protocol: String,
    /// None, пока ядро не ответило на GetSession.
    pub session: Option<Session>,
    pub telegram_linked: Option<bool>,
    pub manifest: Option<Manifest>,
    pub manifest_error: Option<String>,
    /// None, пока список не получен.
    pub mods: Option<Vec<Mod>>,
    /// Все выборы сборки из ядра (моды, шейдерпаки, ресурс-паки и пр.
    /// по папкам пути); None, пока не получено.
    pub content: Option<Vec<Mod>>,
    /// Пресет JVM из настроек ядра ("balanced" по умолчанию там).
    pub jvm_preset: Option<String>,
    /// Пользовательские JVM-аргументы из настроек ядра.
    pub jvm_custom_args: Vec<String>,
    /// Явная память JVM из настроек ядра (0 нет — решает пресет).
    pub memory_mb_setting: u32,
    /// Источник Java из настроек ядра ("auto"|"temurin"|…|"custom").
    pub java_provider: Option<String>,
    /// Путь к java при java_provider="custom".
    pub java_custom_path: Option<String>,
    /// Прокси JVM игры из настроек ядра ("none"|"system"|"builtin"|"builtin_socks").
    pub proxy_type: Option<String>,
    /// Все установленные Java на машине (ListJavaRuntimes ядра).
    pub java_list: Option<Vec<Java>>,
    /// Файлы шейдерпаков/ресурс-паков инстанса (ListPackFiles ядра).
    pub packs: Option<Vec<PackFile>>,
    /// Папка данных ядра (из SupportBundleInfo); None, пока не получена.
    pub data_dir: Option<String>,
    pub server: ServerInfo,
    pub game: Game,
    /// Идущая синхронизация сборки.
    pub sync: Option<Progress>,
    /// Ошибка последнего действия пользователя.
    pub action_error: Option<String>,
    /// Итог кнопки «Проверить обновления»; `None` - ещё не спрашивали.
    pub update_check: Option<UpdateCheck>,
    pub playtime_seconds: Option<u64>,
    pub skin: Option<Arc<Skin>>,
    pub java: Option<Java>,
    pub animations: Option<bool>,
    pub core_log_path: Option<String>,
    pub auth: super::account::AuthFlow,
    pub account: super::profile::AccountState,
    /// None, пока лента не получена.
    pub news: Option<Vec<super::news::Post>>,
    pub news_error: Option<String>,
    pub extras: super::extras::Extras,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Session {
    pub authenticated: bool,
    pub username: String,
    pub profile_id: String,
    pub banned: bool,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Manifest {
    pub server_id: String,
    pub build_key: String,
    pub loader: String,
    pub channel: String,
    pub mc_version: String,
    pub offline: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mod {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub present: bool,
    pub optional: bool,
    pub version: String,
    /// Полный путь файла в сборке ("mods/x.jar", "shaderpacks/y.zip").
    pub path: String,
    /// Описание из метаданных jar; пусто, если нет.
    pub description: String,
    pub size_bytes: Option<u64>,
}

impl Mod {
    /// Папка сборки: первый сегмент пути ("mods", "shaderpacks", …).
    pub fn folder(&self) -> &str {
        self.path.split('/').next().unwrap_or(&self.path)
    }

    pub fn is_mod_jar(&self) -> bool {
        self.path.starts_with("mods/") && self.path.ends_with(".jar")
    }

    /// Имя файла последнего сегмента пути.
    pub fn file_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum UpdateCheck {
    Checking,
    Latest,
    Available(String),
    Failed(String),
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct ServerInfo {
    pub online: Option<bool>,
    pub ping_ms: Option<u32>,
    pub players: Option<u32>,
    pub max_players: Option<u32>,
    pub player_names: Vec<String>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Game {
    pub state: String,
    pub phase: String,
    pub progress: f32,
    pub operation_id: Option<String>,
    pub error: Option<String>,
    pub warnings: Vec<String>,
}

impl Game {
    pub fn active(&self) -> bool {
        matches!(
            self.state.as_str(),
            "checking_env" | "syncing" | "preparing_runtime" | "starting_process" | "running" | "stopping"
        )
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Progress {
    pub phase: String,
    pub fraction: f32,
}

#[derive(PartialEq, Debug)]
pub struct Skin {
    pub png: Vec<u8>,
    pub slim: Option<bool>,
    pub cape_png: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Java {
    pub ready: bool,
    pub vendor: String,
    pub major: u32,
    pub path: String,
    pub cve_warning: Option<String>,
    pub version_string: String,
    /// "managed" | "system" | "custom".
    pub source: String,
}

/// Файл шейдерпака/ресурс-пака из ядра (ListPackFiles).
#[derive(Clone, PartialEq, Debug)]
pub struct PackFile {
    pub kind: String,
    pub path: String,
    pub file_name: String,
    pub size_bytes: Option<u64>,
    pub in_manifest: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LineLevel {
    Error,
    Warn,
    Info,
    Debug,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LogLine {
    pub timestamp_ms: i64,
    pub level: LineLevel,
    pub from_game: bool,
    pub target: String,
    pub message: String,
}

impl CoreState {
    /// Вошедший пользователь.
    pub fn user(&self) -> Option<&Session> {
        self.session.as_ref().filter(|s| s.authenticated)
    }

    /// Все включённые моды на диске (так же считает macOS-клиент).
    pub fn installed(&self) -> bool {
        self.mods
            .as_ref()
            .is_some_and(|mods| !mods.is_empty() && mods.iter().all(|m| !m.enabled || m.present))
    }

    /// Память для Minecraft (МБ), которую ядро применит при запуске:
    /// явное `memory_mb` настроек, иначе `-Xmx` пользовательских аргументов,
    /// иначе пресет ядра (balanced 4096, performance 8192, memorysaver 2048).
    pub fn memory_mb(&self) -> Option<u32> {
        if self.memory_mb_setting > 0 {
            return Some(self.memory_mb_setting);
        }
        for arg in &self.jvm_custom_args {
            if let Some(mb) = arg.strip_prefix("-Xmx").and_then(|v| v.strip_suffix('m')) {
                if let Ok(mb) = mb.parse::<u32>() {
                    return Some(mb);
                }
            }
        }
        match self.jvm_preset.as_deref() {
            Some("performance") => Some(8192),
            Some("memorysaver" | "memory_saver" | "memory-saver") => Some(2048),
            Some(_) => Some(4096),
            None => None,
        }
    }
}
