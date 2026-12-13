import Foundation

/// Backend health probes. Mirror of Rust `probe.rs`.
enum TelemetryProbe {
    // MARK: - Probes (mirror of Rust `probe.rs`)

    static func probeHyperDx(config: TelemetryConfig) async -> Bool {
        guard let endpoint = config.hyperdxEndpoint, config.hyperdxApiKey != nil else {
            return false
        }
        return await hyperdxAlive(endpoint: endpoint, timeout: config.healthcheckTimeout)
    }

    static func probeRustrak(config: TelemetryConfig) async -> Bool {
        guard let dsn = config.rustrakDsn else { return false }
        return await rustrakAlive(dsn: dsn, timeout: config.healthcheckTimeout)
    }

    /// HyperDX is alive if the base endpoint (without `/v1/logs`) answers
    /// any HTTP response within the timeout; transport errors are dead.
    static func hyperdxAlive(endpoint: String, timeout: TimeInterval) async -> Bool {
        guard let url = URL(string: hyperdxBase(endpoint)) else { return false }
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = timeout
        do {
            _ = try await URLSession.shared.data(for: request)
            return true
        } catch {
            return false
        }
    }

    /// Rustrak is alive iff `GET {dsn-origin}/health` answers status 200.
    static func rustrakAlive(dsn: String, timeout: TimeInterval) async -> Bool {
        guard let origin = rustrakOrigin(dsn), let url = URL(string: "\(origin)/health") else {
            return false
        }
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = timeout
        do {
            let (_, response) = try await URLSession.shared.data(for: request)
            return (response as? HTTPURLResponse)?.statusCode == 200
        } catch {
            return false
        }
    }

    static func hyperdxBase(_ endpoint: String) -> String {
        var trimmed = endpoint.trimmingCharacters(in: .whitespaces)
        while trimmed.hasSuffix("/") {
            trimmed.removeLast()
        }
        if trimmed.hasSuffix("/v1/logs") {
            return String(trimmed.dropLast("/v1/logs".count))
        }
        return trimmed
    }

    /// Parse `scheme://key@host[:port]/project` down to `scheme://host[:port]`.
    static func rustrakOrigin(_ dsn: String) -> String? {
        let trimmed = dsn.trimmingCharacters(in: .whitespaces)
        guard let separator = trimmed.range(of: "://") else { return nil }
        let scheme = trimmed[..<separator.lowerBound]
        let rest = trimmed[separator.upperBound...]
        let hostPort = rest.split(separator: "@", omittingEmptySubsequences: false).last ?? ""
        let host = hostPort.split(separator: "/", omittingEmptySubsequences: false).first ?? ""
        guard !host.isEmpty else { return nil }
        return "\(scheme)://\(host)"
    }
}
