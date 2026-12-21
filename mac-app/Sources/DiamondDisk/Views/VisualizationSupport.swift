import SwiftUI

/// Single-slot memo so layouts are recomputed only when their inputs change (not on every hover).
public final class LayoutMemo<Value> {
    private var key: String = ""
    private var value: Value?
    public init() {}

    public func get(key newKey: String, build: () -> Value) -> Value {
        if let v = value, newKey == key { return v }
        let v = build()
        key = newKey
        value = v
        return v
    }

    public func reset() {
        key = ""
        value = nil
    }
}

public enum LabelFit {
    /// Middle-truncates `name` to roughly `maxChars` characters (`first…last`).
    public static func middle(_ name: String, maxChars: Int) -> String {
        guard maxChars >= 3 else { return "" }
        let chars = Array(name)
        if chars.count <= maxChars { return name }
        let keep = maxChars - 1
        let head = (keep + 1) / 2
        let tail = keep / 2
        return String(chars.prefix(head)) + "…" + String(chars.suffix(tail))
    }

    /// Approximate character budget for a label of `width` points at `fontSize`.
    public static func charBudget(width: CGFloat, fontSize: CGFloat = 10) -> Int {
        max(0, Int(width / (fontSize * 0.58)))
    }
}

/// Callbacks shared by every visualization canvas.
public struct VizCallbacks {
    public var onDrillDown: (UInt32) -> Void
    public var onGoUp: () -> Void
    public var onClickAggregate: (Int) -> Void
    public var onClickHiddenSpace: () -> Void

    public init(
        onDrillDown: @escaping (UInt32) -> Void,
        onGoUp: @escaping () -> Void,
        onClickAggregate: @escaping (Int) -> Void,
        onClickHiddenSpace: @escaping () -> Void
    ) {
        self.onDrillDown = onDrillDown
        self.onGoUp = onGoUp
        self.onClickAggregate = onClickAggregate
        self.onClickHiddenSpace = onClickHiddenSpace
    }
}

/// Bottom-left hover capsule shared by all visualizations.
struct VizHoverBar: View {
    let name: String
    let sizeText: String
    let fraction: Double

    var body: some View {
        HStack(spacing: 8) {
            Text(name).fontWeight(.semibold).lineLimit(1).truncationMode(.middle)
            Text("·").foregroundStyle(.secondary)
            Text(sizeText).monospacedDigit()
            Text("(\(String(format: "%.1f%%", fraction * 100.0)))").foregroundStyle(.secondary)
        }
        .font(.caption)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(Capsule().fill(.ultraThinMaterial))
        .padding(12)
    }
}

/// Empty-state ring for 0-byte folders.
func drawEmptyState(_ ctx: GraphicsContext, size: CGSize) {
    let c = CGPoint(x: size.width * 0.5, y: size.height * 0.5)
    let r = min(size.width, size.height) * 0.46
    var ring = Path()
    ring.addArc(center: c, radius: r * 0.55, startAngle: .zero, endAngle: .radians(.pi * 2), clockwise: false)
    ctx.stroke(ring, with: .color(.secondary.opacity(0.25)), lineWidth: r * 0.18)
}
