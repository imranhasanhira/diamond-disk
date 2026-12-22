import Foundation
import CScannerCore

// MARK: - Codable DTOs

public struct JunkCategoryDTO: Codable, Identifiable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let description: String
    public let icon: String
    public let size: UInt64
    public let count: UInt64
    public let safe: Bool
    public let permissionDenied: Bool
    public let locations: [String]
}

public struct CleanResultDTO: Codable, Equatable, Sendable {
    public let freed: UInt64
    public let removed: UInt64
    public let failed: UInt64
    public let skipped: [String]
}

public struct SpaceBubbleDTO: Codable, Identifiable, Equatable, Sendable {
    public var id: String { "\(path)|\(name)" }
    public let name: String
    public let path: String
    public let size: UInt64
    public let kind: String
    public let icon: String
    public let reclaimable: UInt64
}

public struct SpaceSummaryDTO: Codable, Equatable, Sendable {
    public let name: String
    public let path: String
    public let size: UInt64
    public let reclaimable: UInt64
    public let children: [SpaceBubbleDTO]
}

public struct LargeFileDTO: Codable, Identifiable, Equatable, Sendable {
    public var id: String { path }
    public let path: String
    public let name: String
    public let size: UInt64
    public let modified: UInt64
    public let accessed: UInt64
    public let kind: String
}

public struct DuplicateFileDTO: Codable, Identifiable, Equatable, Sendable {
    public var id: String { path }
    public let path: String
    public let modified: UInt64
}

public struct DuplicateGroupDTO: Codable, Identifiable, Equatable, Sendable {
    public var id: String { hash }
    public let hash: String
    public let size: UInt64
    public let files: [DuplicateFileDTO]
    public var wastedBytes: UInt64 {
        size * UInt64(max(0, files.count - 1))
    }
}

public struct StartupItemDTO: Codable, Identifiable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let command: String
    public let location: String
    public let enabled: Bool
    public let impact: String // "high" | "medium" | "low"
    public let canToggle: Bool
    public let needsAdmin: Bool
}

public struct InstalledAppDTO: Codable, Identifiable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let version: String?
    public let publisher: String?
    public let size: UInt64?
    public let installed: UInt64?
    public let updated: UInt64?
    public let lastUsed: UInt64?
    public let path: String?
    public let iconPath: String?
    public let canUninstall: Bool
    public let uninstallReason: String?
}

public struct AppsInventoryDTO: Codable, Equatable, Sendable {
    public var apps: [InstalledAppDTO]
    public var sumAppBytes: UInt64
    public var folderTotalBytes: UInt64?
    public var utilitiesBytes: UInt64
    public var unaccountedBytes: UInt64
    public var otherBytes: UInt64
    public var permissionDenied: Bool
}

public struct LeftoverItemDTO: Codable, Identifiable, Equatable, Sendable {
    public var id: String { path }
    public let path: String
    public let name: String
    public let kind: String
    public let size: UInt64
    public let lastModified: UInt64
    public let reason: String
    public let safe: Bool
}

public struct LeftoversReportDTO: Codable, Equatable, Sendable {
    public var items: [LeftoverItemDTO]
    public var totalBytes: UInt64
    public var permissionDenied: Bool
}

public struct TrashLeftoverOutcomeDTO: Codable, Equatable, Sendable {
    public let path: String
    public let ok: Bool
    public let message: String
}

public struct TrashLeftoversResultDTO: Codable, Equatable, Sendable {
    public let trashed: UInt64
    public let failed: UInt64
    public let outcomes: [TrashLeftoverOutcomeDTO]
}

public struct UninstallResultDTO: Codable, Equatable, Sendable {
    public let ok: Bool
    public let message: String
}

public struct ProtectionStatusDTO: Codable, Equatable, Sendable {
    public let provider: String
    public let enabled: Bool
    public let realtime: Bool?
    public let firewall: Bool?
    public let definitionsUpdated: UInt64?
    public let lastScan: UInt64?
    public let score: UInt8
    public let notes: [String]
}

public struct AdvisorSuggestionDTO: Codable, Identifiable, Equatable, Sendable {
    public var id: String { "\(path)|\(verdict)|\(reason)" }
    public let path: String
    public let verdict: String // "safe" | "review" | "keep"
    public let reason: String
    public let actionHint: String
}

public struct LocalAdviceDTO: Codable, Equatable, Sendable {
    public let answer: String
    public let suggestions: [AdvisorSuggestionDTO]
}

public struct FeedbackResultDTO: Codable, Equatable, Sendable {
    public let ok: Bool
    public let savedPath: String?
    public let mailtoUrl: String?
    public let message: String
}

public struct CareProgressDTO: Equatable, Sendable {
    public let state: UInt8
    public let done: UInt64
    public let total: UInt64
    public let phase: String
    public let current: String
}

public enum CareError: LocalizedError {
    case core(String)
    case cancelled
    case invalidResponse

    public var errorDescription: String? {
        switch self {
        case .core(let msg): return msg
        case .cancelled: return "Cancelled"
        case .invalidResponse: return "Could not read response from scanner core"
        }
    }
}

// MARK: - Thread-Safe macOS Trash Callback (0=ok, 1=locked, 2=denied, 3=gone, 4=error)

private let macOSTrashCallback: TrashCallback = { cPath in
    guard let cPath else { return 4 }
    let path = String(cString: cPath)
    let url = URL(fileURLWithPath: path)
    let fm = FileManager()
    guard fm.fileExists(atPath: path) else { return 3 }
    do {
        try fm.trashItem(at: url, resultingItemURL: nil)
        return 0
    } catch let error as NSError {
        if error.domain == NSCocoaErrorDomain {
            switch error.code {
            case NSFileNoSuchFileError, NSFileReadNoSuchFileError: return 3
            case NSFileWriteNoPermissionError, NSFileReadNoPermissionError: return 2
            case NSFileWriteVolumeReadOnlyError: return 2
            default: return 1
            }
        }
        if error.domain == NSPOSIXErrorDomain {
            switch Int32(error.code) {
            case ENOENT: return 3
            case EACCES, EPERM: return 2
            case EBUSY: return 1
            default: return 4
            }
        }
        return 4
    }
}

private struct CareErrorResponse: Decodable {
    let error: String
}

// MARK: - CareEngine Bridge

public enum CareEngine {
    private static func takeString(_ ptr: UnsafeMutablePointer<CChar>?) -> String? {
        guard let ptr else { return nil }
        defer { scanner_free_string(ptr) }
        return String(cString: ptr)
    }

    private static func readCString<T>(_ tuple: T) -> String {
        withUnsafeBytes(of: tuple) { raw in
            let bytes = raw.prefix { $0 != 0 }
            return String(decoding: bytes, as: UTF8.self)
        }
    }

    private static func runAsync<T: Decodable>(
        launch: () -> OpaquePointer?,
        onProgress: ((CareProgressDTO) -> Void)?,
        onPartial: ((Data) -> Void)? = nil
    ) async throws -> T {
        guard let handle = launch() else {
            throw CareError.core("Could not start task")
        }
        let addr = UInt(bitPattern: handle)
        return try await withTaskCancellationHandler {
            defer {
                if let ptr = OpaquePointer(bitPattern: addr) {
                    care_task_free(ptr)
                }
            }
            var prog = CareProgress()
            var lastPartialGen: UInt64 = 0
            while true {
                if Task.isCancelled {
                    if let ptr = OpaquePointer(bitPattern: addr) {
                        care_task_cancel(ptr)
                    }
                    throw CareError.cancelled
                }
                guard let ptr = OpaquePointer(bitPattern: addr) else {
                    throw CareError.invalidResponse
                }
                let state = care_task_poll(ptr, &prog)
                let dto = CareProgressDTO(
                    state: state,
                    done: prog.done,
                    total: prog.total,
                    phase: readCString(prog.phase),
                    current: readCString(prog.current)
                )
                onProgress?(dto)
                if let onPartial, state == 0 {
                    var nextGen: UInt64 = lastPartialGen
                    if let partialJson = takeString(care_task_poll_partial_json(ptr, lastPartialGen, &nextGen)),
                       let partialData = partialJson.data(using: .utf8) {
                        lastPartialGen = nextGen
                        onPartial(partialData)
                    }
                }
                if state != 0 {
                    if state == 2 { throw CareError.cancelled }
                    guard let json = takeString(care_task_take_result_json(ptr)),
                          let data = json.data(using: .utf8) else {
                        throw CareError.invalidResponse
                    }
                    if state == 3 {
                        let msg = (try? JSONDecoder().decode(CareErrorResponse.self, from: data))?.error ?? "Task failed"
                        throw CareError.core(msg)
                    }
                    return try JSONDecoder().decode(T.self, from: data)
                }
                try await Task.sleep(nanoseconds: 90_000_000)
            }
        } onCancel: {
            if let ptr = OpaquePointer(bitPattern: addr) {
                care_task_cancel(ptr)
            }
        }
    }

    public static func scanJunk(onProgress: ((CareProgressDTO) -> Void)? = nil) async throws -> [JunkCategoryDTO] {
        try await runAsync(launch: { care_start_junk_scan() }, onProgress: onProgress)
    }

    public static func cleanJunk(ids: [String], onProgress: ((CareProgressDTO) -> Void)? = nil) async throws -> CleanResultDTO {
        try await runAsync(
            launch: {
                let cStrings = ids.map { strdup($0) }
                defer { cStrings.forEach { free($0) } }
                return cStrings.withUnsafeBufferPointer { buf in
                    let constPtrs = buf.map { UnsafePointer<CChar>($0) }
                    return constPtrs.withUnsafeBufferPointer { cbuf in
                        care_start_junk_clean(cbuf.baseAddress, cbuf.count, macOSTrashCallback)
                    }
                }
            },
            onProgress: onProgress
        )
    }

    public static func spaceSummary(
        rootPath: String? = nil,
        scanEngine: ScannerEngineProtocol? = nil,
        onProgress: ((CareProgressDTO) -> Void)? = nil
    ) async throws -> SpaceSummaryDTO {
        try await runAsync(
            launch: {
                let startWithHandle: (OpaquePointer?) -> OpaquePointer? = { scanHandle in
                    if let rootPath {
                        return rootPath.withCString { care_start_space_summary(scanHandle, $0) }
                    }
                    return care_start_space_summary(scanHandle, nil)
                }
                if let scanEngine {
                    return scanEngine.withNativeHandle(startWithHandle)
                }
                return startWithHandle(nil)
            },
            onProgress: onProgress
        )
    }

    public static func findLargeFiles(
        minBytes: UInt64,
        maxResults: UInt32 = 300,
        scanEngine: ScannerEngineProtocol? = nil,
        onProgress: ((CareProgressDTO) -> Void)? = nil,
        onPartial: (([LargeFileDTO]) -> Void)? = nil
    ) async throws -> [LargeFileDTO] {
        try await runAsync(
            launch: {
                if let scanEngine {
                    return scanEngine.withNativeHandle { care_start_large_files($0, minBytes, maxResults) }
                }
                return care_start_large_files(nil, minBytes, maxResults)
            },
            onProgress: onProgress,
            onPartial: onPartial.map { handler in
                { data in
                    if let list = try? JSONDecoder().decode([LargeFileDTO].self, from: data) {
                        handler(list)
                    }
                }
            }
        )
    }

    public static func findDuplicates(minBytes: UInt64 = 1_048_576, maxGroups: UInt32 = 200, onProgress: ((CareProgressDTO) -> Void)? = nil) async throws -> [DuplicateGroupDTO] {
        try await runAsync(launch: { care_start_duplicates(minBytes, maxGroups) }, onProgress: onProgress)
    }

    public static func listApps(onProgress: ((CareProgressDTO) -> Void)? = nil) async throws -> AppsInventoryDTO {
        try await runAsync(launch: { care_start_apps_list() }, onProgress: onProgress)
    }

    public static func scanLeftovers(onProgress: ((CareProgressDTO) -> Void)? = nil) async throws -> LeftoversReportDTO {
        try await runAsync(launch: { care_start_leftovers_scan() }, onProgress: onProgress)
    }

    public static func trashLeftovers(paths: [String], onProgress: ((CareProgressDTO) -> Void)? = nil) async throws -> TrashLeftoversResultDTO {
        try await runAsync(
            launch: {
                let cStrings = paths.map { strdup($0) }
                defer { cStrings.forEach { free($0) } }
                return cStrings.withUnsafeBufferPointer { buf in
                    let constPtrs = buf.map { UnsafePointer<CChar>($0) }
                    return constPtrs.withUnsafeBufferPointer { cbuf in
                        care_trash_leftovers(cbuf.baseAddress, cbuf.count, macOSTrashCallback)
                    }
                }
            },
            onProgress: onProgress
        )
    }

    public static func reclaimableBytes(forPath path: String) -> UInt64 {
        path.withCString { care_reclaimable_bytes_for_path($0) }
    }

    public static func listStartupItems() async -> [StartupItemDTO] {
        await Task.detached(priority: .userInitiated) {
            guard let json = takeString(care_list_startup_json()),
                  let data = json.data(using: .utf8),
                  let items = try? JSONDecoder().decode([StartupItemDTO].self, from: data) else {
                return []
            }
            return items
        }.value
    }

    public static func setStartupItem(id: String, enabled: Bool) async throws -> [StartupItemDTO] {
        try await Task.detached(priority: .userInitiated) {
            guard let json = id.withCString({ takeString(care_set_startup_item($0, enabled ? 1 : 0)) }),
                  let data = json.data(using: .utf8) else {
                throw CareError.invalidResponse
            }
            if let items = try? JSONDecoder().decode([StartupItemDTO].self, from: data) {
                return items
            }
            struct ErrObj: Decodable { let error: String }
            let msg = (try? JSONDecoder().decode(ErrObj.self, from: data))?.error ?? "Could not change startup item"
            throw CareError.core(msg)
        }.value
    }

    public static func uninstallApp(id: String) async -> UninstallResultDTO {
        await Task.detached(priority: .userInitiated) {
            guard let json = id.withCString({ takeString(care_uninstall_app($0, macOSTrashCallback)) }),
                  let data = json.data(using: .utf8),
                  let res = try? JSONDecoder().decode(UninstallResultDTO.self, from: data) else {
                return UninstallResultDTO(ok: false, message: "Could not remove application")
            }
            return res
        }.value
    }

    public static func protectionStatus() async -> ProtectionStatusDTO? {
        await Task.detached(priority: .userInitiated) {
            guard let json = takeString(care_get_protection_json()),
                  let data = json.data(using: .utf8) else {
                return nil
            }
            return try? JSONDecoder().decode(ProtectionStatusDTO.self, from: data)
        }.value
    }

    public static func localAdvice(question: String) async -> LocalAdviceDTO {
        await Task.detached(priority: .userInitiated) {
            guard let json = question.withCString({ takeString(care_local_advice_json($0)) }),
                  let data = json.data(using: .utf8),
                  let adv = try? JSONDecoder().decode(LocalAdviceDTO.self, from: data) else {
                return LocalAdviceDTO(answer: "Run Smart Scan first to analyze your disk.", suggestions: [])
            }
            return adv
        }.value
    }

    public static func saveFeedback(kind: String, rating: UInt8, message: String, email: String, includeSys: Bool) async -> FeedbackResultDTO {
        await Task.detached(priority: .userInitiated) {
            let ptr = kind.withCString { k in
                message.withCString { m in
                    email.withCString { e in
                        care_save_feedback_json(k, rating, m, e, includeSys ? 1 : 0)
                    }
                }
            }
            guard let json = takeString(ptr),
                  let data = json.data(using: .utf8),
                  let res = try? JSONDecoder().decode(FeedbackResultDTO.self, from: data) else {
                return FeedbackResultDTO(ok: false, savedPath: nil, mailtoUrl: nil, message: "Could not save feedback")
            }
            return res
        }.value
    }

    public static func isAllowedExternalURL(_ urlString: String) -> Bool {
        urlString.withCString { care_is_allowed_external_url($0) != 0 }
    }
}
