using System.Text.Json;
using Sentry;
using Sentry.Protocol;
using Xunit;

namespace Stardust.Client.Tests;

/// <summary>
/// Rustrak wire + менеджер-путь 3-arg CaptureError + предикат порога.
/// ВНИМАНИЕ: SentrySdk процессом-глобален и инициализируется один раз; все тесты
/// этого класса едут на ОДНОМ статическом слушателе/DSN (инициализация — первая),
/// класс в xUnit последователен внутри себя. Другие классы SDK не трогают.
/// Ассерты сразу после Flush: Flush ждёт транспорт, конверт уже записан слушателем
/// (слушатель пишет до ответа) — опросы не нужны.
/// </summary>
public sealed class RustrakWireTests
{
    private static readonly TestWire SharedWire = new();
    private static string SharedDsn => $"http://publickey@127.0.0.1:{SharedWire.Port}/1";

    [Fact]
    public void CaptureErrorSendsEnvelopeWithMessage()
    {
        var reporter = new RustrakReporter(SharedDsn, "winui", TelemetryLevel.Debug);
        var before = SharedWire.Requests.Count;

        // Flush до первого старта — no-op и не инициализирует SDK.
        reporter.Flush(TimeSpan.FromMilliseconds(200));
        Assert.Equal(before, SharedWire.Requests.Count);

        reporter.CaptureError(new InvalidOperationException("rustrak-envelope-boom"), "wire-test");
        reporter.Flush(TimeSpan.FromSeconds(5));

        var found = SharedWire.Requests.Skip(before)
            .FirstOrDefault(r => r.Path.Contains("/api/1/envelope/") && r.Body.Contains("rustrak-envelope-boom"));
        Assert.NotNull(found);
    }

    [Fact]
    public void ManagerPathChainedCaptureSendsOldestFirstWithStoredStackOnNewest()
    {
        // SDK уже мог подняться простым тестом выше с convenience-окружением;
        // обе ветки разрешения для порога Debug дают одно значение на этой сборке.
#if DEBUG
        const string expectedEnvironment = "dev";
#else
        const string expectedEnvironment = "obt";
#endif
        var rustrak = new RustrakReporter(SharedDsn, "winui", TelemetryLevel.Debug, expectedEnvironment);
        var config = new TelemetryConfig { Backend = TelemetryBackend.Rustrak, LogThreshold = TelemetryLevel.Debug };
        using var manager = new TelemetryManager(config, "winui",
            null, rustrak, null, null, _ => { }, startLoops: true, buildDefaultReporters: false);

        var before = SharedWire.Requests.Count;
        manager.CaptureError(
            new InvalidOperationException("chain-outer-boom", new ArgumentException("chain-inner-cause")),
            "chain-test");
        manager.Flush(TimeSpan.FromSeconds(5));

        var request = SharedWire.Requests.Skip(before)
            .FirstOrDefault(r => r.Body.Contains("chain-outer-boom"));
        Assert.NotNull(request);
        var sentryEvent = ParseEnvelopeEvent(request!.Body);

        var exceptions = sentryEvent.GetProperty("exception").GetProperty("values");
        Assert.Equal(2, exceptions.GetArrayLength());
        // Oldest → newest по InnerException-цепочке.
        Assert.Contains("ArgumentException", exceptions[0].GetProperty("type").GetString());
        Assert.Equal("chain-inner-cause", exceptions[0].GetProperty("value").GetString());
        Assert.Contains("InvalidOperationException", exceptions[1].GetProperty("type").GetString());
        Assert.Equal("chain-outer-boom", exceptions[1].GetProperty("value").GetString());
        // Стек (снятый менеджером на call-site) — только на новейшем исключении.
        Assert.True(
            !exceptions[0].TryGetProperty("stacktrace", out var innerStack) || innerStack.ValueKind == JsonValueKind.Null,
            "inner exception must not carry the stacktrace");
        var frames = exceptions[1].GetProperty("stacktrace").GetProperty("frames");
        Assert.True(frames.GetArrayLength() > 0);
        Assert.Contains(frames.EnumerateArray(), frame =>
            (frame.GetProperty("function").GetString() ?? "").Contains("ManagerPathChained"));

        var tags = sentryEvent.GetProperty("tags");
        Assert.Equal("chain-test", tags.GetProperty("context").GetString());
        Assert.Equal("winui", tags.GetProperty("component").GetString());
        Assert.StartsWith("winui@", sentryEvent.GetProperty("release").GetString());
        Assert.Equal(expectedEnvironment, sentryEvent.GetProperty("environment").GetString());
        Assert.Equal("error", sentryEvent.GetProperty("level").GetString());
    }

    private static JsonElement ParseEnvelopeEvent(string body)
    {
        // Envelope: заголовок, заголовок итема, тело события — каждая часть JSON в своей строке.
        // Sentry .NET сериализует исключения как {"exception":{"values":[...]}}.
        foreach (var line in body.Split('\n'))
        {
            var trimmed = line.Trim();
            if (!trimmed.StartsWith('{')) continue;
            try
            {
                using var doc = JsonDocument.Parse(trimmed);
                if (doc.RootElement.TryGetProperty("exception", out _))
                    return doc.RootElement.Clone();
            }
            catch (JsonException) { /* следующая строка */ }
        }
        throw new Xunit.Sdk.XunitException("No envelope event item found in body: " + body);
    }

    private static SentryEvent Event(SentryLevel level, bool withException) => new()
    {
        Level = level,
        SentryExceptions = withException
            ? new[] { new SentryException { Type = "SomeError", Value = "boom" } }
            : null,
    };

    [Fact]
    public void PassesThresholdDropsBelowThresholdMessages()
    {
        Assert.False(RustrakReporter.PassesThreshold(Event(SentryLevel.Debug, false), SentryLevel.Info));
        Assert.False(RustrakReporter.PassesThreshold(Event(SentryLevel.Info, false), SentryLevel.Warning));
        Assert.False(RustrakReporter.PassesThreshold(Event(SentryLevel.Error, false), SentryLevel.Fatal));
    }

    [Fact]
    public void PassesThresholdAdmitsAtAndAboveThreshold()
    {
        Assert.True(RustrakReporter.PassesThreshold(Event(SentryLevel.Info, false), SentryLevel.Info));
        Assert.True(RustrakReporter.PassesThreshold(Event(SentryLevel.Error, false), SentryLevel.Warning));
        Assert.True(RustrakReporter.PassesThreshold(Event(SentryLevel.Fatal, false), SentryLevel.Fatal));
    }

    [Fact]
    public void PassesThresholdAlwaysAdmitsExceptionEvents()
    {
        // Ошибки проходят порог всегда (как в менеджере) — даже ниже Fatal-порога.
        Assert.True(RustrakReporter.PassesThreshold(Event(SentryLevel.Debug, true), SentryLevel.Fatal));
        Assert.True(RustrakReporter.PassesThreshold(Event(SentryLevel.Error, true), SentryLevel.Fatal));
    }

    [Fact]
    public void NullAndMalformedDsnGuards()
    {
        Assert.False(RustrakReporter.IsValidDsn(null));
        Assert.False(RustrakReporter.IsValidDsn(""));
        Assert.False(RustrakReporter.IsValidDsn("not a dsn"));
        Assert.Null(RustrakReporter.TryCreate(null!, "winui", TelemetryLevel.Debug, "production"));
        Assert.Null(RustrakReporter.TryCreate("garbage", "winui", TelemetryLevel.Debug, "production"));
    }
}
