namespace Stardust.Client;

/// <summary>
/// Менеджер телеметрии: владельцы репортеров, ограниченная очередь (cap 256,
/// drop-oldest), фоновый диспетчер и (в auto) петля проб/перевыбора бэкенда.
/// <c>capture_*</c> только ставят в очередь — сети на вызывающем потоке нет;
/// ошибки проходят порог всегда, сообщения фильтруются порогом (Swift/Rust).
/// </summary>
public sealed class TelemetryManager : IDisposable
{
    public const int QueueCapacity = 256;

    private sealed class CapturedEvent
    {
        public Exception? Exception { get; init; }
        public string Context { get; init; } = "";
        public string StackTraceText { get; init; } = "";
        public TelemetryLevel Level { get; init; }
        public string Target { get; init; } = "";
        public string Message { get; init; } = "";
        public bool IsError => Exception is not null;
    }

    private readonly object _lock = new();
    private readonly Queue<CapturedEvent> _queue = new();
    private readonly SemaphoreSlim _signal = new(0, 1);
    private readonly CancellationTokenSource _cts = new();
    private readonly ITelemetryReporter? _hyperdxReporter;
    private readonly ITelemetryReporter? _rustrakReporter;
    private readonly Func<Task<bool>> _hyperdxAlive;
    private readonly Func<Task<bool>> _rustrakAlive;
    private readonly Action<string> _log;
    private ActiveBackend _current;
    private bool _inFlight;
    private bool _loopsStarted;

    public TelemetryConfig Config { get; }
    public string Component { get; }

    /// <summary>Продакшн-конструктор: репортеры строятся из конфига, петли стартуют сразу.</summary>
    public TelemetryManager(TelemetryConfig config, string component = "winui")
        : this(config, component, null, null, null, null, null, startLoops: true, buildDefaultReporters: true) { }

    // Тестовый шов: инжекция репортеров/проб/синка и отложенный старт петель.
    internal TelemetryManager(TelemetryConfig config, string component,
        ITelemetryReporter? hyperdxReporter, ITelemetryReporter? rustrakReporter,
        Func<Task<bool>>? hyperdxAlive, Func<Task<bool>>? rustrakAlive,
        Action<string>? logSink, bool startLoops, bool buildDefaultReporters)
    {
        Config = config;
        Component = component;
        _log = logSink ?? Console.WriteLine;
        if (buildDefaultReporters)
        {
            hyperdxReporter ??= TryBuildHyperDxReporter(config, component);
            rustrakReporter ??= TryBuildRustrakReporter(config, component, _log);
        }
        _hyperdxReporter = hyperdxReporter;
        _rustrakReporter = rustrakReporter;
        _hyperdxAlive = hyperdxAlive ?? (() => TelemetryProbe.ProbeHyperDxAsync(config));
        _rustrakAlive = rustrakAlive ?? (() => TelemetryProbe.ProbeRustrakAsync(config));
        _current = config.Backend switch
        {
            // Явный режим с построенным репортером выбирается сразу (Swift/Rust).
            TelemetryBackend.HyperDx when _hyperdxReporter is not null => ActiveBackend.HyperDx,
            TelemetryBackend.Rustrak when _rustrakReporter is not null => ActiveBackend.Rustrak,
            _ => ActiveBackend.Noop,
        };
        if (startLoops) StartBackgroundLoops();
    }

    /// <summary>Бэкенд, выбранный сейчас (диагностический API).</summary>
    public ActiveBackend CurrentBackend { get { lock (_lock) return _current; } }

    /// <summary>Событий в очереди (ещё не отправлены).</summary>
    internal int QueuedEventCount { get { lock (_lock) return _queue.Count; } }

    internal void StartBackgroundLoops()
    {
        lock (_lock)
        {
            if (_loopsStarted) return;
            _loopsStarted = true;
        }
        if (Config.Backend == TelemetryBackend.Off) return;
        _ = Task.Run(DispatcherLoopAsync);
        if (Config.Backend == TelemetryBackend.Auto) _ = Task.Run(ProbeLoopAsync);
    }

    public void CaptureError(Exception exception, string context)
    {
        ArgumentNullException.ThrowIfNull(exception);
        if (Config.Backend == TelemetryBackend.Off) return;
        // Стек снимается здесь, на call-site: диспетчер увидит его позже.
        var stack = TelemetryErrorText.TruncateLineBoundary(
            Environment.StackTrace, TelemetryErrorText.StacktraceMaxChars);
        Submit(new CapturedEvent { Exception = exception, Context = context, StackTraceText = stack });
    }

    public void CaptureMessage(TelemetryLevel level, string target, string message)
    {
        if (level < Config.LogThreshold) return;
        Submit(new CapturedEvent { Level = level, Target = target, Message = message });
    }

    /// <summary>Ждёт опустошения очереди (до timeout), затем флашит текущий репортер.</summary>
    public void Flush(TimeSpan timeout)
    {
        var deadline = DateTime.UtcNow + timeout;
        while (!IsDrained && DateTime.UtcNow < deadline) Thread.Sleep(5);
        var reporter = ReporterForCurrent();
        if (reporter is null) return;
        var remaining = deadline - DateTime.UtcNow;
        if (remaining > TimeSpan.Zero) reporter.Flush(remaining);
    }

    public void Dispose()
    {
        _cts.Cancel();
        (_hyperdxReporter as IDisposable)?.Dispose();
        (_rustrakReporter as IDisposable)?.Dispose();
    }

    private bool IsDrained { get { lock (_lock) return _queue.Count == 0 && !_inFlight; } }

    private void Submit(CapturedEvent captured)
    {
        if (Config.Backend == TelemetryBackend.Off) return;
        lock (_lock)
        {
            if (_queue.Count >= QueueCapacity) _queue.Dequeue(); // drop-oldest
            _queue.Enqueue(captured);
        }
        SignalDispatcher();
    }

    private void SignalDispatcher()
    {
        try { if (_signal.CurrentCount == 0) _signal.Release(); }
        catch (SemaphoreFullException) { }
        catch (ObjectDisposedException) { }
    }

    private async Task DispatcherLoopAsync()
    {
        var token = _cts.Token;
        while (!token.IsCancellationRequested)
        {
            try { await _signal.WaitAsync(token).ConfigureAwait(false); }
            catch (OperationCanceledException) { break; }
            DrainQueue();
        }
    }

    private void DrainQueue()
    {
        while (true)
        {
            CapturedEvent captured;
            ITelemetryReporter reporter;
            lock (_lock)
            {
                var current = ReporterForCurrentLocked();
                if (current is null || _queue.Count == 0) return;
                reporter = current;
                captured = _queue.Dequeue();
                _inFlight = true;
            }
            try
            {
                if (captured.IsError)
                {
                    // Rustrak получает call-site стек явно; остальные — только исключение.
                    if (reporter is RustrakReporter rustrak)
                        rustrak.CaptureError(captured.Exception!, captured.Context, captured.StackTraceText);
                    else
                        reporter.CaptureError(captured.Exception!, captured.Context);
                }
                else
                {
                    reporter.CaptureMessage(captured.Level, captured.Target, captured.Message);
                }
            }
            catch (Exception ex)
            {
                try { _log($"telemetry: reporter capture failed ({ex.GetType().Name})"); } catch { }
            }
            finally { lock (_lock) _inFlight = false; }
        }
    }

    private ITelemetryReporter? ReporterForCurrent()
    {
        lock (_lock) return ReporterForCurrentLocked();
    }

    private ITelemetryReporter? ReporterForCurrentLocked() => _current switch
    {
        ActiveBackend.HyperDx => _hyperdxReporter,
        ActiveBackend.Rustrak => _rustrakReporter,
        _ => null,
    };

    /// <summary>Живой бэкенд без построенного репортера откатывается дальше (Rust <c>effective</c>).</summary>
    private ActiveBackend Effective(ActiveBackend next, bool rustrakAlive) => next switch
    {
        ActiveBackend.HyperDx when _hyperdxReporter is null =>
            rustrakAlive && _rustrakReporter is not null ? ActiveBackend.Rustrak : ActiveBackend.Noop,
        ActiveBackend.Rustrak when _rustrakReporter is null => ActiveBackend.Noop,
        _ => next,
    };

    private async Task ProbeLoopAsync()
    {
        var token = _cts.Token;
        var firstProbe = true;
        while (!token.IsCancellationRequested)
        {
            var hyperdxAlive = false;
            var rustrakAlive = false;
            try
            {
                hyperdxAlive = await _hyperdxAlive().ConfigureAwait(false);
                rustrakAlive = await _rustrakAlive().ConfigureAwait(false);
            }
            catch (OperationCanceledException) { break; }
            catch { }
            var next = Effective(
                TelemetrySelector.NextBackend(TelemetryBackend.Auto, CurrentBackend, hyperdxAlive, rustrakAlive),
                rustrakAlive);
            bool switched;
            bool firstNoopWarning;
            lock (_lock)
            {
                firstNoopWarning = firstProbe && next == ActiveBackend.Noop;
                switched = _current != next;
                if (switched) _current = next;
            }
            if (firstNoopWarning)
                _log("telemetry: backend -> noop (hyperdx and rustrak unavailable, queueing events)");
            if (switched)
            {
                _log($"telemetry: backend -> {TelemetrySelector.Name(next)}");
                SignalDispatcher();
            }
            firstProbe = false;
            try { await Task.Delay(TelemetryConfig.ClampedRecheckInterval(Config.RecheckInterval), token).ConfigureAwait(false); }
            catch (OperationCanceledException) { break; }
        }
    }

    private static ITelemetryReporter? TryBuildHyperDxReporter(TelemetryConfig config, string component)
    {
        if (config.HyperDxEndpoint is null || config.HyperDxApiKey is null) return null;
        try { return new HyperDxReporter(config.HyperDxEndpoint, config.HyperDxApiKey, component); }
        catch { return null; }
    }

    private static ITelemetryReporter? TryBuildRustrakReporter(TelemetryConfig config, string component, Action<string> logSink)
    {
        if (config.RustrakDsn is null) return null;
        var environment = string.IsNullOrWhiteSpace(config.SentryEnvironment)
            ? TelemetryConfig.ResolveEnvironment(
                name => Environment.GetEnvironmentVariable(name),
                TelemetryConfig.CompiledValue, config.LogThreshold, config.LogThresholdIsDefault)
            : config.SentryEnvironment.Trim();
        return RustrakReporter.TryCreate(config.RustrakDsn, component, config.LogThreshold, environment, logSink);
    }
}

/// <summary>
/// Процесс-глобальный фасад (зеркало Swift <c>TelemetryManager.shared</c>):
/// один <see cref="Start"/> на приложение, дальше только enqueue.
/// </summary>
public static class Telemetry
{
    private static readonly object StartLock = new();
    private static TelemetryManager? _current;

    /// <summary>Старт менеджера; второй вызов возвращает существующий экземпляр.</summary>
    public static TelemetryManager Start(TelemetryConfig? config = null, string component = "winui")
    {
        lock (StartLock)
        {
            _current ??= new TelemetryManager(config ?? TelemetryConfig.FromEnvironment(), component);
            return _current;
        }
    }

    public static ActiveBackend CurrentBackend => _current?.CurrentBackend ?? ActiveBackend.Noop;

    public static void CaptureError(Exception exception, string context) => _current?.CaptureError(exception, context);

    public static void CaptureMessage(TelemetryLevel level, string target, string message) =>
        _current?.CaptureMessage(level, target, message);

    public static void Flush(TimeSpan timeout) => _current?.Flush(timeout);

    internal static void ResetForTests()
    {
        lock (StartLock)
        {
            _current?.Dispose();
            _current = null;
        }
    }
}
