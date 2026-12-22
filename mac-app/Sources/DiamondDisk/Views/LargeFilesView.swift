import AppKit
import SwiftUI

public struct LargeFilesView: View {
    @ObservedObject var care: CareStore
    @ObservedObject var prefs: AppPreferences
    @ObservedObject var volumeMonitor: VolumeMonitor
    public var coveringEngineProvider: (() -> ScannerEngineProtocol?)? = nil

    @State private var filter: String = "all"
    @State private var sortByOldest: Bool = false
    @State private var selected: Set<String> = []
    @State private var showConfirm = false
    @State private var showCustomThreshold = false
    @State private var customMbText = ""
    @State private var debounceTask: Task<Void, Never>? = nil

    private let thresholdPresets: [(String, Int)] = [
        ("50 MB", 50),
        ("100 MB", 100),
        ("250 MB", 250),
        ("500 MB", 500),
        ("1 GB", 1024),
        ("2 GB", 2048),
    ]

    private let filters: [(String, String)] = [
        ("all", "All"),
        ("video", "Videos"),
        ("archive", "Archives"),
        ("disk-image", "Disk images"),
        ("installer", "Installers"),
        ("other", "Other"),
    ]

    // Fixed trailing column widths for zero layout jump
    private let dateColWidth: CGFloat = 96
    private let revealColWidth: CGFloat = 28
    private let sizeColWidth: CGFloat = 84

    public init(
        care: CareStore,
        prefs: AppPreferences,
        volumeMonitor: VolumeMonitor,
        coveringEngineProvider: (() -> ScannerEngineProtocol?)? = nil
    ) {
        self.care = care
        self.prefs = prefs
        self.volumeMonitor = volumeMonitor
        self.coveringEngineProvider = coveringEngineProvider
    }

    private var minBytes: UInt64 {
        UInt64(max(10, prefs.largeFileMinMb)) * 1024 * 1024
    }

    private func bucket(_ kind: String) -> String {
        ["video", "archive", "disk-image", "installer"].contains(kind) ? kind : "other"
    }

    private var shown: [LargeFileDTO] {
        let base = (care.largeFiles ?? []).filter { filter == "all" || bucket($0.kind) == filter }
        return base.sorted { sortByOldest ? $0.modified < $1.modified : $0.size > $1.size }
    }

    private var selectedItems: [LargeFileDTO] {
        (care.largeFiles ?? []).filter { selected.contains($0.path) }
    }

    public var body: some View {
        VStack(spacing: 0) {
            header
            Divider()
            filterBar
            Divider()

            if care.largeFilesBusy {
                liveScanBanner
                Divider()
            }

            if shown.isEmpty && care.largeFilesBusy {
                VStack(spacing: 12) {
                    ProgressView()
                    Text(care.largeFilesProgress?.phase ?? "Looking for large files…").foregroundStyle(.secondary)
                    if let cur = care.largeFilesProgress?.current, !cur.isEmpty {
                        Text(cur).font(.caption2.monospaced()).foregroundStyle(.tertiary).lineLimit(1).truncationMode(.middle)
                    }
                    Button("Cancel") { care.cancelLargeFiles() }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if shown.isEmpty {
                VStack(spacing: 10) {
                    Image(systemName: "doc.badge.clock").font(.system(size: 38)).foregroundStyle(.secondary)
                    Text("No large files found").font(.title3.weight(.semibold))
                    Text("Files over \(prefs.largeFileMinMb) MB will appear here.").foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                // Aligned column header strip
                HStack(spacing: 10) {
                    Text("File")
                    Spacer()
                    Text("Modified")
                        .frame(width: dateColWidth, alignment: .trailing)
                    Color.clear
                        .frame(width: revealColWidth, height: 1)
                    Text("Size")
                        .frame(width: sizeColWidth, alignment: .trailing)
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 26)
                .padding(.vertical, 6)
                .background(.bar.opacity(0.6))
                Divider()

                List {
                    ForEach(shown) { file in
                        HStack(spacing: 10) {
                            Toggle("", isOn: Binding(
                                get: { selected.contains(file.path) },
                                set: { on in if on { selected.insert(file.path) } else { selected.remove(file.path) } }
                            ))
                            .labelsHidden()

                            if let icon = FileIconCache.shared.icon(for: file.path) {
                                Image(nsImage: icon).resizable().frame(width: 24, height: 24)
                            } else {
                                Image(systemName: "doc").frame(width: 24, height: 24).foregroundStyle(.secondary)
                            }

                            VStack(alignment: .leading, spacing: 2) {
                                Text(file.name).font(.body.weight(.medium)).lineLimit(1)
                                Text(file.path).font(.caption2.monospaced()).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                            }
                            Spacer(minLength: 8)
                            Text(shortDate(file.modified))
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.secondary)
                                .frame(width: dateColWidth, alignment: .trailing)
                            Button {
                                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: file.path)])
                            } label: {
                                Image(systemName: "folder")
                            }
                            .buttonStyle(.plain)
                            .frame(width: revealColWidth, alignment: .center)
                            .help("Reveal in Finder")
                            Text(prefs.formatBytes(file.size))
                                .font(.body.weight(.semibold).monospacedDigit())
                                .frame(width: sizeColWidth, alignment: .trailing)
                        }
                        .padding(.vertical, 2)
                    }
                }
            }

            Divider()
            HStack {
                let bytes = selectedItems.reduce(0) { $0 + $1.size }
                Text("\(selected.count) selected · \(prefs.formatBytes(bytes))")
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(.secondary)
                Spacer()
                Button("Move Selected to Trash") {
                    if prefs.confirmBeforeClean { showConfirm = true } else { trashSelected() }
                }
                .buttonStyle(.borderedProminent)
                .disabled(selected.isEmpty)
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 12)
            .background(.bar)
        }
        .onAppear {
            care.loadLargeFiles(minBytes: minBytes, scanEngine: coveringEngineProvider?())
        }
        .onChange(of: prefs.largeFileMinMb) { _ in
            debounceTask?.cancel()
            debounceTask = Task {
                try? await Task.sleep(nanoseconds: 350_000_000)
                guard !Task.isCancelled else { return }
                care.loadLargeFiles(minBytes: minBytes, scanEngine: coveringEngineProvider?())
            }
        }
        .confirmationDialog("Move selected files to Trash?", isPresented: $showConfirm, titleVisibility: .visible) {
            Button("Move \(selected.count) to Trash", role: .destructive) { trashSelected() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("You can restore these files from Trash at any time.")
        }
    }

    private var liveScanBanner: some View {
        HStack(spacing: 10) {
            ProgressView().controlSize(.small)
            if let p = care.largeFilesProgress {
                Text("\(p.phase) · \(p.done.formatted()) files checked · \(care.largeFiles?.count ?? 0) found")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.primary)
                if !p.current.isEmpty {
                    Text(p.current)
                        .font(.caption2.monospaced())
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            } else {
                Text("Scanning for large files…").font(.caption)
            }
            Spacer()
            Button("Cancel") { care.cancelLargeFiles() }
                .controlSize(.small)
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 8)
        .background(Color.accentColor.opacity(0.08))
    }

    private var header: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Large Files").font(.title2.weight(.bold))
                Text("Biggest files (≥ \(thresholdLabel(prefs.largeFileMinMb))) across your home folder and local drives.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)

            Menu {
                ForEach(thresholdPresets, id: \.1) { label, mb in
                    Button {
                        prefs.largeFileMinMb = mb
                        care.loadLargeFiles(minBytes: UInt64(mb) * 1024 * 1024, scanEngine: coveringEngineProvider?(), force: true)
                    } label: {
                        HStack {
                            Text("≥ \(label)")
                            if prefs.largeFileMinMb == mb {
                                Image(systemName: "checkmark")
                            }
                        }
                    }
                }
                Divider()
                Button("Custom…") {
                    customMbText = "\(prefs.largeFileMinMb)"
                    showCustomThreshold = true
                }
            } label: {
                Label("≥ \(thresholdLabel(prefs.largeFileMinMb))", systemImage: "slider.horizontal.3")
            }
            .fixedSize(horizontal: true, vertical: false)
            .popover(isPresented: $showCustomThreshold, arrowEdge: .bottom) {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Minimum file size (MB)").font(.headline)
                    HStack {
                        TextField("10–100000", text: $customMbText)
                            .textFieldStyle(.roundedBorder)
                            .frame(width: 110)
                            .onSubmit { applyCustomThreshold() }
                        Button("Apply") { applyCustomThreshold() }
                            .buttonStyle(.borderedProminent)
                    }
                    Text("Range: 10 MB to 100,000 MB").font(.caption2).foregroundStyle(.secondary)
                }
                .padding(12)
            }

            HStack(spacing: 6) {
                Image(systemName: "arrow.up.arrow.down")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .help("Sort large files")
                Picker("", selection: $sortByOldest) {
                    Text("Largest").tag(false)
                    Text("Oldest").tag(true)
                }
                .labelsHidden()
                .pickerStyle(.segmented)
                .fixedSize(horizontal: true, vertical: false)
            }
            .fixedSize(horizontal: true, vertical: false)

            Button {
                care.loadLargeFiles(minBytes: minBytes, scanEngine: coveringEngineProvider?(), force: true)
            } label: {
                Label(care.largeFilesBusy ? "Scanning…" : "Rescan", systemImage: "arrow.clockwise")
            }
            .fixedSize(horizontal: true, vertical: false)
            .disabled(care.largeFilesBusy)
        }
        .padding(18)
    }

    private var filterBar: some View {
        HStack(spacing: 8) {
            ForEach(filters, id: \.0) { id, label in
                let count = (care.largeFiles ?? []).filter { id == "all" || bucket($0.kind) == id }.count
                Button {
                    filter = id
                } label: {
                    Text("\(label) (\(count))")
                        .font(.caption.weight(filter == id ? .semibold : .regular))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 4)
                        .background(filter == id ? Color.accentColor.opacity(0.18) : Color.secondary.opacity(0.08), in: Capsule())
                }
                .buttonStyle(.plain)
            }
            Spacer()
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 8)
    }

    private func applyCustomThreshold() {
        let trimmed = customMbText.trimmingCharacters(in: .whitespaces)
        if let val = Int(trimmed) {
            let clamped = min(100_000, max(10, val))
            prefs.largeFileMinMb = clamped
            care.loadLargeFiles(minBytes: UInt64(clamped) * 1024 * 1024, scanEngine: coveringEngineProvider?(), force: true)
        }
        showCustomThreshold = false
    }

    private func thresholdLabel(_ mb: Int) -> String {
        if mb >= 1024 && mb % 1024 == 0 {
            return "\(mb / 1024) GB"
        }
        return "\(mb) MB"
    }

    private func shortDate(_ ms: UInt64) -> String {
        guard ms > 0 else { return "—" }
        let d = Date(timeIntervalSince1970: Double(ms) / 1000.0)
        let df = DateFormatter()
        df.dateStyle = .medium
        df.timeStyle = .none
        return df.string(from: d)
    }

    private func trashSelected() {
        let targets = selectedItems
        Task {
            var trashed: Set<String> = []
            let fm = FileManager()
            for item in targets {
                do {
                    try fm.trashItem(at: URL(fileURLWithPath: item.path), resultingItemURL: nil)
                    trashed.insert(item.path)
                } catch {
                    care.toast("Could not move \(item.name) to Trash", isError: true)
                }
            }
            if !trashed.isEmpty {
                care.largeFiles = care.largeFiles?.filter { !trashed.contains($0.path) }
                selected.subtract(trashed)
                care.toast("Moved \(trashed.count) file(s) to Trash")
                volumeMonitor.refresh()
            }
        }
    }
}
