using Grpc.Core;
using Stardust.Core.V1;

namespace Stardust.Client;

/// <summary>Человеческий текст строится из kind+code; сырой текст исключений не показываем.</summary>
public static class ErrorText
{
    public static string Of(Exception error) => error switch
    {
        RpcException { StatusCode: StatusCode.Unavailable } => "Нет связи с ядром.",
        RpcException rpc => OfCode(rpc.Status.Detail),
        _ => "Не получилось выполнить действие.",
    };

    public static string Of(ErrorInfo? error)
    {
        if (error is null) return "Операция не удалась.";
        var text = error.Kind switch
        {
            ErrorKind.Unauthorized => "Вход не принят.",
            ErrorKind.Banned => "Доступ к серверу ограничен.",
            ErrorKind.DiskFull => "Не хватает места на диске.",
            ErrorKind.PermissionDenied => "Нет прав на доступ к файлам.",
            ErrorKind.NetworkTransient => "Сеть временно недоступна.",
            ErrorKind.RateLimited => "Слишком много попыток, подождите.",
            _ => OfCode(error.Code),
        };
        return text.Contains(error.Code) ? text : $"{text} ({error.Code})";
    }

    public static string OfCode(string code) => code switch
    {
        "auth.bad_credentials" => "Неверный ник или пароль.",
        "launch.busy" => "Игра уже запускается.",
        "java.vendor_not_available" => "Эта Java пока недоступна.",
        "map.upstream_not_configured" => "Карта не настроена.",
        "" => "Ядро отклонило запрос.",
        _ when code.EndsWith(".demo_mode") => "Недоступно в демо-режиме.",
        _ => $"Ошибка: {code}",
    };
}
