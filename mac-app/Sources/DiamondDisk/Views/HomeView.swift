import SwiftUI
import AppKit
import UniformTypeIdentifiers

/// Screen 1: Home Screen (Drive & Folder Selector with multi-selection and dropzone).
public struct HomeView: View {
    @ObservedObject var volumeMonitor: VolumeMonitor
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var prefs: AppPreferences
    public var onStartScan: (_ paths: [String], _ displayName: String, _ threads: UInt8, _ isAdmin: Bool, _ mountPath: String?) -> Void
    public var onShowOnboarding: () -> Void

    @State private var selectedVolumeIds: Set<String> = ["/"]
    @State private var isDropTargeted = false
    @State private var tccAlertPaths: [String] = []
    @State private var showTCCAlert = false

    public init(
        volumeMonitor: VolumeMonitor,
        permissionManager: PermissionManager,
        prefs: AppPreferences,
        onStartScan: @escaping ([String], String, UInt8, Bool, String?) -> Void,
        onShowOnboarding: @escaping () -> Void
    ) {
        self.volumeMonitor = volumeMonitor
        self.permissionManager = permissionManager
        self.prefs = prefs
        self.onStartScan = onStartScan
        self.onShowOnboarding = onShowOnboarding
    }

    public var body: some View {
        VStack(spacing: 0) {
            // Header
            HStack(spacing: 10) {
                DiamondDiskBrandMark(size: 24)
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
                        Circle()
                            .fill(permissionManager.hasFullDiskAccess ? Color.green : Color.orange)
                            .frame(width: 8, height: 8)
                        Text(permissionManager.hasFullDiskAccess ? "Full Disk Access" : "Limited Access")
                            .font(.caption.weight(.medium))
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(Capsule().fill(.quaternary))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(permissionManager.hasFullDiskAccess ? "Full Disk Access enabled" : "Grant Full Disk Access")

                Button {
                    openFolderPicker()
                } label: {
                    Image(systemName: "plus")
                }
                .help("Choose Folder(s) to Scan")
                .accessibilityLabel("Choose Folder")
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 12)

            Divider()

            // Volume Groups + Dropzone
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    volumeSection(.internalDisk)
                    volumeSection(.externalRemovable)
                    volumeSection(.network)

                    // Interactive Dropzone
                    VStack(spacing: 10) {
                        Image(systemName: "folder.badge.plus")
                            .font(.system(size: 26))
                            .foregroundStyle(isDropTargeted ? Color.accentColor : .secondary)
                        Text("Drop folders or .photoslibrary bundles here to scan")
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

            Divider()

            // Bottom Action Bar
            HStack {
                Label("100% Local · Metadata Only", systemImage: "lock.fill")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Spacer()
                Button("Scan as Administrator") {
                    triggerSelectedScan(isAdmin: true)
                }
                .disabled(selectedVolumeIds.isEmpty)

                Button("Scan Selected") {
                    triggerSelectedScan(isAdmin: false)
                }
                .buttonStyle(.borderedProminent)
                .disabled(selectedVolumeIds.isEmpty)
                .keyboardShortcut(.defaultAction)
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 12)
        }
        .frame(minWidth: 680, minHeight: 480)
        .alert("Full Disk Access Recommended", isPresented: $showTCCAlert) {
            Button("Open Settings") { permissionManager.openFullDiskAccessSettings() }
            Button("Scan Anyway") {
                let name = tccAlertPaths.count == 1 ? URL(fileURLWithPath: tccAlertPaths[0]).lastPathComponent : "\(tccAlertPaths.count) Folders"
                onStartScan(tccAlertPaths, name, resolveThreads(for: nil), false, nil)
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("The selected library/folder is protected by macOS privacy permissions and may appear empty without Full Disk Access.")
        }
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
        let isSelected = selectedVolumeIds.contains(vol.id)
        return HStack(spacing: 12) {
            Toggle("", isOn: Binding(
                get: { isSelected },
                set: { checked in
                    if checked { selectedVolumeIds.insert(vol.id) }
                    else { selectedVolumeIds.remove(vol.id) }
                }
            ))
            .toggleStyle(.checkbox)
            .labelsHidden()
            .accessibilityLabel("Select \(vol.name)")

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

                // Segmented Capacity Bar (Used / Purgeable / Free)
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

                HStack(spacing: 10) {
                    Text("Used \(prefs.formatBytes(vol.usedBytes))")
                    if vol.purgeableBytes > 0 {
                        Text("· Purgeable \(prefs.formatBytes(vol.purgeableBytes))")
                    }
                    Text("· Free \(prefs.formatBytes(vol.freeBytes))")
                    Spacer()
                    Text("\(prefs.formatBytes(vol.usedBytes)) / \(prefs.formatBytes(vol.totalBytes))")
                        .font(.caption.monospacedDigit())
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 10)
                .fill(isSelected ? Color.accentColor.opacity(0.08) : Color(nsColor: .controlBackgroundColor))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(isSelected ? Color.accentColor.opacity(0.6) : Color.secondary.opacity(0.18), lineWidth: 1)
        )
        .contentShape(Rectangle())
        .onTapGesture {
            if isSelected { selectedVolumeIds.remove(vol.id) }
            else { selectedVolumeIds.insert(vol.id) }
        }
    }

    private func resolveThreads(for volume: DiskVolume?) -> UInt8 {
        if prefs.workerThreadOverride > 0 {
            return UInt8(min(16, prefs.workerThreadOverride))
        }
        return volume?.mediaKind.recommendedThreads ?? 0
    }

    private func triggerSelectedScan(isAdmin: Bool) {
        let chosen = volumeMonitor.volumes.filter { selectedVolumeIds.contains($0.id) }
        guard !chosen.isEmpty else { return }
        let paths = chosen.map(\.mountPath)
        let label = chosen.count == 1 ? chosen[0].name : "\(chosen.count) Disks"
        let threads = resolveThreads(for: chosen.first)
        let singleMount = chosen.count == 1 ? chosen[0].mountPath : nil
        onStartScan(paths, label, threads, isAdmin, singleMount)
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
        onStartScan(paths, name, resolveThreads(for: nil), false, nil)
    }
}
