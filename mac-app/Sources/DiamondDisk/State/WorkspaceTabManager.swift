import Foundation
import Combine
import SwiftUI
import DiamondDiskShared
import CScannerCore

/// A scan tab: owns its `ScanSession` (and therefore its Rust `ScanHandle`), all navigation /
/// selection state, and its Trash Queue. Closing the tab tears everything down deterministically.
@MainActor
public final class ScanTabSession: ObservableObject, Identifiable {
    public let id = UUID().uuidString
    public let session: ScanSession
    public let deletionManager = DeletionManager()
    public let targets: [String]
    public let threadCount: UInt8

    /// Protected folders skipped via "Scan with Limited Access" (shown in the ⚠ popover).
    public let skippedProtectedFolders: [String]

    @Published public var currentRootId: UInt32 = 1
    @Published public var scanRootId: UInt32 = 1
    @Published public var backStack: [UInt32] = []
    @Published public var forwardStack: [UInt32] = []
    @Published public var hoveredNodeId: UInt32?
    @Published public var selectedNodeId: UInt32?
    @Published public var showHidden: Bool = true
    @Published public var versionToken: Int = 0
    @Published public private(set) var lastNodeRefresh: NodeRefreshEvent?
    private var refreshSeq: Int = 0
    @Published public var scrollToRowIndex: Int?
    @Published public var isVolumeEjected: Bool = false
    @Published public var hasResolvedRoot: Bool = false
    @Published public var deleteAlertMessage: String?
    @Published public private(set) var isRescanning = false
    @Published public private(set) var rescanPath = ""
    @Published public private(set) var rescanFiles: UInt64 = 0
    @Published public private(set) var rescanBytes: UInt64 = 0
    @Published public private(set) var liveSupported: Bool = false
    @Published public private(set) var liveUnsupportedReason: String? = "Live monitoring unavailable"
    @Published public private(set) var isLiveActive: Bool = false
    @Published public var liveOverflowWarning: Bool = false
    private var lastLiveGeneration: UInt64 = 0
    private var livePoll: Task<Void, Never>?
    private var rescanPoll: Task<Void, Never>?

    public var isVolumeReadOnlyProvider: () -> Bool = { false }

    public init(
        session: ScanSession,
        targets: [String] = [],
        threadCount: UInt8 = 0,
        skippedProtectedFolders: [String] = []
    ) {
        self.session = session
        self.targets = targets
        self.threadCount = threadCount
        self.skippedProtectedFolders = skippedProtectedFolders
    }

    public var title: String { session.targetDisplayName }
    public var engine: ScannerEngineProtocol { session.engine }
    public var isAdmin: Bool { session.isAdminScan }

    public var isActiveTab: Bool {
        get { session.isActiveTab }
        set { session.isActiveTab = newValue }
    }

    /// Resolves the scan root once the tree is merged (single root child, else virtual root 0).
    public func resolveRootIfNeeded() {
        guard !hasResolvedRoot, session.progress.state == .done else { return }
        if engine.getChildCount(parentId: 0, includeHidden: true) == 1,
           let first = engine.getChildren(parentId: 0, offset: 0, limit: 1, includeHidden: true).first {
            scanRootId = first.id
            currentRootId = first.id
        } else {
            scanRootId = 0
            currentRootId = 0
        }
        hasResolvedRoot = true
        refreshLiveCapability()
        versionToken += 1
    }

    public func refreshLiveCapability() {
        guard !isVolumeEjected else {
            liveSupported = false
            liveUnsupportedReason = "Volume ejected"
            stopLive()
            return
        }
        let cap = engine.liveCapability()
        liveSupported = cap.supported
        liveUnsupportedReason = cap.reason
        if !cap.supported && isLiveActive {
            stopLive()
        }
    }

    public func toggleLive() {
        if isLiveActive {
            stopLive()
        } else {
            startLive()
        }
    }

    public func startLive() {
        guard !isVolumeEjected, liveSupported, !isLiveActive else { return }
        liveOverflowWarning = false
        guard engine.startLiveWatch() else {
            refreshLiveCapability()
            return
        }
        isLiveActive = true
        lastLiveGeneration = engine.pollLiveStatus().generation
        let eng = engine
        livePoll?.cancel()
        livePoll = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 250_000_000)
                guard let self, self.isLiveActive else { return }
                let snap = eng.pollLiveStatus()
                if snap.overflow && !self.liveOverflowWarning {
                    self.liveOverflowWarning = true
                }
                if snap.generation != self.lastLiveGeneration {
                    self.lastLiveGeneration = snap.generation
                    self.versionToken += 1
                }
            }
        }
    }

    public func stopLive() {
        livePoll?.cancel()
        livePoll = nil
        if isLiveActive {
            engine.stopLiveWatch()
            isLiveActive = false
        }
    }

    public func teardown() {
        stopLive()
        rescanPoll?.cancel()
        rescanPoll = nil
        isRescanning = false
        session.teardown()
        deletionManager.clear()
        backStack.removeAll()
        forwardStack.removeAll()
        hoveredNodeId = nil
        selectedNodeId = nil
    }

    // MARK: Navigation

    public func navigate(to nodeId: UInt32) {
        guard nodeId != currentRootId else { return }
        backStack.append(currentRootId)
        forwardStack.removeAll()
        currentRootId = nodeId
        scrollToRowIndex = nil
        versionToken += 1
    }

    public func goBack() {
        guard let prev = backStack.popLast() else { return }
        forwardStack.append(currentRootId)
        currentRootId = prev
        versionToken += 1
    }

    public func goForward() {
        guard let next = forwardStack.popLast() else { return }
        backStack.append(currentRootId)
        currentRootId = next
        versionToken += 1
    }

    public var canGoUp: Bool {
        guard currentRootId != scanRootId, currentRootId != 0 else { return false }
        let parent = engine.getNodeSummary(nodeId: currentRootId)?.parentId ?? .max
        return parent != .max
    }

    public func goUp() {
        guard canGoUp, let parent = engine.getNodeSummary(nodeId: currentRootId)?.parentId, parent != .max else { return }
        navigate(to: parent)
    }

    private func emitNodeRefresh(kind: NodeRefreshEvent.Kind, nodeIds: [UInt32], affectedParentIds: Set<UInt32>) {
        versionToken += 1
        refreshSeq += 1
        lastNodeRefresh = NodeRefreshEvent(
            seq: refreshSeq,
            versionTokenAtEmit: versionToken,
            kind: kind,
            nodeIds: nodeIds,
            affectedParentIds: affectedParentIds
        )
    }

    public func rescan(nodeId: UInt32) {
        guard !isVolumeEjected, !isRescanning else { return }
        let restoreLive = isLiveActive
        if restoreLive { stopLive() }
        liveOverflowWarning = false
        isRescanning = true
        let parentId = engine.getNodeSummary(nodeId: nodeId)?.parentId
        rescanPath = engine.getFullPath(nodeId: nodeId)
        rescanFiles = 0
        rescanBytes = 0
        let eng = engine
        rescanPoll?.cancel()
        rescanPoll = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 200_000_000)
                guard let self, self.isRescanning else { return }
                let snap = eng.pollRescanProgress()
                self.rescanFiles = snap.files
                self.rescanBytes = snap.bytes
            }
        }
        Task.detached(priority: .userInitiated) {
            let ok = eng.rescanNode(nodeId: nodeId)
            await MainActor.run {
                self.rescanPoll?.cancel()
                self.rescanPoll = nil
                self.isRescanning = false
                if ok {
                    let deletedOnDisk = (eng.getNodeSummary(nodeId: nodeId)?.flags ?? 0) & UInt16(DD_FLAG_DELETED) != 0
                    if deletedOnDisk {
                        if self.selectedNodeId == nodeId { self.selectedNodeId = nil }
                        if self.hoveredNodeId == nodeId { self.hoveredNodeId = nil }
                        let parents: Set<UInt32> = parentId.flatMap { $0 == .max ? nil : Set([$0]) } ?? []
                        self.emitNodeRefresh(kind: .deleted, nodeIds: [nodeId], affectedParentIds: parents)
                    } else {
                        self.emitNodeRefresh(kind: .rescanned, nodeIds: [nodeId], affectedParentIds: [nodeId])
                    }
                    if restoreLive { self.startLive() }
                } else {
                    self.deleteAlertMessage = "Could not rescan \"\(self.rescanPath)\"."
                }
            }
        }
    }

    // MARK: Trash Queue

    public func markForTrash(_ item: ScanNodeItem) {
        let path = engine.getFullPath(nodeId: item.id)
        let verdict = deletionManager.markForTrash(
            nodeId: item.id,
            name: item.name,
            fullPath: path,
            sizeBytes: item.sizeBytes,
            flags: item.flags,
            isVolumeReadOnly: isVolumeReadOnlyProvider(),
            isVolumeEjected: isVolumeEjected
        )
        if case .hardBlocked(let reason) = verdict {
            deleteAlertMessage = "Cannot mark \"\(item.name)\" for trash: \(reason)"
        }
    }

    public func markForTrash(nodeId: UInt32) {
        guard let sum = engine.getNodeSummary(nodeId: nodeId) else { return }
        markForTrash(ScanNodeItem(id: nodeId, sizeBytes: sum.allocatedBytes, parentId: sum.parentId, flags: sum.flags, name: engine.getNodeName(nodeId: nodeId)))
    }

    public func markSelectedForTrash() {
        if let id = selectedNodeId { markForTrash(nodeId: id) }
    }

    public func executeDeletion(moveToTrash: Bool, formatBytes: @escaping (UInt64) -> String) {
        var parentById: [UInt32: UInt32] = [:]
        for item in deletionManager.markedForTrashItems {
            if let pid = engine.getNodeSummary(nodeId: item.id)?.parentId, pid != .max {
                parentById[item.id] = pid
            }
        }
        deletionManager.execute(moveToTrash: moveToTrash, engine: engine) { [weak self] report in
            guard let self else { return }
            if !report.deletedNodeIds.isEmpty {
                let deletedSet = Set(report.deletedNodeIds)
                if let sel = self.selectedNodeId, deletedSet.contains(sel) {
                    self.selectedNodeId = nil
                }
                if let hov = self.hoveredNodeId, deletedSet.contains(hov) {
                    self.hoveredNodeId = nil
                }
                let parentIds = Set(report.deletedNodeIds.compactMap { parentById[$0] })
                self.emitNodeRefresh(kind: .deleted, nodeIds: report.deletedNodeIds, affectedParentIds: parentIds)
            }
            if !report.failed.isEmpty {
                let first = report.failed[0]
                self.deleteAlertMessage = "Deleted \(report.deletedNodeIds.count) item(s) (\(formatBytes(report.reclaimedBytes))). Failed to delete \(report.failed.count) item(s), e.g. \(first.path): \(first.error)"
            }
        }
    }
}

public enum TabKind {
    case home
    case scan(ScanTabSession)
}

public struct WorkspaceTab: Identifiable {
    public let id: String
    public let kind: TabKind
    public var title: String
    public var icon: String
    public var isClosable: Bool
}

/// A scan request waiting on the single upfront Full Disk Access prompt.
public struct PendingScan: Codable, Identifiable, Equatable {
    public var id: String { createdAt.description }
    public var targets: [String]
    public var displayName: String
    public var threadCount: UInt8
    public var mountPath: String?
    public var createdAt: Date

    public static let defaultsKey = "pendingScanAfterFDA"
    public static let ttl: TimeInterval = 5 * 60

    public func isFresh(now: Date = Date()) -> Bool {
        now.timeIntervalSince(createdAt) <= Self.ttl
    }
}

/// Owns all workspace tabs. A pinned **Home** tab is always present; each scan gets its own tab.
@MainActor
public final class WorkspaceTabManager: ObservableObject {
    public static let homeTabId = "home"

    @Published public private(set) var tabs: [WorkspaceTab]
    @Published public var selectedTabId: String = WorkspaceTabManager.homeTabId
    /// Non-nil while the upfront Full Disk Access sheet should be shown.
    @Published public var pendingPrompt: PendingScan?
    @Published public var promptProtectedFolders: [String] = []
    @Published public var errorAlert: String?

    // Home screen state lives here so it survives tab switches.
    @Published public var selectedVolumeID: String?
    public let recentScans: RecentScansStore

    /// Set by the window root to launch privileged scans (needs authentication + helper IPC).
    public var adminStarter: ((_ targets: [String], _ displayName: String, _ threads: UInt8, _ mountPath: String?) -> Void)?
    public var exclusionsProvider: () -> [String] = { [] }
    public var suppressPromptProvider: () -> Bool = { false }
    public var volumeUUIDProvider: (String) -> String? = { _ in nil }
    public var volumeUsedBytesProvider: (String) -> UInt64 = { _ in 0 }

    private let permissionManager: PermissionManager?
    private var cancellables = Set<AnyCancellable>()
    private let defaults: UserDefaults

    public init(permissionManager: PermissionManager? = nil, defaults: UserDefaults = .standard) {
        self.permissionManager = permissionManager
        self.defaults = defaults
        self.recentScans = RecentScansStore(defaults: defaults)
        self.tabs = [WorkspaceTab(id: Self.homeTabId, kind: .home, title: "Home", icon: "house.fill", isClosable: false)]

        // Auto-start a persisted pending scan as soon as Full Disk Access appears.
        permissionManager?.$hasFullDiskAccess
            .removeDuplicates()
            .receive(on: DispatchQueue.main)
            .sink { [weak self] granted in
                if granted { self?.resumePendingScanIfGranted() }
            }
            .store(in: &cancellables)
    }

    public var selectedTab: WorkspaceTab? { tabs.first { $0.id == selectedTabId } }

    public var selectedScanTab: ScanTabSession? {
        if case .scan(let s)? = selectedTab?.kind { return s }
        return nil
    }

    public var scanTabs: [ScanTabSession] {
        tabs.compactMap { if case .scan(let s) = $0.kind { return s } else { return nil } }
    }

    // MARK: Opening

    /// Opens a new scan tab for an already-created engine and selects it.
    @discardableResult
    public func openScanTab(
        engine: ScannerEngineProtocol,
        displayName: String,
        isAdmin: Bool = false,
        mountPath: String? = nil,
        targets: [String] = [],
        threadCount: UInt8 = 0,
        skippedFolders: [String] = []
    ) -> ScanTabSession {
        let session = ScanSession(engine: engine, targetDisplayName: displayName, isAdminScan: isAdmin, scannedMountPath: mountPath)
        let tab = ScanTabSession(session: session, targets: targets, threadCount: threadCount, skippedProtectedFolders: skippedFolders)
        let icon = isAdmin ? "lock.shield.fill" : ((mountPath != nil) ? "internaldrive" : "folder")
        tabs.append(WorkspaceTab(id: tab.id, kind: .scan(tab), title: displayName, icon: icon, isClosable: true))
        let recPaths = targets.isEmpty ? (mountPath.map { [$0] } ?? []) : targets
        let volUUID = mountPath.flatMap { volumeUUIDProvider($0) }
        let usedBytes = mountPath.map { volumeUsedBytesProvider($0) } ?? 0
        recentScans.record(
            displayName: displayName,
            paths: recPaths,
            mountPath: mountPath,
            volumeUUID: volUUID,
            lastUsedBytes: usedBytes,
            isAdmin: isAdmin
        )
        select(tab.id)
        return tab
    }

    /// Starts a scan tab from paths (spec entry point). Admin scans are delegated to `adminStarter`.
    /// Non-admin scans may show the single upfront Full Disk Access prompt first.
    public func openScanTab(
        targets: [String],
        exclusions: [String],
        threadCount: UInt8,
        asAdmin: Bool,
        displayName: String? = nil,
        mountPath: String? = nil
    ) {
        let name = displayName ?? (targets.count == 1 ? URL(fileURLWithPath: targets[0]).lastPathComponent : "\(targets.count) Folders")
        if asAdmin {
            adminStarter?(targets, name, threadCount, mountPath)
            return
        }

        let hasFDA = permissionManager?.hasFullDiskAccess ?? true
        if !hasFDA {
            let protected = PermissionManager.protectedDescendants(of: targets)
            if !protected.isEmpty {
                let pending = PendingScan(targets: targets, displayName: name, threadCount: threadCount, mountPath: mountPath, createdAt: Date())
                if suppressPromptProvider() {
                    launch(pending, exclusions: exclusions + protected, skipped: protected)
                } else {
                    promptProtectedFolders = protected
                    pendingPrompt = pending
                }
                return
            }
        }
        launch(PendingScan(targets: targets, displayName: name, threadCount: threadCount, mountPath: mountPath, createdAt: Date()), exclusions: exclusions, skipped: [])
    }

    private func launch(_ scan: PendingScan, exclusions: [String], skipped: [String]) {
        guard let engine = RustScannerEngine(targetPaths: scan.targets, excludePaths: exclusions, threadCount: scan.threadCount) else {
            errorAlert = "Unable to start scan for selected path(s)."
            return
        }
        openScanTab(
            engine: engine,
            displayName: scan.displayName,
            isAdmin: false,
            mountPath: scan.mountPath,
            targets: scan.targets,
            threadCount: scan.threadCount,
            skippedFolders: skipped
        )
    }

    // MARK: FDA prompt actions

    public func grantFullDiskAccessForPending() {
        guard let pending = pendingPrompt else { return }
        if let data = try? JSONEncoder().encode(pending) {
            defaults.set(data, forKey: PendingScan.defaultsKey)
        }
        pendingPrompt = nil
        permissionManager?.openFullDiskAccessSettings()
        permissionManager?.startPolling(interval: 1.0)
    }

    public func scanPendingWithLimitedAccess(skipProtected: Bool, dontAskAgain: Bool, prefs: AppPreferences) {
        guard let pending = pendingPrompt else { return }
        pendingPrompt = nil
        if dontAskAgain { prefs.suppressLimitedAccessPrompt = true }
        let base = exclusionsProvider()
        let protected = skipProtected ? promptProtectedFolders : []
        launch(pending, exclusions: base + protected, skipped: protected)
    }

    public func dismissPrompt() {
        pendingPrompt = nil
    }

    public func pendingFromDefaults() -> PendingScan? {
        guard let data = defaults.data(forKey: PendingScan.defaultsKey),
              let p = try? JSONDecoder().decode(PendingScan.self, from: data),
              p.isFresh() else {
            defaults.removeObject(forKey: PendingScan.defaultsKey)
            return nil
        }
        return p
    }

    /// Called at launch and whenever FDA becomes granted.
    public func resumePendingScanIfGranted() {
        guard permissionManager?.hasFullDiskAccess == true, let pending = pendingFromDefaults() else { return }
        defaults.removeObject(forKey: PendingScan.defaultsKey)
        permissionManager?.stopPolling()
        launch(pending, exclusions: exclusionsProvider(), skipped: [])
    }

    // MARK: Selection & closing

    public func select(_ id: String) {
        guard tabs.contains(where: { $0.id == id }) else { return }
        selectedTabId = id
        for t in scanTabs { t.isActiveTab = (t.id == id) }
    }

    /// Finds an already-open tab matching a recent scan item so clicking it focuses instead of duplicating.
    public func existingTabID(for item: RecentScanItem, resolvedVolume: DiskVolume?) -> String? {
        for tab in scanTabs {
            if let vol = resolvedVolume, tab.session.scannedMountPath == vol.mountPath {
                return tab.id
            }
            if item.kind == .folder, !item.paths.isEmpty, tab.targets == item.paths {
                return tab.id
            }
        }
        return nil
    }

    /// Switches to Home without modifying any scan tab.
    public func switchToHome() {
        select(Self.homeTabId)
    }

    public func selectTab(atIndex index: Int) {
        guard tabs.indices.contains(index) else { return }
        select(tabs[index].id)
    }

    public func closeTab(id: String) {
        guard let idx = tabs.firstIndex(where: { $0.id == id }), tabs[idx].isClosable else { return }
        if case .scan(let session) = tabs[idx].kind {
            session.teardown()
        }
        tabs.remove(at: idx)
        if selectedTabId == id {
            let next = tabs.indices.contains(idx) ? tabs[idx].id : (tabs.last?.id ?? Self.homeTabId)
            select(next)
        } else {
            select(selectedTabId)
        }
        // Return freed heap pages to the OS right away.
        DispatchQueue.global(qos: .utility).async { _ = scanner_malloc_zone_pressure_relief() }
    }

    public func closeSelectedTab() {
        closeTab(id: selectedTabId)
    }

    /// Returns a completed scan engine whose targets match `forPath` (exact root match for Space Map,
    /// or covering `/` or home directory when `forPath == nil` for Large Files).
    public func coveringScanEngine(forPath target: String? = nil) -> ScannerEngineProtocol? {
        let home = NSHomeDirectory()
        for tab in scanTabs {
            guard tab.session.progress.state == .done,
                  tab.skippedProtectedFolders.isEmpty,
                  tab.targets.count == 1 else { continue }
            let scanned = tab.targets[0].hasSuffix("/") && tab.targets[0] != "/"
                ? String(tab.targets[0].dropLast())
                : tab.targets[0]
            if let wantedRaw = target {
                let wanted = wantedRaw.hasSuffix("/") && wantedRaw != "/"
                    ? String(wantedRaw.dropLast())
                    : wantedRaw
                if scanned == wanted {
                    return tab.engine
                }
            } else if scanned == "/" || scanned == home {
                return tab.engine
            }
        }
        return nil
    }

    /// Tears down every scan tab (app termination).
    public func teardownAll() {
        for t in scanTabs { t.teardown() }
    }
}
