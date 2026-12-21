import SwiftUI
import AppKit
import UniformTypeIdentifiers

/// Finder-style icon grid browser view with native icons, sizes, hover/selection sync,
/// double-click drill-down, and context menu.
public struct FileIconGridView: View {
    public let engine: ScannerEngineProtocol
    public let rootNodeId: UInt32
    public let showHidden: Bool
    public let versionToken: Int
    public let sizeUnitMode: SizeUnitMode
    @Binding public var hoveredNodeId: UInt32?
    @Binding public var selectedNodeId: UInt32?
    public var onDrillDown: (UInt32) -> Void
    public var onClickHiddenSpace: () -> Void
    public var onAddToCollector: (ScanNodeItem) -> Void
    public var onInspect: (ScanNodeItem) -> Void
    public var onRescan: (UInt32) -> Void
    public var onQuickLook: () -> Void

    private let columns = [GridItem(.adaptive(minimum: 98, maximum: 120), spacing: 14)]

    private var items: [ScanNodeItem] {
        _ = versionToken
        return engine.getChildren(parentId: rootNodeId, offset: 0, limit: 500, includeHidden: showHidden)
    }

    public var body: some View {
        ScrollView {
            LazyVGrid(columns: columns, spacing: 16) {
                ForEach(items) { item in
                    let isSelected = selectedNodeId == item.id
                    VStack(spacing: 5) {
                        Image(nsImage: icon(for: item))
                            .resizable()
                            .aspectRatio(contentMode: .fit)
                            .frame(width: 48, height: 48)
                            .opacity(item.isHidden ? 0.65 : 1.0)
                        Text(item.name)
                            .font(.caption)
                            .lineLimit(2)
                            .multilineTextAlignment(.center)
                            .foregroundStyle(item.isPermDenied ? .orange : .primary)
                        Text(ByteFormatterHelper.format(item.sizeBytes, mode: sizeUnitMode))
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                    .padding(8)
                    .frame(maxWidth: .infinity)
                    .background(
                        RoundedRectangle(cornerRadius: 8)
                            .fill(isSelected ? Color.accentColor.opacity(0.22) : Color.clear)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 8)
                            .strokeBorder(isSelected ? Color.accentColor.opacity(0.6) : Color.clear, lineWidth: 1)
                    )
                    .contentShape(Rectangle())
                    .onHover { inside in
                        hoveredNodeId = inside ? item.id : (hoveredNodeId == item.id ? nil : hoveredNodeId)
                    }
                    .onTapGesture(count: 2) {
                        if item.isVirtual && item.name == "Hidden Space" {
                            onClickHiddenSpace()
                        } else if item.isDir {
                            onDrillDown(item.id)
                        } else {
                            onQuickLook()
                        }
                    }
                    .onTapGesture(count: 1) {
                        selectedNodeId = item.id
                        hoveredNodeId = item.id
                    }
                    .contextMenu {
                        Button("QuickLook") {
                            selectedNodeId = item.id
                            onQuickLook()
                        }
                        Button("Reveal in Finder") {
                            let path = engine.getFullPath(nodeId: item.id)
                            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
                        }
                        Button("Copy Path") {
                            let path = engine.getFullPath(nodeId: item.id)
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(path, forType: .string)
                        }
                        Divider()
                        Button("Add to Collector") { onAddToCollector(item) }
                        Button("Get Info") { onInspect(item) }
                        if item.isDir && !item.isVirtual {
                            Button("Rescan Folder") { onRescan(item.id) }
                        }
                    }
                }
            }
            .padding(14)
        }
    }

    private func icon(for item: ScanNodeItem) -> NSImage {
        if item.isVirtual {
            return NSImage(systemSymbolName: "circle.dotted", accessibilityDescription: nil) ?? NSImage()
        }
        if item.isDir && !item.isPackage {
            return NSWorkspace.shared.icon(for: .folder)
        }
        let ext = (item.name as NSString).pathExtension.lowercased()
        if let ut = UTType(filenameExtension: ext) {
            return NSWorkspace.shared.icon(for: ut)
        }
        return NSWorkspace.shared.icon(for: .data)
    }
}
