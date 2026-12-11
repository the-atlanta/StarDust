use super::*;

fn policy() -> JvmArgPolicy {
    jvm_arg_policy_floor()
}

#[test]
fn custom_jvm_args_policy_rejects_javaagent() {
    let merged = merge_policy(Some(&policy()));
    for bad in [
        "-javaagent:/tmp/evil.jar".to_string(),
        "-agentpath:/tmp/evil.so".to_string(),
        "-XX:OnError=calc".to_string(),
    ] {
        let err = validate_jvm_args(&[bad.clone()], &merged).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidInput);
        assert_eq!(err.code, "java.policy_rejected", "arg={bad}");
    }
    // Серверная политика может запретить -Djava.library.path для кастомных.
    let server = JvmArgPolicy {
        forbidden_prefixes: vec!["-Djava.library.path".to_string()],
        ..JvmArgPolicy::default()
    };
    let merged = merge_policy(Some(&server));
    assert!(validate_jvm_args(&["-Djava.library.path=/x".to_string()], &merged).is_err());
    // 65 аргументов и >512 байт.
    let many: Vec<String> = (0..65).map(|i| format!("-Dk{i}=v")).collect();
    assert!(validate_jvm_args(&many, &merge_policy(None)).is_err());
    assert!(validate_jvm_args(&["a".repeat(513)], &merge_policy(None)).is_err());
    assert!(validate_jvm_args(&["-Xss1m".to_string()], &merge_policy(None)).is_ok());
}

#[test]
fn server_policy_cannot_remove_floor() {
    // «Смягчающая» серверная политика с пустыми запретами и большими лимитами
    // не снимает пол.
    let server = JvmArgPolicy {
        forbidden_prefixes: vec![],
        forbidden_exact: vec![],
        max_args: 10_000,
        max_arg_len: 10_000,
    };
    let merged = merge_policy(Some(&server));
    assert_eq!(merged.max_args, 64);
    assert_eq!(merged.max_arg_len, 512);
    assert!(JVM_ARG_POLICY_FLOOR_PREFIXES.contains(&"-javaagent"));
    assert!(
        validate_jvm_args(&["-javaagent:/tmp/x.jar".to_string()], &merged).is_err()
    );
}

#[test]
fn build_args_shape() {
    let custom = vec!["-Xss2m".to_string()];
    let game = vec!["--username".to_string(), "Steve".to_string()];
    let input = BuildArgsInput {
        major: 21,
        collector: GcCollector::ZGc,
        preset: JvmPreset::Performance,
        memory_mb: 0,
        proxy_type: "none",
        custom_args: &custom,
        policy: &policy(),
        classpath: vec![PathBuf::from("libs/a.jar"), PathBuf::from("libs/b.jar")],
        natives_path: PathBuf::from("natives"),
        extra_jvm: &[],
        authlib_injector: Some(PathBuf::from("authlib.jar")),
        main_class: "net.minecraft.client.main.Main".to_string(),
        game_args: &game,
    };
    let args = build_jvm_args(&input).unwrap();
    assert_eq!(args[0], "-Xms2048m");
    assert_eq!(args[1], "-Xmx8192m");
    assert_eq!(args[2], "-XX:+UseZGC");
    assert!(args.iter().any(|a| a == "-Djava.library.path=natives"));
    assert!(args.iter().any(|a| a == "-javaagent:authlib.jar"));
    let main_pos = args.iter().position(|a| a == "net.minecraft.client.main.Main").unwrap();
    assert_eq!(args[main_pos + 1], "--username");
    let custom_pos = args.iter().position(|a| a == "-Xss2m").unwrap();
    assert!(custom_pos < main_pos, "custom — аргументы JVM, до main class");
    // Ровно один GC-флаг.
    let gc_count = args
        .iter()
        .filter(|a| a.starts_with("-XX:+Use") && a.ends_with("GC"))
        .count();
    assert_eq!(gc_count, 1);
}

#[test]
fn build_args_rejects_forbidden_custom() {
    let custom = vec!["-javaagent:/tmp/evil.jar".to_string()];
    let input = BuildArgsInput {
        major: 21,
        collector: GcCollector::G1Gc,
        preset: JvmPreset::Balanced,
        memory_mb: 0,
        proxy_type: "none",
        custom_args: &custom,
        policy: &policy(),
        classpath: vec![],
        natives_path: PathBuf::from("natives"),
        extra_jvm: &[],
        authlib_injector: None,
        main_class: "Main".to_string(),
        game_args: &[],
    };
    let err = build_jvm_args(&input).unwrap_err();
    assert_eq!(err.code, "java.policy_rejected");
}

#[test]
fn explicit_memory_overrides_preset_and_caps_xms() {
    let input = BuildArgsInput {
        major: 21,
        collector: GcCollector::G1Gc,
        preset: JvmPreset::Performance,
        memory_mb: 6144,
        proxy_type: "builtin_socks",
        custom_args: &[],
        policy: &policy(),
        classpath: vec![],
        natives_path: PathBuf::from("natives"),
        extra_jvm: &[],
        authlib_injector: None,
        main_class: "Main".to_string(),
        game_args: &[],
    };
    let args = build_jvm_args(&input).unwrap();
    assert_eq!(args[0], "-Xms2048m", "Xms пресета не выше явного Xmx");
    assert_eq!(args[1], "-Xmx6144m", "явная память перекрывает пресет");
    assert!(args.iter().any(|a| a == "-DsocksProxyHost=assets.zeragorn.xyz"));
    assert!(args.iter().any(|a| a == "-DsocksProxyPort=1080"));
    assert!(args.iter().any(|a| a == "-Djava.net.useSystemProxies=false"));
}

#[test]
fn proxy_args_cover_all_modes() {
    assert!(proxy_jvm_args("system").contains(&"-Djava.net.useSystemProxies=true".to_string()));
    let builtin = proxy_jvm_args("builtin");
    assert!(builtin.contains(&"-Dhttps.proxyPort=3128".to_string()));
    let none = proxy_jvm_args("none");
    assert_eq!(none.len(), 3, "у none — только база без хостов");
    assert_eq!(proxy_jvm_args("неизвестно"), none, "неизвестный режим = none");
}
