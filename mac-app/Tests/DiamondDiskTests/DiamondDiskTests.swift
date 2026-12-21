import XCTest
import CScannerCore
@testable import DiamondDisk
@testable import DiamondDiskShared

final class DiamondDiskTests: XCTestCase {
    func testScannerVersionPositive() {
        XCTAssertGreaterThan(scanner_version(), 0)
    }
}

final class FFIIntegrationTests: XCTestCase {
    func testRealScanWithAndWithoutExclusions() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("dd_swift_ffi_\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("skip"), withIntermediateDirectories: true)
        try Data(repeating: 1, count: 4096).write(to: dir.appendingPathComponent("keep_💎_café.bin"))
        try Data(repeating: 2, count: 8192).write(to: dir.appendingPathComponent("skip/ignored.bin"))
        defer { try? FileManager.default.removeItem(at: dir) }

        let eng = try XCTUnwrap(RustScannerEngine(targetPaths: [dir.path], excludePaths: [dir.appendingPathComponent("skip").path], threadCount: 2))
        var prog = eng.pollProgress()
        var tries = 0
        while prog.state == .running || prog.state == .merging {
            Thread.sleep(forTimeInterval: 0.005)
            prog = eng.pollProgress()
            tries += 1
            XCTAssertLessThan(tries, 400)
        }
        XCTAssertEqual(prog.state, .done)
        XCTAssertEqual(prog.filesScanned, 1)
        let children = eng.getChildren(parentId: 1, offset: 0, limit: 10, includeHidden: true)
        XCTAssertTrue(children.contains { $0.name == "keep_💎_café.bin" })
    }

    func testRapidStartCancelCyclesNoCrash() {
        for _ in 0..<20 {
            autoreleasepool {
                let eng = RustScannerEngine(targetPaths: ["/tmp"], excludePaths: [], threadCount: 2)
                Thread.sleep(forTimeInterval: 0.002)
                eng?.cancel()
            }
        }
    }
}

final class VolumeMonitorTests: XCTestCase {
    @MainActor
    func testStartupVolumeDetectedAndHelpersExcluded() {
        let monitor = VolumeMonitor()
        XCTAssertFalse(monitor.volumes.isEmpty)
        XCTAssertTrue(monitor.volumes.contains { $0.mountPath == "/" })
        XCTAssertTrue(VolumeMonitor.isExcludedHelperMount("/System/Volumes/Preboot"))
        XCTAssertTrue(VolumeMonitor.isExcludedHelperMount("/System/Volumes/VM"))
        XCTAssertTrue(VolumeMonitor.isExcludedHelperMount("/System/Volumes/Data"))
        XCTAssertFalse(VolumeMonitor.isExcludedHelperMount("/"))
    }
}

final class PermissionUXTests: XCTestCase {
    func testTCCPathClassification() {
        XCTAssertTrue(PermissionManager.isTCCSensitivePath("/Users/alex/Pictures/Photos Library.photoslibrary"))
        XCTAssertTrue(PermissionManager.isTCCSensitivePath("/Users/alex/Library/Mail"))
        XCTAssertFalse(PermissionManager.isTCCSensitivePath("/Users/alex/Downloads"))
    }
}

final class SunburstLayoutTests: XCTestCase {
    func testZeroByteDirectoryNoNaN() {
        let mock = MockScannerEngine(itemCount: 0)
        let layout = SunburstLayout(engine: mock, rootId: 999, includeHidden: true)
        XCTAssertTrue(layout.arcs.isEmpty)
        XCTAssertEqual(layout.hitTest(point: CGPoint(x: 50, y: 50), center: CGPoint(x: 50, y: 50), maxRadius: 40), .centerBack)
    }

    func testHitTestAndAggregation() {
        let mock = MockScannerEngine(itemCount: 80)
        let layout = SunburstLayout(engine: mock, rootId: 1, includeHidden: true)
        XCTAssertFalse(layout.arcs.isEmpty)
        for arc in layout.arcs {
            XCTAssertFalse(arc.startAngle.isNaN)
            XCTAssertFalse(arc.endAngle.isNaN)
            XCTAssertLessThanOrEqual(arc.startAngle, arc.endAngle)
        }
        XCTAssertEqual(layout.hitTest(point: CGPoint(x: 100, y: 100), center: CGPoint(x: 100, y: 100), maxRadius: 80), .centerBack)
        XCTAssertEqual(layout.hitTest(point: CGPoint(x: 500, y: 500), center: CGPoint(x: 100, y: 100), maxRadius: 80), .none)
    }
}

final class ExportTests: XCTestCase {
    func testCSVAndJSONExport() throws {
        let mock = MockScannerEngine(itemCount: 5)
        let tmp = FileManager.default.temporaryDirectory
        let csvURL = tmp.appendingPathComponent("dd_export_\(UUID().uuidString).csv")
        let jsonURL = tmp.appendingPathComponent("dd_export_\(UUID().uuidString).json")
        defer {
            try? FileManager.default.removeItem(at: csvURL)
            try? FileManager.default.removeItem(at: jsonURL)
        }
        try ExportService.exportCSV(engine: mock, rootId: 1, includeHidden: true, to: csvURL)
        let csv = try String(contentsOf: csvURL)
        XCTAssertTrue(csv.hasPrefix("path,allocated_bytes,type,flags\n"))
        XCTAssertTrue(csv.contains("Pictures.photoslibrary"))

        try ExportService.exportJSON(engine: mock, rootId: 1, includeHidden: true, to: jsonURL)
        let jsonData = try Data(contentsOf: jsonURL)
        let parsed = try JSONSerialization.jsonObject(with: jsonData) as? [[String: Any]]
        XCTAssertNotNil(parsed)
        XCTAssertGreaterThan(parsed?.count ?? 0, 0)
    }
}

final class SafetyStopperTests: XCTestCase {
    func testHardBlocksAndSymlinkSafety() {
        XCTAssertTrue(SafetyStopper.evaluate(fullPath: "/", flags: 0).isBlocked)
        XCTAssertTrue(SafetyStopper.evaluate(fullPath: "/System", flags: 0).isBlocked)
        XCTAssertTrue(SafetyStopper.evaluate(fullPath: "/System/../System/Library", flags: 0).isBlocked)
        XCTAssertTrue(SafetyStopper.evaluate(fullPath: "/usr/bin", flags: 0).isBlocked)
        XCTAssertTrue(SafetyStopper.evaluate(fullPath: "/Users/alex/file.txt", flags: UInt16(DD_FLAG_SIP)).isBlocked)
        XCTAssertTrue(SafetyStopper.evaluate(fullPath: "/Users/alex/file.txt", flags: 0, isVolumeReadOnly: true).isBlocked)
        XCTAssertTrue(SafetyStopper.evaluate(fullPath: "/Users/alex/file.txt", flags: 0, isVolumeEjected: true).isBlocked)

        // Harmless user symlink pointing to /usr must still be deletable
        let linkVerdict = SafetyStopper.evaluate(fullPath: "/Users/alex/Desktop/my_link", flags: UInt16(DD_FLAG_SYMLINK))
        XCTAssertEqual(linkVerdict, .safe)

        // Soft warning inside ~/Library
        let libVerdict = SafetyStopper.evaluate(fullPath: NSHomeDirectory() + "/Library/Caches/foo", flags: 0)
        if case .softWarning = libVerdict {} else {
            XCTFail("Expected soft warning for ~/Library path, got \(libVerdict)")
        }
    }
}

final class DeletionFlowTests: XCTestCase {
    @MainActor
    func testCollectorDeduplicationAndLiveDelete() {
        let manager = DeletionManager()
        let parent = "/tmp/dd_collect_parent"
        let child = "/tmp/dd_collect_parent/sub"
        manager.stage(nodeId: 2, name: "sub", fullPath: child, sizeBytes: 100, flags: 0)
        XCTAssertEqual(manager.stagedItems.count, 1)
        manager.stage(nodeId: 1, name: "parent", fullPath: parent, sizeBytes: 500, flags: UInt16(DD_FLAG_DIR))
        XCTAssertEqual(manager.stagedItems.count, 1)
        XCTAssertEqual(manager.stagedItems.first?.id, 1)
        XCTAssertEqual(manager.totalStagedBytes, 500)
    }
}

final class HelperSecurityTests: XCTestCase {
    func testHelperIdentifiersAndStopperParity() {
        XCTAssertEqual(diamondDiskHelperMachServiceName, "com.diamonddisk.app.helper")
        XCTAssertEqual(diamondDiskAppBundleIdentifier, "com.diamonddisk.app")
        XCTAssertTrue(SafetyStopper.evaluate(fullPath: "/Library/Apple/System", flags: 0).isBlocked)
    }
}
