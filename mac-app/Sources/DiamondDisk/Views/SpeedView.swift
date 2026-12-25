import SwiftUI

public struct SpeedView: View {
    @ObservedObject var care: CareStore

    private let groups: [(String, String, Color)] = [
        ("high", "High impact", .red),
        ("medium", "Medium impact", .orange),
        ("low", "Low impact", .green),
    ]

    public var body: some View {
        VStack(spacing: 0) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Speed").font(.title2.weight(.bold))
                    Text("Choose which LaunchAgents start when you log in. Nothing is deleted.").font(.callout).foregroundStyle(.secondary)
                }
                Spacer()
                Button {
                    care.loadStartup(force: true)
                } label: {
                    Label("Refresh", systemImage: "arrow.clockwise")
                }
                .disabled(care.startupBusy)
            }
            .padding(18)

            Divider()

            if care.startupBusy && care.startupItems == nil {
                ProgressView("Checking startup items…").frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if (care.startupItems ?? []).isEmpty {
                VStack(spacing: 8) {
                    Image(systemName: "gauge.with.dots.needle.67percent").font(.system(size: 38)).foregroundStyle(.secondary)
                    Text("No LaunchAgents found").font(.title3.weight(.semibold))
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List {
                    ForEach(groups, id: \.0) { impact, title, color in
                        let items = (care.startupItems ?? []).filter { $0.impact == impact }
                        if !items.isEmpty {
                            Section {
                                ForEach(items) { item in
                                    HStack(spacing: 12) {
                                        VStack(alignment: .leading, spacing: 2) {
                                            HStack(spacing: 6) {
                                                Text(item.name).font(.body.weight(.medium))
                                                if item.needsAdmin {
                                                    Image(systemName: "lock.fill")
                                                        .font(.caption2)
                                                        .foregroundStyle(.secondary)
                                                        .help("Requires administrator password")
                                                }
                                            }
                                            Text(item.location)
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                        }
                                        Spacer()
                                        Toggle("", isOn: Binding(
                                            get: { item.enabled },
                                            set: { val in care.toggleStartup(id: item.id, enabled: val) }
                                        ))
                                        .labelsHidden()
                                        .toggleStyle(.switch)
                                        .disabled(!item.canToggle)
                                    }
                                    .padding(.vertical, 2)
                                }
                            } header: {
                                HStack(spacing: 6) {
                                    Circle().fill(color).frame(width: 8, height: 8)
                                    Text("\(title) (\(items.count))")
                                }
                            }
                        }
                    }
                    SystemMaintenanceSection()
                }
            }
        }
        .onAppear { care.loadStartup() }
    }
}
