import AppKit
import CScannerCore

/// Flushes icon caches and returns freed heap pages when macOS signals memory pressure.
@MainActor
final class MemoryHygiene {
    static let shared = MemoryHygiene()
    private var source: DispatchSourceMemoryPressure?

    func start() {
        guard source == nil else { return }
        let src = DispatchSource.makeMemoryPressureSource(eventMask: [.warning, .critical], queue: .main)
        src.setEventHandler {
            SharedFileIconCache.cache.removeAllObjects()
            _ = scanner_malloc_zone_pressure_relief()
        }
        src.resume()
        source = src
    }
}
