import AppKit
import StardustClient
import SwiftUI

/// The "core unavailable" splash (5 design variants, selected by
/// `--core-down-variant=` / `STARDUST_CORE_DOWN_VARIANT`, default 3).
///
/// Supervisor contract: the core is an independent process — first we
/// probe for an already-running core and connect to it; only when
/// none answers do we spawn one (detached: it survives this launcher
/// closing and is never terminated by us). While the core is down the
/// GUI can only log, diagnose and try to repair — no local fallback
/// data is shown.
struct CoreDownSplashView: View {
    @Environment(AppState.self) private var app
    @State private var traceExpanded = false
    let message: String

    var body: some View {
        switch app.coreDownVariant {
        case 1: variant1
        case 2: variant2
        case 4: variant4
        case 5: variant5
        default: variant3
        }
    }

    // MARK: - Shared pieces

    private var logo: some View {
        Image("ServerLogo")
            .resizable()
            .scaledToFit()
            .frame(width: 72, height: 72)
            .accessibilityHidden(true)
    }

    private var titleText: some View {
        Text("Core unavailable")
            .font(.title2.bold())
            .accessibilityIdentifier(AccessibilityID.coreDownTitle)
    }

    private var reasonText: some View {
        Text(message)
            .font(.callout)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
            .accessibilityIdentifier(AccessibilityID.coreDownStatus)
    }

    /// Last protocol log lines (connection attempts/errors) for diagnostics.
    private var diagLines: [String] {
        ClientLogStore.shared.entries(source: .protocol)
            .suffix(4)
            .map(\.message)
    }

    /// Local trace entries (GUI + connection protocol) for the
    /// expandable diagnostics block — paths and statuses included.
    static func traceEntries() -> [LauncherLogEntry] {
        ClientLogStore.shared.entries()
            .filter { $0.source == .launcher || $0.source == .protocol }
    }

    /// Full trace text: one `time [source] LEVEL target: message`
    /// line per entry, oldest first.
    static func traceText(from entries: [LauncherLogEntry]) -> String {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm:ss.SSS"
        return entries.map { entry in
            "\(formatter.string(from: entry.timestamp)) [\(entry.source.rawValue)] \(entry.level.rawValue.uppercased()) \(entry.target): \(entry.message)"
        }.joined(separator: "\n")
    }

    @ViewBuilder
    private var diagnostics: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Diagnostics")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                Button {
                    traceExpanded.toggle()
                } label: {
                    HStack(spacing: 4) {
                        Text(traceExpanded ? "Hide trace" : "Show trace")
                        Image(systemName: traceExpanded ? "chevron.up" : "chevron.down")
                            .font(.caption2)
                    }
                }
                .buttonStyle(.link)
                .accessibilityIdentifier(AccessibilityID.coreDownTraceToggle)
            }
            if traceExpanded {
                traceBlock
            } else if !diagLines.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(Array(diagLines.enumerated()), id: \.offset) { _, line in
                        Text(line)
                            .font(.system(.caption2, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(12)
                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
                .accessibilityIdentifier(AccessibilityID.coreDownDiagnostics)
            }
        }
    }

    @ViewBuilder
    private var traceBlock: some View {
        VStack(alignment: .trailing, spacing: 6) {
            ScrollView {
                Text(Self.traceText(from: Self.traceEntries()))
                    .font(.system(.caption2, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
                    .accessibilityIdentifier(AccessibilityID.coreDownTraceText)
            }
            .frame(maxHeight: 180)
            .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
            Button("Copy") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(
                    Self.traceText(from: Self.traceEntries()), forType: .string)
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityIdentifier(AccessibilityID.coreDownTraceCopy)
        }
    }

    private var retryButton: some View {
        Button {
            app.retryConnect()
        } label: {
            if app.isConnecting {
                ProgressView().controlSize(.small)
            }
            Text("Try again")
        }
        .buttonStyle(.borderedProminent)
        .controlSize(.large)
        .keyboardShortcut(.defaultAction)
        .disabled(app.isConnecting)
        .accessibilityIdentifier(AccessibilityID.coreDownRetry)
    }

    private var debugLogButton: some View {
        Button("Open connection debug log") {
            app.route = .logs
            ClientLogStore.shared.append(
                source: .launcher, level: .info, target: "app",
                message: "core-down splash: opened connection debug log")
        }
        .buttonStyle(.bordered)
        .controlSize(.large)
        .accessibilityIdentifier(AccessibilityID.coreDownDebugLog)
    }

    private var installButton: some View {
        Button("Install core") {
            // No bundled installer exists yet: be honest instead of
            // pretending — log it and tell the user via toast.
            ClientLogStore.shared.append(
                source: .launcher, level: .warn, target: "app",
                message: "core-down splash: install requested, no bundled core installer")
            app.toast(String(localized: "Core installer is not bundled yet — see the debug log for paths"))
        }
        .buttonStyle(.bordered)
        .controlSize(.large)
        .accessibilityIdentifier(AccessibilityID.coreDownInstall)
    }

    // MARK: - Variants

    /// 1: centered card, one prominent action pair.
    private var variant1: some View {
        VStack(spacing: 18) {
            logo
            titleText
            reasonText
                .frame(maxWidth: 360)
            HStack(spacing: 12) {
                retryButton
                debugLogButton
            }
        }
        .padding(28)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    /// 2: split — identity left, diagnostics + actions right.
    private var variant2: some View {
        HStack(alignment: .top, spacing: 32) {
            VStack(spacing: 14) {
                logo
                titleText
                reasonText
            }
            .frame(maxWidth: 300)
            VStack(alignment: .leading, spacing: 14) {
                diagnostics
                HStack(spacing: 12) {
                    retryButton
                    debugLogButton
                    installButton
                }
            }
            .frame(maxWidth: 420)
        }
        .padding(36)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    /// 3 (default, recommended): centered column, diagnostics card,
    /// full-width Try again, secondary row beneath.
    private var variant3: some View {
        VStack(spacing: 16) {
            logo
            titleText
            reasonText
                .frame(maxWidth: 380)
            diagnostics
                .frame(maxWidth: 440)
            retryButton
                .frame(width: 280)
            HStack(spacing: 12) {
                debugLogButton
                installButton
            }
        }
        .padding(28)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    /// 4: minimal — big icon, one line, single action + text button.
    private var variant4: some View {
        VStack(spacing: 14) {
            Image(systemName: "bolt.horizontal.circle")
                .font(.system(size: 44))
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            titleText
            reasonText
                .frame(maxWidth: 340)
            retryButton
            Button("Open connection debug log") { app.route = .logs }
                .buttonStyle(.link)
                .accessibilityIdentifier(AccessibilityID.coreDownDebugLog)
        }
        .padding(28)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    /// 5: terminal panel — log tail first, actions below.
    private var variant5: some View {
        VStack(spacing: 16) {
            HStack(spacing: 12) {
                logo
                VStack(alignment: .leading, spacing: 2) {
                    titleText
                    Text(message)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                        .accessibilityIdentifier(AccessibilityID.coreDownStatus)
                }
                Spacer()
            }
            diagnostics
            HStack(spacing: 12) {
                retryButton
                debugLogButton
                installButton
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(28)
        .frame(maxWidth: 640)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// The connecting state: still the full-window splash (no sidebar,
/// no half-rendered Home) while the supervisor probes/spawns.
/// Home appears in one transition once connected + first snapshot
/// loaded; failure returns to the unavailable splash above.
struct CoreDownConnectingView: View {
    @Environment(AppState.self) private var app

    var body: some View {
        VStack(spacing: 18) {
            Image("ServerLogo")
                .resizable()
                .scaledToFit()
                .frame(width: 72, height: 72)
                .accessibilityHidden(true)
            ProgressView()
                .controlSize(.large)
                .accessibilityHidden(true)
            if let success = app.connectSuccessMessage {
                Text(success)
                    .font(.title3)
                    .accessibilityIdentifier(AccessibilityID.coreDownConnected)
            } else {
                Text("Connecting to the core…")
                    .font(.title3)
                    .accessibilityIdentifier(AccessibilityID.coreDownConnecting)
                if app.connectAttempt > 0 {
                    Text(String(localized: "Attempt \(app.connectAttempt) of 3"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            Button("Cancel") { app.cancelConnect() }
                .buttonStyle(.bordered)
                .accessibilityIdentifier(AccessibilityID.coreDownCancel)
        }
        .padding(28)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
