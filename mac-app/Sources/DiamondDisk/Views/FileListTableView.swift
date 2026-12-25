import SwiftUI
import AppKit
import UniformTypeIdentifiers

/// High-FPS virtualized `NSTableView` with 128-row page caching and `NSCache` icon cache.
/// Scrolls smoothly across 500,000+ direct children with flat memory usage.
public struct FileListTableView: NSViewRepresentable {
    public let engine: ScannerEngineProtocol
    public let rootNodeId: UInt32
    public let parentTotalBytes: UInt64
    public let showHidden: Bool
    public let versionToken: Int
    public var nodeRefresh: NodeRefreshEvent? = nil
    public let sizeUnitMode: SizeUnitMode
    public var truncationMode: FilenameTruncationMode = .middle
    @Binding public var hoveredNodeId: UInt32?
    @Binding public var selectedNodeId: UInt32?
    public var scrollToRowIndex: Int?
    public var onDrillDown: (UInt32) -> Void
    public var onGoUp: () -> Void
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

        let table = NSTableView()
        table.usesAlternatingRowBackgroundColors = false
        table.rowHeight = 26
        table.intercellSpacing = NSSize(width: 6, height: 0)
        table.headerView = NSTableHeaderView()
        table.allowsMultipleSelection = false
        table.columnAutoresizingStyle = .firstColumnOnlyAutoresizingStyle

        let nameCol = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("name"))
        nameCol.title = "NAME"
        FileBrowserChrome.configureNameColumn(nameCol)
        table.addTableColumn(nameCol)

        let sizeCol = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("size"))
        sizeCol.title = "SIZE"
        FileBrowserChrome.lockSizeColumn(sizeCol, mode: sizeUnitMode)
        table.addTableColumn(sizeCol)

        table.delegate = context.coordinator
        table.dataSource = context.coordinator
        table.target = context.coordinator
        table.doubleAction = #selector(Coordinator.handleDoubleClick)

        // Context menu
        let menu = NSMenu()
        menu.delegate = context.coordinator
        table.menu = menu

        scroll.documentView = table
        context.coordinator.tableView = table
        context.coordinator.reloadAll()
        return scroll
    }

    public func updateNSView(_ nsView: NSScrollView, context: Context) {
        let coord = context.coordinator
        let appearanceChanged = coord.parent.sizeUnitMode != sizeUnitMode
            || coord.parent.truncationMode != truncationMode
        let action = BrowserReload.action(
            oldRoot: coord.parent.rootNodeId,
            newRoot: rootNodeId,
            oldHidden: coord.parent.showHidden,
            newHidden: showHidden,
            oldToken: coord.parent.versionToken,
            newToken: versionToken,
            oldEngine: ObjectIdentifier(coord.parent.engine),
            newEngine: ObjectIdentifier(engine),
            oldRefreshSeq: coord.lastRefreshSeq,
            newRefresh: nodeRefresh,
            appearanceChanged: appearanceChanged
        )
        coord.parent = self
        if let sizeCol = coord.tableView?.tableColumn(withIdentifier: NSUserInterfaceItemIdentifier("size")) {
            FileBrowserChrome.lockSizeColumn(sizeCol, mode: sizeUnitMode)
        }

        switch action {
        case .fullReload:
            coord.lastRefreshSeq = nodeRefresh?.seq ?? coord.lastRefreshSeq
            coord.reloadAll()
        case .targeted(let event):
            coord.lastRefreshSeq = event.seq
            coord.applyTargetedRefresh(event)
        case .none:
            break
        }
        coord.syncHoverHighlight()

        if let targetRow = scrollToRowIndex, targetRow != coord.lastScrolledRow, targetRow >= 0, targetRow < coord.totalRows {
            coord.lastScrolledRow = targetRow
            coord.tableView?.scrollRowToVisible(targetRow)
            coord.tableView?.selectRowIndexes(IndexSet(integer: targetRow), byExtendingSelection: false)
        }
    }

    public final class Coordinator: NSObject, NSTableViewDataSource, NSTableViewDelegate, NSMenuDelegate {
        var parent: FileListTableView
        weak var tableView: NSTableView?
        var totalRows: Int = 0
        var lastScrolledRow: Int?
        var lastRefreshSeq: Int = 0

        // 128-row page cache
        private var pageCache: [UInt32: [ScanNodeItem]] = [:]
        private var pageOrder: [UInt32] = []
        private let pageSize: UInt32 = 128
        private let maxCachedPages = 8
        private let iconCache = FileBrowserChrome.makeIconCache()

        init(parent: FileListTableView) {
            self.parent = parent
            self.lastRefreshSeq = parent.nodeRefresh?.seq ?? 0
        }

        private func isUnderCurrentRoot(_ nodeId: UInt32) -> Bool {
            var cur = nodeId
            var guardCount = 0
            while cur != .max && guardCount < 64 {
                if cur == parent.rootNodeId { return true }
                guard let pid = parent.engine.getNodeSummary(nodeId: cur)?.parentId else { return false }
                cur = pid
                guardCount += 1
            }
            return false
        }

        func applyTargetedRefresh(_ event: NodeRefreshEvent) {
            let affectsRoot = event.affectedParentIds.contains(parent.rootNodeId)
                || event.nodeIds.contains(where: { isUnderCurrentRoot($0) })
            guard affectsRoot else { return }

            let savedScrollOrigin = tableView?.enclosingScrollView?.contentView.bounds.origin
            let selectedId = parent.selectedNodeId

            pageCache.removeAll()
            pageOrder.removeAll()
            totalRows = parent.engine.getChildCount(parentId: parent.rootNodeId, includeHidden: parent.showHidden)
            tableView?.reloadData()

            if let savedScrollOrigin, let clip = tableView?.enclosingScrollView?.contentView {
                clip.scroll(to: savedScrollOrigin)
                tableView?.enclosingScrollView?.reflectScrolledClipView(clip)
            }
            if let selectedId, let tv = tableView {
                let capped = min(totalRows, Int(pageSize) * maxCachedPages)
                for row in 0..<capped {
                    if item(at: row)?.id == selectedId {
                        tv.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
                        break
                    }
                }
            }
        }

        func syncHoverHighlight() {
            guard let table = tableView, let hid = parent.hoveredNodeId else { return }
            for row in 0..<totalRows {
                if item(at: row)?.id == hid {
                    table.scrollRowToVisible(row)
                    break
                }
            }
        }

        func reloadAll() {
            pageCache.removeAll()
            pageOrder.removeAll()
            lastScrolledRow = nil
            totalRows = parent.engine.getChildCount(parentId: parent.rootNodeId, includeHidden: parent.showHidden)
            tableView?.reloadData()
        }

        func item(at row: Int) -> ScanNodeItem? {
            guard row >= 0 && row < totalRows else { return nil }
            let pageIdx = UInt32(row) / pageSize
            let innerIdx = row % Int(pageSize)
            if pageCache[pageIdx] == nil {
                let offset = pageIdx * pageSize
                pageCache[pageIdx] = parent.engine.getChildren(
                    parentId: parent.rootNodeId,
                    offset: offset,
                    limit: pageSize,
                    includeHidden: parent.showHidden
                )
                pageOrder.append(pageIdx)
                while pageOrder.count > maxCachedPages {
                    let evict = pageOrder.removeFirst()
                    pageCache.removeValue(forKey: evict)
                }
            }
            guard let page = pageCache[pageIdx], innerIdx < page.count else { return nil }
            return page[innerIdx]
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

        public func numberOfRows(in tableView: NSTableView) -> Int {
            totalRows
        }

        public func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
            guard let item = item(at: row), let colId = tableColumn?.identifier.rawValue else { return nil }

            if colId == "name" {
                let id = NSUserInterfaceItemIdentifier("NameCell")
                let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? NSTableCellView) ?? {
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
                        iv.leadingAnchor.constraint(equalTo: v.leadingAnchor, constant: 4),
                        iv.centerYAnchor.constraint(equalTo: v.centerYAnchor),
                        iv.widthAnchor.constraint(equalToConstant: 16),
                        iv.heightAnchor.constraint(equalToConstant: 16),
                        tf.leadingAnchor.constraint(equalTo: iv.trailingAnchor, constant: 6),
                        tf.trailingAnchor.constraint(equalTo: v.trailingAnchor, constant: -4),
                        tf.centerYAnchor.constraint(equalTo: v.centerYAnchor),
                    ])
                    FileBrowserChrome.installHiddenBadge(on: v)
                    return v
                }()
                cell.imageView?.image = cachedIcon(for: item)
                var suffix = ""
                if item.isPermDenied { suffix += " [DENIED]" }
                else if item.isVirtual { suffix += " [VRT]" }
                else if item.isPackage { suffix += " [PKG]" }
                else if item.isSymlink { suffix += " [LNK]" }
                cell.textField?.stringValue = item.name + suffix
                FileBrowserChrome.setHiddenBadge(cell, hidden: item.isHidden)
                cell.textField?.textColor = item.isPermDenied ? .systemOrange : (item.isHidden ? .secondaryLabelColor : .labelColor)
                FileBrowserChrome.applyTruncation(cell, mode: parent.truncationMode)
                cell.toolTip = item.name
                let hovered = parent.hoveredNodeId == item.id
                cell.layer?.backgroundColor = hovered ? NSColor.selectedContentBackgroundColor.withAlphaComponent(0.12).cgColor : nil
                cell.wantsLayer = hovered
                return cell
            } else {
                let id = NSUserInterfaceItemIdentifier("SizeCell")
                let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? NSTableCellView) ?? {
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
                cell.textField?.stringValue = ByteFormatterHelper.format(item.sizeBytes, mode: parent.sizeUnitMode)
                return cell
            }
        }

        public func tableViewSelectionDidChange(_ notification: Notification) {
            guard let row = tableView?.selectedRow, let item = item(at: row) else {
                parent.selectedNodeId = nil
                parent.hoveredNodeId = nil
                return
            }
            parent.selectedNodeId = item.id
            parent.hoveredNodeId = item.id
        }

        @objc func handleDoubleClick() {
            guard let row = tableView?.clickedRow, let item = item(at: row) else { return }
            if item.isVirtual && item.name == "Hidden Space" {
                parent.onClickHiddenSpace()
            } else if item.isDir {
                parent.onDrillDown(item.id)
            } else {
                parent.onQuickLook()
            }
        }

        public func menuNeedsUpdate(_ menu: NSMenu) {
            menu.removeAllItems()
            guard let row = tableView?.clickedRow, row >= 0, let item = item(at: row) else { return }
            tableView?.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
            let fullPath = parent.engine.getFullPath(nodeId: item.id)

            menu.addItem(withTitle: "QuickLook", action: #selector(ctxQuickLook), keyEquivalent: " ").target = self
            menu.addItem(withTitle: "Reveal in Finder", action: #selector(ctxReveal), keyEquivalent: "r").target = self
            menu.addItem(withTitle: "Copy Path", action: #selector(ctxCopyPath), keyEquivalent: "c").target = self
            menu.addItem(.separator())
            menu.addItem(withTitle: "Mark for Trash", action: #selector(ctxMarkForTrash), keyEquivalent: "").target = self
            menu.addItem(withTitle: "Get Info", action: #selector(ctxInspect), keyEquivalent: "i").target = self
            if item.isDir && !item.isVirtual {
                menu.addItem(withTitle: "Rescan Folder", action: #selector(ctxRescan), keyEquivalent: "").target = self
            }
            _ = fullPath
        }

        private func clickedItem() -> ScanNodeItem? {
            guard let row = tableView?.clickedRow, row >= 0 else { return nil }
            return item(at: row)
        }

        @objc func ctxQuickLook() { parent.onQuickLook() }
        @objc func ctxReveal() {
            guard let item = clickedItem() else { return }
            let path = parent.engine.getFullPath(nodeId: item.id)
            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
        }
        @objc func ctxCopyPath() {
            guard let item = clickedItem() else { return }
            let path = parent.engine.getFullPath(nodeId: item.id)
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(path, forType: .string)
        }
        @objc func ctxMarkForTrash() {
            guard let item = clickedItem() else { return }
            parent.onMarkForTrash(item)
        }
        @objc func ctxInspect() {
            guard let item = clickedItem() else { return }
            parent.onInspect(item)
        }
        @objc func ctxRescan() {
            guard let item = clickedItem() else { return }
            parent.onRescan(item.id)
        }
    }
}
