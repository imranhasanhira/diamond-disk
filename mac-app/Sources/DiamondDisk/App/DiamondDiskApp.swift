import SwiftUI
import AppKit
import CScannerCore

@main
struct DiamondDiskApp: App {
    @StateObject private var volumeMonitor = VolumeMonitor()
    @StateObject private var permissionManager = PermissionManager()
    @StateObject private var prefs = AppPreferences.shared
    @StateObject private var adminClient = AdminHelperClient()

    var body: some Scene {
        WindowGroup("DiamondDisk") {
            WindowRootView(
                volumeMonitor: volumeMonitor,
                permissionManager: permissionManager,
                prefs: prefs,
                adminClient: adminClient
            )
            .preferredColorScheme(prefs.preferredColorScheme)
        }
        .commands {
            CommandGroup(replacing: .help) {
                Button("About DiamondDisk") {
                    NSApp.orderFrontStandardAboutPanel(options: [
                        .applicationName: "DiamondDisk",
                        .applicationVersion: "1.0.0",
                        .credits: NSAttributedString(string: "Ultra-fast, 100% local macOS disk scanner.\nScanner Core v\(String(format: "%x", scanner_version()))"),
                    ])
                }
            }
        }

        Settings {
            SettingsView(
                prefs: prefs,
                permissionManager: permissionManager,
                adminClient: adminClient
            )
            .preferredColorScheme(prefs.preferredColorScheme)
        }
    }
}

enum WindowScreenState {
    case home
    case scanning(ScanSession)
    case analysis(ScanSession)
}

/// Observes `ScanSession` directly so SwiftUI immediately transitions when state becomes `.done` or `.cancelled`.
struct ScanningScreenContainer: View {
    @ObservedObject var session: ScanSession
    @ObservedObject var prefs: AppPreferences
    let onBackToDrives: () -> Void
    let onFinished: () -> Void

    var body: some View {
        ScanningOverlayView(
            session: session,
            prefs: prefs,
            onBackToDrives: onBackToDrives
        )
        .onAppear {
            if session.progress.state == .done {
                onFinished()
            } else if session.progress.state == .cancelled {
                onBackToDrives()
            }
        }
        .onChange(of: session.progress.state) { newState in
            if newState == .done {
                onFinished()
            } else if newState == .cancelled {
                onBackToDrives()
            }
        }
    }
}

struct WindowRootView: View {
    @ObservedObject var volumeMonitor: VolumeMonitor
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var prefs: AppPreferences
    @ObservedObject var adminClient: AdminHelperClient

    @State private var screen: WindowScreenState = .home
    @State private var showOnboarding = false
    @State private var lastScanArgs: ([String], String, UInt8, String?)?
    @State private var errorAlert: String?

    var body: some View {
        Group {
            switch screen {
            case .home:
                HomeView(
                    volumeMonitor: volumeMonitor,
                    permissionManager: permissionManager,
                    prefs: prefs,
                    onStartScan: startScan,
                    onShowOnboarding: { showOnboarding = true }
                )
            case .scanning(let session):
                ScanningScreenContainer(
                    session: session,
                    prefs: prefs,
                    onBackToDrives: { screen = .home },
                    onFinished: { screen = .analysis(session) }
                )
            case .analysis(let session):
                AnalysisSplitView(
                    session: session,
                    volumeMonitor: volumeMonitor,
                    permissionManager: permissionManager,
                    prefs: prefs,
                    onBackToDrives: {
                        DockTileHelper.update(progress: nil, isAdmin: false)
                        screen = .home
                    },
                    onRescanAsAdmin: {
                        if let args = lastScanArgs {
                            startScan(paths: args.0, displayName: args.1, threads: args.2, isAdmin: true, mountPath: args.3)
                        }
                    }
                )
            }
        }
        .onAppear {
            if !prefs.hasCompletedOnboarding {
                showOnboarding = true
            }
        }
        .sheet(isPresented: $showOnboarding) {
            OnboardingFDAView(
                permissionManager: permissionManager,
                prefs: prefs,
                onDismiss: { showOnboarding = false }
            )
        }
        .alert("Administrator Scan Error", isPresented: Binding(
            get: { errorAlert != nil },
            set: { if !$0 { errorAlert = nil } }
        )) {
            Button("OK") { errorAlert = nil }
        } message: {
            Text(errorAlert ?? "")
        }
    }

    private func startScan(paths: [String], displayName: String, threads: UInt8, isAdmin: Bool, mountPath: String?) {
        lastScanArgs = (paths, displayName, threads, mountPath)
        let exclusions = prefs.excludedPaths

        if isAdmin {
            adminClient.authenticateUser(reason: "Authenticate to run a privileged administrator disk scan") { ok, err in
                guard ok else {
                    errorAlert = err ?? "Authentication cancelled"
                    return
                }
                if !adminClient.isInstalled {
                    do {
                        try adminClient.installHelper()
                    } catch {
                        errorAlert = "Could not register privileged helper (requires signed app bundle): \(error.localizedDescription)"
                        return
                    }
                }
                adminClient.startAdminScan(paths: paths, exclusions: exclusions, threadCount: threads) { fh, code, msg in
                    guard let fh, let engine = RustScannerEngine(mmapFileHandle: fh) else {
                        errorAlert = msg ?? "Admin scan failed (errno \(code))"
                        return
                    }
                    let session = ScanSession(engine: engine, targetDisplayName: displayName, isAdminScan: true, scannedMountPath: mountPath)
                    self.screen = .analysis(session)
                }
            }
            return
        }

        guard let engine = RustScannerEngine(targetPaths: paths, excludePaths: exclusions, threadCount: threads) else {
            errorAlert = "Unable to start scan for selected path(s)."
            return
        }
        let session = ScanSession(engine: engine, targetDisplayName: displayName, isAdminScan: false, scannedMountPath: mountPath)
        self.screen = .scanning(session)
    }
}
