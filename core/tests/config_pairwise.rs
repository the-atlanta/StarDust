//! Pairwise-матрица JVM-args (Task 4 Step 3, TESTING §9): оси
//! major {17,21,25} × loader {fabric,neoforge} × collector {4} × preset {3}.
//! Полный перебор 72 комбинаций покрывает все пары (и тройки) осей;
//! на каждой проверяются инварианты build_jvm_args.

use std::path::PathBuf;

use stardust_core::java::args::{
    build_jvm_args, GcCollector, JvmArgPolicy, JvmPreset,
};
use stardust_core::java::args::jvm_arg_policy_floor;
use stardust_core::loaders::{FABRIC_MAIN_CLASS, NEOFORGE_MAIN_CLASS};

#[test]
fn pairwise_jvm_args_matrix_invariants() {
    let majors = [17u32, 21, 25];
    let loaders = [
        ("fabric", FABRIC_MAIN_CLASS),
        ("neoforge", NEOFORGE_MAIN_CLASS),
    ];
    let collectors = [
        GcCollector::G1Gc,
        GcCollector::ZGc,
        GcCollector::Shenandoah,
        GcCollector::Parallel,
    ];
    let presets = [
        JvmPreset::Balanced,
        JvmPreset::Performance,
        JvmPreset::MemorySaver,
    ];
    let policy = jvm_arg_policy_floor();
    let cases = majors.len() * loaders.len() * collectors.len() * presets.len();
    assert_eq!(cases, 72);
    let mut checked = 0usize;
    for major in majors {
        for (_loader_name, main_class) in &loaders {
            for collector in &collectors {
                for preset in &presets {
                    let custom = vec!["-Xss1m".to_string()];
                    let game = vec!["--username".to_string(), "Steve".to_string()];
                    let input = stardust_core::java::args::BuildArgsInput {
                        major,
                        collector: *collector,
                        preset: *preset,
                        memory_mb: 0,
                        proxy_type: "none",
                        custom_args: &custom,
                        policy: &policy,
                        classpath: vec![PathBuf::from("libs/a.jar")],
                        natives_path: PathBuf::from("natives"),
                        extra_jvm: &[],
                        authlib_injector: None,
                        main_class: main_class.to_string(),
                        game_args: &game,
                    };
                    let args = build_jvm_args(&input)
                        .unwrap_or_else(|e| panic!("major={major} collector={collector:?} preset={preset:?}: {e:?}"));
                    // Ровно один GC-флаг и он совпадает с коллектором.
                    let gc_flags: Vec<&String> = args
                        .iter()
                        .filter(|a| a.starts_with("-XX:+Use") && a.ends_with("GC"))
                        .collect();
                    assert_eq!(gc_flags.len(), 1, "args={args:?}");
                    assert_eq!(gc_flags[0], collector.jvm_flag());
                    // -Xmx пресета, -Xms пресета.
                    assert!(args.iter().any(|a| a == &format!("-Xmx{}m", preset.xmx_mb())));
                    assert!(args.iter().any(|a| a == &format!("-Xms{}m", preset.xms_mb())));
                    // Нет запрещённых токенов пола политики.
                    for forbidden in ["-javaagent", "-agentlib", "-agentpath", "-Xbootclasspath"] {
                        assert!(
                            !args.iter().any(|a| a.starts_with(forbidden)),
                            "запрещённый токен {forbidden} в {args:?}"
                        );
                    }
                    // custom — аргументы JVM: стоят до main class.
                    let pos = |needle: &str| args.iter().position(|a| a == needle).unwrap();
                    assert!(pos("-Xss1m") < pos(main_class));
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 72);
    let _ = JvmArgPolicy::default();
}

/// Pairwise-оси второго уровня (Task 7 Step 6): источник логов × Java major ×
/// прокси-доступность × online/offline. Все комбинации проходят
/// build_jvm_args + plan() без паник; инварианты аргументов и плана держатся.
#[test]
fn pairwise_source_major_proxy_online_axes() {
    use stardust_core::logs::LogSourceDomain;
    use stardust_core::modpack::manifest::{LoaderKindDomain, Manifest};
    use stardust_core::modpack::planner::{plan, IndexView, ModChoices, PlanAction};
    use std::collections::BTreeSet;

    let sources = [
        LogSourceDomain::Core,
        LogSourceDomain::Game,
        LogSourceDomain::Installer,
    ];
    let majors = [17u32, 21, 25];
    let collectors = [
        GcCollector::G1Gc,
        GcCollector::ZGc,
        GcCollector::Shenandoah,
        GcCollector::Parallel,
    ];
    let presets = [
        JvmPreset::Balanced,
        JvmPreset::Performance,
        JvmPreset::MemorySaver,
    ];
    let policy = jvm_arg_policy_floor();
    let manifest: Manifest = serde_json::from_value(serde_json::json!({
        "server_id": "s1", "channel": "stable", "build_key": "b1",
        "build_name": "Pack", "mc_version": "1.21.1", "loader": "fabric",
        "files": [{
            "mod_id": "moda", "path": "mods/a.jar", "size": 10,
            "url": "https://cdn.example/mods/a.jar", "blake3": "h1",
            "side": "both", "optional": true, "enabled_by_default": true,
            "overwrite": true,
        }],
        "profiles": [], "cdn_hosts": ["cdn.example"],
        "external_mod_policy": "audit_only",
    }))
    .unwrap();
    assert_eq!(manifest.loader, LoaderKindDomain::Fabric);

    let mut combos = 0usize;
    for (si, source) in sources.iter().enumerate() {
        for major in majors {
            for proxy in [false, true] {
                for online in [false, true] {
                    let collector = collectors[(si + major as usize) % collectors.len()];
                    let preset = presets[(si + major as usize + proxy as usize) % presets.len()];
                    let mut custom: Vec<String> = vec!["-Xss1m".to_string()];
                    if proxy {
                        custom.push("-Dhttps.proxyHost=127.0.0.1".to_string());
                    }
                    let game = vec!["--username".to_string(), "Steve".to_string()];
                    let input = stardust_core::java::args::BuildArgsInput {
                        major,
                        collector,
                        preset,
                        memory_mb: 0,
                        proxy_type: "none",
                        custom_args: &custom,
                        policy: &policy,
                        classpath: vec![PathBuf::from("libs/a.jar")],
                        natives_path: PathBuf::from("natives"),
                        extra_jvm: &[],
                        authlib_injector: None,
                        main_class: FABRIC_MAIN_CLASS.to_string(),
                        game_args: &game,
                    };
                    let args = build_jvm_args(&input).unwrap_or_else(|e| {
                        panic!(
                            "source={source:?} major={major} proxy={proxy} online={online}: {e:?}"
                        )
                    });
                    let gc_count = args
                        .iter()
                        .filter(|a| a.starts_with("-XX:+Use") && a.ends_with("GC"))
                        .count();
                    assert_eq!(gc_count, 1, "args={args:?}");
                    assert!(args.iter().any(|a| a == &format!("-Xmx{}m", preset.xmx_mb())));
                    if proxy {
                        assert!(args.iter().any(|a| a.contains("proxyHost")), "args={args:?}");
                    }
                    // plan(): чистая функция — online/offline не меняет применимость
                    // (синк офлайн не работает, но план строится одинаково валидно).
                    let actions = plan(
                        &manifest,
                        &ModChoices::default(),
                        &IndexView::new(),
                        &BTreeSet::new(),
                        true,
                    )
                    .unwrap();
                    assert!(
                        actions.iter().all(|a| !matches!(a, PlanAction::BlockConflict { .. })),
                        "действий блокировки в валидном плане быть не должно: {actions:?}"
                    );
                    combos += 1;
                }
            }
        }
    }
    assert_eq!(combos, 3 * 3 * 2 * 2);
}
