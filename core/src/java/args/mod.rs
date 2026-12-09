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
mod tests;
