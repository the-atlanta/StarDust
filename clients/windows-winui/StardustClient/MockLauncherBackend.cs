namespace Stardust.Client;

/// <summary>
/// In-memory реализация для разработки UI и тестов: те же модели и та же
/// семантика частичного патча, что у gRPC-бэкенда, но без ядра.
/// </summary>
public sealed class MockLauncherBackend : ILauncherBackend
{
    private static readonly DateTimeOffset LogEpoch =
        new(2026, 12, 8, 19, 0, 0, TimeSpan.FromHours(3));

    private readonly object _gate = new();
    private readonly IReadOnlyList<LauncherLogEntry> _logs;
    private LauncherSettings _settings;

    public MockLauncherBackend(
        LauncherSettings? settings = null,
        IEnumerable<LauncherLogEntry>? logs = null)
    {
        _settings = settings ?? new LauncherSettings();
        _logs = logs?.ToArray() ?? SampleLogs;
    }

    public Task<CoreVersion> VersionAsync(CancellationToken cancellationToken = default)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult(new CoreVersion("mock", "1"));
    }

    public Task<bool> HealthAsync(CancellationToken cancellationToken = default)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult(true);
    }

    public Task<LauncherSettings> GetSettingsAsync(CancellationToken cancellationToken = default)
    {
        cancellationToken.ThrowIfCancellationRequested();
        lock (_gate)
        {
            return Task.FromResult(_settings);
        }
    }

    public Task<LauncherSettings> UpdateSettingsAsync(
        LauncherSettingsPatch patch,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(patch);
        cancellationToken.ThrowIfCancellationRequested();
        lock (_gate)
        {
            _settings = _settings with
            {
                DynamicColor = patch.DynamicColor ?? _settings.DynamicColor,
                LegacyDesign = patch.LegacyDesign ?? _settings.LegacyDesign,
                Animations = patch.Animations ?? _settings.Animations,
            };
            return Task.FromResult(_settings);
        }
    }

    public Task<IReadOnlyList<LauncherLogEntry>> GetLogsAsync(CancellationToken cancellationToken = default)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult(_logs);
    }

    public static IReadOnlyList<LauncherLogEntry> SampleLogs { get; } = BuildSampleLogs();

    private static IReadOnlyList<LauncherLogEntry> BuildSampleLogs()
    {
        (LauncherLogLevel Level, string Target, string Message)[] rows =
        {
            (LauncherLogLevel.Info, "core::launch", "Проверяем сборку"),
            (LauncherLogLevel.Debug, "core::modpack", "Манифест загружен из кеша"),
            (LauncherLogLevel.Info, "Render thread", "Загружаем ресурсы Minecraft"),
            (LauncherLogLevel.Debug, "Worker", "Подготовка текстур"),
            (LauncherLogLevel.Warn, "Render thread", "Предпочтительный шейдер недоступен"),
            (LauncherLogLevel.Error, "Render thread", "Не удалось загрузить тестовый пакет"),
            (LauncherLogLevel.Unspecified, "stderr", "Процесс завершил тестовую сессию"),
        };

        return rows
            .Select((row, index) => new LauncherLogEntry(
                LogEpoch.AddSeconds(index),
                row.Level,
                row.Target,
                row.Message))
            .ToArray();
    }
}
