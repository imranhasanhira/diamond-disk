import SwiftUI
import AppKit

/// Actions available from any visualization's context menu.
public struct VizActions {
    public var onMarkForTrash: (UInt32) -> Void
    public var onInspect: (UInt32) -> Void
    public var onRescan: (UInt32) -> Void
    public var onQuickLook: () -> Void

    public init(
        onMarkForTrash: @escaping (UInt32) -> Void = { _ in },
        onInspect: @escaping (UInt32) -> Void = { _ in },
        onRescan: @escaping (UInt32) -> Void = { _ in },
        onQuickLook: @escaping () -> Void = {}
    ) {
        self.onMarkForTrash = onMarkForTrash
        self.onInspect = onInspect
        self.onRescan = onRescan
        self.onQuickLook = onQuickLook
    }
}

/// Hosts the active visualization (Sunburst / Treemap / Circle Packing / Icicle). Only the active
/// kind's geometry exists; switching drops the previous view (and its cached layout) immediately,
/// while `currentRootId`, hover and selection live outside and are preserved.
public struct VisualizationContainerView: View {
    public let kind: VisualizationKind
    public let engine: ScannerEngineProtocol
    public let rootId: UInt32
    public let includeHidden: Bool
    public let dataToken: Int
    public let palette: SunburstPaletteKind
    public let formatBytes: (UInt64) -> String
    public let canGoUp: Bool
    @Binding public var hoveredNodeId: UInt32?
    @Binding public var selectedNodeId: UInt32?
    public let callbacks: VizCallbacks
    public var actions: VizActions = VizActions()
    public var interactive: Bool = true

    public var body: some View {
        Group {
            switch kind {
            case .sunburst:
                SunburstHost(
                    engine: engine, rootId: rootId, includeHidden: includeHidden, dataToken: dataToken,
                    palette: palette, formatBytes: formatBytes, canGoUp: canGoUp,
                    hoveredNodeId: $hoveredNodeId, selectedNodeId: $selectedNodeId, callbacks: callbacks
                )
            case .treemap:
                TreemapCanvasView(
                    engine: engine, rootId: rootId, includeHidden: includeHidden, dataToken: dataToken,
                    palette: palette, formatBytes: formatBytes,
                    hoveredNodeId: $hoveredNodeId, selectedNodeId: $selectedNodeId, callbacks: callbacks
                )
            case .circlePacking:
                CirclePackingCanvasView(
                    engine: engine, rootId: rootId, includeHidden: includeHidden, dataToken: dataToken,
                    palette: palette, formatBytes: formatBytes,
                    hoveredNodeId: $hoveredNodeId, selectedNodeId: $selectedNodeId, callbacks: callbacks
                )
            case .icicle:
                IcicleCanvasView(
                    engine: engine, rootId: rootId, includeHidden: includeHidden, dataToken: dataToken,
                    canGoUp: canGoUp, palette: palette, formatBytes: formatBytes,
                    hoveredNodeId: $hoveredNodeId, selectedNodeId: $selectedNodeId, callbacks: callbacks
                )
            case .bubblePhysics:
                BubblePhysicsCanvasView(
                    bubbles: engine.getChildren(parentId: rootId, offset: 0, limit: 12, includeHidden: includeHidden).map { child in
                        let path = engine.getFullPath(nodeId: child.id)
                        return SpaceBubbleDTO(
                            name: child.name,
                            path: path,
                            size: child.sizeBytes,
                            kind: child.isDir ? "folder" : "file",
                            icon: child.isDir ? "folder" : "file",
                            reclaimable: CareEngine.reclaimableBytes(forPath: path)
                        )
                    },
                    formatBytes: formatBytes,
                    onSelect: { item in
                        if let match = engine.getChildren(parentId: rootId, offset: 0, limit: 12, includeHidden: includeHidden)
                            .first(where: { engine.getFullPath(nodeId: $0.id) == item.path }) {
                            if match.isDir {
                                callbacks.onDrillDown(match.id)
                            } else {
                                selectedNodeId = match.id
                            }
                        }
                    }
                )
            }
        }
        .modifier(VizInteractionModifier(
            interactive: interactive, engine: engine, hoveredNodeId: hoveredNodeId, actions: actions
        ))
    }
}

private struct SunburstHost: View {
    let engine: ScannerEngineProtocol
    let rootId: UInt32
    let includeHidden: Bool
    let dataToken: Int
    let palette: SunburstPaletteKind
    let formatBytes: (UInt64) -> String
    let canGoUp: Bool
    @Binding var hoveredNodeId: UInt32?
    @Binding var selectedNodeId: UInt32?
    let callbacks: VizCallbacks

    @State private var memo = LayoutMemo<SunburstLayout>()

    var body: some View {
        let layout = memo.get(key: "\(rootId)-\(includeHidden)-\(dataToken)") {
            SunburstLayout(engine: engine, rootId: rootId, includeHidden: includeHidden)
        }
        SunburstCanvasView(
            layout: layout, palette: palette, formatBytes: formatBytes,
            hoveredNodeId: $hoveredNodeId, selectedNodeId: $selectedNodeId, canGoUp: canGoUp,
            onDrillDown: callbacks.onDrillDown, onGoUp: callbacks.onGoUp,
            onClickAggregate: callbacks.onClickAggregate, onClickHiddenSpace: callbacks.onClickHiddenSpace
        )
    }
}

/// Right-click context menu + drag-to-Trash-Queue for the hovered segment.
private struct VizInteractionModifier: ViewModifier {
    let interactive: Bool
    let engine: ScannerEngineProtocol
    let hoveredNodeId: UInt32?
    let actions: VizActions

    func body(content: Content) -> some View {
        if interactive {
            content
                .contextMenu {
                    if let id = hoveredNodeId, let sum = engine.getNodeSummary(nodeId: id) {
                        Button("QuickLook") { actions.onQuickLook() }
                        Button("Reveal in Finder") {
                            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: engine.getFullPath(nodeId: id))])
                        }
                        Button("Copy Path") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(engine.getFullPath(nodeId: id), forType: .string)
                        }
                        Divider()
                        Button("Mark for Trash") { actions.onMarkForTrash(id) }
                        Button("Get Info") { actions.onInspect(id) }
                        if (sum.flags & UInt16(1 << 0)) != 0 {
                            Button("Rescan Folder") { actions.onRescan(id) }
                        }
                    }
                }
                .onDrag {
                    if let id = hoveredNodeId {
                        return NSItemProvider(object: "\(TrashQueueDrawerView.dragPrefix)\(id)" as NSString)
                    }
                    return NSItemProvider()
                }
        } else {
            content
        }
    }
}
