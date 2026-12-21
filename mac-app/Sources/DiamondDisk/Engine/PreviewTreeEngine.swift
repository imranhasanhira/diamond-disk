import Foundation
import CScannerCore

/// Read-only synthetic tree synthesized from live-preview buckets so every visualization can
/// render a progressively growing scan through the exact same layout code paths.
/// Node ids: `0` = virtual root, `1` = scan root, `2 + i` = bucket `i`.
public final class PreviewTreeEngine: ScannerEngineProtocol {
    private let rootName: String
    private var nodes: [UInt32: ScanNodeItem] = [:]
    private var children: [UInt32: [UInt32]] = [:]

    public init(buckets: [LivePreviewBucket], rootName: String) {
        self.rootName = rootName
        var rootKids: [UInt32] = []
        var total: UInt64 = 0
        for (i, b) in buckets.enumerated() {
            let id = UInt32(2 + i)
            let parent: UInt32
            if b.depth == 1 {
                parent = 1
                rootKids.append(id)
                total &+= b.bytes
            } else {
                parent = UInt32(2 + max(0, b.parentIndex))
                children[parent, default: []].append(id)
            }
            nodes[id] = ScanNodeItem(id: id, sizeBytes: b.bytes, parentId: parent, flags: UInt16(DD_FLAG_DIR), name: b.name)
        }
        let order: (UInt32, UInt32) -> Bool = { [nodes] a, c in
            let sa = nodes[a]?.sizeBytes ?? 0
            let sc = nodes[c]?.sizeBytes ?? 0
            return sa != sc ? sa > sc : a < c
        }
        children[1] = rootKids.sorted(by: order)
        for key in Array(children.keys) where key != 1 {
            children[key] = children[key]?.sorted(by: order)
        }
        nodes[0] = ScanNodeItem(id: 0, sizeBytes: total, parentId: .max, flags: UInt16(DD_FLAG_DIR | DD_FLAG_VIRTUAL), name: "/")
        nodes[1] = ScanNodeItem(id: 1, sizeBytes: total, parentId: 0, flags: UInt16(DD_FLAG_DIR), name: rootName)
        children[0] = [1]
    }

    public var rootNodeId: UInt32 { 1 }

    public func pollProgress() -> ScanProgressSnapshot { ScanProgressSnapshot(state: .running) }
    public func cancel() {}
    public func getChildCount(parentId: UInt32, includeHidden: Bool) -> Int { children[parentId]?.count ?? 0 }
    public func getChildren(parentId: UInt32, offset: UInt32, limit: UInt32, includeHidden: Bool) -> [ScanNodeItem] {
        let all = (children[parentId] ?? []).compactMap { nodes[$0] }
        let s = min(Int(offset), all.count)
        let e = min(s + Int(limit), all.count)
        return Array(all[s..<e])
    }
    public func getNodeName(nodeId: UInt32) -> String { nodes[nodeId]?.name ?? "" }
    public func getFullPath(nodeId: UInt32) -> String { nodes[nodeId]?.name ?? "" }
    public func getNodeSummary(nodeId: UInt32) -> ScanNodeSummary? {
        guard let n = nodes[nodeId] else { return nil }
        return ScanNodeSummary(allocatedBytes: n.sizeBytes, itemCount: UInt32(children[nodeId]?.count ?? 1), parentId: n.parentId, flags: n.flags)
    }
    public func search(query: String, minSize: UInt64, requiredFlags: UInt16, includeHidden: Bool, maxResults: UInt32) -> [UInt32] { [] }
    public func markDeleted(nodeId: UInt32) -> Bool { false }
    public func rescanNode(nodeId: UInt32) -> Bool { false }
    public func getDeniedNodes(offset: UInt32, limit: UInt32) -> [UInt32] { [] }
}
