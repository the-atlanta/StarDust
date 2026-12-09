//! JVM-аргументы: пресеты, коллекторы и неотменяемая политика безопасности.
//! Серверная политика из манифеста может только добавлять запреты к полу.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, ErrorKind, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcCollector {
    G1Gc,
    ZGc,
    Shenandoah,
    Parallel,
}

impl GcCollector {
    pub fn from_setting(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "zgc" => GcCollector::ZGc,
            "shenandoah" => GcCollector::Shenandoah,
            "parallel" => GcCollector::Parallel,
            "g1gc" => GcCollector::G1Gc,
            other => {
                tracing::warn!(setting = %other, "неизвестный GC-коллектор в настройках, G1GC по умолчанию");
                GcCollector::G1Gc
            }
        }
    }

    pub fn jvm_flag(&self) -> &'static str {
        match self {
            GcCollector::G1Gc => "-XX:+UseG1GC",
            GcCollector::ZGc => "-XX:+UseZGC",
            GcCollector::Shenandoah => "-XX:+UseShenandoahGC",
            GcCollector::Parallel => "-XX:+UseParallelGC",
        }
    }

    pub fn as_setting(&self) -> &'static str {
        match self {
            GcCollector::G1Gc => "g1gc",
            GcCollector::ZGc => "zgc",
            GcCollector::Shenandoah => "shenandoah",
            GcCollector::Parallel => "parallel",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JvmPreset {
    Balanced,
    Performance,
    MemorySaver,
}

impl JvmPreset {
    pub fn from_setting(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "performance" => JvmPreset::Performance,
            "memorysaver" | "memory_saver" | "memory-saver" => JvmPreset::MemorySaver,
            "balanced" => JvmPreset::Balanced,
            other => {
                tracing::warn!(setting = %other, "неизвестный JVM-пресет в настройках, Balanced по умолчанию");
                JvmPreset::Balanced
            }
        }
    }

    pub fn xmx_mb(&self) -> u32 {
        match self {
            JvmPreset::Balanced => 4096,
            JvmPreset::Performance => 8192,
            JvmPreset::MemorySaver => 2048,
        }
    }

    pub fn xms_mb(&self) -> u32 {
        match self {
            JvmPreset::Balanced => 1024,
            JvmPreset::Performance => 2048,
            JvmPreset::MemorySaver => 512,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JvmArgPolicy {
    #[serde(default)]
    pub forbidden_prefixes: Vec<String>,
    #[serde(default)]
    pub forbidden_exact: Vec<String>,
    #[serde(default)]
    pub max_args: usize,
    #[serde(default)]
    pub max_arg_len: usize,
}

pub const JVM_ARG_POLICY_FLOOR_PREFIXES: [&str; 6] = [
    "-javaagent",
    "-agentlib",
    "-agentpath",
    "-Xbootclasspath",
    "-XX:OnError=",
    "-XX:OnOutOfMemoryError=",
];

pub fn jvm_arg_policy_floor() -> JvmArgPolicy {
    JvmArgPolicy {
        forbidden_prefixes: JVM_ARG_POLICY_FLOOR_PREFIXES
            .iter()
            .map(|s| s.to_string())
            .collect(),
        forbidden_exact: Vec::new(),
        max_args: 64,
        max_arg_len: 512,
    }
}

/// Серверная политика только ужесточает пол: префиксы/exact добавляются,
/// лимиты берутся как положительные минимумы (0 = не задано, берём пол).
pub fn merge_policy(server_policy: Option<&JvmArgPolicy>) -> JvmArgPolicy {
    let mut merged = jvm_arg_policy_floor();
    if let Some(server) = server_policy {
        for prefix in &server.forbidden_prefixes {
            if !merged.forbidden_prefixes.contains(prefix) {
                merged.forbidden_prefixes.push(prefix.clone());
            }
        }
        for exact in &server.forbidden_exact {
            if !merged.forbidden_exact.contains(exact) {
                merged.forbidden_exact.push(exact.clone());
            }
        }
        if server.max_args > 0 {
            merged.max_args = merged.max_args.min(server.max_args);
        }
        if server.max_arg_len > 0 {
            merged.max_arg_len = merged.max_arg_len.min(server.max_arg_len);
        }
    }
    merged
}

fn policy_rejected() -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, "java.policy_rejected", false)
}

pub fn validate_jvm_args(args: &[String], policy: &JvmArgPolicy) -> Result<()> {
    if args.len() > policy.max_args {
        return Err(policy_rejected());
    }
    for arg in args {
        if arg.len() > policy.max_arg_len {
            return Err(policy_rejected());
        }
        if policy.forbidden_exact.iter().any(|exact| exact == arg) {
            return Err(policy_rejected());
        }
        if policy
            .forbidden_prefixes
            .iter()
            .any(|prefix| arg.starts_with(prefix.as_str()))
        {
            return Err(policy_rejected());
        }
    }
    Ok(())
}

pub struct BuildArgsInput<'a> {
    pub major: u32,
    pub collector: GcCollector,
    pub preset: JvmPreset,
    pub custom_args: &'a [String],
    pub policy: &'a JvmArgPolicy,
    pub classpath: Vec<PathBuf>,
    pub natives_path: PathBuf,
    pub authlib_injector: Option<PathBuf>,
    pub main_class: String,
    pub game_args: &'a [String],
}

/// Чистая сборка argv JVM. Кастомные аргументы валидируются политикой
/// (пол + серверная) и идут последними; `-javaagent` инжектора authlib —
/// не пользовательский ввод и добавляется здесь напрямую.
pub fn build_jvm_args(input: &BuildArgsInput) -> Result<Vec<String>> {
    let merged = merge_policy(Some(input.policy));
    validate_jvm_args(input.custom_args, &merged)?;

    let mut args = vec![
        format!("-Xms{}m", input.preset.xms_mb()),
        format!("-Xmx{}m", input.preset.xmx_mb()),
        input.collector.jvm_flag().to_string(),
        format!("-Djava.library.path={}", input.natives_path.display()),
    ];
    if !input.classpath.is_empty() {
        let separator = if cfg!(windows) { ";" } else { ":" };
        let joined = input
            .classpath
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(separator);
        args.push("-cp".to_string());
        args.push(joined);
    }
    if let Some(injector) = &input.authlib_injector {
        args.push(format!("-javaagent:{}", injector.display()));
    }
    args.push(input.main_class.clone());
    args.extend(input.game_args.iter().cloned());
    args.extend(input.custom_args.iter().cloned());
    let _ = input.major;
    Ok(args)
}

#[cfg(test)]
mod tests {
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
            custom_args: &custom,
            policy: &policy(),
            classpath: vec![PathBuf::from("libs/a.jar"), PathBuf::from("libs/b.jar")],
            natives_path: PathBuf::from("natives"),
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
        assert_eq!(args.last().unwrap(), "-Xss2m", "custom — последними");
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
            custom_args: &custom,
            policy: &policy(),
            classpath: vec![],
            natives_path: PathBuf::from("natives"),
            authlib_injector: None,
            main_class: "Main".to_string(),
            game_args: &[],
        };
        let err = build_jvm_args(&input).unwrap_err();
        assert_eq!(err.code, "java.policy_rejected");
    }
}
