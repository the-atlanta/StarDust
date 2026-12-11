import StardustClient
import SwiftUI

extension HomeView {
    // MARK: - Variant 1: hero

    /// Large identity block, one dominant CTA, then plain information rows.
    var hero: some View {
        VStack(alignment: .leading, spacing: 20) {
            header(iconSize: 56)
            primaryActionZone
            Divider()
            Text("Information").font(.headline)
            buildRows
            coreRows
        }
        .frame(maxWidth: 680, alignment: .leading)
    }

    // MARK: - Variant 2: dashboard

    /// Header and CTA on top, status as a two-column grid of tiles.
    var dashboard: some View {
        VStack(alignment: .leading, spacing: 16) {
            header(iconSize: 44)
            primaryActionZone
            LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 12) {
                tile("Build Version", app.launchBuild?.version)
                tile("Status", app.launchBuild.map { status(of: $0) })
                tile("Core", app.coreVersion?.core)
                tile("Protocol", app.coreVersion?.protocolVersion)
                tile("Connection", String(localized: app.coreVersion == nil ? "Not connected" : "Connected"))
                if app.isMock {
                    tile("Account", app.account.username)
                } else {
                    tile("Mode", String(localized: "Live"))
                }
            }
        }
        .frame(maxWidth: 760, alignment: .leading)
    }

    func tile(_ label: String, _ value: String?) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(.caption).foregroundStyle(.secondary)
            Text(value ?? "—").font(.headline).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(14)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
        .accessibilityElement(children: .combine)
    }

    // MARK: - Variant 3: editorial

    /// Full-width editorial sections: headline, rows, divider, next section.
    var editorial: some View {
        VStack(alignment: .leading, spacing: 24) {
            header(iconSize: 48)
            primaryActionZone
            Divider()
            section("Information") { buildRows }
            Divider()
            section("Overview") { coreRows }
            if app.isMock {
                Divider()
                section("Account") {
                    LabeledContent("Account", value: app.account.username)
                }
            }
        }
    }

    func section(_ title: String, @ViewBuilder rows: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.headline)
            rows()
        }
    }

    // MARK: - Variant 4: minimal

    /// One centered column: icon, name, a single CTA, one status line.
    var minimal: some View {
        VStack(spacing: 14) {
            appIcon(72)
            Text(app.launchBuild?.name ?? "Stardust")
                .font(.title.bold())
            if let build = app.launchBuild {
                Text("Minecraft \(build.minecraft) · \(build.loader) · \(status(of: build))")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            } else if let version = app.coreVersion {
                Text("Core \(version.core)")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            VStack(alignment: .leading, spacing: 12) {
                primaryActionZone
            }
            .frame(maxWidth: 340)
            .padding(.top, 8)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(28)
    }

    // MARK: - Variant 5: media

    /// Header and CTA, a grouped overview, then (in mock) news and server.
    var media: some View {
        VStack(alignment: .leading, spacing: 20) {
            header(iconSize: 48)
            primaryActionZone
            GroupBox("Overview") {
                VStack(alignment: .leading, spacing: 8) {
                    buildRows
                    coreRows
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            if app.isMock {
                section("Latest News") {
                    ForEach(app.news.prefix(3)) { item in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(item.title).font(.headline)
                            Text("\(item.author) · \(item.date)")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .padding(.vertical, 2)
                    }
                }
                section("Server") {
                    LabeledContent("Status", value: statusLine)
                }
            }
        }
        .frame(maxWidth: 680, alignment: .leading)
    }
}
