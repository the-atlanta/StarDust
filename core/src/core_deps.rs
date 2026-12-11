//! `CoreDeps` (вынесено из `lib.rs`, лимит 300 строк).

use std::sync::Arc;

use crate::auth::session::SessionActor;
use crate::backend;
use crate::diagnostics::CrashCollector;
use crate::java::resolver::JavaResolver;
use crate::logs::LogHub;
use crate::minecraft::launch::LaunchActor;
use crate::modpack::ModpackCore;
use crate::operations::OperationRegistry;
use crate::ports::secret::SecretStore;
use crate::settings::SettingsActor;

/// Зависимости демона: актор настроек, реестр операций, секрет-стор.
/// Следующие слайсы добавляют поля аддитивно.
pub struct CoreDeps {
    pub settings: SettingsActor,
    pub registry: Arc<OperationRegistry>,
    pub secret_store: Arc<dyn SecretStore>,
    pub logs: Arc<LogHub>,
    pub auth: SessionActor,
    pub modpack: Arc<ModpackCore>,
    pub launch: LaunchActor,
    pub java: Arc<JavaResolver>,
    pub diagnostics: Arc<CrashCollector>,
    pub update: crate::update::actor::UpdateActor,
    pub paths: crate::paths::DataPaths,
    pub map: Arc<crate::map::MapProxy>,
    pub backend: Arc<backend::BackendClient>,
    pub server_url: String,
    /// Auth-сервер: там лежат скины и плащи аккаунтов.
    pub auth_url: String,
    pub server_api_legacy: bool,
    /// Demo-режим (`STARDUST_DEMO_MODE=1` в wire): Auth/Modpack/Minecraft/
    /// Logs/Diagnostics/Map отдают фикстуры, сеть не дёргается.
    pub demo_mode: bool,
}
