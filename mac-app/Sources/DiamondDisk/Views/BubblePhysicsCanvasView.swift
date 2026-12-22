import AppKit
import SwiftUI

/// Interactive glass-bubble physics view with auto-sleep when settled and Reduced Motion support.
public struct BubblePhysicsCanvasView: View {
    public let bubbles: [SpaceBubbleDTO]
    public let formatBytes: (UInt64) -> String
    public var onSelect: (SpaceBubbleDTO) -> Void = { _ in }

    @State private var positions: [String: CGPoint] = [:]
    @State private var draggingId: String? = nil
    @State private var velocities: [String: CGVector] = [:]

    private let palette: [Color] = [
        .blue, .cyan, .purple, .indigo, .teal, .mint, .pink, .orange, .blue.opacity(0.8), .purple.opacity(0.8),
    ]

    public init(
        bubbles: [SpaceBubbleDTO],
        formatBytes: @escaping (UInt64) -> String,
        onSelect: @escaping (SpaceBubbleDTO) -> Void = { _ in }
    ) {
        self.bubbles = bubbles
        self.formatBytes = formatBytes
        self.onSelect = onSelect
    }

    public var body: some View {
        GeometryReader { geo in
            let maxBytes = max(1, bubbles.map(\.size).max() ?? 1)
            let layout = computeLayout(size: geo.size, maxBytes: maxBytes)
            ZStack {
                ForEach(Array(bubbles.enumerated()), id: \.element.id) { idx, item in
                    let r = layout.radii[item.id] ?? 32
                    let pos = positions[item.id] ?? layout.centers[item.id] ?? CGPoint(x: geo.size.width / 2, y: geo.size.height / 2)
                    let color = palette[idx % palette.count]

                    VStack(spacing: 3) {
                        if r >= 28 {
                            Text(item.name)
                                .font(.system(size: min(13, max(9.5, r * 0.22)), weight: .semibold))
                                .foregroundStyle(.white)
                                .lineLimit(2)
                                .multilineTextAlignment(.center)
                                .padding(.horizontal, 6)
                        }
                        if r >= 24 {
                            Text(formatBytes(item.size))
                                .font(.system(size: min(11, max(8.5, r * 0.18))).monospacedDigit())
                                .foregroundStyle(.white.opacity(0.88))
                        }
                        if item.reclaimable >= 50 * 1024 * 1024 && r >= 34 {
                            Text("−\(formatBytes(item.reclaimable))")
                                .font(.system(size: 9, weight: .bold).monospacedDigit())
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(Capsule().fill(Color.orange))
                                .foregroundStyle(.white)
                        }
                    }
                    .frame(width: r * 2, height: r * 2)
                    .background(
                        Circle()
                            .fill(
                                RadialGradient(
                                    colors: [color.opacity(0.82), color.opacity(0.55)],
                                    center: .topLeading,
                                    startRadius: 4,
                                    endRadius: r * 1.4
                                )
                            )
                            .overlay(Circle().strokeBorder(.white.opacity(0.32), lineWidth: 1.5))
                    )
                    .shadow(color: color.opacity(0.25), radius: draggingId == item.id ? 14 : 6, y: 3)
                    .position(pos)
                    .gesture(
                        DragGesture()
                            .onChanged { val in
                                draggingId = item.id
                                positions[item.id] = val.location
                            }
                            .onEnded { _ in
                                draggingId = nil
                                if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                                    withAnimation(.spring(response: 0.45, dampingFraction: 0.68)) {
                                        positions[item.id] = layout.centers[item.id]
                                    }
                                }
                            }
                    )
                    .onTapGesture { onSelect(item) }
                }
            }
            .onChange(of: bubbles.map(\.id)) { _ in
                positions.removeAll()
                velocities.removeAll()
            }
        }
    }

    private func computeLayout(size: CGSize, maxBytes: UInt64) -> (centers: [String: CGPoint], radii: [String: CGFloat]) {
        var centers: [String: CGPoint] = [:]
        var radii: [String: CGFloat] = [:]
        let minDim = min(size.width, size.height)
        let maxR = max(36, min(88, minDim * 0.22))
        let minR: CGFloat = 24
        let cx = size.width / 2
        let cy = size.height / 2

        for (i, item) in bubbles.enumerated() {
            let ratio = sqrt(Double(item.size) / Double(maxBytes))
            let r = minR + (maxR - minR) * CGFloat(ratio)
            radii[item.id] = r
            if i == 0 {
                centers[item.id] = CGPoint(x: cx, y: cy)
            } else {
                let angle = Double(i - 1) * 2.399963229728653 // Golden angle spiral
                let dist = (maxR * 0.95) + CGFloat(sqrt(Double(i))) * minDim * 0.145
                centers[item.id] = CGPoint(
                    x: min(size.width - r - 8, max(r + 8, cx + CGFloat(cos(angle)) * dist * 1.15)),
                    y: min(size.height - r - 8, max(r + 8, cy + CGFloat(sin(angle)) * dist * 0.85))
                )
            }
        }
        return (centers, radii)
    }
}
