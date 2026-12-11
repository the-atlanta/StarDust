//! Чтение состояния ядра. Только читающие RPC.

use std::time::Duration;

use tonic::transport::Channel;
use tonic::{Code, Request, Status};

use super::proto::{self, *};
use super::*;

pub(crate) fn request<T>(message: T, seconds: u64) -> Request<T> {
    let mut request = Request::new(message);
    request.set_timeout(Duration::from_secs(seconds));
    request
}

/// Текст ошибки ядра для пользователя.
pub(crate) fn error_text(status: &Status) -> String {
    if !status.message().is_empty() {
        return status.message().to_string();
    }
    match status.code() {
        Code::Unavailable | Code::DeadlineExceeded => "нет ответа".to_string(),
        code => format!("{code:?}"),
    }
}

/// Связь, версия, сессия, состояние игры.
pub(crate) async fn fast(shared: &Shared, channel: &Channel, address: &str) {
    let mut core = proto::core_service_client::CoreServiceClient::new(channel.clone());
    let version = match core.get_version(request(Empty {}, 3)).await {
        Ok(response) => response.into_inner(),
        Err(_) => {
            return down(shared, format!("Ядро недоступно ({address}). Запустите Stardust Core."));
        }
    };
    if version.demo_mode == Some(true) {
        return down(shared, "Ядро запущено в демо-режиме. Перезапустите его без демо.".into());
    }
    let mut auth = auth_service_client::AuthServiceClient::new(channel.clone());
    let session = auth.get_session(request(Empty {}, 3)).await.ok().map(|r| {
        let state = r.into_inner();
        let profile = state.profile.unwrap_or_default();
        Session {
            authenticated: state.authenticated,
            username: profile.username,
            profile_id: profile.profile_id,
            banned: profile.banned,
        }
    });
    let mut minecraft = minecraft_service_client::MinecraftServiceClient::new(channel.clone());
    let game = minecraft.get_game_state(request(Empty {}, 3)).await.ok().map(|r| {
        let game = r.into_inner();
        Game {
            state: game.state,
            phase: game.phase,
            progress: game.progress as f32,
            operation_id: game.operation_id.filter(|id| !id.is_empty()),
            error: game.error.map(|e| e.code),
            warnings: game.warnings,
        }
    });
    shared.update(|s| {
        s.link = LinkStatus::Up;
        s.version = version.core;
        s.protocol = version.protocol;
        // Смена пользователя: чужие данные не показываем.
        if s.session.as_ref().map(|v| &v.username) != session.as_ref().map(|v| &v.username) {
            s.skin = None;
            s.playtime_seconds = None;
            s.telegram_linked = None;
        }
        s.session = session;
        if let Some(game) = game {
            s.game = game;
        }
    });
}

/// Ядро пропало: прошлые данные не выдаём за текущие.
fn down(shared: &Shared, reason: String) {
    shared.update(|s| {
        let skin = s.skin.take();
        *s = CoreState { link: LinkStatus::Down(reason), skin, ..CoreState::default() };
    });
}

/// Сборка, моды, сервер, настройки, скин, наигранное время.
pub(crate) async fn slow(shared: &Shared, channel: &Channel) {
    server(shared, channel).await;
    super::news::poll(shared, channel).await;
    if shared.snapshot().user().is_some() {
        super::profile::poll(shared, channel).await;
    }
    extras(shared, channel).await;
    let user = shared.snapshot().user().map(|u| u.username.clone());
    if let Some(username) = user {
        player(shared, channel, &username).await;
    }
    super::build_data::build(shared, channel).await;
    super::extras::poll(shared, channel).await;
}

/// Ключ сборки до первого манифеста (как у macOS-клиента).
pub(crate) fn instance(manifest: Option<&Manifest>) -> GetInstanceRequest {
    let pick = |value: Option<&String>, fallback: &str| {
        value.filter(|v| !v.is_empty()).cloned().unwrap_or_else(|| fallback.to_string())
    };
    GetInstanceRequest {
        server_id: pick(manifest.map(|m| &m.server_id), "stardust"),
        build_key: pick(manifest.map(|m| &m.build_key), "main"),
        loader: pick(manifest.map(|m| &m.loader), "neoforge"),
        channel: pick(manifest.map(|m| &m.channel), "stable"),
    }
}

pub(crate) fn java_from(java: JavaState) -> Java {
    Java {
        ready: java.ready,
        vendor: java.vendor,
        major: java.major,
        path: java.path,
        cve_warning: java.cve_warning,
        version_string: java.version_string,
        source: java.source,
    }
}

async fn server(shared: &Shared, channel: &Channel) {
    let mut client = diagnostics_service_client::DiagnosticsServiceClient::new(channel.clone());
    let Ok(snapshot) = client.get_diagnostics_snapshot(request(Empty {}, 15)).await else {
        return shared.update(|s| s.server = ServerInfo::default());
    };
    let info = snapshot.into_inner().server_status.unwrap_or_default();
    shared.update(|s| {
        s.server = ServerInfo {
            online: info.online,
            ping_ms: info.ping_ms.and_then(|v| u32::try_from(v).ok()),
            players: info.players_online.and_then(|v| u32::try_from(v).ok()),
            max_players: info.players_max.and_then(|v| u32::try_from(v).ok()),
            player_names: info.player_names,
        }
    });
}

async fn extras(shared: &Shared, channel: &Channel) {
    let mut settings = settings_service_client::SettingsServiceClient::new(channel.clone());
    if let Ok(value) = settings.get_settings(request(Empty {}, 3)).await {
        let settings = value.into_inner();
        shared.update(|s| {
            s.animations = Some(settings.animations);
            s.jvm_preset = Some(settings.jvm_preset);
            s.jvm_custom_args = settings.jvm_custom_args;
            s.memory_mb_setting = settings.memory_mb;
            s.java_provider = Some(settings.java_provider);
            s.java_custom_path = settings.java_custom_path;
            s.proxy_type = Some(settings.proxy_type);
        });
    }
    let mut minecraft = minecraft_service_client::MinecraftServiceClient::new(channel.clone());
    if let Ok(value) = minecraft.get_java_state(request(Empty {}, 15)).await {
        let java = value.into_inner();
        shared.update(|s| s.java = Some(java_from(java)));
    }
    if let Ok(value) = minecraft.list_java_runtimes(request(Empty {}, 15)).await {
        let list: Vec<Java> = value.into_inner().runtimes.into_iter().map(java_from).collect();
        shared.update(|s| s.java_list = Some(list));
    }
    let mut diagnostics = diagnostics_service_client::DiagnosticsServiceClient::new(channel.clone());
    if let Ok(value) = diagnostics.get_support_bundle_info(request(Empty {}, 5)).await {
        let info = value.into_inner();
        shared.update(|s| {
            s.core_log_path = Some(info.core_log_path);
            if !info.data_dir.is_empty() {
                s.data_dir = Some(info.data_dir);
            }
        });
    }
}

async fn player(shared: &Shared, channel: &Channel, username: &str) {
    let mut auth = auth_service_client::AuthServiceClient::new(channel.clone());
    if let Ok(value) = auth.get_account_info(request(Empty {}, 10)).await {
        let linked = value.into_inner().telegram_linked;
        shared.update(|s| s.telegram_linked = Some(linked));
    }
    if shared.snapshot().skin.is_none() {
        let mut assets = assets_service_client::AssetsServiceClient::new(channel.clone())
            .max_decoding_message_size(8 << 20);
        let message = GetPlayerSkinRequest {
            username: Some(username.to_string()),
            uuid: None,
            head_only: false,
        };
        if let Ok(value) = assets.get_player_skin(request(message, 15)).await {
            let skin = value.into_inner();
            if skin.source() != AssetSource::Demo && !skin.skin_png.is_empty() {
                let slim = match skin.model() {
                    SkinModel::Slim => Some(true),
                    SkinModel::Classic => Some(false),
                    SkinModel::Unspecified => None,
                };
                let skin = std::sync::Arc::new(Skin {
                    png: skin.skin_png,
                    slim,
                    cape_png: skin.cape_png.filter(|c| !c.is_empty()),
                });
                shared.update(|s| s.skin = Some(skin));
            }
        }
    }
    let mut stats = server_stats_service_client::ServerStatsServiceClient::new(channel.clone());
    if let Ok(value) = stats.get_leaderboards(request(Empty {}, 15)).await {
        // Своё время известно, только если игрок есть в таблице.
        let mine = value
            .into_inner()
            .playtime
            .into_iter()
            .find(|e| e.username.eq_ignore_ascii_case(username))
            .map(|e| e.value);
        shared.update(|s| s.playtime_seconds = mine);
    }
}
