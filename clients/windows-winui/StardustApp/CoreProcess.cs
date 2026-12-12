using System.Diagnostics;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App;

/// <summary>
/// Ядро — отдельный компонент, но едет в комплекте: если оно не запущено,
/// лаунчер поднимает exe рядом с собой (или из STARDUST_CORE_PATH).
/// Ядро переживает закрытие лаунчера.
/// </summary>
internal static class CoreProcess
{
    public static string Address =>
        "http://" + (Environment.GetEnvironmentVariable("STARDUST_GRPC_ADDR") ?? "127.0.0.1:47627");

    public static async Task<VersionInfo> EnsureAsync(CoreClient api)
    {
        try
        {
            return await Probe(api);
        }
        catch (Exception) when (Find() is { } exe)
        {
            var start = new ProcessStartInfo(exe) { UseShellExecute = false, CreateNoWindow = true };
            if (string.IsNullOrEmpty(Environment.GetEnvironmentVariable("STARDUST_SERVER_URL")))
                start.Environment["STARDUST_SERVER_URL"] = "https://admin.zeragorn.xyz";
            Process.Start(start);
            for (var attempt = 0; ; attempt++)
            {
                await Task.Delay(500);
                try { return await Probe(api); }
                catch (Exception) when (attempt < 30) { }
            }
        }
    }

    private static async Task<VersionInfo> Probe(CoreClient api) =>
        await api.Core.GetVersionAsync(new Empty(), deadline: DateTime.UtcNow.AddSeconds(3));

    private static string? Find()
    {
        var configured = Environment.GetEnvironmentVariable("STARDUST_CORE_PATH");
        if (File.Exists(configured)) return configured;
        var bundled = Path.Combine(AppContext.BaseDirectory, "stardust-core.exe");
        return File.Exists(bundled) ? bundled : null;
    }
}
