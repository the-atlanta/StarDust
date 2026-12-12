using Grpc.Core;
using Grpc.Net.Client;
using Stardust.Core.V1;

namespace Stardust.Client;

/// <summary>Ключ инстанса: уточняется по манифесту, который отдаёт ядро.</summary>
public sealed record InstanceKey(string ServerId, string BuildKey, string Loader, string Channel)
{
    public static readonly InstanceKey Default = new("stardust", "main", "neoforge", "stable");

    public InstanceKey Resolve(ManifestState m) => new(
        Pick(m.ServerId, ServerId), Pick(m.BuildKey, BuildKey), Pick(m.Loader, Loader), Pick(m.Channel, Channel));

    private static string Pick(string value, string fallback) => string.IsNullOrEmpty(value) ? fallback : value;

    public GetInstanceRequest ToInstanceRequest() =>
        new() { ServerId = ServerId, BuildKey = BuildKey, Loader = Loader, Channel = Channel };

    public LaunchRequest ToLaunchRequest() =>
        new() { ServerId = ServerId, BuildKey = BuildKey, Loader = Loader, Channel = Channel };
}

/// <summary>
/// Все сервисы локального ядра на одном канале. Клиент не содержит логики
/// и не видит секретов: он только вызывает ядро и рисует ответы.
/// </summary>
public sealed class CoreClient : IDisposable
{
    public const string DefaultAddress = "http://127.0.0.1:47627";

    private readonly GrpcChannel _channel;

    public CoreClient(string address = DefaultAddress)
    {
        _channel = GrpcChannel.ForAddress(address, new GrpcChannelOptions { MaxReceiveMessageSize = 64 * 1024 * 1024 });
        Core = new(_channel);
        Settings = new(_channel);
        Logs = new(_channel);
        Auth = new(_channel);
        Modpack = new(_channel);
        Minecraft = new(_channel);
        Diagnostics = new(_channel);
        Update = new(_channel);
        Map = new(_channel);
        Achievements = new(_channel);
        Stats = new(_channel);
        Account = new(_channel);
        News = new(_channel);
        Assets = new(_channel);
        Packs = new(_channel);
        Launcher = new(_channel);
    }

    public CoreService.CoreServiceClient Core { get; }
    public SettingsService.SettingsServiceClient Settings { get; }
    public LogService.LogServiceClient Logs { get; }
    public AuthService.AuthServiceClient Auth { get; }
    public ModpackService.ModpackServiceClient Modpack { get; }
    public MinecraftService.MinecraftServiceClient Minecraft { get; }
    public DiagnosticsService.DiagnosticsServiceClient Diagnostics { get; }
    public UpdateService.UpdateServiceClient Update { get; }
    public MapService.MapServiceClient Map { get; }
    public AchievementsService.AchievementsServiceClient Achievements { get; }
    public ServerStatsService.ServerStatsServiceClient Stats { get; }
    public AccountService.AccountServiceClient Account { get; }
    public NewsService.NewsServiceClient News { get; }
    public AssetsService.AssetsServiceClient Assets { get; }
    public PackService.PackServiceClient Packs { get; }
    public LauncherService.LauncherServiceClient Launcher { get; }

    public InstanceKey Instance { get; private set; } = InstanceKey.Default;

    /// <summary>Только то, что игроку можно переключать: необязательные .jar из mods/
    /// (как на маке). Конфиги и картинки сборки в список не попадают.
    /// Демо-ядро отдаёт id без папки — их тоже считаем модами.</summary>
    public async Task<List<ModChoiceInfo>> OptionalModsAsync()
    {
        var all = (await Modpack.GetModChoicesAsync(Instance.ToInstanceRequest())).Choices;
        return all.Where(m => m.Optional && IsMod(m.ModId)).ToList();
    }

    private static bool IsMod(string id) =>
        !id.Contains('/') || (id.StartsWith("mods/", StringComparison.Ordinal) && id.EndsWith(".jar", StringComparison.Ordinal));

    public static string ModName(ModChoiceInfo mod)
    {
        var name = mod.DisplayName.Length > 0 ? mod.DisplayName : mod.ModId;
        name = name[(name.LastIndexOf('/') + 1)..];
        return name.EndsWith(".jar", StringComparison.Ordinal) ? name[..^4] : name;
    }

    public async Task<ManifestState> ManifestAsync()
    {
        var manifest = await Modpack.GetManifestStateAsync(Instance.ToInstanceRequest());
        Instance = Instance.Resolve(manifest);
        return manifest;
    }

    public static bool IsTerminal(string state) => state is "succeeded" or "failed" or "cancelled";

    /// <summary>Читает поток операции до конечного состояния и возвращает последний снимок.</summary>
    public static async Task<OperationSnapshot?> WatchAsync(
        AsyncServerStreamingCall<OperationSnapshot> call,
        Action<OperationSnapshot> progress,
        CancellationToken cancellation = default)
    {
        OperationSnapshot? last = null;
        using (call)
        {
            while (await call.ResponseStream.MoveNext(cancellation))
            {
                last = call.ResponseStream.Current;
                progress(last);
                if (IsTerminal(last.State)) break;
            }
        }
        return last;
    }

    public void Dispose() => _channel.Dispose();
}
