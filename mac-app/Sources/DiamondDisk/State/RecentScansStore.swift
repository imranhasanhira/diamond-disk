import Foundation

public enum RecentScanKind: String, Codable, Equatable {
    case volume
    case folder
}

public struct RecentScanItem: Codable, Identifiable, Equatable {
    public var id: String
    public var displayName: String
    public var paths: [String]
    public var kind: RecentScanKind
    public var mountPath: String?
    public var volumeUUID: String?
    public var lastUsedBytes: UInt64
    public var lastScannedAt: Date
    public var isAdmin: Bool

    public init(
        id: String,
        displayName: String,
        paths: [String],
        kind: RecentScanKind,
        mountPath: String? = nil,
        volumeUUID: String? = nil,
        lastUsedBytes: UInt64 = 0,
        lastScannedAt: Date = Date(),
        isAdmin: Bool = false
    ) {
        self.id = id
        self.displayName = displayName
        self.paths = paths
        self.kind = kind
        self.mountPath = mountPath
        self.volumeUUID = volumeUUID
        self.lastUsedBytes = lastUsedBytes
        self.lastScannedAt = lastScannedAt
        self.isAdmin = isAdmin
    }

    public static func canonicalID(kind: RecentScanKind, volumeUUID: String?, mountPath: String?, paths: [String]) -> String {
        if kind == .volume {
            if let uuid = volumeUUID, !uuid.isEmpty {
                return "vol:\(uuid)"
            }
            if let mp = mountPath, !mp.isEmpty {
                return "mnt:\(mp)"
            }
        }
        let sorted = paths.map { URL(fileURLWithPath: $0).standardizedFileURL.path }.sorted()
        return "dir:\(sorted.joined(separator: "\0"))"
    }
}

public enum RecentScanStatus: Equatable {
    case connectedVolume(DiskVolume)
    case connectedFolder
    case disconnected

    public var isConnected: Bool {
        switch self {
        case .connectedVolume, .connectedFolder: return true
        case .disconnected: return false
        }
    }

    public var label: String {
        isConnected ? "Connected" : "Not connected"
    }
}

/// Lightweight JSON-backed Recent Scans store (capped at 15 entries, < 4 KB in UserDefaults).
@MainActor
public final class RecentScansStore: ObservableObject {
    public static let defaultsKey = "recentScansJSON"
    public static let maxItems = 15

    @Published public private(set) var items: [RecentScanItem] = []

    private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.items = Self.load(from: defaults)
    }

    public func record(
        displayName: String,
        paths: [String],
        mountPath: String?,
        volumeUUID: String?,
        lastUsedBytes: UInt64,
        isAdmin: Bool,
        now: Date = Date()
    ) {
        let kind: RecentScanKind = (mountPath != nil) ? .volume : .folder
        let normalizedPaths = paths.isEmpty ? (mountPath.map { [$0] } ?? []) : paths
        guard !normalizedPaths.isEmpty else { return }
        let id = RecentScanItem.canonicalID(kind: kind, volumeUUID: volumeUUID, mountPath: mountPath, paths: normalizedPaths)
        let existingBytes = items.first(where: { $0.id == id })?.lastUsedBytes ?? 0
        let item = RecentScanItem(
            id: id,
            displayName: displayName,
            paths: normalizedPaths,
            kind: kind,
            mountPath: mountPath,
            volumeUUID: volumeUUID,
            lastUsedBytes: lastUsedBytes > 0 ? lastUsedBytes : existingBytes,
            lastScannedAt: now,
            isAdmin: isAdmin
        )
        items.removeAll { $0.id == id }
        items.insert(item, at: 0)
        if items.count > Self.maxItems {
            items = Array(items.prefix(Self.maxItems))
        }
        save()
    }

    public func updateUsedBytes(forID id: String, usedBytes: UInt64) {
        guard usedBytes > 0, let idx = items.firstIndex(where: { $0.id == id }) else { return }
        if items[idx].lastUsedBytes != usedBytes {
            items[idx].lastUsedBytes = usedBytes
            save()
        }
    }

    public func remove(id: String) {
        items.removeAll { $0.id == id }
        save()
    }

    public func clear() {
        items.removeAll()
        save()
    }

    private func save() {
        guard let data = try? JSONEncoder().encode(items) else { return }
        defaults.set(data, forKey: Self.defaultsKey)
    }

    private static func load(from defaults: UserDefaults) -> [RecentScanItem] {
        guard let data = defaults.data(forKey: Self.defaultsKey),
              let decoded = try? JSONDecoder().decode([RecentScanItem].self, from: data) else {
            return []
        }
        return Array(decoded.prefix(maxItems))
    }

    /// Pure connectivity resolver for volumes (UUID preferred, mountPath fallback) and folders.
    public static func status(
        for item: RecentScanItem,
        mountedVolumes: [DiskVolume],
        pathExists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }
    ) -> RecentScanStatus {
        switch item.kind {
        case .volume:
            if let uuid = item.volumeUUID, !uuid.isEmpty,
               let vol = mountedVolumes.first(where: { $0.volumeUUID == uuid }) {
                return .connectedVolume(vol)
            }
            if let mp = item.mountPath,
               let vol = mountedVolumes.first(where: { $0.mountPath == mp }) {
                return .connectedVolume(vol)
            }
            return .disconnected
        case .folder:
            guard !item.paths.isEmpty else { return .disconnected }
            return item.paths.allSatisfy(pathExists) ? .connectedFolder : .disconnected
        }
    }
}
