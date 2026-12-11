import StardustClient
import SwiftUI
import WebKit

/// The public server map, loaded through the core's local proxy.
///
/// The upstream address is never known to the client: on appear (and on
/// Refresh) the view asks the backend for the map endpoint and loads
/// ONLY the proxy URL the core returns. When the core disables the map,
/// its short reason code is shown; when the endpoint cannot be fetched,
/// the error text is shown instead of an endless spinner.
struct MapView: View {
    @Environment(AppState.self) private var app

    /// The web view shown in the detail pane.
    private let webView = WKWebView()
    /// Bumped by Refresh to re-ask the core for the endpoint.
    @State private var refreshToken = 0
    /// What the page currently shows.
    @State private var loadState: LoadState = .loading

    /// Page states driven by the core's map endpoint.
    enum LoadState: Equatable {
        /// Asking the core for the endpoint.
        case loading
        /// Endpoint enabled — the web view loads this proxy URL.
        case loaded(URL)
        /// Endpoint disabled in the core; carries its reason code.
        case disabled(String)
        /// The endpoint fetch itself failed; carries the error text.
        case failed(String)
    }

    var body: some View {
        content
            .task(id: refreshToken) { await loadEndpoint() }
            .toolbar {
                ToolbarItem {
                    Button {
                        refreshToken += 1
                    } label: {
                        Label("Refresh", systemImage: "arrow.clockwise")
                    }
                    .accessibilityIdentifier(AccessibilityID.mapRefresh)
                    .help("Reload the map")
                }
                ToolbarItem {
                    Button {
                        if case .loaded(let url) = loadState {
                            MacIntegration.open(url)
                        }
                    } label: {
                        Label("Open in Browser", systemImage: "safari")
                    }
                    .accessibilityIdentifier(AccessibilityID.mapOpenBrowser)
                    .disabled(loadStateURL == nil)
                    .help("Open the map in the default browser")
                }
            }
    }

    /// The currently loaded proxy URL, if any.
    private var loadStateURL: URL? {
        if case .loaded(let url) = loadState { return url }
        return nil
    }

    @ViewBuilder
    private var content: some View {
        switch loadState {
        case .loading:
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        case .loaded:
            MapWebView(webView: webView)
        case .disabled(let reason):
            messageView(
                icon: "map",
                text: Self.disabledText(for: reason),
                detail: reason.isEmpty ? nil : reason)
        case .failed(let text):
            messageView(
                icon: "exclamationmark.triangle",
                text: text,
                detail: nil)
        }
    }

    /// Empty/error state with a real retry through the endpoint fetch.
    private func messageView(icon: String, text: String, detail: String?) -> some View {
        VStack(spacing: 12) {
            Image(systemName: icon)
                .font(.system(size: 36))
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            Text(text)
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
            if let detail {
                Text(detail)
                    .font(.caption.monospaced())
                    .foregroundStyle(.tertiary)
            }
            Button("Retry") { refreshToken += 1 }
                .accessibilityIdentifier(AccessibilityID.mapRetry)
                .buttonStyle(.bordered)
        }
        .padding(28)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    /// Localized text for a core unavailable-reason code; unknown codes
    /// fall back to the generic line (the code itself stays visible).
    static func disabledText(for reason: String) -> String {
        switch reason {
        case "map.upstream_not_configured":
            String(localized: "Map is not available yet.")
        default:
            String(localized: "Map is not available yet.")
        }
    }

    /// Asks the backend (core in live, fixture in mock) for the endpoint
    /// and loads the returned proxy URL — never a hardcoded upstream.
    private func loadEndpoint() async {
        loadState = .loading
        do {
            let endpoint = try await app.backend.mapEndpoint()
            if endpoint.enabled, let url = URL(string: endpoint.proxyURL) {
                loadState = .loaded(url)
                webView.load(URLRequest(url: url))
            } else {
                loadState = .disabled(endpoint.unavailableReason)
            }
        } catch {
            loadState = .failed(AppState.humanErrorText(error))
        }
    }
}

/// A `WKWebView` hosted in SwiftUI.
private struct MapWebView: NSViewRepresentable {
    /// The web view to host.
    let webView: WKWebView

    func makeNSView(context: Context) -> WKWebView { webView }

    func updateNSView(_ nsView: WKWebView, context: Context) {}
}
