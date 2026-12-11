import SwiftUI

/// Toolbar bell: unread badge plus the notifications popover, anchored
/// to the button by the system (same place and arrow on every screen).
struct NotificationsBell: View {
    @Environment(AppState.self) private var app
    @State private var isOpen = false

    var body: some View {
        Button {
            isOpen.toggle()
        } label: {
            // Fixed round size with or without a badge; the count sits
            // inside the circle's top-right.
            ZStack(alignment: .topTrailing) {
                Image(systemName: "bell")
                    .font(.system(size: 13))
                    .frame(width: 30, height: 30)
                if app.unreadNotificationCount > 0 {
                    Text(app.unreadNotificationCount > 9 ? "9+" : "\(app.unreadNotificationCount)")
                        .font(.system(size: 8.5, weight: .bold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 3)
                        .padding(.vertical, 1)
                        .background(Color.red, in: Capsule())
                        .padding(.top, 1)
                        .padding(.trailing, 1)
                        .accessibilityHidden(true)
                }
            }
        }
        .popover(isPresented: $isOpen, arrowEdge: .bottom) {
            NotificationsPanelView { isOpen = false }
        }
        // Opening and closing both mark everything as read, including
        // events that arrived while the panel was up.
        .onChange(of: isOpen) { app.unreadNotificationCount = 0 }
        .onChange(of: app.unreadNotificationCount) { _, count in
            if isOpen, count > 0 { app.unreadNotificationCount = 0 }
        }
        .accessibilityLabel(Text("Notifications"))
        .accessibilityIdentifier(AccessibilityID.notificationsBell)
        .help("Notifications")
    }
}
