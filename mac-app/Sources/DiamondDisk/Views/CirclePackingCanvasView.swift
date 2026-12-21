import SwiftUI

/// Nested circle-packing visualization with hover sync and click-to-drill.
public struct CirclePackingCanvasView: View {
    public let engine: ScannerEngineProtocol
    public let rootId: UInt32
    public let includeHidden: Bool
    public let dataToken: Int
    public let palette: SunburstPaletteKind
    public let formatBytes: (UInt64) -> String
    @Binding public var hoveredNodeId: UInt32?
    @Binding public var selectedNodeId: UInt32?
    public let callbacks: VizCallbacks

    @State private var memo = LayoutMemo<CirclePackingLayout>()
    @State private var hovered: PackedCircle?

    private func transform(_ size: CGSize) -> (center: CGPoint, radius: CGFloat) {
        (CGPoint(x: size.width / 2, y: size.height / 2), max(1, min(size.width, size.height) * 0.48))
    }

    public var body: some View {
        GeometryReader { geo in
            let key = "\(ObjectIdentifier(engine))-\(rootId)-\(includeHidden)-\(dataToken)"
            let layout = memo.get(key: key) {
                CirclePackingLayout(engine: engine, rootId: rootId, includeHidden: includeHidden)
            }
            let (center, radius) = transform(geo.size)

            ZStack(alignment: .bottomLeading) {
                Canvas { ctx, sz in
                    let (c, rad) = transform(sz)
                    if layout.circles.isEmpty {
                        drawEmptyState(ctx, size: sz)
                        return
                    }
                    for circle in layout.circles {
                        let r = CGFloat(circle.r) * rad
                        let rect = CGRect(x: c.x + CGFloat(circle.cx) * rad - r, y: c.y + CGFloat(circle.cy) * rad - r, width: r * 2, height: r * 2)
                        let path = Path(ellipseIn: rect)
                        let isHot = circle.depth > 0 && !circle.isAggregate && (hoveredNodeId == circle.nodeId || selectedNodeId == circle.nodeId)
                        if circle.depth == 0 {
                            ctx.fill(path, with: .color(Color.secondary.opacity(0.08)))
                            ctx.stroke(path, with: .color(Color.secondary.opacity(selectedNodeId == circle.nodeId ? 0.9 : 0.35)), lineWidth: selectedNodeId == circle.nodeId ? 2 : 1)
                            continue
                        }
                        let base = SunburstColors.color(index: circle.colorIndex, depth: circle.depth, isAggregate: circle.isAggregate, isVirtual: circle.isVirtual, palette: palette)
                        // Directories are translucent so nested children read clearly.
                        ctx.fill(path, with: .color(circle.isDir ? base.opacity(0.55) : base))
                        ctx.stroke(path, with: .color(isHot ? .white : Color.black.opacity(0.28)), lineWidth: isHot ? 2 : 0.7)
                        if r > 24 {
                            let label = LabelFit.middle(circle.name, maxChars: LabelFit.charBudget(width: r * 1.7))
                            if !label.isEmpty {
                                ctx.draw(
                                    Text(label).font(.system(size: 10, weight: .medium)).foregroundColor(.white),
                                    at: CGPoint(x: rect.midX, y: rect.midY)
                                )
                            }
                        }
                    }
                }
                if let h = hovered, h.depth > 0 {
                    VizHoverBar(name: h.name, sizeText: formatBytes(h.sizeBytes), fraction: h.parentFraction)
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case .active(let pt):
                    let hit = layout.hitTest(x: Double((pt.x - center.x) / radius), y: Double((pt.y - center.y) / radius))
                    hovered = hit
                    hoveredNodeId = (hit == nil || hit!.depth == 0 || hit!.isAggregate) ? nil : hit!.nodeId
                case .ended:
                    hovered = nil
                    hoveredNodeId = nil
                }
            }
            .simultaneousGesture(SpatialTapGesture(count: 1).onEnded { v in
                guard let c = layout.hitTest(x: Double((v.location.x - center.x) / radius), y: Double((v.location.y - center.y) / radius)) else { return }
                if c.depth == 0 {
                    // Negative space inside the enclosure keeps the current root selected.
                    selectedNodeId = c.nodeId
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
        .accessibilityLabel("Circle packing disk usage chart")
    }
}
