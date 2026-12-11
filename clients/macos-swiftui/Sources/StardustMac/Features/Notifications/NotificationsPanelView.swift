import SwiftUI

/// One entry in the notifications panel. Info toasts land here after
/// their floating moment; the force-reload offer lives here until
/// the user acts on it (or declines).
struct AppNotification: Identifiable, Equatable {
    let id = UUID()
    let text: String
    var icon: String = "info.circle"
    var isForceReload: Bool = false
    let createdAt = Date()
}

/// The notifications popover: pending force-reload offer first (with
/// its actions), then recent info toasts (session-lived, newest
/// first, capped at 20 by the store in `AppState`).
struct NotificationsPanelView: View {
    @Environment(AppState.self) private var app
    /// Closes the popover.
    var onClose: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Notifications")
                    .font(.headline)
                Spacer()
                Button("Done") { onClose() }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .accessibilityIdentifier(AccessibilityID.notificationsClose)
            }

            if app.forceReloadOffer {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(alignment: .top, spacing: 8) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                        // Two deliberate lines (one per sentence):
                        // never a mid-phrase break or stray spaces.
                        VStack(alignment: .leading, spacing: 1) {
                            Text("The core is not responding safely.")
                            Text("Force reload it?")
                        }
                        .font(.callout)
                        .fixedSize(horizontal: false, vertical: true)
                    }
                    HStack(spacing: 8) {
                        Button("Force reload") {
                            onClose()
                            app.forceReloadCore()
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                        .accessibilityIdentifier(AccessibilityID.coreDownForceReload)
                        Button("Decline") { app.declineForceReload() }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            .accessibilityIdentifier(AccessibilityID.coreDownDecline)
                    }
                }
                .padding(12)
                .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 10))
            }

            let info = app.notifications.filter { !$0.isForceReload }
            if info.isEmpty && !app.forceReloadOffer {
                Text("No notifications")
                    .foregroundStyle(.secondary)
            } else {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(info.prefix(5)) { note in
                        HStack(alignment: .top, spacing: 8) {
                            Image(systemName: note.icon)
                                .foregroundStyle(.secondary)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(note.text).font(.callout)
                                Text(note.createdAt, style: .time)
                                    .font(.caption2)
                                    .foregroundStyle(.tertiary)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    if info.count > 5 {
                        Text(verbatim: "+\(info.count - 5) more")
                            .font(.caption)
                            .foregroundStyle(.tertiary)
                    }
                }
            }
        }
        .padding(16)
        .frame(width: 340)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(AccessibilityID.notificationsPanel)
    }
}
