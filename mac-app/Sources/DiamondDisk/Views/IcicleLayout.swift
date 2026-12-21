import Foundation
import CoreGraphics

public struct IcicleCell: Identifiable, Equatable {
    public let id: String
    public let nodeId: UInt32
    public let name: String
    public let sizeBytes: UInt64
    public let level: Int // 0 = current root bar
    public let x0: Double
    public let x1: Double
    public let colorIndex: Int
    public let isAggregate: Bool
    public let isVirtual: Bool
    public let isDir: Bool
    public let firstAggregatedRowIndex: Int?
    public let parentFraction: Double
    public var width: Double { x1 - x0 }
}

/// Five-level proportional icicle chart: current root bar on top, children stacked beneath.
public struct IcicleLayout {
    public static let childLevels = 5
    public static let levelCount = childLevels + 1
    public static let minCellWidth: Double = 4
    public static let maxChildrenPerCell: UInt32 = 64

    public let rootNodeId: UInt32
    public let rootName: String
    public let rootSizeBytes: UInt64
    /// Cells per level, each sorted ascending by `x0` for O(log K) hit-testing.
    public let levels: [[IcicleCell]]

    public init(engine: ScannerEngineProtocol, rootId: UInt32, includeHidden: Bool, width: Double) {
        self.rootNodeId = rootId
        self.rootName = engine.getNodeName(nodeId: rootId)
        let total = engine.getNodeSummary(nodeId: rootId)?.allocatedBytes ?? 0
        self.rootSizeBytes = total

        var byLevel = [[IcicleCell]](repeating: [], count: Self.levelCount)
        guard total > 0, width > 8 else {
            self.levels = byLevel
            return
        }
        byLevel[0] = [IcicleCell(
            id: "0-\(rootId)", nodeId: rootId, name: rootName, sizeBytes: total, level: 0, x0: 0, x1: width,
            colorIndex: 0, isAggregate: false, isVirtual: false, isDir: true,
            firstAggregatedRowIndex: nil, parentFraction: 1
        )]

        for level in 1...Self.childLevels {
            var next: [IcicleCell] = []
            for parent in byLevel[level - 1] where parent.isDir && !parent.isVirtual && !parent.isAggregate && parent.width >= 2 * Self.minCellWidth {
                let kids = engine.getChildren(parentId: parent.nodeId, offset: 0, limit: Self.maxChildrenPerCell, includeHidden: includeHidden)
                guard !kids.isEmpty else { continue }
                let psize = Double(max(parent.sizeBytes, 1))
                var cursor = parent.x0
                var shown: UInt64 = 0
                var aggBytes: UInt64 = 0
                var aggCount = 0
                var aggFirst: Int?
                for (idx, k) in kids.enumerated() where k.sizeBytes > 0 {
                    let w = parent.width * Double(k.sizeBytes) / psize
                    if w < Self.minCellWidth {
                        aggBytes += k.sizeBytes
                        aggCount += 1
                        if aggFirst == nil { aggFirst = idx }
                        continue
                    }
                    shown += k.sizeBytes
                    let color = level == 1 ? idx : parent.colorIndex
                    next.append(IcicleCell(
                        id: "\(level)-\(k.id)", nodeId: k.id, name: k.name, sizeBytes: k.sizeBytes, level: level,
                        x0: cursor, x1: min(parent.x1, cursor + w), colorIndex: color,
                        isAggregate: false, isVirtual: k.isVirtual, isDir: k.isDir,
                        firstAggregatedRowIndex: nil, parentFraction: Double(k.sizeBytes) / psize
                    ))
                    cursor += w
                }
                let rest = parent.sizeBytes > (shown + aggBytes) ? parent.sizeBytes - shown - aggBytes : 0
                let tailBytes = aggBytes + rest
                if tailBytes > 0 && parent.x1 - cursor >= Self.minCellWidth {
                    next.append(IcicleCell(
                        id: "\(level)-agg-\(parent.nodeId)", nodeId: parent.nodeId,
                        name: "Smaller items (\(max(aggCount, 1)))", sizeBytes: tailBytes, level: level,
                        x0: cursor, x1: parent.x1, colorIndex: parent.colorIndex,
                        isAggregate: true, isVirtual: true, isDir: false,
                        firstAggregatedRowIndex: aggFirst ?? kids.count, parentFraction: Double(tailBytes) / psize
                    ))
                }
            }
            byLevel[level] = next
            if next.isEmpty { break }
        }
        self.levels = byLevel
    }

    /// O(log K) hit-test: row from `y`, then binary search by `x`.
    public func hitTest(x: Double, y: Double, height: Double) -> IcicleCell? {
        guard height > 0, y >= 0, y < height else { return nil }
        let rowH = height / Double(Self.levelCount)
        let level = min(Self.levelCount - 1, Int(y / rowH))
        let row = levels[level]
        var lo = 0, hi = row.count - 1
        while lo <= hi {
            let mid = (lo + hi) / 2
            let c = row[mid]
            if x < c.x0 { hi = mid - 1 }
            else if x > c.x1 { lo = mid + 1 }
            else { return c }
        }
        return nil
    }
}
