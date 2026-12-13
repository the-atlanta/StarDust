using Xunit;

namespace Stardust.Client.Tests;

/// <summary>Менеджер: очередь cap 256 drop-oldest, порог, оба бэкенда мертвы.</summary>
public sealed class TelemetryManagerTests
{
    private sealed class FakeReporter : ITelemetryReporter
    {
        private readonly object _lock = new();
        public List<string> Messages { get; } = new();
        public List<Exception> Errors { get; } = new();

        public void CaptureError(Exception exception, string context)
        {
            lock (_lock) Errors.Add(exception);
        }

        public void CaptureMessage(TelemetryLevel level, string target, string message)
        {
            lock (_lock) Messages.Add(message);
        }

        public void Flush(TimeSpan timeout) { }
    }

    private static TelemetryManager ManagerWith(FakeReporter reporter, TelemetryConfig config, bool startLoops) =>
        new(config, "winui-test", reporter, null, null, null, _ => { }, startLoops, buildDefaultReporters: false);

    [Fact]
    public void QueueCap256DropsOldest()
    {
        var fake = new FakeReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.HyperDx, LogThreshold = TelemetryLevel.Trace };
        using var manager = ManagerWith(fake, config, startLoops: false);

        for (var i = 0; i < 300; i++)
            manager.CaptureMessage(TelemetryLevel.Info, "target", $"msg-{i}");

        Assert.Equal(256, manager.QueuedEventCount);
        manager.StartBackgroundLoops();
        manager.Flush(TimeSpan.FromSeconds(5));

        Assert.Equal(256, fake.Messages.Count);
        Assert.Equal("msg-44", fake.Messages[0]);
        Assert.Equal("msg-299", fake.Messages[^1]);
    }

    [Fact]
    public void ErrorAlwaysPassesThresholdMessageFiltered()
    {
        var fake = new FakeReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.HyperDx, LogThreshold = TelemetryLevel.Error };
        using var manager = ManagerWith(fake, config, startLoops: false);

        manager.CaptureMessage(TelemetryLevel.Warn, "target", "too-low");
        Assert.Equal(0, manager.QueuedEventCount);

        manager.CaptureError(new InvalidOperationException("always-pass"), "test");
        Assert.Equal(1, manager.QueuedEventCount);

        manager.StartBackgroundLoops();
        manager.Flush(TimeSpan.FromSeconds(5));
        Assert.Single(fake.Errors);
        Assert.Empty(fake.Messages);
    }

    [Fact]
    public void BothDownStartupReturnsFastAndStaysNoop()
    {
        var lines = new List<string>();
        var linesLock = new object();
        void Sink(string line) { lock (linesLock) lines.Add(line); }

        var config = new TelemetryConfig
        {
            Backend = TelemetryBackend.Auto,
            HyperDxEndpoint = "http://127.0.0.1:1",
            HyperDxApiKey = "dead-key",
            HealthcheckTimeout = TimeSpan.FromMilliseconds(200),
            RecheckInterval = TimeSpan.FromSeconds(1),
        };

        var watch = System.Diagnostics.Stopwatch.StartNew();
        using var manager = new TelemetryManager(config, "winui-test",
            null, null, null, null, Sink, startLoops: true, buildDefaultReporters: true);
        watch.Stop();

        Assert.True(watch.Elapsed < TimeSpan.FromSeconds(2), $"init took {watch.Elapsed}");
        manager.CaptureError(new InvalidOperationException("both-down-boom"), "test");

        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(5);
        var sawNoopWarning = false;
        while (DateTime.UtcNow < deadline && !sawNoopWarning)
        {
            lock (linesLock) sawNoopWarning = lines.Any(line => line.Contains("backend -> noop"));
            if (!sawNoopWarning) Thread.Sleep(10);
        }

        Assert.True(sawNoopWarning, "expected first-probe noop warning via sink");
        Assert.Equal(ActiveBackend.Noop, manager.CurrentBackend);
    }
}
