import SwiftUI

/// Copy for the visualization footer. Scan-time counts come from progress counters,
/// never from the live-preview tree, whose item count is only the bucket count.
public enum ScanFooterCopy {
    public static func scanning(files: UInt64, bytes: UInt64, formatBytes: (UInt64) -> String) -> String {
        "\(files.formatted()) files · \(formatBytes(bytes))"
    }

    public static func folder(items: UInt32, bytes: UInt64, formatBytes: (UInt64) -> String) -> String {
        "\(items.formatted()) items · \(formatBytes(bytes))"
    }

    public static func selected(name: String?, bytes: UInt64?, formatBytes: (UInt64) -> String) -> String {
        guard let name, let bytes else { return "—" }
        return "\(name) · \(formatBytes(bytes))"
    }
}

/// Fixed-height (28 pt) bar docked under the visualization.
public struct VisualizationSummaryBar: View {
    public let engine: ScannerEngineProtocol
    public let currentRootId: UInt32
    public let scanRootId: UInt32
    public let selectedNodeId: UInt32?
    public let dataToken: Int
    public let isScanning: Bool
    public let filesScanned: UInt64
    public let bytesScanned: UInt64
    public let formatBytes: (UInt64) -> String
    public let onGoUp: () -> Void

    public static let height: CGFloat = 28

    private var canGoUp: Bool { !isScanning && currentRootId != scanRootId }

    public var body: some View {
        _ = dataToken
        return HStack(spacing: 10) {
            Button(action: onGoUp) {
                Label("Up", systemImage: "arrow.up")
                    .labelStyle(.titleAndIcon)
                    .font(.caption.weight(.medium))
            }
            .buttonStyle(.borderless)
            .disabled(!canGoUp)
            .help("Go up one level (Cmd+Up)")

            Divider().frame(height: 14)

            if isScanning {
                Text("Scanned:").font(.caption).foregroundStyle(.secondary)
                Text(ScanFooterCopy.scanning(files: filesScanned, bytes: bytesScanned, formatBytes: formatBytes))
                    .font(.caption.monospacedDigit())
            } else {
                let cur = engine.getNodeSummary(nodeId: currentRootId)
                let total = engine.getNodeSummary(nodeId: scanRootId)
                Text("Current:").font(.caption).foregroundStyle(.secondary)
                Text(cur.map { ScanFooterCopy.folder(items: $0.itemCount, bytes: $0.allocatedBytes, formatBytes: formatBytes) } ?? "—")
                    .font(.caption.monospacedDigit())

                Divider().frame(height: 14)

                Text("Selected:").font(.caption).foregroundStyle(.secondary)
                Text(selectedText)
                    .font(.caption.monospacedDigit())
                    .lineLimit(1)
                    .truncationMode(.middle)

                Divider().frame(height: 14)

                Text("Total:").font(.caption).foregroundStyle(.secondary)
                Text(total.map { ScanFooterCopy.folder(items: $0.itemCount, bytes: $0.allocatedBytes, formatBytes: formatBytes) } ?? "—")
                    .font(.caption.monospacedDigit())
            }

            Spacer(minLength: 0)
        }
        .lineLimit(1)
        .padding(.horizontal, 10)
        .frame(height: Self.height)
        .background(.bar)
        .overlay(alignment: .top) { Divider() }
    }

    private var selectedText: String {
        guard let id = selectedNodeId else {
            return ScanFooterCopy.selected(name: nil, bytes: nil, formatBytes: formatBytes)
        }
        let name = engine.getNodeName(nodeId: id)
        let bytes = engine.getNodeSummary(nodeId: id)?.allocatedBytes
        if name.isEmpty || bytes == nil {
            return ScanFooterCopy.selected(name: nil, bytes: nil, formatBytes: formatBytes)
        }
        return ScanFooterCopy.selected(name: name, bytes: bytes, formatBytes: formatBytes)
    }
}
