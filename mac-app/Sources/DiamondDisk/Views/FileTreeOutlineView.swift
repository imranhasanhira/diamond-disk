import SwiftUI
import AppKit
import UniformTypeIdentifiers

/// Boxed tree item wrapper for `NSOutlineView` reference identity.
final class OutlineNodeItem: NSObject {
    let item: ScanNodeItem
    var cachedChildren: [OutlineNodeItem]?
    var cachedChildCount: Int?

    init(item: ScanNodeItem) {
        self.item = item
    }
}

/// Expandable lazy `NSOutlineView` for full nested tree browsing on the right pane.
/// Children are fetched on-demand when a disclosure triangle is expanded, keeping memory flat
/// even on multi-million-file scans.
public struct FileTreeOutlineView: NSViewRepresentable {
    public let engine: ScannerEngineProtocol
    public let rootNodeId: UInt32
    public let showHidden: Bool
    public let versionToken: Int
    public let sizeUnitMode: SizeUnitMode
    public var truncationMode: FilenameTruncationMode = .middle
    @Binding public var hoveredNodeId: UInt32?
    @Binding public var selectedNodeId: UInt32?
    public var onDrillDown: (UInt32) -> Void
    public var onClickHiddenSpace: () -> Void
    public var onMarkForTrash: (ScanNodeItem) -> Void
    public var onInspect: (ScanNodeItem) -> Void
    public var onRescan: (UInt32) -> Void
    public var onQuickLook: () -> Void

    public func makeCoordinator() -> Coordinator {
        Coordinator(parent: self)
    }

    public func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSScrollView()
        FileBrowserChrome.applyScroll(scroll)

        let outline = NSOutlineView()
        outline.usesAlternatingRowBackgroundColors = false
        outline.rowHeight = 24
        outline.intercellSpacing = NSSize(width: 6, height: 0)
        outline.headerView = NSTableHeaderView()
        outline.allowsMultipleSelection = false
        outline.indentationPerLevel = 16
        outline.columnAutoresizingStyle = .firstColumnOnlyAutoresizingStyle

        let nameCol = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("name"))
        nameCol.title = "NAME"
        FileBrowserChrome.configureNameColumn(nameCol)
        outline.addTableColumn(nameCol)
        outline.outlineTableColumn = nameCol

        let sizeCol = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("size"))
        sizeCol.title = "SIZE"
        FileBrowserChrome.lockSizeColumn(sizeCol, mode: sizeUnitMode)
        outline.addTableColumn(sizeCol)

        outline.delegate = context.coordinator
        outline.dataSource = context.coordinator
        outline.target = context.coordinator
        outline.doubleAction = #selector(Coordinator.handleDoubleClick)

        let menu = NSMenu()
        menu.delegate = context.coordinator
        outline.menu = menu

        scroll.documentView = outline
        context.coordinator.outlineView = outline
        context.coordinator.reloadRoot()
        return scroll
    }

    public func updateNSView(_ nsView: NSScrollView, context: Context) {
        let coord = context.coordinator
        let needsReload = BrowserReload.needed(
            oldRoot: coord.parent.rootNodeId,
            newRoot: rootNodeId,
            oldHidden: coord.parent.showHidden,
            newHidden: showHidden,
            oldToken: coord.parent.versionToken,
            newToken: versionToken,
            oldEngine: ObjectIdentifier(coord.parent.engine),
            newEngine: ObjectIdentifier(engine)
        )
            || coord.parent.sizeUnitMode != sizeUnitMode
            || coord.parent.truncationMode != truncationMode
        coord.parent = self
        if let sizeCol = coord.outlineView?.tableColumn(withIdentifier: NSUserInterfaceItemIdentifier("size")) {
            FileBrowserChrome.lockSizeColumn(sizeCol, mode: sizeUnitMode)
        }
        if needsReload {
            coord.reloadRoot()
        }
    }

    public final class Coordinator: NSObject, NSOutlineViewDataSource, NSOutlineViewDelegate, NSMenuDelegate {
        var parent: FileTreeOutlineView
        weak var outlineView: NSOutlineView?
        private var rootChildren: [OutlineNodeItem] = []
        private let maxExpandFetch: UInt32 = 1_000
        private let iconCache = FileBrowserChrome.makeIconCache()

        init(parent: FileTreeOutlineView) {
            self.parent = parent
        }

        func reloadRoot() {
            let fetched = parent.engine.getChildren(
                parentId: parent.rootNodeId,
                offset: 0,
                limit: maxExpandFetch,
                includeHidden: parent.showHidden
            )
            rootChildren = fetched.map { OutlineNodeItem(item: $0) }
            outlineView?.reloadData()
        }

        private func children(of node: OutlineNodeItem) -> [OutlineNodeItem] {
            if let cached = node.cachedChildren { return cached }
            guard node.item.isDir && !node.item.isVirtual else { return [] }
            let fetched = parent.engine.getChildren(
                parentId: node.item.id,
                offset: 0,
                limit: maxExpandFetch,
                includeHidden: parent.showHidden
            )
            let wrapped = fetched.map { OutlineNodeItem(item: $0) }
            node.cachedChildren = wrapped
            return wrapped
        }

        private func isExpandable(_ node: OutlineNodeItem) -> Bool {
            guard node.item.isDir && !node.item.isVirtual else { return false }
            if let count = node.cachedChildCount { return count > 0 }
            let count = parent.engine.getChildCount(parentId: node.item.id, includeHidden: parent.showHidden)
            node.cachedChildCount = count
            return count > 0
        }

        private func cachedIcon(for item: ScanNodeItem) -> NSImage {
            let ext: String
            if item.isVirtual {
                ext = "__virtual__"
            } else if item.isDir && !item.isPackage {
                ext = "__folder__"
            } else {
                ext = (item.name as NSString).pathExtension.lowercased()
            }
            let key = ext.isEmpty ? "__generic__" : ext
            if let hit = iconCache.object(forKey: key as NSString) {
                return hit
            }
            let img: NSImage
            if item.isVirtual {
                img = NSImage(systemSymbolName: "circle.dotted", accessibilityDescription: nil) ?? NSImage()
            } else if item.isDir && !item.isPackage {
                img = NSWorkspace.shared.icon(for: .folder)
            } else if let ut = UTType(filenameExtension: ext) {
                img = NSWorkspace.shared.icon(for: ut)
            } else {
                img = NSWorkspace.shared.icon(for: .data)
            }
            iconCache.setObject(img, forKey: key as NSString, cost: 16 * 16 * 4)
            return img
        }

        public func outlineViewItemDidCollapse(_ notification: Notification) {
            guard let node = notification.userInfo?["NSObject"] as? OutlineNodeItem else { return }
            node.cachedChildren = nil
        }

        // MARK: - NSOutlineViewDataSource

        public func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
            guard let node = item as? OutlineNodeItem else {
                return rootChildren.count
            }
            return children(of: node).count
        }

        public func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
            guard let node = item as? OutlineNodeItem else {
                return rootChildren[index]
            }
            return children(of: node)[index]
        }

        public func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool {
            guard let node = item as? OutlineNodeItem else { return false }
            return isExpandable(node)
        }

        // MARK: - NSOutlineViewDelegate

        public func outlineView(_ outlineView: NSOutlineView, viewFor tableColumn: NSTableColumn?, item: Any) -> NSView? {
            guard let node = item as? OutlineNodeItem, let colId = tableColumn?.identifier.rawValue else { return nil }
            let info = node.item

            if colId == "name" {
                let id = NSUserInterfaceItemIdentifier("TreeNameCell")
                let cell = (outlineView.makeView(withIdentifier: id, owner: nil) as? NSTableCellView) ?? {
                    let v = NSTableCellView()
                    v.identifier = id
                    let iv = NSImageView()
                    iv.translatesAutoresizingMaskIntoConstraints = false
                    let tf = NSTextField(labelWithString: "")
                    tf.translatesAutoresizingMaskIntoConstraints = false
                    tf.lineBreakMode = FileBrowserChrome.lineBreakMode(parent.truncationMode)
                    v.addSubview(iv)
                    v.addSubview(tf)
                    v.imageView = iv
                    v.textField = tf
                    NSLayoutConstraint.activate([
                        iv.leadingAnchor.constraint(equalTo: v.leadingAnchor, constant: 2),
                        iv.centerYAnchor.constraint(equalTo: v.centerYAnchor),
                        iv.widthAnchor.constraint(equalToConstant: 16),
                        iv.heightAnchor.constraint(equalToConstant: 16),
                        tf.leadingAnchor.constraint(equalTo: iv.trailingAnchor, constant: 5),
                        tf.trailingAnchor.constraint(equalTo: v.trailingAnchor, constant: -4),
                        tf.centerYAnchor.constraint(equalTo: v.centerYAnchor),
                    ])
                    FileBrowserChrome.installHiddenBadge(on: v)
                    return v
                }()
                cell.imageView?.image = cachedIcon(for: info)
                var suffix = ""
                if info.isPermDenied { suffix = " [DENIED]" }
                else if info.isVirtual { suffix = " [VRT]" }
                else if info.isPackage { suffix = " [PKG]" }
                else if info.isSymlink { suffix = " [LNK]" }
                cell.textField?.stringValue = info.name + suffix
                FileBrowserChrome.setHiddenBadge(cell, hidden: info.isHidden)
                cell.textField?.textColor = info.isPermDenied ? .systemOrange : (info.isHidden ? .secondaryLabelColor : .labelColor)
                FileBrowserChrome.applyTruncation(cell, mode: parent.truncationMode)
                cell.toolTip = info.name
                return cell
            } else {
                let id = NSUserInterfaceItemIdentifier("TreeSizeCell")
                let cell = (outlineView.makeView(withIdentifier: id, owner: nil) as? NSTableCellView) ?? {
                    let v = NSTableCellView()
                    v.identifier = id
                    let tf = NSTextField(labelWithString: "")
                    tf.translatesAutoresizingMaskIntoConstraints = false
                    tf.alignment = .right
                    tf.font = .monospacedDigitSystemFont(ofSize: 12, weight: .regular)
                    v.addSubview(tf)
                    v.textField = tf
                    NSLayoutConstraint.activate([
                        tf.leadingAnchor.constraint(equalTo: v.leadingAnchor, constant: 4),
                        tf.trailingAnchor.constraint(equalTo: v.trailingAnchor, constant: -6),
                        tf.centerYAnchor.constraint(equalTo: v.centerYAnchor),
                    ])
                    return v
                }()
                cell.textField?.stringValue = ByteFormatterHelper.format(info.sizeBytes, mode: parent.sizeUnitMode)
                return cell
            }
        }

        public func outlineViewSelectionDidChange(_ notification: Notification) {
            guard let ov = outlineView, ov.selectedRow >= 0,
                  let node = ov.item(atRow: ov.selectedRow) as? OutlineNodeItem else {
                parent.selectedNodeId = nil
                parent.hoveredNodeId = nil
                return
            }
            parent.selectedNodeId = node.item.id
            parent.hoveredNodeId = node.item.id
        }

        @objc func handleDoubleClick() {
            guard let ov = outlineView, ov.clickedRow >= 0,
                  let node = ov.item(atRow: ov.clickedRow) as? OutlineNodeItem else { return }
            if node.item.isVirtual && node.item.name == "Hidden Space" {
                parent.onClickHiddenSpace()
            } else if node.item.isDir {
                parent.onDrillDown(node.item.id)
            } else {
                parent.onQuickLook()
            }
        }

        public func menuNeedsUpdate(_ menu: NSMenu) {
            menu.removeAllItems()
            guard let ov = outlineView, ov.clickedRow >= 0,
                  ov.item(atRow: ov.clickedRow) is OutlineNodeItem else { return }
            ov.selectRowIndexes(IndexSet(integer: ov.clickedRow), byExtendingSelection: false)
            menu.addItem(withTitle: "QuickLook", action: #selector(ctxQuickLook), keyEquivalent: " ").target = self
            menu.addItem(withTitle: "Reveal in Finder", action: #selector(ctxReveal), keyEquivalent: "r").target = self
            menu.addItem(withTitle: "Copy Path", action: #selector(ctxCopyPath), keyEquivalent: "c").target = self
            menu.addItem(.separator())
            menu.addItem(withTitle: "Mark for Trash", action: #selector(ctxMarkForTrash), keyEquivalent: "").target = self
            menu.addItem(withTitle: "Get Info", action: #selector(ctxInspect), keyEquivalent: "i").target = self
            if let node = clickedNode(), node.item.isDir && !node.item.isVirtual {
                menu.addItem(withTitle: "Rescan Folder", action: #selector(ctxRescan), keyEquivalent: "").target = self
            }
        }

        private func clickedNode() -> OutlineNodeItem? {
            guard let ov = outlineView, ov.clickedRow >= 0 else { return nil }
            return ov.item(atRow: ov.clickedRow) as? OutlineNodeItem
        }

        @objc func ctxQuickLook() { parent.onQuickLook() }
        @objc func ctxReveal() {
            guard let node = clickedNode() else { return }
            let path = parent.engine.getFullPath(nodeId: node.item.id)
            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
        }
        @objc func ctxCopyPath() {
            guard let node = clickedNode() else { return }
            let path = parent.engine.getFullPath(nodeId: node.item.id)
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(path, forType: .string)
        }
        @objc func ctxMarkForTrash() {
            guard let node = clickedNode() else { return }
            parent.onMarkForTrash(node.item)
        }
        @objc func ctxInspect() {
            guard let node = clickedNode() else { return }
            parent.onInspect(node.item)
        }
        @objc func ctxRescan() {
            guard let node = clickedNode() else { return }
            parent.onRescan(node.item.id)
        }
    }
}
