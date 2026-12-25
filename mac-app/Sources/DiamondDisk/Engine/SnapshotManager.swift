import Foundation
import CScannerCore

public struct APFSSnapshot: Identifiable, Hashable {
    public let id: String // snapshot name
    public let name: String
    public let owner: String
    public let kind: String
    public let timestampString: String
}

private struct LocalSnapshotsDTO: Decodable {
    struct Entry: Decodable {
        let name: String
        let owner: String
        let kind: String
    }
    let skippedReason: String?
    let snapshots: [Entry]
    let systemReservedNotes: [String]
}

/// Enumerates and deletes local APFS snapshots on a target volume via the network-safe Rust core.
@MainActor
public final class SnapshotManager: ObservableObject {
    @Published public private(set) var snapshots: [APFSSnapshot] = []
    @Published public private(set) var isLoading: Bool = false
    @Published public private(set) var skippedReason: String?

    public init() {}

    public func loadSnapshots(for mountPath: String) {
        isLoading = true
        skippedReason = nil
        DispatchQueue.global(qos: .utility).async {
            let (parsed, reason) = Self.listViaCore(mountPath: mountPath)
            DispatchQueue.main.async {
                self.snapshots = parsed
                self.skippedReason = reason
                self.isLoading = false
            }
        }
    }

    nonisolated private static func listViaCore(mountPath: String) -> ([APFSSnapshot], String?) {
        guard let rawPtr = mountPath.withCString({ care_list_local_snapshots_json($0) }) else {
            return ([], nil)
        }
        defer { scanner_free_string(rawPtr) }
        let json = String(cString: rawPtr)
        guard let data = json.data(using: .utf8),
              let dto = try? JSONDecoder().decode(LocalSnapshotsDTO.self, from: data) else {
            return ([], nil)
        }
        let items = dto.snapshots.map { entry in
            let parts = entry.name.split(separator: ".")
            let ts = parts.last.map(String.init) ?? entry.name
            return APFSSnapshot(
                id: entry.name,
                name: entry.name,
                owner: entry.owner,
                kind: entry.kind,
                timestampString: ts
            )
        }
        return (items, dto.skippedReason)
    }

    public func deleteSnapshot(
        _ snapshot: APFSSnapshot,
        volume: String,
        adminClient: AdminHelperClient,
        completion: @escaping (Bool, String?) -> Void
    ) {
        adminClient.deleteSnapshot(name: snapshot.name, volume: volume) { [weak self] ok, err in
            Task { @MainActor [weak self] in
                if ok {
                    self?.snapshots.removeAll { $0.id == snapshot.id }
                }
                completion(ok, err)
            }
        }
    }
}
