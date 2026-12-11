//! История крашей и аватарки игроков онлайн.

use std::collections::BTreeMap;
use std::sync::Arc;

use tonic::transport::Channel;

use super::poll::{error_text, request};
use super::proto::*;
use super::*;

/// Одна запись истории крашей из ядра.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct CrashEntry {
    pub status: String,
    pub text: String,
    pub severity: String,
    pub summary: String,
    pub source: String,
    pub recorded_at_ms: i64,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Extras {
    /// Записи истории крашей; None, пока ядро не ответило.
    pub crashes: Option<Result<Vec<CrashEntry>, String>>,
    /// Причина частичной недоступности истории ("crash_history.local_only" и т.п.).
    pub crashes_reason: Option<String>,
    /// PNG лица по нику.
    pub avatars: BTreeMap<String, Arc<Vec<u8>>>,
}

pub(crate) async fn poll(shared: &Shared, channel: &Channel) {
    let mut diagnostics = diagnostics_service_client::DiagnosticsServiceClient::new(channel.clone());
    let response = diagnostics.get_crash_analysis_history(request(Empty {}, 10)).await;
    shared.update(|s| match response {
        Ok(value) => {
            let history = value.into_inner();
            let reason = (!history.unavailable_reason.is_empty()).then(|| history.unavailable_reason);
            s.extras.crashes = Some(Ok(history
                .entries
                .into_iter()
                .map(|e| CrashEntry {
                    status: e.status,
                    text: e.text,
                    severity: e.severity,
                    summary: e.summary,
                    source: e.source,
                    recorded_at_ms: e.recorded_at_ms,
                })
                .collect()));
            s.extras.crashes_reason = reason;
        }
        Err(status) => {
            s.extras.crashes = Some(Err(error_text(&status)));
            s.extras.crashes_reason = None;
        }
    });
    let state = shared.snapshot();
    let mut stats = server_stats_service_client::ServerStatsServiceClient::new(channel.clone());
    for name in state.server.player_names.iter().filter(|n| !state.extras.avatars.contains_key(*n)) {
        let message = GetPlayerAvatarRequest { username: name.clone() };
        if let Ok(value) = stats.get_player_avatar(request(message, 10)).await {
            let png = value.into_inner().png;
            if !png.is_empty() {
                shared.update(|s| {
                    s.extras.avatars.insert(name.clone(), Arc::new(png));
                });
            }
        }
    }
}
