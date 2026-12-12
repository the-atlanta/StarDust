use super::proto::{ModChoiceInfo, ModChoicesResponse};
use super::*;

#[test]
fn only_mod_jars_are_mods_and_install_follows_presence() {
    let choice = |path: &str, enabled, present| ModChoiceInfo {
        optional: true,
        display_name: String::new(),
        version: String::new(),
        mod_id: path.into(),
        path: path.into(),
        enabled,
        present,
        description: String::new(),
        size_bytes: None, icon_png: Default::default()
    };
    let mods = build_data::mods_from(ModChoicesResponse {
        generation: 1,
        choices: vec![
            choice("mods/a.jar", true, true),
            choice("mods/b.jar", false, false),
            choice("config/c.toml", true, false),
        ],
    });
    assert_eq!(mods.len(), 2);
    let mut state = CoreState { mods: Some(mods), ..CoreState::default() };
    assert!(state.installed());
    state.mods.as_mut().unwrap()[1].enabled = true;
    assert!(!state.installed());
}

#[test]
fn memory_setting_beats_custom_arg_and_preset() {
    let mut state = CoreState {
        memory_mb_setting: 6144,
        jvm_custom_args: vec!["-Xmx2048m".into()],
        jvm_preset: Some("performance".into()),
        ..CoreState::default()
    };
    assert_eq!(state.memory_mb(), Some(6144));
    state.memory_mb_setting = 0;
    assert_eq!(state.memory_mb(), Some(2048));
    state.jvm_custom_args.clear();
    assert_eq!(state.memory_mb(), Some(8192));
    state.jvm_preset = Some("balanced".into());
    assert_eq!(state.memory_mb(), Some(4096));
    state.jvm_preset = None;
    assert_eq!(state.memory_mb(), None);
}

#[test]
fn content_keeps_pack_folders_with_paths() {
    let choice = |path: &str| ModChoiceInfo {
        optional: false,
        display_name: String::new(),
        version: String::new(),
        mod_id: path.into(),
        path: path.into(),
        enabled: true,
        present: true,
        description: String::new(),
        size_bytes: Some(42), icon_png: Default::default()
    };
    let content = build_data::content_from(ModChoicesResponse {
        generation: 1,
        choices: vec![choice("mods/a.jar"), choice("shaderpacks/w.zip"), choice("resourcepacks/p.zip")],
    });
    assert_eq!(content.len(), 3);
    assert!(content[0].is_mod_jar());
    assert_eq!(content[1].folder(), "shaderpacks");
    assert_eq!(content[1].file_name(), "w.zip");
    assert_eq!(content[1].size_bytes, Some(42));
    assert_eq!(content[2].folder(), "resourcepacks");
}

#[test]
fn generation_grows_only_on_change() {
    let shared = Shared::default();
    shared.update(|s| s.link = LinkStatus::Connecting);
    assert_eq!(shared.generation.load(Ordering::SeqCst), 0);
    shared.update(|s| s.link = LinkStatus::Up);
    assert_eq!(shared.generation.load(Ordering::SeqCst), 1);
}

/// Живая проверка записи настроек (память/провайдер Java/прокси):
/// только против СВОЕГО ядра (STARDUST_GRPC_ADDR на временный инстанс):
/// STARDUST_GRPC_ADDR=127.0.0.1:47699 cargo test -p stardust-gpui probe_settings_write -- --ignored --nocapture
#[test]
#[ignore]
fn probe_settings_write() {
    let link = CoreLink::start();
    std::thread::sleep(std::time::Duration::from_secs(6));
    link.send(Command::SetMemory(6144));
    link.send(Command::SetJavaProvider("temurin".into()));
    link.send(Command::SetProxy("system".into()));
    std::thread::sleep(std::time::Duration::from_secs(4));
    let s = link.state();
    println!("memory={} provider={:?} proxy={:?} error={:?}", s.memory_mb_setting, s.java_provider, s.proxy_type, s.action_error);
    assert_eq!(s.memory_mb_setting, 6144);
    assert_eq!(s.java_provider.as_deref(), Some("temurin"));
    assert_eq!(s.proxy_type.as_deref(), Some("system"));
}

/// Живая проверка против запущенного ядра, только чтение:
/// cargo test -p stardust-gpui probe_live -- --ignored --nocapture
#[test]
#[ignore]
fn probe_live() {
    let link = CoreLink::start();
    std::thread::sleep(std::time::Duration::from_secs(25));
    let s = link.state();
    println!("link={:?} core={} protocol={}", s.link, s.version, s.protocol);
    println!("authenticated={} telegram={:?}", s.user().is_some(), s.telegram_linked);
    println!("manifest={:?} error={:?}", s.manifest, s.manifest_error);
    println!(
        "mods={:?} installed={}",
        s.mods.as_ref().map(|m| (m.len(), m.iter().filter(|m| m.enabled).count())),
        s.installed()
    );
    println!("server online={:?} players={:?}/{:?} ping={:?}", s.server.online, s.server.players, s.server.max_players, s.server.ping_ms);
    println!("game={:?} phase={:?}", s.game.state, s.game.phase);
    println!("skin={:?}", s.skin.as_ref().map(|k| (k.png.len(), k.slim, k.cape_png.is_some())));
    println!("playtime={:?} java={:?}", s.playtime_seconds, s.java.as_ref().map(|j| (j.ready, &j.vendor, j.major)));
    println!(
        "content={:?} memory_mb={:?} (setting {}) provider={:?} proxy={:?} data_dir={:?}",
        s.content.as_ref().map(|c| (c.len(), c.iter().filter(|m| m.folder() == "shaderpacks").count(), c.iter().filter(|m| m.folder() == "resourcepacks").count())),
        s.memory_mb(),
        s.memory_mb_setting,
        s.java_provider,
        s.proxy_type,
        s.data_dir
    );
    println!(
        "java_list={:?} packs={:?} crashes={:?}",
        s.java_list.as_ref().map(|l| l.len()),
        s.packs.as_ref().map(|p| (p.iter().filter(|f| f.kind == "shaderpacks").count(), p.iter().filter(|f| f.kind == "resourcepacks").count())),
        s.extras.crashes.as_ref().map(|c| c.as_ref().map(|v| v.len()))
    );
    println!("logs={}", link.logs().1);
}
