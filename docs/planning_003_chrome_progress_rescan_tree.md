# DiamondDisk — Window Chrome, Scan Footer, Background Rescan, and Stale Tree Plan

## Purpose

Fix the workspace chrome and the scan/browse bugs reported on a finished Macintosh HD scan: one tab bar, one View menu, View-menu access to every analysis toggle, a scan footer that shows real file counts, a Home scan action that is easy to hit, folder rescan that never freezes the window, and a file tree whose children stay the real children of the row being expanded.

## Context

Plan 2 left these behaviors in the current app:

* SwiftUI `WindowGroup` still allows native macOS window tabs. The window shows a system tab strip titled `DiamondDisk` above the app’s own `WorkspaceTabBar` (`Home`, scan tabs).
* `DiamondDiskApp` adds `CommandMenu("View")` for filename truncation. SwiftUI already installs a standard View menu, so the menu bar shows **View** twice.
* The analysis toolbar owns visualization, pane layout (`Split | Left | Right`), browser mode (`Tree | List | Icon`), and hidden files. Only filename truncation is in a menu.
* While a scan is running, the left footer (`VisualizationSummaryBar`) reads `PreviewTreeEngine`. That engine’s `itemCount` is the number of preview buckets, often a few dozen, and it stays near that until the scan ends. The real file count appears only after `previewEngine` is cleared.
* Home puts **Scan Selected** and **Scan as Administrator** as small buttons in the bottom bar.
* `ScanTabSession.rescan` starts the work off the main actor, but `scanner_rescan_node` holds the scan tree’s write lock for the entire disk walk. Every UI read (`getChildren`, `getNodeSummary`, path lookup) waits on that lock, so the window stops responding. A second Cmd+R can queue another full walk.
* Tree and List reload only when `rootNodeId`, hidden-file mode, or `dataToken` changes. `dataToken` is `versionToken + previewVersion`. When a scan finishes, `previewEngine` is set to nil and the browsers switch from preview node ids to real node ids, but `previewVersion` is not incremented and `resolveRootIfNeeded()` does not bump `versionToken`. If the displayed root id stays `1`, Tree and List keep the preview rows. Expanding a preview row such as `Users` then asks the real tree for that preview id, so the children are some other folder (the reported `launchd`, `pfctl`, `mount` names). Recreating the view, by switching Tree → List → Tree, calls `reloadRoot()` and the rows become correct. Icon view rebuilds from the engine on every body pass, so it does not keep the stale rows. Treemap, Circle Packing, and Icicle cache layouts by `dataToken` and can keep the preview layout for the same reason.

## Design Philosophy

* One window, one tab model. The app tab bar is the only tab bar. Native window tabbing stays off.
* One View menu. New commands go into the existing View menu. A second menu with the same title is a bug.
* Toolbar and View menu drive the same preferences, so either control updates the other.
* The UI thread never waits on a disk walk. A folder rescan runs in the background, keeps the previous tree on screen, shows progress, and ignores a second request until the first finishes.
* A footer status line is the right progress UI for rescan. A modal overlay would block browsing. The full-window scanning overlay stays only for the initial scan.
* Scan-time footer numbers come from the scanner’s progress counters. Preview-bucket counts are for drawing the growing map.
* After a scan, browsing numbers describe the folder in view and the current selection. The scan total stays visible as the second figure.
* The primary Home action is one prominent **Scan** button. Administrator mode is a checkbox on that action.

## Phase 1 — One tab bar, one View menu, Home scan action

**Phase Description**: Remove the duplicate system tab strip and the duplicate View menu, put every analysis toggle in the real View menu, and replace the small Home scan buttons with one prominent Scan button plus an Administrator checkbox.

**Phase Acceptance Criteria**:

* A launched window shows the traffic-light title area and the app tab bar (`Home` and scan tabs). No second `DiamondDisk` tab strip appears above it.
* The menu bar contains exactly one **View** menu.
* That View menu can change visualization, pane layout, browser mode, hidden files, and filename truncation, and the toolbar reflects the same choice.
* Home shows one prominent **Scan** button and a **Scan as Administrator** checkbox. The checkbox chooses whether Scan uses the privileged helper.

### Task 1.1: Turn off native window tabbing

* **What to Do**:
  * In `mac-app/Sources/DiamondDisk/App/DiamondDiskApp.swift`, disable automatic window tabbing for the app window: set `NSWindow.allowsAutomaticWindowTabbing = false` and set the window’s `tabbingMode` to `.disallowed` when the root view appears.
  * Keep `WorkspaceTabBar` as the only tab UI. Do not remove Cmd+T / Cmd+W / Cmd+1…9.
* **Acceptance Criteria**:
  * With Home and one scan tab open, the window has no system tab bar and no second close button above the app tabs.
  * Cmd+T still returns to Home. Cmd+W still closes the selected scan tab and leaves Home open.
* **Checks**:
  * `swift build --package-path mac-app`
  * Needs: a person confirms the running window shows a single tab bar. An agent can build and launch, and can only close this check if a screenshot is available.
* **Split**: One agent. Depends on nothing.

### Task 1.2: Merge analysis toggles into the single View menu

* **What to Do**:
  * Delete `CommandMenu("View")` in `DiamondDiskApp.swift`.
  * Add the commands with `CommandGroup(after: .sidebar)` so they land in the View menu SwiftUI already provides:
    * Visualization: Sunburst, Treemap, Circle Packing, Icicle
    * Pane layout: Split, Left, Right
    * Browser: Tree, List, Icon
    * Show Hidden Files, using the same preference and the existing Cmd+Shift+. shortcut
    * Filename Truncation, moved from the removed menu
  * Bind every item to the same `AppPreferences` values the toolbar pickers already use. Disable visualization and pane commands when no scan tab is selected. Disable browser-mode commands when the pane layout is Left, and disable visualization commands when the pane layout is Right, matching the toolbar.
* **Acceptance Criteria**:
  * `rg -n 'CommandMenu\\("View"\\)' mac-app/Sources` prints no matches.
  * Choosing Tree, List, or Icon from the View menu changes the right pane, and the toolbar segment matches.
  * The menu bar accessibility title list contains `View` once.
* **Checks**:
  * `rg -n 'CommandMenu\("View"\)' mac-app/Sources; test $? -eq 1`
  * `swift build --package-path mac-app`
  * Needs: a person opens the View menu and confirms one View menu and that each toggle changes the window.
* **Split**: One agent. Depends on nothing. Touches `DiamondDiskApp.swift` and reads `Preferences.swift`; coordinate with Task 1.1 if both edit `DiamondDiskApp.swift` — do Task 1.1 and Task 1.2 in one agent.

### Task 1.3: Prominent Scan button and Administrator checkbox

* **What to Do**:
  * In `mac-app/Sources/DiamondDisk/Views/HomeView.swift`, replace the two bottom buttons with:
    * a checkbox labeled **Scan as Administrator**
    * one prominent **Scan** button (`.borderedProminent`, larger control size) that scans the current selection
  * When the checkbox is on, Scan starts the administrator path already used by `triggerSelectedScan(isAdmin: true)`. When it is off, Scan uses the normal path.
  * Keep Return as the Scan shortcut. Keep double-click on a drive as an immediate normal scan. The checkbox applies to the Scan button.
  * Leave the volume checkbox / single-click focus / double-click behavior unchanged.
* **Acceptance Criteria**:
  * The bottom bar has one Scan button and one Administrator checkbox, and no separate **Scan Selected** or **Scan as Administrator** buttons.
  * With the checkbox off, Scan starts a normal scan tab. With it on, Scan starts the administrator authentication path.
  * Scan stays disabled when nothing is selected.
* **Checks**:
  * `rg -n 'Scan Selected|Button\("Scan as Administrator"\)' mac-app/Sources/DiamondDisk/Views/HomeView.swift; test $? -eq 1`
  * `swift build --package-path mac-app`
  * Needs: a person confirms the button is the obvious primary action on the Home screen.
* **Split**: One agent. Independent of Tasks 1.1 and 1.2.

## Phase 2 — Footer counts while scanning and while browsing

**Phase Description**: Stop the left footer from reporting preview-bucket counts during a scan, and make the browsing footer show the current folder and the selection.

**Phase Acceptance Criteria**:

* During a multi-million-file scan, the footer file count rises with the scan and is within the scanner’s progress count, not stuck near the number of top-level preview folders.
* When the scan finishes, the footer switches to browsing figures without requiring a view change.
* While browsing, the footer shows the current folder’s item count and size, the selected item when one is selected, and the scan total.

### Task 2.1: Scan footer uses progress counters

* **What to Do**:
  * Change `VisualizationSummaryBar` (or the call site in `AnalysisSplitView`) so that while `session.progress.state` is running or merging, the footer shows live scan totals from `session.progress`: files scanned and bytes scanned.
  * Do not read `PreviewTreeEngine.getNodeSummary` for those numbers. Preview `itemCount` is a bucket count.
  * Keep the Up button. During the initial scan, Up stays disabled.
  * When the scan completes, the same bar switches to the browsing layout in Task 2.2.
* **Acceptance Criteria**:
  * A unit test builds a `PreviewTreeEngine` with 12 buckets and asserts the scan-footer formatter uses a supplied progress snapshot (`filesScanned = 1_500_000`) rather than `12`.
  * On a scan of a folder with more than 1,000 files, the footer file count is above 1,000 before the scan finishes. The exact live value is read from the footer text.
* **Checks**:
  * `swift test --package-path mac-app --filter ScanFooter`
  * Needs: a person watches one large scan and confirms the footer count climbs past the low preview-bucket range before the scan ends.
* **Split**: One agent. Implement Task 2.1 and Task 2.2 together; they share the footer view.

### Task 2.2: Browsing footer shows current folder and selection

* **What to Do**:
  * After the scan is done, the footer shows:
    * **Current**: item count and size of the folder in view
    * **Selected**: name and size of `selectedNodeId`, or `—` when nothing is selected
    * **Total**: item count and size of the scan root
  * Pass `selectedNodeId` and the real scan engine into the bar. Selection changes must refresh the Selected figure.
  * Keep the bar height at 28 pt so the visualization does not jump.
* **Acceptance Criteria**:
  * With no selection, Selected reads `—`.
  * Selecting a file shows that file’s name and formatted size.
  * Navigating into a folder updates Current to that folder’s summary from the real engine.
* **Checks**:
  * `swift test --package-path mac-app --filter ScanFooter`
  * Needs: a person selects a file and a folder and confirms the footer text.
* **Split**: Same agent as Task 2.1.

## Phase 3 — Tree and list show the real children after a scan

**Phase Description**: Reload every browser and cached visualization when the displayed engine changes from the live preview to the finished scan tree, so expanding a folder shows that folder’s children.

**Phase Acceptance Criteria**:

* After a scan finishes, with no view switch, expanding `Users` shows the children of `/Users` from the finished tree.
* Each expanded tree row’s child names and sizes match `engine.getChildren` for that row’s node id.
* Tree, List, Treemap, Circle Packing, and Icicle all refresh at the moment the preview engine is cleared.

### Task 3.1: Bump a display generation when the preview tree is replaced

* **What to Do**:
  * In `ScanSession.tick()`, when the scan leaves the running/merging states and `previewEngine` is cleared, increment `previewVersion`.
  * In `ScanTabSession.resolveRootIfNeeded()`, increment `versionToken` after the scan root is resolved.
  * In `FileTreeOutlineView` and `FileListTableView`, also reload when the engine identity changes. Compare with `ObjectIdentifier` of the engine object. A root id of `1` can refer to the preview root and later to a real node, so root id alone is not enough.
  * Include the same engine identity in the Treemap, Circle Packing, and Icicle layout cache keys.
  * Add a regression test: create a preview engine and a finished mock or real engine whose node id `1` has different children; simulate the handoff with an unchanged root id and an unchanged token except the new generation; assert the reload predicate becomes true.
* **Acceptance Criteria**:
  * The regression test fails on the old reload predicate (root id and token only) and passes after the generation bump.
  * After scan completion, Tree child names for the first expandable top-level folder equal that folder’s `getChildren` names, without switching to List.
* **Checks**:
  * `swift test --package-path mac-app --filter PreviewHandoff`
  * Needs: a person scans Macintosh HD, stays in Tree view, expands `Users`, and confirms the children are user folders rather than command names such as `launchd` or `mount`.
* **Split**: One agent. Files: `ScannerEngine.swift` (`ScanSession`), `WorkspaceTabManager.swift`, `FileTreeOutlineView.swift`, `FileListTableView.swift`, `TreemapCanvasView.swift`, `CirclePackingCanvasView.swift`, `IcicleCanvasView.swift`, and the test file.

## Phase 4 — Folder rescan stays in the background

**Phase Description**: Make folder rescan release the UI, show progress, and refuse a second start until the first rescan finishes. The disk walk must not hold the tree lock that the window needs in order to draw.

**Phase Acceptance Criteria**:

* Cmd+R or the rescan button on a large folder leaves the window responsive: scrolling, selection, and tab switching still work.
* The rescan control shows an in-progress state and ignores further clicks and Cmd+R until that rescan finishes.
* A footer line shows the folder being rescanned and the files counted so far.
* When the rescan finishes, the tree, list, and visualization show the new sizes. A failed or cancelled rescan leaves the previous tree in place.
* The main thread never blocks on the rescan lock for the duration of the disk walk. A UI read during rescan returns in under 50 ms.

### Task 4.1: Rescan without holding the tree lock across the disk walk

* **What to Do**:
  * Change `scanner_rescan_node` in `scanner-core/src/ffi.rs` and `ScanTree::rescan_node` in `scanner-core/src/tree.rs`:
    * Copy the folder path under the lock, then drop the lock.
    * Run `pool::run_scan` with no tree lock held.
    * Take the lock again only to mark the old children deleted and attach the new subtree.
  * Give the in-flight rescan its own progress counters. Add `scanner_poll_rescan_progress` so Swift can read files and bytes without taking the tree write lock.
  * Add a cancel flag for the in-flight rescan. Starting a second rescan while one is running returns false and does not start another walk.
  * Keep node-id stability for the rescanned folder itself, as the current rescan does.
  * Add a Rust test that starts a rescan of a directory with enough files to take measurable time, and from another thread calls `get_children_page` (or the FFI child read) and asserts it returns in under 50 ms while the rescan is still running.
* **Acceptance Criteria**:
  * The concurrency test passes: a child read during rescan completes in under 50 ms.
  * After rescan, the folder’s child names match the directory on disk, and the folder keeps its original node id.
  * A second `scanner_rescan_node` call during the first returns false.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml rescan_does_not_block_readers -- --nocapture`
  * `cargo test --manifest-path scanner-core/Cargo.toml children_sorted_descending_and_rescan_keeps_ids -- --nocapture`
* **Split**: One agent. Rust only: `tree.rs`, `ffi.rs`, `progress.rs` if the rescan counters live there, and the C header/shim if a new FFI function is added (`mac-app/Sources/CScannerCore/scanner_core.h`, `shim.c`). The header update belongs to this task so Swift can compile against it.

### Task 4.2: Rescan progress in the button and footer

* **What to Do**:
  * In `ScanTabSession`, track `isRescanning`, the folder path, and the latest rescan file/byte counts. Poll the rescan progress about 5 times a second while it runs. Ignore `rescan(nodeId:)` while `isRescanning` is true.
  * In the analysis toolbar, replace the rescan icon with a small progress indicator while a rescan is running, and disable the button.
  * Add a one-line footer under the analysis content, above the Trash Queue: `Rescanning <folder>… <files> files · <bytes>`. Hide the line when no rescan is running.
  * On completion, bump `versionToken` on the main actor so Tree, List, Icon, and the visualizations reload. On failure, leave the previous data and show the existing alert style with a short error.
  * Apply the same guard to context-menu **Rescan Folder** and visualization rescan actions, since they call the same `tab.rescan`.
* **Acceptance Criteria**:
  * While a rescan is running, the toolbar button is disabled and the footer line is visible with a file count that can increase.
  * A second Cmd+R during that rescan does not start another rescan. The footer stays a single line.
  * After completion, the footer line disappears and the rescanned folder shows updated sizes.
* **Checks**:
  * `swift build --package-path mac-app`
  * `swift test --package-path mac-app --filter Rescan`
  * Needs: a person rescans a large folder such as the home directory and confirms the window still scrolls and the footer count moves.
* **Split**: One agent. Depends on Task 4.1. Files: `ScannerEngine.swift`, `WorkspaceTabManager.swift`, `AnalysisSplitView.swift`.

## Status

* Task 1.1: done. `swift build --package-path mac-app` passed. Window tab strip was not screenshotted.
* Task 1.2: done. `CommandMenu("View")` is gone and the Swift build passed. The View menu was not opened on screen.
* Task 1.3: done. Home no longer has the two old scan buttons. The Home screen was not screenshotted.
* Task 2.1 and 2.2: done. `swift test --package-path mac-app --filter ScanFooter` passed. A live large scan was not watched.
* Task 3.1: done. `swift test --package-path mac-app --filter PreviewHandoff` passed. Expanding `Users` after a real disk scan was not checked on screen.
* Task 4.1: done. Both named `cargo test` rescan checks passed, including a child read under 50 ms during rescan.
* Task 4.2: done. `swift build` and `swift test --package-path mac-app --filter Rescan` passed. A live large-folder rescan was not watched.

## Out of scope

* Changing Full Disk Access, Administrator scan coverage, or the protected-folder count.
* Replacing the initial-scan overlay.
* A new progress window or a cancelable modal sheet for folder rescan.
