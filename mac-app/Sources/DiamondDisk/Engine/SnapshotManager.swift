import Foundation

public struct APFSSnapshot: Identifiable, Hashable {
    public let id: String // snapshot name
    public let name: String
    public let timestampString: String
}

/// Enumerates and deletes local APFS snapshots on a target volume.
@MainActor
public final class SnapshotManager: ObservableObject {
    @Published public private(set) var snapshots: [APFSSnapshot] = []
    @Published public private(set) var isLoading: Bool = false

    public init() {}

    public func loadSnapshots(for mountPath: String) {
        isLoading = true
        DispatchQueue.global(qos: .utility).async {
            let parsed = Self.listViaTmutil(mountPath: mountPath)
            DispatchQueue.main.async {
                self.snapshots = parsed
                self.isLoading = false
            }
        }
    }

    nonisolated private static func listViaTmutil(mountPath: String) -> [APFSSnapshot] {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/tmutil")
        proc.arguments = ["listlocalsnapshots", mountPath]
        let pipe = Pipe()
        proc.standardOutput = pipe
        proc.standardError = Pipe()
        do {
            try proc.run()
            proc.waitUntilExit()
        } catch {
            return []
        }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        guard let output = String(data: data, encoding: .utf8) else { return [] }

        var result: [APFSSnapshot] = []
        for line in output.split(separator: "\n") {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("com.apple.") {
                // Extract timestamp if present
                let parts = trimmed.split(separator: ".")
                let ts = parts.last.map(String.init) ?? trimmed
                result.append(APFSSnapshot(id: trimmed, name: trimmed, timestampString: ts))
            }
        }
        return result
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
