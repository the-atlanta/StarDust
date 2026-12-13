use std::str::FromStr;
use std::time::Duration;

/// Default HyperDX healthcheck timeout when unset/invalid.
pub const DEFAULT_HEALTHCHECK_TIMEOUT: Duration = Duration::from_millis(2000);
/// Default interval between backend rechecks when unset/invalid.
pub const DEFAULT_RECHECK_INTERVAL: Duration = Duration::from_secs(300);

/// Configured backend mode (`STARDUST_TELEMETRY_BACKEND`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BackendKind {
    #[default]
    Auto,
    HyperDx,
    Rustrak,
    Off,
}

impl BackendKind {
    /// Parse from a lowercase name (`auto`/`hyperdx`/`rustrak`/`off`);
    /// case-insensitive and surrounding whitespace is ignored.
    pub fn parse(input: &str) -> Option<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "hyperdx" => Some(Self::HyperDx),
            "rustrak" => Some(Self::Rustrak),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    /// Canonical lowercase name.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::HyperDx => "hyperdx",
            Self::Rustrak => "rustrak",
            Self::Off => "off",
        }
    }
}

impl FromStr for BackendKind {
    type Err = ();

    fn from_str(input: &str) -> Result<Self, ()> {
        Self::parse(input).ok_or(())
    }
}

/// Minimum log level to forward (`STARDUST_TELEMETRY_LEVEL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// Parse from a lowercase name; `warn` and `warning` both mean `Warn`.
    /// Case-insensitive and surrounding whitespace is ignored.
    pub fn parse(input: &str) -> Option<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "trace" => Some(Self::Trace),
            "debug" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "warn" | "warning" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }

    /// Canonical lowercase name (`warn`, not `warning`).
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

impl FromStr for LogLevel {
    type Err = ();

    fn from_str(input: &str) -> Result<Self, ()> {
        Self::parse(input).ok_or(())
    }
}

/// Parse a log-level threshold from a name (see [`LogLevel::parse`]).
pub fn parse_threshold(input: &str) -> Option<LogLevel> {
    LogLevel::parse(input)
}

/// Telemetry configuration, normally built via [`TelemetryConfig::from_env`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelemetryConfig {
    pub backend: BackendKind,
    pub hyperdx_endpoint: Option<String>,
    pub hyperdx_api_key: Option<String>,
    pub rustrak_dsn: Option<String>,
    pub healthcheck_timeout: Duration,
    pub recheck_interval: Duration,
    pub log_threshold: LogLevel,
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        Self {
            backend: BackendKind::Auto,
            hyperdx_endpoint: None,
            hyperdx_api_key: None,
            rustrak_dsn: None,
            healthcheck_timeout: DEFAULT_HEALTHCHECK_TIMEOUT,
            recheck_interval: DEFAULT_RECHECK_INTERVAL,
            log_threshold: default_log_level(),
        }
    }
}

impl TelemetryConfig {
    /// Build from environment variables, falling back to compile-time
    /// `option_env!` values of the same names, then to defaults.
    /// Empty/blank values count as absent; invalid numbers/names fall
    /// back to defaults. `STARDUST_SENTRY_DSN` is a fallback alias for
    /// `STARDUST_RUSTRAK_DSN` (runtime values beat compile-time ones).
    pub fn from_env() -> Self {
        let runtime = |name: &str| std::env::var(name).ok();
        Self {
            backend: pick(
                runtime("STARDUST_TELEMETRY_BACKEND"),
                option_env!("STARDUST_TELEMETRY_BACKEND"),
            )
            .as_deref()
            .and_then(BackendKind::parse)
            .unwrap_or_default(),
            hyperdx_endpoint: pick(
                runtime("STARDUST_HYPERDX_ENDPOINT"),
                option_env!("STARDUST_HYPERDX_ENDPOINT"),
            ),
            hyperdx_api_key: pick(
                runtime("STARDUST_HYPERDX_API_KEY"),
                option_env!("STARDUST_HYPERDX_API_KEY"),
            ),
            rustrak_dsn: resolve_dsn(
                runtime("STARDUST_RUSTRAK_DSN"),
                runtime("STARDUST_SENTRY_DSN"),
                option_env!("STARDUST_RUSTRAK_DSN"),
                option_env!("STARDUST_SENTRY_DSN"),
            ),
            healthcheck_timeout: pick(
                runtime("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"),
                option_env!("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"),
            )
            .as_deref()
            .and_then(parse_duration_ms)
            .unwrap_or(DEFAULT_HEALTHCHECK_TIMEOUT),
            recheck_interval: pick(
                runtime("STARDUST_TELEMETRY_RECHECK_INTERVAL_S"),
                option_env!("STARDUST_TELEMETRY_RECHECK_INTERVAL_S"),
            )
            .as_deref()
            .and_then(parse_duration_s)
            .unwrap_or(DEFAULT_RECHECK_INTERVAL),
            log_threshold: pick(
                runtime("STARDUST_TELEMETRY_LEVEL"),
                option_env!("STARDUST_TELEMETRY_LEVEL"),
            )
            .as_deref()
            .and_then(LogLevel::parse)
            .unwrap_or_else(default_log_level),
        }
    }
}

/// Debug in debug builds, `Warn` otherwise.
fn default_log_level() -> LogLevel {
    if cfg!(debug_assertions) {
        LogLevel::Debug
    } else {
        LogLevel::Warn
    }
}

/// Trim a value; blank (or missing) becomes `None`.
fn non_empty_trimmed(value: Option<String>) -> Option<String> {
    value.and_then(|v| {
        let trimmed = v.trim().to_owned();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

/// Runtime value if present and non-blank, else the compile-time value.
fn pick(runtime: Option<String>, compiled: Option<&'static str>) -> Option<String> {
    non_empty_trimmed(runtime).or_else(|| non_empty_trimmed(compiled.map(str::to_owned)))
}

/// Rustrak DSN resolution: runtime primary, runtime alias, compile-time
/// primary, compile-time alias.
fn resolve_dsn(
    runtime_primary: Option<String>,
    runtime_alias: Option<String>,
    compiled_primary: Option<&'static str>,
    compiled_alias: Option<&'static str>,
) -> Option<String> {
    non_empty_trimmed(runtime_primary)
        .or_else(|| non_empty_trimmed(runtime_alias))
        .or_else(|| non_empty_trimmed(compiled_primary.map(str::to_owned)))
        .or_else(|| non_empty_trimmed(compiled_alias.map(str::to_owned)))
}

fn parse_duration_ms(input: &str) -> Option<Duration> {
    input.trim().parse::<u64>().ok().map(Duration::from_millis)
}

fn parse_duration_s(input: &str) -> Option<Duration> {
    input.trim().parse::<u64>().ok().map(Duration::from_secs)
}

#[cfg(test)]
mod tests;
