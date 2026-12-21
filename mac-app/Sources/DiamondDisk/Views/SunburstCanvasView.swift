import SwiftUI

/// Color palettes supporting Vibrant, Pastel, High-Contrast, and Colorblind-Safe modes.
public enum SunburstColors {
    public static func color(for arc: SunburstArc, palette: SunburstPaletteKind) -> Color {
        color(index: arc.colorIndex, depth: arc.depth, isAggregate: arc.isAggregate, isVirtual: arc.isVirtual, palette: palette)
    }

    public static func color(index: Int, depth: Int, isAggregate: Bool, isVirtual: Bool, palette: SunburstPaletteKind) -> Color {
        if isAggregate {
            return Color.gray.opacity(0.45)
        }
        if isVirtual {
            return Color.purple.opacity(0.55)
        }
        let basePalette: [Color]
        switch palette {
        case .vibrant:
            basePalette = [
                Color(red: 0.13, green: 0.83, blue: 0.93),
                Color(red: 0.23, green: 0.51, blue: 0.96),
                Color(red: 0.55, green: 0.36, blue: 0.96),
                Color(red: 0.20, green: 0.83, blue: 0.60),
                Color(red: 0.98, green: 0.58, blue: 0.20),
                Color(red: 0.95, green: 0.34, blue: 0.52),
            ]
        case .pastel:
            basePalette = [
                Color(red: 0.56, green: 0.85, blue: 0.92),
                Color(red: 0.61, green: 0.74, blue: 0.97),
                Color(red: 0.76, green: 0.67, blue: 0.97),
                Color(red: 0.59, green: 0.89, blue: 0.76),
                Color(red: 0.99, green: 0.79, blue: 0.58),
                Color(red: 0.97, green: 0.65, blue: 0.74),
            ]
        case .highContrast:
            basePalette = [
                Color(red: 0.00, green: 0.90, blue: 1.00),
                Color(red: 0.10, green: 0.45, blue: 1.00),
                Color(red: 0.95, green: 0.80, blue: 0.05),
                Color(red: 0.15, green: 0.90, blue: 0.35),
                Color(red: 1.00, green: 0.35, blue: 0.10),
                Color(red: 0.95, green: 0.15, blue: 0.70),
            ]
        case .colorblindSafe:
            // Okabe-Ito colorblind-safe palette
            basePalette = [
                Color(red: 0.00, green: 0.45, blue: 0.70),
                Color(red: 0.90, green: 0.62, blue: 0.00),
                Color(red: 0.34, green: 0.71, blue: 0.91),
                Color(red: 0.00, green: 0.62, blue: 0.45),
                Color(red: 0.94, green: 0.89, blue: 0.26),
                Color(red: 0.80, green: 0.47, blue: 0.65),
            ]
        }
        let base = basePalette[abs(index) % basePalette.count]
        let fade = max(0.45, 1.0 - Double(max(0, depth - 1)) * 0.12)
        return base.opacity(fade)
    }
}

/// 120Hz hardware-accelerated radial Sunburst (Metal-backed `Canvas`) with a split center disk:
/// top 1/3 = `↑ Up`, bottom 2/3 = current folder name & size.
public struct SunburstCanvasView: View {
    public let layout: SunburstLayout
    public let palette: SunburstPaletteKind
    public let formatBytes: (UInt64) -> String
    @Binding public var hoveredNodeId: UInt32?
    @Binding public var selectedNodeId: UInt32?
    public var canGoUp: Bool
    public var onDrillDown: (UInt32) -> Void
    public var onGoUp: () -> Void
    public var onClickAggregate: (Int) -> Void
    public var onClickHiddenSpace: () -> Void

    @State private var hoveredArc: SunburstArc?
    @State private var hoverZone: SunburstHitResult = .none

    public init(
        layout: SunburstLayout,
        palette: SunburstPaletteKind,
        formatBytes: @escaping (UInt64) -> String,
        hoveredNodeId: Binding<UInt32?>,
        selectedNodeId: Binding<UInt32?>,
        canGoUp: Bool,
        onDrillDown: @escaping (UInt32) -> Void,
        onGoUp: @escaping () -> Void,
        onClickAggregate: @escaping (Int) -> Void,
        onClickHiddenSpace: @escaping () -> Void
    ) {
        self.layout = layout
        self.palette = palette
        self.formatBytes = formatBytes
        self._hoveredNodeId = hoveredNodeId
        self._selectedNodeId = selectedNodeId
        self.canGoUp = canGoUp
        self.onDrillDown = onDrillDown
        self.onGoUp = onGoUp
        self.onClickAggregate = onClickAggregate
        self.onClickHiddenSpace = onClickHiddenSpace
    }

    public var body: some View {
        GeometryReader { geo in
            let maxR = min(geo.size.width, geo.size.height) * 0.46
            let center = CGPoint(x: geo.size.width * 0.5, y: geo.size.height * 0.5)
            let centerR = maxR * CGFloat(SunburstLayout.centerRadius)

            ZStack(alignment: .bottomLeading) {
                // `Canvas` is already Metal-backed; no `.drawingGroup()` (avoids Retina offscreen textures).
                Canvas { ctx, sz in
                    let c = CGPoint(x: sz.width * 0.5, y: sz.height * 0.5)
                    let rMax = min(sz.width, sz.height) * 0.46
                    let cR = rMax * CGFloat(SunburstLayout.centerRadius)

                    if layout.arcs.isEmpty {
                        drawEmptyState(ctx, size: sz)
                    }

                    for arc in layout.arcs {
                        let inner = CGFloat(arc.innerRadius) * rMax
                        let outer = CGFloat(arc.outerRadius) * rMax
                        let isHighlighted = (hoveredNodeId == arc.nodeId && !arc.isAggregate) || (selectedNodeId == arc.nodeId && !arc.isAggregate)
                        var path = Path()
                        path.addArc(center: c, radius: outer, startAngle: .radians(arc.startAngle), endAngle: .radians(arc.endAngle), clockwise: false)
                        path.addArc(center: c, radius: inner, startAngle: .radians(arc.endAngle), endAngle: .radians(arc.startAngle), clockwise: true)
                        path.closeSubpath()

                        let fill = SunburstColors.color(for: arc, palette: palette)
                        ctx.fill(path, with: .color(fill))
                        ctx.stroke(path, with: .color(isHighlighted ? .white : Color.black.opacity(0.18)), lineWidth: isHighlighted ? 1.8 : 0.7)

                        // Radial label for sufficiently wide arcs (> 18°)
                        let sweep = arc.endAngle - arc.startAngle
                        if sweep > 0.31 && (outer - inner) > 18 && arc.depth <= 3 {
                            let midAngle = (arc.startAngle + arc.endAngle) * 0.5
                            let midR = (inner + outer) * 0.5
                            let lx = c.x + cos(midAngle) * midR
                            let ly = c.y + sin(midAngle) * midR
                            let label = LabelFit.middle(arc.name, maxChars: 12)
                            ctx.draw(
                                Text(label).font(.system(size: 10, weight: .medium)).foregroundColor(.white),
                                at: CGPoint(x: lx, y: ly)
                            )
                        }
                    }

                    // Center disk: split 1/3 Up cap + 2/3 info.
                    let disk = Path(ellipseIn: CGRect(x: c.x - cR, y: c.y - cR, width: cR * 2, height: cR * 2))
                    ctx.fill(disk, with: .color(Color(nsColor: .windowBackgroundColor)))
                    let splitY = c.y - cR / 3
                    let halfChord = (cR * cR - (cR / 3) * (cR / 3)).squareRoot()

                    if hoverZone == .centerUp && canGoUp {
                        var layer = ctx
                        layer.clip(to: disk)
                        layer.fill(Path(CGRect(x: c.x - cR, y: c.y - cR, width: cR * 2, height: cR * 2 / 3)), with: .color(Color.accentColor.opacity(0.28)))
                    } else if hoverZone == .centerInfo {
                        var layer = ctx
                        layer.clip(to: disk)
                        layer.fill(Path(CGRect(x: c.x - cR, y: splitY, width: cR * 2, height: cR * 4 / 3)), with: .color(Color.primary.opacity(0.07)))
                    }
                    ctx.stroke(disk, with: .color(Color.primary.opacity(0.25)), lineWidth: 1)
                    var sep = Path()
                    sep.move(to: CGPoint(x: c.x - halfChord, y: splitY))
                    sep.addLine(to: CGPoint(x: c.x + halfChord, y: splitY))
                    ctx.stroke(sep, with: .color(Color.primary.opacity(0.18)), lineWidth: 1)

                    // Up zone content (always visible; dimmed to 30% at the scan root).
                    var upCtx = ctx
                    upCtx.opacity = canGoUp ? 1.0 : 0.3
                    let upY = c.y - cR * 0.62
                    upCtx.draw(
                        Text("\(Image(systemName: "arrow.up")) Up").font(.system(size: max(9, cR * 0.2), weight: .semibold)).foregroundColor(.primary),
                        at: CGPoint(x: c.x, y: upY)
                    )
                }

                // Center info text (bottom 2/3), constrained inside the circle.
                VStack(spacing: 2) {
                    Text(layout.rootName.isEmpty ? "/" : URL(fileURLWithPath: layout.rootName).lastPathComponent)
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Text(formatBytes(layout.rootSizeBytes))
                        .font(.system(size: 12, weight: .bold).monospacedDigit())
                        .lineLimit(1)
                }
                .frame(width: centerR * 1.6)
                .position(x: center.x, y: center.y + centerR / 3 + centerR * 0.12)
                .allowsHitTesting(false)

                // Bottom-left hover bar
                if let arc = hoveredArc {
                    VizHoverBar(name: arc.name, sizeText: formatBytes(arc.sizeBytes), fraction: arc.parentFraction)
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case .active(let pt):
                    let hit = layout.hitTest(point: pt, center: center, maxRadius: maxR)
                    hoverZone = hit
                    switch hit {
                    case .centerUp, .centerInfo, .none:
                        hoveredArc = nil
                        hoveredNodeId = nil
                    case .arc(let arc):
                        hoveredArc = arc
                        hoveredNodeId = arc.isAggregate ? nil : arc.nodeId
                    }
                case .ended:
                    hoverZone = .none
                    hoveredArc = nil
                    hoveredNodeId = nil
                }
            }
            .simultaneousGesture(SpatialTapGesture(count: 1).onEnded { v in
                let hit = layout.hitTest(point: v.location, center: center, maxRadius: maxR)
                switch hit {
                case .centerUp:
                    if canGoUp { onGoUp() }
                case .centerInfo:
                    selectedNodeId = layout.rootNodeId
                case .arc(let arc):
                    if arc.isAggregate, let row = arc.firstAggregatedRowIndex {
                        onClickAggregate(row)
                    } else if arc.isVirtual && arc.name == "Hidden Space" {
                        onClickHiddenSpace()
                    } else if arc.isDir {
                        onDrillDown(arc.nodeId)
                    } else {
                        selectedNodeId = arc.nodeId
                    }
                case .none:
                    break
                }
            })
        }
        .accessibilityLabel("Sunburst disk usage chart for \(layout.rootName)")
        .accessibilityValue("\(layout.arcs.count) segments totaling \(formatBytes(layout.rootSizeBytes))")
    }
}
