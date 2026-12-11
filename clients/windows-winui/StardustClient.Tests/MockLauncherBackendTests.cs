using Stardust.Client;
using Xunit;

namespace Stardust.Client.Tests;

public sealed class MockLauncherBackendTests
{
    [Fact]
    public async Task UpdateSettings_PreservesOmittedFields()
    {
        var backend = new MockLauncherBackend(
            new LauncherSettings(DynamicColor: true, LegacyDesign: false, Animations: true));

        var updated = await backend.UpdateSettingsAsync(new LauncherSettingsPatch(Animations: false));

        Assert.False(updated.Animations);
        Assert.True(updated.DynamicColor);
        Assert.False(updated.LegacyDesign);

        var stored = await backend.GetSettingsAsync();
        Assert.Equal(updated, stored);
    }

    [Fact]
    public async Task UpdateSettings_AppliesEveryExplicitField()
    {
        var backend = new MockLauncherBackend();

        var updated = await backend.UpdateSettingsAsync(
            new LauncherSettingsPatch(DynamicColor: false, LegacyDesign: true, Animations: false));

        Assert.False(updated.DynamicColor);
        Assert.True(updated.LegacyDesign);
        Assert.False(updated.Animations);
    }

    [Fact]
    public async Task EmptyPatch_LeavesSettingsUntouched()
    {
        var backend = new MockLauncherBackend(
            new LauncherSettings(DynamicColor: false, LegacyDesign: true, Animations: false));

        var updated = await backend.UpdateSettingsAsync(new LauncherSettingsPatch());

        Assert.Equal(new LauncherSettings(DynamicColor: false, LegacyDesign: true, Animations: false), updated);
    }

    [Fact]
    public async Task GetLogs_ReturnsNonEmptySample()
    {
        var backend = new MockLauncherBackend();

        var logs = await backend.GetLogsAsync();

        Assert.NotEmpty(logs);
        Assert.All(logs, entry =>
        {
            Assert.False(string.IsNullOrWhiteSpace(entry.Target));
            Assert.False(string.IsNullOrWhiteSpace(entry.Message));
        });
    }

    [Fact]
    public async Task VersionAndHealth_ReportMockMode()
    {
        var backend = new MockLauncherBackend();

        var version = await backend.VersionAsync();

        Assert.Equal("mock", version.Core);
        Assert.True(await backend.HealthAsync());
    }
}
