using System.Runtime.InteropServices;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Сводка для разработчика. Схема ключей общая с маком и GPUI и только
/// растёт: ключи не переименовываем и не убираем. Неизвестное — «—».</summary>
internal static class DeveloperInfo
{
    private static string Flag => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "StardustApp", "developer-mode");

    public static bool Enabled
    {
        get => File.Exists(Flag);
        set
        {
            if (!value) { File.Delete(Flag); return; }
            Directory.CreateDirectory(Path.GetDirectoryName(Flag)!);
            File.WriteAllText(Flag, "on");
        }
    }

    public static async Task<string> TextAsync(MainWindow shell)
    {
        var api = shell.Api;
        var core = shell.Version;
        var session = await Ask(async () => await api.Auth.GetSessionAsync(new Empty()));
        var manifest = await Ask(() => api.ManifestAsync());
        var server = (await Ask(async () => await api.Diagnostics.GetDiagnosticsSnapshotAsync(new Empty())))?.ServerStatus;
        var mods = await Ask(() => api.OptionalModsAsync());

        List<(string Key, string Value)> rows =
        [
            ("app.version", Version(typeof(DeveloperInfo))),
            ("app.channel", Channel),
            ("core.version", Or(core.Core)),
            ("core.protocol", Or($"{core.Protocol}")),
            ("core.change_id", "—"),
            ("core.demo_mode", core.DemoMode ? "true" : "false"),
            ("core.connection.state", session is null ? "unavailable" : "connected"),
            ("core.connection.address", CoreProcess.Address),
            ("core.connection.ping_ms", server is { HasPingMs: true } ? $"{server.PingMs}" : "—"),
            ("session.username", Or(session?.Profile?.Username)),
            ("session.authenticated", session is null ? "—" : session.Authenticated ? "true" : "false"),
            ("build.name", Or(manifest?.BuildKey)),
            ("build.minecraft", Or(manifest?.McVersion)),
            ("build.loader", Or(manifest?.Loader)),
            ("build.mods", mods is null ? "—" : $"{mods.Count}"),
            ("build.channel", Or(manifest?.Channel)),
            ("data.mode", core.DemoMode ? "demo" : "real"),
            ("data_dir.app", AppContext.BaseDirectory),
            ("data_dir.core", Or(Environment.GetEnvironmentVariable("STARDUST_DATA_DIR"))),
            ("os", RuntimeInformation.OSDescription),
            ("arch", RuntimeInformation.ProcessArchitecture.ToString().ToLowerInvariant()),
            ("deps.grpc-dotnet", Version(typeof(Grpc.Net.Client.GrpcChannel))),
            ("deps.protobuf", Version(typeof(Google.Protobuf.ByteString))),
            ("deps.winappsdk", Version(typeof(Microsoft.UI.Xaml.Window))),
            // Дальше — ключи только этого клиента.
            ("ui.style", WinStyle.Ten ? "windows10" : "windows11"),
            ("operation", shell.Launch.Busy ? Or(shell.Launch.Progress?.Phase) : "idle"),
            ("developer.mode", "on"),
        ];
        var width = rows.Max(r => r.Key.Length);
        return string.Join('\n', rows.Select(r => $"{r.Key.PadRight(width)}: {r.Value}"));
    }

#if DEBUG
    private const string Channel = "debug";
#else
    private const string Channel = "release";
#endif

    private static string Or(string? value) => string.IsNullOrEmpty(value) ? "—" : value;

    private static string Version(Type type) => type.Assembly.GetName().Version?.ToString(3) ?? "—";

    private static async Task<T?> Ask<T>(Func<Task<T>> call) where T : class
    {
        try { return await call(); }
        catch (Exception) { return null; }
    }
}
