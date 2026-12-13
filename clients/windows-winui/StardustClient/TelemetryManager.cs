namespace Stardust.Client;

/// <summary>Менеджер: очередь cap 256 drop-oldest, фоновый диспетчер и петля проб (auto).
/// <c>capture_*</c> только enqueue; ошибки проходят порог всегда, сообщения — по порогу.</summary>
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
    private int _disposedFlag;
    private Task? _dispatcherTask;
    private Task? _probeTask;

    // Реентерабельность: репортер, зовущий capture_* с диспетчерского потока, не должен
    // вкладываться сам в себя (очередь и так асинхронна — вложенное просто дропаем).
    [ThreadStatic]
    private static int _dispatchDepth;

    public TelemetryConfig Config { get; }
    public string Component { get; }

    private bool Disposed => Volatile.Read(ref _disposedFlag) == 1;

    /// <summary>Продакшн-ctor: репортеры из конфига, петли сразу. <paramref name="logSink"/> —
    /// строки переключений (GUI даёт файловый); без синка — консоль.</summary>
    public TelemetryManager(TelemetryConfig config, string component = "winui", Action<string>? logSink = null)
        : this(config, component, null, null, null, null, logSink, startLoops: true, buildDefaultReporters: true) { }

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
        if (Disposed) return;
        lock (_lock)
        {
            if (_loopsStarted) return;
            _loopsStarted = true;
        }
        if (Config.Backend == TelemetryBackend.Off) return;
        _dispatcherTask = Task.Run(DispatcherLoopAsync);
        if (Config.Backend == TelemetryBackend.Auto) _probeTask = Task.Run(ProbeLoopAsync);
    }

    public void CaptureError(Exception exception, string context)
    {
        ArgumentNullException.ThrowIfNull(exception);
        if (Disposed || _dispatchDepth > 0) return;
        if (Config.Backend == TelemetryBackend.Off) return;
        // Стек снимается здесь, на call-site: диспетчер увидит его позже.
        var stack = TelemetryErrorText.TruncateLineBoundary(
            Environment.StackTrace, TelemetryErrorText.StacktraceMaxChars);
        Submit(new CapturedEvent { Exception = exception, Context = context, StackTraceText = stack });
    }

    public void CaptureMessage(TelemetryLevel level, string target, string message)
    {
        if (Disposed || _dispatchDepth > 0) return;
        // Порог Off глушит все сообщения явно; ошибки Off всё равно не трогает (см. выше).
        if (level == TelemetryLevel.Off || Config.LogThreshold == TelemetryLevel.Off) return;
        if (level < Config.LogThreshold) return;
        Submit(new CapturedEvent { Level = level, Target = target, Message = message });
    }

    /// <summary>Ждёт опустошения очереди (до timeout), затем флашит текущий репортер.</summary>
    public void Flush(TimeSpan timeout)
    {
        if (Disposed) return;
        // С диспетчерского потока ждать себя же бессмысленно (дедлок до таймаута).
        if (_dispatchDepth > 0) return;
        var deadline = DateTime.UtcNow + timeout;
        while (!IsDrained && DateTime.UtcNow < deadline) Thread.Sleep(5);
        var reporter = ReporterForCurrent();
        if (reporter is null) return;
        var remaining = deadline - DateTime.UtcNow;
        if (remaining > TimeSpan.Zero) reporter.Flush(remaining);
    }

    /// <summary>Идемпотентен: флаг → cancel → join петель (≤2с) → репортеры → примитивы.
    /// После Dispose capture_* — no-op.</summary>
    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposedFlag, 1) == 1) return;
        try { _cts.Cancel(); } catch { }
        var tasks = new[] { _dispatcherTask, _probeTask }
            .Where(task => task is not null).Cast<Task>().ToArray();
        if (tasks.Length > 0)
        {
            try { Task.WhenAll(tasks).Wait(TimeSpan.FromSeconds(2)); } catch { }
        }
        (_hyperdxReporter as IDisposable)?.Dispose();
        (_rustrakReporter as IDisposable)?.Dispose();
        _signal.Dispose();
        _cts.Dispose();
    }

    private bool IsDrained { get { lock (_lock) return _queue.Count == 0 && !_inFlight; } }

    /// <summary>Синк переключений: бросок синка не должен ронять петлю проб.</summary>
    private void SinkLog(string line)
    {
        try { _log(line); } catch { }
    }

    private void Submit(CapturedEvent captured)
    {
        if (Disposed || _dispatchDepth > 0) return;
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
            _dispatchDepth++;
            try
            {
                if (captured.IsError)
                {
                    // Оба репортера получают call-site стек явно, когда умеют его принять.
                    if (reporter is RustrakReporter rustrak)
                        rustrak.CaptureError(captured.Exception!, captured.Context, captured.StackTraceText);
                    else if (reporter is HyperDxReporter hyperdx)
                        hyperdx.CaptureError(captured.Exception!, captured.Context, captured.StackTraceText);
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
                SinkLog($"telemetry: reporter capture failed ({ex.GetType().Name})");
            }
            finally
            {
                _dispatchDepth--;
                lock (_lock) _inFlight = false;
            }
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
            // Сигнал диспетчеру — до лога: бросающий синк не должен пропускать доставку.
            if (switched) SignalDispatcher();
            if (firstNoopWarning)
                SinkLog("telemetry: backend -> noop (hyperdx and rustrak unavailable, queueing events)");
            if (switched)
                SinkLog($"telemetry: backend -> {TelemetrySelector.Name(next)}");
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

    /// <summary>Старт менеджера (второй вызов — существующий). GUI передаёт файловый <paramref name="logSink"/>.</summary>
    public static TelemetryManager Start(TelemetryConfig? config = null, string component = "winui", Action<string>? logSink = null)
    {
        lock (StartLock)
        {
            _current ??= new TelemetryManager(config ?? TelemetryConfig.FromEnvironment(), component, logSink);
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
