import Foundation
import SwiftUI

public enum SidebarSection: String, CaseIterable, Identifiable {
    case volumes = "Volumes & Folders"
    case spaceMap = "Space Map"
    case smartScan = "Smart Scan"
    case cleanup = "Cleanup"
    case largeFiles = "Large Files"
    case duplicates = "Duplicates"
    case advisor = "Advisor"
    case speed = "Speed"
    case apps = "Applications"
    case protection = "Protection"
    case feedback = "Feedback"
    case support = "Support"

    public var id: String { rawValue }

    public var symbol: String {
        switch self {
        case .volumes: return "internaldrive"
        case .spaceMap: return "bubbles.and.sparkles"
        case .smartScan: return "sparkle.magnifyingglass"
        case .cleanup: return "trash.slash"
        case .largeFiles: return "doc.badge.clock"
        case .duplicates: return "doc.on.doc"
        case .advisor: return "lightbulb"
        case .speed: return "gauge.with.dots.needle.67percent"
        case .apps: return "square.grid.2x2"
        case .protection: return "checkmark.shield"
        case .feedback: return "text.bubble"
        case .support: return "heart"
        }
    }
}

public struct ToastMessage: Identifiable, Equatable {
    public let id = UUID()
    public let text: String
    public let isError: Bool
}

@MainActor
public final class CareStore: ObservableObject {
    public static let shared = CareStore()

    @Published public var activeScreen: SidebarSection = .volumes
    @Published public var sidebarCollapsed: Bool = false

    @Published public var junkCategories: [JunkCategoryDTO]? = nil
    @Published public var junkScanning: Bool = false
    @Published public var junkCleaning: Bool = false
    @Published public var junkProgress: CareProgressDTO? = nil
    @Published public var lastCleanAt: Date? = nil
    @Published public var lastScanAt: Date? = nil

    @Published public var spaceSummary: SpaceSummaryDTO? = nil
    @Published public var spaceBusy: Bool = false
    @Published public var spaceProgress: CareProgressDTO? = nil

    @Published public var largeFiles: [LargeFileDTO]? = nil
    @Published public var largeFilesMinBytes: UInt64 = 0
    @Published public var largeFilesBusy: Bool = false
    @Published public var largeFilesProgress: CareProgressDTO? = nil

    @Published public var duplicateGroups: [DuplicateGroupDTO]? = nil
    @Published public var duplicatesBusy: Bool = false
    @Published public var duplicatesProgress: CareProgressDTO? = nil

    @Published public var startupItems: [StartupItemDTO]? = nil
    @Published public var startupBusy: Bool = false

    @Published public var appsInventory: AppsInventoryDTO? = nil
    @Published public var appsBusy: Bool = false
    public var apps: [InstalledAppDTO]? { appsInventory?.apps }

    @Published public var leftoversReport: LeftoversReportDTO? = nil
    @Published public var leftoversBusy: Bool = false
    @Published public var leftoversProgress: CareProgressDTO? = nil

    @Published public var protection: ProtectionStatusDTO? = nil
    @Published public var protectionBusy: Bool = false

    @Published public var toasts: [ToastMessage] = []

    private var junkTask: Task<Void, Never>?
    private var cleanTask: Task<Void, Never>?
    private var spaceTask: Task<Void, Never>?
    private var largeTask: Task<Void, Never>?
    private var dupesTask: Task<Void, Never>?
    private var appsTask: Task<Void, Never>?
    private var leftoversTask: Task<Void, Never>?

    public var safeReclaimableBytes: UInt64 {
        (junkCategories ?? []).filter { $0.safe }.reduce(0) { $0 + $1.size }
    }

    public func toast(_ text: String, isError: Bool = false) {
        let msg = ToastMessage(text: text, isError: isError)
        toasts.append(msg)
        Task {
            try? await Task.sleep(nanoseconds: 4_000_000_000)
            toasts.removeAll { $0.id == msg.id }
        }
    }

    public func runJunkScan() {
        junkTask?.cancel()
        junkScanning = true
        junkTask = Task { [weak self] in
            do {
                let res = try await CareEngine.scanJunk { p in
                    Task { @MainActor in self?.junkProgress = p }
                }
                self?.junkCategories = res
                self?.lastScanAt = Date()
            } catch CareError.cancelled {
                // ignored
            } catch {
                self?.toast(error.localizedDescription, isError: true)
            }
            self?.junkScanning = false
        }
    }

    public func cancelJunkScan() {
        junkTask?.cancel()
        junkScanning = false
    }

    public func runClean(ids: [String]) async -> CleanResultDTO? {
        guard !ids.isEmpty, !junkCleaning else { return nil }
        junkCleaning = true
        defer { junkCleaning = false }
        do {
            let result = try await CareEngine.cleanJunk(ids: ids) { [weak self] p in
                Task { @MainActor in self?.junkProgress = p }
            }
            self.lastCleanAt = Date()
            self.runJunkScan()
            return result
        } catch CareError.cancelled {
            return nil
        } catch {
            self.toast(error.localizedDescription, isError: true)
            return nil
        }
    }

    public func loadSpaceSummary(rootPath: String? = nil, scanEngine: ScannerEngineProtocol? = nil) {
        spaceTask?.cancel()
        spaceBusy = true
        spaceTask = Task { [weak self] in
            do {
                let res = try await CareEngine.spaceSummary(rootPath: rootPath, scanEngine: scanEngine) { p in
                    Task { @MainActor in self?.spaceProgress = p }
                }
                self?.spaceSummary = res
            } catch CareError.cancelled {
                // ignored
            } catch {
                self?.toast(error.localizedDescription, isError: true)
            }
            self?.spaceBusy = false
        }
    }

    public func loadLargeFiles(minBytes: UInt64, scanEngine: ScannerEngineProtocol? = nil, force: Bool = false) {
        if !force, largeFiles != nil, largeFilesMinBytes == minBytes { return }
        if largeFilesMinBytes != minBytes {
            largeFiles = nil
        }
        largeTask?.cancel()
        largeFilesBusy = true
        largeFilesMinBytes = minBytes
        largeTask = Task { [weak self] in
            do {
                let res = try await CareEngine.findLargeFiles(
                    minBytes: minBytes,
                    scanEngine: scanEngine,
                    onProgress: { p in
                        Task { @MainActor in self?.largeFilesProgress = p }
                    },
                    onPartial: { partial in
                        Task { @MainActor in
                            guard let self, self.largeFilesBusy else { return }
                            self.largeFiles = partial
                        }
                    }
                )
                self?.largeFiles = res
            } catch CareError.cancelled {
                // ignored
            } catch {
                self?.toast(error.localizedDescription, isError: true)
            }
            self?.largeFilesBusy = false
        }
    }

    public func cancelLargeFiles() {
        largeTask?.cancel()
        largeFilesBusy = false
    }

    public func loadDuplicates(force: Bool = false) {
        if !force, duplicateGroups != nil { return }
        dupesTask?.cancel()
        duplicatesBusy = true
        dupesTask = Task { [weak self] in
            do {
                let res = try await CareEngine.findDuplicates { p in
                    Task { @MainActor in self?.duplicatesProgress = p }
                }
                self?.duplicateGroups = res
            } catch CareError.cancelled {
                // ignored
            } catch {
                self?.toast(error.localizedDescription, isError: true)
            }
            self?.duplicatesBusy = false
        }
    }

    public func cancelDuplicates() {
        dupesTask?.cancel()
        duplicatesBusy = false
    }

    public func loadStartup(force: Bool = false) {
        if !force, startupItems != nil { return }
        startupBusy = true
        Task {
            self.startupItems = await CareEngine.listStartupItems()
            self.startupBusy = false
        }
    }

    public func toggleStartup(id: String, enabled: Bool) {
        Task {
            do {
                self.startupItems = try await CareEngine.setStartupItem(id: id, enabled: enabled)
                self.toast(enabled ? "Enabled — takes effect next start" : "Disabled — takes effect next start")
            } catch {
                self.toast(error.localizedDescription, isError: true)
            }
        }
    }

    public func loadApps(force: Bool = false) {
        if !force, appsInventory != nil { return }
        appsTask?.cancel()
        appsBusy = true
        appsTask = Task { [weak self] in
            do {
                let inv = try await CareEngine.listApps()
                self?.appsInventory = inv
            } catch CareError.cancelled {
                // ignored
            } catch {
                self?.toast(error.localizedDescription, isError: true)
            }
            self?.appsBusy = false
        }
    }

    public func removeInstalledApp(id: String) {
        guard var inv = appsInventory,
              let idx = inv.apps.firstIndex(where: { $0.id == id }) else { return }
        let removedBytes = inv.apps[idx].size ?? 0
        inv.apps.remove(at: idx)
        inv.sumAppBytes = inv.sumAppBytes >= removedBytes ? inv.sumAppBytes - removedBytes : 0
        if let ft = inv.folderTotalBytes {
            inv.folderTotalBytes = ft >= removedBytes ? ft - removedBytes : 0
        }
        appsInventory = inv
    }

    public func loadLeftovers(force: Bool = false) {
        if !force, leftoversReport != nil { return }
        leftoversTask?.cancel()
        leftoversBusy = true
        leftoversTask = Task { [weak self] in
            do {
                let rep = try await CareEngine.scanLeftovers { p in
                    Task { @MainActor in self?.leftoversProgress = p }
                }
                self?.leftoversReport = rep
            } catch CareError.cancelled {
                // ignored
            } catch {
                self?.toast(error.localizedDescription, isError: true)
            }
            self?.leftoversBusy = false
        }
    }

    public func trashLeftovers(paths: [String]) async -> TrashLeftoversResultDTO? {
        guard !paths.isEmpty else { return nil }
        do {
            let res = try await CareEngine.trashLeftovers(paths: paths) { [weak self] p in
                Task { @MainActor in self?.leftoversProgress = p }
            }
            let removedSet = Set(res.outcomes.filter { $0.ok }.map { $0.path })
            if var rep = leftoversReport, !removedSet.isEmpty {
                rep.items.removeAll { removedSet.contains($0.path) }
                rep.totalBytes = rep.items.reduce(0) { $0 + $1.size }
                leftoversReport = rep
            }
            if let denied = res.outcomes.first(where: { !$0.ok }) {
                toast(denied.message, isError: true)
            } else {
                toast("Moved \(res.trashed) item(s) to Trash")
            }
            return res
        } catch CareError.cancelled {
            return nil
        } catch {
            toast(error.localizedDescription, isError: true)
            return nil
        }
    }

    public func loadProtection(force: Bool = false) {
        if !force, protection != nil { return }
        protectionBusy = true
        Task {
            self.protection = await CareEngine.protectionStatus()
            self.protectionBusy = false
        }
    }
}
