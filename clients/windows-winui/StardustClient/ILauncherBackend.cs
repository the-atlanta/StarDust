namespace Stardust.Client;

/// <summary>
/// Операции ядра, которые нужны UI. Реализации: gRPC (<see cref="GrpcLauncherBackend"/>)
/// и mock (<see cref="MockLauncherBackend"/>). UI не знает про protobuf-типы.
/// </summary>
public interface ILauncherBackend
{
    Task<CoreVersion> VersionAsync(CancellationToken cancellationToken = default);

    Task<bool> HealthAsync(CancellationToken cancellationToken = default);

    Task<LauncherSettings> GetSettingsAsync(CancellationToken cancellationToken = default);

    /// <summary>Частичное обновление: поля патча со значением <c>null</c> не меняются.</summary>
    Task<LauncherSettings> UpdateSettingsAsync(LauncherSettingsPatch patch, CancellationToken cancellationToken = default);

    Task<IReadOnlyList<LauncherLogEntry>> GetLogsAsync(CancellationToken cancellationToken = default);
}
