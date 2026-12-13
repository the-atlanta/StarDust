using System.Net;
using Xunit;

namespace Stardust.Client.Tests;

/// <summary>Менеджер: очередь, порог, переключения по пробам, явные режимы, устойчивость.</summary>
public sealed class TelemetryManagerTests
{
    private sealed class FakeReporter : ITelemetryReporter
    {
        private readonly object _lock = new();
        public List<string> Messages { get; } = new();
        public List<Exception> Errors { get; } = new();
        public List<TimeSpan> Flushes { get; } = new();

        public void CaptureError(Exception exception, string context)
        {
            lock (_lock) Errors.Add(exception);
        }

        public void CaptureMessage(TelemetryLevel level, string target, string message)
        {
            lock (_lock) Messages.Add(message);
        }

        public void Flush(TimeSpan timeout)
        {
            lock (_lock) Flushes.Add(timeout);
        }
    }

    private sealed class ThrowOnceReporter : ITelemetryReporter
    {
        private readonly object _lock = new();
        public List<string> Messages { get; } = new();
        public int Attempts;

        public void CaptureError(Exception exception, string context) => CaptureMessage(TelemetryLevel.Error, context, exception.Message);

        public void CaptureMessage(TelemetryLevel level, string target, string message)
        {
            lock (_lock)
            {
                Attempts++;
                if (Attempts == 1) throw new InvalidOperationException("reporter-down-once");
                Messages.Add(message);
            }
        }

        public void Flush(TimeSpan timeout) { }
    }

    private static bool WaitFor(Func<bool> condition, int deadlineSeconds = 8)
    {
        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(deadlineSeconds);
        while (DateTime.UtcNow < deadline)
        {
            if (condition()) return true;
            Thread.Sleep(10);
        }
        return condition();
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
    public void OffThresholdSuppressesMessagesButNotErrors()
    {
        var fake = new FakeReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.HyperDx, LogThreshold = TelemetryLevel.Off };
        using var manager = ManagerWith(fake, config, startLoops: false);

        manager.CaptureMessage(TelemetryLevel.Error, "target", "suppressed-error-level");
        manager.CaptureMessage(TelemetryLevel.Off, "target", "suppressed-off-level");
        Assert.Equal(0, manager.QueuedEventCount);

        manager.CaptureError(new InvalidOperationException("still-pass"), "test");
        Assert.Equal(1, manager.QueuedEventCount);
    }

    [Fact]
    public void AutoProbeToggleNoopToRustrakToHyperDxDeliversQueuedEvents()
    {
        var hyper = new FakeReporter();
        var rust = new FakeReporter();
        var lines = new List<string>();
        var linesLock = new object();
        void Sink(string line) { lock (linesLock) lines.Add(line); }
        bool HasLine(string fragment) { lock (linesLock) return lines.Any(line => line.Contains(fragment)); }

        var hyperAlive = 0;
        var rustAlive = 0;
        var config = new TelemetryConfig
        {
            Backend = TelemetryBackend.Auto,
            LogThreshold = TelemetryLevel.Trace,
            HealthcheckTimeout = TimeSpan.FromMilliseconds(200),
            RecheckInterval = TimeSpan.FromMilliseconds(50), // петля клампит минимум в 1с
        };
        using var manager = new TelemetryManager(config, "winui-test", hyper, rust,
            () => Task.FromResult(Volatile.Read(ref hyperAlive) == 1),
            () => Task.FromResult(Volatile.Read(ref rustAlive) == 1),
            Sink, startLoops: true, buildDefaultReporters: false);

        manager.CaptureMessage(TelemetryLevel.Info, "target", "queued-while-noop");
        Assert.True(WaitFor(() => HasLine("backend -> noop")), "first probe should select Noop with warning");
        Assert.Equal(ActiveBackend.Noop, manager.CurrentBackend);
        Assert.Empty(rust.Messages);

        Volatile.Write(ref rustAlive, 1);
        Assert.True(WaitFor(() => manager.CurrentBackend == ActiveBackend.Rustrak), "should switch to Rustrak");
        Assert.True(HasLine("backend -> rustrak"));
        Assert.True(WaitFor(() => rust.Messages.Contains("queued-while-noop")),
            "event queued while Noop must be delivered after the switch");

        Volatile.Write(ref hyperAlive, 1);
        Assert.True(WaitFor(() => manager.CurrentBackend == ActiveBackend.HyperDx), "should switch back to HyperDX");
        Assert.True(HasLine("backend -> hyperdx"));

        manager.CaptureMessage(TelemetryLevel.Info, "target", "now-hyperdx");
        Assert.True(WaitFor(() => hyper.Messages.Contains("now-hyperdx")));
    }

    [Fact]
    public void ExplicitRustrakModeSelectsImmediatelyAndIgnoresProbes()
    {
        var hyper = new FakeReporter();
        var rust = new FakeReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.Rustrak, LogThreshold = TelemetryLevel.Trace };
        using var manager = new TelemetryManager(config, "winui-test", hyper, rust,
            () => Task.FromResult(true), () => Task.FromResult(false),
            _ => { }, startLoops: true, buildDefaultReporters: false);

        Assert.Equal(ActiveBackend.Rustrak, manager.CurrentBackend);
        manager.CaptureMessage(TelemetryLevel.Info, "target", "explicit-rustrak");
        manager.Flush(TimeSpan.FromSeconds(5));

        Assert.Equal(new[] { "explicit-rustrak" }, rust.Messages);
        Assert.Empty(hyper.Messages);
    }

    [Fact]
    public void ExplicitHyperDxModeSelectsImmediately()
    {
        var hyper = new FakeReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.HyperDx, LogThreshold = TelemetryLevel.Trace };
        using var manager = ManagerWith(hyper, config, startLoops: false);

        Assert.Equal(ActiveBackend.HyperDx, manager.CurrentBackend);
    }

    [Fact]
    public void OffModeDropsEverything()
    {
        var fake = new FakeReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.Off, LogThreshold = TelemetryLevel.Trace };
        using var manager = ManagerWith(fake, config, startLoops: true);

        manager.CaptureError(new InvalidOperationException("dropped"), "test");
        manager.CaptureMessage(TelemetryLevel.Error, "target", "dropped-too");
        manager.Flush(TimeSpan.FromMilliseconds(200));

        Assert.Equal(0, manager.QueuedEventCount);
        Assert.Equal(ActiveBackend.Noop, manager.CurrentBackend);
        Assert.Empty(fake.Messages);
        Assert.Empty(fake.Errors);
    }

    [Fact]
    public void ReporterThrowsDispatcherSurvivesAndDeliversNextEvent()
    {
        var throwing = new ThrowOnceReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.HyperDx, LogThreshold = TelemetryLevel.Trace };
        using var manager = new TelemetryManager(config, "winui-test", throwing, null, null, null,
            _ => { }, startLoops: false, buildDefaultReporters: false);

        manager.CaptureMessage(TelemetryLevel.Info, "target", "first-will-throw");
        manager.CaptureMessage(TelemetryLevel.Info, "target", "second-must-arrive");
        manager.StartBackgroundLoops();
        manager.Flush(TimeSpan.FromSeconds(5));

        Assert.Equal(2, throwing.Attempts);
        Assert.Equal(new[] { "second-must-arrive" }, throwing.Messages);
    }

    [Fact]
    public void ReentrantCaptureFromReporterIsDropped()
    {
        var reentrant = new ReentrantReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.HyperDx, LogThreshold = TelemetryLevel.Trace };
        using var manager = new TelemetryManager(config, "winui-test", reentrant, null, null, null,
            _ => { }, startLoops: false, buildDefaultReporters: false);
        reentrant.Manager = manager;

        manager.CaptureMessage(TelemetryLevel.Info, "target", "outer");
        manager.StartBackgroundLoops();
        manager.Flush(TimeSpan.FromSeconds(5));

        Assert.Equal(new[] { "outer" }, reentrant.Messages);
    }

    private sealed class ReentrantReporter : ITelemetryReporter
    {
        public TelemetryManager? Manager { get; set; }
        public List<string> Messages { get; } = new();

        public void CaptureError(Exception exception, string context) { }

        public void CaptureMessage(TelemetryLevel level, string target, string message)
        {
            Messages.Add(message);
            // Вложенный capture с диспетчерского потока обязан дропаться, не зацикливаться.
            Manager?.CaptureMessage(TelemetryLevel.Info, "target", "nested");
            Manager?.CaptureError(new InvalidOperationException("nested-error"), "nested");
            Manager?.Flush(TimeSpan.FromSeconds(1)); // reentry-гард: не виснет на себе
        }

        public void Flush(TimeSpan timeout) { }
    }

    [Fact]
    public void FlushDeadlineReachesReporter()
    {
        var fake = new FakeReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.HyperDx, LogThreshold = TelemetryLevel.Trace };
        using var manager = ManagerWith(fake, config, startLoops: false);

        manager.CaptureMessage(TelemetryLevel.Info, "target", "flush-me");
        manager.StartBackgroundLoops();
        manager.Flush(TimeSpan.FromSeconds(3));

        var flush = Assert.Single(fake.Flushes);
        Assert.True(flush > TimeSpan.FromSeconds(1) && flush <= TimeSpan.FromSeconds(3),
            $"reporter flush timeout was {flush}");
    }

    [Fact]
    public void DisposeIsIdempotentAndPostDisposeIsNoOp()
    {
        var fake = new FakeReporter();
        var config = new TelemetryConfig { Backend = TelemetryBackend.HyperDx, LogThreshold = TelemetryLevel.Trace };
        var manager = ManagerWith(fake, config, startLoops: true);

        manager.Dispose();
        manager.Dispose();

        manager.CaptureMessage(TelemetryLevel.Info, "target", "after-dispose");
        manager.CaptureError(new InvalidOperationException("after-dispose"), "test");
        manager.Flush(TimeSpan.FromMilliseconds(100));

        Assert.Equal(0, manager.QueuedEventCount);
        Assert.Empty(fake.Messages);
        Assert.Empty(fake.Errors);
    }

    [Fact]
    public void BothDownHangingEndpointCtorFastFirstSelectionWithinTwoTimeouts()
    {
        using var hanging = new HangingListener();
        var lines = new List<string>();
        var linesLock = new object();
        void Sink(string line) { lock (linesLock) lines.Add(line); }

        var timeout = TimeSpan.FromMilliseconds(1500);
        var config = new TelemetryConfig
        {
            Backend = TelemetryBackend.Auto,
            HyperDxEndpoint = $"http://127.0.0.1:{hanging.Port}",
            HyperDxApiKey = "dead-key",
            HealthcheckTimeout = timeout,
            RecheckInterval = TimeSpan.FromSeconds(1),
        };

        var watch = System.Diagnostics.Stopwatch.StartNew();
        using var manager = new TelemetryManager(config, "winui-test",
            null, null, null, null, Sink, startLoops: true, buildDefaultReporters: true);
        watch.Stop();

        // Пробы — фоном: конструктор обязан вернуться задолго до healthcheck-таймаута.
        Assert.True(watch.Elapsed < timeout, $"ctor took {watch.Elapsed} vs probe timeout {timeout}");
        manager.CaptureError(new InvalidOperationException("both-down-boom"), "test");

        var deadline = DateTime.UtcNow + timeout + timeout + TimeSpan.FromSeconds(1);
        var sawNoopWarning = false;
        while (DateTime.UtcNow < deadline && !sawNoopWarning)
        {
            lock (linesLock) sawNoopWarning = lines.Any(line => line.Contains("backend -> noop"));
            if (!sawNoopWarning) Thread.Sleep(10);
        }

        Assert.True(sawNoopWarning, "first selection (Noop + warning) must complete within ~2x timeout");
        Assert.Equal(ActiveBackend.Noop, manager.CurrentBackend);
    }
}
