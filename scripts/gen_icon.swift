import AppKit
import CoreGraphics
import Foundation

// Renders DiamondDisk AppIcon.iconset PNGs using CoreGraphics (no external deps).
let outDir = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "resources/AppIcon.iconset"
let fm = FileManager.default
try? fm.createDirectory(atPath: outDir, withIntermediateDirectories: true)

struct IconSpec {
    let filename: String
    let px: Int
    let simplified: Bool
}

let specs: [IconSpec] = [
    IconSpec(filename: "icon_16x16.png", px: 16, simplified: true),
    IconSpec(filename: "icon_16x16@2x.png", px: 32, simplified: true),
    IconSpec(filename: "icon_32x32.png", px: 32, simplified: true),
    IconSpec(filename: "icon_32x32@2x.png", px: 64, simplified: false),
    IconSpec(filename: "icon_128x128.png", px: 128, simplified: false),
    IconSpec(filename: "icon_128x128@2x.png", px: 256, simplified: false),
    IconSpec(filename: "icon_256x256.png", px: 256, simplified: false),
    IconSpec(filename: "icon_256x256@2x.png", px: 512, simplified: false),
    IconSpec(filename: "icon_512x512.png", px: 512, simplified: false),
    IconSpec(filename: "icon_512x512@2x.png", px: 1024, simplified: false),
]

func color(_ hex: UInt32, alpha: CGFloat = 1.0) -> CGColor {
    let r = CGFloat((hex >> 16) & 0xFF) / 255.0
    let g = CGFloat((hex >> 8) & 0xFF) / 255.0
    let b = CGFloat(hex & 0xFF) / 255.0
    return CGColor(colorSpace: CGColorSpaceCreateDeviceRGB(), components: [r, g, b, alpha])!
}

func renderIcon(_ spec: IconSpec) {
    let size = spec.px
    let fsize = CGFloat(size)
    let cs = CGColorSpaceCreateDeviceRGB()
    guard let ctx = CGContext(
        data: nil,
        width: size,
        height: size,
        bitsPerComponent: 8,
        bytesPerRow: 0,
        space: cs,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else { return }

    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)

    // macOS Big Sur+ squircle safe inset (~824/1024)
    let inset = fsize * (spec.simplified ? 0.04 : 0.097)
    let rect = CGRect(x: inset, y: inset, width: fsize - inset * 2, height: fsize - inset * 2)
    let cornerRadius = rect.width * 0.2237
    let squircle = CGPath(roundedRect: rect, cornerWidth: cornerRadius, cornerHeight: cornerRadius, transform: nil)

    // Subtle drop shadow for larger icons
    if !spec.simplified {
        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -fsize * 0.018), blur: fsize * 0.035, color: color(0x000000, alpha: 0.45))
        ctx.addPath(squircle)
        ctx.setFillColor(color(0x0F172A))
        ctx.fillPath()
        ctx.restoreGState()
    }

    // Clip to squircle and draw deep obsidian-slate radial gradient
    ctx.saveGState()
    ctx.addPath(squircle)
    ctx.clip()

    let bgColors = [color(0x1E293B), color(0x0F172A)] as CFArray
    if let bgGrad = CGGradient(colorsSpace: cs, colors: bgColors, locations: [0.0, 1.0]) {
        let center = CGPoint(x: fsize * 0.5, y: fsize * 0.55)
        ctx.drawRadialGradient(bgGrad, startCenter: center, startRadius: 0, endCenter: center, endRadius: rect.width * 0.72, options: [.drawsAfterEndLocation])
    }

    let cx = fsize * 0.5
    let cy = fsize * 0.5
    let arcPalette: [UInt32] = [0x22D3EE, 0x3B82F6, 0x8B5CF6, 0x34D399]

    if spec.simplified {
        // 4 bold solid arcs for small icons
        let r = rect.width * 0.31
        let lw = rect.width * 0.14
        let gap: CGFloat = 0.16
        for i in 0..<4 {
            let start = CGFloat(i) * (.pi / 2.0) + gap
            let end = CGFloat(i + 1) * (.pi / 2.0) - gap
            ctx.beginPath()
            ctx.addArc(center: CGPoint(x: cx, y: cy), radius: r, startAngle: start, endAngle: end, clockwise: false)
            ctx.setStrokeColor(color(arcPalette[i]))
            ctx.setLineWidth(lw)
            ctx.setLineCap(.butt)
            ctx.strokePath()
        }
    } else {
        // 3 concentric sunburst rings
        let rings: [(CGFloat, CGFloat, Int, CGFloat)] = [
            (0.36, 0.055, 8, 0.08),
            (0.285, 0.068, 6, 0.09),
            (0.21, 0.055, 4, 0.10),
        ]
        for (ringIdx, ring) in rings.enumerated() {
            let r = rect.width * ring.0
            let lw = rect.width * ring.1
            let segs = ring.2
            let gap = ring.3
            let step = (2.0 * .pi) / CGFloat(segs)
            for s in 0..<segs {
                let start = CGFloat(s) * step + gap * 0.5 + CGFloat(ringIdx) * 0.35
                let end = CGFloat(s + 1) * step - gap * 0.5 + CGFloat(ringIdx) * 0.35
                let hex = arcPalette[(s + ringIdx) % arcPalette.count]
                let alpha: CGFloat = ringIdx == 0 ? 0.65 : (ringIdx == 1 ? 0.92 : 1.0)
                ctx.beginPath()
                ctx.addArc(center: CGPoint(x: cx, y: cy), radius: r, startAngle: start, endAngle: end, clockwise: false)
                ctx.setStrokeColor(color(hex, alpha: alpha))
                ctx.setLineWidth(lw)
                ctx.setLineCap(.butt)
                ctx.strokePath()
            }
        }
    }

    // Center faceted diamond
    let dR = rect.width * (spec.simplified ? 0.21 : 0.155)
    let top = CGPoint(x: cx, y: cy + dR)
    let right = CGPoint(x: cx + dR * 0.92, y: cy + dR * 0.08)
    let bottom = CGPoint(x: cx, y: cy - dR * 1.05)
    let left = CGPoint(x: cx - dR * 0.92, y: cy + dR * 0.08)
    let mid = CGPoint(x: cx, y: cy + dR * 0.08)

    func fillPoly(_ pts: [CGPoint], _ hex: UInt32) {
        ctx.beginPath()
        ctx.move(to: pts[0])
        for p in pts.dropFirst() { ctx.addLine(to: p) }
        ctx.closePath()
        ctx.setFillColor(color(hex))
        ctx.fillPath()
    }

    fillPoly([top, right, mid], 0xFFFFFF)
    fillPoly([top, mid, left], 0xBAE6FD)
    fillPoly([left, mid, bottom], 0x38BDF8)
    fillPoly([mid, right, bottom], 0x0284C7)

    // Frosted top specular rim
    if !spec.simplified {
        ctx.addPath(squircle)
        ctx.setStrokeColor(color(0xFFFFFF, alpha: 0.22))
        ctx.setLineWidth(max(1.0, fsize * 0.004))
        ctx.strokePath()
    }

    ctx.restoreGState()

    guard let image = ctx.makeImage() else { return }
    let rep = NSBitmapImageRep(cgImage: image)
    guard let png = rep.representation(using: .png, properties: [:]) else { return }
    let path = (outDir as NSString).appendingPathComponent(spec.filename)
    try? png.write(to: URL(fileURLWithPath: path))
}

for spec in specs {
    renderIcon(spec)
}
print("Generated \(specs.count) icon PNGs in \(outDir)")
