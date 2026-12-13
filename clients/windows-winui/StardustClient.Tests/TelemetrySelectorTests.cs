using Xunit;

namespace Stardust.Client.Tests;

/// <summary>Двойной бэкенд: чистый селектор (те же случаи, что Rust/Swift).</summary>
public sealed class TelemetrySelectorTests
{
    [Fact]
    public void AutoBothAlivePrefersHyperDx() =>
        Assert.Equal(ActiveBackend.HyperDx,
            TelemetrySelector.NextBackend(TelemetryBackend.Auto, ActiveBackend.Noop, true, true));

    [Fact]
    public void AutoOnlyRustrakAliveUsesRustrak() =>
        Assert.Equal(ActiveBackend.Rustrak,
            TelemetrySelector.NextBackend(TelemetryBackend.Auto, ActiveBackend.Noop, false, true));

    [Fact]
    public void AutoBothDeadIsNoop() =>
        Assert.Equal(ActiveBackend.Noop,
            TelemetrySelector.NextBackend(TelemetryBackend.Auto, ActiveBackend.Rustrak, false, false));

    [Fact]
    public void AutoHyperDxReturnedSwitchesFromRustrak() =>
        Assert.Equal(ActiveBackend.HyperDx,
            TelemetrySelector.NextBackend(TelemetryBackend.Auto, ActiveBackend.Rustrak, true, true));

    [Fact]
    public void AutoIgnoresCurrentWhenHyperDxDies() =>
        Assert.Equal(ActiveBackend.Rustrak,
            TelemetrySelector.NextBackend(TelemetryBackend.Auto, ActiveBackend.HyperDx, false, true));

    [Fact]
    public void ExplicitHyperDxModeIgnoresProbes()
    {
        Assert.Equal(ActiveBackend.HyperDx,
            TelemetrySelector.NextBackend(TelemetryBackend.HyperDx, ActiveBackend.Noop, false, false));
        Assert.Equal(ActiveBackend.HyperDx,
            TelemetrySelector.NextBackend(TelemetryBackend.HyperDx, ActiveBackend.Rustrak, true, true));
    }

    [Fact]
    public void ExplicitRustrakModeIgnoresProbes()
    {
        Assert.Equal(ActiveBackend.Rustrak,
            TelemetrySelector.NextBackend(TelemetryBackend.Rustrak, ActiveBackend.HyperDx, true, false));
        Assert.Equal(ActiveBackend.Rustrak,
            TelemetrySelector.NextBackend(TelemetryBackend.Rustrak, ActiveBackend.Noop, false, true));
    }

    [Fact]
    public void OffModeIsNoop() =>
        Assert.Equal(ActiveBackend.Noop,
            TelemetrySelector.NextBackend(TelemetryBackend.Off, ActiveBackend.HyperDx, true, true));

    [Fact]
    public void NeedsSwitchReflectsNextBackend()
    {
        Assert.True(TelemetrySelector.NeedsSwitch(TelemetryBackend.Auto, ActiveBackend.Noop, true, true));
        Assert.False(TelemetrySelector.NeedsSwitch(TelemetryBackend.Auto, ActiveBackend.HyperDx, true, true));
        Assert.True(TelemetrySelector.NeedsSwitch(TelemetryBackend.Auto, ActiveBackend.HyperDx, false, false));
        Assert.False(TelemetrySelector.NeedsSwitch(TelemetryBackend.Auto, ActiveBackend.Rustrak, false, true));
        Assert.False(TelemetrySelector.NeedsSwitch(TelemetryBackend.Off, ActiveBackend.Noop, true, true));
        Assert.True(TelemetrySelector.NeedsSwitch(TelemetryBackend.Off, ActiveBackend.HyperDx, true, true));
        Assert.False(TelemetrySelector.NeedsSwitch(TelemetryBackend.HyperDx, ActiveBackend.HyperDx, false, false));
        Assert.True(TelemetrySelector.NeedsSwitch(TelemetryBackend.Rustrak, ActiveBackend.Noop, true, true));
    }
}
