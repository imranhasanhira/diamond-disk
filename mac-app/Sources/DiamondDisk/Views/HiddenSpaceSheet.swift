import SwiftUI

/// Screen 6: Hidden Space & APFS Snapshots Breakdown Sheet.
public struct HiddenSpaceSheet: View {
    public let volumeName: String
    public let mountPath: String
    public let totalUsedBytes: UInt64
    public let scannedBytes: UInt64
    public let purgeableBytes: UInt64
    public let deniedCount: Int
    public let formatBytes: (UInt64) -> String
    public let onGrantFDA: () -> Void
    public let onScanAdmin: () -> Void
    public let onDone: () -> Void

    @StateObject private var snapshotManager = SnapshotManager()
    @StateObject private var adminClient = AdminHelperClient()
    @State private var statusMessage: String?

    private var hiddenBytes: UInt64 {
        totalUsedBytes > scannedBytes ? totalUsedBytes - scannedBytes : 0
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("Hidden Space Breakdown — \(volumeName)")
                    .font(.headline)
                Spacer()
                Button("Done", action: onDone)
                    .keyboardShortcut(.defaultAction)
            }
            Divider()

            Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 5) {
                GridRow {
                    Text("Total Used (macOS)").foregroundStyle(.secondary)
                    Text(formatBytes(totalUsedBytes)).monospacedDigit()
                }
                GridRow {
                    Text("− Scanned Files").foregroundStyle(.secondary)
                    Text(formatBytes(scannedBytes)).monospacedDigit()
                }
                GridRow {
                    Text("= Hidden Space").fontWeight(.semibold)
                    Text(formatBytes(hiddenBytes)).fontWeight(.semibold).monospacedDigit()
                }
            }

            if scannedBytes > totalUsedBytes {
                Text("Note: APFS clones share physical extents, so summed file sizes exceed volume used space. Hidden Space is clamped to 0.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Divider()

            HStack {
                Text("PURGEABLE SPACE").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                Spacer()
                Text("~\(formatBytes(purgeableBytes)) (managed by macOS)").font(.caption.monospacedDigit())
            }

            HStack {
                Text("RESTRICTED FOLDERS").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                Spacer()
                Text("\(deniedCount) paths").font(.caption)
                Button("Grant Full Disk Access", action: onGrantFDA).controlSize(.small)
                Button("Scan as Administrator", action: onScanAdmin).controlSize(.small)
            }

            Divider()

            Text("LOCAL APFS SNAPSHOTS")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)

            if snapshotManager.isLoading {
                ProgressView("Checking snapshots...")
            } else if snapshotManager.snapshots.isEmpty {
                Text("No local APFS snapshots detected on \(mountPath).")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            } else {
                ScrollView {
                    VStack(spacing: 6) {
                        ForEach(snapshotManager.snapshots) { snap in
                            HStack {
                                Text(snap.name)
                                    .font(.caption.monospaced())
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Spacer()
                                Button("Delete", role: .destructive) {
                                    snapshotManager.deleteSnapshot(snap, volume: mountPath, adminClient: adminClient) { ok, err in
                                        statusMessage = ok ? "Deleted \(snap.name)" : (err ?? "Failed to delete snapshot")
                                    }
                                }
                                .controlSize(.small)
                            }
                        }
                    }
                }
                .frame(maxHeight: 150)
            }

            Text("Note: APFS snapshots share extents; exclusive per-snapshot sizes are not exposed by macOS.")
                .font(.caption2)
                .foregroundStyle(.secondary)

            if let msg = statusMessage {
                Text(msg).font(.caption).foregroundStyle(.orange)
            }
        }
        .padding(20)
        .frame(width: 520)
        .onAppear { snapshotManager.loadSnapshots(for: mountPath) }
    }
}
