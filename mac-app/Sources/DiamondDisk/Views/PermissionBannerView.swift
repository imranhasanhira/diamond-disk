import SwiftUI
import AppKit

/// Screen 10: Conditional top banner and popover listing unreadable/permission-denied paths.
public struct PermissionBannerView: View {
    public let deniedCount: Int
    public let engine: ScannerEngineProtocol
    public let onGrantFDA: () -> Void
    public let onRescanAdmin: () -> Void

    @State private var showPopover = false

    public init(
        deniedCount: Int,
        engine: ScannerEngineProtocol,
        onGrantFDA: @escaping () -> Void,
        onRescanAdmin: @escaping () -> Void
    ) {
        self.deniedCount = deniedCount
        self.engine = engine
        self.onGrantFDA = onGrantFDA
        self.onRescanAdmin = onRescanAdmin
    }

    public var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
            Text("\(deniedCount) protected folder\(deniedCount == 1 ? "" : "s") could not be scanned")
                .font(.callout)
            Spacer()
            Button("View Paths") {
                showPopover.toggle()
            }
            .popover(isPresented: $showPopover) {
                PermissionDeniedPopover(
                    deniedCount: deniedCount,
                    engine: engine,
                    onGrantFDA: onGrantFDA,
                    onRescanAdmin: onRescanAdmin
                )
            }
            Button("Grant FDA", action: onGrantFDA)
            Button("Admin", action: onRescanAdmin)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Color.orange.opacity(0.12))
    }
}

public struct PermissionDeniedPopover: View {
    public let deniedCount: Int
    public let engine: ScannerEngineProtocol
    public let onGrantFDA: () -> Void
    public let onRescanAdmin: () -> Void

    private var paths: [String] {
        let ids = engine.getDeniedNodes(offset: 0, limit: 100)
        return ids.map { engine.getFullPath(nodeId: $0) }
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("\(deniedCount) Protected Folders Skipped")
                .font(.headline)
            ScrollView {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(paths, id: \.self) { path in
                        HStack {
                            Text(path)
                                .font(.caption.monospaced())
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Spacer()
                            Button("Copy") {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(path, forType: .string)
                            }
                            .controlSize(.small)
                            Button("Reveal") {
                                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
                            }
                            .controlSize(.small)
                        }
                    }
                }
            }
            .frame(maxHeight: 220)
            Divider()
            HStack {
                Button("Grant Full Disk Access", action: onGrantFDA)
                Spacer()
                Button("Admin", action: onRescanAdmin)
            }
        }
        .padding(14)
        .frame(width: 440)
    }
}
