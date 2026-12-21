import SwiftUI

/// Single upfront Full Disk Access sheet shown before a scan that would otherwise spam TCC popups.
public struct LimitedAccessPromptView: View {
    @ObservedObject var tabManager: WorkspaceTabManager
    @ObservedObject var prefs: AppPreferences
    @State private var skipProtected = true
    @State private var dontAskAgain = false

    public var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Avoid Repeated macOS Permission Popups")
                .font(.headline)
            Text("Without Full Disk Access, macOS will ask separately for Documents, Downloads, Desktop, and Photos during the scan. Granting Full Disk Access once lets DiamondDisk scan everything smoothly now and in the future (macOS may prompt to reopen DiamondDisk).")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            if !tabManager.promptProtectedFolders.isEmpty {
                ScrollView {
                    VStack(alignment: .leading, spacing: 3) {
                        ForEach(tabManager.promptProtectedFolders, id: \.self) { path in
                            Text(path).font(.caption.monospaced()).lineLimit(1).truncationMode(.middle)
                        }
                    }
                }
                .frame(maxHeight: 90)
            }

            Toggle("Skip protected user folders to avoid system popups", isOn: $skipProtected)
            Toggle("Don't ask again for limited scans", isOn: $dontAskAgain)

            HStack {
                Button("Cancel") { tabManager.dismissPrompt() }
                    .keyboardShortcut(.cancelAction)
                Spacer()
                Button("Scan with Limited Access") {
                    tabManager.scanPendingWithLimitedAccess(
                        skipProtected: skipProtected,
                        dontAskAgain: dontAskAgain,
                        prefs: prefs
                    )
                }
                Button("Grant Full Disk Access") {
                    tabManager.grantFullDiskAccessForPending()
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(22)
        .frame(width: 520)
    }
}
