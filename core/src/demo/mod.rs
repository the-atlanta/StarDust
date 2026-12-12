//! Demo-режим ядра: все RPC отдают фикстуры вместо реального сервера/
//! игры (направление владелицы: клиент всегда ходит в ядро, моки из
//! лаунчеров переезжают сюда). Включение — только env
//! `STARDUST_DEMO_MODE=1` (wire читает на старте); в сеть и секреты
//! demo не ходит никогда.

pub mod account;
pub mod achievements;
pub mod assets;
pub mod auth;
pub mod community;
pub mod diagnostics;
pub mod logs;
pub mod map;
pub mod minecraft;
pub mod modpack;

#[cfg(test)]
mod tests;

use std::pin::Pin;
use std::sync::Arc;

use futures_util::Stream;
use tonic::{Response, Status};

use crate::operations::OperationRegistry;
use crate::proto::OperationSnapshot;
use crate::services::error_map::{domain_to_status, snapshot_to_proto};

pub const DEMO_USERNAME: &str = "DemoPlayer";
pub const DEMO_PROFILE_ID: &str = "demo-profile-0001";
pub const DEMO_TIMESTAMP_MS: i64 = 1_700_000_000_000;

/// Регистрирует демо-операцию и асинхронно доводит её до succeeded —
/// клиент видит тот же жизненный цикл, что и у настоящих RPC.
pub fn start_demo_operation(registry: &Arc<OperationRegistry>, kind: &str, done_phase: &'static str) -> String {
    let operation_id = registry.register(kind);
    registry.set_phase(&operation_id, done_phase, 1.0);
    let reg = registry.clone();
    let op = operation_id.clone();
    tokio::spawn(async move {
        // Фикстурный прогресс с байтами/ETA для клиентских превью:
        // две выборки дают EMA-скорость в реестре → eta_secs появится.
        reg.set_progress(&op, done_phase, 0.5, Some(256), Some(1024));
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        reg.set_progress(&op, done_phase, 1.0, Some(1024), Some(1024));
        reg.finish(&op, "succeeded", None);
    });
    operation_id
}

pub type OperationStream = Pin<Box<dyn Stream<Item = Result<OperationSnapshot, Status>> + Send>>;

pub fn subscribe_operation_stream(
    registry: &Arc<OperationRegistry>,
    operation_id: &str,
    from_seq: u64,
) -> Result<Response<OperationStream>, Status> {
    let rx = registry.subscribe(operation_id, from_seq).map_err(domain_to_status)?;
    let stream = futures_util::stream::unfold(rx, |mut receiver| async move {
        receiver.recv().await.map(|snap| (Ok(snapshot_to_proto(&snap)), receiver))
    });
    Ok(Response::new(Box::pin(stream)))
}
