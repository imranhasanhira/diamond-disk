import Foundation
import CoreGraphics

public struct PackedCircle: Identifiable, Equatable {
    public let id: String
    public let nodeId: UInt32
    public let name: String
    public let sizeBytes: UInt64
    /// Center and radius in unit space (root circle is centered at the origin with radius 1).
    public var cx: Double
    public var cy: Double
    public var r: Double
    public let depth: Int // 0 = current root enclosure, 1..3 = nested
    public let colorIndex: Int
    public let isAggregate: Bool
    public let isVirtual: Bool
    public let isDir: Bool
    public let firstAggregatedRowIndex: Int?
    public let parentFraction: Double
}

/// Deterministic front-chain sibling packing (Wang et al. / D3 `packSiblings`).
public enum CirclePack {
    public struct C {
        public var x: Double, y: Double, r: Double
        public init(x: Double = 0, y: Double = 0, r: Double) { self.x = x; self.y = y; self.r = r }
    }

    private static func place(_ b: C, _ a: C, _ c: inout C) {
        let dx = b.x - a.x, dy = b.y - a.y
        let d2 = dx * dx + dy * dy
        if d2 > 0 {
            var a2 = a.r + c.r; a2 *= a2
            var b2 = b.r + c.r; b2 *= b2
            if a2 > b2 {
                let x = (d2 + b2 - a2) / (2 * d2)
                let y = max(0, b2 / d2 - x * x).squareRoot()
                c.x = b.x - x * dx - y * dy
                c.y = b.y - x * dy + y * dx
            } else {
                let x = (d2 + a2 - b2) / (2 * d2)
                let y = max(0, a2 / d2 - x * x).squareRoot()
                c.x = a.x + x * dx - y * dy
                c.y = a.y + x * dy + y * dx
            }
        } else {
            c.x = a.x + c.r
            c.y = a.y
        }
    }

    private static func intersects(_ a: C, _ b: C) -> Bool {
        let dr = a.r + b.r - 1e-9
        let dx = b.x - a.x, dy = b.y - a.y
        return dr > 0 && dr * dr > dx * dx + dy * dy
    }

    /// Smallest-ish circle enclosing all `cs` (deterministic Bădoiu–Clarkson iteration).
    public static func enclosing(_ cs: [C]) -> (x: Double, y: Double, r: Double) {
        guard !cs.isEmpty else { return (0, 0, 0) }
        if cs.count == 1 { return (cs[0].x, cs[0].y, cs[0].r) }
        var cx = 0.0, cy = 0.0, wsum = 0.0
        for c in cs { cx += c.x * c.r; cy += c.y * c.r; wsum += c.r }
        cx /= max(wsum, 1e-12); cy /= max(wsum, 1e-12)
        for k in 0..<120 {
            var far = 0
            var best = -Double.infinity
            for (i, c) in cs.enumerated() {
                let d = hypot(c.x - cx, c.y - cy) + c.r
                if d > best { best = d; far = i }
            }
            let t = 1.0 / Double(k + 2)
            cx += (cs[far].x - cx) * t
            cy += (cs[far].y - cy) * t
        }
        var r = 0.0
        for c in cs { r = max(r, hypot(c.x - cx, c.y - cy) + c.r) }
        return (cx, cy, r)
    }

    /// Packs `circles` (positions are overwritten) and returns the enclosing radius;
    /// afterwards the enclosing circle is centered at the origin.
    @discardableResult
    public static func packSiblings(_ circles: inout [C]) -> Double {
        let n = circles.count
        if n == 0 { return 0 }
        circles[0].x = 0; circles[0].y = 0
        if n == 1 { return circles[0].r }
        circles[0].x = -circles[1].r
        circles[1].x = circles[0].r
        circles[1].y = 0
        if n == 2 { return circles[0].r + circles[1].r }

        var c2 = circles[2]
        place(circles[1], circles[0], &c2)
        circles[2] = c2

        var next = [Int](repeating: 0, count: n)
        var prev = [Int](repeating: 0, count: n)
        var a = 0, b = 1
        let c0 = 2
        next[a] = c0; prev[c0] = b
        next[b] = a;  prev[a] = c0
        next[c0] = b; prev[b] = a

        func score(_ node: Int) -> Double {
            let ca = circles[node], cb = circles[next[node]]
            let ab = ca.r + cb.r
            guard ab > 0 else { return 0 }
            let dx = (ca.x * cb.r + cb.x * ca.r) / ab
            let dy = (ca.y * cb.r + cb.y * ca.r) / ab
            return dx * dx + dy * dy
        }

        var i = 3
        var guardCount = 0
        outer: while i < n {
            guardCount += 1
            if guardCount > n * n + 1000 { break } // safety net: never loop forever
            var ci = circles[i]
            place(circles[a], circles[b], &ci)
            circles[i] = ci
            var j = next[b], k = prev[a]
            var sj = circles[b].r, sk = circles[a].r
            repeat {
                if sj <= sk {
                    if intersects(circles[j], circles[i]) {
                        b = j; next[a] = b; prev[b] = a
                        continue outer
                    }
                    sj += circles[j].r; j = next[j]
                } else {
                    if intersects(circles[k], circles[i]) {
                        a = k; next[a] = b; prev[b] = a
                        continue outer
                    }
                    sk += circles[k].r; k = prev[k]
                }
            } while j != next[k]

            prev[i] = a; next[i] = b
            next[a] = i; prev[b] = i
            b = i
            var aa = score(a)
            var cur = next[b]
            while cur != b {
                let s = score(cur)
                if s < aa { a = cur; aa = s }
                cur = next[cur]
            }
            b = next[a]
            i += 1
        }

        let enc = enclosing(circles)
        for idx in 0..<n {
            circles[idx].x -= enc.x
            circles[idx].y -= enc.y
        }
        return enc.r
    }
}

/// Nested circle packing (≤ 3 levels) of the current root's top children.
public struct CirclePackingLayout {
    public static let maxTopChildren = 40
    public static let maxNestedChildren = 14
    public static let maxExpandedTop = 12
    public static let maxExpandedSecond = 6

    public let rootNodeId: UInt32
    public let rootName: String
    public let rootSizeBytes: UInt64
    /// Parents precede their children (draw order); element 0 is the root enclosure.
    public let circles: [PackedCircle]

    private final class Node {
        var item: ScanNodeItem?
        var name: String
        var nodeId: UInt32
        var size: UInt64
        var r: Double
        var x = 0.0, y = 0.0
        var kids: [Node] = []
        var isAggregate = false
        var firstRow: Int?
        var colorIndex = 0
        var fraction = 0.0
        init(item: ScanNodeItem?, name: String, nodeId: UInt32, size: UInt64, r: Double) {
            self.item = item; self.name = name; self.nodeId = nodeId; self.size = size; self.r = r
        }
    }

    public init(engine: ScannerEngineProtocol, rootId: UInt32, includeHidden: Bool) {
        self.rootNodeId = rootId
        self.rootName = engine.getNodeName(nodeId: rootId)
        let total = engine.getNodeSummary(nodeId: rootId)?.allocatedBytes ?? 0
        self.rootSizeBytes = total
        guard total > 0 else {
            self.circles = []
            return
        }

        let unit = Double(total)
        let pad = 0.012

        // Packs `kids` of `parent` into `parentNode.kids` and returns the enclosing radius.
        func build(parent: Node, parentSize: UInt64, depth: Int, baseColor: Int) {
            let cap = depth == 1 ? Self.maxTopChildren : Self.maxNestedChildren
            let fetched = engine.getChildren(parentId: parent.nodeId, offset: 0, limit: UInt32(cap), includeHidden: includeHidden)
            var nodes: [Node] = []
            var shownBytes: UInt64 = 0
            for (idx, k) in fetched.enumerated() where k.sizeBytes > 0 {
                let n = Node(item: k, name: k.name, nodeId: k.id, size: k.sizeBytes, r: (Double(k.sizeBytes) / unit).squareRoot())
                n.colorIndex = depth == 1 ? idx : baseColor
                n.fraction = Double(k.sizeBytes) / Double(max(1, parentSize))
                shownBytes += k.sizeBytes
                nodes.append(n)
            }
            let totalKids = engine.getChildCount(parentId: parent.nodeId, includeHidden: includeHidden)
            let restBytes = parentSize > shownBytes ? parentSize - shownBytes : 0
            let restCount = max(0, totalKids - nodes.count)
            if restBytes > 0 && restCount > 0 {
                let agg = Node(item: nil, name: "Smaller items (\(restCount))", nodeId: parent.nodeId, size: restBytes, r: (Double(restBytes) / unit).squareRoot())
                agg.isAggregate = true
                agg.firstRow = nodes.count
                agg.colorIndex = baseColor
                agg.fraction = Double(restBytes) / Double(max(1, parentSize))
                nodes.append(agg)
            }
            guard !nodes.isEmpty else { return }

            // Recursively size expandable directories first (largest few only).
            var expanded = 0
            let expandLimit = depth == 1 ? Self.maxExpandedTop : Self.maxExpandedSecond
            if depth < 3 {
                for n in nodes where !n.isAggregate {
                    guard let it = n.item, it.isDir, !it.isVirtual, expanded < expandLimit else { continue }
                    expanded += 1
                    build(parent: n, parentSize: n.size, depth: depth + 1, baseColor: n.colorIndex)
                }
            }

            var cs = nodes.map { CirclePack.C(r: $0.r + pad) }
            let enclosingR = CirclePack.packSiblings(&cs)
            for (i, n) in nodes.enumerated() {
                n.x = cs[i].x; n.y = cs[i].y
                n.r = cs[i].r - pad
            }
            parent.kids = nodes
            // A directory with expanded children becomes at least as large as its enclosure.
            parent.r = max(parent.r, enclosingR + pad)
        }

        let root = Node(item: nil, name: rootName, nodeId: rootId, size: total, r: 1)
        root.r = 0
        build(parent: root, parentSize: total, depth: 1, baseColor: 0)
        let rootR = max(root.r, 1e-9)
        let scale = 1.0 / rootR

        var out: [PackedCircle] = [
            PackedCircle(
                id: "root-\(rootId)", nodeId: rootId, name: rootName, sizeBytes: total,
                cx: 0, cy: 0, r: 1, depth: 0, colorIndex: 0, isAggregate: false, isVirtual: false,
                isDir: true, firstAggregatedRowIndex: nil, parentFraction: 1
            )
        ]

        func emit(_ node: Node, parentX: Double, parentY: Double, depth: Int) {
            for k in node.kids {
                let ax = parentX + k.x * scale
                let ay = parentY + k.y * scale
                let it = k.item
                out.append(PackedCircle(
                    id: k.isAggregate ? "\(depth)-agg-\(node.nodeId)" : "\(depth)-\(k.nodeId)",
                    nodeId: k.nodeId, name: k.name, sizeBytes: k.size,
                    cx: ax, cy: ay, r: k.r * scale, depth: depth, colorIndex: k.colorIndex,
                    isAggregate: k.isAggregate, isVirtual: k.isAggregate || (it?.isVirtual ?? false),
                    isDir: it?.isDir ?? false, firstAggregatedRowIndex: k.firstRow, parentFraction: k.fraction
                ))
                if !k.kids.isEmpty {
                    emit(k, parentX: ax, parentY: ay, depth: depth + 1)
                }
            }
        }
        // `scale` is applied cumulatively through absolute coordinates; child offsets are relative
        // to the parent's center in the *same* local units, so convert with the global scale.
        emit(root, parentX: 0, parentY: 0, depth: 1)
        self.circles = out
    }

    /// Deepest circle containing the point (unit space); falls back to the root enclosure.
    public func hitTest(x: Double, y: Double) -> PackedCircle? {
        var best: PackedCircle?
        for c in circles {
            let dx = x - c.cx, dy = y - c.cy
            if abs(dx) > c.r || abs(dy) > c.r { continue } // bounding-box pruning
            if dx * dx + dy * dy <= c.r * c.r {
                if best == nil || c.depth >= best!.depth { best = c }
            }
        }
        return best
    }
}
