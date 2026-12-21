import Foundation
import DiamondDiskShared

public struct TrashQueueItem: Identifiable, Hashable, Sendable {
    public let id: UInt32 // nodeId
    public let name: String
    public let fullPath: String
    public let sizeBytes: UInt64
    public let flags: UInt16
    public let verdict: SafetyVerdict

    public static func == (lhs: TrashQueueItem, rhs: TrashQueueItem) -> Bool {
        lhs.id == rhs.id && lhs.fullPath == rhs.fullPath
    }
    public func hash(into hasher: inout Hasher) {
        hasher.combine(id)
        hasher.combine(fullPath)
    }
}

public struct DeletionExecutionReport: Sendable {
    public var deletedNodeIds: [UInt32] = []
    public var failed: [(path: String, error: String)] = []
    public var reclaimedBytes: UInt64 = 0
}

/// Manages the Trash Queue (items marked for trash) with symlink-safe safety stoppers,
/// parent/child deduplication, and background Trash / Permanent deletion.
@MainActor
public final class DeletionManager: ObservableObject {
    @Published public private(set) var markedForTrashItems: [TrashQueueItem] = []
    @Published public private(set) var isDeleting: Bool = false

    public init() {}

    public var totalMarkedBytes: UInt64 {
        markedForTrashItems.reduce(0) { $0 + $1.sizeBytes }
    }

    @discardableResult
    public func markForTrash(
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
        if markedForTrashItems.contains(where: { $0.id == nodeId || $0.fullPath == fullPath }) {
            return verdict
        }
        // Deduplicate parent/child: if an ancestor is already staged, skip; if descendants are staged, remove them.
        if markedForTrashItems.contains(where: { fullPath.hasPrefix($0.fullPath + "/") }) {
            return verdict
        }
        markedForTrashItems.removeAll { $0.fullPath.hasPrefix(fullPath + "/") }
        markedForTrashItems.append(TrashQueueItem(
            id: nodeId,
            name: name,
            fullPath: fullPath,
            sizeBytes: sizeBytes,
            flags: flags,
            verdict: verdict
        ))
        return verdict
    }

    public func unmarkForTrash(nodeId: UInt32) {
        markedForTrashItems.removeAll { $0.id == nodeId }
    }

    public func clear() {
        markedForTrashItems.removeAll()
    }

    public func execute(
        moveToTrash: Bool,
        engine: ScannerEngineProtocol,
        completion: @escaping (DeletionExecutionReport) -> Void
    ) {
        guard !markedForTrashItems.isEmpty, !isDeleting else { return }
        let itemsToDelete = markedForTrashItems
        isDeleting = true

        // Engine stays on the main actor; it is not Sendable.
        Task {
            let report = await Task.detached(priority: .userInitiated) {
                Self.performDeletion(items: itemsToDelete, moveToTrash: moveToTrash)
            }.value
            for id in report.deletedNodeIds {
                engine.markDeleted(nodeId: id)
                markedForTrashItems.removeAll { $0.id == id }
            }
            isDeleting = false
            completion(report)
        }
    }

    nonisolated private static func performDeletion(items: [TrashQueueItem], moveToTrash: Bool) -> DeletionExecutionReport {
        var report = DeletionExecutionReport()
        let fm = FileManager.default
        for item in items {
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
        return report
    }
}
