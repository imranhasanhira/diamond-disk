import AppKit
import UniformTypeIdentifiers

/// Targeted invalidation event for a node mutation (delete or rescan).
/// Browser views use this to refresh only the affected node/subtree and its ancestor sizes
/// instead of reloading the entire tree/table and collapsing unrelated branches.
public struct NodeRefreshEvent: Equatable {
    public enum Kind: Equatable {
        case deleted
        case rescanned
    }

    public let seq: Int
    public let versionTokenAtEmit: Int
    public let kind: Kind
    public let nodeIds: [UInt32]
    public let affectedParentIds: Set<UInt32>

    public init(
        seq: Int,
        versionTokenAtEmit: Int,
        kind: Kind,
        nodeIds: [UInt32],
        affectedParentIds: Set<UInt32>
    ) {
        self.seq = seq
        self.versionTokenAtEmit = versionTokenAtEmit
        self.kind = kind
        self.nodeIds = nodeIds
        self.affectedParentIds = affectedParentIds
    }
}

enum BrowserReloadAction: Equatable {
    case none
    case fullReload
    case targeted(NodeRefreshEvent)
}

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

    static func action(
        oldRoot: UInt32,
        newRoot: UInt32,
        oldHidden: Bool,
        newHidden: Bool,
        oldToken: Int,
        newToken: Int,
        oldEngine: ObjectIdentifier,
        newEngine: ObjectIdentifier,
        oldRefreshSeq: Int,
        newRefresh: NodeRefreshEvent?,
        appearanceChanged: Bool = false
    ) -> BrowserReloadAction {
        if oldRoot != newRoot || oldHidden != newHidden || oldEngine != newEngine || appearanceChanged {
            return .fullReload
        }
        if let refresh = newRefresh,
           refresh.seq != oldRefreshSeq,
           refresh.versionTokenAtEmit == newToken {
            return .targeted(refresh)
        }
        if oldToken != newToken {
            return .fullReload
        }
        return .none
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

    static let hiddenSymbol = "eye.slash"
    static let hiddenBadgeID = NSUserInterfaceItemIdentifier("HiddenBadge")
    static let hiddenBadgeWidthID = "HiddenBadgeWidth"
    static let hiddenBadgeLeadID = "HiddenBadgeLead"
    static let nameScrollTrailID = "NameScrollTrail"
    static let hiddenBadgeTrailID = "HiddenBadgeTrail"

    static func hiddenBadge(in cell: NSView) -> NSImageView? {
        cell.subviews.first { $0.identifier == hiddenBadgeID } as? NSImageView
    }

    /// Small hidden-file mark after the name. Hover shows "Hidden".
    static func installHiddenBadge(on cell: NSTableCellView) {
        guard hiddenBadge(in: cell) == nil, let tf = cell.textField else { return }
        let badge = NSImageView()
        badge.identifier = hiddenBadgeID
        badge.translatesAutoresizingMaskIntoConstraints = false
        badge.image = NSImage(systemSymbolName: hiddenSymbol, accessibilityDescription: "Hidden")
        badge.contentTintColor = .secondaryLabelColor
        badge.imageScaling = .scaleProportionallyDown
        badge.toolTip = "Hidden"
        badge.isHidden = true
        cell.addSubview(badge)
        let width = badge.widthAnchor.constraint(equalToConstant: 0)
        width.identifier = hiddenBadgeWidthID
        tf.setContentHuggingPriority(.defaultHigh, for: .horizontal)
        tf.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        for c in cell.constraints where c.firstItem as? NSView == tf && c.firstAttribute == .trailing {
            c.isActive = false
        }
        let lead = badge.leadingAnchor.constraint(equalTo: tf.trailingAnchor, constant: 3)
        lead.identifier = hiddenBadgeLeadID
        NSLayoutConstraint.activate([
            lead,
            badge.trailingAnchor.constraint(lessThanOrEqualTo: cell.trailingAnchor, constant: -3),
            badge.centerYAnchor.constraint(equalTo: cell.centerYAnchor, constant: -4),
            width,
            badge.heightAnchor.constraint(equalToConstant: 11),
            tf.trailingAnchor.constraint(lessThanOrEqualTo: cell.trailingAnchor, constant: -4),
        ])
    }

    static func badgeLead(in cell: NSView) -> NSLayoutConstraint? {
        cell.constraints.first { $0.identifier == hiddenBadgeLeadID }
    }

    static func setHiddenBadge(_ cell: NSTableCellView, hidden: Bool) {
        installHiddenBadge(on: cell)
        guard let badge = hiddenBadge(in: cell) else { return }
        badge.isHidden = !hidden
        badge.constraints.first { $0.identifier == hiddenBadgeWidthID }?.constant = hidden ? 11 : 0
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
            let scroll: NSScrollView
            if let existing {
                scroll = existing
            } else {
                tf.removeFromSuperview()
                tf.translatesAutoresizingMaskIntoConstraints = true
                scroll = NSScrollView()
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
                    scroll.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
                    scroll.heightAnchor.constraint(equalToConstant: 18),
                ])
            }
            // The name scrolls, so the mark stays at the cell edge instead of following the text.
            badgeLead(in: cell)?.isActive = false
            if let badge = hiddenBadge(in: cell),
               cell.constraints.contains(where: { $0.identifier == hiddenBadgeTrailID }) == false {
                let pin = badge.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -3)
                pin.identifier = hiddenBadgeTrailID
                pin.isActive = true
            }
            let stale = cell.constraints.filter { $0.identifier == nameScrollTrailID }
            NSLayoutConstraint.deactivate(stale)
            cell.removeConstraints(stale)
            let badge = hiddenBadge(in: cell)
            let trail = if badge?.isHidden == false, let badge {
                scroll.trailingAnchor.constraint(equalTo: badge.leadingAnchor, constant: -4)
            } else {
                scroll.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -4)
            }
            trail.identifier = nameScrollTrailID
            trail.isActive = true
            tf.sizeToFit()
            tf.frame = NSRect(x: 0, y: 0, width: max(tf.fittingSize.width + 4, scroll.contentSize.width), height: 18)
        } else if let scroll = existing {
            tf.removeFromSuperview()
            scroll.removeFromSuperview()
            tf.translatesAutoresizingMaskIntoConstraints = false
            cell.addSubview(tf)
            let leading = cell.imageView?.trailingAnchor ?? cell.leadingAnchor
            tf.setContentHuggingPriority(.defaultHigh, for: .horizontal)
            tf.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
            NSLayoutConstraint.activate([
                tf.leadingAnchor.constraint(equalTo: leading, constant: 6),
                tf.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
                tf.trailingAnchor.constraint(lessThanOrEqualTo: cell.trailingAnchor, constant: -4),
            ])
            cell.constraints.filter { $0.identifier == hiddenBadgeTrailID }.forEach { $0.isActive = false }
            if let badge = hiddenBadge(in: cell) {
                let lead = badge.leadingAnchor.constraint(equalTo: tf.trailingAnchor, constant: 3)
                lead.identifier = hiddenBadgeLeadID
                lead.isActive = true
            }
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
