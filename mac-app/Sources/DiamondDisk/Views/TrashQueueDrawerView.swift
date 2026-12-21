import SwiftUI
import DiamondDiskShared

/// Trash Queue dock: items marked for trash, permanent-delete confirmation, and a drop target
/// for dragging files/chart segments ("Drag files here to mark for trash").
public struct TrashQueueDrawerView: View {
    @ObservedObject var deletionManager: DeletionManager
    public let formatBytes: (UInt64) -> String
    public let onExecuteTrash: () -> Void
    public let onExecutePermanent: () -> Void
    /// Called with a dragged node id (`dd-node:<id>` payload).
    public var onDropNode: (UInt32) -> Void = { _ in }

    @State private var isExpanded = false
    @State private var showPermanentConfirm = false
    @State private var isDropTargeted = false

    public static let dragPrefix = "dd-node:"

    public init(
        deletionManager: DeletionManager,
        formatBytes: @escaping (UInt64) -> String,
        onExecuteTrash: @escaping () -> Void,
        onExecutePermanent: @escaping () -> Void,
        onDropNode: @escaping (UInt32) -> Void = { _ in }
    ) {
        self.deletionManager = deletionManager
        self.formatBytes = formatBytes
        self.onExecuteTrash = onExecuteTrash
        self.onExecutePermanent = onExecutePermanent
        self.onDropNode = onDropNode
    }

    private var count: Int { deletionManager.markedForTrashItems.count }
    private var itemsLabel: String { "\(count) item\(count == 1 ? "" : "s")" }

    public var body: some View {
        VStack(spacing: 0) {
            if isExpanded && count > 0 {
                VStack(spacing: 8) {
                    HStack {
                        Text("MARKED FOR TRASH")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                        Spacer()
                        Text("\(itemsLabel) · \(formatBytes(deletionManager.totalMarkedBytes))")
                            .font(.caption.monospacedDigit())
                    }
                    ScrollView {
                        VStack(spacing: 4) {
                            ForEach(deletionManager.markedForTrashItems) { item in
                                HStack(spacing: 8) {
                                    Button {
                                        deletionManager.unmarkForTrash(nodeId: item.id)
                                    } label: {
                                        Image(systemName: "xmark.circle.fill")
                                            .foregroundStyle(.secondary)
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityLabel("Unmark \(item.name) for trash")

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
                if count == 0 {
                    Label("Drag files here to mark for trash", systemImage: "trash")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    Spacer()
                } else {
                    Button {
                        withAnimation(.easeOut(duration: 0.16)) { isExpanded.toggle() }
                    } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "trash.fill")
                            Text("Trash Queue (\(count)) · \(formatBytes(deletionManager.totalMarkedBytes))")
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

                    Button("Move to Trash (\(formatBytes(deletionManager.totalMarkedBytes)))") {
                        onExecuteTrash()
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(deletionManager.isDeleting)
                }
            }
            .padding(.horizontal, 14)
            .frame(height: 38)
        }
        .background(isDropTargeted ? AnyShapeStyle(Color.accentColor.opacity(0.18)) : AnyShapeStyle(.regularMaterial))
        .overlay(alignment: .top) { Divider() }
        .onDrop(of: [.plainText], isTargeted: $isDropTargeted) { providers in
            guard let provider = providers.first else { return false }
            _ = provider.loadObject(ofClass: NSString.self) { obj, _ in
                guard let str = obj as? String, str.hasPrefix(Self.dragPrefix),
                      let id = UInt32(str.dropFirst(Self.dragPrefix.count)) else { return }
                DispatchQueue.main.async { onDropNode(id) }
            }
            return true
        }
        .sheet(isPresented: $showPermanentConfirm) {
            VStack(spacing: 16) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.system(size: 36))
                    .foregroundStyle(.red)
                Text("Permanently Delete \(itemsLabel.capitalized)?")
                    .font(.headline)
                Text("You are about to permanently remove \(formatBytes(deletionManager.totalMarkedBytes)). This action bypasses the Trash and cannot be undone.")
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
