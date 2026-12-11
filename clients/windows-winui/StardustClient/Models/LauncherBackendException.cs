namespace Stardust.Client;

public enum LauncherBackendErrorKind
{
    /// <summary>Ядро недоступно или не отвечает.</summary>
    Unavailable,

    /// <summary>Ядро ещё не поддерживает операцию.</summary>
    Unsupported,

    /// <summary>Ядро отклонило запрос (права, авторизация).</summary>
    Rejected,

    /// <summary>Прочие ошибки обращения к ядру.</summary>
    Failed,
}

/// <summary>
/// Дружелюбная ошибка обращения к ядру: <see cref="GrpcLauncherBackend"/>
/// переводит в неё <c>Grpc.Core.RpcException</c> с понятным русским текстом.
/// </summary>
public sealed class LauncherBackendException : Exception
{
    public LauncherBackendException(LauncherBackendErrorKind kind, string message, Exception? innerException = null)
        : base(message, innerException)
    {
        Kind = kind;
    }

    public LauncherBackendErrorKind Kind { get; }
}
