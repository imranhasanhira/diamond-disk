import AppKit
import SwiftUI

public struct SpaceMapScreen: View {
    @ObservedObject var care: CareStore
    @ObservedObject var prefs: AppPreferences
    @ObservedObject var volumeMonitor: VolumeMonitor
    public var coveringEngineProvider: ((String?) -> ScannerEngineProtocol?)? = nil

    @State private var selectedSource: String = "~"

    public init(
        care: CareStore,
        prefs: AppPreferences,
        volumeMonitor: VolumeMonitor,
        coveringEngineProvider: ((String?) -> ScannerEngineProtocol?)? = nil
    ) {
        self.care = care
        self.prefs = prefs
        self.volumeMonitor = volumeMonitor
        self.coveringEngineProvider = coveringEngineProvider
    }

    public var body: some View {
        VStack(spacing: 0) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Space Map").font(.title2.weight(.bold))
                    Text("See what fills your disk. Larger bubble, more space. Drag bubbles or click to reveal.").font(.callout).foregroundStyle(.secondary)
                }
                Spacer()
                if volumeMonitor.volumes.count > 1 {
                    Picker("Source", selection: $selectedSource) {
                        Text("Home").tag("~")
                        ForEach(volumeMonitor.volumes) { vol in
                            Text(vol.name).tag(vol.mountPath)
                        }
                    }
                    .frame(maxWidth: 200)
                    .onChange(of: selectedSource) { val in
                        let target = val == "~" ? nil : val
                        care.loadSpaceSummary(rootPath: target, scanEngine: coveringEngineProvider?(target ?? NSHomeDirectory()))
                    }
                }
                Button {
                    let target = selectedSource == "~" ? nil : selectedSource
                    care.loadSpaceSummary(rootPath: target, scanEngine: coveringEngineProvider?(target ?? NSHomeDirectory()))
                } label: {
                    Label(care.spaceBusy ? "Mapping…" : "Rescan", systemImage: "arrow.clockwise")
                }
                .disabled(care.spaceBusy)
            }
            .padding(18)

            Divider()

            if let sum = care.spaceSummary, !sum.children.isEmpty {
                BubblePhysicsCanvasView(bubbles: sum.children, formatBytes: prefs.formatBytes) { item in
                    guard item.kind != "other" else { return }
                    NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: item.path)])
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding(12)

                Divider()
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 12) {
                        ForEach(sum.children) { child in
                            Button {
                                guard child.kind != "other" else { return }
                                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: child.path)])
                            } label: {
                                HStack(spacing: 6) {
                                    Text(child.name).font(.caption.weight(.medium)).lineLimit(1)
                                    Text(prefs.formatBytes(child.size)).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                                    if child.reclaimable >= 50 * 1024 * 1024 {
                                        Text("−\(prefs.formatBytes(child.reclaimable))")
                                            .font(.caption2.weight(.semibold))
                                            .foregroundStyle(.orange)
                                    }
                                }
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(.regularMaterial, in: Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 18)
                    .padding(.vertical, 10)
                }
            } else if care.spaceBusy {
                VStack(spacing: 12) {
                    ProgressView()
                    Text(care.spaceProgress?.phase ?? "Measuring folders…").foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                VStack(spacing: 12) {
                    Image(systemName: "bubbles.and.sparkles").font(.system(size: 40)).foregroundStyle(.secondary)
                    Text("No Space Map yet").font(.title3.weight(.semibold))
                    Button("Map Space") {
                        let target = selectedSource == "~" ? nil : selectedSource
                        care.loadSpaceSummary(rootPath: target, scanEngine: coveringEngineProvider?(target ?? NSHomeDirectory()))
                    }
                    .buttonStyle(.borderedProminent)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .onAppear {
            if care.spaceSummary == nil && !care.spaceBusy {
                let target = selectedSource == "~" ? nil : selectedSource
                care.loadSpaceSummary(rootPath: target, scanEngine: coveringEngineProvider?(target ?? NSHomeDirectory()))
            }
        }
    }
}
