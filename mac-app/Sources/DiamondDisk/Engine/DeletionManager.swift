import Foundation
import DiamondDiskShared

public struct StagedDeletionItem: Identifiable, Hashable {
    public let id: UInt32 // nodeId
    public let name: String
    public let fullPath: String
    public let sizeBytes: UInt64
    public let flags: UInt16
    public let verdict: SafetyVerdict

    public static func == (lhs: StagedDeletionItem, rhs: StagedDeletionItem) -> Bool {
        lhs.id == rhs.id && lhs.fullPath == rhs.fullPath
    }
    public func hash(into hasher: inout Hasher) {
        hasher.combine(id)
        hasher.combine(fullPath)
    }
}

public struct DeletionExecutionReport {
    public var deletedNodeIds: [UInt32] = []
    public var failed: [(path: String, error: String)] = []
    public var reclaimedBytes: UInt64 = 0
}

/// Manages the staged Deletion Collector with symlink-safe safety stoppers,
/// parent/child deduplication, and background Trash / Permanent deletion.
@MainActor
public final class DeletionManager: ObservableObject {
    @Published public private(set) var stagedItems: [StagedDeletionItem] = []
    @Published public private(set) var isDeleting: Bool = false

    public init() {}

    public var totalStagedBytes: UInt64 {
        stagedItems.reduce(0) { $0 + $1.sizeBytes }
    }

    @discardableResult
    public func stage(
        nodeId: UInt32,
        name: String,
        fullPath: String,
        sizeBytes: UInt64,
        flags: UInt16,
        isVolumeReadOnly: Bool = false,
        isVolumeEjected: Bool = false
    ) -> SafetyVerdict {
        let verdict = SafetyStopper.evaluate(
            fullPath: fullPath,
            flags: flags,
            isVolumeReadOnly: isVolumeReadOnly,
            isVolumeEjected: isVolumeEjected
        )
        if verdict.isBlocked {
            return verdict
        }
        // Avoid duplicates
        if stagedItems.contains(where: { $0.id == nodeId || $0.fullPath == fullPath }) {
            return verdict
        }
        // Deduplicate parent/child: if an ancestor is already staged, skip; if descendants are staged, remove them.
        if stagedItems.contains(where: { fullPath.hasPrefix($0.fullPath + "/") }) {
            return verdict
        }
        stagedItems.removeAll { $0.fullPath.hasPrefix(fullPath + "/") }
        stagedItems.append(StagedDeletionItem(
            id: nodeId,
            name: name,
            fullPath: fullPath,
            sizeBytes: sizeBytes,
            flags: flags,
            verdict: verdict
        ))
        return verdict
    }

    public func remove(nodeId: UInt32) {
        stagedItems.removeAll { $0.id == nodeId }
    }

    public func clear() {
        stagedItems.removeAll()
    }

    public func execute(
        moveToTrash: Bool,
        engine: ScannerEngineProtocol,
        completion: @escaping (DeletionExecutionReport) -> Void
    ) {
        guard !stagedItems.isEmpty, !isDeleting else { return }
        let itemsToDelete = stagedItems
        isDeleting = true

        DispatchQueue.global(qos: .userInitiated).async {
            var report = DeletionExecutionReport()
            let fm = FileManager.default
            for item in itemsToDelete {
                let url = URL(fileURLWithPath: item.fullPath)
                do {
                    if moveToTrash {
                        try fm.trashItem(at: url, resultingItemURL: nil)
                    } else {
                        try fm.removeItem(at: url)
                    }
                    report.deletedNodeIds.append(item.id)
                    report.reclaimedBytes += item.sizeBytes
                } catch {
                    report.failed.append((item.fullPath, error.localizedDescription))
                }
            }

            DispatchQueue.main.async {
                for id in report.deletedNodeIds {
                    engine.markDeleted(nodeId: id)
                    self.stagedItems.removeAll { $0.id == id }
                }
                self.isDeleting = false
                completion(report)
            }
        }
    }
}
