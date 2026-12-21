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

    // MARK: - TCC-protected folder guardrail

    /// macOS TCC-protected folders that trigger separate permission popups without Full Disk Access.
    nonisolated public static func tccProtectedFolders(home: String = NSHomeDirectory()) -> [String] {
        [
            home + "/Desktop",
            home + "/Documents",
            home + "/Downloads",
            home + "/Pictures/Photos Library.photoslibrary",
            home + "/Library/Calendars",
            home + "/Library/Contacts",
            home + "/Library/Mail",
            home + "/Library/Messages",
            home + "/Library/Reminders",
            home + "/Library/Safari",
            "/Volumes",
        ]
    }

    nonisolated static func normalize(_ path: String) -> String {
        var p = (path as NSString).standardizingPath
        while p.count > 1 && p.hasSuffix("/") { p.removeLast() }
        return p
    }

    /// Returns protected folders that are **strict descendants** of at least one target
    /// (a folder the user explicitly picked is never reported, so it is never excluded).
    nonisolated public static func protectedDescendants(
        of targets: [String],
        home: String = NSHomeDirectory(),
        existsCheck: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }
    ) -> [String] {
        let normTargets = targets.map(normalize)
        var out: [String] = []
        for folder in tccProtectedFolders(home: home) {
            let f = normalize(folder)
            for t in normTargets where t != f {
                let prefix = t == "/" ? "/" : t + "/"
                if f.hasPrefix(prefix) {
                    if existsCheck(f), !out.contains(f) { out.append(f) }
                    break
                }
            }
        }
        return out
    }
}
