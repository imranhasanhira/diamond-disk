import SwiftUI
import CScannerCore

public struct CleanupHistorySheet: View {
    public let formatBytes: (UInt64) -> String
    public let onDone: () -> Void
    @State private var entries: [[String: Any]] = []

    public init(formatBytes: @escaping (UInt64) -> String, onDone: @escaping () -> Void) {
        self.formatBytes = formatBytes
        self.onDone = onDone
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Cleanup History").font(.headline)
                Spacer()
                Button("Clear") {
                    _ = care_clear_operation_history()
                    load()
                }
                .controlSize(.small)
                Button("Done", action: onDone).keyboardShortcut(.defaultAction)
            }
            Divider()
            if entries.isEmpty {
                Text("No cleanup operations recorded yet.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List(0..<entries.count, id: \.self) { idx in
                    let e = entries[idx]
                    let op = (e["operation"] as? String) ?? "action"
                    let summary = (e["summary"] as? String) ?? ""
                    let freed = (e["freedBytes"] as? NSNumber)?.uint64Value ?? 0
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(op.capitalized).fontWeight(.medium)
                            Text(summary).font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Text(formatBytes(freed)).font(.caption.monospacedDigit())
                    }
                }
            }
        }
        .padding(18)
        .frame(width: 480, height: 340)
        .onAppear(perform: load)
    }

    private func load() {
        guard let ptr = care_get_operation_history_json(50) else { return }
        defer { scanner_free_string(ptr) }
        if let data = String(cString: ptr).data(using: .utf8),
           let arr = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] {
            entries = arr
        }
    }
}

public struct ProtectedPathsSection: View {
    @State private var paths: [String] = []
    @State private var categories: [String] = []
    @State private var newEntry: String = ""

    public init() {}

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Protected Paths").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            List {
                ForEach(categories, id: \.self) { cat in
                    HStack {
                        Text("category:\(cat)").font(.caption.monospaced())
                        Spacer()
                        Button(role: .destructive) {
                            _ = "category:\(cat)".withCString { care_remove_whitelist_entry($0) }
                            load()
                        } label: { Image(systemName: "minus.circle") }.buttonStyle(.plain)
                    }
                }
                ForEach(paths, id: \.self) { path in
                    HStack {
                        Text(path).font(.caption.monospaced())
                        Spacer()
                        Button(role: .destructive) {
                            _ = path.withCString { care_remove_whitelist_entry($0) }
                            load()
                        } label: { Image(systemName: "minus.circle") }.buttonStyle(.plain)
                    }
                }
            }
            .frame(height: 90)
            HStack {
                TextField("/path/to/protect or category:trash", text: $newEntry)
                Button("Add") {
                    let t = newEntry.trimmingCharacters(in: .whitespaces)
                    guard !t.isEmpty else { return }
                    _ = t.withCString { care_add_whitelist_entry($0) }
                    newEntry = ""
                    load()
                }
            }
        }
        .onAppear(perform: load)
    }

    private func load() {
        guard let ptr = care_get_whitelist_json() else { return }
        defer { scanner_free_string(ptr) }
        if let data = String(cString: ptr).data(using: .utf8),
           let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            paths = (obj["paths"] as? [String]) ?? []
            categories = (obj["categories"] as? [String]) ?? []
        }
    }
}

public struct SystemMaintenanceSection: View {
    @State private var tasks: [[String: String]] = []
    @State private var statuses: [String: String] = [:]

    public init() {}

    public var body: some View {
        Section {
            ForEach(tasks, id: \.["id"]) { task in
                let id = task["id"] ?? ""
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(task["name"] ?? id).font(.body.weight(.medium))
                        Text(statuses[id] ?? task["description"] ?? "")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("Run") {
                        runTask(id: id)
                    }
                    .controlSize(.small)
                }
                .padding(.vertical, 2)
            }
        } header: {
            Text("System Maintenance")
        }
        .onAppear(perform: load)
    }

    private func load() {
        guard let ptr = care_list_maintenance_tasks_json() else { return }
        defer { scanner_free_string(ptr) }
        if let data = String(cString: ptr).data(using: .utf8),
           let arr = try? JSONSerialization.jsonObject(with: data) as? [[String: String]] {
            tasks = arr
        }
    }

    private func runTask(id: String) {
        DispatchQueue.global(qos: .utility).async {
            guard let ptr = id.withCString({ care_run_maintenance_task_json($0) }) else { return }
            defer { scanner_free_string(ptr) }
            if let data = String(cString: ptr).data(using: .utf8),
               let arr = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]],
               let first = arr.first {
                let status = (first["status"] as? String) ?? "unknown"
                let msg = (first["message"] as? String) ?? ""
                DispatchQueue.main.async {
                    statuses[id] = "[\(status)] \(msg)"
                }
            }
        }
    }
}

public struct WorktreeInspectorView: View {
    public let path: String
    @State private var verdict: String?
    @State private var detail: String?

    public init(path: String) {
        self.path = path
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Git Worktree Inspector").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            if let verdict {
                Text(verdict).font(.caption.weight(.medium))
                if let detail { Text(detail).font(.caption2).foregroundStyle(.secondary) }
            } else {
                Button("Inspect Worktree (Offline)") { inspect() }.controlSize(.mini)
            }
        }
    }

    private func inspect() {
        DispatchQueue.global(qos: .utility).async {
            guard let ptr = path.withCString({ care_inspect_worktree_json($0) }) else { return }
            defer { scanner_free_string(ptr) }
            if let data = String(cString: ptr).data(using: .utf8),
               let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
                let v = obj["verdict"] as? String
                let b = (obj["branch"] as? String) ?? ""
                let l = (obj["localState"] as? String) ?? ""
                DispatchQueue.main.async {
                    verdict = v
                    detail = "\(b) · \(l)"
                }
            }
        }
    }
}

public struct UninstallReviewSheet: View {
    public let appName: String
    public let onConfirm: () -> Void
    public let onCancel: () -> Void

    public init(appName: String, onConfirm: @escaping () -> Void, onCancel: @escaping () -> Void) {
        self.appName = appName
        self.onConfirm = onConfirm
        self.onCancel = onCancel
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Uninstall Review — \(appName)").font(.headline)
            Text("App caches and owned state are selected by default. Personal data, browser profiles, VM libraries, and shared containers are kept unless you opt in.")
                .font(.caption)
                .foregroundStyle(.secondary)
            HStack {
                Spacer()
                Button("Cancel", action: onCancel)
                Button("Move Selected to Trash", role: .destructive, action: onConfirm)
            }
        }
        .padding(18)
        .frame(width: 460)
    }
}

public struct ProjectArtifactsCard: View {
    public init() {}
    public var body: some View {
        Text("Project Artifacts").font(.caption.weight(.semibold))
    }
}

public struct InstallersCard: View {
    public init() {}
    public var body: some View {
        Text("Installers").font(.caption.weight(.semibold))
    }
}

public struct StorageInsightsCard: View {
    public init() {}
    public var body: some View {
        Text("Storage Insights").font(.caption.weight(.semibold))
    }
}

public struct SkippedFoldersBadge: View {
    public let count: Int
    public init(count: Int) { self.count = count }
    public var body: some View {
        if count > 0 {
            Label("Skipped Folders (\(count))", systemImage: "exclamationmark.triangle")
                .font(.caption)
                .foregroundStyle(.orange)
        }
    }
}

public struct MatchesOnlyToggle: View {
    @Binding public var isOn: Bool
    public init(isOn: Binding<Bool>) { self._isOn = isOn }
    public var body: some View {
        Toggle("Matches Only", isOn: $isOn).controlSize(.small)
    }
}
