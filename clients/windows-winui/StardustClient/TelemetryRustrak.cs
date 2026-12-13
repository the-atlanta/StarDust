using Sentry;
using Sentry.Protocol;

namespace Stardust.Client;

/// <summary>
/// Репортер Rustrak: Sentry-протокол через глобальный <c>SentrySdk</c>.
/// Инициализация ровно одна на процесс (лок; флаги — только после успешного Init);
/// второй репортер с другим DSN/порогом не перезапускает SDK, а ворнит через синк
/// и едет на первой конфигурации (зеркало Swift <c>RustrakReporter</c>).
/// </summary>
public sealed class RustrakReporter : ITelemetryReporter
{
    private static readonly object StartLock = new();
    private static bool _started;
    private static string? _startedDsn;
    private static TelemetryLevel? _startedThreshold;
    private static IDisposable? _guard;

    private readonly string _component;
    private readonly TelemetryLevel _threshold;
    private readonly SentryLevel _sentryThreshold;
    private readonly string _environment;
    private readonly Action<string>? _warnSink;
    private bool _warnedMismatch;

    /// <summary>DSN этого репортера.</summary>
    public string Dsn { get; }

    public RustrakReporter(string dsn, string component, TelemetryLevel threshold,
        string environment, Action<string>? warnSink = null)
    {
        if (!IsValidDsn(dsn)) throw new ArgumentException("Invalid Rustrak DSN.", nameof(dsn));
        Dsn = dsn;
        _component = component;
        _threshold = threshold;
        _sentryThreshold = MapLevel(threshold);
        _environment = environment;
        _warnSink = warnSink;
    }

    /// <summary>Удобный ctor: окружение выводится из env/compiled + порога.</summary>
    public RustrakReporter(string dsn, string component, TelemetryLevel threshold)
        : this(dsn, component, threshold,
            TelemetryConfig.ResolveEnvironment(
                name => Environment.GetEnvironmentVariable(name),
                TelemetryConfig.CompiledValue, threshold, threshold == TelemetryConfig.DefaultLogLevel()),
            null) { }

    /// <summary><c>null</c> при невалидном DSN (Rust/Swift отказываются так же).</summary>
    public static RustrakReporter? TryCreate(string dsn, string component, TelemetryLevel threshold,
        string environment, Action<string>? warnSink = null)
    {
        if (!IsValidDsn(dsn)) return null;
        try { return new RustrakReporter(dsn, component, threshold, environment, warnSink); }
        catch (ArgumentException) { return null; }
    }

    public void CaptureError(Exception exception, string context) => CaptureError(exception, context, null);

    /// <summary>Ошибка со стеком, снятым менеджером на call-site (<c>Environment.StackTrace</c>).</summary>
    public void CaptureError(Exception exception, string context, string? stackTraceText)
    {
        ArgumentNullException.ThrowIfNull(exception);
        EnsureStarted();
        var stacktrace = BuildStackTrace(stackTraceText);
        // Цепочка InnerException, от самого старого к новому; стек — на новейшем (Rust).
        var chain = new List<Exception>();
        for (var current = exception; current is not null; current = current.InnerException) chain.Add(current);
        chain.Reverse();
        var exceptions = chain.Select((error, index) => new SentryException
        {
            Type = TelemetryErrorText.ErrorTypeToken(error.GetType().FullName ?? error.GetType().Name),
            Value = error.Message,
            Module = error.GetType().Namespace,
            Stacktrace = index == chain.Count - 1 ? stacktrace : null,
        }).ToList();
        var sentryEvent = new SentryEvent
        {
            Level = SentryLevel.Error,
            SentryExceptions = exceptions,
        };
        SentrySdk.CaptureEvent(sentryEvent, scope =>
        {
            scope.SetTag("context", context);
            scope.SetTag("component", _component);
            scope.Level = SentryLevel.Error;
        });
    }

    public void CaptureMessage(TelemetryLevel level, string target, string message)
    {
        EnsureStarted();
        var sentryLevel = MapLevel(level);
        SentrySdk.CaptureMessage(message, scope =>
        {
            scope.SetTag("target", target);
            scope.SetTag("component", _component);
            scope.Level = sentryLevel;
        }, sentryLevel);
    }

    public void Flush(TimeSpan timeout)
    {
        // Flush до первого capture — no-op: SDK из флаша не инициализируем.
        lock (StartLock)
        {
            if (!_started) return;
        }
        EnsureStarted();
        SentrySdk.Flush(timeout);
    }

    private void EnsureStarted()
    {
        lock (StartLock)
        {
            if (_started)
            {
                if ((Dsn != _startedDsn || _threshold != _startedThreshold) && !_warnedMismatch)
                {
                    _warnedMismatch = true;
                    _warnSink?.Invoke(
                        "telemetry: rustrak reporter DSN/threshold differs from the " +
                        "already-started Sentry SDK; keeping the first configuration");
                }
                return;
            }
            var version = typeof(RustrakReporter).Assembly.GetName().Version?.ToString() ?? "0.0.0";
            var threshold = _sentryThreshold;
            var guard = SentrySdk.Init(options =>
            {
                options.Dsn = Dsn;
                options.Release = $"{_component}@{version}";
                options.Environment = _environment;
                options.SendDefaultPii = false;
                options.TracesSampleRate = 0;
                options.AttachStacktrace = false;
                // Единственный путь захвата — менеджер/App-обработчики. Автоинтеграции
                // Sentry отключены, иначе дубли и обход переключений бэкенда.
                options.DisableAppDomainUnhandledExceptionCapture();
                options.DisableUnobservedTaskExceptionCapture();
                options.DisableWinUiUnhandledExceptionIntegration();
                options.SetBeforeSend((sentryEvent, _) =>
                    PassesThreshold(sentryEvent, threshold) ? sentryEvent : null);
            });
            // Флаги — только после успешного Init: упавший Init не «съедает» старт.
            _startedDsn = Dsn;
            _startedThreshold = _threshold;
            _guard = guard;
            _started = true;
        }
    }

    /// <summary>
    /// BeforeSend-фильтр по порогу; события с исключениями (наши capture_error)
    /// проходят всегда, как и ошибки в менеджере.
    /// </summary>
    internal static bool PassesThreshold(SentryEvent sentryEvent, SentryLevel threshold)
    {
        if (sentryEvent.Level is { } level && level >= threshold) return true;
        try { return sentryEvent.SentryExceptions?.Any() == true; }
        catch { return false; }
    }

    /// <summary>Trace и Debug оба становятся Sentry Debug (Rust <c>sentry_level</c>).</summary>
    internal static SentryLevel MapLevel(TelemetryLevel level) => level switch
    {
        TelemetryLevel.Trace or TelemetryLevel.Debug => SentryLevel.Debug,
        TelemetryLevel.Info => SentryLevel.Info,
        TelemetryLevel.Warn => SentryLevel.Warning,
        TelemetryLevel.Error => SentryLevel.Error,
        _ => SentryLevel.Fatal,
    };

    /// <summary>Минимальная форма DSN: <c>scheme://publickey@host/project</c>.</summary>
    internal static bool IsValidDsn(string? dsn)
    {
        if (string.IsNullOrWhiteSpace(dsn)) return false;
        if (!Uri.TryCreate(dsn.Trim(), UriKind.Absolute, out var uri)) return false;
        return (uri.Scheme == Uri.UriSchemeHttp || uri.Scheme == Uri.UriSchemeHttps)
            && !string.IsNullOrEmpty(uri.UserInfo)
            && !string.IsNullOrEmpty(uri.Host)
            && uri.AbsolutePath.Length > 1;
    }

    /// <summary>
    /// Стек из строк <c>Environment.StackTrace</c> → <c>SentryStackTrace</c>.
    /// Протокольный порядок — от старого к новому, строки стека идут наоборот.
    /// </summary>
    internal static SentryStackTrace? BuildStackTrace(string? stackTraceText)
    {
        if (string.IsNullOrWhiteSpace(stackTraceText)) return null;
        var frames = new List<SentryStackFrame>();
        foreach (var line in stackTraceText.Split('\n'))
        {
            var frame = ParseFrame(line.Trim());
            if (frame is not null) frames.Add(frame);
        }
        if (frames.Count == 0) return null;
        frames.Reverse();
        return new SentryStackTrace { Frames = frames };
    }

    private static SentryStackFrame? ParseFrame(string line)
    {
        // Формат: "at Ns.Type.Method(args) in C:\path\File.cs:line 12"
        if (!line.StartsWith("at ", StringComparison.Ordinal)) return null;
        var rest = line[3..].Trim();
        string? fileName = null;
        int? lineNumber = null;
        var inIndex = rest.LastIndexOf(" in ", StringComparison.Ordinal);
        var signature = rest;
        if (inIndex > 0)
        {
            signature = rest[..inIndex];
            var location = rest[(inIndex + 4)..].Trim();
            var lineIndex = location.LastIndexOf(":line ", StringComparison.Ordinal);
            if (lineIndex > 0)
            {
                fileName = location[..lineIndex].Trim();
                if (int.TryParse(location[(lineIndex + 6)..].Trim(), out var parsed)) lineNumber = parsed;
            }
            else if (location.Length > 0)
            {
                fileName = location;
            }
        }
        var paren = signature.IndexOf('(');
        if (paren > 0) signature = signature[..paren];
        var full = signature.Trim();
        if (full.Length == 0) return null;
        string? module = null;
        var function = full;
        var lastDot = full.LastIndexOf('.');
        if (lastDot > 0)
        {
            module = full[..lastDot];
            function = full[(lastDot + 1)..];
        }
        return new SentryStackFrame
        {
            Function = function,
            Module = module,
            Package = module,
            FileName = fileName,
            LineNumber = lineNumber,
        };
    }
}
