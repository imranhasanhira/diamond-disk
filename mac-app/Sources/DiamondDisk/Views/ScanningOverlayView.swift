import SwiftUI

/// Semi-transparent scanning HUD drawn over the live visualization.
public struct ScanningOverlayView: View {
    @ObservedObject var session: ScanSession
    @ObservedObject var prefs: AppPreferences
    public var onCancel: () -> Void
    @State private var lastDockUpdate: Date = .distantPast

    public init(session: ScanSession, prefs: AppPreferences, onCancel: @escaping () -> Void) {
        self.session = session
        self.prefs = prefs
        self.onCancel = onCancel
    }

    public var body: some View {
        ZStack {
            Color.black.opacity(0.28)
            VStack(spacing: 18) {
                if session.progress.state == .error {
                    errorStateCard
                } else {
                    progressRingView
                    metricsRow
                    Group {
                        if session.progress.permissionDeniedCount > 0 {
                            Label("\(session.progress.permissionDeniedCount) protected folders skipped so far", systemImage: "exclamationmark.triangle.fill")
                                .font(.callout.monospacedDigit())
                                .foregroundStyle(.orange)
                        } else {
                            Text(" ")
                                .font(.callout)
                        }
                    }
                    .frame(height: 24)
                    Button("Cancel Scan (Esc)") {
                        session.cancel()
                        DockTileHelper.update(progress: nil, isAdmin: false)
                        onCancel()
                    }
                    .keyboardShortcut(.cancelAction)
                    .keyboardShortcut(".", modifiers: .command)
                }
            }
            .padding(28)
            .background(Color(nsColor: .windowBackgroundColor).opacity(0.95), in: RoundedRectangle(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Color.primary.opacity(0.12)))
        }
        .onChange(of: session.progress.bytesScanned) { _ in
            let now = Date()
            guard now.timeIntervalSince(lastDockUpdate) >= 0.25 else { return }
            lastDockUpdate = now
            if session.progress.totalVolumeUsedBytes > 0 {
                let frac = min(0.98, Double(session.progress.bytesScanned) / Double(session.progress.totalVolumeUsedBytes))
                DockTileHelper.update(progress: session.progress.state == .merging ? 0.99 : frac, isAdmin: session.isAdminScan)
            } else {
                DockTileHelper.update(progress: nil, isAdmin: session.isAdminScan)
            }
        }
    }

    private var errorStateCard: some View {
        VStack(spacing: 16) {
            Image(systemName: "externaldrive.badge.xmark")
                .font(.system(size: 48))
                .foregroundStyle(.red)
            Text("Drive disconnected unexpectedly (errno \(session.progress.errorCode))")
                .font(.headline)
            Button("Home") {
                DockTileHelper.update(progress: nil, isAdmin: false)
                onCancel()
            }
            .buttonStyle(.borderedProminent)
        }
    }

    private var progressRingView: some View {
        ZStack {
            if session.progress.totalVolumeUsedBytes > 0 {
                let pct = session.progress.state == .merging
                    ? 0.99
                    : min(0.98, Double(session.progress.bytesScanned) / Double(session.progress.totalVolumeUsedBytes))
                Circle()
                    .stroke(Color.secondary.opacity(0.2), lineWidth: 10)
                Circle()
                    .trim(from: 0, to: max(0.02, pct))
                    .stroke(
                        AngularGradient(colors: [.cyan, .blue, .purple, .cyan], center: .center),
                        style: StrokeStyle(lineWidth: 10, lineCap: .round)
                    )
                    .rotationEffect(.degrees(-90))
                    .animation(.easeOut(duration: 0.12), value: pct)
                VStack(spacing: 4) {
                    Text("\(Int(pct * 100))%")
                        .font(.system(size: 28, weight: .bold, design: .rounded).monospacedDigit())
                        .frame(width: 90, alignment: .center)
                    DiamondDiskBrandMark(size: 28)
                    Text(session.progress.state == .merging ? "Finalizing" : (pct >= 0.97 ? "Finishing…" : "Scanning"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .frame(width: 90, alignment: .center)
                }
            } else {
                IndeterminateScanRing(
                    label: session.progress.state == .merging ? "Finalizing..." : "Scanning \(session.targetDisplayName)..."
                )
            }
        }
        .frame(width: 172, height: 172)
    }

    private var metricsRow: some View {
        HStack(spacing: 16) {
            metricBlock("Files Scanned", "\(session.progress.filesScanned.formatted())")
            metricBlock("Data Scanned", prefs.formatBytes(session.progress.bytesScanned))
            metricBlock("Speed", formatSpeed(session.filesPerSecond))
            metricBlock("Elapsed", String(format: "%.1f s", session.elapsedSeconds))
        }
        .frame(height: 52)
    }

    private func metricBlock(_ title: String, _ value: String) -> some View {
        VStack(spacing: 4) {
            Text(title)
                .font(.caption)
                .foregroundStyle(.secondary)
            Text(value)
                .font(.system(size: 16, weight: .semibold).monospacedDigit())
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
        }
        .frame(width: 136, height: 48, alignment: .center)
    }

    private func formatSpeed(_ fps: Double) -> String {
        if fps >= 1_000_000 { return String(format: "%.2fM / sec", fps / 1_000_000) }
        if fps >= 1_000 { return String(format: "%.1fK / sec", fps / 1_000) }
        return String(format: "%.0f / sec", fps)
    }
}

private struct IndeterminateScanRing: View {
    let label: String
    @State private var spinning = false

    var body: some View {
        ZStack {
            Circle()
                .stroke(Color.secondary.opacity(0.2), lineWidth: 10)
            Circle()
                .trim(from: 0, to: 0.28)
                .stroke(
                    AngularGradient(colors: [.cyan, .blue, .purple, .cyan], center: .center),
                    style: StrokeStyle(lineWidth: 10, lineCap: .round)
                )
                .rotationEffect(.degrees(spinning ? 360 : 0))
                .animation(.linear(duration: 1.05).repeatForever(autoreverses: false), value: spinning)
            VStack(spacing: 6) {
                DiamondDiskBrandMark(size: 32)
                Text(label)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                    .multilineTextAlignment(.center)
                    .truncationMode(.middle)
                    .frame(width: 118)
            }
        }
        .onAppear { spinning = true }
    }
}
