import Foundation
import Combine
import CScannerCore

public enum ScanRunState: UInt8, Equatable {
    case running = 0
    case merging = 1
    case done = 2
    case cancelled = 3
    case error = 4
}

public struct ScanNodeItem: Identifiable, Hashable {
    public let id: UInt32
    public var sizeBytes: UInt64
    public var parentId: UInt32
    public var flags: UInt16
    public var name: String

    public init(id: UInt32, sizeBytes: UInt64, parentId: UInt32, flags: UInt16, name: String) {
        self.id = id
        self.sizeBytes = sizeBytes
        self.parentId = parentId
        self.flags = flags
        self.name = name
    }

    public var isDir: Bool { (flags & UInt16(DD_FLAG_DIR)) != 0 }
    public var isHidden: Bool { (flags & UInt16(DD_FLAG_HIDDEN)) != 0 }
    public var isSymlink: Bool { (flags & UInt16(DD_FLAG_SYMLINK)) != 0 }
    public var isPermDenied: Bool { (flags & UInt16(DD_FLAG_PERM_DENIED)) != 0 }
    public var isPurgeable: Bool { (flags & UInt16(DD_FLAG_PURGEABLE)) != 0 }
    public var isSIP: Bool { (flags & UInt16(DD_FLAG_SIP)) != 0 }
    public var isDeleted: Bool { (flags & UInt16(DD_FLAG_DELETED)) != 0 }
    public var isVirtual: Bool { (flags & UInt16(DD_FLAG_VIRTUAL)) != 0 }
    public var isPackage: Bool { (flags & UInt16(DD_FLAG_PACKAGE)) != 0 }
}

public struct ScanProgressSnapshot: Equatable {
    public var filesScanned: UInt64 = 0
    public var bytesScanned: UInt64 = 0
    public var totalVolumeUsedBytes: UInt64 = 0
    public var permissionDeniedCount: UInt32 = 0
    public var state: ScanRunState = .running
    public var errorCode: Int32 = 0

    public init(
        filesScanned: UInt64 = 0,
        bytesScanned: UInt64 = 0,
        totalVolumeUsedBytes: UInt64 = 0,
        permissionDeniedCount: UInt32 = 0,
        state: ScanRunState = .running,
        errorCode: Int32 = 0
    ) {
        self.filesScanned = filesScanned
        self.bytesScanned = bytesScanned
        self.totalVolumeUsedBytes = totalVolumeUsedBytes
        self.permissionDeniedCount = permissionDeniedCount
        self.state = state
        self.errorCode = errorCode
    }
}

public struct ScanNodeSummary: Equatable {
    public var allocatedBytes: UInt64
    public var itemCount: UInt32
    public var parentId: UInt32
    public var flags: UInt16

    public init(allocatedBytes: UInt64, itemCount: UInt32, parentId: UInt32, flags: UInt16) {
        self.allocatedBytes = allocatedBytes
        self.itemCount = itemCount
        self.parentId = parentId
        self.flags = flags
    }
}

public protocol ScannerEngineProtocol: AnyObject {
    func pollProgress() -> ScanProgressSnapshot
    func cancel()
    func getChildCount(parentId: UInt32, includeHidden: Bool) -> Int
    func getChildren(parentId: UInt32, offset: UInt32, limit: UInt32, includeHidden: Bool) -> [ScanNodeItem]
    func getNodeName(nodeId: UInt32) -> String
    func getFullPath(nodeId: UInt32) -> String
    func getNodeSummary(nodeId: UInt32) -> ScanNodeSummary?
    func search(query: String, minSize: UInt64, requiredFlags: UInt16, includeHidden: Bool, maxResults: UInt32) -> [UInt32]
    @discardableResult func markDeleted(nodeId: UInt32) -> Bool
    @discardableResult func rescanNode(nodeId: UInt32) -> Bool
    func pollRescanProgress() -> (files: UInt64, bytes: UInt64, running: Bool)
    func getDeniedNodes(offset: UInt32, limit: UInt32) -> [UInt32]
    /// Lock-free depth-1/2 byte buckets of an in-flight scan (empty when unsupported).
    func pollLivePreview() -> [LivePreviewBucket]
    /// Live OS-event monitoring capability and lifecycle.
    func liveCapability() -> (supported: Bool, reason: String?)
    @discardableResult func startLiveWatch() -> Bool
    func stopLiveWatch()
    func pollLiveStatus() -> LiveWatchSnapshot
    /// Runs `body` synchronously with the underlying native `ScanHandle` (or `nil`) held under lock.
    func withNativeHandle<R>(_ body: (OpaquePointer?) -> R) -> R
    /// Idempotent: cancels any running scan and frees the native arena immediately.
    func close()
}

public extension ScannerEngineProtocol {
    func pollLivePreview() -> [LivePreviewBucket] { [] }
    func pollRescanProgress() -> (files: UInt64, bytes: UInt64, running: Bool) { (0, 0, false) }
    func liveCapability() -> (supported: Bool, reason: String?) { (false, "Live monitoring unavailable") }
    @discardableResult func startLiveWatch() -> Bool { false }
    func stopLiveWatch() {}
    func pollLiveStatus() -> LiveWatchSnapshot { LiveWatchSnapshot() }
    func withNativeHandle<R>(_ body: (OpaquePointer?) -> R) -> R { body(nil) }
    func close() {}
}

public struct LiveWatchSnapshot: Equatable {
    public var active: Bool = false
    public var generation: UInt64 = 0
    public var overflow: Bool = false
    public var eventsApplied: UInt64 = 0

    public init(active: Bool = false, generation: UInt64 = 0, overflow: Bool = false, eventsApplied: UInt64 = 0) {
        self.active = active
        self.generation = generation
        self.overflow = overflow
        self.eventsApplied = eventsApplied
    }
}

/// One depth-1 or depth-2 directory bucket from `scanner_poll_live_preview`.
public struct LivePreviewBucket: Equatable {
    public var name: String
    public var depth: Int
    public var parentIndex: Int
    public var bytes: UInt64

    public init(name: String, depth: Int, parentIndex: Int, bytes: UInt64) {
        self.name = name
        self.depth = depth
        self.parentIndex = parentIndex
        self.bytes = bytes
    }
}

/// Zero-copy Rust FFI wrapper with pre-allocated reusable scratch buffers.
public final class RustScannerEngine: ScannerEngineProtocol {
    private var handle: OpaquePointer?
    private let lock = NSRecursiveLock()

    // Reusable scratch buffers to eliminate per-call allocations during 120Hz reads.
    private var nodeBuf: UnsafeMutableBufferPointer<FileNode>
    private var idBuf: UnsafeMutableBufferPointer<UInt32>
    private var utf8Buf: UnsafeMutableBufferPointer<UInt8>
    private let previewNodeCapacity = 384
    private let previewNameCapacity = 48 * 1024
    private lazy var previewNodes = UnsafeMutableBufferPointer<LivePreviewNode>.allocate(capacity: previewNodeCapacity)
    private lazy var previewNames = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: previewNameCapacity)
    private var previewAllocated = false

    public init?(targetPaths: [String], excludePaths: [String] = [], threadCount: UInt8 = 0) {
        guard !targetPaths.isEmpty else { return nil }
        self.nodeBuf = .allocate(capacity: 256)
        self.idBuf = .allocate(capacity: 256)
        self.utf8Buf = .allocate(capacity: 4096)

        let cTargets = targetPaths.map { strdup($0) }
        let cExcludes = excludePaths.map { strdup($0) }
        defer {
            cTargets.forEach { if let p = $0 { free(p) } }
            cExcludes.forEach { if let p = $0 { free(p) } }
        }
        let targetPtrs = cTargets.map { UnsafePointer($0) }
        let excludePtrs = cExcludes.map { UnsafePointer($0) }

        let h: OpaquePointer? = targetPtrs.withUnsafeBufferPointer { tBuf in
            excludePtrs.withUnsafeBufferPointer { eBuf in
                var cfg = ScanConfig(
                    target_paths: tBuf.baseAddress,
                    target_count: tBuf.count,
                    exclude_paths: eBuf.baseAddress,
                    exclude_count: eBuf.count,
                    thread_count: threadCount
                )
                return scanner_start(&cfg)
            }
        }
        guard let validHandle = h else {
            self.nodeBuf.deallocate()
            self.idBuf.deallocate()
            self.utf8Buf.deallocate()
            return nil
        }
        self.handle = validHandle
    }

    /// Initializes from an unlinked shared-memory FD returned by `DiamondDiskHelper` (`MAP_PRIVATE` COW).
    public init?(mmapFileHandle: FileHandle) {
        self.nodeBuf = .allocate(capacity: 256)
        self.idBuf = .allocate(capacity: 256)
        self.utf8Buf = .allocate(capacity: 4096)
        guard let h = scanner_open_mmap_fd(mmapFileHandle.fileDescriptor) else {
            self.nodeBuf.deallocate()
            self.idBuf.deallocate()
            self.utf8Buf.deallocate()
            return nil
        }
        self.handle = h
    }

    deinit {
        close()
        nodeBuf.deallocate()
        idBuf.deallocate()
        utf8Buf.deallocate()
        if previewAllocated {
            previewNodes.deallocate()
            previewNames.deallocate()
        }
    }

    public func withNativeHandle<R>(_ body: (OpaquePointer?) -> R) -> R {
        lock.lock()
        defer { lock.unlock() }
        return body(handle)
    }

    /// Idempotent teardown: cancels, joins, frees the Rust arena and nils the handle.
    public func close() {
        lock.lock()
        let h = handle
        lock.unlock()
        guard let h else { return }
        scanner_cancel(h)
        // Rescan may still be inside the FFI call on another thread. Free waits in Rust too,
        // but the pointer must stay alive until that call returns.
        while scanner_rescan_in_progress(h) {
            Thread.sleep(forTimeInterval: 0.01)
        }
        lock.lock()
        defer { lock.unlock() }
        if handle == h {
            scanner_free(h)
            handle = nil
        }
    }

    public func pollLivePreview() -> [LivePreviewBucket] {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return [] }
        previewAllocated = true
        let n = Int(scanner_poll_live_preview(h, previewNodes.baseAddress, previewNodeCapacity, previewNames.baseAddress, previewNameCapacity))
        var out: [LivePreviewBucket] = []
        out.reserveCapacity(n)
        for i in 0..<n {
            let node = previewNodes[i]
            let raw = UnsafeBufferPointer(start: previewNames.baseAddress! + Int(node.name_offset), count: Int(node.name_len))
            out.append(LivePreviewBucket(
                name: String(decoding: raw, as: UTF8.self),
                depth: Int(node.depth),
                parentIndex: Int(node.parent_idx),
                bytes: node.bytes
            ))
        }
        return out
    }

    public func pollProgress() -> ScanProgressSnapshot {
        guard let h = handle else { return ScanProgressSnapshot(state: .cancelled) }
        var p = ScanProgress()
        scanner_poll_progress(h, &p)
        return ScanProgressSnapshot(
            filesScanned: p.files_scanned,
            bytesScanned: p.bytes_scanned,
            totalVolumeUsedBytes: p.total_volume_used_bytes,
            permissionDeniedCount: p.permission_denied_count,
            state: ScanRunState(rawValue: p.state) ?? .error,
            errorCode: p.error_code
        )
    }

    public func cancel() {
        guard let h = handle else { return }
        scanner_cancel(h)
    }

    public func liveCapability() -> (supported: Bool, reason: String?) {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return (false, "Scan closed") }
        var reasonCode: UInt8 = 0
        let ok = scanner_live_capability(h, &reasonCode)
        if ok { return (true, nil) }
        switch reasonCode {
        case 1: return (false, "Live unavailable on Administrator snapshots")
        case 2: return (false, "Live unavailable on network volumes")
        case 3: return (false, "Live unavailable on read-only volumes")
        case 4: return (false, "Live unavailable on this filesystem")
        case 5: return (false, "Live unavailable: directory count exceeds watch limit")
        case 6: return (false, "Live unavailable for multi-folder scans on this platform")
        case 7: return (false, "Live unavailable: path not found")
        default: return (false, "Live monitoring unsupported on this platform")
        }
    }

    @discardableResult
    public func startLiveWatch() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return false }
        return scanner_live_start(h)
    }

    public func stopLiveWatch() {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return }
        scanner_live_stop(h)
    }

    public func pollLiveStatus() -> LiveWatchSnapshot {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return LiveWatchSnapshot() }
        var s = LiveWatchStatus()
        scanner_live_poll(h, &s)
        return LiveWatchSnapshot(
            active: s.active != 0,
            generation: s.generation,
            overflow: s.overflow != 0,
            eventsApplied: s.events_applied
        )
    }

    public func getChildCount(parentId: UInt32, includeHidden: Bool) -> Int {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return 0 }
        return Int(scanner_get_child_count(h, parentId, includeHidden))
    }

    public func getChildren(parentId: UInt32, offset: UInt32, limit: UInt32, includeHidden: Bool) -> [ScanNodeItem] {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle, limit > 0 else { return [] }
        let lim = Int(limit)
        if lim > nodeBuf.count {
            nodeBuf.deallocate()
            idBuf.deallocate()
            nodeBuf = .allocate(capacity: lim)
            idBuf = .allocate(capacity: lim)
        }
        let count = Int(scanner_get_children(h, parentId, offset, limit, includeHidden, nodeBuf.baseAddress, idBuf.baseAddress))
        var result: [ScanNodeItem] = []
        result.reserveCapacity(count)
        for i in 0..<count {
            let n = nodeBuf[i]
            let nid = idBuf[i]
            let name = readNodeNameLocked(h, nodeId: nid)
            result.append(ScanNodeItem(
                id: nid,
                sizeBytes: n.size_bytes,
                parentId: n.parent,
                flags: n.flags,
                name: name
            ))
        }
        return result
    }

    public func getNodeName(nodeId: UInt32) -> String {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return "" }
        return readNodeNameLocked(h, nodeId: nodeId)
    }

    public func getFullPath(nodeId: UInt32) -> String {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return "" }
        let required = Int(scanner_get_full_path(h, nodeId, utf8Buf.baseAddress, utf8Buf.count))
        if required == 0 { return "" }
        if required > utf8Buf.count {
            utf8Buf.deallocate()
            utf8Buf = .allocate(capacity: max(required + 128, 4096))
            _ = scanner_get_full_path(h, nodeId, utf8Buf.baseAddress, utf8Buf.count)
        }
        let raw = UnsafeBufferPointer(start: utf8Buf.baseAddress, count: required)
        return String(decoding: raw, as: UTF8.self)
    }

    private func readNodeNameLocked(_ h: OpaquePointer, nodeId: UInt32) -> String {
        let required = Int(scanner_get_node_name(h, nodeId, utf8Buf.baseAddress, utf8Buf.count))
        if required == 0 { return "" }
        if required > utf8Buf.count {
            utf8Buf.deallocate()
            utf8Buf = .allocate(capacity: max(required + 128, 4096))
            _ = scanner_get_node_name(h, nodeId, utf8Buf.baseAddress, utf8Buf.count)
        }
        let raw = UnsafeBufferPointer(start: utf8Buf.baseAddress, count: required)
        return String(decoding: raw, as: UTF8.self)
    }

    public func getNodeSummary(nodeId: UInt32) -> ScanNodeSummary? {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return nil }
        var sum = NodeSummary()
        guard scanner_get_node_summary(h, nodeId, &sum) else { return nil }
        return ScanNodeSummary(
            allocatedBytes: sum.allocated_bytes,
            itemCount: sum.item_count,
            parentId: sum.parent_id,
            flags: sum.flags
        )
    }

    public func search(query: String, minSize: UInt64, requiredFlags: UInt16, includeHidden: Bool, maxResults: UInt32) -> [UInt32] {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle, maxResults > 0 else { return [] }
        var out = [UInt32](repeating: 0, count: Int(maxResults))
        let found = query.withCString { cQuery in
            out.withUnsafeMutableBufferPointer { buf in
                Int(scanner_search(h, cQuery, minSize, requiredFlags, includeHidden, maxResults, buf.baseAddress))
            }
        }
        if found < out.count {
            out.removeSubrange(found..<out.count)
        }
        return out
    }

    @discardableResult
    public func markDeleted(nodeId: UInt32) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return false }
        return scanner_mark_deleted(h, nodeId)
    }

    @discardableResult
    public func rescanNode(nodeId: UInt32) -> Bool {
        // Do not hold `lock` across the disk walk. UI reads use the same lock, and the
        // Rust side releases the tree lock while the folder is scanned.
        lock.lock()
        let h = handle
        lock.unlock()
        guard let h else { return false }
        return scanner_rescan_node(h, nodeId)
    }

    public func pollRescanProgress() -> (files: UInt64, bytes: UInt64, running: Bool) {
        lock.lock()
        let h = handle
        lock.unlock()
        guard let h else { return (0, 0, false) }
        var p = RescanProgress()
        scanner_poll_rescan_progress(h, &p)
        return (p.files_scanned, p.bytes_scanned, p.running != 0)
    }

    public func getDeniedNodes(offset: UInt32, limit: UInt32) -> [UInt32] {
        lock.lock()
        defer { lock.unlock() }
        guard let h = handle else { return [] }
        if limit == 0 {
            return []
        }
        var out = [UInt32](repeating: 0, count: Int(limit))
        let count = out.withUnsafeMutableBufferPointer { buf in
            Int(scanner_get_denied_nodes(h, offset, limit, buf.baseAddress))
        }
        if count < out.count {
            out.removeSubrange(count..<out.count)
        }
        return out
    }
}

/// Deterministic synthetic engine for UI layout previews and unit testing.
public final class MockScannerEngine: ScannerEngineProtocol {
    private var nodes: [UInt32: ScanNodeItem] = [:]
    private var childrenMap: [UInt32: [UInt32]] = [:]
    private var denied: [UInt32] = []

    public init(itemCount: Int = 100) {
        nodes[0] = ScanNodeItem(id: 0, sizeBytes: 420_000_000_000, parentId: .max, flags: UInt16(DD_FLAG_DIR | DD_FLAG_VIRTUAL), name: "/")
        nodes[1] = ScanNodeItem(id: 1, sizeBytes: 420_000_000_000, parentId: 0, flags: UInt16(DD_FLAG_DIR), name: "/Users/demo")
        childrenMap[0] = [1]

        var kids: [UInt32] = []
        let presets: [(String, UInt64, UInt16)] = [
            ("Library", 142_800_000_000, UInt16(DD_FLAG_DIR)),
            ("Pictures.photoslibrary", 118_400_000_000, UInt16(DD_FLAG_DIR | DD_FLAG_PACKAGE)),
            ("Movies", 84_100_000_000, UInt16(DD_FLAG_DIR)),
            ("Projects", 31_600_000_000, UInt16(DD_FLAG_DIR)),
            ("Hidden Space", 21_000_000_000, UInt16(DD_FLAG_VIRTUAL)),
            ("Downloads", 12_900_000_000, UInt16(DD_FLAG_DIR)),
            (".Trash", 4_400_000_000, UInt16(DD_FLAG_DIR | DD_FLAG_HIDDEN)),
            ("Protected", 0, UInt16(DD_FLAG_DIR | DD_FLAG_PERM_DENIED)),
            ("empty.dat", 0, 0),
        ]
        var nextId: UInt32 = 2
        for (name, size, flags) in presets {
            nodes[nextId] = ScanNodeItem(id: nextId, sizeBytes: size, parentId: 1, flags: flags, name: name)
            kids.append(nextId)
            if (flags & UInt16(DD_FLAG_PERM_DENIED)) != 0 { denied.append(nextId) }
            nextId += 1
        }
        while Int(nextId - 2) < itemCount {
            let sz = UInt64(max(0, 1_000_000 - Int(nextId) * 5_000))
            nodes[nextId] = ScanNodeItem(id: nextId, sizeBytes: sz, parentId: 1, flags: 0, name: "item_\(nextId).dat")
            kids.append(nextId)
            nextId += 1
        }
        childrenMap[1] = kids.sorted { (nodes[$0]?.sizeBytes ?? 0) > (nodes[$1]?.sizeBytes ?? 0) }
    }

    public func pollProgress() -> ScanProgressSnapshot {
        ScanProgressSnapshot(filesScanned: UInt64(nodes.count), bytesScanned: 420_000_000_000, totalVolumeUsedBytes: 420_000_000_000, permissionDeniedCount: UInt32(denied.count), state: .done)
    }
    public func cancel() {}
    public func getChildCount(parentId: UInt32, includeHidden: Bool) -> Int {
        filteredKids(parentId, includeHidden: includeHidden).count
    }
    public func getChildren(parentId: UInt32, offset: UInt32, limit: UInt32, includeHidden: Bool) -> [ScanNodeItem] {
        let all = filteredKids(parentId, includeHidden: includeHidden)
        let s = min(Int(offset), all.count)
        let e = min(s + Int(limit), all.count)
        return Array(all[s..<e])
    }
    private func filteredKids(_ parentId: UInt32, includeHidden: Bool) -> [ScanNodeItem] {
        (childrenMap[parentId] ?? []).compactMap { cid in
            guard let n = nodes[cid], !n.isDeleted, (includeHidden || !n.isHidden) else { return nil }
            return n
        }
    }
    public func getNodeName(nodeId: UInt32) -> String { nodes[nodeId]?.name ?? "" }
    public func getFullPath(nodeId: UInt32) -> String {
        guard let n = nodes[nodeId] else { return "" }
        if nodeId <= 1 { return n.name }
        return "/Users/demo/\(n.name)"
    }
    public func getNodeSummary(nodeId: UInt32) -> ScanNodeSummary? {
        guard let n = nodes[nodeId] else { return nil }
        return ScanNodeSummary(allocatedBytes: n.sizeBytes, itemCount: UInt32(childrenMap[nodeId]?.count ?? 1), parentId: n.parentId, flags: n.flags)
    }
    public func search(query: String, minSize: UInt64, requiredFlags: UInt16, includeHidden: Bool, maxResults: UInt32) -> [UInt32] {
        let q = query.lowercased()
        return nodes.values.filter {
            !$0.isDeleted && !$0.isVirtual &&
            (includeHidden || !$0.isHidden) &&
            $0.sizeBytes >= minSize &&
            (requiredFlags == 0 || ($0.flags & requiredFlags) == requiredFlags) &&
            (q.isEmpty || $0.name.lowercased().contains(q))
        }.sorted { $0.sizeBytes > $1.sizeBytes }.prefix(Int(maxResults)).map(\.id)
    }
    public func markDeleted(nodeId: UInt32) -> Bool {
        guard var n = nodes[nodeId], !n.isDeleted else { return false }
        n.flags |= UInt16(DD_FLAG_DELETED)
        nodes[nodeId] = n
        return true
    }
    public var rescanDelay: TimeInterval = 0
    public private(set) var rescanCalls = 0
    public func rescanNode(nodeId: UInt32) -> Bool {
        rescanCalls += 1
        if rescanDelay > 0 { Thread.sleep(forTimeInterval: rescanDelay) }
        return nodes[nodeId] != nil
    }
    public func getDeniedNodes(offset: UInt32, limit: UInt32) -> [UInt32] {
        let s = min(Int(offset), denied.count)
        let e = min(s + Int(limit), denied.count)
        return Array(denied[s..<e])
    }
}

/// Main-actor observable scan session polling `scanner_poll_progress` at 60Hz (2Hz when its tab
/// is inactive) and `scanner_poll_live_preview` at 3.3Hz while its tab is active and scanning.
@MainActor
public final class ScanSession: ObservableObject {
    @Published public private(set) var progress = ScanProgressSnapshot()
    @Published public private(set) var elapsedSeconds: TimeInterval = 0
    @Published public private(set) var filesPerSecond: Double = 0
    /// Synthetic tree built from live preview buckets (non-nil only while scanning).
    @Published public private(set) var previewEngine: PreviewTreeEngine?
    @Published public private(set) var previewVersion: Int = 0

    public let engine: ScannerEngineProtocol
    public let targetDisplayName: String
    public let isAdminScan: Bool
    public let scannedMountPath: String?
    public private(set) var isTornDown = false

    /// Inactive tabs only poll lightweight progress at 2Hz and skip live-preview work.
    public var isActiveTab: Bool = true {
        didSet {
            guard oldValue != isActiveTab else { return }
            if !isActiveTab { previewEngine = nil }
            if timer != nil { restartTimer() }
        }
    }

    private var timer: Timer?
    private var startDate: Date = Date()
    private var activityToken: NSObjectProtocol?
    private var lastPreviewPoll: Date = .distantPast

    public init(
        engine: ScannerEngineProtocol,
        targetDisplayName: String,
        isAdminScan: Bool = false,
        scannedMountPath: String? = nil
    ) {
        self.engine = engine
        self.targetDisplayName = targetDisplayName
        self.isAdminScan = isAdminScan
        self.scannedMountPath = scannedMountPath
        self.startDate = Date()
        self.progress = engine.pollProgress()
        if progress.state == .running || progress.state == .merging {
            beginPolling()
        }
    }

    deinit {
        timer?.invalidate()
        if let token = activityToken {
            ProcessInfo.processInfo.endActivity(token)
        }
    }

    private var isScanning: Bool {
        progress.state == .running || progress.state == .merging
    }

    private func beginPolling() {
        activityToken = ProcessInfo.processInfo.beginActivity(
            options: .userInitiated,
            reason: "Disk scan in progress"
        )
        restartTimer()
    }

    private func restartTimer() {
        timer?.invalidate()
        let interval = isActiveTab ? 1.0 / 60.0 : 0.5
        timer = Timer.scheduledTimer(withTimeInterval: interval, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.tick()
            }
        }
    }

    private func tick() {
        guard !isTornDown else { return }
        let snap = engine.pollProgress()
        self.progress = snap
        let elapsed = max(0.001, Date().timeIntervalSince(startDate))
        self.elapsedSeconds = elapsed
        self.filesPerSecond = Double(snap.filesScanned) / elapsed

        if isActiveTab, snap.state == .running || snap.state == .merging {
            let now = Date()
            if now.timeIntervalSince(lastPreviewPoll) >= 0.3 {
                lastPreviewPoll = now
                let buckets = engine.pollLivePreview()
                if !buckets.isEmpty {
                    previewEngine = PreviewTreeEngine(buckets: buckets, rootName: targetDisplayName)
                    previewVersion += 1
                }
            }
        }

        if snap.state != .running && snap.state != .merging {
            stopPolling()
            if previewEngine != nil {
                previewEngine = nil
                previewVersion += 1
            } else {
                previewEngine = nil
            }
        }
    }

    public func stopPolling() {
        timer?.invalidate()
        timer = nil
        if let token = activityToken {
            ProcessInfo.processInfo.endActivity(token)
            activityToken = nil
        }
    }

    public func cancel() {
        engine.cancel()
        stopPolling()
        previewEngine = nil
        progress.state = .cancelled
    }

    /// Deterministic, idempotent teardown: invalidates timers, cancels the scan and frees the
    /// Rust arena immediately (never relies on ARC `deinit` timing).
    public func teardown() {
        guard !isTornDown else { return }
        isTornDown = true
        stopPolling()
        previewEngine = nil
        engine.cancel()
        engine.close()
    }
}
