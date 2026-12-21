import Foundation
import AppKit

/// Detects Full Disk Access (FDA) reliably without triggering macOS permission dialogs
/// and deep-links straight to System Settings.
@MainActor
public final class PermissionManager: ObservableObject {
    @Published public private(set) var hasFullDiskAccess: Bool = false
    private var pollTimer: Timer?

    private static let probePaths: [String] = [
        "/Library/Application Support/com.apple.TCC/TCC.db",
        NSHomeDirectory() + "/Library/Safari/CloudTabs.db",
        NSHomeDirectory() + "/Library/Mail",
    ]

    public init() {
        checkAccess()
    }

    deinit {
        pollTimer?.invalidate()
    }

    public func checkAccess() {
        let granted = Self.probeFullDiskAccess()
        if granted != hasFullDiskAccess {
            hasFullDiskAccess = granted
        }
    }

    public static func probeFullDiskAccess() -> Bool {
        for path in probePaths {
            let fd = open(path, O_RDONLY)
            if fd >= 0 {
                close(fd)
                return true
            }
            if errno == EPERM || errno == EACCES {
                return false
            }
            // ENOENT: try next probe path
        }
        return false
    }

    public func startPolling(interval: TimeInterval = 1.0) {
        stopPolling()
        checkAccess()
        pollTimer = Timer.scheduledTimer(withTimeInterval: interval, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.checkAccess()
            }
        }
    }

    public func stopPolling() {
        pollTimer?.invalidate()
        pollTimer = nil
    }

    public func openFullDiskAccessSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles") {
            NSWorkspace.shared.open(url)
        }
    }

    /// Returns true if a selected path is a TCC-protected library that will appear empty without FDA.
    nonisolated public static func isTCCSensitivePath(_ path: String) -> Bool {
        let lower = path.lowercased()
        return lower.hasSuffix(".photoslibrary")
            || lower.contains("/library/mail")
            || lower.contains("/library/messages")
            || lower.contains("/library/safari")
    }
}
