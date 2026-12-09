//! Auth-домен ядра: порт `ServerApi` (решение владельца №16), актор сессии,
//! выбор секрет-стора по платформе. Токен никогда не пересекает границу
//! к клиенту: наружу только `operation_id` и профиль.

pub mod api;
pub mod secret_store;
#[cfg(target_os = "linux")]
pub mod secret_store_linux;
#[cfg(target_os = "windows")]
pub mod secret_store_windows;
pub mod session;

pub use api::{AuthApi, ServerApi};
pub use session::{Profile, SessionActor};
