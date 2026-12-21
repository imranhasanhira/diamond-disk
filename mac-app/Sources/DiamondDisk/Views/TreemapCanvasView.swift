import SwiftUI

/// Metal-backed squarified treemap ("stock heatmap" style) with hover sync and drill-down.
public struct TreemapCanvasView: View {
    public let engine: ScannerEngineProtocol
    public let rootId: UInt32
    public let includeHidden: Bool
    public let dataToken: Int
    public let palette: SunburstPaletteKind
    public let formatBytes: (UInt64) -> String
    @Binding public var hoveredNodeId: UInt32?
    @Binding public var selectedNodeId: UInt32?
    public let callbacks: VizCallbacks

    @State private var memo = LayoutMemo<TreemapLayout>()
    @State private var hoveredTile: TreemapTile?

    public var body: some View {
        GeometryReader { geo in
            let size = geo.size
            let key = "\(ObjectIdentifier(engine))-\(rootId)-\(includeHidden)-\(dataToken)-\(Int(size.width))x\(Int(size.height))"
            let layout = memo.get(key: key) {
                TreemapLayout(engine: engine, rootId: rootId, includeHidden: includeHidden, size: size)
            }
            ZStack(alignment: .bottomLeading) {
                Canvas { ctx, sz in
                    if layout.tiles.isEmpty {
                        drawEmptyState(ctx, size: sz)
                        return
                    }
                    for t in layout.tiles {
                        draw(t, in: &ctx)
                    }
                }
                if let t = hoveredTile {
                    VizHoverBar(name: t.name, sizeText: formatBytes(t.sizeBytes), fraction: t.parentFraction)
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case .active(let pt):
                    let hit = layout.hitTest(point: pt)
                    hoveredTile = hit
                    hoveredNodeId = (hit?.isAggregate ?? true) ? nil : hit?.nodeId
                case .ended:
                    hoveredTile = nil
                    hoveredNodeId = nil
                }
            }
            .gesture(SpatialTapGesture(count: 2).onEnded { v in
                guard let t = layout.hitTest(point: v.location), !t.isAggregate else { return }
                if t.isDir && !t.isVirtual { callbacks.onDrillDown(t.nodeId) }
            })
            .simultaneousGesture(SpatialTapGesture(count: 1).onEnded { v in
                guard let t = layout.hitTest(point: v.location) else { return }
                if t.isAggregate, let row = t.firstAggregatedRowIndex {
                    callbacks.onClickAggregate(row)
                } else if t.isVirtual && t.name == "Hidden Space" {
                    callbacks.onClickHiddenSpace()
                } else if t.isHeader && v.location.y < t.rect.minY + TreemapLayout.headerHeight && t.isDir {
                    callbacks.onDrillDown(t.nodeId)
                } else {
                    selectedNodeId = t.nodeId
                }
            })
        }
        .accessibilityLabel("Treemap disk usage chart")
    }

    private func draw(_ t: TreemapTile, in ctx: inout GraphicsContext) {
        let isHot = !t.isAggregate && (hoveredNodeId == t.nodeId || selectedNodeId == t.nodeId)
        let base = SunburstColors.color(index: t.colorIndex, depth: t.depth, isAggregate: t.isAggregate, isVirtual: t.isVirtual, palette: palette)
        let rect = t.rect.insetBy(dx: 0.5, dy: 0.5)
        let path = Path(rect)

        if t.isHeader {
            ctx.fill(path, with: .color(base.opacity(0.28)))
            ctx.stroke(path, with: .color(Color.black.opacity(0.3)), lineWidth: 0.8)
            let chars = LabelFit.charBudget(width: rect.width - 8)
            let label = LabelFit.middle(t.name, maxChars: chars)
            if !label.isEmpty {
                ctx.draw(
                    Text(label).font(.system(size: 10, weight: .semibold)).foregroundColor(.white),
                    at: CGPoint(x: rect.minX + 5, y: rect.minY + 8), anchor: .leading
                )
            }
            if isHot { ctx.stroke(path, with: .color(.white), lineWidth: 1.8) }
            return
        }

        ctx.fill(path, with: .color(base))
        ctx.stroke(path, with: .color(isHot ? .white : Color.black.opacity(0.22)), lineWidth: isHot ? 1.8 : 0.6)
        if rect.width > 56 && rect.height > 26 {
            let chars = LabelFit.charBudget(width: rect.width - 8)
            let label = LabelFit.middle(t.name, maxChars: chars)
            if !label.isEmpty {
                ctx.draw(
                    Text(label).font(.system(size: 10, weight: .medium)).foregroundColor(.white),
                    at: CGPoint(x: rect.minX + 5, y: rect.minY + 4), anchor: .topLeading
                )
                if rect.height > 40 {
                    ctx.draw(
                        Text(formatBytes(t.sizeBytes)).font(.system(size: 9).monospacedDigit()).foregroundColor(.white.opacity(0.8)),
                        at: CGPoint(x: rect.minX + 5, y: rect.minY + 18), anchor: .topLeading
                    )
                }
            }
        }
    }
}
