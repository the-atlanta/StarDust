//! Установщик StarDust: маленький бутстрап.
//!
//! Тащит с собой ядро (и рантаймы клиента уже self-contained), а клиент
//! докачивает с `star.mitsuki.cc` по подписанному манифесту. Тот же формат
//! подписи, что у ядра (`crates/update-sign`), — одна проверка на всех.

pub mod install;
pub mod manifest;

/// Ошибка установщика: короткий код + человеческий текст.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallError {
    pub code: &'static str,
    pub message: String,
}

impl InstallError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for InstallError {}

pub type Result<T> = std::result::Result<T, InstallError>;

/// Адрес канала: единственное место распространения нового лаунчера.
pub const DEFAULT_MANIFEST_URL: &str =
    "https://star.mitsuki.cc/launcher/stable/windows.json";
