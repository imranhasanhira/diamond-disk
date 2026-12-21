import Foundation
import CoreGraphics

public struct TreemapTile: Identifiable, Equatable {
    public let id: String
    public let nodeId: UInt32
    public let name: String
    public let sizeBytes: UInt64
    public let rect: CGRect
    public let depth: Int // 1 = top level, 2 = nested
    public let colorIndex: Int
    public let isAggregate: Bool
    public let isVirtual: Bool
    public let isDir: Bool
    /// `true` for the header strip of a folder that contains nested tiles.
    public let isHeader: Bool
    public let firstAggregatedRowIndex: Int?
    public let parentFraction: Double
}

/// Pure squarified-treemap math (Bruls, Huizing, van Wijk).
public enum Squarify {
    /// Lays out `sizes` (descending, all > 0) inside `rect`. Returns one rect per size, same order.
    /// Never produces NaN, negative, or out-of-bounds rectangles.
    public static func layout(sizes: [Double], in rect: CGRect) -> [CGRect] {
        let n = sizes.count
        guard n > 0, rect.width > 0, rect.height > 0 else {
            return Array(repeating: CGRect(x: rect.minX, y: rect.minY, width: 0, height: 0), count: n)
        }
        let total = sizes.reduce(0, +)
        guard total > 0, total.isFinite else {
            return Array(repeating: CGRect(x: rect.minX, y: rect.minY, width: 0, height: 0), count: n)
        }
        let scale = Double(rect.width * rect.height) / total
        var areas = [Double](repeating: 0, count: n)
        for i in 0..<n { areas[i] = sizes[i] * scale }

        var out = [CGRect](repeating: .zero, count: n)
        var x = Double(rect.minX), y = Double(rect.minY)
        var w = Double(rect.width), h = Double(rect.height)
        var start = 0

        while start < n {
            let shortSide = min(w, h)
            if shortSide <= 0 { // degenerate remainder: collapse onto the edge
                for i in start..<n { out[i] = CGRect(x: x, y: y, width: 0, height: 0) }
                break
            }
            // Greedily extend the row while the worst aspect ratio improves.
            var end = start + 1
            var rowSum = areas[start]
            var rowMin = areas[start], rowMax = areas[start]
            var best = worst(sum: rowSum, minA: rowMin, maxA: rowMax, side: shortSide)
            while end < n {
                let a = areas[end]
                let newSum = rowSum + a
                let newMin = min(rowMin, a), newMax = max(rowMax, a)
                let cand = worst(sum: newSum, minA: newMin, maxA: newMax, side: shortSide)
                if cand > best { break }
                best = cand; rowSum = newSum; rowMin = newMin; rowMax = newMax
                end += 1
            }
            // Place the row along the short side.
            let rowIsHorizontalStrip = w >= h // lay out vertically stacked items in a column on the left
            if rowIsHorizontalStrip {
                let colW = min(w, rowSum / h)
                var cy = y
                for i in start..<end {
                    let ih = rowSum > 0 ? h * areas[i] / rowSum : 0
                    out[i] = CGRect(x: x, y: cy, width: colW, height: ih)
                    cy += ih
                }
                x += colW; w -= colW
            } else {
                let rowH = min(h, rowSum / w)
                var cx = x
                for i in start..<end {
                    let iw = rowSum > 0 ? w * areas[i] / rowSum : 0
                    out[i] = CGRect(x: cx, y: y, width: iw, height: rowH)
                    cx += iw
                }
                y += rowH; h -= rowH
            }
            start = end
        }
        return out.map { r in
            let ix = max(Double(rect.minX), min(Double(rect.maxX), Double(r.minX)))
            let iy = max(Double(rect.minY), min(Double(rect.maxY), Double(r.minY)))
            let mx = max(ix, min(Double(rect.maxX), Double(r.maxX)))
            let my = max(iy, min(Double(rect.maxY), Double(r.maxY)))
            return CGRect(x: ix, y: iy, width: mx - ix, height: my - iy)
        }
    }

    @inline(__always)
    private static func worst(sum: Double, minA: Double, maxA: Double, side: Double) -> Double {
        let s2 = sum * sum
        let side2 = side * side
        guard minA > 0, s2 > 0 else { return .infinity }
        return max(side2 * maxA / s2, s2 / (side2 * minA))
    }
}

/// Squarified treemap over the top-K children of `rootId` with optional nested level.
public struct TreemapLayout {
    public static let maxTopChildren: UInt32 = 256
    public static let maxNestedChildren: UInt32 = 48
    public static let minTileSide: CGFloat = 12
    public static let headerHeight: CGFloat = 16

    public let rootNodeId: UInt32
    public let rootName: String
    public let rootSizeBytes: UInt64
    public let tiles: [TreemapTile]

    public init(
        engine: ScannerEngineProtocol,
        rootId: UInt32,
        includeHidden: Bool,
        size: CGSize,
        nested: Bool = true
    ) {
        self.rootNodeId = rootId
        self.rootName = engine.getNodeName(nodeId: rootId)
        let total = engine.getNodeSummary(nodeId: rootId)?.allocatedBytes ?? 0
        self.rootSizeBytes = total

        guard total > 0, size.width > 4, size.height > 4 else {
            self.tiles = []
            return
        }
        let bounds = CGRect(origin: .zero, size: size).insetBy(dx: 1, dy: 1)
        var out: [TreemapTile] = []
        let kids = engine.getChildren(parentId: rootId, offset: 0, limit: Self.maxTopChildren, includeHidden: includeHidden)
        Self.layoutLevel(
            engine: engine, parentId: rootId, parentSize: total, kids: kids, rect: bounds,
            depth: 1, baseColor: 0, includeHidden: includeHidden, nested: nested, out: &out
        )
        self.tiles = out
    }

    /// Lays out one level; slivers `< 12×12 pt` collapse into a "Smaller items (N)" tile.
    private static func layoutLevel(
        engine: ScannerEngineProtocol,
        parentId: UInt32,
        parentSize: UInt64,
        kids: [ScanNodeItem],
        rect: CGRect,
        depth: Int,
        baseColor: Int,
        includeHidden: Bool,
        nested: Bool,
        out: inout [TreemapTile]
    ) {
        guard rect.width > 1, rect.height > 1, parentSize > 0 else { return }
        let positive = kids.enumerated().filter { $0.element.sizeBytes > 0 }
        guard !positive.isEmpty else { return }

        let minArea = Double(minTileSide * minTileSide)
        let rectArea = Double(rect.width * rect.height)
        let shownTotal = positive.reduce(UInt64(0)) { $0 + $1.element.sizeBytes }
        // Bytes not covered by fetched kids (beyond top-K) are part of the aggregate.
        let unlisted = parentSize > shownTotal ? parentSize - shownTotal : 0
        let denom = Double(max(parentSize, shownTotal))

        var kept: [(offset: Int, element: ScanNodeItem)] = []
        var aggBytes: UInt64 = unlisted
        var aggCount = 0
        var aggFirstRow: Int?
        for entry in positive {
            let area = Double(entry.element.sizeBytes) / denom * rectArea
            if area < minArea {
                aggBytes += entry.element.sizeBytes
                aggCount += 1
                if aggFirstRow == nil { aggFirstRow = entry.offset }
            } else {
                kept.append(entry)
            }
        }
        if unlisted > 0 { aggCount += 1 }

        var sizes = kept.map { Double($0.element.sizeBytes) }
        var hasAgg = false
        if aggBytes > 0 && aggCount > 0 {
            sizes.append(Double(aggBytes))
            hasAgg = true
        }
        let rects = Squarify.layout(sizes: sizes, in: rect)

        for (i, entry) in kept.enumerated() {
            let child = entry.element
            let r = rects[i]
            let colorIdx = depth == 1 ? entry.offset : baseColor
            let canNest = nested && depth == 1 && child.isDir && !child.isVirtual
                && r.width > 90 && r.height > 60
            out.append(TreemapTile(
                id: "\(depth)-\(child.id)",
                nodeId: child.id, name: child.name, sizeBytes: child.sizeBytes, rect: r,
                depth: depth, colorIndex: colorIdx, isAggregate: false, isVirtual: child.isVirtual,
                isDir: child.isDir, isHeader: canNest, firstAggregatedRowIndex: nil,
                parentFraction: Double(child.sizeBytes) / denom
            ))
            if canNest {
                let inner = CGRect(
                    x: r.minX + 1, y: r.minY + headerHeight,
                    width: r.width - 2, height: r.height - headerHeight - 1
                )
                let sub = engine.getChildren(parentId: child.id, offset: 0, limit: maxNestedChildren, includeHidden: includeHidden)
                layoutLevel(
                    engine: engine, parentId: child.id, parentSize: child.sizeBytes, kids: sub, rect: inner,
                    depth: 2, baseColor: colorIdx, includeHidden: includeHidden, nested: false, out: &out
                )
            }
        }
        if hasAgg {
            let r = rects[kept.count]
            if r.width > 0.5 && r.height > 0.5 {
                out.append(TreemapTile(
                    id: "\(depth)-agg-\(parentId)",
                    nodeId: parentId, name: "Smaller items (\(aggCount))", sizeBytes: aggBytes, rect: r,
                    depth: depth, colorIndex: baseColor, isAggregate: true, isVirtual: true,
                    isDir: false, isHeader: false, firstAggregatedRowIndex: aggFirstRow ?? 0,
                    parentFraction: Double(aggBytes) / denom
                ))
            }
        }
    }

    /// Deepest tile containing `point` (nested tiles win over their folder's header tile).
    public func hitTest(point: CGPoint) -> TreemapTile? {
        var best: TreemapTile?
        for t in tiles where t.rect.contains(point) {
            if best == nil || t.depth >= best!.depth { best = t }
        }
        return best
    }
}
