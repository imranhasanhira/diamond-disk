import AppKit
import SwiftUI

public struct AppsView: View {
    @ObservedObject var care: CareStore
    @ObservedObject var prefs: AppPreferences
    @ObservedObject var volumeMonitor: VolumeMonitor

    @State private var tab: String = "apps"
    @State private var query = ""
    @State private var sortMode = "size"
    @State private var pendingUninstall: InstalledAppDTO? = nil
    @State private var showDeltaInfo = false

    // Leftovers state (all start unchecked — Review only)
    @State private var selectedLeftovers: Set<String> = []
    @State private var showLeftoverConfirm = false

    // Fixed column widths for zero horizontal layout jump across all rows
    private let dateColWidth: CGFloat = 126
    private let sizeColWidth: CGFloat = 84
    private let revealColWidth: CGFloat = 28
    private let actionColWidth: CGFloat = 112

    private var shownApps: [InstalledAppDTO] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        let filtered = (care.apps ?? []).filter {
            q.isEmpty || $0.name.lowercased().contains(q) || ($0.publisher ?? "").lowercased().contains(q)
        }
        return filtered.sorted { a, b in
            switch sortMode {
            case "name":
                return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
            case "updated":
                return (a.updated ?? 0) > (b.updated ?? 0)
            case "installed":
                return (a.installed ?? 0) > (b.installed ?? 0)
            default:
                return (a.size ?? 0) > (b.size ?? 0)
            }
        }
    }

    private var migrationItems: [LeftoverItemDTO] {
        (care.leftoversReport?.items ?? []).filter { $0.kind == "migration" }
    }

    private var orphanItems: [LeftoverItemDTO] {
        (care.leftoversReport?.items ?? []).filter { $0.kind != "migration" }
    }

    private var selectedLeftoverItems: [LeftoverItemDTO] {
        (care.leftoversReport?.items ?? []).filter { selectedLeftovers.contains($0.path) }
    }

    public var body: some View {
        VStack(spacing: 0) {
            headerBar
            Divider()

            if tab == "apps" {
                appsBody
            } else {
                leftoversBody
            }
        }
        .onAppear { care.loadApps() }
        .onChange(of: tab) { val in
            if val == "leftovers" {
                care.loadLeftovers()
            }
        }
        .confirmationDialog(
            "Move \(pendingUninstall?.name ?? "app") to Trash?",
            isPresented: Binding(get: { pendingUninstall != nil }, set: { if !$0 { pendingUninstall = nil } }),
            titleVisibility: .visible
        ) {
            Button("Move to Trash", role: .destructive) {
                guard let app = pendingUninstall else { return }
                pendingUninstall = nil
                Task {
                    let res = await CareEngine.uninstallApp(id: app.id)
                    care.toast(res.message, isError: !res.ok)
                    if res.ok {
                        care.removeInstalledApp(id: app.id)
                        volumeMonitor.refresh()
                    }
                }
            }
            Button("Cancel", role: .cancel) { pendingUninstall = nil }
        } message: {
            Text("The application bundle will be moved to Trash so you can restore it if needed.")
        }
        .confirmationDialog(
            "Move selected leftovers to Trash?",
            isPresented: $showLeftoverConfirm,
            titleVisibility: .visible
        ) {
            Button("Move \(selectedLeftovers.count) to Trash", role: .destructive) {
                trashSelectedLeftovers()
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Items are moved to Trash so you can restore them if needed. Protected migration items may require Finder administrator removal.")
        }
    }

    private var headerBar: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .center, spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Applications").font(.title2.weight(.bold))
                    reconciliationSubtitle
                }
                Spacer(minLength: 12)
                Picker("", selection: $tab) {
                    Text("Installed Apps").tag("apps")
                    if let rep = care.leftoversReport, !rep.items.isEmpty {
                        Text("Leftovers & Migration (\(rep.items.count))").tag("leftovers")
                    } else {
                        Text("Leftovers & Migration").tag("leftovers")
                    }
                }
                .labelsHidden()
                .pickerStyle(.segmented)
                .fixedSize(horizontal: true, vertical: false)
            }

            if tab == "apps" {
                HStack(spacing: 10) {
                    TextField("Search apps…", text: $query)
                        .textFieldStyle(.roundedBorder)
                        .frame(minWidth: 160, maxWidth: 260)
                    Spacer(minLength: 8)
                    HStack(spacing: 6) {
                        Image(systemName: "arrow.up.arrow.down")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .help("Sort applications")
                        Picker("", selection: $sortMode) {
                            Text("Size").tag("size")
                            Text("Name").tag("name")
                            Text("Updated").tag("updated")
                            Text("Installed").tag("installed")
                        }
                        .labelsHidden()
                        .pickerStyle(.segmented)
                        .fixedSize(horizontal: true, vertical: false)
                    }
                    .fixedSize(horizontal: true, vertical: false)

                    Button {
                        care.loadApps(force: true)
                    } label: {
                        Label("Refresh", systemImage: "arrow.clockwise")
                    }
                    .fixedSize(horizontal: true, vertical: false)
                    .disabled(care.appsBusy)
                }
            } else {
                HStack(spacing: 10) {
                    Text("Old-machine migration folders & orphaned app data (> 5 MB, untouched ≥ 30 days). Always review before trashing.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                    Spacer()
                    Button {
                        selectedLeftovers.removeAll()
                        care.loadLeftovers(force: true)
                    } label: {
                        Label(care.leftoversBusy ? "Scanning…" : "Rescan", systemImage: "arrow.clockwise")
                    }
                    .fixedSize(horizontal: true, vertical: false)
                    .disabled(care.leftoversBusy)
                }
            }
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 14)
    }

    @ViewBuilder
    private var reconciliationSubtitle: some View {
        if let inv = care.appsInventory {
            let deltaThreshold: UInt64 = 50 * 1024 * 1024
            let showDelta = (inv.folderTotalBytes ?? 0) > inv.sumAppBytes + deltaThreshold
            HStack(spacing: 6) {
                if showDelta, let ft = inv.folderTotalBytes {
                    Text("\(inv.apps.count) apps · \(prefs.formatBytes(inv.sumAppBytes)) in apps · \(prefs.formatBytes(ft)) folder total (\(prefs.formatBytes(inv.unaccountedBytes)) other)")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    Button {
                        showDeltaInfo.toggle()
                    } label: {
                        Image(systemName: "info.circle")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .help("Why do these totals differ?")
                    .popover(isPresented: $showDeltaInfo, arrowEdge: .bottom) {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("Applications Folder Reconciliation").font(.headline)
                            Text("Sum of discovered .app bundles: \(prefs.formatBytes(inv.sumAppBytes))")
                            Text("Measured /Applications + ~/Applications: \(prefs.formatBytes(ft))")
                            if inv.utilitiesBytes > 0 {
                                Text("Utilities folder: \(prefs.formatBytes(inv.utilitiesBytes))")
                            }
                            if inv.otherBytes > 0 {
                                Text("Other items (non-.app helpers, installers, hidden files): \(prefs.formatBytes(inv.otherBytes))")
                            }
                            if inv.permissionDenied {
                                Text("Note: Some subdirectories denied read access without Full Disk Access.")
                                    .foregroundStyle(.orange)
                            }
                        }
                        .font(.caption)
                        .padding(12)
                        .frame(width: 300)
                    }
                } else {
                    Text("\(inv.apps.count) apps · \(prefs.formatBytes(inv.sumAppBytes)) in apps")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
        } else {
            Text("Installed applications and disk usage").font(.callout).foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var appsBody: some View {
        // Aligned column header strip
        HStack(spacing: 12) {
            Text("Application")
            Spacer()
            Text("Installed / Updated")
                .frame(width: dateColWidth, alignment: .trailing)
            Text("Size")
                .frame(width: sizeColWidth, alignment: .trailing)
            Color.clear
                .frame(width: revealColWidth, height: 1)
            Text("Action")
                .frame(width: actionColWidth, alignment: .trailing)
        }
        .font(.caption.weight(.semibold))
        .foregroundStyle(.secondary)
        .padding(.horizontal, 26)
        .padding(.vertical, 6)
        .background(.bar.opacity(0.6))
        Divider()

        if care.appsBusy && care.appsInventory == nil {
            ProgressView("Scanning installed applications…").frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            List {
                ForEach(shownApps) { app in
                    appRow(app)
                }
            }
        }
    }

    private func appRow(_ app: InstalledAppDTO) -> some View {
        HStack(spacing: 12) {
            if let iconPath = app.iconPath, let icon = FileIconCache.shared.icon(for: iconPath) {
                Image(nsImage: icon).resizable().frame(width: 30, height: 30)
            } else {
                RoundedRectangle(cornerRadius: 7)
                    .fill(Color.accentColor.opacity(0.2))
                    .frame(width: 30, height: 30)
                    .overlay(Text(String(app.name.prefix(1)).uppercased()).font(.subheadline.weight(.semibold)))
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(app.name).font(.body.weight(.medium)).lineLimit(1)
                HStack(spacing: 5) {
                    if let ver = app.version { Text("v\(ver)") }
                    if let pub = app.publisher { Text("· \(pub)") }
                }
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            }
            Spacer(minLength: 8)

            // Fixed-width Installed / Updated dates column
            VStack(alignment: .trailing, spacing: 1) {
                if let upd = app.updated {
                    Text("Upd. \(relativeShortDate(upd))")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.primary.opacity(0.85))
                } else {
                    Text("Upd. —").font(.caption).foregroundStyle(.tertiary)
                }
                if let inst = app.installed {
                    Text("Inst. \(yearString(inst))")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                } else {
                    Text("Inst. —").font(.caption2).foregroundStyle(.tertiary)
                }
            }
            .frame(width: dateColWidth, alignment: .trailing)
            .help(dateTooltip(installed: app.installed, updated: app.updated))

            // Fixed-width Size column
            Group {
                if let sz = app.size {
                    Text(prefs.formatBytes(sz))
                        .font(.callout.monospacedDigit())
                        .foregroundStyle(.primary)
                } else {
                    Text("—").font(.callout).foregroundStyle(.tertiary)
                }
            }
            .frame(width: sizeColWidth, alignment: .trailing)

            // Fixed-width Reveal column
            Group {
                if let path = app.path {
                    Button {
                        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
                    } label: {
                        Image(systemName: "folder")
                    }
                    .buttonStyle(.plain)
                    .help("Reveal in Finder")
                } else {
                    Color.clear
                }
            }
            .frame(width: revealColWidth, alignment: .center)

            // Fixed-width Action column — button or 1-2 word reason pill (zero layout jump)
            Group {
                if app.canUninstall {
                    Button("Move to Trash") {
                        pendingUninstall = app
                    }
                    .controlSize(.small)
                } else {
                    Text(reasonLabel(app.uninstallReason))
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(Color.secondary.opacity(0.14), in: Capsule())
                        .help(reasonTooltip(app.uninstallReason))
                }
            }
            .frame(width: actionColWidth, alignment: .trailing)
        }
        .padding(.vertical, 3)
    }

    @ViewBuilder
    private var leftoversBody: some View {
        if let rep = care.leftoversReport, rep.permissionDenied {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                Text("Some ~/Library or migration folders denied access. Grant Full Disk Access in System Settings for a complete scan.")
                    .font(.caption)
                Spacer()
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 8)
            .background(Color.orange.opacity(0.12))
            Divider()
        }

        if care.leftoversBusy && care.leftoversReport == nil {
            VStack(spacing: 10) {
                ProgressView()
                Text(care.leftoversProgress?.phase ?? "Checking leftovers & migration folders…")
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if (care.leftoversReport?.items ?? []).isEmpty {
            VStack(spacing: 10) {
                Image(systemName: "checkmark.circle").font(.system(size: 38)).foregroundStyle(.green)
                Text("No stale leftovers found").font(.title3.weight(.semibold))
                Text("No unlinked migration folders or stale app data over 5 MB were detected.")
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            List {
                if !migrationItems.isEmpty {
                    Section("Migration Remnants") {
                        ForEach(migrationItems) { item in
                            leftoverRow(item)
                        }
                    }
                }
                if !orphanItems.isEmpty {
                    Section("Orphaned App Data") {
                        ForEach(orphanItems) { item in
                            leftoverRow(item)
                        }
                    }
                }
            }

            Divider()
            HStack {
                let bytes = selectedLeftoverItems.reduce(0) { $0 + $1.size }
                Text("\(selectedLeftovers.count) selected · \(prefs.formatBytes(bytes))")
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(.secondary)
                Spacer()
                Button("Move Selected to Trash") {
                    if prefs.confirmBeforeClean {
                        showLeftoverConfirm = true
                    } else {
                        trashSelectedLeftovers()
                    }
                }
                .buttonStyle(.borderedProminent)
                .disabled(selectedLeftovers.isEmpty)
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 12)
            .background(.bar)
        }
    }

    private func leftoverRow(_ item: LeftoverItemDTO) -> some View {
        HStack(spacing: 10) {
            Toggle("", isOn: Binding(
                get: { selectedLeftovers.contains(item.path) },
                set: { on in if on { selectedLeftovers.insert(item.path) } else { selectedLeftovers.remove(item.path) } }
            ))
            .labelsHidden()

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(item.name).font(.body.weight(.medium)).lineLimit(1)
                    Text("Review")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.orange)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1)
                        .background(Color.orange.opacity(0.14), in: Capsule())
                }
                Text(item.reason).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                Text(item.path).font(.caption2.monospaced()).foregroundStyle(.tertiary).lineLimit(1).truncationMode(.middle)
            }
            Spacer(minLength: 8)
            Text(relativeShortDate(item.lastModified))
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
                .frame(width: 96, alignment: .trailing)
            Text(prefs.formatBytes(item.size))
                .font(.callout.weight(.semibold).monospacedDigit())
                .frame(width: sizeColWidth, alignment: .trailing)
            Button {
                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: item.path)])
            } label: {
                Image(systemName: "folder")
            }
            .buttonStyle(.plain)
            .frame(width: revealColWidth, alignment: .center)
            .help("Reveal in Finder")
        }
        .padding(.vertical, 2)
    }

    private func trashSelectedLeftovers() {
        let paths = Array(selectedLeftovers)
        Task {
            let _ = await care.trashLeftovers(paths: paths)
            selectedLeftovers.removeAll()
            volumeMonitor.refresh()
        }
    }

    private func reasonLabel(_ code: String?) -> String {
        switch code {
        case "system": return "System"
        case "protected": return "Protected"
        default: return "Read-only"
        }
    }

    private func reasonTooltip(_ code: String?) -> String {
        switch code {
        case "system": return "Built-in Apple system application cannot be moved to Trash."
        case "protected": return "Located in a protected or read-only directory."
        default: return "This application cannot be removed here."
        }
    }

    private func relativeShortDate(_ ms: UInt64) -> String {
        let d = Date(timeIntervalSince1970: Double(ms) / 1000.0)
        let f = RelativeDateTimeFormatter()
        f.unitsStyle = .abbreviated
        return f.localizedString(for: d, relativeTo: Date())
    }

    private func yearString(_ ms: UInt64) -> String {
        let d = Date(timeIntervalSince1970: Double(ms) / 1000.0)
        let df = DateFormatter()
        df.dateFormat = "yyyy"
        return df.string(from: d)
    }

    private func dateTooltip(installed: UInt64?, updated: UInt64?) -> String {
        let df = DateFormatter()
        df.dateStyle = .medium
        df.timeStyle = .none
        let inst = installed.map { df.string(from: Date(timeIntervalSince1970: Double($0) / 1000.0)) } ?? "Unknown"
        let upd = updated.map { df.string(from: Date(timeIntervalSince1970: Double($0) / 1000.0)) } ?? "Unknown"
        return "First installed: \(inst)\nLast updated: \(upd)"
    }
}
