import AppKit
import UniformTypeIdentifiers

/// Reload rule for Tree and List. Root id alone is not enough: preview node `1` and the
/// finished scan root can share an id while naming different folders.
enum BrowserReload {
    static func needed(
        oldRoot: UInt32,
        newRoot: UInt32,
        oldHidden: Bool,
        newHidden: Bool,
        oldToken: Int,
        newToken: Int,
        oldEngine: ObjectIdentifier,
        newEngine: ObjectIdentifier
    ) -> Bool {
        oldRoot != newRoot || oldHidden != newHidden || oldToken != newToken || oldEngine != newEngine
    }
}

/// Shared table/outline chrome: locked SIZE column, no horizontal row scroll, filename truncation.
enum FileBrowserChrome {
    static func applyScroll(_ scroll: NSScrollView) {
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = false
        scroll.autohidesScrollers = true
        scroll.horizontalScrollElasticity = .none
    }

    static func sizeColumnWidth(mode: SizeUnitMode) -> CGFloat {
        let sample = mode == .binaryIEC ? "999.99 GiB" : "999.99 GB"
        let font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .regular)
        let width = (sample as NSString).size(withAttributes: [.font: font]).width
        return ceil(width) + 16
    }

    static func lockSizeColumn(_ column: NSTableColumn, mode: SizeUnitMode) {
        let width = sizeColumnWidth(mode: mode)
        column.minWidth = width
        column.maxWidth = width
        column.width = width
        column.resizingMask = []
        column.headerCell.alignment = .right
    }

    static func configureNameColumn(_ column: NSTableColumn) {
        column.minWidth = 120
        column.resizingMask = .autoresizingMask
    }

    static func lineBreakMode(_ mode: FilenameTruncationMode) -> NSLineBreakMode {
        switch mode {
        case .middle: return .byTruncatingMiddle
        case .tail: return .byTruncatingTail
        case .scrollName: return .byClipping
        }
    }

    /// Isolated horizontal scroll of the filename inside the NAME cell; SIZE stays pinned.
    static func applyTruncation(_ cell: NSTableCellView, mode: FilenameTruncationMode) {
        guard let tf = cell.textField else { return }
        tf.lineBreakMode = lineBreakMode(mode)
        let scrollID = NSUserInterfaceItemIdentifier("NameScroll")
        let existing = cell.subviews.first { $0.identifier == scrollID } as? NSScrollView
        if mode == .scrollName {
            if existing == nil {
                tf.removeFromSuperview()
                tf.translatesAutoresizingMaskIntoConstraints = true
                let scroll = NSScrollView()
                scroll.identifier = scrollID
                scroll.translatesAutoresizingMaskIntoConstraints = false
                scroll.hasHorizontalScroller = true
                scroll.hasVerticalScroller = false
                scroll.autohidesScrollers = true
                scroll.drawsBackground = false
                scroll.borderType = .noBorder
                scroll.documentView = tf
                cell.addSubview(scroll)
                let leading = cell.imageView?.trailingAnchor ?? cell.leadingAnchor
                NSLayoutConstraint.activate([
                    scroll.leadingAnchor.constraint(equalTo: leading, constant: 6),
                    scroll.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -4),
                    scroll.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
                    scroll.heightAnchor.constraint(equalToConstant: 18),
                ])
            }
            tf.sizeToFit()
            if let scroll = cell.subviews.first(where: { $0.identifier == scrollID }) as? NSScrollView {
                tf.frame = NSRect(x: 0, y: 0, width: max(tf.fittingSize.width + 4, scroll.contentSize.width), height: 18)
            }
        } else if let scroll = existing {
            tf.removeFromSuperview()
            scroll.removeFromSuperview()
            tf.translatesAutoresizingMaskIntoConstraints = false
            cell.addSubview(tf)
            let leading = cell.imageView?.trailingAnchor ?? cell.leadingAnchor
            NSLayoutConstraint.activate([
                tf.leadingAnchor.constraint(equalTo: leading, constant: 6),
                tf.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -4),
                tf.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
            ])
        }
    }

    static func makeIconCache() -> NSCache<NSString, NSImage> {
        let cache = NSCache<NSString, NSImage>()
        cache.countLimit = 256
        cache.totalCostLimit = 8 * 1024 * 1024
        return cache
    }
}

/// Process-wide icon cache used by Icon mode so decoded Finder icons stay bounded.
enum SharedFileIconCache {
    static let cache = FileBrowserChrome.makeIconCache()

    static func icon(for item: ScanNodeItem) -> NSImage {
        let key: String
        if item.isVirtual {
            key = "__virtual__"
        } else if item.isDir && !item.isPackage {
            key = "__folder__"
        } else {
            let ext = (item.name as NSString).pathExtension.lowercased()
            key = ext.isEmpty ? "__generic__" : ext
        }
        if let hit = cache.object(forKey: key as NSString) { return hit }
        let img: NSImage
        if item.isVirtual {
            img = NSImage(systemSymbolName: "circle.dotted", accessibilityDescription: nil) ?? NSImage()
        } else if item.isDir && !item.isPackage {
            img = NSWorkspace.shared.icon(for: .folder)
        } else if let ut = UTType(filenameExtension: (item.name as NSString).pathExtension.lowercased()) {
            img = NSWorkspace.shared.icon(for: ut)
        } else {
            img = NSWorkspace.shared.icon(for: .data)
        }
        cache.setObject(img, forKey: key as NSString, cost: 16 * 16 * 4)
        return img
    }
}
