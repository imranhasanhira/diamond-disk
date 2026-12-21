import SwiftUI

/// Fixed 30 pt header above the right pane (all of Tree / List / Icon): `↑ Up` + clickable ancestors.
public struct RightPaneHeaderBar: View {
    public let engine: ScannerEngineProtocol
    public let currentRootId: UInt32
    public let scanRootId: UInt32
    public let dataToken: Int
    public let onNavigate: (UInt32) -> Void
    public let onGoUp: () -> Void

    public static let height: CGFloat = 30

    private var canGoUp: Bool { currentRootId != scanRootId && currentRootId != 0 }

    /// Ancestor trail from the scan root down to the current folder.
    private var trail: [(id: UInt32, name: String)] {
        _ = dataToken
        var out: [(UInt32, String)] = []
        var cur = currentRootId
        var guardCount = 0
        while cur != .max && guardCount < 64 {
            let raw = engine.getNodeName(nodeId: cur)
            let display = raw == "/" || raw.isEmpty ? "/" : (URL(fileURLWithPath: raw).lastPathComponent.isEmpty ? raw : URL(fileURLWithPath: raw).lastPathComponent)
            out.append((cur, display))
            if cur == scanRootId || cur == 0 { break }
            cur = engine.getNodeSummary(nodeId: cur)?.parentId ?? .max
            guardCount += 1
        }
        return out.reversed()
    }

    public var body: some View {
        let crumbs = trail
        return HStack(spacing: 8) {
            Button(action: onGoUp) {
                Label("Up", systemImage: "arrow.up").font(.caption.weight(.medium))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .disabled(!canGoUp)
            .help("Go up one level (Cmd+Up / Delete)")

            HStack(spacing: 3) {
                ForEach(Array(displayCrumbs(crumbs).enumerated()), id: \.offset) { idx, crumb in
                    if idx > 0 {
                        Image(systemName: "chevron.right").font(.system(size: 8)).foregroundStyle(.tertiary)
                    }
                    if let id = crumb.id {
                        Button(crumb.name) { onNavigate(id) }
                            .buttonStyle(.plain)
                            .font(.caption.weight(id == currentRootId ? .semibold : .regular))
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .layoutPriority(id == currentRootId ? 1 : 0)
                    } else {
                        Text("…").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 8)
        .frame(height: Self.height)
        .background(.bar)
        .overlay(alignment: .bottom) { Divider() }
    }

    /// `Macintosh HD › … › Projects` — keeps the first crumb and the last two when the trail is long.
    private func displayCrumbs(_ crumbs: [(id: UInt32, name: String)]) -> [(id: UInt32?, name: String)] {
        if crumbs.count <= 4 { return crumbs.map { ($0.id, $0.name) } }
        var out: [(UInt32?, String)] = [(crumbs[0].id, crumbs[0].name), (nil, "…")]
        out.append(contentsOf: crumbs.suffix(2).map { ($0.id, $0.name) })
        return out
    }
}
