import Foundation
import CScannerCore

/// Shared XPC service identifier for the privileged helper daemon.
public let diamondDiskHelperMachServiceName = "com.diamonddisk.app.helper"
public let diamondDiskHelperPlistName = "com.diamonddisk.app.helper.plist"
public let diamondDiskAppBundleIdentifier = "com.diamonddisk.app"

/// Hardened XPC protocol restricted strictly to 3 privileged operations.
@objc public protocol DiamondDiskHelperProtocol {
    /// Runs a root-privileged scan using the same Rust engine and returns an unlinked
    /// temp snapshot `NSFileHandle` for zero-copy `MAP_PRIVATE` mapping in the UI.
    func startAdminScan(
        paths: [String],
        exclusions: [String],
        threadCount: UInt8,
        completion: @escaping (FileHandle?, Int32, String?) -> Void
    )

    /// Deletes a local APFS/Time Machine snapshot as root.
    func deleteAPFSSnapshot(
        name: String,
        volume: String,
        reply: @escaping (Bool, String?) -> Void
    )

    /// Deletes a non-SIP root item after re-verifying symlink-safe hard safety stoppers inside the helper.
    func deleteRootNonSIPItem(
        path: String,
        reply: @escaping (Bool, String?) -> Void
    )
}

/// Verdict returned by symlink-safe hard/soft deletion safety stoppers.
public enum SafetyVerdict: Equatable, Sendable {
    case safe
    case softWarning(reason: String)
    case hardBlocked(reason: String)

    public var isBlocked: Bool {
        if case .hardBlocked = self { return true }
        return false
    }
}

/// Symlink-safe hard/soft safety stopper shared between `DiamondDisk.app` and `DiamondDiskHelper`.
public enum SafetyStopper {
    public static let hardBlockedRoots: [String] = [
        "/",
        "/System",
        "/usr",
        "/bin",
        "/sbin",
        "/Library/Apple",
        "/private/var/vm",
        "/dev",
    ]

    public static let softWarningSubstrings: [(match: String, reason: String)] = [
        (".photoslibrary", "Inside a Photos Library bundle"),
        (".imovielibrary", "Inside an iMovie Library bundle"),
        (".fcpbundle", "Inside a Final Cut Pro bundle"),
        (".app/", "Inside an application bundle"),
    ]

    /// Canonicalizes safely: for symlinks, resolves only the parent directory so harmless
    /// user symlinks (e.g. `~/Desktop/my_link -> /usr`) can still be deleted while traversal
    /// tricks (`/tmp/../System`) are resolved and blocked.
    public static func canonicalizePath(_ rawPath: String, isSymlink: Bool) -> String {
        let url = URL(fileURLWithPath: rawPath)
        if isSymlink {
            let parent = url.deletingLastPathComponent().resolvingSymlinksInPath()
            return parent.appendingPathComponent(url.lastPathComponent).standardizedFileURL.path
        } else {
            return url.resolvingSymlinksInPath().standardizedFileURL.path
        }
    }

    public static func evaluate(
        fullPath: String,
        flags: UInt16,
        isVolumeReadOnly: Bool = false,
        isVolumeEjected: Bool = false,
        appBundlePath: String = Bundle.main.bundlePath
    ) -> SafetyVerdict {
        if isVolumeEjected {
            return .hardBlocked(reason: "Volume has been ejected (read-only snapshot)")
        }
        if isVolumeReadOnly {
            return .hardBlocked(reason: "Volume is read-only")
        }
        if (flags & UInt16(DD_FLAG_VIRTUAL)) != 0 {
            return .hardBlocked(reason: "Virtual summary item cannot be deleted")
        }
        if (flags & UInt16(DD_FLAG_SIP)) != 0 {
            return .hardBlocked(reason: "Protected by System Integrity Protection (SIP)")
        }

        let isSymlink = (flags & UInt16(DD_FLAG_SYMLINK)) != 0
        let canonical = canonicalizePath(fullPath, isSymlink: isSymlink)

        if canonical == "/" {
            return .hardBlocked(reason: "Root filesystem cannot be deleted")
        }

        for root in hardBlockedRoots where root != "/" {
            if canonical == root || canonical.hasPrefix(root + "/") {
                return .hardBlocked(reason: "Protected macOS system path (\(root))")
            }
        }

        let canonApp = URL(fileURLWithPath: appBundlePath).resolvingSymlinksInPath().standardizedFileURL.path
        if canonApp.hasSuffix(".app") && (canonical == canonApp || canonical.hasPrefix(canonApp + "/")) {
            return .hardBlocked(reason: "Cannot delete DiamondDisk while running")
        }

        // Soft warnings
        let home = NSHomeDirectory()
        let userLibrary = home + "/Library"
        if canonical == userLibrary || canonical.hasPrefix(userLibrary + "/") {
            return .softWarning(reason: "Inside your ~/Library folder")
        }
        for rule in softWarningSubstrings {
            if canonical.localizedCaseInsensitiveContains(rule.match) {
                return .softWarning(reason: rule.reason)
            }
        }

        return .safe
    }
}
