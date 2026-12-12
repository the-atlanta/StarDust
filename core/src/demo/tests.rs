use super::auth::DemoAuthService;
use super::diagnostics::DemoDiagnosticsService;
use super::map::DemoMapService;
use super::minecraft::DemoMinecraftService;
use super::modpack::DemoModpackService;
use super::{DEMO_PROFILE_ID, DEMO_USERNAME};
use crate::operations::OperationRegistry;
use crate::paths::DataPaths;
use crate::ports::SystemIdGen;
use crate::proto::auth_service_server::AuthService as _;
use crate::proto::diagnostics_service_server::DiagnosticsService as _;
use crate::proto::map_service_server::MapService as _;
use crate::proto::minecraft_service_server::MinecraftService as _;
use crate::proto::modpack_service_server::ModpackService as _;
use crate::proto::{
    CredentialsRequest, Empty, GetInstanceRequest, GetMapEndpointRequest, LaunchRequest,
    SetModEnabledRequest,
};
use std::path::PathBuf;
use std::sync::Arc;
use tonic::Request;

fn registry() -> Arc<OperationRegistry> {
    Arc::new(OperationRegistry::new(Arc::new(SystemIdGen)))
}

#[tokio::test]
async fn demo_auth_session_and_login_operation() {
    let auth = DemoAuthService::new(registry());
    let session = auth.get_session(Request::new(Empty {})).await.unwrap().into_inner();
    assert!(session.authenticated);
    let profile = session.profile.expect("demo profile");
    assert_eq!(profile.username, DEMO_USERNAME);
    assert_eq!(profile.profile_id, DEMO_PROFILE_ID);

    let started = auth
        .login(Request::new(CredentialsRequest {
            username: "anyone".to_string(),
            password: "whatever".to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(!started.operation_id.is_empty());
}

#[tokio::test]
async fn demo_modpack_choices_toggle_and_generation() {
    let modpack = DemoModpackService::new(registry());
    let req = || {
        Request::new(GetInstanceRequest {
            server_id: "demo".to_string(),
            build_key: "demo-build".to_string(),
            loader: "fabric".to_string(),
            channel: "stable".to_string(),
        })
    };
    let first = modpack.get_mod_choices(req()).await.unwrap().into_inner();
    assert_eq!(first.choices.len(), 3);
    let gen = first.generation;

    let toggled = modpack
        .set_mod_enabled(Request::new(SetModEnabledRequest {
            server_id: "demo".to_string(),
            build_key: "demo-build".to_string(),
            loader: "fabric".to_string(),
            mod_id: "voxy".to_string(),
            enabled: false,
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(toggled.generation, gen + 1);

    let after = modpack.get_mod_choices(req()).await.unwrap().into_inner();
    let voxy = after.choices.iter().find(|c| c.mod_id == "voxy").unwrap();
    assert!(!voxy.enabled);
}

#[tokio::test]
async fn demo_minecraft_launch_and_cancel_cycle() {
    let minecraft = DemoMinecraftService::new(registry());
    let launch_req = || {
        Request::new(LaunchRequest {
            server_id: "demo".to_string(),
            build_key: "demo-build".to_string(),
            loader: "fabric".to_string(),
            channel: "stable".to_string(),
        })
    };
    let idle = minecraft.get_game_state(Request::new(Empty {})).await.unwrap().into_inner();
    assert_eq!(idle.state, "idle");

    let started = minecraft.launch(launch_req()).await.unwrap().into_inner();
    let running = minecraft.get_game_state(Request::new(Empty {})).await.unwrap().into_inner();
    assert_eq!(running.state, "running");
    assert_eq!(running.pid, 424242);

    let java = minecraft.get_java_state(Request::new(Empty {})).await.unwrap().into_inner();
    assert!(java.ready);
    assert_eq!(java.major, 21);

    minecraft
        .cancel_launch(Request::new(crate::proto::CancelLaunchRequest {
            operation_id: started.operation_id,
        }))
        .await
        .unwrap();
    let idle_again = minecraft.get_game_state(Request::new(Empty {})).await.unwrap().into_inner();
    assert_eq!(idle_again.state, "idle");
}

#[tokio::test]
async fn demo_diagnostics_snapshot_and_map_disabled() {
    let diagnostics = DemoDiagnosticsService::new(DataPaths::new(PathBuf::from("/tmp/stardust-demo-test")));
    let snapshot = diagnostics
        .get_diagnostics_snapshot(Request::new(Empty {}))
        .await
        .unwrap()
        .into_inner();
    let status = snapshot.server_status.expect("demo server_status");
    assert_eq!(status.ping_ms, Some(42));
    assert_eq!(status.players_online, Some(7));

    let map = DemoMapService;
    let endpoint = map
        .get_map_endpoint(Request::new(GetMapEndpointRequest {}))
        .await
        .unwrap()
        .into_inner();
    assert!(!endpoint.enabled);
    assert_eq!(endpoint.unavailable_reason, "map.demo_mode");
}

#[tokio::test]
async fn demo_achievements_full_dataset() {
    use crate::proto::achievements_service_server::AchievementsService as _;
    use crate::proto::{AchievementsSource, GetAchievementsRequest};

    let service = super::achievements::DemoAchievementsService::default();
    let response = service
        .get_achievements(Request::new(GetAchievementsRequest {}))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.source, AchievementsSource::Demo as i32);
    assert!(response.unavailable_reason.is_empty());
    assert_eq!(response.items.len(), 1205, "весь датасет blazeandcave");
    assert!(
        response.items.iter().all(|i| i.id.starts_with("blazeandcave:")),
        "только blazeandcave"
    );
    assert!(response.items.iter().any(|i| i.locked), "есть locked");
    assert!(response.items.iter().any(|i| i.hidden), "есть hidden");
    assert!(response.items.iter().any(|i| !i.locked && i.unlocked_at.is_some()), "есть unlocked");
    assert!(response.items.iter().any(|i| i.progress_total.is_some()), "есть прогресс");
    assert!(
        response.items.iter().any(|i| i.reward_items.iter().any(|r| r.id.contains("elytra"))),
        "есть reward_items с элитрой"
    );
    assert!(
        response.items.iter().all(|i| !i.tier.is_empty() && !i.color.is_empty() && !i.frame.is_empty()),
        "tier/color/frame заполнены"
    );
    assert!(
        response.items.iter().any(|i| i.unlocked_at.is_some()),
        "unlocked_at у unlocked-части"
    );
}

#[tokio::test]
async fn demo_assets_skin_and_item_png_fixtures() {
    use crate::assets::png;
    use crate::proto::assets_service_server::AssetsService as _;
    use crate::proto::{AssetSource, GetItemIconRequest, GetPlayerSkinRequest, SkinModel};

    let service = super::assets::DemoAssetsService::default();
    let skin = service
        .get_player_skin(Request::new(GetPlayerSkinRequest {
            username: Some("DemoPlayer".to_string()),
            uuid: None,
            head_only: false,
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(skin.source, AssetSource::Demo as i32);
    assert_eq!(skin.model, SkinModel::Classic as i32);
    assert_eq!(&skin.skin_png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(png::png_dimensions(&skin.skin_png), Some((64, 64)));

    let head = service
        .get_player_skin(Request::new(GetPlayerSkinRequest {
            username: None,
            uuid: Some("00000000-0000-0000-0000-000000000001".to_string()),
            head_only: true,
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(png::png_dimensions(&head.skin_png), Some((8, 8)));

    let icon = service
        .get_item_icon(Request::new(GetItemIconRequest {
            version: "1.21.1".to_string(),
            item_id: "minecraft:diamond_sword".to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(&icon.png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(png::png_dimensions(&icon.png), Some((16, 16)));
    assert_eq!(icon.source, AssetSource::Demo as i32);
}

#[tokio::test]
async fn demo_passkey_login_flow_yields_session() {
    use crate::proto::{
        FinishPasskeyLoginRequest, StartPasskeyLoginRequest, StartPasskeyRegistrationRequest,
    };

    let auth = DemoAuthService::new(registry());
    let started = auth
        .start_passkey_registration(Request::new(StartPasskeyRegistrationRequest {
            username: DEMO_USERNAME.to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(!started.operation_id.is_empty());
    let reg_options = started.options.expect("options");
    assert_eq!(reg_options.rp_id, "localhost");
    assert_eq!(reg_options.user_handle, DEMO_PROFILE_ID.as_bytes());

    let login = auth
        .start_passkey_login(Request::new(StartPasskeyLoginRequest {}))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(login.options.expect("options").allow_credential_ids, vec!["demo-credential".to_string()]);

    let finished = auth
        .finish_passkey_login(Request::new(FinishPasskeyLoginRequest {
            operation_id: login.operation_id,
            credential_id: "demo-credential".to_string(),
            assertion: b"demo-assertion".to_vec(),
            user_handle: DEMO_PROFILE_ID.as_bytes().to_vec(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(!finished.operation_id.is_empty());

    let session = auth.get_session(Request::new(Empty {})).await.unwrap().into_inner();
    assert!(session.authenticated);
    assert_eq!(session.profile.expect("demo profile").username, DEMO_USERNAME);
}

#[tokio::test]
async fn demo_passwordless_remembers_entered_username() {
    use crate::proto::PasswordlessRequest;

    let auth = DemoAuthService::new(registry());
    auth.start_passwordless(Request::new(PasswordlessRequest {
        username: "Steve42".to_string(),
    }))
    .await
    .unwrap();
    let session = auth.get_session(Request::new(Empty {})).await.unwrap().into_inner();
    assert_eq!(session.profile.expect("profile").username, "Steve42");
}
