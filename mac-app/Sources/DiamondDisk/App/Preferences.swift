import Foundation
import SwiftUI

public enum SizeUnitMode: String, CaseIterable, Identifiable {
    case decimalSI = "decimal"
    case binaryIEC = "binary"
    public var id: String { rawValue }
    public var label: String {
        switch self {
        case .decimalSI: return "Decimal SI (GB)"
        case .binaryIEC: return "Binary (GiB)"
        }
    }
}

public enum DefaultDeleteAction: String, CaseIterable, Identifiable {
    case moveToTrash = "trash"
    case alwaysAsk = "ask"
    public var id: String { rawValue }
    public var label: String {
        switch self {
        case .moveToTrash: return "Move to Trash"
        case .alwaysAsk: return "Always Ask"
        }
    }
}

public enum SunburstPaletteKind: String, CaseIterable, Identifiable {
    case vibrant = "Vibrant"
    case pastel = "Pastel"
    case highContrast = "High-Contrast"
    case colorblindSafe = "Colorblind-Safe"
    public var id: String { rawValue }
}

public enum AppThemeMode: String, CaseIterable, Identifiable {
    case system = "System"
    case light = "Light"
    case dark = "Dark"
    public var id: String { rawValue }
}

/// Pane layout: both panes, visualization only, or file explorer only.
public enum AnalysisViewMode: String, CaseIterable, Identifiable {
    case split = "Split"
    case left = "Left"
    case right = "Right"
    public var id: String { rawValue }

    /// Maps persisted values (including legacy `Ring` / `List`) to the current cases.
    public static func from(raw: String) -> AnalysisViewMode {
        switch raw {
        case "Ring": return .left
        case "List": return .right
        default: return AnalysisViewMode(rawValue: raw) ?? .split
        }
    }
}

public enum AmbientBackgroundStyle: String, CaseIterable, Identifiable {
    case mist = "Mist"
    case grid = "Grid"
    case dots = "Dots"
    case grain = "Grain"
    public var id: String { rawValue }
}

public enum VisualizationKind: String, CaseIterable, Identifiable {
    case sunburst = "Sunburst"
    case treemap = "Treemap"
    case circlePacking = "Circle Packing"
    case icicle = "Icicle"
    case bubblePhysics = "Bubble Physics"
    public var id: String { rawValue }

    public var symbol: String {
        switch self {
        case .sunburst: return "chart.pie"
        case .treemap: return "square.grid.2x2"
        case .circlePacking: return "circle.hexagongrid"
        case .icicle: return "chart.bar.doc.horizontal"
        case .bubblePhysics: return "bubbles.and.sparkles"
        }
    }
}

public enum FilenameTruncationMode: String, CaseIterable, Identifiable {
    case middle = "middle"
    case tail = "tail"
    case scrollName = "scroll"
    public var id: String { rawValue }
    public var label: String {
        switch self {
        case .middle: return "Truncate Middle (first…last)"
        case .tail: return "Truncate End"
        case .scrollName: return "Scroll Long Names"
        }
    }
}

public enum BrowserDisplayMode: String, CaseIterable, Identifiable {
    case tree = "Tree"
    case list = "List"
    case icon = "Icon"
    public var id: String { rawValue }
}

public enum ByteFormatterHelper {
    public static func format(_ bytes: UInt64, mode: SizeUnitMode = .decimalSI) -> String {
        let formatter = ByteCountFormatter()
        formatter.countStyle = (mode == .binaryIEC) ? .binary : .decimal
        formatter.includesUnit = true
        formatter.isAdaptive = true
        return formatter.string(fromByteCount: Int64(clamping: bytes))
    }
}

@MainActor
public final class AppPreferences: ObservableObject {
    public static let shared = AppPreferences()

    @AppStorage("sizeUnitMode") public var sizeUnitModeRaw: String = SizeUnitMode.decimalSI.rawValue
    @AppStorage("defaultDeleteAction") public var defaultDeleteRaw: String = DefaultDeleteAction.moveToTrash.rawValue
    @AppStorage("showHiddenByDefault") public var showHiddenByDefault: Bool = true
    @AppStorage("workerThreadOverride") public var workerThreadOverride: Int = 0 // 0 = Auto
    @AppStorage("excludedPathsJSON") private var excludedPathsJSON: String = "[]"
    @AppStorage("sunburstPalette") public var sunburstPaletteRaw: String = SunburstPaletteKind.vibrant.rawValue
    @AppStorage("appThemeMode") public var appThemeModeRaw: String = AppThemeMode.system.rawValue
    @AppStorage("ambientBackgroundStyle") public var ambientBackgroundStyleRaw: String = AmbientBackgroundStyle.mist.rawValue
    @AppStorage("largeFileMinMb") public var largeFileMinMb: Int = 500
    @AppStorage("confirmBeforeClean") public var confirmBeforeClean: Bool = true
    @AppStorage("hasCompletedOnboarding") public var hasCompletedOnboarding: Bool = false
    @AppStorage("analysisViewMode") public var analysisViewModeRaw: String = AnalysisViewMode.split.rawValue
    @AppStorage("browserDisplayMode") public var browserDisplayModeRaw: String = BrowserDisplayMode.tree.rawValue
    @AppStorage("visualizationKind") public var visualizationKindRaw: String = VisualizationKind.sunburst.rawValue
    @AppStorage("filenameTruncationMode") public var filenameTruncationModeRaw: String = FilenameTruncationMode.middle.rawValue
    @AppStorage("suppressLimitedAccessPrompt") public var suppressLimitedAccessPrompt: Bool = false

    public var visualizationKind: VisualizationKind {
        get { VisualizationKind(rawValue: visualizationKindRaw) ?? .sunburst }
        set { visualizationKindRaw = newValue.rawValue; objectWillChange.send() }
    }

    public var filenameTruncationMode: FilenameTruncationMode {
        get { FilenameTruncationMode(rawValue: filenameTruncationModeRaw) ?? .middle }
        set { filenameTruncationModeRaw = newValue.rawValue; objectWillChange.send() }
    }

    public var analysisViewMode: AnalysisViewMode {
        get { AnalysisViewMode.from(raw: analysisViewModeRaw) }
        set { analysisViewModeRaw = newValue.rawValue; objectWillChange.send() }
    }

    public var browserDisplayMode: BrowserDisplayMode {
        get { BrowserDisplayMode(rawValue: browserDisplayModeRaw) ?? .tree }
        set { browserDisplayModeRaw = newValue.rawValue; objectWillChange.send() }
    }

    public var sizeUnitMode: SizeUnitMode {
        get { SizeUnitMode(rawValue: sizeUnitModeRaw) ?? .decimalSI }
        set { sizeUnitModeRaw = newValue.rawValue; objectWillChange.send() }
    }

    public var sunburstPalette: SunburstPaletteKind {
        get { SunburstPaletteKind(rawValue: sunburstPaletteRaw) ?? .vibrant }
        set { sunburstPaletteRaw = newValue.rawValue; objectWillChange.send() }
    }

    public var appThemeMode: AppThemeMode {
        get { AppThemeMode(rawValue: appThemeModeRaw) ?? .system }
        set { appThemeModeRaw = newValue.rawValue; objectWillChange.send() }
    }

    public var preferredColorScheme: ColorScheme? {
        switch appThemeMode {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }

    public var excludedPaths: [String] {
        get {
            guard let data = excludedPathsJSON.data(using: .utf8),
                  let arr = try? JSONDecoder().decode([String].self, from: data) else {
                return []
            }
            return arr
        }
        set {
            if let data = try? JSONEncoder().encode(newValue),
               let str = String(data: data, encoding: .utf8) {
                excludedPathsJSON = str
                objectWillChange.send()
            }
        }
    }

    public func formatBytes(_ bytes: UInt64) -> String {
        ByteFormatterHelper.format(bytes, mode: sizeUnitMode)
    }
}
