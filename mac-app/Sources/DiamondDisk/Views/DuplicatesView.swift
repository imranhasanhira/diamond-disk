import AppKit
import SwiftUI

public struct DuplicatesView: View {
    @ObservedObject var care: CareStore
    @ObservedObject var prefs: AppPreferences
    @ObservedObject var volumeMonitor: VolumeMonitor

    @State private var keepMap: [String: String] = [:]
    @State private var skippedGroups: Set<String> = []
    @State private var showConfirm = false

    private func keeper(for g: DuplicateGroupDTO) -> String {
        keepMap[g.hash] ?? g.files.first?.path ?? ""
    }

    private var toTrash: [(path: String, size: UInt64)] {
        (care.duplicateGroups ?? [])
            .filter { !skippedGroups.contains($0.hash) }
            .flatMap { g in
                let keep = keeper(for: g)
                return g.files.filter { $0.path != keep }.map { ($0.path, g.size) }
            }
    }

    private var totalWasted: UInt64 {
        (care.duplicateGroups ?? []).reduce(0) { $0 + $1.wastedBytes }
    }

    public var body: some View {
        VStack(spacing: 0) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Duplicates").font(.title2.weight(.bold))
                    Text("Exact byte-identical files matched by SHA-256. Keeps the newest copy by default.").font(.callout).foregroundStyle(.secondary)
                }
                Spacer()
                if totalWasted > 0 {
                    VStack(alignment: .trailing) {
                        Text("Wasted").font(.caption).foregroundStyle(.secondary)
                        Text(prefs.formatBytes(totalWasted)).font(.title3.weight(.bold).monospacedDigit()).foregroundStyle(.orange)
                    }
                    .padding(.trailing, 8)
                }
                Button {
                    care.loadDuplicates(force: true)
                } label: {
                    Label(care.duplicatesBusy ? "Comparing…" : "Rescan", systemImage: "arrow.clockwise")
                }
                .disabled(care.duplicatesBusy)
            }
            .padding(18)

            Divider()

            if care.duplicatesBusy && care.duplicateGroups == nil {
                VStack(spacing: 12) {
                    ProgressView(value: (care.duplicatesProgress?.total ?? 0) > 0 ? Double(care.duplicatesProgress?.done ?? 0) / Double(care.duplicatesProgress?.total ?? 1) : nil)
                        .frame(maxWidth: 320)
                    Text(care.duplicatesProgress?.phase ?? "Looking for duplicate files…").foregroundStyle(.secondary)
                    Button("Cancel") { care.cancelDuplicates() }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if (care.duplicateGroups ?? []).isEmpty {
                VStack(spacing: 10) {
                    Image(systemName: "checkmark.seal").font(.system(size: 38)).foregroundStyle(.green)
                    Text("No duplicates found").font(.title3.weight(.semibold))
                    Text("Your media folders look tidy.").foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List {
                    ForEach((care.duplicateGroups ?? []).prefix(30)) { group in
                        let keep = keeper(for: group)
                        let skip = skippedGroups.contains(group.hash)
                        Section {
                            ForEach(group.files) { file in
                                HStack(spacing: 10) {
                                    Button {
                                        keepMap[group.hash] = file.path
                                    } label: {
                                        Image(systemName: file.path == keep ? "checkmark.circle.fill" : "circle")
                                            .foregroundStyle(file.path == keep ? .green : .secondary)
                                    }
                                    .buttonStyle(.plain)
                                    Text(file.path)
                                        .font(.caption.monospaced())
                                        .lineLimit(1)
                                        .truncationMode(.middle)
                                    Spacer()
                                    if file.path == keep {
                                        Text("Keep")
                                            .font(.caption2.weight(.semibold))
                                            .padding(.horizontal, 6)
                                            .padding(.vertical, 1)
                                            .background(Capsule().fill(Color.green.opacity(0.18)))
                                            .foregroundStyle(.green)
                                    }
                                    Button {
                                        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: file.path)])
                                    } label: {
                                        Image(systemName: "folder")
                                    }
                                    .buttonStyle(.plain)
                                }
                                .opacity(skip ? 0.5 : 1.0)
                            }
                        } header: {
                            HStack {
                                Text("\(group.files.count) copies · \(prefs.formatBytes(group.size)) each")
                                Spacer()
                                Toggle("Skip group", isOn: Binding(
                                    get: { skip },
                                    set: { on in if on { skippedGroups.insert(group.hash) } else { skippedGroups.remove(group.hash) } }
                                ))
                                .toggleStyle(.switch)
                                .controlSize(.mini)
                            }
                        }
                    }
                }
            }

            Divider()
            HStack {
                let bytes = toTrash.reduce(0) { $0 + $1.size }
                Text("\(toTrash.count) extra copies selected · \(prefs.formatBytes(bytes))")
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(.secondary)
                Spacer()
                Button("Move Copies to Trash") {
                    if prefs.confirmBeforeClean { showConfirm = true } else { trashExtras() }
                }
                .buttonStyle(.borderedProminent)
                .disabled(toTrash.isEmpty)
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 12)
            .background(.bar)
        }
        .onAppear {
            care.loadDuplicates()
        }
        .confirmationDialog("Move duplicate copies to Trash?", isPresented: $showConfirm, titleVisibility: .visible) {
            Button("Move \(toTrash.count) Copies to Trash", role: .destructive) { trashExtras() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("The selected copy in each group stays intact. Extras move to Trash so you can restore them.")
        }
    }

    private func trashExtras() {
        let targets = toTrash
        let fm = FileManager()
        var moved = 0
        var freed: UInt64 = 0
        var gone = Set<String>()
        for item in targets {
            do {
                try fm.trashItem(at: URL(fileURLWithPath: item.path), resultingItemURL: nil)
                moved += 1
                freed += item.size
                gone.insert(item.path)
            } catch {
                // keep on error
            }
        }
        care.duplicateGroups = care.duplicateGroups?.compactMap { g in
            let remaining = g.files.filter { !gone.contains($0.path) }
            guard remaining.count > 1 else { return nil }
            return DuplicateGroupDTO(hash: g.hash, size: g.size, files: remaining)
        }
        care.toast("Moved \(moved) duplicate\(moved == 1 ? "" : "s") (\(prefs.formatBytes(freed))) to Trash")
        volumeMonitor.refresh()
    }
}
