using System.Globalization;
using System.Text;
using System.Text.Json;
using Microsoft.Extensions.Logging;
using OpenTelemetry;
using OpenTelemetry.Logs;
using OpenTelemetry.Resources;

namespace Stardust.Client;

/// <summary>
/// Репортер HyperDX: OTLP/HTTP JSON поверх OpenTelemetry logs (MEL-бридж).
/// Stock OTLP-экспортер .NET не умеет HttpJson (проверено на 1.10/1.12/1.21:
/// в <c>OtlpExportProtocol</c> только Grpc/HttpProtobuf), поэтому JSON-сериализация
/// и POST — как в Swift <c>JsonOtlpLogExporter</c>: синхронный simple-процессор,
/// падение экспорта = дроп (единственная буферизация — очередь менеджера).
/// </summary>
public sealed class HyperDxReporter : ITelemetryReporter, IDisposable
{
    /// <summary>Таймаут одного экспорта (Swift/Rust <c>DEFAULT_TIMEOUT</c>).</summary>
    internal static readonly TimeSpan DefaultTimeout = TimeSpan.FromSeconds(5);

    private static readonly HttpClient Http = new();

    private readonly ILoggerFactory _factory;
    private readonly ILogger _logger;
    private readonly string _component;

    public HyperDxReporter(string endpoint, string apiKey, string component)
    {
        _component = component;
        var normalized = NormalizeEndpoint(endpoint);
        if (!Uri.TryCreate(normalized, UriKind.Absolute, out _))
            throw new ArgumentException($"Invalid HyperDX endpoint: {endpoint}", nameof(endpoint));
        var processor = new JsonLogProcessor(normalized, apiKey, component);
        _factory = LoggerFactory.Create(builder =>
        {
            builder.SetMinimumLevel(Microsoft.Extensions.Logging.LogLevel.Trace);
            builder.AddOpenTelemetry(options =>
            {
                options.IncludeScopes = true;
                options.IncludeFormattedMessage = true;
                options.SetResourceBuilder(ResourceBuilder.CreateDefault().AddService(component));
                options.AddProcessor(processor);
            });
        });
        _logger = _factory.CreateLogger(component);
    }

    public void CaptureError(Exception exception, string context)
    {
        ArgumentNullException.ThrowIfNull(exception);
        using var scope = _logger.BeginScope(ScopeState(context));
        // MEL-бридж сам добавит exception.type/message/stacktrace из исключения.
        _logger.LogError(exception, "{Message}", exception.Message);
        // Плюс дублирующий plain ERROR: сообщение видно и как обычный лог.
        _logger.LogError("{Message}", exception.Message);
    }

    public void CaptureMessage(TelemetryLevel level, string target, string message)
    {
        using var scope = _logger.BeginScope(ScopeState(target));
        _logger.Log(MapLevel(level), "{Message}", message);
    }

    public void Flush(TimeSpan timeout)
    {
        // Simple-процессор экспортирует синхронно на emit: буфера для флаша нет.
    }

    public void Dispose() => _factory.Dispose();

    private Dictionary<string, object?> ScopeState(string targetOrContext) => new()
    {
        ["target"] = targetOrContext,
        ["context"] = targetOrContext,
        ["component"] = _component,
    };

    internal static Microsoft.Extensions.Logging.LogLevel MapLevel(TelemetryLevel level) => level switch
    {
        TelemetryLevel.Trace => Microsoft.Extensions.Logging.LogLevel.Trace,
        TelemetryLevel.Debug => Microsoft.Extensions.Logging.LogLevel.Debug,
        TelemetryLevel.Info => Microsoft.Extensions.Logging.LogLevel.Information,
        TelemetryLevel.Warn => Microsoft.Extensions.Logging.LogLevel.Warning,
        TelemetryLevel.Error => Microsoft.Extensions.Logging.LogLevel.Error,
        _ => Microsoft.Extensions.Logging.LogLevel.Information,
    };

    /// <summary>
    /// Ровно один суффикс <c>/v1/logs</c>: повторы схлопываются, отсутствующий
    /// дописывается; endpoint с query не трогаем (зеркало Rust/Swift).
    /// </summary>
    internal static string NormalizeEndpoint(string endpoint)
    {
        var baseUrl = endpoint.Trim().TrimEnd('/');
        if (baseUrl.Contains('?')) return baseUrl;
        while (baseUrl.EndsWith("/v1/logs", StringComparison.Ordinal))
        {
            baseUrl = baseUrl[..^"/v1/logs".Length].TrimEnd('/');
        }
        return $"{baseUrl}/v1/logs";
    }

    /// <summary>Простой процессор: экспорт синхронно в OnEnd, на потоке диспетчера.</summary>
    private sealed class JsonLogProcessor(string endpoint, string apiKey, string component)
        : BaseProcessor<LogRecord>
    {
        public override void OnEnd(LogRecord record) => Export(record, endpoint, apiKey, component);

        protected override bool OnForceFlush(int timeoutMilliseconds) => true;

        protected override bool OnShutdown(int timeoutMilliseconds) => true;
    }

    private static void Export(LogRecord record, string endpoint, string apiKey, string component)
    {
        try
        {
            var body = Serialize(record, component);
            using var request = new HttpRequestMessage(HttpMethod.Post, endpoint)
            {
                Content = new ByteArrayContent(body),
            };
            request.Content.Headers.ContentType = new System.Net.Http.Headers.MediaTypeHeaderValue("application/json");
            request.Headers.TryAddWithoutValidation("authorization", apiKey);
            using var cts = new CancellationTokenSource(DefaultTimeout);
            using var response = Http.Send(request, cts.Token);
        }
        catch
        {
            // Экспорт упал — событие просто дропнуто (Swift/Rust политика).
        }
    }

    /// <summary>OTLP/JSON <c>ExportLogsServiceRequest</c> для одной записи (как Swift).</summary>
    internal static byte[] Serialize(LogRecord record, string component)
    {
        var payload = new Dictionary<string, object?>
        {
            ["resourceLogs"] = new object[]
            {
                new Dictionary<string, object?>
                {
                    ["resource"] = new Dictionary<string, object?>
                    {
                        ["attributes"] = Attributes(
                            new[] { new KeyValuePair<string, object?>("service.name", component) }),
                    },
                    ["scopeLogs"] = new object[]
                    {
                        new Dictionary<string, object?>
                        {
                            ["scope"] = new Dictionary<string, object?>
                            {
                                ["name"] = record.CategoryName ?? component,
                            },
                            ["logRecords"] = new object[] { RecordJson(record) },
                        },
                    },
                },
            },
        };
        return JsonSerializer.SerializeToUtf8Bytes(payload);
    }

    private static Dictionary<string, object?> RecordJson(LogRecord record)
    {
        var json = new Dictionary<string, object?>
        {
            ["timeUnixNano"] = UnixNano(record.Timestamp),
            ["observedTimeUnixNano"] = UnixNano(record.ObservedTimestamp == default ? record.Timestamp : record.ObservedTimestamp),
            ["severityNumber"] = SeverityNumber(record.LogLevel),
            ["severityText"] = SeverityText(record.LogLevel),
            ["body"] = new Dictionary<string, object?>
            {
                ["stringValue"] = BodyText(record),
            },
            ["attributes"] = Attributes(RecordAttributes(record)),
        };
        return json;
    }

    private static IEnumerable<KeyValuePair<string, object?>> RecordAttributes(LogRecord record)
    {
        var seen = new HashSet<string>(StringComparer.Ordinal);
        var attributes = new List<KeyValuePair<string, object?>>();
        if (record.Attributes is not null)
        {
            foreach (var attribute in record.Attributes)
            {
                attributes.Add(attribute);
                seen.Add(attribute.Key);
            }
        }
        // Страховка: exception.* должны быть в записи даже если бридж их не положил сам.
        if (record.Exception is { } exception)
        {
            if (seen.Add("exception.type"))
                attributes.Add(new("exception.type", exception.GetType().FullName ?? exception.GetType().Name));
            if (seen.Add("exception.message"))
                attributes.Add(new("exception.message", exception.Message));
            if (seen.Add("exception.stacktrace"))
                attributes.Add(new("exception.stacktrace", exception.ToString()));
        }
        return attributes;
    }

    private static string BodyText(LogRecord record) =>
        record.FormattedMessage is { Length: > 0 } formatted ? formatted : record.Body?.ToString() ?? "";

    private static object[] Attributes(IEnumerable<KeyValuePair<string, object?>> attributes) =>
        attributes.Select(attribute => (object)new Dictionary<string, object?>
        {
            ["key"] = attribute.Key,
            ["value"] = AttributeValue(attribute.Value),
        }).ToArray();

    /// <summary>OTLP JSON value mapping; int64 — строкой (как Swift).</summary>
    private static Dictionary<string, object?> AttributeValue(object? value) => value switch
    {
        null => new() { ["stringValue"] = "" },
        string s => new() { ["stringValue"] = s },
        bool b => new() { ["boolValue"] = b },
        int i => new() { ["intValue"] = i.ToString(CultureInfo.InvariantCulture) },
        long l => new() { ["intValue"] = l.ToString(CultureInfo.InvariantCulture) },
        double d => new() { ["doubleValue"] = double.IsFinite(d) ? d : 0d },
        float f => new() { ["doubleValue"] = float.IsFinite(f) ? (double)f : 0d },
        IEnumerable<object> items => new()
        {
            ["arrayValue"] = new Dictionary<string, object?>
            {
                ["values"] = items.Select(AttributeValue).ToArray(),
            },
        },
        _ => new() { ["stringValue"] = value.ToString() ?? "" },
    };

    private static string UnixNano(DateTime timestamp)
    {
        var utc = timestamp.Kind == DateTimeKind.Local
            ? timestamp.ToUniversalTime()
            : DateTime.SpecifyKind(timestamp, DateTimeKind.Utc);
        // Ticks — сотни наносекунд.
        return ((utc.Ticks - DateTime.UnixEpoch.Ticks) * 100L).ToString(CultureInfo.InvariantCulture);
    }

    /// <summary>Trace=1 .. Error=17 (Swift/Rust severity mapping).</summary>
    private static int SeverityNumber(Microsoft.Extensions.Logging.LogLevel level) => level switch
    {
        Microsoft.Extensions.Logging.LogLevel.Trace => 1,
        Microsoft.Extensions.Logging.LogLevel.Debug => 5,
        Microsoft.Extensions.Logging.LogLevel.Information => 9,
        Microsoft.Extensions.Logging.LogLevel.Warning => 13,
        Microsoft.Extensions.Logging.LogLevel.Error => 17,
        Microsoft.Extensions.Logging.LogLevel.Critical => 17,
        _ => 9,
    };

    private static string SeverityText(Microsoft.Extensions.Logging.LogLevel level) => level switch
    {
        Microsoft.Extensions.Logging.LogLevel.Trace => "trace",
        Microsoft.Extensions.Logging.LogLevel.Debug => "debug",
        Microsoft.Extensions.Logging.LogLevel.Information => "info",
        Microsoft.Extensions.Logging.LogLevel.Warning => "warn",
        Microsoft.Extensions.Logging.LogLevel.Error => "error",
        Microsoft.Extensions.Logging.LogLevel.Critical => "critical",
        _ => "info",
    };
}
