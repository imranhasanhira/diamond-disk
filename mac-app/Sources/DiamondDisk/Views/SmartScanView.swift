import SwiftUI

public struct SmartScanView: View {
    @ObservedObject var care: CareStore
    @ObservedObject var prefs: AppPreferences
    @ObservedObject var volumeMonitor: VolumeMonitor
    public var onNavigate: (SidebarSection) -> Void

    @State private var confirmClean = false

    public var body: some View {
        ScrollView {
            VStack(spacing: 20) {
                heroCard
                summaryGrid
                bubblePreview
            }
            .padding(24)
        }
        .onAppear {
            if care.junkCategories == nil && !care.junkScanning { care.runJunkScan() }
            if care.spaceSummary == nil && !care.spaceBusy { care.loadSpaceSummary() }
            care.loadStartup()
            care.loadProtection()
            care.loadApps()
        }
        .confirmationDialog(
            "Clean safe caches and logs?",
            isPresented: $confirmClean,
            titleVisibility: .visible
        ) {
            Button("Clean \(prefs.formatBytes(care.safeReclaimableBytes))", role: .destructive) {
                Task {
                    let ids = (care.junkCategories ?? []).filter(\.safe).map(\.id)
                    if let res = await care.runClean(ids: ids) {
                        let extra = res.skipped.isEmpty ? "" : " · \(res.skipped.prefix(2).joined(separator: ", "))"
                        care.toast("Freed \(prefs.formatBytes(res.freed))\(extra)")
                        volumeMonitor.refresh()
                    }
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Only regenerable caches, logs, and old temp files are removed. Your personal files stay untouched.")
        }
    }

    private var heroCard: some View {
        HStack(spacing: 24) {
            VStack(alignment: .leading, spacing: 6) {
                Text(care.junkScanning ? "Scanning your Mac…" : (care.safeReclaimableBytes > 0 ? "Ready to reclaim" : "Looking clean"))
                    .font(.headline)
                    .foregroundStyle(.secondary)
                Text(prefs.formatBytes(care.safeReclaimableBytes))
                    .font(.system(size: 46, weight: .bold).monospacedDigit())
                if care.junkScanning, let p = care.junkProgress {
                    ProgressView(value: p.total > 0 ? Double(p.done) / Double(p.total) : nil)
                        .frame(maxWidth: 320)
                    Text(p.phase)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else if let dt = care.lastScanAt {
                    Text("Last scanned \(dt.formatted(.relative(presentation: .named)))")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            Spacer()
            if care.junkScanning {
                Button("Cancel") { care.cancelJunkScan() }
                    .controlSize(.large)
            } else if care.safeReclaimableBytes > 0 {
                Button {
                    if prefs.confirmBeforeClean {
                        confirmClean = true
                    } else {
                        Task {
                            let ids = (care.junkCategories ?? []).filter(\.safe).map(\.id)
                            if let res = await care.runClean(ids: ids) {
                                care.toast("Freed \(prefs.formatBytes(res.freed))")
                                volumeMonitor.refresh()
                            }
                        }
                    }
                } label: {
                    Label(care.junkCleaning ? "Cleaning…" : "Clean Safe Junk", systemImage: "sparkles")
                        .frame(minWidth: 160)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .disabled(care.junkCleaning)
            } else {
                Button {
                    care.runJunkScan()
                } label: {
                    Label("Scan Again", systemImage: "arrow.clockwise")
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
            }
        }
        .padding(24)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
    }

    private var summaryGrid: some View {
        let startupOn = (care.startupItems ?? []).filter(\.enabled).count
        let protScore = care.protection.map { "\($0.score)/100" } ?? "…"
        let appCount = care.apps.map { "\($0.count) apps" } ?? "…"

        return LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible()), GridItem(.flexible()), GridItem(.flexible())], spacing: 14) {
            summaryCard(title: "Cleanup", value: prefs.formatBytes(care.safeReclaimableBytes), subtitle: "Safe caches & logs", icon: "trash.slash", color: .orange) {
                onNavigate(.cleanup)
            }
            summaryCard(title: "Speed", value: "\(startupOn)", subtitle: "Startup items on", icon: "gauge.with.dots.needle.67percent", color: .blue) {
                onNavigate(.speed)
            }
            summaryCard(title: "Protection", value: protScore, subtitle: care.protection?.provider ?? "Checking…", icon: "checkmark.shield", color: .green) {
                onNavigate(.protection)
            }
            summaryCard(title: "Applications", value: appCount, subtitle: "Review & uninstall", icon: "square.grid.2x2", color: .purple) {
                onNavigate(.apps)
            }
        }
    }

    private func summaryCard(title: String, value: String, subtitle: String, icon: String, color: Color, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Image(systemName: icon)
                        .foregroundStyle(color)
                    Text(title)
                        .font(.subheadline.weight(.semibold))
                    Spacer()
                    Image(systemName: "chevron.right")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                Text(value)
                    .font(.title2.weight(.bold).monospacedDigit())
                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
            .contentShape(RoundedRectangle(cornerRadius: 12))
        }
        .buttonStyle(.plain)
    }

    private var bubblePreview: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Space Map Preview")
                    .font(.headline)
                Spacer()
                Button("Open Space Map") { onNavigate(.spaceMap) }
                    .controlSize(.small)
            }
            if let sum = care.spaceSummary, !sum.children.isEmpty {
                BubblePhysicsCanvasView(bubbles: Array(sum.children.prefix(10)), formatBytes: prefs.formatBytes) { _ in
                    onNavigate(.spaceMap)
                }
                .frame(height: 280)
            } else if care.spaceBusy {
                HStack {
                    ProgressView().controlSize(.small)
                    Text("Measuring home folders…").foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, minHeight: 160)
            } else {
                Text("Run a scan to preview where your space is used.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 120)
            }
        }
        .padding(18)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
    }
}
