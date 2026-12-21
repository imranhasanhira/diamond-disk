import SwiftUI
import AppKit
import UniformTypeIdentifiers
import CScannerCore

/// Screen 4: Primary Analysis View combining 120Hz Sunburst + Tree/List/Icon Browser + Breadcrumbs + Collector.
public struct AnalysisSplitView: View {
    public let session: ScanSession
    @ObservedObject var volumeMonitor: VolumeMonitor
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var prefs: AppPreferences
    public var onBackToDrives: () -> Void
    public var onRescanAsAdmin: () -> Void

    @StateObject private var deletionManager = DeletionManager()

    @State private var currentRootId: UInt32 = 1
    @State private var backStack: [UInt32] = []
    @State private var forwardStack: [UInt32] = []
    @State private var hoveredNodeId: UInt32?
    @State private var selectedNodeId: UInt32?
    @State private var showHidden: Bool = true
    @State private var versionToken: Int = 0
    @State private var scrollToRowIndex: Int?
    @State private var isVolumeEjected: Bool = false

    @State private var showSearch = false
    @State private var showHiddenSpace = false
    @State private var inspectorItem: ScanNodeItem?
    @State private var deleteAlertMessage: String?

    public init(
        session: ScanSession,
        volumeMonitor: VolumeMonitor,
        permissionManager: PermissionManager,
        prefs: AppPreferences,
        onBackToDrives: @escaping () -> Void,
        onRescanAsAdmin: @escaping () -> Void
    ) {
        self.session = session
        self.volumeMonitor = volumeMonitor
        self.permissionManager = permissionManager
        self.prefs = prefs
        self.onBackToDrives = onBackToDrives
        self.onRescanAsAdmin = onRescanAsAdmin
    }

    private var currentLayout: SunburstLayout {
        _ = versionToken
        return SunburstLayout(engine: session.engine, rootId: currentRootId, includeHidden: showHidden)
    }

    private var breadcrumbs: [(id: UInt32, name: String)] {
        var trail: [(UInt32, String)] = []
        var cur: UInt32 = currentRootId
        var guardCount = 0
        while cur != 0 && cur != .max && guardCount < 64 {
            let nm = session.engine.getNodeName(nodeId: cur)
            let display = nm.isEmpty ? "/" : URL(fileURLWithPath: nm).lastPathComponent
            trail.append((cur, display.isEmpty ? nm : display))
            cur = session.engine.getNodeSummary(nodeId: cur)?.parentId ?? .max
            guardCount += 1
        }
        return trail.reversed()
    }

    public var body: some View {
        VStack(spacing: 0) {
            // Top Navigation Toolbar
            HStack(spacing: 10) {
                Button(action: onBackToDrives) {
                    Image(systemName: "externaldrive")
                }
                .help("Back to Drives")

                Button(action: goBack) { Image(systemName: "chevron.left") }
                    .disabled(backStack.isEmpty)
                    .keyboardShortcut("[", modifiers: .command)

                Button(action: goForward) { Image(systemName: "chevron.right") }
                    .disabled(forwardStack.isEmpty)
                    .keyboardShortcut("]", modifiers: .command)

                // Clickable Breadcrumb Bar
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        ForEach(Array(breadcrumbs.enumerated()), id: \.offset) { idx, crumb in
                            if idx > 0 {
                                Image(systemName: "chevron.right").font(.caption2).foregroundStyle(.secondary)
                            }
                            Button(crumb.name) {
                                navigate(to: crumb.id)
                            }
                            .buttonStyle(.plain)
                            .font(.callout.weight(idx == breadcrumbs.count - 1 ? .semibold : .regular))
                        }
                    }
                }

                if session.isAdminScan {
                    Label("Admin", systemImage: "lock.shield.fill")
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(Capsule().fill(Color.orange.opacity(0.2)))
                        .foregroundStyle(.orange)
                }

                Spacer()

                Picker("", selection: $prefs.analysisViewModeRaw) {
                    ForEach(AnalysisViewMode.allCases) { mode in
                        Text(mode.rawValue).tag(mode.rawValue)
                    }
                }
                .pickerStyle(.segmented)
                .frame(width: 150)

                Picker("", selection: $prefs.browserDisplayModeRaw) {
                    ForEach(BrowserDisplayMode.allCases) { mode in
                        Text(mode.rawValue).tag(mode.rawValue)
                    }
                }
                .pickerStyle(.segmented)
                .frame(width: 145)
                .disabled(prefs.analysisViewMode == .ring)

                Button {
                    showHidden.toggle()
                    prefs.showHiddenByDefault = showHidden
                    versionToken += 1
                } label: {
                    Image(systemName: showHidden ? "eye.fill" : "eye.slash")
                }
                .help("Toggle Hidden Files (Cmd+Shift+.)")
                .keyboardShortcut(".", modifiers: [.command, .shift])

                Button {
                    showSearch = true
                } label: {
                    Image(systemName: "magnifyingglass")
                }
                .help("Search (Cmd+F)")
                .keyboardShortcut("f", modifiers: .command)

                Button {
                    rescan(nodeId: currentRootId)
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .help("Rescan Current Folder (Cmd+R)")
                .keyboardShortcut("r", modifiers: .command)
                .disabled(isVolumeEjected)

                Menu {
                    Button("Export CSV…") { exportFile(asJSON: false) }
                    Button("Export JSON…") { exportFile(asJSON: true) }
                } label: {
                    Image(systemName: "square.and.arrow.up")
                }
                .help("Export Scan Summary")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)

            Divider()

            // Conditional Ejected Volume Banner
            if isVolumeEjected {
                HStack(spacing: 8) {
                    Image(systemName: "eject.fill").foregroundStyle(.red)
                    Text("Volume Ejected — Read-Only Snapshot (Delete, Rescan & QuickLook disabled)")
                        .font(.callout)
                    Spacer()
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 7)
                .background(Color.red.opacity(0.14))
            }

            // Conditional Permission Denied Banner
            if session.progress.permissionDeniedCount > 0 {
                PermissionBannerView(
                    deniedCount: Int(session.progress.permissionDeniedCount),
                    engine: session.engine,
                    onGrantFDA: { permissionManager.openFullDiskAccessSettings() },
                    onRescanAdmin: onRescanAsAdmin
                )
            }

            // Main Split / Ring / List Content
            let layout = currentLayout
            Group {
                switch prefs.analysisViewMode {
                case .split:
                    HSplitView {
                        sunburstPane(layout: layout)
                            .frame(minWidth: 280)
                        browserPane(layout: layout)
                            .frame(minWidth: 280)
                    }
                case .ring:
                    sunburstPane(layout: layout)
                case .list:
                    browserPane(layout: layout)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            // Deletion Collector Drawer
            if !deletionManager.stagedItems.isEmpty {
                CollectorDrawerView(
                    deletionManager: deletionManager,
                    formatBytes: prefs.formatBytes,
                    onExecuteTrash: { executeDeletion(moveToTrash: true) },
                    onExecutePermanent: { executeDeletion(moveToTrash: false) }
                )
            }
        }
        .onAppear {
            showHidden = prefs.showHiddenByDefault
            if session.engine.getChildCount(parentId: 0, includeHidden: true) == 1 {
                let firstRoot = session.engine.getChildren(parentId: 0, offset: 0, limit: 1, includeHidden: true).first
                if let rid = firstRoot?.id { currentRootId = rid }
            } else {
                currentRootId = 0
            }
            DockTileHelper.update(progress: nil, isAdmin: session.isAdminScan)
        }
        .onReceive(volumeMonitor.volumeDidDisappear) { mountPath in
            if let scanned = session.scannedMountPath, mountPath == scanned {
                isVolumeEjected = true
            }
        }
        .sheet(isPresented: $showSearch) {
            SearchOverlayView(
                engine: session.engine,
                formatBytes: prefs.formatBytes,
                onSelectResult: { parentId, nodeId in
                    navigate(to: parentId)
                    selectedNodeId = nodeId
                    hoveredNodeId = nodeId
                },
                onDismiss: { showSearch = false }
            )
        }
        .sheet(isPresented: $showHiddenSpace) {
            let rootUsed = session.progress.totalVolumeUsedBytes
            let scanned = session.engine.getNodeSummary(nodeId: 0)?.allocatedBytes ?? session.progress.bytesScanned
            HiddenSpaceSheet(
                volumeName: session.targetDisplayName,
                mountPath: session.scannedMountPath ?? "/",
                totalUsedBytes: rootUsed,
                scannedBytes: scanned,
                purgeableBytes: volumeMonitor.volumes.first(where: { $0.mountPath == (session.scannedMountPath ?? "/") })?.purgeableBytes ?? 0,
                deniedCount: Int(session.progress.permissionDeniedCount),
                formatBytes: prefs.formatBytes,
                onGrantFDA: { permissionManager.openFullDiskAccessSettings() },
                onScanAdmin: onRescanAsAdmin,
                onDone: { showHiddenSpace = false }
            )
        }
        .popover(item: $inspectorItem) { item in
            FileInspectorPopover(
                item: item,
                fullPath: session.engine.getFullPath(nodeId: item.id),
                summary: session.engine.getNodeSummary(nodeId: item.id),
                formatBytes: prefs.formatBytes,
                onAddToCollector: {
                    addToCollector(item)
                    inspectorItem = nil
                },
                onDone: { inspectorItem = nil }
            )
        }
        .alert("Deletion Summary", isPresented: Binding(
            get: { deleteAlertMessage != nil },
            set: { if !$0 { deleteAlertMessage = nil } }
        )) {
            Button("OK") { deleteAlertMessage = nil }
        } message: {
            Text(deleteAlertMessage ?? "")
        }
        .background(keyboardShortcutsBridge)
    }

    private var keyboardShortcutsBridge: some View {
        Group {
            Button("") { toggleQuickLook() }
                .keyboardShortcut(.space, modifiers: [])
            Button("") {
                if let id = selectedNodeId, let sum = session.engine.getNodeSummary(nodeId: id) {
                    inspectorItem = ScanNodeItem(id: id, sizeBytes: sum.allocatedBytes, parentId: sum.parentId, flags: sum.flags, name: session.engine.getNodeName(nodeId: id))
                }
            }
            .keyboardShortcut("i", modifiers: .command)
            Button("") {
                if let id = selectedNodeId, let sum = session.engine.getNodeSummary(nodeId: id) {
                    addToCollector(ScanNodeItem(id: id, sizeBytes: sum.allocatedBytes, parentId: sum.parentId, flags: sum.flags, name: session.engine.getNodeName(nodeId: id)))
                }
            }
            .keyboardShortcut(.delete, modifiers: .command)
        }
        .hidden()
    }

    private func sunburstPane(layout: SunburstLayout) -> some View {
        SunburstCanvasView(
            layout: layout,
            palette: prefs.sunburstPalette,
            formatBytes: prefs.formatBytes,
            hoveredNodeId: $hoveredNodeId,
            selectedNodeId: $selectedNodeId,
            canGoUp: currentRootId != 0 && (session.engine.getNodeSummary(nodeId: currentRootId)?.parentId ?? .max) != .max,
            onDrillDown: { navigate(to: $0) },
            onGoUp: { goUp() },
            onClickAggregate: { row in scrollToRowIndex = row },
            onClickHiddenSpace: { showHiddenSpace = true }
        )
    }

    @ViewBuilder
    private func browserPane(layout: SunburstLayout) -> some View {
        switch prefs.browserDisplayMode {
        case .tree:
            FileTreeOutlineView(
                engine: session.engine,
                rootNodeId: currentRootId,
                showHidden: showHidden,
                versionToken: versionToken,
                sizeUnitMode: prefs.sizeUnitMode,
                hoveredNodeId: $hoveredNodeId,
                selectedNodeId: $selectedNodeId,
                onDrillDown: { navigate(to: $0) },
                onClickHiddenSpace: { showHiddenSpace = true },
                onAddToCollector: { addToCollector($0) },
                onInspect: { inspectorItem = $0 },
                onRescan: { rescan(nodeId: $0) },
                onQuickLook: { toggleQuickLook() }
            )
        case .list:
            listPane(layout: layout)
        case .icon:
            FileIconGridView(
                engine: session.engine,
                rootNodeId: currentRootId,
                showHidden: showHidden,
                versionToken: versionToken,
                sizeUnitMode: prefs.sizeUnitMode,
                hoveredNodeId: $hoveredNodeId,
                selectedNodeId: $selectedNodeId,
                onDrillDown: { navigate(to: $0) },
                onClickHiddenSpace: { showHiddenSpace = true },
                onAddToCollector: { addToCollector($0) },
                onInspect: { inspectorItem = $0 },
                onRescan: { rescan(nodeId: $0) },
                onQuickLook: { toggleQuickLook() }
            )
        }
    }

    private func listPane(layout: SunburstLayout) -> some View {
        FileListTableView(
            engine: session.engine,
            rootNodeId: currentRootId,
            parentTotalBytes: layout.rootSizeBytes,
            showHidden: showHidden,
            versionToken: versionToken,
            sizeUnitMode: prefs.sizeUnitMode,
            hoveredNodeId: $hoveredNodeId,
            selectedNodeId: $selectedNodeId,
            scrollToRowIndex: scrollToRowIndex,
            onDrillDown: { navigate(to: $0) },
            onGoUp: { goUp() },
            onClickHiddenSpace: { showHiddenSpace = true },
            onAddToCollector: { addToCollector($0) },
            onInspect: { inspectorItem = $0 },
            onRescan: { rescan(nodeId: $0) },
            onQuickLook: { toggleQuickLook() }
        )
    }

    private func navigate(to nodeId: UInt32) {
        guard nodeId != currentRootId else { return }
        backStack.append(currentRootId)
        forwardStack.removeAll()
        currentRootId = nodeId
        scrollToRowIndex = nil
        versionToken += 1
    }

    private func goBack() {
        guard let prev = backStack.popLast() else { return }
        forwardStack.append(currentRootId)
        currentRootId = prev
        versionToken += 1
    }

    private func goForward() {
        guard let next = forwardStack.popLast() else { return }
        backStack.append(currentRootId)
        currentRootId = next
        versionToken += 1
    }

    private func goUp() {
        if let parent = session.engine.getNodeSummary(nodeId: currentRootId)?.parentId, parent != .max {
            navigate(to: parent)
        }
    }

    private func rescan(nodeId: UInt32) {
        guard !isVolumeEjected else { return }
        let eng = session.engine
        Task.detached(priority: .userInitiated) {
            _ = eng.rescanNode(nodeId: nodeId)
            await MainActor.run {
                versionToken += 1
            }
        }
    }

    private func addToCollector(_ item: ScanNodeItem) {
        let path = session.engine.getFullPath(nodeId: item.id)
        let isRO = volumeMonitor.volumes.first(where: { $0.mountPath == session.scannedMountPath })?.isReadOnly ?? false
        let verdict = deletionManager.stage(
            nodeId: item.id,
            name: item.name,
            fullPath: path,
            sizeBytes: item.sizeBytes,
            flags: item.flags,
            isVolumeReadOnly: isRO,
            isVolumeEjected: isVolumeEjected
        )
        if case .hardBlocked(let reason) = verdict {
            deleteAlertMessage = "Cannot add \"\(item.name)\" to collector: \(reason)"
        }
    }

    private func executeDeletion(moveToTrash: Bool) {
        deletionManager.execute(moveToTrash: moveToTrash, engine: session.engine) { report in
            versionToken += 1
            if !report.failed.isEmpty {
                let first = report.failed[0]
                deleteAlertMessage = "Deleted \(report.deletedNodeIds.count) item(s) (\(prefs.formatBytes(report.reclaimedBytes))). Failed to delete \(report.failed.count) item(s), e.g. \(first.path): \(first.error)"
            }
        }
    }

    private func toggleQuickLook() {
        guard !isVolumeEjected, let id = selectedNodeId else { return }
        guard let sum = session.engine.getNodeSummary(nodeId: id), (sum.flags & UInt16(DD_FLAG_VIRTUAL)) == 0 else { return }
        let path = session.engine.getFullPath(nodeId: id)
        guard !path.isEmpty else { return }
        QuickLookController.shared.toggle(url: URL(fileURLWithPath: path))
    }

    private func exportFile(asJSON: Bool) {
        let panel = NSSavePanel()
        panel.allowedContentTypes = asJSON ? [.json] : [.commaSeparatedText]
        panel.nameFieldStringValue = asJSON ? "DiamondDisk-Report.json" : "DiamondDisk-Report.csv"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            if asJSON {
                try ExportService.exportJSON(engine: session.engine, rootId: currentRootId, includeHidden: showHidden, to: url)
            } else {
                try ExportService.exportCSV(engine: session.engine, rootId: currentRootId, includeHidden: showHidden, to: url)
            }
        } catch {
            deleteAlertMessage = "Export failed: \(error.localizedDescription)"
        }
    }
}
