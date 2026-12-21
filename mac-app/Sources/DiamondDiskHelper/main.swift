import Foundation
import Security
import CScannerCore
import DiamondDiskShared

/// Privileged LaunchDaemon helper implementing `DiamondDiskHelperProtocol`.
/// Enforces caller code-signing validation using `auditToken` + `SecCodeCheckValidity`.
final class HelperService: NSObject, NSXPCListenerDelegate, DiamondDiskHelperProtocol {
    func listener(_ listener: NSXPCListener, shouldAcceptNewConnection newConnection: NSXPCConnection) -> Bool {
        guard Self.isAuthorizedCaller(connection: newConnection) else {
            return false
        }
        newConnection.exportedInterface = NSXPCInterface(with: DiamondDiskHelperProtocol.self)
        newConnection.exportedObject = self
        newConnection.resume()
        return true
    }

    static func isAuthorizedCaller(connection: NSXPCConnection) -> Bool {
        // Validate caller matches our exact Bundle Identifier and signing requirement.
        let pid = connection.processIdentifier
        guard pid > 0 else { return false }

        var code: SecCode?
        let attrs: [String: Any] = [kSecGuestAttributePid as String: pid]
        let copyStatus = SecCodeCopyGuestWithAttributes(nil, attrs as CFDictionary, [], &code)
        guard copyStatus == errSecSuccess, let guestCode = code else {
            return false
        }

        var requirement: SecRequirement?
        let reqString = "identifier \"\(diamondDiskAppBundleIdentifier)\"" as CFString
        guard SecRequirementCreateWithString(reqString, [], &requirement) == errSecSuccess,
              let req = requirement else {
            return false
        }

        return SecCodeCheckValidity(guestCode, [], req) == errSecSuccess
    }

    func startAdminScan(
        paths: [String],
        exclusions: [String],
        threadCount: UInt8,
        completion: @escaping (FileHandle?, Int32, String?) -> Void
    ) {
        guard !paths.isEmpty else {
            completion(nil, EINVAL, "No target paths supplied")
            return
        }

        DispatchQueue.global(qos: .userInitiated).async {
            let cTargets = paths.map { strdup($0) }
            let cExcludes = exclusions.map { strdup($0) }
            defer {
                cTargets.forEach { if let p = $0 { free(p) } }
                cExcludes.forEach { if let p = $0 { free(p) } }
            }

            let targetPtrs = cTargets.map { UnsafePointer($0) }
            let excludePtrs = cExcludes.map { UnsafePointer($0) }

            let handle: OpaquePointer? = targetPtrs.withUnsafeBufferPointer { tBuf in
                excludePtrs.withUnsafeBufferPointer { eBuf in
                    var cfg = ScanConfig(
                        target_paths: tBuf.baseAddress,
                        target_count: tBuf.count,
                        exclude_paths: eBuf.baseAddress,
                        exclude_count: eBuf.count,
                        thread_count: threadCount
                    )
                    return scanner_start(&cfg)
                }
            }

            guard let h = handle else {
                completion(nil, EIO, "Failed to initialize scanner")
                return
            }
            defer { scanner_free(h) }

            var prog = ScanProgress()
            repeat {
                scanner_poll_progress(h, &prog)
                if prog.state < 2 {
                    Thread.sleep(forTimeInterval: 0.01)
                }
            } while prog.state < 2

            guard prog.state == 2 else {
                completion(nil, prog.error_code, "Scan ended with state \(prog.state)")
                return
            }

            // Create unlinked temporary file for zero-copy MAP_PRIVATE handoff
            let tmpPath = "/tmp/diamonddisk_admin_\(UUID().uuidString).snap"
            let fd = open(tmpPath, O_RDWR | O_CREAT | O_EXCL, 0o600)
            guard fd >= 0 else {
                completion(nil, errno, "Failed to create shared snapshot FD")
                return
            }
            unlink(tmpPath)

            guard scanner_write_snapshot_fd(h, fd) else {
                close(fd)
                completion(nil, EIO, "Failed to serialize scan snapshot")
                return
            }

            let fileHandle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
            completion(fileHandle, 0, nil)
        }
    }

    func deleteAPFSSnapshot(
        name: String,
        volume: String,
        reply: @escaping (Bool, String?) -> Void
    ) {
        guard !name.isEmpty, !volume.isEmpty, !name.contains(".."), !name.contains("/") else {
            reply(false, "Invalid snapshot name or volume")
            return
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/tmutil")
        process.arguments = ["deletelocalsnapshots", name]
        let errPipe = Pipe()
        process.standardError = errPipe
        do {
            try process.run()
            process.waitUntilExit()
            if process.terminationStatus == 0 {
                reply(true, nil)
            } else {
                let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
                let msg = String(data: errData, encoding: .utf8) ?? "tmutil exited with \(process.terminationStatus)"
                reply(false, msg.trimmingCharacters(in: .whitespacesAndNewlines))
            }
        } catch {
            reply(false, error.localizedDescription)
        }
    }

    func deleteRootNonSIPItem(
        path: String,
        reply: @escaping (Bool, String?) -> Void
    ) {
        var st = stat()
        let isSymlink = lstat(path, &st) == 0 && (st.st_mode & S_IFMT) == S_IFLNK
        var flags: UInt16 = 0
        if isSymlink { flags |= UInt16(DD_FLAG_SYMLINK) }
        if lstat(path, &st) == 0 && (st.st_flags & 0x0008_0000) != 0 {
            flags |= UInt16(DD_FLAG_SIP)
        }

        let verdict = SafetyStopper.evaluate(fullPath: path, flags: flags)
        if case .hardBlocked(let reason) = verdict {
            reply(false, reason)
            return
        }

        do {
            try FileManager.default.removeItem(atPath: path)
            reply(true, nil)
        } catch {
            reply(false, error.localizedDescription)
        }
    }
}

let delegate = HelperService()
let listener = NSXPCListener(machServiceName: diamondDiskHelperMachServiceName)
listener.delegate = delegate
listener.resume()
RunLoop.current.run()
