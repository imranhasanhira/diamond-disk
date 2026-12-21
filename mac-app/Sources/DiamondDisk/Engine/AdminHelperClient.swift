import Foundation
import ServiceManagement
import LocalAuthentication
import DiamondDiskShared

/// Manages on-demand registration and XPC calls to `DiamondDiskHelper`.
@MainActor
public final class AdminHelperClient: ObservableObject {
    @Published public private(set) var helperStatus: SMAppService.Status = .notRegistered

    private var connection: NSXPCConnection?

    public init() {
        refreshStatus()
    }

    public func refreshStatus() {
        if #available(macOS 13.0, *) {
            helperStatus = SMAppService.daemon(plistName: diamondDiskHelperPlistName).status
        }
    }

    public var isInstalled: Bool {
        helperStatus == .enabled
    }

    public func installHelper() throws {
        if #available(macOS 13.0, *) {
            try SMAppService.daemon(plistName: diamondDiskHelperPlistName).register()
            refreshStatus()
        }
    }

    public func uninstallHelper() async throws {
        if #available(macOS 13.0, *) {
            try await SMAppService.daemon(plistName: diamondDiskHelperPlistName).unregister()
            refreshStatus()
        }
    }

    private func makeConnection() -> NSXPCConnection {
        if let existing = connection { return existing }
        let conn = NSXPCConnection(machServiceName: diamondDiskHelperMachServiceName, options: .privileged)
        conn.remoteObjectInterface = NSXPCInterface(with: DiamondDiskHelperProtocol.self)
        conn.invalidationHandler = { [weak self] in
            Task { @MainActor [weak self] in self?.connection = nil }
        }
        conn.resume()
        connection = conn
        return conn
    }

    public func authenticateUser(reason: String, completion: @escaping (Bool, String?) -> Void) {
        let context = LAContext()
        var err: NSError?
        if context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &err) {
            context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { ok, evalErr in
                DispatchQueue.main.async {
                    completion(ok, evalErr?.localizedDescription)
                }
            }
        } else {
            completion(false, err?.localizedDescription ?? "Authentication unavailable")
        }
    }

    public func startAdminScan(
        paths: [String],
        exclusions: [String],
        threadCount: UInt8,
        completion: @escaping (FileHandle?, Int32, String?) -> Void
    ) {
        let conn = makeConnection()
        guard let proxy = conn.remoteObjectProxyWithErrorHandler({ err in
            DispatchQueue.main.async {
                completion(nil, EIO, err.localizedDescription)
            }
        }) as? DiamondDiskHelperProtocol else {
            completion(nil, EIO, "Helper XPC proxy unavailable")
            return
        }
        proxy.startAdminScan(paths: paths, exclusions: exclusions, threadCount: threadCount) { fh, code, msg in
            DispatchQueue.main.async {
                completion(fh, code, msg)
            }
        }
    }

    public func deleteSnapshot(name: String, volume: String, reply: @escaping (Bool, String?) -> Void) {
        let conn = makeConnection()
        guard let proxy = conn.remoteObjectProxyWithErrorHandler({ err in
            DispatchQueue.main.async { reply(false, err.localizedDescription) }
        }) as? DiamondDiskHelperProtocol else {
            reply(false, "Helper XPC proxy unavailable")
            return
        }
        proxy.deleteAPFSSnapshot(name: name, volume: volume) { ok, msg in
            DispatchQueue.main.async { reply(ok, msg) }
        }
    }
}
