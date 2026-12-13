using Xunit;

namespace Stardust.Client.Tests;

/// <summary>
/// Rustrak wire: envelope на /api/1/envelope/ с сообщением.
/// ВНИМАНИЕ: SentrySdk — процесс-глобален и инициализируется один раз за процесс;
/// этот класс — единственный реальный пользователь SDK в сьюте (остальные тесты
/// ходят в фейки или не доходят до init), поэтому порядок тестов внутри процесса
/// для него значения не имеет, а вот второй "живой" DSN в том же процессе — нельзя.
/// </summary>
public sealed class RustrakWireTests
{
    [Fact]
    public void CaptureErrorSendsEnvelopeWithMessage()
    {
        using var wire = new TestWire();
        var reporter = new RustrakReporter(
            $"http://publickey@127.0.0.1:{wire.Port}/1", "winui", TelemetryLevel.Debug);

        reporter.CaptureError(new InvalidOperationException("rustrak-envelope-boom"), "wire-test");
        reporter.Flush(TimeSpan.FromSeconds(5));

        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(6);
        RecordedRequest? found = null;
        while (DateTime.UtcNow < deadline && found is null)
        {
            found = wire.Requests.FirstOrDefault(request =>
                request.Path.Contains("/api/1/envelope/") && request.Body.Contains("rustrak-envelope-boom"));
            if (found is null) Thread.Sleep(10);
        }

        Assert.NotNull(found);
        Assert.Contains("/api/1/envelope/", found!.Path);
        Assert.Contains("rustrak-envelope-boom", found.Body);
    }
}
