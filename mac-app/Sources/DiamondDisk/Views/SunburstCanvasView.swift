import SwiftUI

/// Color palettes supporting Vibrant, Pastel, High-Contrast, and Colorblind-Safe modes.
public enum SunburstColors {
    public static func color(for arc: SunburstArc, palette: SunburstPaletteKind) -> Color {
        if arc.isAggregate {
            return Color.gray.opacity(0.45)
        }
        if arc.isVirtual {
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
        let base = basePalette[abs(arc.colorIndex) % basePalette.count]
        let fade = max(0.45, 1.0 - Double(arc.depth - 1) * 0.12)
        return base.opacity(fade)
    }
}

/// 120Hz hardware-accelerated radial Sunburst view with Metal-backed `.drawingGroup()`,
/// smooth hover tooltips, and drill-down / zoom-out interactions.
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
    @State private var centerHovered: Bool = false
    @State private var hoverPoint: CGPoint = .zero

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

            ZStack(alignment: .bottomLeading) {
                Canvas { ctx, sz in
                    let c = CGPoint(x: sz.width * 0.5, y: sz.height * 0.5)
                    let rMax = min(sz.width, sz.height) * 0.46

                    if layout.arcs.isEmpty {
                        // Clean empty-state ring for 0-byte folders
                        var ring = Path()
                        ring.addArc(center: c, radius: rMax * 0.55, startAngle: .zero, endAngle: .radians(.pi * 2), clockwise: false)
                        ctx.stroke(ring, with: .color(.secondary.opacity(0.25)), lineWidth: rMax * 0.18)
                        return
                    }

                    for arc in layout.arcs {
                        let inner = CGFloat(arc.innerRadius) * rMax
                        let outer = CGFloat(arc.outerRadius) * rMax
                        let isHighlighted = (hoveredNodeId == arc.nodeId && !arc.isAggregate) || (selectedNodeId == arc.nodeId && !arc.isAggregate)
                        var path = Path()
                        path.addArc(center: c, radius: outer, startAngle: .radians(arc.startAngle), endAngle: .radians(arc.endAngle), clockwise: false)
                        path.addArc(center: c, radius: inner, startAngle: .radians(arc.endAngle), endAngle: .radians(arc.startAngle), clockwise: true)
                        path.closeSubpath()

                        var fill = SunburstColors.color(for: arc, palette: palette)
                        if isHighlighted { fill = fill.opacity(1.0) }
                        ctx.fill(path, with: .color(fill))
                        ctx.stroke(path, with: .color(isHighlighted ? .white : Color.black.opacity(0.18)), lineWidth: isHighlighted ? 1.8 : 0.7)

                        // Radial label for sufficiently wide arcs (> 18°)
                        let sweep = arc.endAngle - arc.startAngle
                        if sweep > 0.31 && (outer - inner) > 18 && arc.depth <= 3 {
                            let midAngle = (arc.startAngle + arc.endAngle) * 0.5
                            let midR = (inner + outer) * 0.5
                            let lx = c.x + cos(midAngle) * midR
                            let ly = c.y + sin(midAngle) * midR
                            let label = arc.name.count > 12 ? String(arc.name.prefix(11)) + "…" : arc.name
                            ctx.draw(
                                Text(label).font(.system(size: 10, weight: .medium)).foregroundColor(.white),
                                at: CGPoint(x: lx, y: ly)
                            )
                        }
                    }
                }
                .drawingGroup()
                .animation(.easeOut(duration: 0.22), value: layout.rootNodeId)

                // Center summary disk
                VStack(spacing: 3) {
                    if centerHovered && canGoUp {
                        Image(systemName: "arrow.uturn.backward")
                            .font(.system(size: 16, weight: .semibold))
                        Text("Up")
                            .font(.caption.weight(.medium))
                    } else {
                        Text(layout.rootName.isEmpty ? "/" : URL(fileURLWithPath: layout.rootName).lastPathComponent)
                            .font(.caption.weight(.semibold))
                            .lineLimit(1)
                            .truncationMode(.middle)
                        Text(formatBytes(layout.rootSizeBytes))
                            .font(.system(size: 12, weight: .bold).monospacedDigit())
                    }
                }
                .frame(width: maxR * CGFloat(SunburstLayout.centerRadius) * 1.85, height: maxR * CGFloat(SunburstLayout.centerRadius) * 1.85)
                .position(center)
                .allowsHitTesting(false)

                // Bottom-left hover bar
                if let arc = hoveredArc {
                    let pct = String(format: "%.1f%%", arc.parentFraction * 100.0)
                    HStack(spacing: 8) {
                        Text(arc.name).fontWeight(.semibold).lineLimit(1)
                        Text("·").foregroundStyle(.secondary)
                        Text(formatBytes(arc.sizeBytes)).monospacedDigit()
                        Text("(\(pct))").foregroundStyle(.secondary)
                    }
                    .font(.caption)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .background(Capsule().fill(.ultraThinMaterial))
                    .padding(12)
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case .active(let pt):
                    hoverPoint = pt
                    let hit = layout.hitTest(point: pt, center: center, maxRadius: maxR)
                    switch hit {
                    case .centerBack:
                        centerHovered = true
                        hoveredArc = nil
                        hoveredNodeId = nil
                    case .arc(let arc):
                        centerHovered = false
                        hoveredArc = arc
                        hoveredNodeId = arc.isAggregate ? nil : arc.nodeId
                    case .none:
                        centerHovered = false
                        hoveredArc = nil
                        hoveredNodeId = nil
                    }
                case .ended:
                    centerHovered = false
                    hoveredArc = nil
                    hoveredNodeId = nil
                }
            }
            .onTapGesture {
                let hit = layout.hitTest(point: hoverPoint, center: center, maxRadius: maxR)
                switch hit {
                case .centerBack:
                    if canGoUp { onGoUp() }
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
            }
        }
        .accessibilityLabel("Sunburst disk usage chart for \(layout.rootName)")
        .accessibilityValue("\(layout.arcs.count) segments totaling \(formatBytes(layout.rootSizeBytes))")
    }
}
