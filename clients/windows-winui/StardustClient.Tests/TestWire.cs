using System.IO.Compression;
using System.Net;
using System.Net.Sockets;
using System.Text;

namespace Stardust.Client.Tests;

/// <summary>Один записанный HTTP-запрос локального мок-сервера.</summary>
internal sealed record RecordedRequest(string Method, string Path, string? Authorization, string? ContentType, string Body);

/// <summary>Локальный HttpListener на случайном порту loopback; пишет все запросы.</summary>
internal sealed class TestWire : IDisposable
{
    private readonly HttpListener _listener = new();
    private readonly CancellationTokenSource _cts = new();
    private readonly Task _loop;
    private readonly object _lock = new();
    private readonly List<RecordedRequest> _requests = new();

    public int Port { get; }

    public TestWire()
    {
        Port = FreePort();
        _listener.Prefixes.Add($"http://127.0.0.1:{Port}/");
        _listener.Start();
        _loop = Task.Run(AcceptLoopAsync);
    }

    public IReadOnlyList<RecordedRequest> Requests
    {
        get { lock (_lock) return _requests.ToArray(); }
    }

    private static int FreePort()
    {
        var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        var port = ((IPEndPoint)listener.LocalEndpoint).Port;
        listener.Stop();
        return port;
    }

    private async Task AcceptLoopAsync()
    {
        while (!_cts.IsCancellationRequested)
        {
            HttpListenerContext context;
            try { context = await _listener.GetContextAsync().ConfigureAwait(false); }
            catch { break; }
            try
            {
                using var reader = new MemoryStream();
                await context.Request.InputStream.CopyToAsync(reader).ConfigureAwait(false);
                var raw = reader.ToArray();
                var encoding = context.Request.Headers["Content-Encoding"] ?? "";
                var body = encoding.Contains("gzip", StringComparison.OrdinalIgnoreCase)
                    ? Encoding.UTF8.GetString(Gunzip(raw))
                    : Encoding.UTF8.GetString(raw);
                var recorded = new RecordedRequest(
                    context.Request.HttpMethod,
                    context.Request.Url?.AbsolutePath ?? "",
                    context.Request.Headers["authorization"],
                    context.Request.ContentType,
                    body);
                lock (_lock) _requests.Add(recorded);
                context.Response.StatusCode = 200;
                context.Response.ContentLength64 = 0;
                context.Response.Close();
            }
            catch { /* мок: роняем соединение молча */ }
        }
    }

    private static byte[] Gunzip(byte[] raw)
    {
        using var input = new MemoryStream(raw);
        using var gzip = new GZipStream(input, CompressionMode.Decompress);
        using var output = new MemoryStream();
        gzip.CopyTo(output);
        return output.ToArray();
    }

    public void Dispose()
    {
        _cts.Cancel();
        try { _listener.Stop(); } catch { }
        try { _loop.Wait(TimeSpan.FromSeconds(2)); } catch { }
    }
}

/// <summary>Слушатель, который принимает соединения и никогда не отвечает (висит до dispose).</summary>
internal sealed class HangingListener : IDisposable
{
    private readonly HttpListener _listener = new();
    private readonly List<HttpListenerContext> _held = new();
    private readonly Task _loop;

    public int Port { get; }

    public HangingListener()
    {
        var probe = new System.Net.Sockets.TcpListener(IPAddress.Loopback, 0);
        probe.Start();
        Port = ((System.Net.IPEndPoint)probe.LocalEndpoint).Port;
        probe.Stop();
        _listener.Prefixes.Add($"http://127.0.0.1:{Port}/");
        _listener.Start();
        _loop = Task.Run(async () =>
        {
            while (true)
            {
                HttpListenerContext context;
                try { context = await _listener.GetContextAsync().ConfigureAwait(false); }
                catch { break; }
                lock (_held) _held.Add(context);
            }
        });
    }

    public void Dispose()
    {
        try { _listener.Stop(); } catch { }
        lock (_held) foreach (var context in _held) try { context.Response.Close(); } catch { }
        try { _loop.Wait(TimeSpan.FromSeconds(2)); } catch { }
    }
}
