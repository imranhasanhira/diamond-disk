import Foundation
import CoreGraphics

public struct SunburstArc: Identifiable, Equatable {
    public let id: String
    public let nodeId: UInt32
    public let name: String
    public let sizeBytes: UInt64
    public let depth: Int // 1..=maxDepth
    public let startAngle: Double // radians
    public let endAngle: Double // radians
    public let innerRadius: Double // normalized 0..1
    public let outerRadius: Double // normalized 0..1
    public let colorIndex: Int
    public let isAggregate: Bool
    public let isVirtual: Bool
    public let isDir: Bool
    public let firstAggregatedRowIndex: Int?
    public let parentFraction: Double
}

public enum SunburstHitResult: Equatable {
    case none
    /// Top 1/3 of the center disk: `↑ Up`.
    case centerUp
    /// Bottom 2/3 of the center disk: current folder name & size.
    case centerInfo
    case arc(SunburstArc)
}

/// Pure, zero-NaN Sunburst layout engine with `< 1.2°` tail aggregation and fast polar hit-testing.
public struct SunburstLayout {
    public static let maxDepth: Int = 5
    public static let centerRadius: Double = 0.24
    public static let minSweepRadians: Double = (1.2 * Double.pi) / 180.0
    public static let maxChildrenPerDir: UInt32 = 256

    public let rootNodeId: UInt32
    public let rootName: String
    public let rootSizeBytes: UInt64
    public let arcs: [SunburstArc]
    public let rings: [[SunburstArc]] // indexed by depth-1

    public init(
        engine: ScannerEngineProtocol,
        rootId: UInt32,
        includeHidden: Bool,
        maxDepth: Int = SunburstLayout.maxDepth
    ) {
        self.rootNodeId = rootId
        self.rootName = engine.getNodeName(nodeId: rootId)
        let summary = engine.getNodeSummary(nodeId: rootId)
        let total = summary?.allocatedBytes ?? 0
        self.rootSizeBytes = total

        guard total > 0 else {
            self.arcs = []
            self.rings = Array(repeating: [], count: max(1, maxDepth))
            return
        }

        let ringWidth = (1.0 - Self.centerRadius) / Double(maxDepth)
        var builtArcs: [SunburstArc] = []
        var byRing: [[SunburstArc]] = Array(repeating: [], count: maxDepth)

        func recurse(parentId: UInt32, parentSize: UInt64, depth: Int, startA: Double, endA: Double, baseColor: Int) {
            if depth > maxDepth || parentSize == 0 { return }
            let sweep = endA - startA
            if sweep < Self.minSweepRadians * 0.5 { return }

            let kids = engine.getChildren(parentId: parentId, offset: 0, limit: Self.maxChildrenPerDir, includeHidden: includeHidden)
            if kids.isEmpty { return }

            let innerR = Self.centerRadius + Double(depth - 1) * ringWidth
            let outerR = innerR + ringWidth
            var cursor = startA
            var aggBytes: UInt64 = 0
            var aggCount: Int = 0
            var aggFirstRow: Int? = nil

            for (idx, child) in kids.enumerated() {
                if child.sizeBytes == 0 { continue }
                let frac = Double(child.sizeBytes) / Double(parentSize)
                let childSweep = sweep * frac
                if childSweep < Self.minSweepRadians {
                    if aggFirstRow == nil { aggFirstRow = idx }
                    aggBytes += child.sizeBytes
                    aggCount += 1
                    continue
                }
                let nextAngle = min(endA, cursor + childSweep)
                let colorIdx = (depth == 1) ? idx : baseColor
                let arc = SunburstArc(
                    id: "\(depth)-\(child.id)",
                    nodeId: child.id,
                    name: child.name,
                    sizeBytes: child.sizeBytes,
                    depth: depth,
                    startAngle: cursor,
                    endAngle: nextAngle,
                    innerRadius: innerR,
                    outerRadius: outerR,
                    colorIndex: colorIdx,
                    isAggregate: false,
                    isVirtual: child.isVirtual,
                    isDir: child.isDir,
                    firstAggregatedRowIndex: nil,
                    parentFraction: frac
                )
                builtArcs.append(arc)
                byRing[depth - 1].append(arc)

                if child.isDir && !child.isVirtual && depth < maxDepth {
                    recurse(parentId: child.id, parentSize: child.sizeBytes, depth: depth + 1, startA: cursor, endA: nextAngle, baseColor: colorIdx)
                }
                cursor = nextAngle
            }

            if aggCount > 0 && aggBytes > 0 && cursor < endA {
                let aggArc = SunburstArc(
                    id: "\(depth)-agg-\(parentId)",
                    nodeId: parentId,
                    name: "Smaller items (\(aggCount))",
                    sizeBytes: aggBytes,
                    depth: depth,
                    startAngle: cursor,
                    endAngle: endA,
                    innerRadius: innerR,
                    outerRadius: outerR,
                    colorIndex: baseColor,
                    isAggregate: true,
                    isVirtual: true,
                    isDir: false,
                    firstAggregatedRowIndex: aggFirstRow ?? 0,
                    parentFraction: Double(aggBytes) / Double(parentSize)
                )
                builtArcs.append(aggArc)
                byRing[depth - 1].append(aggArc)
            }
        }

        recurse(parentId: rootId, parentSize: total, depth: 1, startA: 0, endA: 2.0 * Double.pi, baseColor: 0)
        self.arcs = builtArcs
        self.rings = byRing
    }

    /// O(log K) polar coordinate hit-testing across all rings.
    public func hitTest(point: CGPoint, center: CGPoint, maxRadius: CGFloat) -> SunburstHitResult {
        guard maxRadius > 0 else { return .none }
        let dx = Double(point.x - center.x)
        let dy = Double(point.y - center.y)
        let r = hypot(dx, dy) / Double(maxRadius)
        if r <= Self.centerRadius {
            // Screen y grows downward: the cap above `centerY - R/3` is the Up zone.
            let centerR = Self.centerRadius * Double(maxRadius)
            return dy < -centerR / 3.0 ? .centerUp : .centerInfo
        }
        if r > 1.0 || rings.isEmpty {
            return .none
        }
        let ringWidth = (1.0 - Self.centerRadius) / Double(rings.count)
        let ringIdx = Int((r - Self.centerRadius) / ringWidth)
        guard ringIdx >= 0 && ringIdx < rings.count else { return .none }

        var angle = atan2(dy, dx)
        if angle < 0 { angle += 2.0 * Double.pi }

        let ring = rings[ringIdx]
        var lo = 0
        var hi = ring.count - 1
        while lo <= hi {
            let mid = (lo + hi) / 2
            let arc = ring[mid]
            if angle < arc.startAngle {
                hi = mid - 1
            } else if angle > arc.endAngle {
                lo = mid + 1
            } else {
                return .arc(arc)
            }
        }
        return .none
    }
}
