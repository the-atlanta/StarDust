import Foundation
import OpenTelemetryApi
import OpenTelemetrySdk

/// OTLP/HTTP **JSON** log exporter, hand-rolled for parity with the Rust
/// reporter's `Protocol::HttpJson`.
///
/// Why not `OtlpHttpLogExporter` from opentelemetry-swift? Verified in
/// the fetched 2.x sources (2.0.0 and 2.6.0 alike): its request builder
/// always sends protobuf (`serializedData()`, `application/x-protobuf`)
/// and ignores `OtlpConfiguration.exportAsJson`. This exporter instead
/// serializes the OTLP/JSON mapping directly from `ReadableLogRecord`
/// and POSTs it with `Content-Type: application/json`.
///
/// Failure policy: a failed export is dropped (no requeue). The
/// telemetry manager's bounded queue is the only buffering layer, which
/// keeps retry/amplification semantics identical to the Rust reporter
/// (whose simple processor also drops on exporter failure).
final class JsonOtlpLogExporter: LogRecordExporter, @unchecked Sendable {
    private let endpoint: URL
    private let apiKey: String
    private let timeout: TimeInterval
    private let session: URLSession

    init(endpoint: URL, apiKey: String, timeout: TimeInterval, session: URLSession = .shared) {
        self.endpoint = endpoint
        self.apiKey = apiKey
        self.timeout = timeout
        self.session = session
    }

    func export(logRecords: [ReadableLogRecord], explicitTimeout: TimeInterval?) -> ExportResult {
        guard !logRecords.isEmpty else { return .success }
        let body = Self.serialize(logRecords: logRecords)
        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.timeoutInterval = explicitTimeout ?? timeout
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue(apiKey, forHTTPHeaderField: "authorization")
        request.httpBody = body

        let semaphore = DispatchSemaphore(value: 0)
        var result: ExportResult = .failure
        let task = session.dataTask(with: request) { _, response, error in
            if error == nil,
                let http = response as? HTTPURLResponse,
                (200..<300).contains(http.statusCode)
            {
                result = .success
            }
            semaphore.signal()
        }
        task.resume()
        let waitTimeout = explicitTimeout ?? timeout
        if semaphore.wait(timeout: .now() + waitTimeout) == .timedOut {
            task.cancel()
            return .failure
        }
        return result
    }

    func forceFlush(explicitTimeout: TimeInterval?) -> ExportResult {
        // Export is synchronous; there is nothing buffered to flush.
        .success
    }

    func shutdown(explicitTimeout: TimeInterval?) {}

    // MARK: - OTLP/JSON serialization

    /// Serialize log records to the OTLP/JSON `ExportLogsServiceRequest`
    /// shape: resourceLogs → scopeLogs → logRecords, grouped by resource
    /// and instrumentation scope, attributes in the
    /// `{"key":..,"value":{"stringValue":..}}` mapping.
    static func serialize(logRecords: [ReadableLogRecord]) -> Data {
        var byResource: [Resource: [InstrumentationScopeInfo: [[String: Any]]]] = [:]
        var resourceOrder: [Resource] = []
        var scopeOrder: [Resource: [InstrumentationScopeInfo]] = [:]
        for record in logRecords {
            if byResource[record.resource] == nil {
                resourceOrder.append(record.resource)
                byResource[record.resource] = [:]
            }
            if byResource[record.resource]?[record.instrumentationScopeInfo] == nil {
                scopeOrder[record.resource, default: []].append(record.instrumentationScopeInfo)
                byResource[record.resource]?[record.instrumentationScopeInfo] = []
            }
            byResource[record.resource]?[record.instrumentationScopeInfo]?.append(
                logRecordJSON(record))
        }
        let resourceLogs: [[String: Any]] = resourceOrder.map { resource in
            let scopeLogs: [[String: Any]] = (scopeOrder[resource] ?? []).map { scope in
                var scopeJSON: [String: Any] = ["name": scope.name]
                if let version = scope.version { scopeJSON["version"] = version }
                if let schemaUrl = scope.schemaUrl { scopeJSON["schemaUrl"] = schemaUrl }
                if let attributes = scope.attributes {
                    scopeJSON["attributes"] = attributesJSON(attributes)
                }
                return [
                    "scope": scopeJSON,
                    "logRecords": byResource[resource]?[scope] ?? [],
                ]
            }
            return [
                "resource": ["attributes": attributesJSON(resource.attributes)],
                "scopeLogs": scopeLogs,
            ]
        }
        let payload: [String: Any] = ["resourceLogs": resourceLogs]
        // Strings/numbers/bools only above, so this cannot fail in
        // practice; fall back to an empty request rather than crash.
        return (try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]))
            ?? Data("{}".utf8)
    }

    private static func logRecordJSON(_ record: ReadableLogRecord) -> [String: Any] {
        var json: [String: Any] = [
            "timeUnixNano": unixNanoString(record.timestamp),
            "observedTimeUnixNano": unixNanoString(record.observedTimestamp ?? record.timestamp),
            "attributes": attributesJSON(record.attributes),
        ]
        if let severity = record.severity {
            json["severityNumber"] = severity.rawValue
            json["severityText"] = severity.description
        }
        if let body = record.body {
            json["body"] = attributeValueJSON(body)
        }
        if let spanContext = record.spanContext, spanContext.isValid {
            json["traceId"] = spanContext.traceId.hexString
            json["spanId"] = spanContext.spanId.hexString
            json["flags"] = Int(spanContext.traceFlags.byte)
        }
        return json
    }

    private static func attributesJSON(_ attributes: [String: AttributeValue]) -> [[String: Any]] {
        attributes.keys.sorted().map { key in
            [
                "key": key,
                "value": attributeValueJSON(attributes[key] ?? .string("")),
            ]
        }
    }

    /// OTLP JSON value mapping. `intValue` is a string per the JSON
    /// mapping (int64 exceeds exact JS/JSON number range).
    static func attributeValueJSON(_ value: AttributeValue) -> [String: Any] {
        switch value {
        case .string(let string):
            return ["stringValue": string]
        case .bool(let bool):
            return ["boolValue": bool]
        case .int(let int):
            return ["intValue": String(int)]
        case .double(let double):
            return ["doubleValue": double.isFinite ? double : 0]
        case .array(let array):
            return ["arrayValue": ["values": array.values.map(attributeValueJSON)]]
        case .set(let set):
            return ["kvlistValue": ["values": attributesJSON(set.labels)]]
        case .stringArray(let values):
            return ["arrayValue": ["values": values.map { ["stringValue": $0] }]]
        case .boolArray(let values):
            return ["arrayValue": ["values": values.map { ["boolValue": $0] }]]
        case .intArray(let values):
            return ["arrayValue": ["values": values.map { ["intValue": String($0)] }]]
        case .doubleArray(let values):
            return ["arrayValue": ["values": values.map { ["doubleValue": $0.isFinite ? $0 : 0] }]]
        }
    }

    private static func unixNanoString(_ date: Date) -> String {
        let nanos = date.timeIntervalSince1970 * 1_000_000_000
        guard nanos.isFinite, nanos > 0, nanos < 9.223_372e18 else { return "0" }
        return String(UInt64(nanos))
    }
}
