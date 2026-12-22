import AppKit
import SwiftUI

public struct AppSidebarView: View {
    @ObservedObject var care: CareStore
    @ObservedObject var volumeMonitor: VolumeMonitor
    @ObservedObject var prefs: AppPreferences
    public var onSelectSection: (SidebarSection) -> Void
    public var onOpenVolume: (DiskVolume) -> Void

    public var body: some View {
        let collapsed = care.sidebarCollapsed
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                DiamondDiskBrandMark(size: 18)
                if !collapsed {
                    Text("DiamondDisk")
                        .font(.system(size: 13, weight: .bold))
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                Button {
                    withAnimation(.easeOut(duration: 0.16)) {
                        care.sidebarCollapsed.toggle()
                    }
                } label: {
                    Image(systemName: "sidebar.left")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .frame(width: 24, height: 24)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("Toggle Sidebar (Cmd+Opt+S)")
            }
            .padding(.horizontal, collapsed ? 10 : 12)
            .padding(.vertical, 10)

            Divider()

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 14) {
                    group(title: "ANALYZE", items: [.volumes, .spaceMap], collapsed: collapsed)
                    group(title: "CLEAN & OPTIMIZE", items: [.smartScan, .cleanup, .largeFiles, .duplicates, .advisor], collapsed: collapsed)
                    group(title: "SYSTEM", items: [.speed, .apps, .protection], collapsed: collapsed)
                }
                .padding(.vertical, 10)
                .padding(.horizontal, collapsed ? 6 : 8)
            }

            Spacer(minLength: 0)

            if !collapsed {
                driveDock
                Divider()
            }

            footerButtons(collapsed: collapsed)
        }
        .frame(width: collapsed ? 56 : 208)
        .background(.bar)
        .overlay(alignment: .trailing) { Divider() }
    }

    @ViewBuilder
    private func group(title: String, items: [SidebarSection], collapsed: Bool) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            if !collapsed {
                Text(title)
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 8)
                    .padding(.bottom, 2)
            }
            ForEach(items) { item in
                navButton(item, collapsed: collapsed)
            }
        }
    }

    private func navButton(_ section: SidebarSection, collapsed: Bool) -> some View {
        let active = care.activeScreen == section
        return Button {
            onSelectSection(section)
        } label: {
            HStack(spacing: 8) {
                Image(systemName: section.symbol)
                    .font(.system(size: 13))
                    .frame(width: 20)
                    .foregroundStyle(active ? Color.accentColor : .secondary)
                if !collapsed {
                    Text(section.rawValue)
                        .font(.system(size: 12.5, weight: active ? .semibold : .regular))
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    if section == .cleanup && care.safeReclaimableBytes > 0 {
                        Text(prefs.formatBytes(care.safeReclaimableBytes))
                            .font(.system(size: 10, weight: .semibold).monospacedDigit())
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Capsule().fill(Color.orange.opacity(0.2)))
                            .foregroundStyle(.orange)
                    }
                }
            }
            .padding(.horizontal, collapsed ? 6 : 8)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: collapsed ? .center : .leading)
            .background(
                RoundedRectangle(cornerRadius: 7)
                    .fill(active ? Color.accentColor.opacity(0.15) : Color.clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(section.rawValue)
    }

    private var driveDock: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("DRIVES")
                .font(.system(size: 10, weight: .semibold))
                .foregroundStyle(.secondary)
            ForEach(volumeMonitor.volumes.prefix(3)) { vol in
                let usedPct = vol.totalBytes > 0 ? min(1.0, Double(vol.usedBytes) / Double(vol.totalBytes)) : 0
                let junkBytes = vol.mountPath == "/" ? care.safeReclaimableBytes : 0
                let junkPct = vol.totalBytes > 0 ? min(usedPct, Double(junkBytes) / Double(vol.totalBytes)) : 0
                Button {
                    onOpenVolume(vol)
                } label: {
                    VStack(alignment: .leading, spacing: 3) {
                        HStack {
                            Text(vol.name)
                                .font(.system(size: 11, weight: .medium))
                                .lineLimit(1)
                            Spacer()
                            Text("\(prefs.formatBytes(vol.usedBytes))")
                                .font(.system(size: 10).monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                        GeometryReader { geo in
                            ZStack(alignment: .leading) {
                                Capsule().fill(Color.secondary.opacity(0.18))
                                HStack(spacing: 0) {
                                    Rectangle()
                                        .fill(Color.accentColor)
                                        .frame(width: max(0, geo.size.width * (usedPct - junkPct)))
                                    if junkPct > 0 {
                                        Rectangle()
                                            .fill(Color.orange)
                                            .frame(width: geo.size.width * junkPct)
                                    }
                                }
                                .clipShape(Capsule())
                            }
                        }
                        .frame(height: 5)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            if care.safeReclaimableBytes > 0 {
                Text("\(prefs.formatBytes(care.safeReclaimableBytes)) reclaimable")
                    .font(.system(size: 10.5))
                    .foregroundStyle(.orange)
            }
        }
        .padding(12)
    }

    private func footerButtons(collapsed: Bool) -> some View {
        HStack(spacing: 4) {
            if !collapsed {
                Button { onSelectSection(.feedback) } label: {
                    Label("Feedback", systemImage: "text.bubble")
                        .font(.system(size: 11))
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 6)
                .padding(.vertical, 4)

                Button { onSelectSection(.support) } label: {
                    Label("Support", systemImage: "heart")
                        .font(.system(size: 11))
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 6)
                .padding(.vertical, 4)
            }
            Spacer(minLength: 0)
            Button {
                NSApp.sendAction(Selector(("showSettingsWindow:")), to: nil, from: nil)
            } label: {
                Image(systemName: "gearshape")
                    .font(.system(size: 12))
                    .frame(width: 26, height: 26)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Preferences (Cmd+,)")
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
    }
}
