namespace Stardust.Client;

public enum LauncherLogLevel
{
    Unspecified = 0,
    Debug = 1,
    Info = 2,
    Warn = 3,
    Error = 4,
}

/// <summary>Строка журнала ядра (proto <c>stardust.core.v1.LogEntry</c>).</summary>
public sealed record LauncherLogEntry(
    DateTimeOffset Timestamp,
    LauncherLogLevel Level,
    string Target,
    string Message)
{
    public string LevelText => Level switch
    {
        LauncherLogLevel.Debug => "DEBUG",
        LauncherLogLevel.Info => "INFO",
        LauncherLogLevel.Warn => "WARN",
        LauncherLogLevel.Error => "ERROR",
        _ => "-----",
    };

    public string Rendered => $"{Timestamp:HH:mm:ss} {LevelText,-5} {Target}: {Message}";
}
