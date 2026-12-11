import StardustClient
import SwiftUI

/// The account footer of the sidebar: the head of the player's skin and the
/// name, highlighted like a sidebar row while the account page is open. Its
/// insets keep the highlight clear of the sidebar's rounded corners.
struct SidebarAccountRow: View {
    @Environment(AppState.self) private var app
    @Environment(\.controlActiveState) private var windowState
    let selection: Binding<Route>
    @State private var head: NSImage?

    private var isSelected: Bool { selection.wrappedValue == .account }
    private var isEmphasized: Bool { isSelected && windowState != .inactive }

    private var highlight: AnyShapeStyle {
        if isEmphasized { return AnyShapeStyle(Color.accentColor) }
        return isSelected ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear)
    }

    var body: some View {
        Button {
            selection.wrappedValue = .account
        } label: {
            HStack(spacing: 8) {
                avatar
                Text(app.account.username).lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 0)
            }
            .foregroundStyle(isEmphasized ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
            .padding(.horizontal, 8)
            .frame(maxWidth: .infinity, minHeight: 36)
            .background(highlight, in: RoundedRectangle(cornerRadius: 8))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(AccessibilityID.accountRow)
        .accessibilityAddTraits(isSelected ? [.isSelected] : [])
        .help("Account")
        .padding(.horizontal, 10)
        .padding(.top, 8)
        .padding(.bottom, 10)
        .task(id: "\(app.account.username) \(app.skinRevision)") {
            let skin = try? await app.backend.playerSkin(
                username: app.account.username, headOnly: false)
            head = skin.flatMap { NSImage(data: $0.png) }.map(SkinTextures.headImage(from:))
        }
    }

    @ViewBuilder
    private var avatar: some View {
        if let head {
            Image(nsImage: head)
                .interpolation(.none)
                .resizable()
                .frame(width: 20, height: 20)
                .clipShape(RoundedRectangle(cornerRadius: 3))
                .accessibilityHidden(true)
        } else {
            Image(systemName: "person.crop.circle.fill")
                .resizable()
                .frame(width: 20, height: 20)
                .accessibilityHidden(true)
        }
    }
}
