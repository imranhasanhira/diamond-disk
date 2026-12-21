import SwiftUI

/// Five-level icicle chart (current root bar on top; clicking it navigates up).
public struct IcicleCanvasView: View {
    public let engine: ScannerEngineProtocol
    public let rootId: UInt32
    public let includeHidden: Bool
    public let dataToken: Int
    public let canGoUp: Bool
    public let palette: SunburstPaletteKind
    public let formatBytes: (UInt64) -> String
    @Binding public var hoveredNodeId: UInt32?
    @Binding public var selectedNodeId: UInt32?
    public let callbacks: VizCallbacks

    @State private var memo = LayoutMemo<IcicleLayout>()
    @State private var hovered: IcicleCell?

    public var body: some View {
        GeometryReader { geo in
            let size = geo.size
            let key = "\(ObjectIdentifier(engine))-\(rootId)-\(includeHidden)-\(dataToken)-\(Int(size.width))"
            let layout = memo.get(key: key) {
                IcicleLayout(engine: engine, rootId: rootId, includeHidden: includeHidden, width: Double(size.width))
            }
            ZStack(alignment: .bottomLeading) {
                Canvas { ctx, sz in
                    if layout.rootSizeBytes == 0 {
                        drawEmptyState(ctx, size: sz)
                        return
                    }
                    let rowH = sz.height / CGFloat(IcicleLayout.levelCount)
                    for (lvl, row) in layout.levels.enumerated() {
                        for cell in row {
                            let rect = CGRect(x: cell.x0, y: CGFloat(lvl) * rowH, width: cell.width, height: rowH).insetBy(dx: 0.5, dy: 0.5)
                            let isHot = !cell.isAggregate && (hoveredNodeId == cell.nodeId || selectedNodeId == cell.nodeId)
                            let path = Path(rect)
                            if lvl == 0 {
                                ctx.fill(path, with: .color(Color.secondary.opacity(canGoUp ? 0.22 : 0.12)))
                            } else {
                                ctx.fill(path, with: .color(SunburstColors.color(index: cell.colorIndex, depth: lvl, isAggregate: cell.isAggregate, isVirtual: cell.isVirtual, palette: palette)))
                            }
                            ctx.stroke(path, with: .color(isHot ? .white : Color.black.opacity(0.22)), lineWidth: isHot ? 1.8 : 0.6)
                            if rect.width > 44 {
                                var text = LabelFit.middle(cell.name, maxChars: LabelFit.charBudget(width: rect.width - 8))
                                if lvl == 0 { text = (canGoUp ? "↑ " : "") + text }
                                if !text.isEmpty {
                                    ctx.draw(
                                        Text(text).font(.system(size: 10, weight: .medium)).foregroundColor(.white),
                                        at: CGPoint(x: rect.minX + 5, y: rect.minY + 4), anchor: .topLeading
                                    )
                                    if rowH > 34 && rect.width > 64 {
                                        ctx.draw(
                                            Text(formatBytes(cell.sizeBytes)).font(.system(size: 9).monospacedDigit()).foregroundColor(.white.opacity(0.8)),
                                            at: CGPoint(x: rect.minX + 5, y: rect.minY + 18), anchor: .topLeading
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
                if let h = hovered {
                    VizHoverBar(name: h.name, sizeText: formatBytes(h.sizeBytes), fraction: h.parentFraction)
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case .active(let pt):
                    let hit = layout.hitTest(x: Double(pt.x), y: Double(pt.y), height: Double(size.height))
                    hovered = hit
                    hoveredNodeId = (hit == nil || hit!.isAggregate || hit!.level == 0) ? nil : hit!.nodeId
                case .ended:
                    hovered = nil
                    hoveredNodeId = nil
                }
            }
            .simultaneousGesture(SpatialTapGesture(count: 1).onEnded { v in
                guard let c = layout.hitTest(x: Double(v.location.x), y: Double(v.location.y), height: Double(size.height)) else { return }
                if c.level == 0 {
                    if canGoUp { callbacks.onGoUp() } else { selectedNodeId = c.nodeId }
                } else if c.isAggregate, let row = c.firstAggregatedRowIndex {
                    callbacks.onClickAggregate(row)
                } else if c.isVirtual && c.name == "Hidden Space" {
                    callbacks.onClickHiddenSpace()
                } else if c.isDir {
                    callbacks.onDrillDown(c.nodeId)
                } else {
                    selectedNodeId = c.nodeId
                }
            })
        }
        .accessibilityLabel("Icicle disk usage chart")
    }
}
