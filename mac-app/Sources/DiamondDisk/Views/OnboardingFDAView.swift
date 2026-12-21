import SwiftUI

/// Screen 2: Onboarding & Full Disk Access (FDA) Wizard.
public struct OnboardingFDAView: View {
    @ObservedObject var permissionManager: PermissionManager
    @ObservedObject var prefs: AppPreferences
    public var onDismiss: () -> Void

    public init(permissionManager: PermissionManager, prefs: AppPreferences, onDismiss: @escaping () -> Void) {
        self.permissionManager = permissionManager
        self.prefs = prefs
        self.onDismiss = onDismiss
    }

    public var body: some View {
        VStack(spacing: 18) {
            DiamondDiskBrandMark(size: 64)
            Text("Welcome to DiamondDisk")
                .font(.system(size: 22, weight: .bold))
            Text("Ultra-fast, 100% local disk scanning for macOS")
                .font(.subheadline)
                .foregroundStyle(.secondary)

            HStack(alignment: .top, spacing: 12) {
                Image(systemName: "lock.shield.fill")
                    .font(.title2)
                    .foregroundStyle(.cyan)
                VStack(alignment: .leading, spacing: 4) {
                    Text("Privacy Guarantee")
                        .font(.headline)
                    Text("Reads only file names and sizes. Zero cloud sync, zero telemetry, zero internet access.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 10).fill(.quaternary.opacity(0.45)))

            Text("Full Disk Access lets DiamondDisk scan Mail, Safari, Photos Library, Trash, and protected system folders.")
                .font(.callout)
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)

            HStack(spacing: 8) {
                Circle()
                    .fill(permissionManager.hasFullDiskAccess ? Color.green : Color.orange)
                    .frame(width: 10, height: 10)
                Text(permissionManager.hasFullDiskAccess ? "Full Disk Access Granted" : "Not Granted yet (checking every 1s...)")
                    .font(.callout.weight(.medium))
            }
            .padding(.vertical, 4)

            HStack(spacing: 12) {
                Button("Continue with Limited Access") {
                    prefs.hasCompletedOnboarding = true
                    onDismiss()
                }
                .keyboardShortcut(.cancelAction)

                Button(permissionManager.hasFullDiskAccess ? "Get Started" : "Open Settings") {
                    if permissionManager.hasFullDiskAccess {
                        prefs.hasCompletedOnboarding = true
                        onDismiss()
                    } else {
                        permissionManager.openFullDiskAccessSettings()
                    }
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(28)
        .frame(width: 480)
        .onAppear { permissionManager.startPolling(interval: 1.0) }
        .onDisappear { permissionManager.stopPolling() }
    }
}
