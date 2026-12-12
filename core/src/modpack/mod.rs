//! Modpack-домен: манифест per-instance, чистый планировщик синка и
//! актор выборов (choices/профиль). Синк-исполнитель — Task 3b.

pub mod actor;
pub mod icons;
pub mod jar_meta;
pub mod executor;
pub mod manifest;
pub mod planner;
pub mod sha_index;

use std::sync::Arc;

/// Связка для сервисов и CoreDeps: актор выборов + fetcher манифестов.
pub struct ModpackCore {
    pub actor: actor::GameDirActor,
    pub fetcher: Arc<manifest::ManifestFetcher>,
}
