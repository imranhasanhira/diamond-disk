import SwiftUI
import DiamondDiskShared

/// Screen 5: Deletion Collector staged drawer + permanent delete confirmation sheet.
public struct CollectorDrawerView: View {
    @ObservedObject var deletionManager: DeletionManager
    public let formatBytes: (UInt64) -> String
    public let onExecuteTrash: () -> Void
    public let onExecutePermanent: () -> Void

    @State private var isExpanded = false
    @State private var showPermanentConfirm = false

    public var body: some View {
        VStack(spacing: 0) {
            if isExpanded {
                VStack(spacing: 8) {
                    HStack {
                        Text("DELETION COLLECTOR")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                        Spacer()
                        Text("\(deletionManager.stagedItems.count) item\(deletionManager.stagedItems.count == 1 ? "" : "s") · \(formatBytes(deletionManager.totalStagedBytes))")
                            .font(.caption.monospacedDigit())
                    }
                    ScrollView {
                        VStack(spacing: 4) {
                            ForEach(deletionManager.stagedItems) { item in
                                HStack(spacing: 8) {
                                    Button {
                                        deletionManager.remove(nodeId: item.id)
                                    } label: {
                                        Image(systemName: "xmark.circle.fill")
                                            .foregroundStyle(.secondary)
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityLabel("Remove \(item.name) from collector")

                                    Text(item.fullPath)
                                        .font(.caption.monospaced())
                                        .lineLimit(1)
                                        .truncationMode(.middle)
                                    Spacer()
                                    Text(formatBytes(item.sizeBytes))
                                        .font(.caption.monospacedDigit())
                                    if case .softWarning(let reason) = item.verdict {
                                        Text("⚠Lib")
                                            .font(.caption2.weight(.semibold))
                                            .padding(.horizontal, 5)
                                            .padding(.vertical, 1)
                                            .background(Capsule().fill(Color.orange.opacity(0.2)))
                                            .foregroundStyle(.orange)
                                            .help(reason)
                                    } else {
                                        Text("Safe")
                                            .font(.caption2.weight(.semibold))
                                            .padding(.horizontal, 5)
                                            .padding(.vertical, 1)
                                            .background(Capsule().fill(Color.green.opacity(0.18)))
                                            .foregroundStyle(.green)
                                    }
                                }
                            }
                        }
                    }
                    .frame(maxHeight: 140)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                Divider()
            }

            HStack(spacing: 12) {
                Button {
                    withAnimation(.easeOut(duration: 0.16)) { isExpanded.toggle() }
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "trash.fill")
                        Text("Collector: \(deletionManager.stagedItems.count) item\(deletionManager.stagedItems.count == 1 ? "" : "s") · \(formatBytes(deletionManager.totalStagedBytes))")
                            .monospacedDigit()
                        Image(systemName: isExpanded ? "chevron.down" : "chevron.up")
                            .font(.caption2)
                    }
                }
                .buttonStyle(.plain)

                Spacer()

                Button("Clear") { deletionManager.clear() }
                    .disabled(deletionManager.isDeleting)

                Button("Delete Permanently…") {
                    showPermanentConfirm = true
                }
                .disabled(deletionManager.isDeleting)

                Button("Move to Trash (\(formatBytes(deletionManager.totalStagedBytes)))") {
                    onExecuteTrash()
                }
                .buttonStyle(.borderedProminent)
                .disabled(deletionManager.isDeleting)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
        }
        .background(.regularMaterial)
        .overlay(alignment: .top) { Divider() }
        .sheet(isPresented: $showPermanentConfirm) {
            VStack(spacing: 16) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.system(size: 36))
                    .foregroundStyle(.red)
                Text("Permanently Delete \(deletionManager.stagedItems.count) Item\(deletionManager.stagedItems.count == 1 ? "" : "s")?")
                    .font(.headline)
                Text("You are about to permanently remove \(formatBytes(deletionManager.totalStagedBytes)). This action bypasses the Trash and cannot be undone.")
                    .font(.callout)
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
                HStack(spacing: 12) {
                    Button("Cancel") { showPermanentConfirm = false }
                        .keyboardShortcut(.cancelAction)
                    Button("Delete Permanently", role: .destructive) {
                        showPermanentConfirm = false
                        onExecutePermanent()
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
                }
            }
            .padding(24)
            .frame(width: 400)
        }
    }
}
