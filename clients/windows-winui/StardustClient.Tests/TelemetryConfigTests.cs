using Xunit;

namespace Stardust.Client.Tests;

/// <summary>Конфиг: runtime > compiled > default; инвалид не затеняет compiled (Rust/Swift from_sources).</summary>
public sealed class TelemetryConfigTests
{
    private static Func<string, string?> Getter(Dictionary<string, string> values) =>
        name => values.TryGetValue(name, out var value) ? value : null;

    private static TelemetryConfig From(Dictionary<string, string> runtime, Dictionary<string, string> compiled) =>
        TelemetryConfig.FromSources(Getter(runtime), Getter(compiled));

    private static readonly Dictionary<string, string> Empty = new();

    [Fact]
    public void Defaults()
    {
        var config = From(Empty, Empty);
        Assert.Equal(TelemetryBackend.Auto, config.Backend);
        Assert.Equal(TimeSpan.FromMilliseconds(15000), config.HealthcheckTimeout);
        Assert.Equal(TimeSpan.FromSeconds(300), config.RecheckInterval);
        Assert.Equal(TelemetryConfig.DefaultLogLevel(), config.LogThreshold);
        Assert.Null(config.HyperDxEndpoint);
        Assert.Null(config.HyperDxApiKey);
        Assert.Null(config.RustrakDsn);
    }

    [Fact]
    public void DefaultLevelMatchesBuildConfiguration()
    {
#if DEBUG
        Assert.Equal(TelemetryLevel.Debug, TelemetryConfig.DefaultLogLevel());
#else
        Assert.Equal(TelemetryLevel.Warn, TelemetryConfig.DefaultLogLevel());
#endif
    }

    [Fact]
    public void RuntimeBackendWinsCompiledInvalidRuntimeFallsBack()
    {
        Assert.Equal(TelemetryBackend.HyperDx,
            From(new() { ["STARDUST_TELEMETRY_BACKEND"] = " hyperdx " }, new() { ["STARDUST_TELEMETRY_BACKEND"] = "rustrak" }).Backend);
        Assert.Equal(TelemetryBackend.Rustrak,
            From(new() { ["STARDUST_TELEMETRY_BACKEND"] = "bogus" }, new() { ["STARDUST_TELEMETRY_BACKEND"] = "rustrak" }).Backend);
        Assert.Equal(TelemetryBackend.Auto,
            From(new() { ["STARDUST_TELEMETRY_BACKEND"] = "bogus" }, Empty).Backend);
    }

    [Theory]
    [InlineData("trace", TelemetryLevel.Trace)]
    [InlineData("DEBUG", TelemetryLevel.Debug)]
    [InlineData("info", TelemetryLevel.Info)]
    [InlineData("warn", TelemetryLevel.Warn)]
    [InlineData("warning", TelemetryLevel.Warn)]
    [InlineData("error", TelemetryLevel.Error)]
    [InlineData("off", TelemetryLevel.Off)]
    public void LevelParsing(string text, TelemetryLevel expected) =>
        Assert.Equal(expected,
            From(new() { ["STARDUST_TELEMETRY_LEVEL"] = text }, Empty).LogThreshold);

    [Fact]
    public void InvalidRuntimeLevelFallsBackToCompiled()
    {
        var config = From(new() { ["STARDUST_TELEMETRY_LEVEL"] = "nope" },
            new() { ["STARDUST_TELEMETRY_LEVEL"] = "error" });
        Assert.Equal(TelemetryLevel.Error, config.LogThreshold);
    }

    [Fact]
    public void DurationsParsedRuntimeWinsInvalidFallsBackToCompiled()
    {
        var config = From(
            new() { ["STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"] = "250", ["STARDUST_TELEMETRY_RECHECK_INTERVAL_S"] = "junk" },
            new() { ["STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"] = "9999", ["STARDUST_TELEMETRY_RECHECK_INTERVAL_S"] = "60" });
        Assert.Equal(TimeSpan.FromMilliseconds(250), config.HealthcheckTimeout);
        Assert.Equal(TimeSpan.FromSeconds(60), config.RecheckInterval);
        Assert.Equal(TimeSpan.FromSeconds(300),
            From(new() { ["STARDUST_TELEMETRY_RECHECK_INTERVAL_S"] = "-5" }, Empty).RecheckInterval);
    }

    [Fact]
    public void StringFieldsTrimAndBlankFallsBackToCompiled()
    {
        var config = From(
            new() { ["STARDUST_HYPERDX_ENDPOINT"] = "  ", ["STARDUST_HYPERDX_API_KEY"] = " key-1 " },
            new() { ["STARDUST_HYPERDX_ENDPOINT"] = "http://compiled.example" });
        Assert.Equal("http://compiled.example", config.HyperDxEndpoint);
        Assert.Equal("key-1", config.HyperDxApiKey);
    }

    [Fact]
    public void ToStringRedactsSecretsPresenceOnly()
    {
        var config = From(
            new()
            {
                ["STARDUST_HYPERDX_ENDPOINT"] = "https://secret-endpoint.example",
                ["STARDUST_HYPERDX_API_KEY"] = "SECRETKEY123",
                ["STARDUST_RUSTRAK_DSN"] = "http://SECRETDSN@host/1",
            },
            Empty);
        var text = config.ToString();
        Assert.DoesNotContain("secret-endpoint.example", text);
        Assert.DoesNotContain("SECRETKEY123", text);
        Assert.DoesNotContain("SECRETDSN", text);
        Assert.Equal(3, text.Split("<set>").Length - 1);
    }

    [Fact]
    public void DurationEdgeCases()
    {
        // Переполнение и мусор — в дефолт; "0" — валидный ноль; "1.5" — невалиден; пробелы триммим.
        Assert.Equal(TimeSpan.FromMilliseconds(15000),
            From(new() { ["STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"] = "99999999999999999999999999" }, Empty).HealthcheckTimeout);
        Assert.Equal(TimeSpan.Zero,
            From(new() { ["STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"] = "0" }, Empty).HealthcheckTimeout);
        Assert.Equal(TimeSpan.FromSeconds(30),
            From(new() { ["STARDUST_TELEMETRY_RECHECK_INTERVAL_S"] = "1.5" },
                new() { ["STARDUST_TELEMETRY_RECHECK_INTERVAL_S"] = "30" }).RecheckInterval);
        Assert.Equal(TimeSpan.FromSeconds(2),
            From(new() { ["STARDUST_TELEMETRY_RECHECK_INTERVAL_S"] = " 2 " }, Empty).RecheckInterval);
        Assert.Equal(TimeSpan.FromMilliseconds(15000),
            From(new() { ["STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"] = "-1" }, Empty).HealthcheckTimeout);
    }

    [Fact]
    public void ResolveEnvironmentCases()
    {
        static string Resolve(Dictionary<string, string> runtime, Dictionary<string, string> compiled,
            TelemetryLevel threshold, bool thresholdIsDefault) =>
            TelemetryConfig.ResolveEnvironment(
                name => runtime.TryGetValue(name, out var v) ? v : null,
                name => compiled.TryGetValue(name, out var v) ? v : null,
                threshold, thresholdIsDefault);

        Assert.Equal("staging", Resolve(new() { ["STARDUST_SENTRY_ENVIRONMENT"] = " staging " }, Empty, TelemetryLevel.Warn, false));
        Assert.Equal("qa", Resolve(Empty, new() { ["STARDUST_SENTRY_ENVIRONMENT"] = "qa" }, TelemetryLevel.Warn, false));
        Assert.Equal("production", Resolve(Empty, Empty, TelemetryLevel.Warn, false));
        Assert.Equal("obt", Resolve(Empty, Empty, TelemetryLevel.Debug, false));
#if DEBUG
        Assert.Equal("dev", Resolve(Empty, Empty, TelemetryLevel.Debug, true));
        Assert.Equal("dev", Resolve(Empty, Empty, TelemetryLevel.Warn, true));
#else
        Assert.Equal("production", Resolve(Empty, Empty, TelemetryLevel.Warn, true));
#endif
    }

    [Fact]
    public void CompiledValueMappingCoversEnvNames()
    {
        var map = TelemetryConfig.CompiledMetadataKeys;
        Assert.Equal("TelemetryBackend", map["STARDUST_TELEMETRY_BACKEND"]);
        Assert.Equal("TelemetryHyperDxEndpoint", map["STARDUST_HYPERDX_ENDPOINT"]);
        Assert.Equal("TelemetryHyperDxApiKey", map["STARDUST_HYPERDX_API_KEY"]);
        Assert.Equal("SentryDsn", map["STARDUST_RUSTRAK_DSN"]);
        Assert.Equal("SentryDsn", map["STARDUST_SENTRY_DSN"]);
        Assert.Equal("SentryLevel", map["STARDUST_TELEMETRY_LEVEL"]);
        Assert.Equal("SentryEnvironment", map["STARDUST_SENTRY_ENVIRONMENT"]);
        Assert.Null(map["STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"]);
        Assert.Null(map["STARDUST_TELEMETRY_RECHECK_INTERVAL_S"]);
        // Без запечённых пропов compiled tier молчит, неизвестные env-имена — тоже.
        Assert.Null(TelemetryConfig.CompiledValue("STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS"));
        Assert.Null(TelemetryConfig.CompiledValue("STARDUST_UNKNOWN_THING"));
    }

    [Theory]
    [InlineData("runtime-primary", null, null, null, "runtime-primary")]
    [InlineData(null, "runtime-alias", "compiled-primary", "compiled-alias", "runtime-alias")]
    [InlineData(null, null, "compiled-primary", "compiled-alias", "compiled-primary")]
    [InlineData(null, null, null, "compiled-alias", "compiled-alias")]
    [InlineData("  ", "runtime-alias", null, null, "runtime-alias")]
    public void DsnPrecedenceFourTiers(string? runtimePrimary, string? runtimeAlias,
        string? compiledPrimary, string? compiledAlias, string expected)
    {
        var runtime = new Dictionary<string, string>();
        var compiled = new Dictionary<string, string>();
        if (runtimePrimary is not null) runtime["STARDUST_RUSTRAK_DSN"] = runtimePrimary;
        if (runtimeAlias is not null) runtime["STARDUST_SENTRY_DSN"] = runtimeAlias;
        if (compiledPrimary is not null) compiled["STARDUST_RUSTRAK_DSN"] = compiledPrimary;
        if (compiledAlias is not null) compiled["STARDUST_SENTRY_DSN"] = compiledAlias;
        Assert.Equal(expected, From(runtime, compiled).RustrakDsn);
    }
}
