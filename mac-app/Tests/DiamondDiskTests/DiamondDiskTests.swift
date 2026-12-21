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
        XCTAssertEqual(layout.hitTest(point: CGPoint(x: 50, y: 50), center: CGPoint(x: 50, y: 50), maxRadius: 40), .centerInfo)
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
        XCTAssertEqual(layout.hitTest(point: CGPoint(x: 100, y: 100), center: CGPoint(x: 100, y: 100), maxRadius: 80), .centerInfo)
        let upPoint = CGPoint(x: 100, y: 100 - (80 * 0.24) * 0.62)
        XCTAssertEqual(layout.hitTest(point: upPoint, center: CGPoint(x: 100, y: 100), maxRadius: 80), .centerUp)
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
    func testTrashQueueDeduplicationAndLiveDelete() {
        let manager = DeletionManager()
        let parent = "/tmp/dd_trash_parent"
        let child = "/tmp/dd_trash_parent/sub"
        manager.markForTrash(nodeId: 2, name: "sub", fullPath: child, sizeBytes: 100, flags: 0)
        XCTAssertEqual(manager.markedForTrashItems.count, 1)
        manager.markForTrash(nodeId: 1, name: "parent", fullPath: parent, sizeBytes: 500, flags: UInt16(DD_FLAG_DIR))
        XCTAssertEqual(manager.markedForTrashItems.count, 1)
        XCTAssertEqual(manager.markedForTrashItems.first?.id, 1)
        XCTAssertEqual(manager.totalMarkedBytes, 500)
    }
}

final class WorkspaceTabManagerTests: XCTestCase {
    @MainActor
    func testCloseTabTearsDownSessionAndReleasesIt() {
        let manager = WorkspaceTabManager()
        weak var weakTab: ScanTabSession?
        do {
            let tab = manager.openScanTab(engine: MockScannerEngine(itemCount: 4), displayName: "demo")
            weakTab = tab
            XCTAssertEqual(manager.tabs.count, 2)
            XCTAssertEqual(manager.selectedTabId, tab.id)
            manager.switchToHome()
            XCTAssertEqual(manager.selectedTabId, WorkspaceTabManager.homeTabId)
            XCTAssertEqual(manager.tabs.count, 2)
            manager.closeTab(id: tab.id)
        }
        XCTAssertEqual(manager.tabs.count, 1)
        XCTAssertNil(weakTab)
    }

    @MainActor
    func testHomeTabCannotBeClosed() {
        let manager = WorkspaceTabManager()
        manager.closeTab(id: WorkspaceTabManager.homeTabId)
        XCTAssertEqual(manager.tabs.count, 1)
        XCTAssertEqual(manager.selectedTabId, WorkspaceTabManager.homeTabId)
    }
}

final class PermissionGuardrailTests: XCTestCase {
    func testProtectedDescendantsSkipOnlyStrictChildren() {
        let home = "/Users/alex"
        let folders = PermissionManager.protectedDescendants(
            of: ["/"],
            home: home,
            existsCheck: { _ in true }
        )
        XCTAssertTrue(folders.contains(home + "/Downloads"))
        let explicit = PermissionManager.protectedDescendants(
            of: [home + "/Downloads"],
            home: home,
            existsCheck: { _ in true }
        )
        XCTAssertFalse(explicit.contains(home + "/Downloads"))
        XCTAssertTrue(explicit.isEmpty)
    }

    func testPendingScanTTL() {
        let fresh = PendingScan(targets: ["/"], displayName: "Macintosh HD", threadCount: 0, mountPath: "/", createdAt: Date())
        XCTAssertTrue(fresh.isFresh())
        let stale = PendingScan(targets: ["/"], displayName: "Macintosh HD", threadCount: 0, mountPath: "/", createdAt: Date().addingTimeInterval(-6 * 60))
        XCTAssertFalse(stale.isFresh())
    }
}

final class TreemapLayoutTests: XCTestCase {
    func testTenThousandChildrenStayInBoundsWithoutNaN() {
        let mock = MockScannerEngine(itemCount: 10_000)
        let t0 = CFAbsoluteTimeGetCurrent()
        let layout = TreemapLayout(engine: mock, rootId: 1, includeHidden: true, size: CGSize(width: 800, height: 600))
        let elapsedMs = (CFAbsoluteTimeGetCurrent() - t0) * 1000
        XCTAssertLessThan(elapsedMs, 30)
        for tile in layout.tiles {
            XCTAssertFalse(tile.rect.origin.x.isNaN)
            XCTAssertFalse(tile.rect.size.width.isNaN)
            XCTAssertGreaterThanOrEqual(tile.rect.minX, -0.5)
            XCTAssertGreaterThanOrEqual(tile.rect.minY, -0.5)
            XCTAssertLessThanOrEqual(tile.rect.maxX, 800.5)
            XCTAssertLessThanOrEqual(tile.rect.maxY, 600.5)
        }
        for i in 0..<layout.tiles.count {
            for j in (i + 1)..<layout.tiles.count {
                let a = layout.tiles[i]
                let b = layout.tiles[j]
                if a.depth == b.depth {
                    let overlap = a.rect.intersection(b.rect)
                    XCTAssertTrue(overlap.isNull || overlap.width < 0.6 || overlap.height < 0.6)
                }
            }
        }
    }

    func testZeroByteFolderProducesNoNaN() {
        let mock = MockScannerEngine(itemCount: 0)
        let layout = TreemapLayout(engine: mock, rootId: 999, includeHidden: true, size: CGSize(width: 400, height: 300))
        XCTAssertTrue(layout.tiles.isEmpty)
    }
}

final class VisualizationLayoutTests: XCTestCase {
    func testCirclePackingAndIcicleHandleZeroByteAndStayFinite() {
        let mock = MockScannerEngine(itemCount: 40)
        let circles = CirclePackingLayout(engine: mock, rootId: 1, includeHidden: true)
        XCTAssertFalse(circles.circles.isEmpty)
        for c in circles.circles {
            XCTAssertFalse(c.cx.isNaN || c.cy.isNaN || c.r.isNaN)
            XCTAssertGreaterThanOrEqual(c.r, 0)
        }
        let empty = CirclePackingLayout(engine: mock, rootId: 999, includeHidden: true)
        XCTAssertTrue(empty.circles.isEmpty)

        let icicle = IcicleLayout(engine: mock, rootId: 1, includeHidden: true, width: 640)
        XCTAssertFalse(icicle.levels[0].isEmpty)
        for level in icicle.levels {
            for cell in level {
                XCTAssertFalse(cell.x0.isNaN || cell.x1.isNaN)
                XCTAssertLessThanOrEqual(cell.x0, cell.x1)
            }
        }
        let emptyIcicle = IcicleLayout(engine: mock, rootId: 999, includeHidden: true, width: 640)
        XCTAssertTrue(emptyIcicle.levels.allSatisfy(\.isEmpty) || emptyIcicle.rootSizeBytes == 0)
    }
}

final class ScanFooterTests: XCTestCase {
    func testScanFooterUsesProgressCountNotPreviewBuckets() {
        let buckets = (0..<12).map {
            LivePreviewBucket(name: "bucket\($0)", depth: 1, parentIndex: 0, bytes: 10)
        }
        let preview = PreviewTreeEngine(buckets: buckets, rootName: "disk")
        XCTAssertEqual(preview.getNodeSummary(nodeId: 1)?.itemCount, 12)

        let text = ScanFooterCopy.scanning(files: 1_500_000, bytes: 4_096) { "\($0) B" }
        XCTAssertTrue(text.contains((1_500_000 as UInt64).formatted()))
        XCTAssertFalse(text.contains("12"))
    }

    func testScanFooterBrowsingSelection() {
        XCTAssertEqual(ScanFooterCopy.selected(name: nil, bytes: nil, formatBytes: { "\($0)" }), "—")
        let text = ScanFooterCopy.selected(name: "photo.jpg", bytes: 2048, formatBytes: { "\($0) B" })
        XCTAssertTrue(text.contains("photo.jpg"))
        XCTAssertTrue(text.contains("2048"))

        let engine = MockScannerEngine(itemCount: 8)
        let root = engine.getNodeSummary(nodeId: 1)
        XCTAssertNotNil(root)
        let current = ScanFooterCopy.folder(items: root!.itemCount, bytes: root!.allocatedBytes, formatBytes: { "\($0)" })
        XCTAssertTrue(current.contains("items"))
    }
}

final class PreviewHandoffTests: XCTestCase {
    func testPreviewHandoffReloadsWhenEngineChanges() {
        let preview = PreviewTreeEngine(
            buckets: [LivePreviewBucket(name: "Users", depth: 1, parentIndex: 0, bytes: 10)],
            rootName: "disk"
        )
        let finished = MockScannerEngine(itemCount: 4)
        let previewKids = preview.getChildren(parentId: 1, offset: 0, limit: 10, includeHidden: true).map(\.name)
        let finishedKids = finished.getChildren(parentId: 1, offset: 0, limit: 10, includeHidden: true).map(\.name)
        XCTAssertNotEqual(previewKids, finishedKids)

        let oldToken = 3
        let sameRoot: UInt32 = 1
        let stale = sameRoot == sameRoot && oldToken == oldToken
        XCTAssertTrue(stale, "the old predicate ignores an engine swap when root id and token stay put")

        XCTAssertTrue(BrowserReload.needed(
            oldRoot: sameRoot,
            newRoot: sameRoot,
            oldHidden: true,
            newHidden: true,
            oldToken: oldToken,
            newToken: oldToken,
            oldEngine: ObjectIdentifier(preview),
            newEngine: ObjectIdentifier(finished)
        ))
        XCTAssertFalse(BrowserReload.needed(
            oldRoot: sameRoot,
            newRoot: sameRoot,
            oldHidden: true,
            newHidden: true,
            oldToken: oldToken,
            newToken: oldToken,
            oldEngine: ObjectIdentifier(finished),
            newEngine: ObjectIdentifier(finished)
        ))
    }

    @MainActor
    func testPreviewHandoffBumpsGenerationWhenScanFinishes() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("dd_handoff_\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try Data(repeating: 7, count: 128).write(to: dir.appendingPathComponent("a.bin"))
        defer { try? FileManager.default.removeItem(at: dir) }

        let engine = try XCTUnwrap(RustScannerEngine(targetPaths: [dir.path], threadCount: 2))
        let session = ScanSession(engine: engine, targetDisplayName: "handoff")
        let tab = ScanTabSession(session: session)
        let deadline = Date().addingTimeInterval(5)
        while session.progress.state != .done && session.progress.state != .error && Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.02))
        }
        XCTAssertEqual(session.progress.state, .done)
        XCTAssertNil(session.previewEngine)
        let before = tab.versionToken
        tab.resolveRootIfNeeded()
        XCTAssertTrue(tab.hasResolvedRoot)
        XCTAssertGreaterThan(tab.versionToken, before)
        engine.close()
    }
}

final class RescanSessionTests: XCTestCase {
    @MainActor
    func testRescanIgnoresSecondRequestWhileRunning() async {
        let engine = MockScannerEngine(itemCount: 4)
        engine.rescanDelay = 0.25
        let tab = ScanTabSession(session: ScanSession(engine: engine, targetDisplayName: "rescan"))
        tab.rescan(nodeId: 1)
        XCTAssertTrue(tab.isRescanning)
        tab.rescan(nodeId: 1)
        let deadline = Date().addingTimeInterval(2)
        while tab.isRescanning && Date() < deadline {
            try? await Task.sleep(nanoseconds: 20_000_000)
        }
        XCTAssertFalse(tab.isRescanning)
        XCTAssertEqual(engine.rescanCalls, 1)
        XCTAssertGreaterThan(tab.versionToken, 0)
    }
}

final class HelperSecurityTests: XCTestCase {
    func testHelperIdentifiersAndStopperParity() {
        XCTAssertEqual(diamondDiskHelperMachServiceName, "com.diamonddisk.app.helper")
        XCTAssertEqual(diamondDiskAppBundleIdentifier, "com.diamonddisk.app")
        XCTAssertTrue(SafetyStopper.evaluate(fullPath: "/Library/Apple/System", flags: 0).isBlocked)
    }
}

final class HomeSelectionStateTests: XCTestCase {
    private let volumes = [
        HomeSelectionState.VolumeBrief(id: "/", name: "Macintosh HD", usedBytes: 976_000_000_000),
        HomeSelectionState.VolumeBrief(id: "/Volumes/T7", name: "T7 Shield", usedBytes: 420_000_000_000),
    ]

    func testEmptySelectionDisablesScanAndShowsPrompt() {
        XCTAssertFalse(HomeSelectionState.scanEnabled(selectedIDs: [], focusedID: nil))
        XCTAssertEqual(HomeSelectionState.title(hasTarget: false), "Select a Drive or Folder")
        let chosen = HomeSelectionState.chosenVolumes(volumes: volumes, selectedIDs: [], focusedID: nil)
        XCTAssertTrue(chosen.isEmpty)
        XCTAssertEqual(HomeSelectionState.targetLabel(chosen: chosen), "")
    }

    func testFocusedDriveEnablesScanWithoutCheckbox() {
        XCTAssertTrue(HomeSelectionState.scanEnabled(selectedIDs: [], focusedID: "/"))
        let chosen = HomeSelectionState.chosenVolumes(volumes: volumes, selectedIDs: [], focusedID: "/")
        XCTAssertEqual(chosen.map(\.name), ["Macintosh HD"])
        XCTAssertEqual(HomeSelectionState.title(hasTarget: true), "Ready to Scan")
        XCTAssertEqual(HomeSelectionState.targetLabel(chosen: chosen), "Macintosh HD")
        XCTAssertTrue(HomeSelectionState.usedSubtitle(chosen: chosen, formatBytes: { "\($0)" }).contains("976000000000"))
    }

    func testMultiSelectSummaryAndAdminIndependentOfFocus() {
        let chosen = HomeSelectionState.chosenVolumes(
            volumes: volumes,
            selectedIDs: ["/", "/Volumes/T7"],
            focusedID: "/"
        )
        XCTAssertEqual(chosen.count, 2)
        XCTAssertEqual(HomeSelectionState.targetLabel(chosen: chosen), "2 Drives Selected")
        XCTAssertTrue(HomeSelectionState.scanEnabled(selectedIDs: ["/", "/Volumes/T7"], focusedID: nil))
    }
}
