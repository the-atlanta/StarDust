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
        Assert.Equal(TimeSpan.FromMilliseconds(2000), config.HealthcheckTimeout);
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
