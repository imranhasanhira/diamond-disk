import SwiftUI
import AppKit
import UniformTypeIdentifiers
import CScannerCore

/// Primary analysis workspace: visualization pane, file explorer, and Trash Queue.
public struct AnalysisSplitView: View {
    @ObservedObject var tab: ScanTabSession
    @ObservedObject var session: ScanSession
    @ObservedObject var deletionManager: DeletionManager
    @ObservedObject var volumeMonitor: VolumeMonitor
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var prefs: AppPreferences
    public var onHome: () -> Void
    public var onRescanAsAdmin: () -> Void

    @State private var showSearch = false
    @State private var showHiddenSpace = false
    @State private var inspectorItem: ScanNodeItem?

    public init(
        tab: ScanTabSession,
        volumeMonitor: VolumeMonitor,
        permissionManager: PermissionManager,
        prefs: AppPreferences,
        onHome: @escaping () -> Void,
        onRescanAsAdmin: @escaping () -> Void
    ) {
        self.tab = tab
        self._session = ObservedObject(wrappedValue: tab.session)
        self._deletionManager = ObservedObject(wrappedValue: tab.deletionManager)
        self.volumeMonitor = volumeMonitor
        self.permissionManager = permissionManager
        self.prefs = prefs
        self.onHome = onHome
        self.onRescanAsAdmin = onRescanAsAdmin
    }

    private var isScanning: Bool {
        session.progress.state == .running || session.progress.state == .merging
    }

    private var vizEngine: ScannerEngineProtocol {
        session.previewEngine ?? session.engine
    }

    private var displayRootId: UInt32 {
        session.previewEngine != nil ? 1 : tab.currentRootId
    }

    private var displayScanRootId: UInt32 {
        session.previewEngine != nil ? 1 : tab.scanRootId
    }

    private var dataToken: Int {
        tab.versionToken &+ session.previewVersion
    }

    private var browserVersionToken: Int {
        session.previewEngine != nil ? session.previewVersion : tab.versionToken
    }

    private var browserNodeRefresh: NodeRefreshEvent? {
        session.previewEngine == nil ? tab.lastNodeRefresh : nil
    }

    public var body: some View {
        VStack(spacing: 0) {
            toolbar
            Divider()

            if tab.liveOverflowWarning {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                    Text("High filesystem activity — click Rescan to resync")
                        .font(.callout)
                    Spacer()
                    Button("Rescan") {
                        tab.liveOverflowWarning = false
                        tab.rescan(nodeId: tab.currentRootId)
                    }
                    .controlSize(.small)
                    Button {
                        tab.liveOverflowWarning = false
                    } label: {
                        Image(systemName: "xmark")
                            .font(.caption2)
                    }
                    .buttonStyle(.plain)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 6)
                .background(Color.orange.opacity(0.14))
            }

            if tab.isVolumeEjected {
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

            Group {
                switch prefs.analysisViewMode {
                case .split:
                    HSplitView {
                        leftPane.frame(minWidth: 280)
                        rightPane.frame(minWidth: 280)
                    }
                case .left:
                    leftPane
                case .right:
                    rightPane
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            if tab.isRescanning {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("Rescanning \(tab.rescanPath)… \(tab.rescanFiles.formatted()) files · \(prefs.formatBytes(tab.rescanBytes))")
                        .font(.caption.monospacedDigit())
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 12)
                .frame(height: 22)
                .background(.bar)
            }

            TrashQueueDrawerView(
                deletionManager: deletionManager,
                formatBytes: prefs.formatBytes,
                onExecuteTrash: { tab.executeDeletion(moveToTrash: true, formatBytes: prefs.formatBytes) },
                onExecutePermanent: { tab.executeDeletion(moveToTrash: false, formatBytes: prefs.formatBytes) },
                onDropNode: { tab.markForTrash(nodeId: $0) }
            )
        }
        .onAppear {
            tab.showHidden = prefs.showHiddenByDefault
            tab.isVolumeReadOnlyProvider = {
                volumeMonitor.volumes.first(where: { $0.mountPath == session.scannedMountPath })?.isReadOnly ?? false
            }
            tab.resolveRootIfNeeded()
            DockTileHelper.update(progress: nil, isAdmin: session.isAdminScan)
        }
        .onReceive(volumeMonitor.volumeDidDisappear) { mountPath in
            if let scanned = session.scannedMountPath, mountPath == scanned {
                tab.isVolumeEjected = true
                tab.stopLive()
                tab.refreshLiveCapability()
            }
        }
        .onChange(of: session.progress.state) { state in
            if state == .done { tab.resolveRootIfNeeded() }
        }
        .sheet(isPresented: $showSearch) {
            SearchOverlayView(
                engine: session.engine,
                formatBytes: prefs.formatBytes,
                onSelectResult: { parentId, nodeId in
                    tab.navigate(to: parentId)
                    tab.selectedNodeId = nodeId
                    tab.hoveredNodeId = nodeId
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
                onMarkForTrash: {
                    tab.markForTrash(item)
                    inspectorItem = nil
                },
                onDone: { inspectorItem = nil }
            )
        }
        .alert("Deletion Summary", isPresented: Binding(
            get: { tab.deleteAlertMessage != nil },
            set: { if !$0 { tab.deleteAlertMessage = nil } }
        )) {
            Button("OK") { tab.deleteAlertMessage = nil }
        } message: {
            Text(tab.deleteAlertMessage ?? "")
        }
        .background(keyboardShortcutsBridge)
    }

    private var toolbar: some View {
        HStack(spacing: 8) {
            Button(action: tab.goBack) { Image(systemName: "chevron.left") }
                .disabled(tab.backStack.isEmpty)
                .keyboardShortcut("[", modifiers: .command)
                .help("Back (Cmd+[)")
                .accessibilityLabel("Back")

            Button(action: tab.goForward) { Image(systemName: "chevron.right") }
                .disabled(tab.forwardStack.isEmpty)
                .keyboardShortcut("]", modifiers: .command)
                .help("Forward (Cmd+])")
                .accessibilityLabel("Forward")

            if session.isAdminScan {
                Label("Administrator", systemImage: "lock.shield.fill")
                    .font(.caption.weight(.semibold))
                    .padding(.horizontal, 7)
                    .padding(.vertical, 3)
                    .background(Capsule().fill(Color.orange.opacity(0.2)))
                    .foregroundStyle(.orange)
            }

            Spacer(minLength: 8)

            Picker("", selection: $prefs.visualizationKindRaw) {
                ForEach(VisualizationKind.allCases) { kind in
                    Label(kind.rawValue, systemImage: kind.symbol).tag(kind.rawValue)
                }
            }
            .pickerStyle(.menu)
            .frame(width: 148)
            .opacity(prefs.analysisViewMode == .right ? 0.4 : 1)
            .disabled(prefs.analysisViewMode == .right)

            Picker("", selection: $prefs.analysisViewModeRaw) {
                ForEach(AnalysisViewMode.allCases) { mode in
                    Text(mode.rawValue).tag(mode.rawValue)
                }
            }
            .pickerStyle(.segmented)
            .frame(width: 168)

            Picker("", selection: $prefs.browserDisplayModeRaw) {
                ForEach(BrowserDisplayMode.allCases) { mode in
                    Text(mode.rawValue).tag(mode.rawValue)
                }
            }
            .pickerStyle(.segmented)
            .frame(width: 145)
            .opacity(prefs.analysisViewMode == .left ? 0.4 : 1)
            .disabled(prefs.analysisViewMode == .left)

            Spacer(minLength: 8)

            ProtectedFoldersBadgeButton(
                deniedCount: Int(session.progress.permissionDeniedCount),
                skippedFolders: tab.skippedProtectedFolders,
                engine: session.engine,
                onGrantFDA: { permissionManager.openFullDiskAccessSettings() },
                onScanAsAdmin: onRescanAsAdmin
            )

            Button {
                tab.showHidden.toggle()
                prefs.showHiddenByDefault = tab.showHidden
                tab.versionToken += 1
            } label: {
                Image(systemName: FileBrowserChrome.hiddenSymbol)
                    .foregroundStyle(tab.showHidden ? Color.primary : Color.secondary)
            }
            .help("Toggle Hidden Files (Cmd+Shift+.)")
            .keyboardShortcut(".", modifiers: [.command, .shift])

            Button { showSearch = true } label: {
                Image(systemName: "magnifyingglass")
            }
            .help("Search (Cmd+F)")
            .keyboardShortcut("f", modifiers: .command)
            .disabled(isScanning)

            Button { tab.toggleLive() } label: {
                Label("Live", systemImage: "dot.radiowaves.left.and.right")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(tab.isLiveActive ? Color.green : Color.primary)
            }
            .help(
                tab.liveSupported && !tab.isVolumeEjected
                    ? (tab.isLiveActive ? "Stop live monitoring" : "Enable live OS-event monitoring")
                    : (tab.liveUnsupportedReason ?? "Live monitoring unavailable for this target")
            )
            .disabled(!tab.liveSupported || tab.isVolumeEjected || isScanning)

            Button { tab.rescan(nodeId: tab.currentRootId) } label: {
                if tab.isRescanning {
                    HStack(spacing: 5) {
                        ProgressView().controlSize(.mini)
                        Text("Rescanning")
                    }
                    .font(.caption.weight(.medium))
                } else {
                    Label("Rescan", systemImage: "arrow.clockwise")
                        .font(.caption.weight(.medium))
                }
            }
            .help("Rescan Current Folder (Cmd+R)")
            .keyboardShortcut("r", modifiers: .command)
            .disabled(tab.isVolumeEjected || isScanning || tab.isRescanning)

            Menu {
                Button("Export CSV…") { exportFile(asJSON: false) }
                Button("Export JSON…") { exportFile(asJSON: true) }
            } label: {
                Image(systemName: "square.and.arrow.up")
                    .frame(width: 28, height: 24)
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("Export Scan Summary")
            .disabled(isScanning)
        }
        .padding(.horizontal, 12)
        .frame(height: 38)
    }

    private var leftPane: some View {
        VStack(spacing: 0) {
            VisualizationContainerView(
                kind: prefs.visualizationKind,
                engine: vizEngine,
                rootId: displayRootId,
                includeHidden: tab.showHidden,
                dataToken: dataToken,
                palette: prefs.sunburstPalette,
                formatBytes: prefs.formatBytes,
                canGoUp: displayRootId != displayScanRootId,
                hoveredNodeId: $tab.hoveredNodeId,
                selectedNodeId: $tab.selectedNodeId,
                callbacks: VizCallbacks(
                    onDrillDown: { tab.navigate(to: $0) },
                    onGoUp: { tab.goUp() },
                    onClickAggregate: { tab.scrollToRowIndex = $0 },
                    onClickHiddenSpace: { showHiddenSpace = true }
                ),
                actions: VizActions(
                    onMarkForTrash: { tab.markForTrash(nodeId: $0) },
                    onInspect: { id in
                        guard let sum = session.engine.getNodeSummary(nodeId: id) else { return }
                        inspectorItem = ScanNodeItem(id: id, sizeBytes: sum.allocatedBytes, parentId: sum.parentId, flags: sum.flags, name: session.engine.getNodeName(nodeId: id))
                    },
                    onRescan: { tab.rescan(nodeId: $0) },
                    onQuickLook: toggleQuickLook
                ),
                interactive: !isScanning
            )
            VisualizationSummaryBar(
                engine: isScanning ? session.engine : vizEngine,
                currentRootId: displayRootId,
                scanRootId: displayScanRootId,
                selectedNodeId: tab.selectedNodeId,
                dataToken: dataToken,
                isScanning: isScanning,
                filesScanned: session.progress.filesScanned,
                bytesScanned: session.progress.bytesScanned,
                formatBytes: prefs.formatBytes,
                onGoUp: { tab.goUp() }
            )
        }
    }

    private var rightPane: some View {
        VStack(spacing: 0) {
            RightPaneHeaderBar(
                engine: vizEngine,
                currentRootId: displayRootId,
                scanRootId: displayScanRootId,
                dataToken: dataToken,
                onNavigate: { tab.navigate(to: $0) },
                onGoUp: { tab.goUp() }
            )
            browserPane
        }
    }

    @ViewBuilder
    private var browserPane: some View {
        switch prefs.browserDisplayMode {
        case .tree:
            FileTreeOutlineView(
                engine: vizEngine,
                rootNodeId: displayRootId,
                showHidden: tab.showHidden,
                versionToken: browserVersionToken,
                nodeRefresh: browserNodeRefresh,
                sizeUnitMode: prefs.sizeUnitMode,
                truncationMode: prefs.filenameTruncationMode,
                hoveredNodeId: $tab.hoveredNodeId,
                selectedNodeId: $tab.selectedNodeId,
                onDrillDown: { tab.navigate(to: $0) },
                onClickHiddenSpace: { showHiddenSpace = true },
                onMarkForTrash: { tab.markForTrash($0) },
                onInspect: { inspectorItem = $0 },
                onRescan: { tab.rescan(nodeId: $0) },
                onQuickLook: toggleQuickLook
            )
        case .list:
            FileListTableView(
                engine: vizEngine,
                rootNodeId: displayRootId,
                parentTotalBytes: vizEngine.getNodeSummary(nodeId: displayRootId)?.allocatedBytes ?? 0,
                showHidden: tab.showHidden,
                versionToken: browserVersionToken,
                nodeRefresh: browserNodeRefresh,
                sizeUnitMode: prefs.sizeUnitMode,
                truncationMode: prefs.filenameTruncationMode,
                hoveredNodeId: $tab.hoveredNodeId,
                selectedNodeId: $tab.selectedNodeId,
                scrollToRowIndex: tab.scrollToRowIndex,
                onDrillDown: { tab.navigate(to: $0) },
                onGoUp: { tab.goUp() },
                onClickHiddenSpace: { showHiddenSpace = true },
                onMarkForTrash: { tab.markForTrash($0) },
                onInspect: { inspectorItem = $0 },
                onRescan: { tab.rescan(nodeId: $0) },
                onQuickLook: toggleQuickLook
            )
        case .icon:
            FileIconGridView(
                engine: vizEngine,
                rootNodeId: displayRootId,
                showHidden: tab.showHidden,
                versionToken: dataToken,
                sizeUnitMode: prefs.sizeUnitMode,
                truncationMode: prefs.filenameTruncationMode,
                hoveredNodeId: $tab.hoveredNodeId,
                selectedNodeId: $tab.selectedNodeId,
                onDrillDown: { tab.navigate(to: $0) },
                onClickHiddenSpace: { showHiddenSpace = true },
                onMarkForTrash: { tab.markForTrash($0) },
                onInspect: { inspectorItem = $0 },
                onRescan: { tab.rescan(nodeId: $0) },
                onQuickLook: toggleQuickLook
            )
        }
    }

    private var keyboardShortcutsBridge: some View {
        Group {
            Button("") { toggleQuickLook() }
                .keyboardShortcut(.space, modifiers: [])
            Button("") {
                if let id = tab.selectedNodeId, let sum = session.engine.getNodeSummary(nodeId: id) {
                    inspectorItem = ScanNodeItem(id: id, sizeBytes: sum.allocatedBytes, parentId: sum.parentId, flags: sum.flags, name: session.engine.getNodeName(nodeId: id))
                }
            }
            .keyboardShortcut("i", modifiers: .command)
            Button("") { tab.goUp() }
                .keyboardShortcut(.upArrow, modifiers: .command)
            Button("") { tab.goUp() }
                .keyboardShortcut(.delete, modifiers: [])
        }
        .hidden()
    }

    private func toggleQuickLook() {
        guard !tab.isVolumeEjected, !isScanning, let id = tab.selectedNodeId else { return }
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
                try ExportService.exportJSON(engine: session.engine, rootId: tab.currentRootId, includeHidden: tab.showHidden, to: url)
            } else {
                try ExportService.exportCSV(engine: session.engine, rootId: tab.currentRootId, includeHidden: tab.showHidden, to: url)
            }
        } catch {
            tab.deleteAlertMessage = "Export failed: \(error.localizedDescription)"
        }
    }
}
