import Foundation
import AppKit
import Combine
import DiskArbitration
import IOKit

public enum VolumeMediaKind: String {
    case nvmeSSD = "NVMe SSD"
    case sataSSD = "SATA SSD"
    case hdd = "HDD"
    case flash = "Flash"
    case optical = "Optical"
    case network = "Network"
    case diskImage = "Disk Image"

    public var recommendedThreads: UInt8 {
        switch self {
        case .nvmeSSD, .sataSSD: return 10
        case .hdd, .flash, .optical, .network, .diskImage: return 2
        }
    }

    public var shortBadge: String {
        switch self {
        case .nvmeSSD, .sataSSD: return "SSD"
        case .hdd: return "HDD"
        case .flash: return "USB"
        case .optical: return "DVD"
        case .network: return "NET"
        case .diskImage: return "DMG"
        }
    }
}

public enum VolumeGroup: String {
    case internalDisk = "INTERNAL DISKS"
    case externalRemovable = "EXTERNAL & REMOVABLE"
    case network = "NETWORK VOLUMES"
}

public struct DiskVolume: Identifiable, Hashable {
    public let id: String // mount path
    public let name: String
    public let mountPath: String
    public let volumeUUID: String?
    public let filesystem: String
    public let mediaKind: VolumeMediaKind
    public let group: VolumeGroup
    public let totalBytes: UInt64
    public let usedBytes: UInt64
    public let purgeableBytes: UInt64
    public let freeBytes: UInt64
    public let isReadOnly: Bool
    public let isTimeMachine: Bool
    public let icon: NSImage

    public init(
        id: String,
        name: String,
        mountPath: String,
        volumeUUID: String? = nil,
        filesystem: String,
        mediaKind: VolumeMediaKind,
        group: VolumeGroup,
        totalBytes: UInt64,
        usedBytes: UInt64,
        purgeableBytes: UInt64,
        freeBytes: UInt64,
        isReadOnly: Bool,
        isTimeMachine: Bool,
        icon: NSImage
    ) {
        self.id = id
        self.name = name
        self.mountPath = mountPath
        self.volumeUUID = volumeUUID
        self.filesystem = filesystem
        self.mediaKind = mediaKind
        self.group = group
        self.totalBytes = totalBytes
        self.usedBytes = usedBytes
        self.purgeableBytes = purgeableBytes
        self.freeBytes = freeBytes
        self.isReadOnly = isReadOnly
        self.isTimeMachine = isTimeMachine
        self.icon = icon
    }

    public static func == (lhs: DiskVolume, rhs: DiskVolume) -> Bool {
        lhs.id == rhs.id && lhs.usedBytes == rhs.usedBytes && lhs.totalBytes == rhs.totalBytes && lhs.isReadOnly == rhs.isReadOnly && lhs.volumeUUID == rhs.volumeUUID
    }
    public func hash(into hasher: inout Hasher) {
        hasher.combine(id)
    }
}

/// Real-time macOS volume monitor using `DiskArbitration` + `IOKit`.
@MainActor
public final class VolumeMonitor: ObservableObject {
    @Published public private(set) var volumes: [DiskVolume] = []
    public let volumeDidDisappear = PassthroughSubject<String, Never>()

    private var daSession: DASession?
    private let daQueue = DispatchQueue(label: "com.diamonddisk.volumemonitor")

    private static let excludedHelperPaths: Set<String> = [
        "/System/Volumes/Preboot",
        "/System/Volumes/VM",
        "/System/Volumes/Recovery",
        "/System/Volumes/Update",
        "/System/Volumes/xarts",
        "/System/Volumes/Hardware",
        "/System/Volumes/Data",
        "/System/Volumes/iSCPreboot",
        "/System/Volumes/FieldService",
        "/dev",
    ]

    public init() {
        refresh()
        startMonitoring()
    }

    deinit {
        if let session = daSession {
            DASessionSetDispatchQueue(session, nil)
        }
    }

    public func refresh() {
        let keys: [URLResourceKey] = [
            .volumeNameKey,
            .volumeTotalCapacityKey,
            .volumeAvailableCapacityKey,
            .volumeAvailableCapacityForImportantUsageKey,
            .volumeIsInternalKey,
            .volumeIsRemovableKey,
            .volumeIsLocalKey,
            .volumeIsReadOnlyKey,
            .volumeIsBrowsableKey,
            .volumeUUIDStringKey,
        ]
        guard let urls = FileManager.default.mountedVolumeURLs(includingResourceValuesForKeys: keys, options: [.skipHiddenVolumes]) else {
            return
        }

        var result: [DiskVolume] = []
        for url in urls {
            let path = url.path
            if Self.isExcludedHelperMount(path) { continue }

            let vals = try? url.resourceValues(forKeys: Set(keys))
            let total = UInt64(max(0, vals?.volumeTotalCapacity ?? 0))
            if total == 0 { continue }

            let available = UInt64(max(0, vals?.volumeAvailableCapacity ?? 0))
            let importantAvail = UInt64(max(0, vals?.volumeAvailableCapacityForImportantUsage ?? Int64(available)))
            let purgeable = importantAvail > available ? importantAvail - available : 0
            let used = total > available ? total - available : 0

            let name = vals?.volumeName ?? url.lastPathComponent
            let fsName = Self.filesystemName(for: path)
            let isLocal = vals?.volumeIsLocal ?? true
            let isInternal = vals?.volumeIsInternal ?? (path == "/")
            let isReadOnly = vals?.volumeIsReadOnly ?? false
            let isTM = name.localizedCaseInsensitiveContains("Time Machine") || name.localizedCaseInsensitiveContains("Backups")

            let group: VolumeGroup
            let mediaKind: VolumeMediaKind
            if !isLocal {
                group = .network
                mediaKind = .network
            } else if isInternal {
                group = .internalDisk
                mediaKind = .nvmeSSD
            } else {
                group = .externalRemovable
                mediaKind = Self.classifyExternalMedia(fsName: fsName, name: name)
            }

            let icon = NSWorkspace.shared.icon(forFile: path)
            let volumeUUID = vals?.volumeUUIDString
            result.append(DiskVolume(
                id: path,
                name: name.isEmpty ? path : name,
                mountPath: path,
                volumeUUID: volumeUUID,
                filesystem: fsName.uppercased(),
                mediaKind: mediaKind,
                group: group,
                totalBytes: total,
                usedBytes: used,
                purgeableBytes: purgeable,
                freeBytes: available,
                isReadOnly: isReadOnly || isTM,
                isTimeMachine: isTM,
                icon: icon
            ))
        }

        // Deduplicate & keep boot root first
        var seen = Set<String>()
        self.volumes = result.filter { seen.insert($0.id).inserted }.sorted { a, b in
            if a.mountPath == "/" { return true }
            if b.mountPath == "/" { return false }
            return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
        }
    }

    public static func isExcludedHelperMount(_ path: String) -> Bool {
        if excludedHelperPaths.contains(path) { return true }
        if path.hasPrefix("/System/Volumes/") { return true }
        return false
    }

    private static func filesystemName(for path: String) -> String {
        var sfs = statfs()
        guard statfs(path, &sfs) == 0 else { return "apfs" }
        return withUnsafePointer(to: &sfs.f_fstypename) { ptr in
            ptr.withMemoryRebound(to: CChar.self, capacity: Int(MFSTYPENAMELEN)) { cstr in
                String(cString: cstr)
            }
        }
    }

    private static func classifyExternalMedia(fsName: String, name: String) -> VolumeMediaKind {
        let lowerName = name.lowercased()
        let lowerFS = fsName.lowercased()
        if lowerFS.contains("cd9660") || lowerFS.contains("udf") { return .optical }
        if lowerFS.contains("smbfs") || lowerFS.contains("nfs") || lowerFS.contains("afp") { return .network }
        if lowerName.contains("dmg") || lowerName.contains("installer") { return .diskImage }
        return .flash
    }

    private func startMonitoring() {
        guard let session = DASessionCreate(kCFAllocatorDefault) else { return }
        self.daSession = session
        let ctx = UnsafeMutableRawPointer(Unmanaged.passUnretained(self).toOpaque())

        DARegisterDiskAppearedCallback(session, nil, { _, context in
            guard let context else { return }
            let monitor = Unmanaged<VolumeMonitor>.fromOpaque(context).takeUnretainedValue()
            Task { @MainActor in monitor.refresh() }
        }, ctx)

        DARegisterDiskDisappearedCallback(session, nil, { disk, context in
            guard let context else { return }
            let monitor = Unmanaged<VolumeMonitor>.fromOpaque(context).takeUnretainedValue()
            var mountPath: String?
            if let desc = DADiskCopyDescription(disk) as? [String: Any],
               let url = desc[kDADiskDescriptionVolumePathKey as String] as? URL {
                mountPath = url.path
            }
            Task { @MainActor in
                if let mp = mountPath {
                    monitor.volumeDidDisappear.send(mp)
                }
                monitor.refresh()
            }
        }, ctx)

        DARegisterDiskDescriptionChangedCallback(session, nil, nil, { _, _, context in
            guard let context else { return }
            let monitor = Unmanaged<VolumeMonitor>.fromOpaque(context).takeUnretainedValue()
            Task { @MainActor in monitor.refresh() }
        }, ctx)

        DASessionSetDispatchQueue(session, daQueue)
    }
}
