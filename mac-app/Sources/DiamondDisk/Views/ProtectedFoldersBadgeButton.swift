import SwiftUI
import AppKit

/// Compact toolbar badge (`⚠` + superscript count) that replaces the full-width permission banner.
public struct ProtectedFoldersBadgeButton: View {
    public let deniedCount: Int
    public let skippedFolders: [String]
    public let engine: ScannerEngineProtocol
    public var onGrantFDA: () -> Void
    public var onScanAsAdmin: () -> Void

    @State private var showPopover = false

    private var visible: Bool { deniedCount > 0 || !skippedFolders.isEmpty }
    private var badgeText: String {
        let n = deniedCount + skippedFolders.count
        return n > 999 ? "999+" : "\(n)"
    }

    public var body: some View {
        Button {
            if visible { showPopover.toggle() }
        } label: {
            ZStack(alignment: .topTrailing) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.orange)
                    .font(.system(size: 13, weight: .semibold))
                if visible {
                    Text(badgeText)
                        .font(.system(size: 8, weight: .bold).monospacedDigit())
                        .padding(.horizontal, 3)
                        .padding(.vertical, 1)
                        .background(Capsule().fill(Color.orange))
                        .foregroundStyle(.white)
                        .offset(x: 8, y: -7)
                }
            }
            .frame(width: 34, height: 24)
        }
        .buttonStyle(.plain)
        .opacity(visible ? 1 : 0)
        .allowsHitTesting(visible)
        .help(visible ? "\(deniedCount + skippedFolders.count) protected folders could not be scanned" : "")
        .popover(isPresented: $showPopover, arrowEdge: .bottom) {
            ProtectedFoldersPopover(
                deniedCount: deniedCount,
                skippedFolders: skippedFolders,
                engine: engine,
                onGrantFDA: {
                    showPopover = false
                    onGrantFDA()
                },
                onScanAsAdmin: {
                    showPopover = false
                    onScanAsAdmin()
                }
            )
        }
        .frame(width: 34, height: 24)
    }
}

private struct ProtectedFoldersPopover: View {
    let deniedCount: Int
    let skippedFolders: [String]
    let engine: ScannerEngineProtocol
    var onGrantFDA: () -> Void
    var onScanAsAdmin: () -> Void

    private var deniedPaths: [String] {
        let ids = engine.getDeniedNodes(offset: 0, limit: 500)
        return ids.map { engine.getFullPath(nodeId: $0) }.filter { !$0.isEmpty }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("\(deniedCount) protected folders could not be scanned")
                .font(.headline)
            if !skippedFolders.isEmpty {
                Text("Skipped (Limited Access)")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                ForEach(skippedFolders, id: \.self) { path in
                    pathRow(path)
                }
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(deniedPaths, id: \.self) { path in
                        pathRow(path)
                    }
                }
            }
            .frame(maxHeight: 220)
            HStack {
                Button("Grant Full Disk Access", action: onGrantFDA)
                Button("Scan as Administrator", action: onScanAsAdmin)
            }
        }
        .padding(14)
        .frame(width: 420)
    }

    private func pathRow(_ path: String) -> some View {
        HStack(spacing: 6) {
            Text(path).font(.caption.monospaced()).lineLimit(1).truncationMode(.middle)
            Spacer(minLength: 4)
            Button("Copy") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(path, forType: .string)
            }
            .controlSize(.mini)
            Button("Reveal") {
                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
            }
            .controlSize(.mini)
        }
    }
}
