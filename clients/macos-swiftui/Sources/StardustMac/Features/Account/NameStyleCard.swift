import StardustClient
import SwiftUI

extension Color {
    /// "#rrggbb" as the server sends it.
    init?(hex: String) {
        let digits = hex.hasPrefix("#") ? String(hex.dropFirst()) : hex
        guard digits.count == 6, let value = UInt32(digits, radix: 16) else { return nil }
        self.init(
            red: Double(value >> 16 & 255) / 255, green: Double(value >> 8 & 255) / 255,
            blue: Double(value & 255) / 255)
    }
}

/// How the nickname looks in the server chat, with the badges and colors the
/// account may use.
struct NameStyleCard: View {
    @Environment(AppState.self) private var app
    let store: AccountStore
    let profile: AccountProfile

    @State private var badgeID: Int?
    @State private var gradientID: Int?

    private var badge: AccountProfile.Badge? { profile.badges.first { $0.id == badgeID } }
    private var gradient: AccountProfile.Gradient? { profile.gradients.first { $0.id == gradientID } }
    private var changed: Bool {
        badgeID != profile.activeBadgeID || gradientID != profile.activeGradientID
    }

    /// Badge and nickname as the server writes them in chat.
    private var styledName: [GameTextRun] {
        var runs: [GameTextRun] = []
        if let badge {
            runs.append(GameTextRun(badge.emoji + " ", color: badge.color))
        }
        runs.append(GameTextRun(
            profile.username, color: gradient?.start ?? "#ffffff", end: gradient?.end ?? ""))
        return runs
    }

    /// A dark chat-like backing, so light colors stay readable.
    private func chat(_ text: some View) -> some View {
        text
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.black.opacity(0.75), in: RoundedRectangle(cornerRadius: 8))
    }

    private var chatLine: [GameTextRun] {
        [GameTextRun("<")] + styledName
            + [GameTextRun("> " + String(localized: "Who is coming to the farm?"))]
    }

    private func badgeChip(_ item: AccountProfile.Badge?) -> some View {
        let selected = item?.id == badgeID
        return Button {
            badgeID = item?.id
        } label: {
            Group {
                if let item {
                    MinecraftText(runs: [GameTextRun(item.emoji, color: item.color)])
                } else {
                    Text("None")
                }
            }
            .frame(minWidth: 34, minHeight: 24)
            .padding(.horizontal, 4)
            .background(.black.opacity(0.75), in: RoundedRectangle(cornerRadius: 6))
            .overlay {
                RoundedRectangle(cornerRadius: 6)
                    .stroke(selected ? Color.accentColor : .clear, lineWidth: 2)
            }
        }
        .buttonStyle(.plain)
        .foregroundStyle(.white)
        .help(item?.label ?? "")
        .accessibilityLabel(Text(item?.label ?? String(localized: "None")))
        .accessibilityAddTraits(selected ? [.isSelected] : [])
    }

    private func fill(_ gradient: AccountProfile.Gradient?) -> AnyShapeStyle {
        guard let gradient, let start = Color(hex: gradient.start), let end = Color(hex: gradient.end)
        else { return AnyShapeStyle(.primary) }
        return AnyShapeStyle(LinearGradient(colors: [start, end], startPoint: .leading, endPoint: .trailing))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            chat(MinecraftText(runs: styledName, size: 3))
                .accessibilityIdentifier(AccessibilityID.accountName)
            if !profile.badges.isEmpty || !profile.gradients.isEmpty {
                chat(MinecraftText(runs: chatLine))
            }
            if !profile.badges.isEmpty {
                HStack(spacing: 8) {
                    Text("Badge")
                    badgeChip(nil)
                    ForEach(profile.badges) { badgeChip($0) }
                }
            }
            if !profile.gradients.isEmpty {
                HStack(spacing: 8) {
                    Text("Name color")
                    swatch(nil)
                    ForEach(profile.gradients) { swatch($0) }
                }
            }
            if changed {
                Button("Save Name Style") {
                    Task {
                        await store.perform(app, success: String(localized: "Name style saved")) {
                            try await app.backend.setNameStyle(badgeID: badgeID, gradientID: gradientID)
                        }
                    }
                }
                .buttonStyle(.borderedProminent)
                .disabled(store.isBusy)
            }
        }
        .onChange(of: profile, initial: true) {
            badgeID = profile.activeBadgeID
            gradientID = profile.activeGradientID
        }
    }

    private func swatch(_ item: AccountProfile.Gradient?) -> some View {
        let selected = item?.id == gradientID
        return Button {
            gradientID = item?.id
        } label: {
            RoundedRectangle(cornerRadius: 5)
                .fill(fill(item))
                .frame(width: 30, height: 20)
                .padding(2)
                .overlay {
                    RoundedRectangle(cornerRadius: 7)
                        .stroke(selected ? Color.accentColor : .clear, lineWidth: 2)
                }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(item?.label ?? String(localized: "None")))
        .accessibilityAddTraits(selected ? [.isSelected] : [])
    }
}
