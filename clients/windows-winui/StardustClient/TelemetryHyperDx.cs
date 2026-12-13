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

    // MEL scope в OTel 1.21 не попадает в LogRecord.Attributes — тащим свойства
    // в экспортёр через ambient-словарь (процессор синхронный на том же потоке).
    private static readonly AsyncLocal<Dictionary<string, object?>?> AmbientScope = new();

    public HyperDxReporter(string endpoint, string apiKey, string component)
    {
        _component = component;
        var normalized = NormalizeEndpoint(endpoint);
        if (!Uri.TryCreate(normalized, UriKind.Absolute, out _))
            throw new ArgumentException("Invalid HyperDX endpoint.", nameof(endpoint));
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

    public void CaptureError(Exception exception, string context) => CaptureError(exception, context, null);

    /// <summary>Ошибка со стеком, снятым менеджером на call-site (если задан — он выигрывает у MEL).</summary>
    public void CaptureError(Exception exception, string context, string? stackTraceText)
    {
        ArgumentNullException.ThrowIfNull(exception);
        var previous = AmbientScope.Value;
        AmbientScope.Value = ErrorScope(context, stackTraceText);
        try
        {
            using var scope = _logger.BeginScope(ErrorScope(context, stackTraceText));
            // MEL-бридж сам добавит exception.type/message/stacktrace из исключения.
            _logger.LogError(exception, "{Message}", exception.Message);
            // Плюс дублирующий plain ERROR: сообщение видно и как обычный лог.
            _logger.LogError("{Message}", exception.Message);
        }
        finally { AmbientScope.Value = previous; }
    }

    public void CaptureMessage(TelemetryLevel level, string target, string message)
    {
        // Off → LogLevel.None в MapLevel: MEL такую запись не эмитит вовсе.
        var previous = AmbientScope.Value;
        AmbientScope.Value = MessageScope(target);
        try
        {
            using var scope = _logger.BeginScope(MessageScope(target));
            _logger.Log(MapLevel(level), "{Message}", message);
        }
        finally { AmbientScope.Value = previous; }
    }

    public void Flush(TimeSpan timeout)
    {
        // Simple-процессор экспортирует синхронно на emit: буфера для флаша нет.
    }

    public void Dispose() => _factory.Dispose();

    /// <summary>Scope ошибки: target + context + component (+ внутренний stored-стек).</summary>
    private Dictionary<string, object?> ErrorScope(string context, string? stackTraceText)
    {
        var scope = new Dictionary<string, object?>
        {
            ["target"] = context,
            ["context"] = context,
            ["component"] = _component,
        };
        if (!string.IsNullOrEmpty(stackTraceText))
            scope[StoredStacktraceKey] = stackTraceText;
        return scope;
    }

    /// <summary>Scope сообщения: target + component (без лишнего context).</summary>
    private Dictionary<string, object?> MessageScope(string target) => new()
    {
        ["target"] = target,
        ["component"] = _component,
    };

    /// <summary>Внутренний ключ scope со стеком call-site; в wire превращается в exception.stacktrace.</summary>
    private const string StoredStacktraceKey = "telemetry.storedStacktrace";

    internal static Microsoft.Extensions.Logging.LogLevel MapLevel(TelemetryLevel level) => level switch
    {
        TelemetryLevel.Trace => Microsoft.Extensions.Logging.LogLevel.Trace,
        TelemetryLevel.Debug => Microsoft.Extensions.Logging.LogLevel.Debug,
        TelemetryLevel.Info => Microsoft.Extensions.Logging.LogLevel.Information,
        TelemetryLevel.Warn => Microsoft.Extensions.Logging.LogLevel.Warning,
        TelemetryLevel.Error => Microsoft.Extensions.Logging.LogLevel.Error,
        TelemetryLevel.Off => Microsoft.Extensions.Logging.LogLevel.None,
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
        public override void OnEnd(LogRecord record) =>
            Export(record, endpoint, apiKey, component, AmbientScope.Value);

        protected override bool OnForceFlush(int timeoutMilliseconds) => true;

        protected override bool OnShutdown(int timeoutMilliseconds) => true;
    }

    private static void Export(LogRecord record, string endpoint, string apiKey, string component,
        IReadOnlyDictionary<string, object?>? ambientScope)
    {
        try
        {
            var body = Serialize(record, component, ambientScope);
            using var request = new HttpRequestMessage(HttpMethod.Post, endpoint)
            {
                Content = new ByteArrayContent(body),
            };
            request.Content.Headers.ContentType = new System.Net.Http.Headers.MediaTypeHeaderValue("application/json");
            request.Headers.TryAddWithoutValidation("authorization", apiKey);
            using var cts = new CancellationTokenSource(DefaultTimeout);
            using var response = Http.Send(request, cts.Token);
            // Не-2xx — тоже дроп без рекуйя (Swift/Rust политика недоступности).
            _ = response.IsSuccessStatusCode;
        }
        catch
        {
            // Экспорт упал — событие просто дропнуто (Swift/Rust политика).
        }
    }

    /// <summary>OTLP/JSON <c>ExportLogsServiceRequest</c> для одной записи (как Swift).</summary>
    internal static byte[] Serialize(LogRecord record, string component,
        IReadOnlyDictionary<string, object?>? ambientScope = null)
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
                            ["logRecords"] = new object[] { RecordJson(record, ambientScope) },
                        },
                    },
                },
            },
        };
        return JsonSerializer.SerializeToUtf8Bytes(payload);
    }

    private static Dictionary<string, object?> RecordJson(LogRecord record,
        IReadOnlyDictionary<string, object?>? ambientScope)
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
            ["attributes"] = Attributes(RecordAttributes(record, ambientScope)),
        };
        return json;
    }

    private static IEnumerable<KeyValuePair<string, object?>> RecordAttributes(LogRecord record,
        IReadOnlyDictionary<string, object?>? ambientScope)
    {
        var attributes = new List<KeyValuePair<string, object?>>();
        string? storedStacktrace = null;
        if (record.Attributes is not null)
        {
            foreach (var attribute in record.Attributes)
            {
                // Внутренний ключ не светим в wire: это exception.stacktrace, см. ниже.
                if (attribute.Key == StoredStacktraceKey)
                {
                    storedStacktrace = attribute.Value as string;
                    continue;
                }
                attributes.Add(attribute);
            }
        }
        // Ambient-scope (target/context/component + stored-стек): MEL-бридж их в
        // Attributes не кладёт, поэтому мёржим сами; существующие ключи не трогаем.
        if (ambientScope is not null)
        {
            foreach (var (key, value) in ambientScope)
            {
                if (key == StoredStacktraceKey)
                {
                    storedStacktrace = value as string;
                    continue;
                }
                if (attributes.All(a => a.Key != key))
                    attributes.Add(new(key, value));
            }
        }
        // Страховка: exception.* должны быть в записи даже если бридж их не положил сам;
        // сохранённый call-site стек (если менеджер передал) выигрывает у MEL-версии.
        if (record.Exception is { } exception)
        {
            SetAttribute(attributes, "exception.type",
                exception.GetType().FullName ?? exception.GetType().Name);
            SetAttribute(attributes, "exception.message", exception.Message);
            SetAttribute(attributes, "exception.stacktrace",
                !string.IsNullOrEmpty(storedStacktrace) ? storedStacktrace : exception.ToString(),
                replaceExisting: !string.IsNullOrEmpty(storedStacktrace));
        }
        return attributes;

        static void SetAttribute(List<KeyValuePair<string, object?>> attributes, string key,
            object? value, bool replaceExisting = false)
        {
            var existing = attributes.FindIndex(a => a.Key == key);
            if (existing >= 0)
            {
                if (replaceExisting) attributes[existing] = new(key, value);
                return;
            }
            attributes.Add(new(key, value));
        }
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
        // Ticks — сотни наносекунд; до-эпошные значения клампим в 0 (Swift guard).
        var ns = (utc.Ticks - DateTime.UnixEpoch.Ticks) * 100L;
        return (ns < 0 ? 0L : ns).ToString(CultureInfo.InvariantCulture);
    }

    /// <summary>Trace=1 .. Critical=21 (OTLP severity numbers; Swift/Rust mapping).</summary>
    internal static int SeverityNumber(Microsoft.Extensions.Logging.LogLevel level) => level switch
    {
        Microsoft.Extensions.Logging.LogLevel.Trace => 1,
        Microsoft.Extensions.Logging.LogLevel.Debug => 5,
        Microsoft.Extensions.Logging.LogLevel.Information => 9,
        Microsoft.Extensions.Logging.LogLevel.Warning => 13,
        Microsoft.Extensions.Logging.LogLevel.Error => 17,
        Microsoft.Extensions.Logging.LogLevel.Critical => 21,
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
