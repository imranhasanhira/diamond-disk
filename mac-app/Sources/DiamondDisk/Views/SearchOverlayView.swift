import SwiftUI
import CScannerCore

/// Screen 8: Instant In-Memory Search Overlay (`Cmd+F`).
public struct SearchOverlayView: View {
    public let engine: ScannerEngineProtocol
    public let formatBytes: (UInt64) -> String
    public let onSelectResult: (_ parentId: UInt32, _ nodeId: UInt32) -> Void
    public let onDismiss: () -> Void

    @State private var query: String = ""
    @State private var minSizeBytes: UInt64 = 0
    @State private var includeHidden: Bool = true
    @State private var requiredFlags: UInt16 = 0
    @State private var results: [(nodeId: UInt32, name: String, parentPath: String, sizeBytes: UInt64, parentId: UInt32, isPackage: Bool)] = []
    @State private var elapsedMs: Double = 0
    @State private var searchTask: Task<Void, Never>?

    public var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(.secondary)
                TextField("Search all scanned files and folders...", text: $query)
                    .textFieldStyle(.plain)
                    .font(.body)
                Button("Esc", action: onDismiss)
                    .keyboardShortcut(.cancelAction)
                    .controlSize(.small)
            }
            .padding(14)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    chip("All", active: minSizeBytes == 0 && requiredFlags == 0) {
                        minSizeBytes = 0; requiredFlags = 0; runDebounced()
                    }
                    chip("> 100 MB", active: minSizeBytes == 100_000_000) {
                        minSizeBytes = 100_000_000; runDebounced()
                    }
                    chip("> 1 GB", active: minSizeBytes == 1_000_000_000) {
                        minSizeBytes = 1_000_000_000; runDebounced()
                    }
                    chip("Hidden", active: includeHidden) {
                        includeHidden.toggle(); runDebounced()
                    }
                    chip("Packages", active: (requiredFlags & UInt16(DD_FLAG_PACKAGE)) != 0) {
                        requiredFlags ^= UInt16(DD_FLAG_PACKAGE); runDebounced()
                    }
                }
                .padding(.horizontal, 14)
                .padding(.bottom, 10)
            }

            Divider()

            List(results, id: \.nodeId) { row in
                HStack {
                    Image(systemName: row.isPackage ? "shippingbox.fill" : "doc.fill")
                        .foregroundStyle(row.isPackage ? .blue : .secondary)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(row.name).fontWeight(.medium).lineLimit(1)
                        Text(row.parentPath).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                    }
                    Spacer()
                    Text(formatBytes(row.sizeBytes)).font(.caption.monospacedDigit())
                }
                .contentShape(Rectangle())
                .onTapGesture {
                    onSelectResult(row.parentId, row.nodeId)
                    onDismiss()
                }
            }
            .frame(minHeight: 240, maxHeight: 340)

            Divider()

            HStack {
                Text("\(results.count) match\(results.count == 1 ? "" : "es") in \(String(format: "%.2f", elapsedMs)) ms  ·  Click to jump in Sunburst & List")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Spacer()
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
        }
        .frame(width: 580)
        .onChange(of: query) { _ in runDebounced() }
        .onAppear { runDebounced() }
    }

    private func chip(_ label: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(label, action: action)
            .controlSize(.small)
            .buttonStyle(.bordered)
            .tint(active ? .accentColor : .secondary)
    }

    private func runDebounced() {
        searchTask?.cancel()
        let q = query
        let minSz = minSizeBytes
        let flags = requiredFlags
        let incHidden = includeHidden
        let eng = engine

        searchTask = Task {
            try? await Task.sleep(nanoseconds: 50_000_000)
            guard !Task.isCancelled else { return }
            let t0 = CFAbsoluteTimeGetCurrent()
            let ids = eng.search(query: q, minSize: minSz, requiredFlags: flags, includeHidden: incHidden, maxResults: 200)
            let dt = (CFAbsoluteTimeGetCurrent() - t0) * 1000.0
            let mapped = ids.compactMap { id -> (UInt32, String, String, UInt64, UInt32, Bool)? in
                guard let sum = eng.getNodeSummary(nodeId: id) else { return nil }
                let name = eng.getNodeName(nodeId: id)
                let parentPath = URL(fileURLWithPath: eng.getFullPath(nodeId: id)).deletingLastPathComponent().path
                return (id, name, parentPath, sum.allocatedBytes, sum.parentId, (sum.flags & UInt16(DD_FLAG_PACKAGE)) != 0)
            }
            await MainActor.run {
                self.results = mapped
                self.elapsedMs = dt
            }
        }
    }
}
