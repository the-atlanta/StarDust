//! Contract-золотые файлы (слаис 0, Step 7): детерминированная prost-
//! сериализация ключевых сообщений контракта сравнивается с hex в
//! `core/tests/golden/*.hex`. Изменение байтов = изменение контракта:
//! обновлять файлы только осознанно, вместе с proto-правкой.

use prost::Message;
use stardust_core::proto::{
    DiagnosticsSnapshot, ErrorInfo, ErrorKind, LogEntry, LogFilter, LogLevel, LogSource,
    ManifestState, ModChoiceInfo, ModChoicesResponse, OperationSnapshot, PendingCrashInfo,
    AchievementItem, FinishPasskeyLoginRequest, HealthStatus, PasskeyLoginOptions,
    PasskeyRegistrationOptions, Profile, SessionState, Settings,
    UpdateInfo as UpdateInfoProto, VersionInfo,
};

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn golden(name: &str) -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/");
    std::fs::read_to_string(format!("{path}{name}.hex"))
        .unwrap_or_else(|e| panic!("нет золотого файла {name}.hex: {e}"))
        .trim()
        .to_string()
}

#[test]
fn settings_matches_golden() {
    let msg = Settings {
        dynamic_color: true,
        legacy_design: true,
        animations: false,
        download_concurrency: 4,
        preload_disabled_mods: false,
        jvm_collector: "g1gc".to_string(),
        jvm_preset: "balanced".to_string(),
        jvm_custom_args: vec![],
        update_channel: "stable".to_string(),
        memory_mb: 0,
        java_provider: String::new(),
        java_custom_path: None,
        proxy_type: String::new(),
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("settings"));
}

#[test]
fn error_info_matches_golden() {
    let msg = ErrorInfo {
        kind: ErrorKind::CorruptState as i32,
        code: "settings.corrupt".to_string(),
        phase: "settings.load".to_string(),
        retryable: false,
        operation_id: None,
        debug_ref: Some("dbg-1".to_string()),
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("error_info"));
}

#[test]
fn log_entry_matches_golden() {
    let msg = LogEntry {
        timestamp_ms: 1_700_000_000_000,
        level: LogLevel::Info as i32,
        target: "core::logs".to_string(),
        message: "hello".to_string(),
        source: LogSource::Core as i32,
        operation_id: Some("op-1".to_string()),
        instance_key: None,
        session_id: Some("sess-1".to_string()),
        seq: 42,
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("log_entry"));
}

#[test]
fn log_filter_matches_golden() {
    let msg = LogFilter {
        min_level: Some(LogLevel::Warn as i32),
        source: Some(LogSource::Game as i32),
        query: Some("crash".to_string()),
        regex: false,
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("log_filter"));
}

#[test]
fn profile_matches_golden() {
    let msg = Profile {
        profile_id: "u1".to_string(),
        username: "Steve".to_string(),
        banned: false,
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("profile"));
}

#[test]
fn session_state_matches_golden() {
    let msg = SessionState {
        authenticated: true,
        profile: Some(Profile {
            profile_id: "u1".to_string(),
            username: "Steve".to_string(),
            banned: false,
        }),
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("session_state"));
}

#[test]
fn manifest_state_matches_golden() {
    let msg = ManifestState {
        server_id: "srv1".to_string(),
        channel: "stable".to_string(),
        build_key: "buildA".to_string(),
        fetched_at_ms: 1_700_000_000_000,
        cache_age_ms: 60_000,
        offline: true,
        loader: "fabric".to_string(),
        mc_version: "1.21.1".to_string(),
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("manifest_state"));
}

#[test]
fn mod_choices_response_matches_golden() {
    let msg = ModChoicesResponse {
        generation: 3,
        choices: vec![ModChoiceInfo {
            optional: false,
            display_name: String::new(),
            version: String::new(),
            mod_id: "sodium".to_string(),
            path: "mods/sodium.jar".to_string(),
            enabled: true,
            present: false,
            size_bytes: None,
            description: String::new(),
            icon_png: Vec::new(),
        }],
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("mod_choices_response"));
}

#[test]
fn pending_crash_info_matches_golden() {
    let msg = PendingCrashInfo {
        crash_id: "crash-1".to_string(),
        fingerprint: "fp123".to_string(),
        state: "queued".to_string(),
        attempts: 2,
        created_at_ms: 1_700_000_000_000,
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("pending_crash_info"));
}

#[test]
fn diagnostics_snapshot_matches_golden() {
    let msg = DiagnosticsSnapshot {
        pending_crashes: 2,
        pending_sessions: 1,
        telemetry_queue: 5,
        degraded_secret_events: 1,
        server_status: None,
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("diagnostics_snapshot"));
}

#[test]
fn update_info_matches_golden() {
    let msg = UpdateInfoProto {
        version: "2.0.0".to_string(),
        channel: "stable".to_string(),
        sha256: "ab12".to_string(),
        size: 100,
        mandatory: true,
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("update_info"));
}

#[test]
fn operation_snapshot_matches_golden() {
    let msg = OperationSnapshot {
        operation_id: "op-1".to_string(),
        state: "running".to_string(),
        phase: "settings.patch".to_string(),
        progress: 0.5,
        seq: 7,
        error: None,
        warnings: vec![],
        downloaded_bytes: None,
        total_bytes: None,
        eta_secs: None,
        hint: None,
        challenge_id: None,
    };
    assert_eq!(to_hex(&msg.encode_to_vec()), golden("operation_snapshot"));
}

#[test]
fn operation_snapshot_progress_bytes_roundtrip() {
    let decoded = OperationSnapshot {
        operation_id: "op-2".to_string(),
        state: "running".to_string(),
        phase: "sync.downloading".to_string(),
        progress: 0.45,
        seq: 42,
        error: None,
        warnings: vec![],
        downloaded_bytes: Some(512),
        total_bytes: Some(1024),
        eta_secs: Some(3),
        hint: Some("Подтвердите вход в Telegram".to_string()),
        challenge_id: Some("reset-1".to_string()),
    };
    let bytes = decoded.encode_to_vec();
    let back = OperationSnapshot::decode(&bytes[..]).expect("decode");
    assert_eq!(back.downloaded_bytes, Some(512));
    assert_eq!(back.total_bytes, Some(1024));
    assert_eq!(back.eta_secs, Some(3));
    assert_eq!(back.hint.as_deref(), Some("Подтвердите вход в Telegram"));
    assert_eq!(back.challenge_id.as_deref(), Some("reset-1"));
}

#[test]
fn version_info_demo_mode_roundtrip() {
    let demo = VersionInfo {
        core: "0.1.0".to_string(),
        protocol: "1".to_string(),
        demo_mode: Some(true),
    };
    let back = VersionInfo::decode(&demo.encode_to_vec()[..]).expect("decode");
    assert_eq!(back.demo_mode, Some(true));

    let prod = VersionInfo {
        core: "0.1.0".to_string(),
        protocol: "1".to_string(),
        demo_mode: None,
    };
    let back = VersionInfo::decode(&prod.encode_to_vec()[..]).expect("decode");
    assert_eq!(back.demo_mode, None);
}

#[test]
fn achievement_item_roundtrip() {
    let item = AchievementItem {
        id: "end/dragon".to_string(),
        title: "Срази дракона".to_string(),
        description: "Убить дракона Края".to_string(),
        icon: "bird".to_string(),
        locked: true,
        hidden: true,
        progress_current: Some(2),
        progress_total: Some(5),
        reward_text: "Элитра".to_string(),
        category: "end".to_string(),
        unlocked_at: None,
        frame: "challenge".to_string(),
        tier: "challenge".to_string(),
        points: Some(5),
        color: "dark_purple".to_string(),
        icon_item: "minecraft:dragon_egg".to_string(),
        reward_xp: Some(500),
        reward_items: vec![stardust_core::proto::AchievementRewardItem {
            id: "minecraft:elytra".to_string(),
            count: 1,
            name: String::new(),
        }],
    };
    let back = AchievementItem::decode(&item.encode_to_vec()[..]).expect("decode");
    assert_eq!(back, item);
}

#[test]
fn health_status_safe_to_stop_roundtrip() {
    let health = HealthStatus {
        serving: true,
        version: "0.1.0".to_string(),
        secret_store_strength: 0,
        busy_operations: vec!["sync".to_string()],
        degraded_reason: String::new(),
        safe_to_stop: false,
        active_operations: 2,
        sync_operations: 1,
        launch_operations: 1,
        update_operations: 0,
        game_running: true,
    };
    let back = HealthStatus::decode(&health.encode_to_vec()[..]).expect("decode");
    assert_eq!(back, health);
}

#[test]
fn passkey_messages_roundtrip() {
    let reg = PasskeyRegistrationOptions {
        challenge: "c".to_string(),
        rp_id: "localhost".to_string(),
        rp_name: "Stardust".to_string(),
        user_id: "u1".to_string(),
        user_name: "DemoPlayer".to_string(),
        user_handle: vec![1, 2, 3],
    };
    let back = PasskeyRegistrationOptions::decode(&reg.encode_to_vec()[..]).expect("decode");
    assert_eq!(back, reg);

    let login = PasskeyLoginOptions {
        challenge: "c2".to_string(),
        rp_id: "localhost".to_string(),
        allow_credential_ids: vec!["cred-1".to_string()],
    };
    let back = PasskeyLoginOptions::decode(&login.encode_to_vec()[..]).expect("decode");
    assert_eq!(back, login);

    let finish = FinishPasskeyLoginRequest {
        operation_id: "op-1".to_string(),
        credential_id: "cred-1".to_string(),
        assertion: vec![9, 9],
        user_handle: vec![7],
    };
    let back = FinishPasskeyLoginRequest::decode(&finish.encode_to_vec()[..]).expect("decode");
    assert_eq!(back, finish);
}
