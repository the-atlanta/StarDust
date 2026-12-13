using System.Text.Json;
using Microsoft.Extensions.Logging;
using Xunit;

namespace Stardust.Client.Tests;

/// <summary>
/// HyperDX wire: синхронный экспортёр — запросы обязаны быть записаны уже к моменту
/// возврата CaptureError/Flush, поэтому опросов здесь нет (детерминированно).
/// </summary>
public sealed class HyperDxWireTests
{
    private sealed class WireBoomException(string message) : Exception(message);

    private static JsonElement FirstRecord(string body)
    {
        using var doc = JsonDocument.Parse(body);
        return doc.RootElement.GetProperty("resourceLogs")[0]
            .GetProperty("scopeLogs")[0].GetProperty("logRecords")[0].Clone();
    }

    private static string? AttributeString(JsonElement record, string key)
    {
        foreach (var attribute in record.GetProperty("attributes").EnumerateArray())
        {
            if (attribute.GetProperty("key").GetString() == key)
            {
                var value = attribute.GetProperty("value");
                return value.TryGetProperty("stringValue", out var s) ? s.GetString() : value.GetRawText();
            }
        }
        return null;
    }

    private static string? ResourceAttributeString(string body, string key)
    {
        using var doc = JsonDocument.Parse(body);
        var resource = doc.RootElement.GetProperty("resourceLogs")[0].GetProperty("resource");
        foreach (var attribute in resource.GetProperty("attributes").EnumerateArray())
        {
            if (attribute.GetProperty("key").GetString() == key)
                return attribute.GetProperty("value").GetProperty("stringValue").GetString();
        }
        return null;
    }

    [Fact]
    public void CaptureErrorPostsJsonToExactlyV1Logs()
    {
        using var wire = new TestWire();
        // Endpoint намеренно без суффикса /v1/logs — репортер должен его дописать.
        using var reporter = new HyperDxReporter($"http://127.0.0.1:{wire.Port}", "test-api-key-123", "winui-test");

        reporter.CaptureError(new WireBoomException("hyperdx-wire-boom"), "wire-test");
        reporter.Flush(TimeSpan.FromSeconds(2));

        // Без поллинга: экспорт синхронный, слушатель пишет запрос до ответа.
        Assert.Equal(2, wire.Requests.Count);
        foreach (var request in wire.Requests)
        {
            Assert.Equal("POST", request.Method);
            Assert.Equal("/v1/logs", request.Path);
            Assert.Equal("test-api-key-123", request.Authorization);
            Assert.Contains("json", request.ContentType ?? "", StringComparison.OrdinalIgnoreCase);
        }

        Assert.Equal("winui-test", ResourceAttributeString(wire.Requests[0].Body, "service.name"));

        var first = FirstRecord(wire.Requests[0].Body);
        Assert.Equal(17, first.GetProperty("severityNumber").GetInt32());
        Assert.Equal("error", first.GetProperty("severityText").GetString());
        Assert.Equal("hyperdx-wire-boom", first.GetProperty("body").GetProperty("stringValue").GetString());
        Assert.Contains("WireBoomException", AttributeString(first, "exception.type"));
        Assert.Equal("hyperdx-wire-boom", AttributeString(first, "exception.message"));
        Assert.Contains("WireBoomException", AttributeString(first, "exception.stacktrace"));
        Assert.Equal("wire-test", AttributeString(first, "target"));
        Assert.Equal("wire-test", AttributeString(first, "context"));
        Assert.Equal("winui-test", AttributeString(first, "component"));

        // Дублирующий plain ERROR: тот же текст/уровень, но без exception-атрибутов.
        var second = FirstRecord(wire.Requests[1].Body);
        Assert.Equal(17, second.GetProperty("severityNumber").GetInt32());
        Assert.Equal("hyperdx-wire-boom", second.GetProperty("body").GetProperty("stringValue").GetString());
        Assert.Null(AttributeString(second, "exception.type"));
        Assert.Null(AttributeString(second, "telemetry.storedStacktrace"));
    }

    [Fact]
    public void CaptureErrorUsesStoredStackTraceWhenProvided()
    {
        using var wire = new TestWire();
        using var reporter = new HyperDxReporter($"http://127.0.0.1:{wire.Port}", "test-api-key-123", "winui-test");

        const string stored = "   at Stored.MarkerMethod() in C:\\code\\Here.cs:line 7";
        reporter.CaptureError(new WireBoomException("stored-stack-boom"), "wire-test", stored);
        reporter.Flush(TimeSpan.FromSeconds(2));

        Assert.Equal(2, wire.Requests.Count);
        var first = FirstRecord(wire.Requests[0].Body);
        Assert.Equal(stored, AttributeString(first, "exception.stacktrace"));
    }

    [Fact]
    public void CaptureMessagePostsSingleRecordWithoutContextAttribute()
    {
        using var wire = new TestWire();
        using var reporter = new HyperDxReporter($"http://127.0.0.1:{wire.Port}", "test-api-key-123", "winui-test");

        reporter.CaptureMessage(TelemetryLevel.Info, "my-target", "hello-info");
        reporter.Flush(TimeSpan.FromSeconds(2));

        var request = Assert.Single(wire.Requests);
        var record = FirstRecord(request.Body);
        Assert.Equal(9, record.GetProperty("severityNumber").GetInt32());
        Assert.Equal("hello-info", record.GetProperty("body").GetProperty("stringValue").GetString());
        Assert.Equal("my-target", AttributeString(record, "target"));
        Assert.Equal("winui-test", AttributeString(record, "component"));
        Assert.Null(AttributeString(record, "context"));

        // Off — подавлен полностью (LogLevel.None): новых запросов нет.
        reporter.CaptureMessage(TelemetryLevel.Off, "my-target", "suppressed");
        Assert.Single(wire.Requests);
    }

    [Theory]
    [InlineData("http://h:4318", "http://h:4318/v1/logs")]
    [InlineData("http://h:4318/", "http://h:4318/v1/logs")]
    [InlineData("http://h:4318/v1/logs", "http://h:4318/v1/logs")]
    [InlineData("http://h:4318/v1/logs/", "http://h:4318/v1/logs")]
    [InlineData("http://h:4318/v1/logs/v1/logs", "http://h:4318/v1/logs")]
    [InlineData("http://h:4318/v1/logs//", "http://h:4318/v1/logs")]
    [InlineData("http://h:4318?token=x", "http://h:4318?token=x")]
    [InlineData("http://h:4318/v1/logs?token=x", "http://h:4318/v1/logs?token=x")]
    [InlineData("  http://h:4318  ", "http://h:4318/v1/logs")]
    public void NormalizeEndpointCases(string input, string expected) =>
        Assert.Equal(expected, HyperDxReporter.NormalizeEndpoint(input));

    [Theory]
    [InlineData(LogLevel.Trace, 1)]
    [InlineData(LogLevel.Debug, 5)]
    [InlineData(LogLevel.Information, 9)]
    [InlineData(LogLevel.Warning, 13)]
    [InlineData(LogLevel.Error, 17)]
    [InlineData(LogLevel.Critical, 21)]
    public void SeverityNumbersMirrorOtlp(LogLevel level, int expected) =>
        Assert.Equal(expected, HyperDxReporter.SeverityNumber(level));

    [Fact]
    public void OffLevelMapsToNone() =>
        Assert.Equal(LogLevel.None, HyperDxReporter.MapLevel(TelemetryLevel.Off));
}
