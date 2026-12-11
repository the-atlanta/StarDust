using Grpc.Core;
using Grpc.Net.Client;
using Stardust.Core.V1;

namespace Stardust.Client;

/// <summary>
/// gRPC-бэкенд к локальному ядру Stardust по plaintext-каналу loopback.
/// Protobuf-типы остаются внутри библиотеки: наружу отдаются обычные C#-модели.
/// </summary>
public sealed class GrpcLauncherBackend : ILauncherBackend, IDisposable
{
    public const string DefaultAddress = "http://127.0.0.1:47627";

    private readonly GrpcChannel _channel;
    private readonly CoreService.CoreServiceClient _core;
    private readonly SettingsService.SettingsServiceClient _settings;
    private readonly TimeSpan _timeout;

    public GrpcLauncherBackend(string address = DefaultAddress, TimeSpan? timeout = null)
    {
        if (string.IsNullOrWhiteSpace(address))
        {
            throw new ArgumentException("Адрес ядра не задан.", nameof(address));
        }

        _channel = GrpcChannel.ForAddress(address);
        _core = new CoreService.CoreServiceClient(_channel);
        _settings = new SettingsService.SettingsServiceClient(_channel);
        _timeout = timeout ?? TimeSpan.FromSeconds(3);
    }

    public async Task<CoreVersion> VersionAsync(CancellationToken cancellationToken = default)
    {
        var reply = await SendAsync(
            () => _core.GetVersionAsync(new Empty(), Options(cancellationToken)),
            cancellationToken).ConfigureAwait(false);
        return new CoreVersion(reply.Core, reply.Protocol);
    }

    public async Task<bool> HealthAsync(CancellationToken cancellationToken = default)
    {
        var reply = await SendAsync(
            () => _core.HealthAsync(new Empty(), Options(cancellationToken)),
            cancellationToken).ConfigureAwait(false);
        return reply.Serving;
    }

    public async Task<LauncherSettings> GetSettingsAsync(CancellationToken cancellationToken = default)
    {
        var reply = await SendAsync(
            () => _settings.GetSettingsAsync(new Empty(), Options(cancellationToken)),
            cancellationToken).ConfigureAwait(false);
        return MapSettings(reply);
    }

    public async Task<LauncherSettings> UpdateSettingsAsync(
        LauncherSettingsPatch patch,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(patch);

        var request = new SettingsPatch();
        if (patch.DynamicColor is { } dynamicColor)
        {
            request.DynamicColor = dynamicColor;
        }

        if (patch.LegacyDesign is { } legacyDesign)
        {
            request.LegacyDesign = legacyDesign;
        }

        if (patch.Animations is { } animations)
        {
            request.Animations = animations;
        }

        var reply = await SendAsync(
            () => _settings.UpdateSettingsAsync(request, Options(cancellationToken)),
            cancellationToken).ConfigureAwait(false);
        return MapSettings(reply);
    }

    public Task<IReadOnlyList<LauncherLogEntry>> GetLogsAsync(CancellationToken cancellationToken = default)
    {
        // В контракте ещё нет RPC логов (см. proto/stardust/core/v1/core.proto).
        // Не имитируем успех: UI покажет это сообщение.
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromException<IReadOnlyList<LauncherLogEntry>>(
            new NotSupportedException("Ядро пока не предоставляет RPC логов."));
    }

    public void Dispose() => _channel.Dispose();

    private CallOptions Options(CancellationToken cancellationToken) =>
        new(deadline: DateTime.UtcNow.Add(_timeout), cancellationToken: cancellationToken);

    private static async Task<T> SendAsync<T>(Func<AsyncUnaryCall<T>> call, CancellationToken cancellationToken)
    {
        try
        {
            return await call().ResponseAsync.ConfigureAwait(false);
        }
        catch (RpcException error)
        {
            throw MapRpcError(error, cancellationToken);
        }
    }

    private static Exception MapRpcError(RpcException error, CancellationToken cancellationToken)
    {
        if (cancellationToken.IsCancellationRequested)
        {
            return new OperationCanceledException("Запрос к ядру отменён.", error, cancellationToken);
        }

        return error.StatusCode switch
        {
            StatusCode.Unavailable or StatusCode.DeadlineExceeded or StatusCode.Cancelled or StatusCode.ResourceExhausted =>
                new LauncherBackendException(
                    LauncherBackendErrorKind.Unavailable,
                    "Не удалось подключиться к локальному ядру Stardust. Проверьте, что демон запущен на 127.0.0.1:47627.",
                    error),
            StatusCode.Unimplemented =>
                new LauncherBackendException(
                    LauncherBackendErrorKind.Unsupported,
                    "Ядро пока не поддерживает эту операцию.",
                    error),
            StatusCode.PermissionDenied or StatusCode.Unauthenticated =>
                new LauncherBackendException(
                    LauncherBackendErrorKind.Rejected,
                    "Ядро отклонило запрос: нет прав доступа.",
                    error),
            _ => new LauncherBackendException(
                LauncherBackendErrorKind.Failed,
                $"Ошибка обращения к ядру: {error.Status.Detail}",
                error),
        };
    }

    private static LauncherSettings MapSettings(Settings dto) =>
        new(dto.DynamicColor, dto.LegacyDesign, dto.Animations);
}
