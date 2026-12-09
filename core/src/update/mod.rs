//! Подписанный канал обновлений: проверка подписи/хэша в приватном
//! staging, smoke, install с rollback. Legacy-режим честно Unsupported.

pub mod actor;
pub mod channel;
pub mod staging;

pub use actor::{UpdateActor, UpdateDeps, UpdateInfo, UpdateMode, UpdateState};
