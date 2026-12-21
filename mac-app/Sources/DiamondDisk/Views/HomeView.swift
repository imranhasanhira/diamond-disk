import SwiftUI
import AppKit
import UniformTypeIdentifiers

/// Testable Home selection copy and scan-button enablement (independent of SwiftUI layout).
public enum HomeSelectionState {
    public struct VolumeBrief: Equatable {
        public var id: String
        public var name: String
        public var usedBytes: UInt64
        public init(id: String, name: String, usedBytes: UInt64) {
            self.id = id
            self.name = name
            self.usedBytes = usedBytes
        }
    }

    public static func resolvedSelectionID(
        volumes: [VolumeBrief],
        currentID: String?
    ) -> String? {
        if let currentID, volumes.contains(where: { $0.id == currentID }) {
            return currentID
        }
        return volumes.first?.id
    }

    public static func chosenVolume(
        volumes: [VolumeBrief],
        selectedID: String?
    ) -> VolumeBrief? {
        guard let selectedID else { return nil }
        return volumes.first(where: { $0.id == selectedID })
    }

    public static func scanEnabled(selectedVolume: VolumeBrief?) -> Bool {
        selectedVolume != nil
    }

    public static func title(hasTarget: Bool) -> String {
        hasTarget ? "Ready to Scan" : "Select a Drive or Folder"
    }

    public static func targetLabel(chosen: VolumeBrief?) -> String {
        chosen?.name ?? ""
    }

    public static func usedSubtitle(chosen: VolumeBrief?, formatBytes: (UInt64) -> String) -> String {
        guard let chosen else { return "" }
        return "\(formatBytes(chosen.usedBytes)) used"
    }
}

/// Signature 140×140 pt circular Scan control with sapphire fill and admin amber ring.
public struct CircularScanButtonStyle: ButtonStyle {
    public var scanAsAdmin: Bool
    public var isEnabled: Bool

    public func makeBody(configuration: Configuration) -> some View {
        CircularScanButtonBody(
            configuration: configuration,
            scanAsAdmin: scanAsAdmin,
            isEnabled: isEnabled
        )
    }
}

private struct CircularScanButtonBody: View {
    let configuration: ButtonStyleConfiguration
    var scanAsAdmin: Bool
    var isEnabled: Bool
    @State private var hovering = false

    var body: some View {
        let pressed = configuration.isPressed && isEnabled
        ZStack {
            Circle()
                .fill(
                    RadialGradient(
                        colors: isEnabled
                            ? [Color(red: 0.055, green: 0.647, blue: 0.914), Color(red: 0.145, green: 0.388, blue: 0.922)]
                            : [Color(white: 0.45), Color(white: 0.32)],
                        center: .center,
                        startRadius: 4,
                        endRadius: 78
                    )
                )
            Circle()
                .strokeBorder(
                    AngularGradient(
                        colors: scanAsAdmin
                            ? [Color(red: 0.961, green: 0.620, blue: 0.043), Color(red: 0.984, green: 0.749, blue: 0.141), Color(red: 0.961, green: 0.620, blue: 0.043)]
                            : [Color(red: 0.133, green: 0.827, blue: 0.933), Color(red: 0.400, green: 0.910, blue: 0.976), Color(red: 0.133, green: 0.827, blue: 0.933)],
                        center: .center
                    ),
                    lineWidth: 4
                )
            VStack(spacing: 4) {
                DiamondDiskBrandMark(size: 22)
                Text("Scan")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(.white)
                if scanAsAdmin && isEnabled {
                    Image(systemName: "shield.fill")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(Color(red: 0.984, green: 0.749, blue: 0.141))
                }
            }
        }
        .frame(width: 140, height: 140)
        .shadow(
            color: hovering && isEnabled
                ? (scanAsAdmin ? Color.orange.opacity(0.45) : Color.cyan.opacity(0.45))
                : Color.black.opacity(isEnabled ? 0.18 : 0),
            radius: hovering && isEnabled ? 16 : 6,
            y: 2
        )
        .scaleEffect(pressed ? 0.97 : 1.0)
        .opacity(isEnabled ? 1.0 : 0.40)
        .animation(.easeOut(duration: 0.12), value: pressed)
        .animation(.easeInOut(duration: 0.18), value: scanAsAdmin)
        .onHover { hovering = $0 }
        .contentShape(Circle())
    }
}

/// Home tab: two-panel drive picker. Left lists volumes and the dropzone; right is the Scan dock.
public struct HomeView: View {
    @ObservedObject var volumeMonitor: VolumeMonitor
    @ObservedObject var tabManager: WorkspaceTabManager
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var prefs: AppPreferences
    public var onShowOnboarding: () -> Void

    @State private var isDropTargeted = false
    @State private var tccAlertPaths: [String] = []
    @State private var showTCCAlert = false
    @State private var scanAsAdministrator = false

    public init(
        volumeMonitor: VolumeMonitor,
        tabManager: WorkspaceTabManager,
        permissionManager: PermissionManager,
        prefs: AppPreferences,
        onShowOnboarding: @escaping () -> Void
    ) {
        self.volumeMonitor = volumeMonitor
        self.tabManager = tabManager
        self.permissionManager = permissionManager
        self.prefs = prefs
        self.onShowOnboarding = onShowOnboarding
    }

    public var body: some View {
        HStack(spacing: 0) {
            leftPanel
            Rectangle()
                .fill(Color(nsColor: .separatorColor))
                .frame(width: 1)
            rightPanel
        }
        .frame(minWidth: 860, minHeight: 600)
        .background(keyboardBridge)
        .onAppear { syncSelectedVolume() }
        .onChange(of: volumeMonitor.volumes) { _ in syncSelectedVolume() }
        .alert("Full Disk Access Recommended", isPresented: $showTCCAlert) {
            Button("Open Settings") { permissionManager.openFullDiskAccessSettings() }
            Button("Scan Anyway") {
                let name = tccAlertPaths.count == 1 ? URL(fileURLWithPath: tccAlertPaths[0]).lastPathComponent : "\(tccAlertPaths.count) Folders"
                startScan(paths: tccAlertPaths, displayName: name, threads: resolveThreads(for: nil), isAdmin: false, mountPath: nil)
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("The selected library/folder is protected by macOS privacy permissions and may appear empty without Full Disk Access.")
        }
    }

    private var leftHeaderRow: some View {
        HStack(spacing: 10) {
            DiamondDiskBrandMark(size: 22)
            Text("DiamondDisk")
                .font(.headline)
            Spacer()
            Button {
                if permissionManager.hasFullDiskAccess {
                    onShowOnboarding()
                } else {
                    permissionManager.openFullDiskAccessSettings()
                }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: permissionManager.hasFullDiskAccess ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(permissionManager.hasFullDiskAccess ? Color.green : Color.orange)
                    Text(permissionManager.hasFullDiskAccess ? "Full Disk Access" : "Limited Access")
                        .font(.caption.weight(.medium))
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(Capsule().fill(.quaternary))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(permissionManager.hasFullDiskAccess ? "Full Disk Access granted" : "Grant Full Disk Access")
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 10)
    }

    private var leftPanel: some View {
        VStack(spacing: 0) {
            leftHeaderRow
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    volumeSection(.internalDisk)
                    volumeSection(.externalRemovable)
                    volumeSection(.network)

                    recentScansSection

                    VStack(spacing: 10) {
                        Image(systemName: "folder.badge.plus")
                            .font(.system(size: 26))
                            .foregroundStyle(isDropTargeted ? Color.accentColor : .secondary)
                        Text("Drop folders or libraries here to scan")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                        Button("Choose Folder(s)...") {
                            openFolderPicker()
                        }
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 26)
                    .background(
                        RoundedRectangle(cornerRadius: 12)
                            .strokeBorder(
                                isDropTargeted ? Color.accentColor : Color.secondary.opacity(0.35),
                                style: StrokeStyle(lineWidth: 1.5, dash: [6, 5])
                            )
                            .background(RoundedRectangle(cornerRadius: 12).fill(isDropTargeted ? Color.accentColor.opacity(0.08) : Color.clear))
                    )
                    .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
                        handleDrop(providers)
                    }
                }
                .padding(18)
            }
        }
        .frame(maxWidth: .infinity)
    }

    @ViewBuilder
    private var recentScansSection: some View {
        let items = tabManager.recentScans.items
        if !items.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                Text("RECENT SCANS")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 10) {
                        ForEach(items) { item in
                            recentScanCard(item)
                        }
                    }
                    .padding(.vertical, 2)
                }
            }
        }
    }

    private func recentScanCard(_ item: RecentScanItem) -> some View {
        let status = RecentScansStore.status(for: item, mountedVolumes: volumeMonitor.volumes)
        let isConnected = status.isConnected
        let iconName: String = {
            if item.kind == .folder { return "folder.fill" }
            if case .connectedVolume(let vol) = status {
                return vol.group == .internalDisk ? "internaldrive.fill" : "externaldrive.fill"
            }
            return "externaldrive"
        }()

        return Button {
            openRecentItem(item, status: status)
        } label: {
            HStack(spacing: 8) {
                Image(systemName: iconName)
                    .font(.system(size: 16))
                    .foregroundStyle(isConnected ? Color.accentColor : Color.secondary)
                VStack(alignment: .leading, spacing: 2) {
                    Text(item.displayName)
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .foregroundStyle(isConnected ? Color.primary : Color.secondary)
                    HStack(spacing: 4) {
                        if item.lastUsedBytes > 0 {
                            Text(prefs.formatBytes(item.lastUsedBytes))
                                .font(.caption2.monospacedDigit())
                                .foregroundStyle(.secondary)
                            Text("·")
                                .font(.caption2)
                                .foregroundStyle(.tertiary)
                        }
                        Text(status.label)
                            .font(.caption2.weight(.medium))
                            .foregroundStyle(isConnected ? Color.green : Color.secondary)
                    }
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .frame(maxWidth: 210, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 8)
                    .fill(Color(nsColor: .controlBackgroundColor).opacity(isConnected ? 1.0 : 0.55))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 8)
                    .strokeBorder(Color.secondary.opacity(isConnected ? 0.25 : 0.14), lineWidth: 1)
            )
            .opacity(isConnected ? 1.0 : 0.58)
        }
        .buttonStyle(.plain)
        .disabled(!isConnected)
        .help(isConnected ? "Open \(item.displayName)" : "Drive or folder is not currently connected")
        .contextMenu {
            Button("Remove from Recents") {
                tabManager.recentScans.remove(id: item.id)
            }
            Button("Clear All Recents", role: .destructive) {
                tabManager.recentScans.clear()
            }
        }
    }

    private func openRecentItem(_ item: RecentScanItem, status: RecentScanStatus) {
        let resolvedVol: DiskVolume?
        if case .connectedVolume(let v) = status { resolvedVol = v } else { resolvedVol = nil }
        if let existingId = tabManager.existingTabID(for: item, resolvedVolume: resolvedVol) {
            tabManager.select(existingId)
            return
        }
        switch status {
        case .connectedVolume(let vol):
            startScan(paths: [vol.mountPath], displayName: vol.name, threads: resolveThreads(for: vol), isAdmin: item.isAdmin, mountPath: vol.mountPath)
        case .connectedFolder:
            startScan(paths: item.paths, displayName: item.displayName, threads: resolveThreads(for: nil), isAdmin: item.isAdmin, mountPath: nil)
        case .disconnected:
            break
        }
    }

    private var rightPanel: some View {
        let chosen = chosenVolumeBrief
        let enabled = chosen != nil
        return VStack(spacing: 0) {
            Spacer(minLength: 16)
            VStack(spacing: 18) {
                VStack(spacing: 6) {
                    Text(HomeSelectionState.title(hasTarget: enabled))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .textCase(.uppercase)
                    if let chosen {
                        Text(HomeSelectionState.targetLabel(chosen: chosen))
                            .font(.title3.weight(.semibold))
                            .multilineTextAlignment(.center)
                        Text(HomeSelectionState.usedSubtitle(chosen: chosen, formatBytes: prefs.formatBytes))
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                }

                Button {
                    triggerSelectedScan(isAdmin: scanAsAdministrator)
                } label: {
                    EmptyView()
                }
                .buttonStyle(CircularScanButtonStyle(scanAsAdmin: scanAsAdministrator, isEnabled: enabled))
                .disabled(!enabled)
                .keyboardShortcut(.defaultAction)
                .accessibilityLabel("Scan")

                Toggle("Scan as Administrator", isOn: $scanAsAdministrator)
                    .toggleStyle(.checkbox)
                    .disabled(!enabled)
            }
            .padding(.horizontal, 16)
            Spacer(minLength: 16)
            Text("100% Local · Metadata Only")
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.bottom, 16)
        }
        .frame(minWidth: 290, idealWidth: 340, maxWidth: 380)
        .background(Color(nsColor: .controlBackgroundColor).opacity(0.55))
    }

    @ViewBuilder
    private func volumeSection(_ group: VolumeGroup) -> some View {
        let items = volumeMonitor.volumes.filter { $0.group == group }
        if !items.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                Text(group.rawValue)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                ForEach(items) { vol in
                    volumeCard(vol)
                }
            }
        }
    }

    private func volumeCard(_ vol: DiskVolume) -> some View {
        let isSelected = tabManager.selectedVolumeID == vol.id
        return HStack(spacing: 12) {
            Image(nsImage: vol.icon)
                .resizable()
                .frame(width: 34, height: 34)

            VStack(alignment: .leading, spacing: 5) {
                HStack {
                    Text(vol.name)
                        .font(.body.weight(.semibold))
                    Text(vol.mediaKind.shortBadge)
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(Capsule().fill(.quaternary))
                    Spacer()
                    Text("\(vol.filesystem) · \(vol.mediaKind.rawValue)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    if vol.isReadOnly {
                        Text("Read-Only")
                            .font(.caption2.weight(.medium))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 1)
                            .background(Capsule().fill(Color.orange.opacity(0.2)))
                            .foregroundStyle(.orange)
                    }
                }

                GeometryReader { geo in
                    let total = max(1.0, Double(vol.totalBytes))
                    let usedW = geo.size.width * min(1.0, Double(vol.usedBytes) / total)
                    let purgeW = geo.size.width * min(1.0 - Double(vol.usedBytes) / total, Double(vol.purgeableBytes) / total)
                    ZStack(alignment: .leading) {
                        Capsule().fill(.quaternary)
                        HStack(spacing: 0) {
                            Rectangle().fill(LinearGradient(colors: [.cyan, .blue], startPoint: .leading, endPoint: .trailing)).frame(width: usedW)
                            if purgeW > 1 {
                                Rectangle().fill(Color.orange.opacity(0.65)).frame(width: purgeW)
                            }
                        }
                        .clipShape(Capsule())
                    }
                }
                .frame(height: 8)
                .accessibilityLabel("Capacity bar for \(vol.name)")
                .accessibilityValue("\(prefs.formatBytes(vol.usedBytes)) used of \(prefs.formatBytes(vol.totalBytes))")

                HStack(spacing: 8) {
                    HStack(spacing: 6) {
                        Text("Used \(prefs.formatBytes(vol.usedBytes))")
                        if vol.purgeableBytes > 0 {
                            Text("· Purgeable \(prefs.formatBytes(vol.purgeableBytes))")
                        }
                        Text("· Free \(prefs.formatBytes(vol.freeBytes))")
                    }
                    .lineLimit(1)
                    Spacer(minLength: 8)
                    Text("\(prefs.formatBytes(vol.totalBytes)) total")
                        .font(.caption.monospacedDigit())
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 10)
                .fill(isSelected ? Color.accentColor.opacity(0.14) : Color(nsColor: .controlBackgroundColor))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(isSelected ? Color.accentColor : Color.secondary.opacity(0.18), lineWidth: isSelected ? 2 : 1)
        )
        .contentShape(Rectangle())
        .onTapGesture { tabManager.selectedVolumeID = vol.id }
        .simultaneousGesture(TapGesture(count: 2).onEnded {
            tabManager.selectedVolumeID = vol.id
            scanSingle(vol)
        })
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }

    private func resolveThreads(for volume: DiskVolume?) -> UInt8 {
        if prefs.workerThreadOverride > 0 {
            return UInt8(min(16, prefs.workerThreadOverride))
        }
        return volume?.mediaKind.recommendedThreads ?? 0
    }

    private var chosenVolumeBrief: HomeSelectionState.VolumeBrief? {
        HomeSelectionState.chosenVolume(
            volumes: volumeMonitor.volumes.map {
                HomeSelectionState.VolumeBrief(id: $0.id, name: $0.name, usedBytes: $0.usedBytes)
            },
            selectedID: tabManager.selectedVolumeID
        )
    }

    private func syncSelectedVolume() {
        let briefs = volumeMonitor.volumes.map {
            HomeSelectionState.VolumeBrief(id: $0.id, name: $0.name, usedBytes: $0.usedBytes)
        }
        tabManager.selectedVolumeID = HomeSelectionState.resolvedSelectionID(
            volumes: briefs,
            currentID: tabManager.selectedVolumeID
        )
    }

    private func scanSingle(_ vol: DiskVolume) {
        startScan(paths: [vol.mountPath], displayName: vol.name, threads: resolveThreads(for: vol), isAdmin: false, mountPath: vol.mountPath)
    }

    private func startScan(paths: [String], displayName: String, threads: UInt8, isAdmin: Bool, mountPath: String?) {
        tabManager.openScanTab(
            targets: paths,
            exclusions: prefs.excludedPaths,
            threadCount: threads,
            asAdmin: isAdmin,
            displayName: displayName,
            mountPath: mountPath
        )
    }

    /// Up/Down move selection; Return scans the selected drive.
    private var keyboardBridge: some View {
        Group {
            Button("") { moveSelection(-1) }.keyboardShortcut(.upArrow, modifiers: [])
            Button("") { moveSelection(1) }.keyboardShortcut(.downArrow, modifiers: [])
        }
        .hidden()
    }

    private func moveSelection(_ delta: Int) {
        let ids = volumeMonitor.volumes.map(\.id)
        guard !ids.isEmpty else { return }
        let cur = tabManager.selectedVolumeID.flatMap { ids.firstIndex(of: $0) } ?? (delta > 0 ? -1 : ids.count)
        tabManager.selectedVolumeID = ids[max(0, min(ids.count - 1, cur + delta))]
    }

    private func triggerSelectedScan(isAdmin: Bool) {
        guard let id = tabManager.selectedVolumeID,
              let vol = volumeMonitor.volumes.first(where: { $0.id == id }) else { return }
        startScan(paths: [vol.mountPath], displayName: vol.name, threads: resolveThreads(for: vol), isAdmin: isAdmin, mountPath: vol.mountPath)
    }

    private func openFolderPicker() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = true
        panel.showsHiddenFiles = true
        panel.treatsFilePackagesAsDirectories = true
        panel.prompt = "Scan"
        if panel.runModal() == .OK {
            let paths = panel.urls.map(\.path)
            launchFolderScan(paths)
        }
    }

    private func handleDrop(_ providers: [NSItemProvider]) -> Bool {
        var urls: [String] = []
        let group = DispatchGroup()
        for provider in providers {
            if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
                group.enter()
                provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
                    defer { group.leave() }
                    if let data = item as? Data, let url = URL(dataRepresentation: data, relativeTo: nil) {
                        urls.append(url.path)
                    } else if let url = item as? URL {
                        urls.append(url.path)
                    }
                }
            }
        }
        group.notify(queue: .main) {
            if !urls.isEmpty { launchFolderScan(urls) }
        }
        return true
    }

    private func launchFolderScan(_ paths: [String]) {
        guard !paths.isEmpty else { return }
        if !permissionManager.hasFullDiskAccess && paths.contains(where: { PermissionManager.isTCCSensitivePath($0) }) {
            tccAlertPaths = paths
            showTCCAlert = true
            return
        }
        let name = paths.count == 1 ? URL(fileURLWithPath: paths[0]).lastPathComponent : "\(paths.count) Folders"
        startScan(paths: paths, displayName: name, threads: resolveThreads(for: nil), isAdmin: false, mountPath: nil)
    }
}
