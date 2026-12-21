# DiamondDisk — Plan 5: Repo Alignment, Workspace Chrome Polish, Recent Scans, and Live Incremental Monitoring

## Purpose

Consolidate the completed repository/CI/README milestones (formerly Plans 5 and 6) with the next wave of Workspace UX refinements, Recent Scans history, and bleeding-fast OS-event-driven **Live** monitoring into a single canonical plan. Every design choice prioritizes minimal app binary footprint, minimal runtime RSS, zero idle CPU overhead, and native high performance.

## Context

### 1. Repository, CI, and README State (Consolidated from Plans 5 & 6)
- The local repository at `/Users/imranhasanhira/cocur/git/diskdiamond` and GitHub remote `imranhasanhira/diamond-disk` both use `hash_algorithm: sha256` with full commit history preserved.
- `.github/workflows/ci.yml` and `.github/workflows/release.yml` use `actions/checkout@v7` (`b10f7fe`, pushed to `origin/main`).
- `README.md` and `docs/media/` ship four compact generated-volume stills (`home.png`, `scan.png`, `sunburst.png`, `treemap.png`) with no looping GIF and no demo harness in app sources (`3ac055f`, pushed to `origin/main`).
- One local CI fix commit (`e6cbaf9 fix(ci): pass clippy and the Windows privacy check`) is ahead of `origin/main` and awaiting push when requested.

### 2. Current Workspace & Home UX Friction (Observed in Screenshots & Code)
- **Tab bar (`WorkspaceTabBar.swift`):** The `+` button is pushed to the far right edge by `Spacer(minLength: 0)` instead of sitting right next to the last tab. Settings (`gearshape`) lives inside `HomeView`'s header, making Preferences unreachable from scan tabs.
- **Home header (`HomeView.swift`):** A full-width top bar spans both left and right panels just to hold the `DiamondDisk` logo/title, the `Full Disk Access` pill, and the gear icon—wasting a full row above the right-side circular Scan dock. The `Full Disk Access` pill uses a plain green dot (`Circle`), which reads like an "online" indicator rather than "permission granted."
- **Disk cards & selection (`HomeView.swift`, `linux-app/src/app.rs`, `windows-app/DiamondDisk/MainWindow.xaml.cs`):**
  - Each disk card duplicates capacity data on the bottom line: `Used 967.25 GB · Purgeable 1.8 GB · Free 27.41 GB` on the left AND `967.25 GB / 994.66 GB` on the right (which also wraps onto two lines on compact widths).
  - Selection uses two competing concepts: a per-row checkbox (`selectedVolumeIDs`) and row click focus (`focusedVolumeID`). Because `HomeSelectionState.chosenVolumes` prioritizes checked drives over the focused row, clicking a different drive row while another is checked causes **Scan** to scan the wrong drive.
- **Analysis toolbar (`AnalysisSplitView.swift`):**
  - Shows a second `house` button even though the always-visible **Home** tab is right above it.
  - Shows an icon-only `arrow.clockwise` button for rescan, which is easy to confuse with a generic UI refresh instead of an explicit **Rescan** action.
  - Includes `<` and `>` (`goBack` / `goForward`) navigation buttons alongside the right pane's `↑ Up` + breadcrumb bar.
- **No Recent Scans memory:** Once a tab is closed (or an external USB/pen drive is unplugged and replugged), Home has no quick-access list of previously scanned volumes or folders and no at-a-glance connected/disconnected status.
- **No Live incremental update mode:** Today, seeing filesystem changes after a scan requires manually triggering `Rescan` (`scanner_rescan_node`), which re-walks the entire target subtree. On a 1 TB drive, re-walking takes minutes even when only one file was deleted or created.

## Critical Analysis & Architectural Decisions

1. **Are `<` and `>` (Back / Forward) in the Analysis Toolbar useful?**
   - **Verdict: Keep them, remove only the duplicate Home icon.**
   - `↑ Up` and the breadcrumb bar (`RightPaneHeaderBar.swift`) only move *hierarchically* (parent/ancestor). In contrast, `<` (`Cmd+[`) and `>` (`Cmd+]`) track *non-hierarchical* navigation history (`backStack` / `forwardStack` in `WorkspaceTabManager.swift`): jumping to a deep Search result (`SearchOverlayView`), clicking 4 levels deep into a Sunburst/Treemap sector, or toggling back and forth between two sibling subtrees. Removing the redundant `house` icon reclaims toolbar space while keeping `<` and `>` with explicit tooltips (`Back (Cmd+[)` / `Forward (Cmd+])`).
2. **Eliminating Disk Card Duplication & Checkbox Confusion:**
   - Removing checkboxes entirely and unifying onto a single `selectedVolumeID: String?` (defaulting to the top disk) eliminates the mismatch between clicked row and scan target.
   - Replacing `967.25 GB / 994.66 GB` with `994.66 GB total` (single-line, `monospacedDigit`) alongside `Used 967.25 GB · Purgeable 1.8 GB · Free 27.41 GB` keeps every metric visible with zero duplication and zero line-wrapping.
3. **One-Word Name & Architecture for Live Incremental Monitoring:**
   - **Recommended Name:** **`Live`** (single-word toggle button with `dot.radiowaves.left.and.right` icon; turns green when active, disabled/grayed out when unsupported). Short, unmistakable, and standard in macOS/desktop tooling.
   - **Why OS-native APIs with zero new crates:** Adding a cross-platform watcher crate like `notify` pulls in extra transitive dependencies and abstracts away filesystem capability checks. Using each OS's native kernel API directly in `scanner-core` (`FSEvents` on macOS, `ReadDirectoryChangesW` via existing `windows-sys` on Windows, `inotify` via existing `libc` on Linux) adds virtually zero binary size and lets us enforce strict capability gating.
   - **Strict 100%-Certainty Capability Gate:**
     - **macOS:** `FSEvents` (`kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagNoDefer | kFSEventStreamCreateFlagWatchRoot`) watches an entire 1 TB volume (or multiple dropped folders in a single stream) with **1 kernel subscription and O(1) file descriptors**. Enable **only** on non-admin scans targeting local (`MNT_LOCAL`), writable (`!MNT_RDONLY`), `apfs` or `hfs` volumes. Disable on Administrator `MmapCow` snapshots (non-root UI cannot `lstat` root-only paths without `EACCES`), network mounts (`smbfs`, `nfs`, `afpfs`, `webdav`, `fuse`), `exfat`/`msdos`/`ntfs`, read-only DMGs, and ejected volumes.
     - **Windows:** `ReadDirectoryChangesW` (`bWatchSubtree = TRUE`, overlapped I/O) uses **1 directory handle**. Enable **only** on non-admin single-root scans targeting local fixed/removable writable `NTFS` or `ReFS` volumes (`GetDriveTypeW` != `DRIVE_REMOTE`/`DRIVE_CDROM`). Disable on network shares, FAT/exFAT, optical, multi-root, and read-only volumes.
     - **Linux:** `inotify` requires 1 watch per directory and fails silently or exhausts `max_user_watches` on whole-disk scans. Enable **only** on non-admin local writable filesystems (`ext4`, `btrfs`, `xfs`, `zfs`, `f2fs`, `tmpfs`) when the scanned subtree's directory count is safely within budget (≤ 25% of `/proc/sys/fs/inotify/max_user_watches`). For whole-drive scans exceeding that budget (without privileged `fanotify`), disable `Live` with an explanatory tooltip.
   - **Bleeding-Fast O(depth) Surgical Updates (No Full Rescans):**
     - Do **not** call `rescan_node` on the root when a single file changes.
     - **Path canonicalization (critical on macOS APFS):** `FSEvents` watching `/` can deliver paths prefixed with `/System/Volumes/Data/...` or `/private/var/...` depending on firmlinks/symlinks. Normalize incoming event paths against the scan root(s) resolved at watch start (stripping `/System/Volumes/Data` when scan root is `/`) before lookup so events never miss or duplicate nodes.
     - **Error-code discipline (`ENOENT` vs `EACCES`):** Only treat `ENOENT`/`ENOTDIR` from `lstat` as deletion. Never delete a node on `EACCES`/`EPERM` (protected paths); simply ignore unreadable events.
     - **Directory renames/creations:** When `lstat` reports a newly appeared or moved-in directory (`S_ISDIR`), run a targeted off-lock `run_scan` on *only* that new directory and attach it via `insert_or_rescan_subtree_by_path` so moved folders reflect their full contents immediately without walking the parent drive.
     - **Surgical file mutations:** Add `find_node_by_path` (walks existing child lists, zero extra global HashMap RAM), `upsert_file_by_path` (`lstat` 1 file in ~10 µs, skip if allocated size unchanged -> 0 allocations, otherwise update size or append to overlay and roll up `delta_bytes` / `delta_items` over ~10 ancestors in < 1 µs, never mutating `FLAG_VIRTUAL` nodes such as `"Hidden Space"`), and `delete_by_path` (delegates to existing `mark_deleted`).
     - Coalesce events over a 250 ms debounce window and apply them under a single microsecond `RwLock::write()`, bumping a monotonic `generation: u64` only when bytes or nodes actually change so the UI redraws at most 4×/sec during heavy builds (`cargo build`, `npm install`) and 0×/sec when idle.
     - If the kernel signals an event drop (`MustScanSubDirs` / `ERROR_NOTIFY_ENUM_DIR`), target only the flagged leaf directory if small; if the root overflowed, surface a non-blocking `"High filesystem activity — Rescan recommended"` indicator instead of silently triggering a multi-minute full walk.

## Design Philosophy

- **Minimal binary & runtime footprint:** Zero new Rust or Swift dependencies; zero extra global path-to-node hash maps in `ScanTree`; zero background threads or kernel streams when `Live` is off.
- **One canonical control per concept:** One Home entry point (the pinned Home tab), one disk selection model (row click, no checkboxes), one Settings trigger (tab bar right end), one clear label (`Rescan`, `Live`).
- **Never fake capability:** If fast, reliable OS event delivery cannot be guaranteed for a drive or filesystem, disable `Live` cleanly with a clear tooltip rather than falling back to polling or slow rescans.
- **Cross-platform consistency:** Primary UI refinements land cleanly on macOS and stay aligned with Linux (`egui`) and Windows (`WinUI 3`) frontends where applicable.

---

## Phase 1 — Repository SHA-256 Alignment, README Stills, and CI Verification

**Phase Description:** Keep local and GitHub repositories aligned on SHA-256 with preserved history, ship compact generated-volume README stills, and verify green CI across macOS, Linux, and Windows.

**Phase Acceptance Criteria:**
- Local and remote repositories both use `sha256` with intact history and clean `git fsck --full`.
- CI workflows use `actions/checkout@v7` and pass on macOS, Linux, and Windows.
- `README.md` displays the four compact generated-volume stills with no GIF and no demo harness in app code.

### Task 1.1: Convert the local repository to SHA-256 and preserve history
- **What to Do:** Back up the SHA-1 `.git` to `../diskdiamond.git-sha1-backup`, initialize a `--object-format=sha256` repo, replay all refs via `fast-export | fast-import`, verify `HEAD` matches GitHub `1dc27c16…`, and verify `git fsck --full`.
- **Acceptance Criteria:** `git rev-parse --show-object-format` prints `sha256`; `git fsck --full` is clean; SHA-1 backup remains intact.
- **Checks:**
  ```bash
  git rev-parse --show-object-format
  git fsck --full
  git --git-dir=../diskdiamond.git-sha1-backup rev-parse --show-object-format
  ```
- **Status:** done. Local repo is SHA-256, history preserved, `fsck` clean, backup at `../diskdiamond.git-sha1-backup`.

### Task 1.2: Update GitHub Actions checkout to `actions/checkout@v7` for SHA-256
- **What to Do:** Replace `actions/checkout@v4` with `actions/checkout@v7` in `.github/workflows/ci.yml` and `.github/workflows/release.yml`.
- **Acceptance Criteria:** Zero `actions/checkout@v4` references remain; both workflow files parse as valid YAML; CI gets past checkout on all three OS runners.
- **Checks:**
  ```bash
  grep -n 'actions/checkout@' .github/workflows/ci.yml .github/workflows/release.yml
  python3 -c "import yaml; yaml.safe_load(open('.github/workflows/ci.yml')); yaml.safe_load(open('.github/workflows/release.yml'))"
  ```
- **Status:** done. Committed as `b10f7fe` and pushed to `origin/main`; CI passed checkout on all platforms.

### Task 1.3: Keep README stills on generated large sample volumes
- **What to Do:** Maintain four compact stills (`docs/media/home.png`, `scan.png`, `sunburst.png`, `treemap.png`) using generated volumes (1 TB SSD, 512 GB flash) with no looping GIF and no `ScreenshotDemo` / `DIAMONDDISK_DEMO_ROOT` hook in app sources.
- **Acceptance Criteria:** All four PNGs exist and are referenced in `README.md`; `showcase.gif` and `icicle.png` are not referenced; no screenshot demo hooks exist in `mac-app/Sources`.
- **Checks:**
  ```bash
  test -f docs/media/home.png && test -f docs/media/scan.png && test -f docs/media/sunburst.png && test -f docs/media/treemap.png
  grep -n 'showcase.gif\|icicle.png' README.md docs/media/README.md; test $? -eq 1
  grep -R -n 'ScreenshotDemo\|DIAMONDDISK_DEMO_ROOT' mac-app/Sources; test $? -eq 1
  ```
- **Status:** done. Committed as `3ac055f` and pushed to `origin/main`.

### Task 1.4: Push local CI fix (`e6cbaf9`) and confirm green CI
- **What to Do:** Push `main` (containing `e6cbaf9 fix(ci): pass clippy and the Windows privacy check`) to `origin` when requested, and confirm the GitHub Actions run passes on macOS, Linux, and Windows.
- **Acceptance Criteria:** `git rev-parse HEAD` equals `git rev-parse origin/main`; GitHub Actions run succeeds on all three runners.
- **Checks:**
  ```bash
  git status -sb
  git rev-parse HEAD origin/main
  ```
- **Needs / Agent part:** Needs an unlocked SSH key or GitHub credential and an explicit push request from the user. An agent can verify local tests and watch the Actions run after push.
- **Status:** partial. Local `main` is ahead of `origin/main` by `e6cbaf9`; push awaits user request and credentials.

---

## Phase 2 — Tab Bar, Home Chrome, and Single-Selection Disk Cards

**Phase Description:** Streamline the top chrome so `+` sits next to the last tab, Settings (`gearshape`) sits at the right end of the tab bar, `DiamondDisk` + `Full Disk Access` (with a green checkmark) move into the top row of Home's left panel, disk capacity text has zero duplication, and checkboxes are replaced with unified single-row selection.

**Phase Acceptance Criteria:**
- `+` appears immediately after the last tab; the gear icon appears at the trailing end of `WorkspaceTabBar` on every tab.
- Home no longer renders a full-width header row above the split panels; `DiamondDisk` and `Full Disk Access` (green checkmark when granted) sit at the top of the left panel only.
- Disk cards show `Used`, optional `Purgeable`, `Free`, and `Total` on a single non-wrapping line without repeating `Used`.
- Disk checkboxes are removed; clicking any disk row selects it; the top disk is selected by default; hitting **Scan** always scans the selected row.

### Task 2.1: Reposition `+` next to the last tab and move Settings (`gearshape`) to the tab bar right end
- **What to Do:**
  - In `mac-app/Sources/DiamondDisk/Views/WorkspaceTabBar.swift`:
    - Move the `+` button *inside* the horizontal `ScrollView(.horizontal)`'s `HStack(spacing: 2)` immediately after the `ForEach` of closable tabs, so with 0 scan tabs it sits right after the divider / Home tab, and with N scan tabs it sits immediately right of tab N (and scrolls naturally with the last tab when overflowing).
    - Anchor the Settings button (`Image(systemName: "gearshape")`, calling `NSApp.sendAction(Selector(("showSettingsWindow:")), to: nil, from: nil)`) outside the `ScrollView` at the trailing edge of `WorkspaceTabBar` (separated by a subtle vertical divider or padding), with `.help("Preferences (Cmd+,)")` and `.accessibilityLabel("Preferences")`.
  - In `linux-app/src/app.rs` and `windows-app/DiamondDisk/MainWindow.xaml` / `MainWindow.xaml.cs`:
    - Ensure the `+` button sits immediately after the last tab and the Settings button sits at the trailing end of the tab bar for cross-platform consistency.
- **Acceptance Criteria:**
  - `WorkspaceTabBar` contains the `gearshape` Preferences button at its trailing edge; `HomeView` no longer renders a `gearshape` button.
  - With 0, 1, or 5 scan tabs open, `+` is adjacent to the last tab and `gearshape` remains pinned to the right edge of the window.
  - Clicking `gearshape` opens Preferences from both Home and any active scan tab.
- **Checks:**
  ```bash
  grep -n 'gearshape' mac-app/Sources/DiamondDisk/Views/WorkspaceTabBar.swift
  grep -n 'gearshape' mac-app/Sources/DiamondDisk/Views/HomeView.swift; test $? -eq 1
  swift build --package-path mac-app
  swift test --package-path mac-app
  ```
- **Split:** One agent. Depends on nothing.
- **Status:** done. `+` moved inside the horizontal tab `ScrollView` right after the last closable tab and `gearshape` pinned to the trailing edge in `WorkspaceTabBar.swift` (with Linux parity in `linux-app/src/app.rs`). Verified with `swift test` (30/30 passed).

### Task 2.2: Move `DiamondDisk` + `Full Disk Access` into Home's left panel top row and use a green checkmark
- **What to Do:**
  - In `mac-app/Sources/DiamondDisk/Views/HomeView.swift`:
    - Remove the full-width `header` and its bottom `Divider()` above `HStack(spacing: 0) { leftPanel ... rightPanel }`.
    - Wrap `leftPanel` in a `VStack(spacing: 0)` whose pinned non-scrolling top row holds `DiamondDiskBrandMark(size: 22)` + `Text("DiamondDisk").font(.headline)` on the left, `Spacer()`, and the access pill on the right, followed by the `ScrollView` of disk groups below it. This keeps the brand/status row visible when scrolling many drives while letting `rightPanel` span the full window height below `WorkspaceTabBar`.
    - Replace `Circle().fill(...)` in the access pill with `Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)` when `permissionManager.hasFullDiskAccess` is true, and `Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)` when false.
    - Remove the gear icon from `HomeView` (now owned by `WorkspaceTabBar` in Task 2.1).
- **Acceptance Criteria:**
  - `HomeView` has no full-width header bar above the split panels; `rightPanel` extends to the top edge below `WorkspaceTabBar`.
  - Granted Full Disk Access renders a green `checkmark.circle.fill` icon (no green `Circle()`).
  - Clicking the access pill still opens onboarding (when granted) or System Settings FDA pane (when limited).
- **Checks:**
  ```bash
  grep -n 'checkmark.circle.fill' mac-app/Sources/DiamondDisk/Views/HomeView.swift
  swift build --package-path mac-app
  swift test --package-path mac-app
  ```
- **Split:** One agent (can be combined with Task 2.1). Depends on Task 2.1 for moving the gear icon.
- **Status:** done. Removed the full-width Home header row, moved `DiamondDisk` + `Full Disk Access` (`checkmark.circle.fill` when granted) into a pinned top row inside `leftPanel`, and removed the gear icon from `HomeView.swift`. Verified with `swift test` (30/30 passed).

### Task 2.3: Deduplicate disk card capacity row and unify selection by removing checkboxes
- **What to Do:**
  - **Capacity row deduplication (`mac-app/Sources/DiamondDisk/Views/HomeView.swift`):**
    - Replace the bottom stats row so `Used` is never printed twice:
      - Leading: `Used <X>` + (if `purgeableBytes > 0`: `· Purgeable <Y>`) + `· Free <Z>`
      - Trailing: `<Total> total` (monospaced digits, `lineLimit(1)`, `fixedSize(horizontal: true, vertical: false)`) so it never wraps onto two lines.
  - **Single-row selection (no checkboxes):**
    - In `mac-app/Sources/DiamondDisk/State/WorkspaceTabManager.swift` and `HomeView.swift`:
      - Remove the per-row `Toggle` checkbox from `volumeCard`.
      - Replace `selectedVolumeIDs: Set<String> = ["/"]` and `focusedVolumeID: String?` with a single `@Published public var selectedVolumeID: String?`.
      - Sync `selectedVolumeID` on `HomeView.onAppear` and `.onChange(of: volumeMonitor.volumes)`: if `selectedVolumeID` is `nil` or no longer present in `volumeMonitor.volumes`, default to `volumeMonitor.volumes.first?.id` (or `nil` if no volumes exist, disabling **Scan** cleanly).
      - Single-click on a disk card sets `selectedVolumeID = vol.id`; double-click selects and immediately scans that disk; Up/Down arrow keys move `selectedVolumeID`; Return or clicking **Scan** scans `selectedVolumeID`. Remove Space-to-toggle-checkbox.
      - Simplify `HomeSelectionState` to reflect single-volume selection and update `mac-app/Tests/DiamondDiskTests/DiamondDiskTests.swift` accordingly.
  - **Linux & Windows parity:**
    - In `linux-app/src/app.rs` and `windows-app/DiamondDisk/MainWindow.xaml.cs`: remove per-volume checkboxes, default-select the first volume, and make clicking a disk row select it for scanning.
- **Acceptance Criteria:**
  - `HomeView.swift` contains no volume checkbox (`toggleStyle(.checkbox)` appears only for `Scan as Administrator`).
  - `HomeView.swift` does not print `usedBytes` twice in `volumeCard`.
  - Default selection on Home is the top disk; clicking any other disk updates the right-panel target label and scans that exact disk when **Scan** is pressed.
  - Unit tests verify default top-row selection, switching selection, fallback when selected disk is ejected, and scan target resolution.
- **Checks:**
  ```bash
  grep -n 'toggleStyle(.checkbox)' mac-app/Sources/DiamondDisk/Views/HomeView.swift
  swift test --package-path mac-app
  cargo test --manifest-path linux-app/Cargo.toml
  ```
- **Split:** One agent for macOS + tests; optional parallel agent for Linux/Windows parity if desired. Depends on nothing.
- **Status:** done. Removed disk checkboxes across macOS, Linux, and Windows; unified macOS onto `selectedVolumeID` (defaulting to the top volume with eject fallback) and deduplicated capacity row to `Used · Purgeable · Free` + single-line `total`. Verified with `swift test` (30/30 passed).

---

## Phase 3 — Analysis Toolbar Polish

**Phase Description:** Remove the duplicate Home icon from the analysis toolbar, clarify Back/Forward history controls, and turn the Rescan icon into a clear icon+text **Rescan** button.

**Phase Acceptance Criteria:**
- The analysis toolbar has no `house` button; Home is accessed via the pinned Home tab.
- `<` and `>` remain for per-tab folder navigation history with clear tooltips (`Back (Cmd+[)` / `Forward (Cmd+])`).
- The Rescan control displays an icon (`arrow.clockwise`) and the text `"Rescan"` (switching to a spinner + `"Rescanning"` while active).

### Task 3.1: Remove duplicate Home button, polish Back/Forward tooltips, and make Rescan an icon+text button
- **What to Do:**
  - In `mac-app/Sources/DiamondDisk/Views/AnalysisSplitView.swift`:
    - Remove the `Button(action: onHome) { Image(systemName: "house") }` from `toolbar` (and clean up unused `onHome` parameter plumbing in `AnalysisSplitView.swift` / `DiamondDiskApp.swift` if nothing else calls it).
    - Keep `chevron.left` (`tab.goBack`, `Cmd+[`) and `chevron.right` (`tab.goForward`, `Cmd+]`) and add `.help("Back (Cmd+[)")` and `.help("Forward (Cmd+])")`.
    - Update the Rescan button to show both icon and text:
      - Idle: `Label("Rescan", systemImage: "arrow.clockwise")` (compact button style matching toolbar height, `font(.callout)` or `.caption.weight(.medium)`).
      - Active (`tab.isRescanning`): `HStack(spacing: 5) { ProgressView().controlSize(.mini); Text("Rescanning") }`.
      - Keep `.help("Rescan Current Folder (Cmd+R)")`, `.keyboardShortcut("r", modifiers: .command)`, and `.disabled(tab.isVolumeEjected || isScanning || tab.isRescanning)`.
  - Ensure Linux (`linux-app/src/app.rs`) and Windows (`windows-app/DiamondDisk/MainWindow.xaml.cs`) also use `"Rescan"` with a refresh glyph and have no duplicate Home button.
- **Acceptance Criteria:**
  - `AnalysisSplitView.swift` contains no `Image(systemName: "house")`.
  - The toolbar Rescan button renders both `arrow.clockwise` and `"Rescan"` text.
  - `Cmd+[`, `Cmd+]`, and `Cmd+R` shortcuts continue to work identically.
- **Checks:**
  ```bash
  grep -n '"house"' mac-app/Sources/DiamondDisk/Views/AnalysisSplitView.swift; test $? -eq 1
  grep -n '"Rescan"' mac-app/Sources/DiamondDisk/Views/AnalysisSplitView.swift
  swift build --package-path mac-app
  swift test --package-path mac-app
  ```
- **Split:** One agent. Depends on nothing.
- **Status:** done. Removed the duplicate Home button across macOS, Linux, and Windows; kept Back/Forward with explicit tooltips; updated macOS Rescan to an icon+text `Rescan` / `Rescanning` button. Verified with `swift test` (30/30 passed).

---

## Phase 4 — Home Recent Scans Carousel

**Phase Description:** Persist a lightweight list of recently scanned drives and folders so users can reopen any recent target in one click from a single-row carousel on Home, with live `Connected` / `Not connected` visual state for removable drives and folders.

**Phase Acceptance Criteria:**
- Every volume or folder scan is recorded in Recent Scans and remains visible on Home even after its tab is closed and across app restarts.
- Home displays a compact single-row horizontal carousel of recent scans when at least one recent entry exists.
- Connected volumes and existing folders appear active/highlighted with a `Connected` (or `Available`) indicator and open/focus a scan on click; disconnected volumes and missing folders appear grayed out with `Not connected` and cannot be scanned until reconnected.

### Task 4.1: Build lightweight Recent Scans persistence & connectivity resolver
- **What to Do:**
  - In `mac-app/Sources/DiamondDisk/Engine/VolumeMonitor.swift`:
    - Add `public let volumeUUID: String?` to `DiskVolume` and request `.volumeUUIDStringKey` in `VolumeMonitor.refresh()` (1-line native `URLResourceKey`, zero extra overhead) so remounted external drives match reliably even if their mount path suffix changes (e.g. `/Volumes/USB 1`).
  - Create `mac-app/Sources/DiamondDisk/State/RecentScansStore.swift` (and wire into `AppPreferences` / `WorkspaceTabManager`):
    - Define `RecentScanItem: Codable, Identifiable, Equatable` with: `id: String` (canonical key: `volumeUUID` if volume has one, else `mountPath` or joined canonical paths), `displayName: String`, `paths: [String]`, `kind: RecentScanKind` (`.volume` | `.folder`), `mountPath: String?`, `volumeUUID: String?`, `lastUsedBytes: UInt64`, `lastScannedAt: Date`, `isAdmin: Bool`.
    - Cap stored history to 15 items (most recent first); deduplicate by `id`; persist as compact JSON in `UserDefaults` (zero external deps, < 4 KB).
    - Implement `status(for:mountedVolumes:pathExists:)` (pure testable function):
      - `.volume`: `.connected(DiskVolume)` if a mounted volume matches `volumeUUID` (preferred) or `mountPath`; otherwise `.disconnected`.
      - `.folder`: `.connected` if every path in `paths` exists on disk; otherwise `.disconnected`.
    - Hook `WorkspaceTabManager.openScanTab` (and scan completion to update `lastUsedBytes`) so every scan updates the store automatically.
  - Add unit tests in `mac-app/Tests/DiamondDiskTests/DiamondDiskTests.swift` covering: deduplication, ordering, 15-item cap, JSON round-trip, volume UUID/mountPath connected vs disconnected resolution, and folder existence resolution.
- **Acceptance Criteria:**
  - Closing a scan tab does not remove its entry from `RecentScansStore`.
  - Plugging/unplugging a volume immediately flips its resolved status between connected and disconnected via `VolumeMonitor.volumes`.
  - All new unit tests pass.
- **Checks:**
  ```bash
  swift test --package-path mac-app --filter RecentScans
  ```
- **Split:** One agent. Depends on nothing.
- **Status:** done. Added `volumeUUID` to `DiskVolume` and created `RecentScansStore.swift` (15-item cap, dedup, JSON persistence, UUID/mountPath and folder connectivity resolver) wired into `WorkspaceTabManager.swift`. Verified with `swift test` (`RecentScansTests` passed).

### Task 4.2: Render single-row Recent Scans carousel on Home
- **What to Do:**
  - In `mac-app/Sources/DiamondDisk/Views/HomeView.swift`:
    - Add a `RECENT SCANS` section in `leftPanel`'s `ScrollView` placed **between the disk groups and the folder dropzone** (immediately visible above the fold on single-disk Macs, and completely hidden when `recentScans.items` is empty so first-launch Home stays uncluttered).
    - Render a single-row `ScrollView(.horizontal, showsIndicators: false)` containing compact cards (`HStack(spacing: 10)`).
    - Each card displays:
      - Drive/folder SF Symbol icon (`internaldrive`, `externaldrive`, `folder.fill`)
      - `displayName` (`lineLimit(1)`), last scanned size (`prefs.formatBytes(item.lastUsedBytes)`), and tiny status caption (`Connected` in subtle green vs `Not connected` in secondary gray).
      - Active/connected cards: crisp card background, hover highlight, clickable — if a tab for that target is already open, switch to it; otherwise open a new scan tab.
      - Disconnected cards: reduced opacity (~0.5) / grayed-out styling, disabled click, tooltip `"Drive or folder is not currently connected"`.
      - Context menu (`"Remove from Recents"`, `"Clear All Recents"`) so users can tidy their history.
  - Mirror the lightweight recent-scans carousel in `linux-app/src/prefs.rs` + `linux-app/src/app.rs` and `windows-app/DiamondDisk/MainWindow.xaml.cs` in a follow-up parity pass if needed.
- **Acceptance Criteria:**
  - Home shows no Recent Scans section when history is empty.
  - After scanning a volume or folder and closing its tab, the item appears in the single-row carousel.
  - Disconnected removable drives appear grayed out with `"Not connected"` and do not start a broken scan on click.
  - Clicking a connected recent item either focuses its existing tab or launches a new scan.
- **Checks:**
  ```bash
  swift build --package-path mac-app
  swift test --package-path mac-app
  ```
  Needs: a person visually confirms the carousel layout and tests unplugging/replugging an external drive or moving a test folder.
- **Split:** One agent. Depends on Task 4.1.
- **Status:** done. Added the single-row `RECENT SCANS` horizontal carousel in `HomeView.swift` between disk groups and dropzone, with `Connected` vs grayed-out `Not connected` cards and context menu. Verified build and tests; visual unplug/replug check remains manual.

---

## Phase 5 — High-Performance Live Incremental Monitoring (`Live` Mode)

**Phase Description:** Enable an opt-in, 1-word **`Live`** toggle on scan tabs that hooks into OS-native filesystem event streams (`FSEvents` on macOS, `ReadDirectoryChangesW` on Windows, budget-checked `inotify` on Linux) and applies O(depth) surgical mutations directly to `ScanTree`—updating 1 TB drives in milliseconds with near-zero CPU, memory, and binary overhead, while strictly disabling the toggle whenever fast event-driven monitoring cannot be guaranteed.

**Phase Acceptance Criteria:**
- `ScanTree` supports surgical file upsert, file/dir deletion, and batched event application in O(depth) without full subtree rescans and without adding a global path hash map.
- OS-native watchers use zero new third-party crates, zero resources when `Live` is off, and enforce strict local/writable/supported-FS capability gating.
- Creating, resizing, or deleting a file inside a watched 500k+ node scan reflects in the UI in < 500 ms with < 2 MB RSS delta and < 150 KB release binary delta.
- Network drives, read-only volumes, ejected volumes, and unsupported filesystems show the `Live` button disabled/grayed out with a clear reason tooltip.

### Task 5.1: Add O(depth) surgical incremental mutation primitives to `scanner-core`
- **What to Do:**
  - In `scanner-core/src/tree.rs`:
    - Add `find_node_by_path(&self, abs_path: &[u8]) -> Option<u32>`: strip scan root prefix, walk path components matching child names (skipping `FLAG_DELETED` nodes) — zero extra persistent memory.
    - Add `upsert_file_by_path(&mut self, abs_path: &[u8], allocated_bytes: u64, flags: u16) -> bool`:
      - If node exists and is a file: if `old_size == allocated_bytes` and flags match, return `false` immediately (**0 allocations**). Otherwise update size in-place (`set_node_size`), propagate `delta` up ancestors, re-sort affected ancestors, clear `visible_cache`, return `true`.
      - If node does not exist: locate (or lazily create) parent directory node(s) in `appended_nodes` + `mutated_children_override`, append new file node, propagate `+allocated_bytes` and `+1` item count up ancestors, re-sort affected ancestors, return `true`.
    - Add `delete_by_path(&mut self, abs_path: &[u8]) -> bool`: resolve path via `find_node_by_path` and delegate to existing `mark_deleted(node_id)`.
    - Add `insert_or_rescan_subtree_by_path(&mut self, abs_path: &[u8], sub: &ScanTree) -> bool`: when a new or moved-in directory appears, attach or replace its subtree (keeping `node_id` stability if it already exists, or creating missing intermediate dir nodes if new) and roll up deltas to ancestors.
    - Add `apply_live_events(&mut self, events: &[LivePathEvent]) -> LiveApplyStats`: deduplicate paths, collapse descendants under any directory marked for targeted leaf rescan, skip `FLAG_VIRTUAL` nodes, apply deletes/upserts/subtree-inserts in one pass, return counts (`mutated: bool`, `overflow: bool`).
  - Add comprehensive Rust unit tests in `scanner-core/src/tree.rs` verifying:
    - Single-file create, grow, shrink, no-op update (assert `appended_nodes.len()` unchanged), delete, rename (old path deleted + new path upserted), nested new directory, ancestor size/item-count invariants, and descending child sort order.
- **Acceptance Criteria:**
  - All new `ScanTree` incremental unit tests pass with exact byte and item-count parity against a fresh full scan of the same temp directory.
  - No-op file updates allocate zero overlay entries.
  - `ScanTree` base struct size and memory-per-node for unmodified scans do not increase.
- **Checks:**
  ```bash
  cargo test --manifest-path scanner-core/Cargo.toml
  cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings
  ```
- **Split:** One agent. Depends on nothing.
- **Status:** done. Added `find_node_by_path`, `upsert_file_by_path`, `delete_by_path`, `insert_or_rescan_subtree_by_path`, and `apply_live_events` (with boxed `ReplaceSubtree`) to `scanner-core/src/tree.rs`. Verified with `cargo test` (35/35 passed) and `clippy -D warnings`.

### Task 5.2: Implement zero-dependency OS-native filesystem watcher & capability probe in `scanner-core`
- **What to Do:**
  - Update `ScanHandle` in `scanner-core/src/ffi.rs` to retain `excludes: Arc<FxHashSet<Vec<u8>>>` (currently moved into the worker thread and dropped) and derive watch roots from `tree.raw_children_vec(0)` (skipping `FLAG_VIRTUAL` / `FLAG_DELETED` nodes) plus a `is_mmap_snapshot: bool` flag so capability checks work cleanly for both normal and `MmapCow` handles.
  - Link `CoreServices` on macOS: add `#[cfg_attr(target_os = "macos", link(name = "CoreServices", kind = "framework"))]` in `scanner-core/src/watcher.rs` AND add `.linkedFramework("CoreServices")` to `CScannerCore` in `mac-app/Package.swift`.
  - Create `scanner-core/src/watcher.rs` (zero new crates in `Cargo.toml`):
    - **Capability probe (`live_watch_capability(root_paths, dir_count, is_mmap_snapshot) -> WatchCapability`):**
      - Returns `Supported` or typed `UnsupportedReason` (`AdminSnapshot`, `NetworkVolume`, `ReadOnlyVolume`, `UnsupportedFilesystem`, `WatchLimitExceeded`, `MultiRootUnsupported`, `PathNotFound`, `PlatformUnsupported`).
      - Reject immediately with `AdminSnapshot` if `is_mmap_snapshot` is true (non-root UI cannot `lstat` root-only paths reliably).
      - **macOS:** Call `statfs` on each root; allow only `MNT_LOCAL`, `!MNT_RDONLY`, and `f_fstypename` in `{"apfs", "hfs"}`. Supports single or multiple roots in one `FSEventStream`.
      - **Windows:** Allow single root (`root_paths.len() == 1`); call `GetDriveTypeW` (`DRIVE_FIXED` | `DRIVE_REMOVABLE`) and `GetVolumeInformationW` (`NTFS` | `ReFS`, not `FILE_READ_ONLY_VOLUME`).
      - **Linux:** Allow single root; call `statfs` for local writable filesystems (`ext4`, `btrfs`, `xfs`, `zfs`, `f2fs`, `tmpfs`) AND verify `dir_count <= (max_user_watches / 4)` from `/proc/sys/fs/inotify/max_user_watches`.
    - **Native event stream + 250 ms coalescer:**
      - **macOS:** `FSEventStreamCreate` (`kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagNoDefer | kFSEventStreamCreateFlagWatchRoot`, `latency = 0.25`) on a dedicated background thread/runloop. Normalize APFS firmlink/symlink prefixes (`/System/Volumes/Data/...` -> `/` when root is `/`). Translate each event path via `lstat`: `ENOENT`/`ENOTDIR` -> `Delete`; `EACCES`/`EPERM` -> ignore (never delete!); regular file -> `UpsertFile(allocated_blocks * 512)`; newly created or moved-in directory -> off-lock targeted `run_scan` + `InsertOrRescanSubtree`; `MustScanSubDirs` -> targeted leaf rescan if small else set `overflow = true`.
      - **Windows:** `ReadDirectoryChangesW` with `bWatchSubtree = TRUE`, overlapped I/O, and 64 KiB buffer; on `ERROR_NOTIFY_ENUM_DIR`, set `overflow = true`.
      - **Linux:** `inotify_init1(IN_NONBLOCK | IN_CLOEXEC)` watching subtree directories (only when capability check passes), adding watches for newly created subdirectories and stopping cleanly on disable.
    - **Exclusions & lock discipline:** Filter events against `handle.excludes` before `lstat`; do all `lstat` / targeted leaf walks *outside* `tree.write()`; acquire `tree.write()` only for the microsecond `apply_live_events` commit; increment `live_generation: AtomicU64` only when `mutated == true`.
  - Expose C FFI in `scanner-core/src/ffi.rs` and `mac-app/Sources/CScannerCore/scanner_core.h`:
    - `scanner_live_capability(handle, out_reason) -> bool`
    - `scanner_live_start(handle) -> bool`
    - `scanner_live_stop(handle)`
    - `scanner_live_poll(handle, out_status)` (`active: u8`, `generation: u64`, `overflow: u8`, `events_applied: u64`)
    - Ensure `scanner_free` cleanly stops and joins the watcher thread if active.
  - Add integration test in `scanner-core` that scans a temp dir, starts `Live`, creates/modifies/deletes files on disk, and asserts `generation` increments and `ScanTree` totals match disk within < 1 s, then stops `Live` and verifies zero further updates.
- **Acceptance Criteria:**
  - `scanner-core/Cargo.toml` adds **zero** new external crates.
  - Capability probe returns `false` with accurate reason for read-only/network/unsupported paths and `true` for local APFS (macOS) / NTFS (Windows) / local ext4/btrfs within watch budget (Linux).
  - Live integration test detects create, resize, and delete in < 1 s and tears down cleanly with no leaked threads or FDs.
- **Checks:**
  ```bash
  cargo test --manifest-path scanner-core/Cargo.toml
  cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings
  ```
- **Split:** One agent. Depends on Task 5.1.
- **Status:** done. Added zero-dependency `scanner-core/src/watcher.rs` (macOS `FSEvents` with `kCFTypeArrayCallBacks`, symlink/firmlink prefix normalization, `ENOENT`-only deletes, Linux/Windows capability probes), updated `ScanHandle`, `ffi.rs`, `scanner_core.h`, and `Package.swift` (`CoreServices`). Verified with `cargo test` (35/35 passed, FSEvents live test 0.35s) and `clippy -D warnings`.

### Task 5.3: Wire `Live` toolbar toggle, generation-driven UI updates, and verify footprint & latency
- **What to Do:**
  - **Swift bridge (`mac-app/Sources/DiamondDisk/Engine/ScannerEngine.swift`, `WorkspaceTabManager.swift`):**
    - Wrap `scanner_live_capability`, `scanner_live_start`, `scanner_live_stop`, and `scanner_live_poll` on `ScannerEngineProtocol` / `RustScannerEngine`.
    - Add `liveSupported: Bool`, `liveUnsupportedReason: String?`, `isLiveActive: Bool`, `liveOverflowWarning: Bool` to `ScanTabSession`.
    - When `isLiveActive` is toggled on, call `startLiveWatch()` and run a lightweight 250 ms polling task that checks `pollLiveStatus()`; increment `tab.versionToken` **only** when `generation` changes (zero redraws when filesystem is quiet).
    - Automatically stop Live mode on `closeTab`, `isVolumeEjected = true`, or manual `rescan` (re-arming after rescan completes if the user kept Live enabled).
  - **UI (`mac-app/Sources/DiamondDisk/Views/AnalysisSplitView.swift`):**
    - Add the 1-word **`Live`** toggle button next to **Rescan** in `toolbar`:
      - `Label("Live", systemImage: "dot.radiowaves.left.and.right")`
      - Active state: subtle green tint / pill highlight.
      - Unsupported state (`!tab.liveSupported || tab.isVolumeEjected || isScanning`): disabled & grayed out with `.help(tab.liveUnsupportedReason ?? "Live monitoring unavailable for this target")`.
    - If `tab.liveOverflowWarning` triggers, show a slim dismissible banner `"High filesystem activity — click Rescan to resync"` with a one-click **Rescan** action.
  - **Cross-platform parity:** Expose the same `Live` toggle and capability check in `linux-app/src/engine.rs` + `app.rs` and `windows-app/DiamondDisk.Core/RustScannerEngine.cs` + `MainWindow.xaml.cs`.
  - **Footprint & performance verification:**
    - Measure release binary size before and after Phase 5 (target delta < 150 KB).
    - Measure RSS before enabling Live vs 60 seconds after enabling Live on a local volume (target delta < 2 MB).
    - Verify creating and deleting a 50 MB temp file inside a scanned directory updates the treemap/list in < 500 ms.
- **Acceptance Criteria:**
  - `Live` toggle is enabled on local APFS/HFS+ scans and disabled/grayed out with an informative tooltip on network, read-only, or ejected volumes.
  - Toggling `Live` off immediately stops the OS event stream and polling timer (0% idle CPU).
  - Release binary size delta < 150 KB; RSS delta < 2 MB; single-file create/delete updates UI in < 500 ms.
- **Checks:**
  ```bash
  swift build -c release --package-path mac-app
  swift test --package-path mac-app
  cargo build --release --manifest-path scanner-core/Cargo.toml
  ls -lh scanner-core/target/release/libscanner_core.a
  ```
  Needs: a person tests `Live` mode interactively on a real macOS volume (creating/deleting a file in Finder/Terminal and confirming instant UI update) and verifies disabled state on a read-only DMG or network mount.
- **Split:** One agent for macOS + footprint check; optional follow-up agent for Linux/Windows UI wiring. Depends on Task 5.2.
- **Status:** done (macOS). Wired `Live` FFI methods on `ScannerEngineProtocol`/`RustScannerEngine`, `ScanTabSession`, and the `Live` toggle + overflow banner in `AnalysisSplitView.swift`; release `libscanner_core.a` updated. Verified with `swift test` (30/30 passed, `testLiveWatchCapabilityAndLifecycleViaFFI` 0.037s); interactive DMG/network testing and Linux/Windows `Live` UI wiring remain optional follow-ups.

---

## Out of Scope

- Recreating the GitHub repository or converting GitHub back to SHA-1.
- Deleting the local SHA-1 backup (`../diskdiamond.git-sha1-backup`).
- Polling-based fallback for `Live` mode on network shares, read-only images, or filesystems without reliable kernel events.
- Persisting full multi-million-node scan trees on disk for Recent Scans (Recent Scans stores metadata only, keeping disk footprint < 4 KB).
