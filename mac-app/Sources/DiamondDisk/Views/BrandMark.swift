import SwiftUI
import AppKit

/// Vector DiamondDisk mark (sunburst ring + faceted diamond) adapting cleanly to Light/Dark Mode.
public struct DiamondDiskBrandMark: View {
    public var size: CGFloat = 32
    public init(size: CGFloat = 32) { self.size = size }

    public var body: some View {
        Canvas { ctx, sz in
            let cx = sz.width * 0.5
            let cy = sz.height * 0.5
            let r = min(sz.width, sz.height) * 0.41
            let lw = max(1.8, r * 0.24)
            let colors: [Color] = [
                Color(red: 0.13, green: 0.83, blue: 0.93),
                Color(red: 0.23, green: 0.51, blue: 0.96),
                Color(red: 0.55, green: 0.36, blue: 0.96),
                Color(red: 0.20, green: 0.83, blue: 0.60),
            ]
            let gap = 0.18
            for i in 0..<4 {
                let start = Angle.radians(Double(i) * (.pi / 2.0) + gap)
                let end = Angle.radians(Double(i + 1) * (.pi / 2.0) - gap)
                var arc = Path()
                arc.addArc(center: CGPoint(x: cx, y: cy), radius: r, startAngle: start, endAngle: end, clockwise: false)
                ctx.stroke(arc, with: .color(colors[i]), lineWidth: lw)
            }
            let d = min(sz.width, sz.height) * 0.23
            var topRight = Path()
            topRight.move(to: CGPoint(x: cx, y: cy - d))
            topRight.addLine(to: CGPoint(x: cx + d * 0.9, y: cy))
            topRight.addLine(to: CGPoint(x: cx, y: cy))
            topRight.closeSubpath()
            ctx.fill(topRight, with: .color(.white))

            var topLeft = Path()
            topLeft.move(to: CGPoint(x: cx, y: cy - d))
            topLeft.addLine(to: CGPoint(x: cx, y: cy))
            topLeft.addLine(to: CGPoint(x: cx - d * 0.9, y: cy))
            topLeft.closeSubpath()
            ctx.fill(topLeft, with: .color(Color(red: 0.73, green: 0.90, blue: 0.99)))

            var botLeft = Path()
            botLeft.move(to: CGPoint(x: cx - d * 0.9, y: cy))
            botLeft.addLine(to: CGPoint(x: cx, y: cy))
            botLeft.addLine(to: CGPoint(x: cx, y: cy + d))
            botLeft.closeSubpath()
            ctx.fill(botLeft, with: .color(Color(red: 0.22, green: 0.74, blue: 0.97)))

            var botRight = Path()
            botRight.move(to: CGPoint(x: cx, y: cy))
            botRight.addLine(to: CGPoint(x: cx + d * 0.9, y: cy))
            botRight.addLine(to: CGPoint(x: cx, y: cy + d))
            botRight.closeSubpath()
            ctx.fill(botRight, with: .color(Color(red: 0.01, green: 0.52, blue: 0.78)))
        }
        .frame(width: size, height: size)
        .accessibilityLabel("DiamondDisk Logo")
    }
}

/// Renders the dynamic Dock tile progress bar (cyan -> blue) and optional amber lock pip for Admin scans.
@MainActor
public enum DockTileHelper {
    public static func update(progress: Double?, isAdmin: Bool = false) {
        guard let dockTile = NSApp?.dockTile else { return }
        if progress == nil && !isAdmin {
            dockTile.contentView = nil
            dockTile.display()
            return
        }
        let view = NSView(frame: NSRect(x: 0, y: 0, width: 128, height: 128))
        let iconView = NSImageView(frame: view.bounds)
        iconView.image = NSApp.applicationIconImage
        view.addSubview(iconView)

        if let p = progress {
            let clamped = max(0.0, min(1.0, p))
            let barBg = NSView(frame: NSRect(x: 16, y: 12, width: 96, height: 10))
            barBg.wantsLayer = true
            barBg.layer?.backgroundColor = NSColor(white: 0.08, alpha: 0.85).cgColor
            barBg.layer?.cornerRadius = 5
            view.addSubview(barBg)

            let barFill = NSView(frame: NSRect(x: 18, y: 14, width: max(6, 92 * clamped), height: 6))
            barFill.wantsLayer = true
            barFill.layer?.cornerRadius = 3
            barFill.layer?.backgroundColor = NSColor(red: 0.13, green: 0.83, blue: 0.93, alpha: 1.0).cgColor
            view.addSubview(barFill)
        }

        if isAdmin {
            let pip = NSView(frame: NSRect(x: 92, y: 92, width: 24, height: 24))
            pip.wantsLayer = true
            pip.layer?.backgroundColor = NSColor(red: 0.96, green: 0.62, blue: 0.04, alpha: 1.0).cgColor
            pip.layer?.cornerRadius = 12
            view.addSubview(pip)
        }

        dockTile.contentView = view
        dockTile.display()
    }
}
