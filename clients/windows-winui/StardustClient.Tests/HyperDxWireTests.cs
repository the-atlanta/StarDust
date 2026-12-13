using Xunit;

namespace Stardust.Client.Tests;

/// <summary>HyperDX wire: POST /v1/logs, заголовок authorization дословно, JSON-тело.</summary>
public sealed class HyperDxWireTests
{
    private sealed class WireBoomException(string message) : Exception(message);

    [Fact]
    public void CaptureErrorPostsJsonToExactlyV1Logs()
    {
        using var wire = new TestWire();
        // Endpoint намеренно без суффикса /v1/logs — репортер должен его дописать.
        using var reporter = new HyperDxReporter($"http://127.0.0.1:{wire.Port}", "test-api-key-123", "winui-test");

        reporter.CaptureError(new WireBoomException("hyperdx-wire-boom"), "wire-test");
        reporter.Flush(TimeSpan.FromSeconds(2));

        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(6);
        while (wire.Requests.Count < 2 && DateTime.UtcNow < deadline) Thread.Sleep(10);

        // capture_error = запись с exception + дублирующий plain ERROR.
        Assert.Equal(2, wire.Requests.Count);
        foreach (var request in wire.Requests)
        {
            Assert.Equal("POST", request.Method);
            Assert.Equal("/v1/logs", request.Path);
            Assert.Equal("test-api-key-123", request.Authorization);
            Assert.Contains("json", request.ContentType ?? "", StringComparison.OrdinalIgnoreCase);
        }
        var bodies = string.Join("\n", wire.Requests.Select(request => request.Body));
        Assert.Contains("hyperdx-wire-boom", bodies);
        Assert.Contains("WireBoomException", bodies);
    }
}
