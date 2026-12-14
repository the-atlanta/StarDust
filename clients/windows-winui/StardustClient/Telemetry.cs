using System.Reflection;

namespace Stardust.Client;

/// <summary>Режим бэкенда (<c>STARDUST_TELEMETRY_BACKEND</c>).</summary>
public enum TelemetryBackend { Auto, HyperDx, Rustrak, Off }

/// <summary>Активный бэкенд; <see cref="Noop"/> — репортера нет (Rust <c>ActiveBackend::Noop</c>).</summary>
public enum ActiveBackend { HyperDx, Rustrak, Noop }

/// <summary>Порог сообщений (<c>STARDUST_TELEMETRY_LEVEL</c>); ошибки проходят всегда.</summary>
public enum TelemetryLevel { Trace, Debug, Info, Warn, Error, Off }

/// <summary>Один бэкенд телеметрии. Вызовы — только enqueue на стороне менеджера.</summary>
public interface ITelemetryReporter
{
    void CaptureError(Exception exception, string context);
    void CaptureMessage(TelemetryLevel level, string target, string message);
    void Flush(TimeSpan timeout);
}

/// <summary>Чистый селектор следующего бэкенда (зеркало Rust <c>next_backend</c>).</summary>
public static class TelemetrySelector
{
    public static ActiveBackend NextBackend(TelemetryBackend mode, ActiveBackend current, bool hyperdxAlive, bool rustrakAlive) => mode switch
    {
        TelemetryBackend.Off => ActiveBackend.Noop,
        TelemetryBackend.HyperDx => ActiveBackend.HyperDx,
        TelemetryBackend.Rustrak => ActiveBackend.Rustrak,
        _ => hyperdxAlive ? ActiveBackend.HyperDx : rustrakAlive ? ActiveBackend.Rustrak : ActiveBackend.Noop,
    };

    public static bool NeedsSwitch(TelemetryBackend mode, ActiveBackend current, bool hyperdxAlive, bool rustrakAlive) =>
        NextBackend(mode, current, hyperdxAlive, rustrakAlive) != current;

    internal static string Name(ActiveBackend backend) => backend switch
    {
        ActiveBackend.HyperDx => "hyperdx",
        ActiveBackend.Rustrak => "rustrak",
        _ => "noop",
    };
}

/// <summary>
/// Конфиг: runtime env > compiled (AssemblyMetadata) > default.
/// Невалидный runtime не затеняет валидный compiled (Rust/Swift <c>from_sources</c>).
/// </summary>
public sealed class TelemetryConfig
{
    // 15s: cold TLS+first response via slow NAT routinely exceeds 2s.
    public static readonly TimeSpan DefaultHealthcheckTimeout = TimeSpan.FromMilliseconds(15000);
    public static readonly TimeSpan DefaultRecheckInterval = TimeSpan.FromSeconds(300);

    public TelemetryBackend Backend { get; init; } = TelemetryBackend.Auto;
    public string? HyperDxEndpoint { get; init; }
    public string? HyperDxApiKey { get; init; }
    public string? RustrakDsn { get; init; }
    public TimeSpan HealthcheckTimeout { get; init; } = DefaultHealthcheckTimeout;
    public TimeSpan RecheckInterval { get; init; } = DefaultRecheckInterval;
    public TelemetryLevel LogThreshold { get; init; } = DefaultLogLevel();
    public bool LogThresholdIsDefault { get; init; } = true;
    public string? SentryEnvironment { get; init; }

    /// <summary>Debug в DEBUG-сборках, Warn иначе.</summary>
    public static TelemetryLevel DefaultLogLevel() =>
#if DEBUG
        TelemetryLevel.Debug;
#else
        TelemetryLevel.Warn;
#endif

    public static TelemetryConfig FromEnvironment() =>
        FromSources(name => Environment.GetEnvironmentVariable(name), CompiledValue);

    /// <summary>Алиас имени Rust <c>from_env</c>.</summary>
    public static TelemetryConfig FromEnv() => FromEnvironment();

    /// <summary>Чистая композиция обеих источников для тестов (без process env).</summary>
    public static TelemetryConfig FromSources(Func<string, string?> runtime, Func<string, string?> compiled)
    {
        static string? Trimmed(string? value)
        {
            var t = value?.Trim();
            return string.IsNullOrEmpty(t) ? null : t;
        }
        T ResolveParsed<T>(string name, Func<string, T?> parse, T @default) where T : struct =>
            (Trimmed(runtime(name)) is { } r && parse(r) is { } p1) ? p1
            : (Trimmed(compiled(name)) is { } c && parse(c) is { } p2) ? p2
            : @default;
        string? ResolveString(string name) => Trimmed(runtime(name)) ?? Trimmed(compiled(name));
        // DSN: runtime-primary > runtime-alias > compiled-primary > compiled-alias.
        string? dsn = Trimmed(runtime("STARDUST_RUSTRAK_DSN")) ?? Trimmed(runtime("STARDUST_SENTRY_DSN"))
            ?? Trimmed(compiled("STARDUST_RUSTRAK_DSN")) ?? Trimmed(compiled("STARDUST_SENTRY_DSN"));
        var thresholdSet = (Trimmed(runtime("STARDUST_TELEMETRY_LEVEL")) is { } lt && ParseLevel(lt) is not null)
            || (Trimmed(compiled("STARDUST_TELEMETRY_LEVEL")) is { } lc && ParseLevel(lc) is not null);
        var threshold = ResolveParsed("STARDUST_TELEMETRY_LEVEL", ParseLevel, DefaultLogLevel());
        return new TelemetryConfig
        {
            Backend = ResolveParsed("STARDUST_TELEMETRY_BACKEND", ParseBackend, TelemetryBackend.Auto),
            HyperDxEndpoint = ResolveString("STARDUST_HYPERDX_ENDPOINT"),
            HyperDxApiKey = ResolveString("STARDUST_HYPERDX_API_KEY"),
            RustrakDsn = dsn,
            HealthcheckTimeout = ResolveParsed("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS", ParseMs, DefaultHealthcheckTimeout),
            RecheckInterval = ResolveParsed("STARDUST_TELEMETRY_RECHECK_INTERVAL_S", ParseS, DefaultRecheckInterval),
            LogThreshold = threshold,
            LogThresholdIsDefault = !thresholdSet,
            SentryEnvironment = ResolveEnvironment(runtime, compiled, threshold, !thresholdSet),
        };
    }

    /// <summary>Env-имя → ключ AssemblyMetadata в compiled tier (null — ключа нет).</summary>
    internal static readonly Dictionary<string, string?> CompiledMetadataKeys = new()
    {
        ["STARDUST_TELEMETRY_BACKEND"] = "TelemetryBackend",
        ["STARDUST_HYPERDX_ENDPOINT"] = "TelemetryHyperDxEndpoint",
        ["STARDUST_HYPERDX_API_KEY"] = "TelemetryHyperDxApiKey",
        ["STARDUST_RUSTRAK_DSN"] = "SentryDsn",
        ["STARDUST_SENTRY_DSN"] = "SentryDsn",
        ["STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"] = null,
        ["STARDUST_TELEMETRY_RECHECK_INTERVAL_S"] = null,
        ["STARDUST_TELEMETRY_LEVEL"] = "SentryLevel",
        ["STARDUST_SENTRY_ENVIRONMENT"] = "SentryEnvironment",
    };

    /// <summary>Compiled tier: AssemblyMetadata этой сборки по ключам MSBuild-пропов.</summary>
    internal static string? CompiledValue(string envName) =>
        CompiledMetadataKeys.TryGetValue(envName, out var key) && key is not null
            ? AssemblyMetadataValue(key)
            : null;

    internal static string? AssemblyMetadataValue(string key) =>
        typeof(TelemetryConfig).Assembly.GetCustomAttributes<AssemblyMetadataAttribute>()
            .FirstOrDefault(attr => string.Equals(attr.Key, key, StringComparison.OrdinalIgnoreCase))?.Value;

    /// <summary>
    /// Окружение Sentry: явное (<c>STARDUST_SENTRY_ENVIRONMENT</c> runtime/compiled)
    /// выигрывает; дальше DEBUG-сборка без заданного уровня — "dev" (Rust),
    /// уровень Debug — "obt", иначе "production" (Swift/старый WinUI init).
    /// </summary>
    internal static string ResolveEnvironment(Func<string, string?> runtime, Func<string, string?> compiled,
        TelemetryLevel threshold, bool thresholdIsDefault)
    {
        string? NonEmpty(string? v) => string.IsNullOrWhiteSpace(v) ? null : v.Trim();
        if (NonEmpty(runtime("STARDUST_SENTRY_ENVIRONMENT")) is { } r) return r;
        if (NonEmpty(compiled("STARDUST_SENTRY_ENVIRONMENT")) is { } c) return c;
#if DEBUG
        if (thresholdIsDefault) return "dev";
#endif
        return threshold == TelemetryLevel.Debug ? "obt" : "production";
    }

    /// <summary>Рекуррент проб не чаще 1 раза в секунду и не реже раза в сутки (Swift clamp).</summary>
    internal static TimeSpan ClampedRecheckInterval(TimeSpan interval) =>
        interval < TimeSpan.FromSeconds(1) ? TimeSpan.FromSeconds(1)
        : interval > TimeSpan.FromSeconds(86400) ? TimeSpan.FromSeconds(86400) : interval;

    internal static TelemetryBackend? ParseBackend(string input) => input.Trim().ToLowerInvariant() switch
    {
        "auto" => TelemetryBackend.Auto, "hyperdx" => TelemetryBackend.HyperDx,
        "rustrak" => TelemetryBackend.Rustrak, "off" => TelemetryBackend.Off, _ => null,
    };

    internal static TelemetryLevel? ParseLevel(string input) => input.Trim().ToLowerInvariant() switch
    {
        "trace" => TelemetryLevel.Trace, "debug" => TelemetryLevel.Debug, "info" => TelemetryLevel.Info,
        "warn" or "warning" => TelemetryLevel.Warn, "error" => TelemetryLevel.Error, "off" => TelemetryLevel.Off, _ => null,
    };

    private static TimeSpan? ParseMs(string input) => ParseNonNegative(input) is { } v ? Safe(() => TimeSpan.FromMilliseconds(v)) : null;
    private static TimeSpan? ParseS(string input) => ParseNonNegative(input) is { } v ? Safe(() => TimeSpan.FromSeconds(v)) : null;
    private static long? ParseNonNegative(string input) =>
        long.TryParse(input.Trim(), out var v) && v >= 0 ? v : null;
    private static TimeSpan? Safe(Func<TimeSpan> make)
    {
        try { return make(); } catch (OverflowException) { return null; }
    }

    /// <summary>Секретно-безопасный вид: только факт наличия endpoint/ключей/DSN.</summary>
    public override string ToString() =>
        $"TelemetryConfig(backend={Backend.ToString().ToLowerInvariant()}, " +
        $"hyperdx_endpoint={(HyperDxEndpoint is null ? "<unset>" : "<set>")}, " +
        $"hyperdx_api_key={(HyperDxApiKey is null ? "<unset>" : "<set>")}, " +
        $"rustrak_dsn={(RustrakDsn is null ? "<unset>" : "<set>")}, " +
        $"healthcheck_timeout={HealthcheckTimeout}, recheck_interval={RecheckInterval}, " +
        $"log_threshold={LogThreshold.ToString().ToLowerInvariant()})";
}

/// <summary>Текстовые правила ошибок: токен типа и обрезка стек-трейса (Rust reporter).</summary>
internal static class TelemetryErrorText
{
    internal const int TypeMaxChars = 128;
    internal const int StacktraceMaxChars = 8192;

    /// <summary>Первый токен до пробела/<c>(</c>/<c>{</c>, до 128 символов; пустой — "Error".</summary>
    internal static string ErrorTypeToken(string debug)
    {
        var trimmed = debug.Trim();
        var end = trimmed.IndexOfAny(new[] { ' ', '(', '{' });
        var token = (end < 0 ? trimmed : trimmed[..end]).Trim();
        if (token.Length == 0) return "Error";
        return token.Length <= TypeMaxChars ? token : token[..TypeMaxChars];
    }

    /// <summary>Обрезка до maxChars по последней границе строки (не рвать строку пополам).</summary>
    internal static string TruncateLineBoundary(string text, int maxChars)
    {
        if (text.Length <= maxChars) return text;
        var truncated = text[..maxChars];
        var newline = truncated.LastIndexOf('\n');
        return newline < 0 ? truncated : truncated[..newline];
    }
}

/// <summary>Пробы живости бэкендов (зеркало Rust <c>probe.rs</c>).</summary>
internal static class TelemetryProbe
{
    internal static async Task<bool> ProbeHyperDxAsync(TelemetryConfig config)
    {
        if (config.HyperDxEndpoint is null || config.HyperDxApiKey is null) return false;
        return await HyperDxAliveAsync(config.HyperDxEndpoint, config.HealthcheckTimeout).ConfigureAwait(false);
    }

    internal static async Task<bool> ProbeRustrakAsync(TelemetryConfig config) =>
        config.RustrakDsn is null ? false
        : await RustrakAliveAsync(config.RustrakDsn, config.HealthcheckTimeout).ConfigureAwait(false);

    /// <summary>HyperDX жив, если базовый endpoint (без /v1/logs) ответил чем угодно.</summary>
    internal static async Task<bool> HyperDxAliveAsync(string endpoint, TimeSpan timeout)
    {
        if (!Uri.TryCreate(HyperDxBase(endpoint), UriKind.Absolute, out var uri)) return false;
        try
        {
            using var client = new HttpClient();
            using var cts = new CancellationTokenSource(timeout);
            using var response = await client.GetAsync(uri, cts.Token).ConfigureAwait(false);
            return true;
        }
        catch { return false; }
    }

    /// <summary>Rustrak жив только при 200 на <c>{origin}/health</c>.</summary>
    internal static async Task<bool> RustrakAliveAsync(string dsn, TimeSpan timeout)
    {
        var origin = RustrakOrigin(dsn);
        if (origin is null || !Uri.TryCreate($"{origin}/health", UriKind.Absolute, out var uri)) return false;
        try
        {
            using var client = new HttpClient();
            using var cts = new CancellationTokenSource(timeout);
            using var response = await client.GetAsync(uri, cts.Token).ConfigureAwait(false);
            return (int)response.StatusCode == 200;
        }
        catch { return false; }
    }

    internal static string HyperDxBase(string endpoint)
    {
        var trimmed = endpoint.Trim().TrimEnd('/');
        return trimmed.EndsWith("/v1/logs", StringComparison.Ordinal) ? trimmed[..^"/v1/logs".Length] : trimmed;
    }

    /// <summary><c>scheme://key@host[:port]/project</c> → <c>scheme://host[:port]</c>.</summary>
    internal static string? RustrakOrigin(string dsn)
    {
        var trimmed = dsn.Trim();
        var sep = trimmed.IndexOf("://", StringComparison.Ordinal);
        if (sep < 0) return null;
        var scheme = trimmed[..sep];
        var rest = trimmed[(sep + 3)..];
        var at = rest.LastIndexOf('@');
        var hostPort = (at >= 0 ? rest[(at + 1)..] : rest).Split('/')[0];
        return hostPort.Length == 0 ? null : $"{scheme}://{hostPort}";
    }
}
