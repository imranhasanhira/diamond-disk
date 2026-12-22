import SwiftUI

/// Lightweight native ambient backdrop (0% idle CPU/GPU, zero shaders).
public struct AmbientBackgroundView: View {
    public let style: AmbientBackgroundStyle

    public init(style: AmbientBackgroundStyle) {
        self.style = style
    }

    public var body: some View {
        switch style {
        case .mist:
            LinearGradient(
                colors: [
                    Color.accentColor.opacity(0.05),
                    Color.clear,
                    Color.purple.opacity(0.04),
                ],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            .ignoresSafeArea()
        case .grid:
            Canvas { ctx, size in
                let step: CGFloat = 28
                let color = Color.primary.opacity(0.035)
                var path = Path()
                var x: CGFloat = 0
                while x <= size.width {
                    path.move(to: CGPoint(x: x, y: 0))
                    path.addLine(to: CGPoint(x: x, y: size.height))
                    x += step
                }
                var y: CGFloat = 0
                while y <= size.height {
                    path.move(to: CGPoint(x: 0, y: y))
                    path.addLine(to: CGPoint(x: size.width, y: y))
                    y += step
                }
                ctx.stroke(path, with: .color(color), lineWidth: 1)
            }
            .ignoresSafeArea()
        case .dots:
            Canvas { ctx, size in
                let step: CGFloat = 24
                let color = Color.primary.opacity(0.06)
                var y: CGFloat = 12
                while y < size.height {
                    var x: CGFloat = 12
                    while x < size.width {
                        ctx.fill(Path(ellipseIn: CGRect(x: x - 1, y: y - 1, width: 2, height: 2)), with: .color(color))
                        x += step
                    }
                    y += step
                }
            }
            .ignoresSafeArea()
        case .grain:
            Color.primary.opacity(0.015).ignoresSafeArea()
        }
    }
}
