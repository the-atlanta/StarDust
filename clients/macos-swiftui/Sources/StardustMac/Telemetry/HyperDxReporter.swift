import Foundation
import OpenTelemetryApi
import OpenTelemetrySdk

/// Reporter posting OTLP/HTTP JSON log records to HyperDX: OpenTelemetry
/// logs SDK `LoggerProviderSdk` with a simple processor over the custom
/// `JsonOtlpLogExporter`. Mirror of Rust `hyperdx.rs` (endpoint
/// normalization and `authorization` header semantics).
///
/// Processor choice: the stock simple processor exports synchronously on
/// emit. That is safe here because the manager's dispatcher is the only
/// caller (single background thread), so a slow endpoint stalls only
/// telemetry dispatch, never app threads — same trade-off as the Rust
/// simple processor. A batch processor would add a flusher thread and
/// shutdown/flush complexity for no benefit at this event rate.
final class HyperDxReporter: TelemetryReporter, @unchecked Sendable {
    /// Default per-request timeout for the OTLP exporter (Rust `DEFAULT_TIMEOUT`).
    static let defaultTimeout: TimeInterval = 5

    private let provider: LoggerProviderSdk
    private let processor: SimpleLogRecordProcessor
    private let logger: any OpenTelemetryApi.Logger
    private let component: String

    init?(endpoint: String, apiKey: String, component: String, timeout: TimeInterval = HyperDxReporter.defaultTimeout) {
        guard let url = URL(string: Self.normalizeEndpoint(endpoint)) else {
            return nil
        }
        let exporter = JsonOtlpLogExporter(endpoint: url, apiKey: apiKey, timeout: timeout)
        let processor = SimpleLogRecordProcessor(logRecordExporter: exporter)
        self.processor = processor
        provider = LoggerProviderSdk(
            resource: Resource(attributes: ["service.name": .string(component)]),
            logRecordProcessors: [processor])
        logger = provider.get(instrumentationScopeName: component)
        self.component = component
    }

    func captureError(_ error: CapturedTelemetryError) {
        emit(
            level: .error,
            target: error.context,
            body: error.message,
            attributes: [
                "exception.type": error.typeName,
                "exception.message": error.message,
                "exception.stacktrace": error.stacktrace,
                "context": error.context,
            ])
        // Plain duplicate ERROR record so the message also shows as a log.
        emit(level: .error, target: error.context, body: error.message, attributes: [:])
    }

    func captureMessage(level: TelemetryLogLevel, target: String, message: String) {
        emit(level: level, target: target, body: message, attributes: [:])
    }

    func flush(timeout: TimeInterval) {
        // SimpleLogRecordProcessor exports synchronously on emit;
        // forceFlush is kept for symmetry with streaming processors.
        _ = processor.forceFlush(explicitTimeout: timeout)
    }

    private func emit(
        level: TelemetryLogLevel,
        target: String,
        body: String,
        attributes: [String: String]
    ) {
        var merged: [String: AttributeValue] = [
            "target": .string(target),
            "component": .string(component),
        ]
        for (key, value) in attributes {
            merged[key] = .string(value)
        }
        logger.logRecordBuilder()
            .setSeverity(Self.severity(level))
            .setBody(.string(body))
            .setAttributes(merged)
            .emit()
    }

    /// Ensure the exporter endpoint ends with exactly one `/v1/logs`:
    /// repeated trailing `/v1/logs` suffixes collapse to one, a missing
    /// suffix is appended. Endpoints carrying a query string are left
    /// untouched (never appended to). Mirror of Rust `normalize_endpoint`.
    static func normalizeEndpoint(_ endpoint: String) -> String {
        var base = endpoint.trimmingCharacters(in: .whitespaces)
        while base.hasSuffix("/") {
            base.removeLast()
        }
        if base.contains("?") {
            return base
        }
        while base.hasSuffix("/v1/logs") {
            base.removeLast("/v1/logs".count)
            while base.hasSuffix("/") {
                base.removeLast()
            }
        }
        return "\(base)/v1/logs"
    }

    /// Map a level to the OTLP severity number (Trace=1 .. Error=17).
    static func severity(_ level: TelemetryLogLevel) -> Severity {
        switch level {
        case .trace: .trace
        case .debug: .debug
        case .info: .info
        case .warn: .warn
        case .error: .error
        }
    }
}
