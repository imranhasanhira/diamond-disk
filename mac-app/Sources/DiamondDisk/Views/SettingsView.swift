import SwiftUI

/// Screen 9: Preferences Window (`Cmd+,`) with 4 native tabs backed by `@AppStorage`.
public struct SettingsView: View {
    @ObservedObject var prefs: AppPreferences
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var adminClient: AdminHelperClient
    @State private var newExclusion: String = ""
    @State private var helperError: String?

    public init(prefs: AppPreferences, permissionManager: PermissionManager, adminClient: AdminHelperClient) {
        self.prefs = prefs
        self.permissionManager = permissionManager
        self.adminClient = adminClient
    }

    public var body: some View {
        TabView {
            generalTab
                .tabItem { Label("General", systemImage: "gearshape") }
            scannerTab
                .tabItem { Label("Scanner", systemImage: "internaldrive") }
            permissionsTab
                .tabItem { Label("Permissions", systemImage: "lock.shield") }
            appearanceTab
                .tabItem { Label("Appearance", systemImage: "paintpalette") }
        }
        .padding(18)
        .frame(width: 520, height: 400)
    }

    private var generalTab: some View {
        Form {
            Picker("Size Units:", selection: $prefs.sizeUnitModeRaw) {
                ForEach(SizeUnitMode.allCases) { mode in
                    Text(mode.label).tag(mode.rawValue)
                }
            }
            .pickerStyle(.radioGroup)

            Toggle("Show Hidden Files by default", isOn: $prefs.showHiddenByDefault)

            Picker("Filename Truncation:", selection: $prefs.filenameTruncationModeRaw) {
                ForEach(FilenameTruncationMode.allCases) { mode in
                    Text(mode.label).tag(mode.rawValue)
                }
            }

            Picker("Default Delete:", selection: $prefs.defaultDeleteRaw) {
                ForEach(DefaultDeleteAction.allCases) { action in
                    Text(action.label).tag(action.rawValue)
                }
            }
            .pickerStyle(.radioGroup)

            Toggle("Confirm before cleaning or moving to Trash", isOn: $prefs.confirmBeforeClean)

            Stepper("Large file threshold: \(prefs.largeFileMinMb) MB", value: $prefs.largeFileMinMb, in: 10...100_000, step: 50)
        }
        .padding()
    }

    private var scannerTab: some View {
        VStack(alignment: .leading, spacing: 12) {
            Picker("Worker Threads:", selection: $prefs.workerThreadOverride) {
                Text("Auto (recommended)").tag(0)
                Text("Low (2 threads)").tag(2)
                Text("Balanced (6 threads)").tag(6)
                Text("High (12 threads)").tag(12)
            }

            Text("Excluded Paths:")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)

            List {
                ForEach(prefs.excludedPaths, id: \.self) { path in
                    HStack {
                        Text(path).font(.caption.monospaced())
                        Spacer()
                        Button(role: .destructive) {
                            var list = prefs.excludedPaths
                            list.removeAll { $0 == path }
                            prefs.excludedPaths = list
                        } label: {
                            Image(systemName: "minus.circle")
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .frame(height: 120)

            HStack {
                TextField("/path/to/exclude", text: $newExclusion)
                Button("Add") {
                    let trimmed = newExclusion.trimmingCharacters(in: .whitespaces)
                    if !trimmed.isEmpty {
                        var list = prefs.excludedPaths
                        if !list.contains(trimmed) { list.append(trimmed) }
                        prefs.excludedPaths = list
                        newExclusion = ""
                    }
                }
            }
            Divider()
            ProtectedPathsSection()
        }
        .padding()
    }

    private var permissionsTab: some View {
        Form {
            LabeledContent("Full Disk Access:") {
                HStack {
                    Circle().fill(permissionManager.hasFullDiskAccess ? Color.green : Color.orange).frame(width: 8, height: 8)
                    Text(permissionManager.hasFullDiskAccess ? "Granted" : "Not Granted")
                    Button("Open Settings") { permissionManager.openFullDiskAccessSettings() }
                }
            }

            Toggle("Don't ask again for limited scans", isOn: $prefs.suppressLimitedAccessPrompt)

            LabeledContent("Privileged Helper:") {
                HStack {
                    Text(adminClient.isInstalled ? "Installed" : "Not Installed")
                    if adminClient.isInstalled {
                        Button("Uninstall Helper") {
                            Task {
                                try? await adminClient.uninstallHelper()
                            }
                        }
                    } else {
                        Button("Install Helper") {
                            do {
                                try adminClient.installHelper()
                                helperError = nil
                            } catch {
                                helperError = error.localizedDescription
                            }
                        }
                    }
                }
            }
            if let err = helperError {
                Text(err).font(.caption).foregroundStyle(.red)
            }
        }
        .padding()
        .onAppear {
            permissionManager.checkAccess()
            adminClient.refreshStatus()
        }
    }

    private var appearanceTab: some View {
        Form {
            Picker("Sunburst Palette:", selection: $prefs.sunburstPaletteRaw) {
                ForEach(SunburstPaletteKind.allCases) { p in
                    Text(p.rawValue).tag(p.rawValue)
                }
            }

            Picker("Theme:", selection: $prefs.appThemeModeRaw) {
                ForEach(AppThemeMode.allCases) { mode in
                    Text(mode.rawValue).tag(mode.rawValue)
                }
            }
            .pickerStyle(.radioGroup)

            Picker("Ambient Surface:", selection: $prefs.ambientBackgroundStyleRaw) {
                ForEach(AmbientBackgroundStyle.allCases) { style in
                    Text(style.rawValue).tag(style.rawValue)
                }
            }
        }
        .padding()
    }
}
