import AppKit
import Foundation

/// Bounded 3,000-entry LRU file icon cache with autofs & indirect-extension safety guards.
public final class FileIconCache {
    public static let shared = FileIconCache()

    private let maxEntries = 3_000
    private let iconSize = NSSize(width: 64, height: 64)
    private let lock = NSLock()
    private var cache: [String: NSImage] = [:]
    private var order: [String] = []
    private let blockedExts: Set<String> = [
        "url", "website", "scf", "library-ms", "searchconnector-ms",
        "appref-ms", "application", "theme", "themepack", "deskthemepack",
        "desktop", "ini", "inf",
    ]

    public func isSafePath(_ path: String) -> Bool {
        guard !path.isEmpty, path.hasPrefix("/"), !path.hasPrefix("//") else { return false }
        if path.hasPrefix("/net/") || path == "/net" || path.hasPrefix("/Network/") || path.hasPrefix("/home/") {
            return false
        }
        let ext = (path as NSString).pathExtension.lowercased()
        if blockedExts.contains(ext) {
            return false
        }
        return true
    }

    public func icon(for path: String) -> NSImage? {
        guard isSafePath(path) else { return nil }
        lock.lock()
        if let existing = cache[path] {
            lock.unlock()
            return existing
        }
        lock.unlock()

        guard FileManager.default.fileExists(atPath: path) else { return nil }
        let raw = NSWorkspace.shared.icon(forFile: path)
        let scaled = NSImage(size: iconSize)
        scaled.lockFocus()
        raw.draw(
            in: NSRect(origin: .zero, size: iconSize),
            from: NSRect(origin: .zero, size: raw.size),
            operation: .sourceOver,
            fraction: 1.0
        )
        scaled.unlockFocus()

        lock.lock()
        if cache.count >= maxEntries, let oldest = order.first {
            order.removeFirst()
            cache.removeValue(forKey: oldest)
        }
        cache[path] = scaled
        order.append(path)
        lock.unlock()
        return scaled
    }

    public var count: Int {
        lock.lock()
        defer { lock.unlock() }
        return cache.count
    }
}
