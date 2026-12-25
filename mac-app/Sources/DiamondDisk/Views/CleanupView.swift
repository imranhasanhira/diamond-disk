import SwiftUI

public struct CleanupView: View {
    @ObservedObject var care: CareStore
    @ObservedObject var prefs: AppPreferences
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var volumeMonitor: VolumeMonitor

    @State private var selected: Set<String> = []
    @State private var showConfirm = false
    @State private var showHistory = false

    private var sorted: [JunkCategoryDTO] {
        (care.junkCategories ?? []).sorted {
            if $0.safe != $1.safe { return $0.safe && !$1.safe }
            return $0.size > $1.size
        }
    }

    private var selectedBytes: UInt64 {
        sorted.filter { selected.contains($0.id) }.reduce(0) { $0 + $1.size }
    }

    private var anyDenied: Bool {
        sorted.contains(where: \.permissionDenied)
    }

    public var body: some View {
        VStack(spacing: 0) {
            header
            Divider()

            if anyDenied {
                HStack(spacing: 8) {
                    Image(systemName: "lock.shield.fill").foregroundStyle(.orange)
                    Text("Some caches or Trash could not be read. Grant Full Disk Access for a complete cleanup.")
                        .font(.callout)
                    Spacer()
                    Button("Open Settings") { permissionManager.openFullDiskAccessSettings() }
                        .controlSize(.small)
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 8)
                .background(Color.orange.opacity(0.14))
            }

            if care.junkScanning && care.junkCategories == nil {
                VStack(spacing: 12) {
                    ProgressView()
                    Text(care.junkProgress?.phase ?? "Scanning caches, logs, and temp files…")
                        .foregroundStyle(.secondary)
                    Button("Cancel") { care.cancelJunkScan() }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if sorted.isEmpty && !care.junkScanning {
                VStack(spacing: 10) {
                    Image(systemName: "checkmark.circle").font(.system(size: 40)).foregroundStyle(.green)
                    Text("All clean").font(.title3.weight(.semibold))
                    Text("Nothing left to clear right now.").foregroundStyle(.secondary)
                    Button("Scan Again") { care.runJunkScan() }
                        .buttonStyle(.borderedProminent)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List {
                    ForEach(sorted) { cat in
                        HStack(spacing: 12) {
                            Toggle("", isOn: Binding(
                                get: { selected.contains(cat.id) },
                                set: { on in
                                    if on { selected.insert(cat.id) } else { selected.remove(cat.id) }
                                }
                            ))
                            .labelsHidden()
                            .disabled(cat.size == 0 || care.junkCleaning)

                            VStack(alignment: .leading, spacing: 2) {
                                HStack(spacing: 6) {
                                    Text(cat.name).font(.body.weight(.medium))
                                    badge(cat.safe ? "Safe" : "Review", color: cat.safe ? .green : .orange)
                                    if cat.id == "trash" || cat.id == "recycle-bin" {
                                        badge("Permanent", color: .red)
                                    }
                                }
                                Text(cat.description)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                if !cat.locations.isEmpty {
                                    Text(cat.locations.joined(separator: "  ·  "))
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(.tertiary)
                                        .lineLimit(1)
                                }
                            }
                            Spacer()
                            Text(cat.size == 0 ? "Clean" : prefs.formatBytes(cat.size))
                                .font(.body.weight(.semibold).monospacedDigit())
                        }
                        .padding(.vertical, 4)
                    }
                }
            }

            Divider()
            footer
        }
        .onAppear {
            if care.junkCategories == nil && !care.junkScanning {
                care.runJunkScan()
            } else {
                resetSelection()
            }
        }
        .onChange(of: care.junkCategories) { _ in
            resetSelection()
        }
        .sheet(isPresented: $showHistory) {
            CleanupHistorySheet(formatBytes: prefs.formatBytes) { showHistory = false }
        }
        .confirmationDialog("Remove selected items?", isPresented: $showConfirm, titleVisibility: .visible) {
            Button("Clean \(prefs.formatBytes(selectedBytes))", role: .destructive) { executeClean() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Caches and logs are removed permanently; Old Downloads move to Trash so you can restore them.")
        }
    }

    private var header: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text("Cleanup").font(.title2.weight(.bold))
                Text("Caches, temp files, and logs your apps rebuild automatically.").font(.callout).foregroundStyle(.secondary)
            }
            Spacer()
            Button("Select All") {
                selected = Set(sorted.filter { $0.size > 0 }.map(\.id))
            }
            .disabled(sorted.isEmpty || care.junkCleaning)
            Button("Select None") {
                selected.removeAll()
            }
            .disabled(selected.isEmpty || care.junkCleaning)
            Button {
                care.runJunkScan()
            } label: {
                Label(care.junkScanning ? "Scanning…" : "Rescan", systemImage: "arrow.clockwise")
            }
            .disabled(care.junkScanning || care.junkCleaning)
        }
        .padding(18)
    }

    private var footer: some View {
        HStack {
            Text("\(selected.count) selected · \(prefs.formatBytes(selectedBytes))")
                .font(.callout.monospacedDigit())
                .foregroundStyle(.secondary)
            Spacer()
            Button {
                if prefs.confirmBeforeClean {
                    showConfirm = true
                } else {
                    executeClean()
                }
            } label: {
                Label(care.junkCleaning ? "Cleaning…" : "Clean Selected", systemImage: "sparkles")
            }
            .buttonStyle(.borderedProminent)
            .disabled(selected.isEmpty || care.junkCleaning)
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 12)
        .background(.bar)
    }

    private func resetSelection() {
        selected = Set(sorted.filter { $0.safe && $0.size > 0 }.map(\.id))
    }

    private func executeClean() {
        let ids = Array(selected)
        Task {
            if let res = await care.runClean(ids: ids) {
                let extra = res.skipped.isEmpty ? "" : " · \(res.skipped.prefix(2).joined(separator: ", "))"
                care.toast("Freed \(prefs.formatBytes(res.freed))\(extra)")
                volumeMonitor.refresh()
            }
        }
    }

    private func badge(_ text: String, color: Color) -> some View {
        Text(text)
            .font(.system(size: 10, weight: .semibold))
            .padding(.horizontal, 6)
            .padding(.vertical, 1.5)
            .background(Capsule().fill(color.opacity(0.18)))
            .foregroundStyle(color)
    }
}
