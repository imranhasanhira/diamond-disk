import SwiftUI
import AppKit
import CScannerCore

@main
struct DiamondDiskApp: App {
    @StateObject private var volumeMonitor = VolumeMonitor()
    @StateObject private var permissionManager = PermissionManager()
    @StateObject private var prefs = AppPreferences.shared
    @StateObject private var adminClient = AdminHelperClient()
    @StateObject private var tabManager: WorkspaceTabManager

    init() {
        NSWindow.allowsAutomaticWindowTabbing = false
        let permissions = PermissionManager()
        _permissionManager = StateObject(wrappedValue: permissions)
        _tabManager = StateObject(wrappedValue: WorkspaceTabManager(permissionManager: permissions))
    }

    var body: some Scene {
        WindowGroup("DiamondDisk") {
            WindowRootView(
                volumeMonitor: volumeMonitor,
                permissionManager: permissionManager,
                prefs: prefs,
                adminClient: adminClient,
                tabManager: tabManager
            )
            .preferredColorScheme(prefs.preferredColorScheme)
            .background(WindowTabbingDisabler())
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
            CommandGroup(after: .newItem) {
                Button("New Scan Tab") { tabManager.switchToHome() }
                    .keyboardShortcut("t", modifiers: .command)
                Button("Close Tab") { tabManager.closeSelectedTab() }
                    .keyboardShortcut("w", modifiers: .command)
            }
            CommandGroup(after: .sidebar) {
                Picker("Visualization", selection: $prefs.visualizationKindRaw) {
                    ForEach(VisualizationKind.allCases) { kind in
                        Text(kind.rawValue).tag(kind.rawValue)
                    }
                }
                .disabled(tabManager.selectedScanTab == nil || prefs.analysisViewMode == .right)

                Picker("Pane Layout", selection: $prefs.analysisViewModeRaw) {
                    ForEach(AnalysisViewMode.allCases) { mode in
                        Text(mode.rawValue).tag(mode.rawValue)
                    }
                }
                .disabled(tabManager.selectedScanTab == nil)

                Picker("Browser", selection: $prefs.browserDisplayModeRaw) {
                    ForEach(BrowserDisplayMode.allCases) { mode in
                        Text(mode.rawValue).tag(mode.rawValue)
                    }
                }
                .disabled(tabManager.selectedScanTab == nil || prefs.analysisViewMode == .left)

                Button(hiddenFilesShown ? "Hide Hidden Files" : "Show Hidden Files") {
                    toggleHiddenFiles()
                }
                .keyboardShortcut(".", modifiers: [.command, .shift])
                .disabled(tabManager.selectedScanTab == nil)

                Picker("Filename Truncation", selection: $prefs.filenameTruncationModeRaw) {
                    ForEach(FilenameTruncationMode.allCases) { mode in
                        Text(mode.label).tag(mode.rawValue)
                    }
                }
            }
            CommandGroup(after: .pasteboard) {
                Button("Mark for Trash") {
                    tabManager.selectedScanTab?.markSelectedForTrash()
                }
                .keyboardShortcut(.delete, modifiers: .command)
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

    private var hiddenFilesShown: Bool {
        tabManager.selectedScanTab?.showHidden ?? prefs.showHiddenByDefault
    }

    private func toggleHiddenFiles() {
        guard let tab = tabManager.selectedScanTab else { return }
        tab.showHidden.toggle()
        prefs.showHiddenByDefault = tab.showHidden
        tab.versionToken += 1
    }
}

/// Keeps the system window-tab strip off so `WorkspaceTabBar` is the only tab UI.
private struct WindowTabbingDisabler: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        DispatchQueue.main.async { view.window?.tabbingMode = .disallowed }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        DispatchQueue.main.async { nsView.window?.tabbingMode = .disallowed }
    }
}

struct WindowRootView: View {
    @ObservedObject var volumeMonitor: VolumeMonitor
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var prefs: AppPreferences
    @ObservedObject var adminClient: AdminHelperClient
    @ObservedObject var tabManager: WorkspaceTabManager
    @StateObject private var care = CareStore.shared

    @State private var showOnboarding = false

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            AmbientBackgroundView(style: AmbientBackgroundStyle(rawValue: prefs.ambientBackgroundStyleRaw) ?? .mist)
            HStack(spacing: 0) {
                AppSidebarView(
                    care: care,
                    volumeMonitor: volumeMonitor,
                    prefs: prefs,
                    onSelectSection: { section in
                        care.activeScreen = section
                        if section == .volumes {
                            tabManager.switchToHome()
                        }
                    },
                    onOpenVolume: { vol in
                        if let existing = tabManager.tabs.first(where: {
                            if case .scan(let s) = $0.kind { return s.session.scannedMountPath == vol.mountPath }
                            return false
                        }) {
                            tabManager.select(existing.id)
                            care.activeScreen = .volumes
                        } else {
                            care.activeScreen = .volumes
                            tabManager.switchToHome()
                        }
                    }
                )
                VStack(spacing: 0) {
                    WorkspaceTabBar(manager: tabManager)
                    Group {
                        if care.activeScreen == .volumes {
                            if let tab = tabManager.selectedScanTab {
                                ScanTabHost(
                                    tab: tab,
                                    volumeMonitor: volumeMonitor,
                                    permissionManager: permissionManager,
                                    prefs: prefs,
                                    onHome: { tabManager.switchToHome() },
                                    onRescanAsAdmin: { rescanSelectedAsAdmin(tab) },
                                    onCancelScan: { tabManager.closeTab(id: tab.id) }
                                )
                            } else {
                                HomeView(
                                    volumeMonitor: volumeMonitor,
                                    tabManager: tabManager,
                                    permissionManager: permissionManager,
                                    prefs: prefs,
                                    onShowOnboarding: { showOnboarding = true }
                                )
                            }
                        } else {
                            careScreen
                        }
                    }
                }
            }
            ToastOverlayView(care: care)
        }
        .background(tabShortcutBridge)
        .onAppear {
            MemoryHygiene.shared.start()
            wireTabManager()
            tabManager.resumePendingScanIfGranted()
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
        .sheet(isPresented: Binding(
            get: { tabManager.pendingPrompt != nil },
            set: { if !$0 { tabManager.dismissPrompt() } }
        )) {
            LimitedAccessPromptView(tabManager: tabManager, prefs: prefs)
        }
        .alert("Administrator Scan Error", isPresented: Binding(
            get: { tabManager.errorAlert != nil },
            set: { if !$0 { tabManager.errorAlert = nil } }
        )) {
            Button("OK") { tabManager.errorAlert = nil }
        } message: {
            Text(tabManager.errorAlert ?? "")
        }
    }

    @ViewBuilder
    private var careScreen: some View {
        switch care.activeScreen {
        case .volumes:
            EmptyView()
        case .spaceMap:
            SpaceMapScreen(care: care, prefs: prefs, volumeMonitor: volumeMonitor) { target in
                tabManager.coveringScanEngine(forPath: target)
            }
        case .smartScan:
            SmartScanView(care: care, prefs: prefs, volumeMonitor: volumeMonitor) { care.activeScreen = $0 }
        case .cleanup:
            CleanupView(care: care, prefs: prefs, permissionManager: permissionManager, volumeMonitor: volumeMonitor)
        case .largeFiles:
            LargeFilesView(care: care, prefs: prefs, volumeMonitor: volumeMonitor) {
                tabManager.coveringScanEngine(forPath: nil)
            }
        case .duplicates:
            DuplicatesView(care: care, prefs: prefs, volumeMonitor: volumeMonitor)
        case .advisor:
            AdvisorView(care: care) { care.activeScreen = $0 }
        case .speed:
            SpeedView(care: care)
        case .apps:
            AppsView(care: care, prefs: prefs, volumeMonitor: volumeMonitor)
        case .protection:
            ProtectionView(care: care)
        case .feedback:
            FeedbackView(care: care)
        case .support:
            SupportView()
        }
    }

    private var tabShortcutBridge: some View {
        Group {
            ForEach(1...9, id: \.self) { idx in
                Button("") {
                    care.activeScreen = .volumes
                    tabManager.selectTab(atIndex: idx - 1)
                }
                .keyboardShortcut(KeyEquivalent(Character("\(idx)")), modifiers: .command)
            }
            Button("") {
                withAnimation(.easeOut(duration: 0.16)) {
                    care.sidebarCollapsed.toggle()
                }
            }
            .keyboardShortcut("s", modifiers: [.command, .option])
        }
        .hidden()
    }

    private func wireTabManager() {
        tabManager.exclusionsProvider = { prefs.excludedPaths }
        tabManager.suppressPromptProvider = { prefs.suppressLimitedAccessPrompt }
        tabManager.volumeUUIDProvider = { mountPath in
            volumeMonitor.volumes.first(where: { $0.mountPath == mountPath })?.volumeUUID
        }
        tabManager.volumeUsedBytesProvider = { mountPath in
            volumeMonitor.volumes.first(where: { $0.mountPath == mountPath })?.usedBytes ?? 0
        }
        tabManager.adminStarter = { targets, displayName, threads, mountPath in
            startAdminScan(targets: targets, displayName: displayName, threads: threads, mountPath: mountPath)
        }
    }

    private func rescanSelectedAsAdmin(_ tab: ScanTabSession) {
        startAdminScan(
            targets: tab.targets.isEmpty ? [tab.session.scannedMountPath ?? "/"] : tab.targets,
            displayName: tab.title,
            threads: tab.threadCount,
            mountPath: tab.session.scannedMountPath
        )
    }

    private func startAdminScan(targets: [String], displayName: String, threads: UInt8, mountPath: String?) {
        let exclusions = prefs.excludedPaths
        adminClient.authenticateUser(reason: "Authenticate to run a privileged administrator disk scan") { ok, err in
            guard ok else {
                tabManager.errorAlert = err ?? "Authentication cancelled"
                return
            }
            if !adminClient.isInstalled {
                do {
                    try adminClient.installHelper()
                } catch {
                    tabManager.errorAlert = "Could not register privileged helper (requires signed app bundle): \(error.localizedDescription)"
                    return
                }
            }
            adminClient.startAdminScan(paths: targets, exclusions: exclusions, threadCount: threads) { fh, code, msg in
                guard let fh, let engine = RustScannerEngine(mmapFileHandle: fh) else {
                    tabManager.errorAlert = msg ?? "Administrator scan failed (errno \(code))"
                    return
                }
                tabManager.openScanTab(
                    engine: engine,
                    displayName: displayName,
                    isAdmin: true,
                    mountPath: mountPath,
                    targets: targets,
                    threadCount: threads
                )
            }
        }
    }
}

/// Hosts one scan tab: live visualization while scanning, then the full analysis UI.
struct ScanTabHost: View {
    @ObservedObject var tab: ScanTabSession
    @ObservedObject var session: ScanSession
    @ObservedObject var volumeMonitor: VolumeMonitor
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var prefs: AppPreferences
    var onHome: () -> Void
    var onRescanAsAdmin: () -> Void
    var onCancelScan: () -> Void

    init(
        tab: ScanTabSession,
        volumeMonitor: VolumeMonitor,
        permissionManager: PermissionManager,
        prefs: AppPreferences,
        onHome: @escaping () -> Void,
        onRescanAsAdmin: @escaping () -> Void,
        onCancelScan: @escaping () -> Void
    ) {
        self.tab = tab
        self._session = ObservedObject(wrappedValue: tab.session)
        self.volumeMonitor = volumeMonitor
        self.permissionManager = permissionManager
        self.prefs = prefs
        self.onHome = onHome
        self.onRescanAsAdmin = onRescanAsAdmin
        self.onCancelScan = onCancelScan
    }

    private var isScanning: Bool {
        session.progress.state == .running || session.progress.state == .merging
    }

    var body: some View {
        ZStack {
            AnalysisSplitView(
                tab: tab,
                volumeMonitor: volumeMonitor,
                permissionManager: permissionManager,
                prefs: prefs,
                onHome: onHome,
                onRescanAsAdmin: onRescanAsAdmin
            )
            if isScanning {
                ScanningOverlayView(session: session, prefs: prefs, onCancel: onCancelScan)
                    .transition(.opacity)
            }
        }
        .animation(.easeOut(duration: 0.2), value: isScanning)
        .onChange(of: session.progress.state) { state in
            if state == .cancelled { onCancelScan() }
            if state == .done { tab.resolveRootIfNeeded() }
        }
        .onAppear {
            if session.progress.state == .done { tab.resolveRootIfNeeded() }
            if session.progress.state == .cancelled { onCancelScan() }
        }
    }
}
