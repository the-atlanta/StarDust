use std::fmt;
use std::str::FromStr;
use std::time::Duration;

/// Default HyperDX healthcheck timeout when unset/invalid.
/// 15s: cold TLS+first response via slow NAT routinely exceeds 2s.
pub const DEFAULT_HEALTHCHECK_TIMEOUT: Duration = Duration::from_millis(15000);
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
    /// Parse from a lowercase name; case-insensitive, whitespace ignored.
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
#[derive(Clone, PartialEq, Eq)]
pub struct TelemetryConfig {
    pub backend: BackendKind,
    pub hyperdx_endpoint: Option<String>,
    pub hyperdx_api_key: Option<String>,
    pub rustrak_dsn: Option<String>,
    pub healthcheck_timeout: Duration,
    pub recheck_interval: Duration,
    pub log_threshold: LogLevel,
}

/// Secret Debug view: presence only (keys/DSN are never logged).
struct SecretPresence(bool);

impl fmt::Debug for SecretPresence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0 { "<set>" } else { "<unset>" })
    }
}

impl fmt::Debug for TelemetryConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelemetryConfig")
            .field("backend", &self.backend)
            .field("hyperdx_endpoint", &self.hyperdx_endpoint)
            .field(
                "hyperdx_api_key",
                &SecretPresence(self.hyperdx_api_key.is_some()),
            )
            .field("rustrak_dsn", &SecretPresence(self.rustrak_dsn.is_some()))
            .field("healthcheck_timeout", &self.healthcheck_timeout)
            .field("recheck_interval", &self.recheck_interval)
            .field("log_threshold", &self.log_threshold)
            .finish()
    }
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
    /// `option_env!` values, then defaults. Parsed fields: runtime parse
    /// > compile-time parse > default. `STARDUST_SENTRY_DSN` aliases the DSN.
    pub fn from_env() -> Self {
        macro_rules! entry {
            ($name:literal) => {
                ($name, option_env!($name))
            };
        }
        let compiled_values: [(&str, Option<&str>); 8] = [
            entry!("STARDUST_TELEMETRY_BACKEND"),
            entry!("STARDUST_HYPERDX_ENDPOINT"),
            entry!("STARDUST_HYPERDX_API_KEY"),
            entry!("STARDUST_RUSTRAK_DSN"),
            entry!("STARDUST_SENTRY_DSN"),
            entry!("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"),
            entry!("STARDUST_TELEMETRY_RECHECK_INTERVAL_S"),
            entry!("STARDUST_TELEMETRY_LEVEL"),
        ];
        let runtime = |name: &str| std::env::var(name).ok();
        let compiled = |name: &str| {
            compiled_values
                .iter()
                .find(|(n, _)| *n == name)
                .and_then(|(_, v)| *v)
                .map(str::to_owned)
        };
        Self::from_sources(&runtime, &compiled)
    }

    /// Pure composition behind [`TelemetryConfig::from_env`]: both value
    /// sources are injected getters, so tests never touch process env.
    pub(crate) fn from_sources(
        runtime: &dyn Fn(&str) -> Option<String>,
        compiled: &dyn Fn(&str) -> Option<String>,
    ) -> Self {
        Self {
            backend: resolve_parsed(
                runtime,
                compiled,
                "STARDUST_TELEMETRY_BACKEND",
                BackendKind::parse,
                BackendKind::Auto,
            ),
            hyperdx_endpoint: resolve_string(runtime, compiled, "STARDUST_HYPERDX_ENDPOINT"),
            hyperdx_api_key: resolve_string(runtime, compiled, "STARDUST_HYPERDX_API_KEY"),
            rustrak_dsn: resolve_dsn(
                runtime("STARDUST_RUSTRAK_DSN"),
                runtime("STARDUST_SENTRY_DSN"),
                compiled("STARDUST_RUSTRAK_DSN"),
                compiled("STARDUST_SENTRY_DSN"),
            ),
            healthcheck_timeout: resolve_parsed(
                runtime,
                compiled,
                "STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS",
                parse_duration_ms,
                DEFAULT_HEALTHCHECK_TIMEOUT,
            ),
            recheck_interval: resolve_parsed(
                runtime,
                compiled,
                "STARDUST_TELEMETRY_RECHECK_INTERVAL_S",
                parse_duration_s,
                DEFAULT_RECHECK_INTERVAL,
            ),
            log_threshold: resolve_parsed(
                runtime,
                compiled,
                "STARDUST_TELEMETRY_LEVEL",
                LogLevel::parse,
                default_log_level(),
            ),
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
        (!trimmed.is_empty()).then_some(trimmed)
    })
}

/// First non-blank of runtime then compiled raw value.
fn pick(runtime: Option<String>, compiled: Option<String>) -> Option<String> {
    non_empty_trimmed(runtime).or_else(|| non_empty_trimmed(compiled))
}

/// String field: first non-blank runtime, else compiled, value.
fn resolve_string(
    runtime: &dyn Fn(&str) -> Option<String>,
    compiled: &dyn Fn(&str) -> Option<String>,
    name: &str,
) -> Option<String> {
    pick(runtime(name), compiled(name))
}

/// Parsed field: runtime parse > compiled parse > `default`. Blank is
/// absent; invalid runtime must not shadow a valid compile-time value.
fn resolve_parsed<T>(
    runtime: &dyn Fn(&str) -> Option<String>,
    compiled: &dyn Fn(&str) -> Option<String>,
    name: &str,
    parse: fn(&str) -> Option<T>,
    default: T,
) -> T {
    non_empty_trimmed(runtime(name))
        .as_deref()
        .and_then(parse)
        .or_else(|| non_empty_trimmed(compiled(name)).as_deref().and_then(parse))
        .unwrap_or(default)
}

/// Rustrak DSN resolution, exact precedence (controller ruling):
/// runtime primary `STARDUST_RUSTRAK_DSN` > runtime alias
/// `STARDUST_SENTRY_DSN` > compile-time primary > compile-time alias.
fn resolve_dsn(
    runtime_primary: Option<String>,
    runtime_alias: Option<String>,
    compiled_primary: Option<String>,
    compiled_alias: Option<String>,
) -> Option<String> {
    non_empty_trimmed(runtime_primary)
        .or_else(|| non_empty_trimmed(runtime_alias))
        .or_else(|| non_empty_trimmed(compiled_primary))
        .or_else(|| non_empty_trimmed(compiled_alias))
}

fn parse_duration_ms(input: &str) -> Option<Duration> {
    input.trim().parse::<u64>().ok().map(Duration::from_millis)
}

fn parse_duration_s(input: &str) -> Option<Duration> {
    input.trim().parse::<u64>().ok().map(Duration::from_secs)
}

#[cfg(test)]
mod tests;
