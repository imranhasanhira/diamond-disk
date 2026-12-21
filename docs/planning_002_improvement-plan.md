# DiamondDisk v2 — Extreme Memory Optimization, Visualization & UX Improvement Plan

## 1. Goals & Key Targets

This plan addresses every architectural, memory, visualization, and UX issue identified after the initial DiamondDisk build—pushing well beyond incremental cleanup to achieve a **\~6× reduction in runtime RAM**:

* **Extreme Memory Footprint (5M Files on 1 TB APFS):** Cut total post-scan app RSS from **\~1.0 GB** down to **\~145–180 MB** (**\~22–28 MB per 1M files** in Rust + \~35 MB macOS AppKit/SwiftUI base), and drop RSS back to **< 40 MB** immediately when a scan tab is closed:
  * **Structure-of-Arrays (SoA) Node Layout:** Eliminates 4 bytes/node struct alignment padding (**-20 MB**), packs exact `u32` byte sizes with a tiny `> 4 GiB` overflow map (**-20 MB**), and shrinks `name_len` to `u8` (**-5 MB**).
  * **Parent-Grouped Contiguous Nodes + Dir-Only Table:** Eliminates `children: Vec<u32>` (**-20 MB**), `child_offsets: Vec<u32>` for 4.5M files (**-20 MB**), and `dir_item_counts` `FxHashMap` (**-16 MB**), replacing all three with a 6 MB `dirs` table.
  * **64 KB LZ4-Blocked Filenames (`lz4_flex`):** Compresses \~100–110 MB of raw UTF-8 filenames down to **\~28–35 MB** (**-75 MB**) with microsecond block-LRU viewport reads and zero-copy streaming search.
  * **Streaming Consume-and-Drop Merge + `malloc_zone_pressure_relief`:** Eliminates the 2.5× merge RAM spike and forces macOS `libmalloc` to return freed pages to the OS immediately.
  * **Metal & Dormant-Tab Hygiene:** Removes redundant `.drawingGroup()` offscreen Retina textures, purges collapsed `NSOutlineView` subtrees, and pauses background-tab preview timers (with optional `MADV_PAGEOUT` on inactive tabs under memory pressure).
* **Tabbed Workspace by Default:** Always show the tab bar from launch with a pinned **Home** tab; each scan owns its own tab and `ScanHandle`. Going back to **Home** never destroys scan results; closing a scan tab (`×` / `Cmd+W`) immediately tears down timers/subscriptions, frees its Rust arena, and returns RAM to macOS.
* **Four Visualizations + Progressive Live Scan:** Compact toolbar picker for **Sunburst** (default), **Treemap** (stock heatmap), **Circle Packing**, and **Icicle**, plus a **2–4 Hz lock-free progressive live background preview** behind a semi-transparent scanning overlay.
* **Sunburst Center & Left-Panel Summary:** Split the Sunburst center circle into **top 1/3 `↑ Up` button** + thin divider + **bottom 2/3 folder name & size**, and add a fixed-height left-panel summary showing current view count/size vs. total scan count/size (plus `↑ Up` access in non-Sunburst Left-only mode).
* **Right-Pane Usability Overhaul:** Add an explicit **`↑ Up`** + clickable ancestor breadcrumb header above `Tree | List | Icon`, eliminate whole-row horizontal scrolling, lock the `SIZE` column to its exact minimal width (flush with its header), default filenames to **middle truncation (`first…last`)** with full-name hover tooltips and a View-menu toggle (including isolated cell-only name scrolling).
* **Zero-Jump Toolbar & Clarity:** Fix the stretched Export control, replace the full-width Protected Folders banner with a compact amber **`⚠` + superscript count** toolbar badge (with clear **"Grant Full Disk Access"** / **"Scan as Administrator"** labels), clarify Home drive row single-click focus vs. checkbox vs. double-click scan, rename **Collector → Marked for Trash / Trash Queue** across UI and code, and eliminate repeated macOS TCC folder popups via a single upfront Full Disk Access prompt.

---

## Phase 1 — Extreme Rust Core & macOS Memory Optimization (1 GB → \~150–180 MB)

**Phase Description**: Re-architect `ScanTree` from a padded 24-byte AoS + redundant CSR arrays + raw filename blob into an ultra-compact **SoA + Parent-Grouped + LZ4-Blocked** representation, stream-consume `ThreadArena`s during merge, force immediate macOS `libmalloc` page reclamation, and eliminate Swift/Metal/AppKit memory bloat.

**Phase Acceptance Criteria**:

* On a 5M-file 1 TB APFS scan, Rust `ScanTree` heap usage is **\~110–140 MB** (\~22–28 MB per 1M files) and total `DiamondDisk.app` Activity Monitor RSS settles at **\~145–180 MB** (down from \~1.0 GB).
* Merge peak RAM stays **< 1.35×** final `ScanTree` size with zero `Vec<Vec<u32>>` intermediates.
* Closing a scan tab in `DiamondDisk.app` drops Activity Monitor RSS back to within \~10 MB of idle within 1 second.
* Scan speed stays within **< 3%** of baseline and `Cmd+F` search over 5M nodes completes in **< 25 ms**.

### Task 1.1: Compact SoA `ScanTree` & Parent-Grouped Contiguous Child Layout

* **What to Do**:
  * Refactor internal `ScanTree` storage in `scanner-core/src/tree.rs` (keeping `#[repr(C)] FileNode` strictly as the 24-byte C FFI transfer DTO for viewport slices):
    * **SoA Node Columns (15 bytes/node instead of 24 bytes/node — saves 45 MB on 5M files):**
      * `size_lo: Vec<u32>` — exact allocated bytes when `< u32::MAX` (covers 99.98% of all files); `u32::MAX` sentinel falls back to a tiny `large_sizes: FxHashMap<u32, u64>` (\~16 KB for files/dirs ≥ 4 GiB).
      * `parent: Vec<u32>` — global parent `node_id`.
      * `name_ref: Vec<u32>` — packed `(block_id: u16 << 16) | offset_in_block: u16` (supporting up to 4 GiB of uncompressed filenames).
      * `name_len: Vec<u8>` — exact UTF-8 byte length (`0..=255`, matching macOS APFS/HFS+ `NAME_MAX`).
      * `flags: Vec<u16>` — node bitflags.
    * **Parent-Grouped Contiguous Layout + Dir-Only Table (saves \~50 MB on 5M files):**
      * During merge, assign each directory a compact `DirMeta { first_child: u32, child_count: u32, item_count: u32 }` (12 bytes × \~500K dirs = **\~6 MB**) mapped via `dir_index: Vec<u32>` only for directories (or compact binary-searched sorted `(node_id, DirMeta)` slice of 16 bytes × 500K = **8 MB** with $O(\log D)$ lookup and zero hash-table overhead!).
      * Scatter children into contiguous slices `nodes[first_child .. first_child + child_count]` sorted descending by `size_bytes` **during merge** — completely eliminating `children: Vec<u32>` (20 MB), `child_offsets: Vec<u32>` (20 MB), and `dir_item_counts: FxHashMap<u32, u32>` (16 MB).
      * Preserve `node_id` stability post-merge: `mark_deleted` and `rescan_node` never shift indices; any directory whose child order changes after a deletion or rescan stores its updated child ID list in `mutated_children_override: FxHashMap<u32, Vec<u32>>` (empty for 99.999% of directories).
    * **Streaming Consume-and-Drop Merge:**
      * Compute exact totals across all `ThreadArena`s, allocate final SoA buffers with exact `Vec::with_capacity`, consume `arenas.into_iter()` one arena at a time and `drop(arena)` immediately after copying, then drop all temporary dedup/roll-up scratch vectors and call `.shrink_to_fit()` on all retained vectors.
* **Acceptance Criteria**:
  * Unit tests confirm 100% identical sizes (including files > 4 GiB), topology, descending sort order, `mark_deleted`, and `rescan_node` stability vs. the previous AoS tree.
  * `scanner-bench` reports exact byte-size breakdown per column (`size_lo`, `parent`, `name_ref`, `name_len`, `flags`, `dirs`, `names_compressed`) totaling **< 28 MB per 1M files**.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml tree::`
  * `cargo clippy --manifest-path scanner-core/Cargo.toml -- -D warnings`

### Task 1.2: 64 KB LZ4-Blocked Filename Compression (`lz4_flex`) & Streaming Search

* **What to Do**:
  * Add pure-Rust `lz4_flex` (`default-features = false`, \~15 KB binary impact) to `scanner-core/Cargo.toml`.
  * In `scanner-core/src/names.rs`, implement `BlockedNameStore`:
    * During scanning, each `ThreadArena` appends raw UTF-8 filenames into a single 64 KB active scratch buffer; whenever a filename would cross 64 KB, compress the 64 KB block with `lz4_flex::compress` into `Vec<Vec<u8>>` (or flat `compressed_data: Vec<u8>` + `block_offsets: Vec<u32>`) and reset the 64 KB scratch buffer. This keeps **both** peak scan RAM and post-merge RAM \~3–4× smaller (\~30 MB instead of \~110 MB for 5M files).
    * For `scanner_get_node_name` and `scanner_get_full_path`: maintain a tiny thread-safe 16-slot LRU cache (`16 × 64 KB = 1 MB`) of decompressed blocks so 120Hz viewport rendering hits L1 cache in nanoseconds and misses decompress in \~15 µs.
    * For `scanner_search`: decompress one 64 KB block at a time into a single reusable thread-local `[u8; 65536]` buffer across worker threads, scanning all nodes referencing that block in parallel with zero heap growth.
    * Update `scanner_write_snapshot_fd` / `scanner_open_mmap_fd` header format to serialize/map the SoA columns and `BlockedNameStore` directly so Admin XPC scans inherit the exact same 6× memory savings.
* **Acceptance Criteria**:
  * 500k synthetic filenames compress by ≥ 2.5× with 100% lossless UTF-8/emoji/NFD round-tripping.
  * Case-insensitive `scanner_search` across 500k nodes completes in < 10ms with < 2 MB temporary search RAM.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml names::`
  * `cargo test --manifest-path scanner-core/Cargo.toml search::`

### Task 1.3: Immediate macOS Page Reclamation (`malloc_zone_pressure_relief`), Metal Hygiene & Diagnostics

* **What to Do**:
  * In `scanner-core/src/ffi.rs` (`#[cfg(target_os = "macos")]`), declare `extern "C" { fn malloc_zone_pressure_relief(zone: *mut libc::c_void, goal: libc::size_t) -> libc::size_t; }` and invoke `malloc_zone_pressure_relief(std::ptr::null_mut(), 0)` immediately after:
    1. `ScanTree::merge` drops all temporary arenas and scratch buffers.
    2. `scanner_free` drops `Box<ScanHandle>`.
  * Audit and tighten Swift/AppKit/Metal memory in `mac-app/Sources/DiamondDisk/`:
    * Remove any redundant `.drawingGroup()` modifiers on `SwiftUI.Canvas` (which is already Metal-backed and otherwise allocates extra 16–32 MB Retina offscreen textures).
    * Bound icon `NSCache` strictly (`countLimit = 256`, `totalCostLimit = 8 * 1024 * 1024`).
    * In `Tree` (`NSOutlineView`) mode, purge cached child-node wrappers on `outlineViewItemDidCollapse` and cap row caches so Swift never mirrors the Rust tree in heap RAM.
    * Only keep the **active** visualization's geometry array in memory (drop arrays immediately when switching between Sunburst, Treemap, Circle Packing, and Icicle).
    * Register a `DispatchSource.makeMemoryPressureSource(eventMask: [.warning, .critical])` to flush icon/LRU caches and trigger `malloc_zone_pressure_relief` if macOS signals memory pressure.
  * Add `--print-rss` to `scanner-bench` printing column-by-column Rust heap size, post-merge RSS, and post-free RSS via `mach_task_basic_info` (`resident_size`).
* **Acceptance Criteria**:
  * `scanner-bench --print-rss` confirms post-merge RSS drops sharply after `malloc_zone_pressure_relief`, and post-free RSS returns near baseline.
* **Checks**:
  * `cargo run --release --manifest-path scanner-core/Cargo.toml --bin scanner-bench -- --path /tmp/ds_test --print-rss --json`
  * `swift build --package-path mac-app`

---

## Phase 2 — Default Tabbed Workspace, Pinned "Home" Tab & Safe Memory Lifecycle

**Phase Description**: Make the tabbed workspace the default UI from launch with a permanent **Home** tab (renamed from Drives), move each scan into its own tab that owns its `ScanHandle`, fix "Back to Home" so it switches tabs without destroying scan results, guarantee zero-leak deterministic memory release on tab close, pause background-tab GPU/preview work, and refine Home screen drive-row interaction.

**Phase Acceptance Criteria**:

* Tab bar is always visible from launch with a pinned **Home** tab (cannot be closed) and zero vertical layout jump when opening or closing scan tabs.
* Clicking **Home** (formerly "Back to Drives") switches to the **Home** tab while keeping all scan tabs intact and clickable in one click.
* Closing a scan tab (`×` or `Cmd+W`) deterministically invalidates all timers/subscriptions, cancels any active scan, frees `ScanHandle`, and immediately reclaims its RAM (never relying solely on ARC `deinit` timing).
* Background scan tabs pause their 3.3 Hz live-preview rendering (polling only lightweight progress at 2 Hz for the tab-bar indicator) so switching tabs burns 0% background GPU.
* On the **Home** tab: single-clicking a drive row immediately focuses/highlights it (0ms gesture delay); clicking the checkbox toggles multi-selection without bubbling; double-clicking a drive row immediately opens a new scan tab for that drive.

### Task 2.1: `WorkspaceTabManager`, Explicit `teardown()` & Default Tab Bar Shell

* **What to Do**:
  * Add an idempotent `close()` / `teardown()` method on `RustScannerEngine` and `ScanTabSession`:
    * Invalidates progress and live-preview `Timer`s, cancels Combine `AnyCancellable`s (e.g., `VolumeMonitor`), clears visualization/list caches, calls `scanner_cancel` + `scanner_free` immediately, and nils out the `OpaquePointer` (preventing retain cycles from ever leaking a scan arena).
  * Create `mac-app/Sources/DiamondDisk/State/WorkspaceTabManager.swift` (`@MainActor ObservableObject`):
    * `enum TabKind { case home; case scan(ScanTabSession) }`
    * Initializes with a single pinned `.home` tab (`id = "home"`, title `"Home"`, icon `house.fill`, `isClosable = false`).
    * `openScanTab(targets:exclusions:threadCount:asAdmin:)` creates a new `ScanTabSession` tab, selects it immediately, and starts scanning.
    * `switchToHome()` selects the `.home` tab without modifying any existing scan tab.
    * `closeTab(id:)` calls `session.teardown()`, removes the tab from `tabs`, and selects the nearest remaining tab (or `.home`).
    * Notify `ScanTabSession` of `isActiveTab: Bool` so inactive scanning tabs pause live-preview canvas updates and drop their cached visualization geometry until re-selected.
  * Create `mac-app/Sources/DiamondDisk/Views/WorkspaceTabBar.swift`:
    * Always-visible fixed-height (`32 pt`) tab strip directly beneath the window toolbar so opening the first scan tab causes **0 px** of layout shift.
    * Displays pinned **Home** tab on the left, scrollable scan tabs (with volume/folder icon, name, tiny live progress ring if scanning, and `×` close button), and a `+` button (`Cmd+T`) that switches to **Home**.
    * Bind `Cmd+W` to close the active scan tab (no-op on **Home** tab) and `Cmd+1..9` to switch tabs.
* **Acceptance Criteria**:
  * Opening two scans, clicking **Home**, and clicking back to either scan tab preserves exact navigation path, selection, and Trash Queue state.
  * Unit test verifies `closeTab(id:)` invokes `teardown()`, releases `ScanTabSession` with zero retain cycles (`weak var` becomes `nil`), and drops RSS back to baseline.
* **Checks**:
  * `swift build --package-path mac-app`
  * `swift test --package-path mac-app --filter WorkspaceTabManagerTests`

### Task 2.2: Home Tab Rename & Clear Drive-Row Click Semantics

* **What to Do**:
  * Update `mac-app/Sources/DiamondDisk/Views/HomeView.swift` (and rename all `"Drives"` / `"Back to Drives"` labels to `"Home"`):
    * Separate `focusedVolumeID: String?` from `selectedVolumeIDs: Set<String>`.
    * **Single-click on a drive row:** sets `focusedVolumeID = volume.id` (subtle highlight border/fill) and does **not** toggle `selectedVolumeIDs`.
    * **Checkbox control:** exclusively toggles membership in `selectedVolumeIDs` (stop event propagation so toggling the checkbox never triggers a row double-click).
    * **Double-click on a drive row:** immediately calls `tabManager.openScanTab(targets: [volume.mountPath], ...)` for that single drive. Implement single vs. double click via AppKit click-count handling or `.simultaneousGesture(TapGesture(count: 2))` so single-click focus fires with **0ms delay** (avoiding SwiftUI's 300ms double-tap disambiguation lag).
    * Keep keyboard ergonomics: `Up`/`Down` moves focus, `Space` toggles the focused row's checkbox, `Return` scans focused (or checked) drives.
* **Acceptance Criteria**:
  * Clicking a drive row highlights it instantaneously without flipping its checkbox; clicking the checkbox toggles selection; double-clicking starts a scan tab immediately.
* **Checks**:
  * `swift build --package-path mac-app`

---

## Phase 3 — Zero-Jump Control Bar, Compact Export & Warning Badge Popover

**Phase Description**: Redesign the top analysis toolbar so every control is compact, properly proportioned, and causes **0 px** of layout shift—fixing the overly wide Export menu, replacing the full-width Protected Folders banner with a toolbar warning badge, and replacing jargon ("Grant FDA", "Admin") with crystal-clear labels.

**Phase Acceptance Criteria**:

* Toolbar height and control positions never shift horizontally or vertically when toggling views (`Split | Left | Right`, `Tree | List | Icon`), switching visualizations, finishing a scan, or encountering protected folders.
* Export button is a compact icon-only menu (`~28–30 pt` wide, never stretching to fill empty toolbar space).
* Full-width Protected Folders banner is completely removed; protected folder count appears as an amber `⚠` icon with a superscript count badge in the toolbar.
* Popover uses plain, unambiguous labels: **"Grant Full Disk Access"** and **"Scan as Administrator"**.

### Task 3.1: Fixed-Width Zero-Jump Toolbar & Compact Export Control

* **What to Do**:
  * Refactor the analysis toolbar in `mac-app/Sources/DiamondDisk/Views/AnalysisSplitView.swift`:
    * Enforce a single fixed-height horizontal row (`height: 38 pt`) with explicit `Spacer()` placement so controls never stretch unexpectedly.
    * **Left group:** `Home` button (switches to Home tab), `Back` (`<`), `Forward` (`>`).
    * **Center group:**
      * **Visualization Picker** (`Menu` / `Picker` with fixed compact width): `Sunburst` (default), `Treemap`, `Circle Packing`, `Icicle` — each with an SF Symbol icon. Dimmed via `.opacity(0.4).disabled(true)` (never unmounted) when Pane Layout is `Right` only.
      * **Pane Layout Segmented Control:** `Split | Left | Right` (clearly switching between Split view, Left Visualization only, and Right File Explorer only).
      * **Right-Pane View Segmented Control:** `Tree | List | Icon` — dimmed via `.opacity(0.4).disabled(true)` (never unmounted) when Pane Layout is `Left` only.
    * **Right group:**
      * **Protected Folders Warning Badge** (Task 3.2) — placed as the **leftmost** item in the right group (adjacent to the flexible `Spacer()`) so when `deniedCount == 0` its hidden slot leaves zero awkward gap between visible icons and causes 0 px shift when it appears.
      * Show Hidden toggle (eye icon, `Cmd+Shift+.`)
      * Search button (`magnifyingglass`, `Cmd+F`)
      * Refresh/Rescan button (`arrow.clockwise`, `Cmd+R`)
      * **Compact Export `Menu`:** Use `.menuStyle(.borderlessButton)` + `.fixedSize()` with `Image(systemName: "square.and.arrow.up")` (explicitly constrained `frame(width: 28, height: 24)`) so it stays compact and never stretches.
* **Acceptance Criteria**:
  * Visual inspection and layout checks confirm Export button is compact (\~28–30 pt) and toggling `Split | Left | Right` or `Tree | List | Icon` causes 0 px shift of any neighboring control.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 3.2: Toolbar Protected-Folders Badge (`⚠` + Superscript) & Clear Popover

* **What to Do**:
  * Remove the full-width amber warning banner from `AnalysisSplitView.swift` completely.
  * Add a compact `ProtectedFoldersBadgeButton` in the toolbar's right group (leftmost slot):
    * Always reserves its fixed slot (`width: 34 pt`, hidden with `.opacity(0).allowsHitTesting(false)` when `deniedCount == 0` and no TCC folders were skipped).
    * Displays an amber `exclamationmark.triangle.fill` icon with a crisp superscript pill badge (e.g., `473`, capped display `999+` if > 999).
  * Clicking the badge opens a native `.popover` showing:
    * Clear header: **"`N` protected folders could not be scanned"** (plus a secondary section if any user TCC folders were skipped in Limited Access mode).
    * Scrollable list of unreadable paths (from `scanner_get_denied_nodes`) with Copy Path & Reveal in Finder buttons.
    * Two unambiguous action buttons:
      * **"Grant Full Disk Access"** (opens macOS System Settings → Privacy & Security → Full Disk Access)
      * **"Scan as Administrator"** (triggers privileged helper scan in a new tab)
* **Acceptance Criteria**:
  * Zero occurrences of `"Grant FDA"` or standalone `"Admin"` remain in user-facing UI strings.
  * Clicking the toolbar `⚠ 473` badge opens the popover without shifting any underlying view.
* **Checks**:
  * `swift build --package-path mac-app`

---

## Phase 4 — Four Visualizations, Sunburst Split Center & Left-Panel Summary

**Phase Description**: Implement all four interactive storage visualizations (**Sunburst**, **Treemap**, **Circle Packing**, **Icicle**) sharing a unified protocol and viewport-only Rust FFI queries, upgrade the Sunburst center circle to a persistent 1/3 `↑ Up` + 2/3 info layout, and add a fixed-height left-panel statistics summary with `↑ Up` support for Left-only mode.

**Phase Acceptance Criteria**:

* Switching between **Sunburst**, **Treemap**, **Circle Packing**, and **Icicle** is instantaneous (< 16ms), discards the previous view's cached geometry, and preserves `currentRootId`, `hoveredNodeId`, and `selectedNodeId`.
* All four visualizations support hover highlight sync with the right pane, click-to-drill-down on folders, clicking `"Smaller items (N)"` to scroll the right pane to that tail, `Space` QuickLook, `Cmd+Up`/`Backspace` upward navigation, right-click context menu, and drag-to-Trash-Queue.
* Sunburst center always shows the top 1/3 `↑ Up` hit-zone (separated by a thin 1px divider from the bottom 2/3 folder name & size, with clipped hover highlight).
* Left-panel summary footer always displays current view item count & size alongside total scan item count & size (and includes a compact `↑ Up` button when viewing Treemap/Circle Packing/Icicle so Left-only mode always has clear upward navigation).

### Task 4.1: Sunburst Center Circle Redesign (`1/3 Up` / `2/3 Info`) & Left-Panel Summary Bar

* **What to Do**:
  * Update `mac-app/Sources/DiamondDisk/Views/SunburstCanvasView.swift` and `SunburstLayout.swift`:
    * Divide the inner center circle (radius $R$) horizontally at $y = \text{centerY} - R / 3$ (top 1/3 of diameter = cap height $\frac{2}{3}R$; bottom 2/3 = height $\frac{4}{3}R$) with a crisp 1px separator line (`Color.primary.opacity(0.18)`).
    * **Top 1/3 zone:** Always renders `↑ Up` (SF Symbol `arrow.up` + `"Up"` centered visually inside the circular cap at $y \approx \text{centerY} - 0.62 R$) with a subtle clipped hover highlight fill when hovered. Clicking navigates to `parent_id`. When `currentRootId == scanRootId`, dim to 30% opacity and disable click (or show drive icon + `"Root"`).
    * **Bottom 2/3 zone:** Displays current folder name (middle-truncated, constrained to `width <= 1.6 * R` so text never bleeds outside the circular border) and formatted total size (monospaced digits). Clicking the bottom 2/3 selects the current folder without navigating up.
    * Update polar hit-testing in `SunburstLayout.swift` to distinguish `.centerUp` (`r <= R && y < centerY - R / 3`) vs `.centerInfo` (`r <= R && y >= centerY - R / 3`).
  * Create `mac-app/Sources/DiamondDisk/Views/VisualizationSummaryBar.swift` docked at the bottom of the left pane (fixed height `28 pt`, zero layout jump):
    * Displays: **`Current:` `X items · Y.YY GB`  |  `Total:` `M items · Z.ZZ GB`** (pulling `NodeSummary` for `currentRootId` and `scanRootId` via `scanner_get_node_summary`, excluding synthetic `"Hidden Space"` from the scanned item count).
    * Includes a compact `↑ Up` button on the left side of the bar (enabled when `currentRootId != scanRootId`) so **Treemap**, **Circle Packing**, and **Icicle** always have instant one-click upward navigation even when the right pane is hidden (`Left`-only mode).
* **Acceptance Criteria**:
  * Users can see and click `↑ Up` in the Sunburst center immediately without hovering first; text never clips outside the circle at narrow or wide window sizes.
  * Drilling into a subfolder immediately updates the `Current:` count/size while keeping `Total:` anchored to the scan root.
* **Checks**:
  * `swift test --package-path mac-app --filter SunburstLayoutTests`
  * `swift build --package-path mac-app`

### Task 4.2: Squarified Treemap (Heatmap) Visualization

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/TreemapLayout.swift` implementing the **Squarified Treemap** algorithm (Bruls et al.) over the top-K children (plus a grouped `"Smaller items (N)"` tile storing `firstAggregatedRowIndex` for tiny slivers `< 12×12 pt`) fetched via `scanner_get_children`, supporting 1–2 nested depth levels with crisp header strips for folders.
  * Create `mac-app/Sources/DiamondDisk/Views/TreemapCanvasView.swift` (native Metal-backed `Canvas` + hover tooltip):
    * Color-codes tiles using the active DiamondDisk palette (depth-shaded or heat-graded by relative size).
    * Renders crisp middle-truncated labels + formatted size inside tiles large enough to fit text (`width > 56 && height > 26`).
    * Supports single-click select, double-click (or click on directory header) drill-down, clicking `"Smaller items (N)"` to scroll the right pane, right-click context menu, and bidirectional hover sync with the right pane.
* **Acceptance Criteria**:
  * Layout for 10,000 children computes in < 3ms with zero overlapping or out-of-bounds rectangles and zero NaNs on 0-byte folders.
* **Checks**:
  * `swift test --package-path mac-app --filter TreemapLayoutTests`

### Task 4.3: Circle Packing & Icicle Chart Visualizations

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/CirclePackingLayout.swift` + `CirclePackingCanvasView.swift`:
    * Implements fast deterministic front-chain circle packing (Wang et al. / D3-style enclosure) for up to 2–3 nested levels (capping per-folder visible circles + `"Smaller items"` bubble so layout runs in < 5ms).
    * Uses stable deterministic ordering so live scan updates don't violently teleport circles between ticks; clicking negative space inside the enclosing root circle keeps the current root selected rather than clearing selection.
    * Renders concentric nested circles with subtle borders, centered middle-truncated labels on circles with `radius > 24 pt`, and bounding-box pruned hit-testing.
  * Create `mac-app/Sources/DiamondDisk/Views/IcicleLayout.swift` + `IcicleCanvasView.swift`:
    * Implements a 5-level proportional Icicle chart (current root bar on top — clicking it navigates `↑ Up`; children stacked proportionally by `size_bytes` underneath, aggregating slivers `< 4 pt` into `"Smaller items"`).
    * Renders crisp rectangular bands with inline middle-truncated names + sizes and instant $O(\log K)$ hit-testing per level.
  * Wire all 4 views (`Sunburst`, `Treemap`, `CirclePacking`, `Icicle`) through a unified `VisualizationContainerView` driven by the toolbar picker, discarding the previous visualization's cached geometry on switch.
* **Acceptance Criteria**:
  * All 4 visualizations render cleanly at 60–120fps on a 100k-node folder, handle 0-byte directories gracefully, and stay 100% synced with the right-pane selection and hover state.
* **Checks**:
  * `swift test --package-path mac-app --filter VisualizationLayoutTests`
  * `swift build --package-path mac-app`

---

## Phase 5 — Progressive Live Scan Visualization Behind Semi-Transparent Overlay

**Phase Description**: Eliminate the "stalled app" feeling during scans by rendering the user's chosen visualization live in the background as top-level directories accumulate bytes (using lock-free `DirTask` bucket inheritance), beneath a sleek semi-transparent scanning telemetry overlay—with < 2% impact on scan speed.

**Phase Acceptance Criteria**:

* Starting a scan immediately shows the visualization canvas progressively growing at 2–4 Hz behind a translucent frosted progress HUD.
* Scan throughput on `scanner-bench` slows by **< 2%** with live preview enabled.
* When scanning completes, the overlay smoothly fades out (`200ms`) into the full interactive visualization with **0 px** layout shift.

### Task 5.1: Lock-Free Bucket-Inherited Live Preview FFI (`scanner_poll_live_preview`)

* **What to Do**:
  * In `scanner-core/src/pool.rs` and `scanner-core/src/ffi.rs`:
    * Add two `u8` bucket indices (`preview_d1: u8`, `preview_d2: u8`) to `DirTask` (2 bytes overhead per queued directory, zero per-file overhead).
    * Maintain a tiny `LivePreviewState` (\~16 KB fixed RAM) holding up to 64 depth-1 buckets (slot 63 = `"Other"` overflow) and up to 256 depth-2 buckets, each with an `AtomicU64` running byte total and immutable name bytes registered once when depth-1 / depth-2 directories are enqueued.
    * All deeper directories (depth ≥ 3) simply **inherit** `(preview_d1, preview_d2)` from their parent `DirTask`. When any worker finishes scanning a directory with `local_bytes`, it performs two relaxed atomic adds (`d1_bytes[preview_d1]` and `d2_bytes[preview_d2]`) — completely lock-free on the hot path.
    * Export `#[repr(C)] pub struct LivePreviewNode { pub name_offset: u32, pub name_len: u16, pub depth: u8, pub parent_idx: u8, pub bytes: u64 }` and `scanner_poll_live_preview(handle, out_nodes, max_nodes, out_name_buf, name_buf_len) -> size_t`.
    * Regenerate `mac-app/Sources/CScannerCore/scanner_core.h` via `cbindgen`.
* **Acceptance Criteria**:
  * Polling `scanner_poll_live_preview` at 4 Hz during a 500k-file scan accurately reflects nested subtree bytes (not just direct depth-1 files), adds < 1.5% runtime overhead, and allocates zero additional memory.
* **Checks**:
  * `just rust-debug`
  * `cargo test --manifest-path scanner-core/Cargo.toml preview::`

### Task 5.2: Semi-Transparent Foreground Scan Overlay Over Live Visualization

* **What to Do**:
  * Refactor `ScanningOverlayView` (`mac-app/Sources/DiamondDisk/Views/ScanningOverlayView.swift`) to sit inside a `ZStack` directly over `VisualizationContainerView`:
    * While `session.state == .running || session.state == .merging` AND `session.isActiveTab == true`, poll `scanner_poll_live_preview` on a **300ms (3.3 Hz)** timer (for local scans, or gracefully fall back to the HUD if running an Admin XPC scan without preview snapshots) and feed the preview nodes into whichever visualization is active (`Sunburst`, `Treemap`, `CirclePacking`, or `Icicle`) with gentle interpolated transitions.
    * Style the foreground scanning HUD as a compact, centered translucent material card (`.ultraThinMaterial`, subtle border, \~65–75% opacity backdrop tint) displaying the progress ring, live files/bytes/speed/elapsed counters, and `Cancel Scan (Esc)` button so the growing visualization remains clearly visible underneath.
    * On `.done`, crossfade the overlay out (`0.2s easeOut`) and seamlessly swap to the full `ScanTree` without remounting the window or shifting the toolbar.
* **Acceptance Criteria**:
  * Scanning a drive visibly animates the background chart growing in real time while maintaining smooth 60Hz HUD telemetry and instant `Esc` cancellation.
* **Checks**:
  * `swift build --package-path mac-app`

---

## Phase 6 — Right-Pane Explorer Overhaul (`↑ Up`, Zero Horizontal Scroll, Middle Truncation)

**Phase Description**: Fix all right-pane usability and layout bugs across `Tree`, `List`, and `Icon` modes: add an explicit `↑ Up` + clickable ancestor breadcrumb header bar, eliminate horizontal scrolling of rows and clipped sizes, lock the `SIZE` column to its exact minimal width flush with its header, and add middle-truncation (`first…last`) + hover tooltips + a View truncation toggle (including isolated cell-only name scrolling).

**Phase Acceptance Criteria**:

* Double-clicking into any folder in `Tree`, `List`, or `Icon` mode always provides an obvious **`↑ Up`** button and clickable ancestor breadcrumb right at the top of the right pane.
* The right pane **never** horizontally scrolls the full row in `Tree`, `List`, or `Icon` mode; the `SIZE` column is **never** clipped or pushed offscreen at any window width (even when deeply indented in `Tree` mode).
* `SIZE` column header and right-aligned size values align cleanly and occupy only the minimal width required for the largest size string (re-measured live if the user toggles SI GB ↔ Binary GiB).
* Long filenames default to middle truncation (`first…last`), show full untruncated names on hover tooltip, and can be switched in the View menu / Preferences.

### Task 6.1: Right-Pane `↑ Up` & Clickable Ancestor Breadcrumb Header Bar

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/RightPaneHeaderBar.swift` docked directly at the top of the right pane (`height: 30 pt`, fixed height, zero jump) across all three modes (`Tree`, `List`, `Icon`):
    * Left: Explicit **`↑ Up`** button (`Image(systemName: "arrow.up")` + `"Up"`), enabled whenever `currentRootId != scanRootId`, disabled/dimmed at root. Bound to `Cmd+Up` / `Backspace`.
    * Center/Right: Compact clickable ancestor path breadcrumb (e.g., `Macintosh HD › … › Projects`, middle-truncated to fit) so the user can jump up 1 or multiple levels in a single click while always seeing their exact location.
* **Acceptance Criteria**:
  * Double-clicking a folder in `Tree`, `List`, or `Icon` enables `↑ Up` and updates the breadcrumb; clicking `↑ Up` or any ancestor navigates cleanly and updates both panes in sync.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 6.2: Zero-Horizontal-Scroll `Tree`/`List`/`Icon`, Minimal `SIZE` Column & Middle Truncation

* **What to Do**:
  * Update `mac-app/Sources/DiamondDisk/Views/FileListTableView.swift` (`List`), `Tree` (`NSOutlineView`), and `Icon` (`NSCollectionView` / `LazyVGrid`):
    * Disable horizontal scrolling on every enclosing `NSScrollView` (`hasHorizontalScroller = false`) and set `tableView.columnAutoresizingStyle = .firstColumnOnlyAutoresizingStyle`.
    * **Minimal `SIZE` Column:** Compute exact minimal width using `NSAttributedString` measurement of `"999.99 GB"` (or `"999.99 GiB"` when Binary units are enabled) in the table's monospaced font + `16 pt` padding (`~82–88 pt`). Lock `sizeColumn.minWidth = sizeWidth`, `sizeColumn.maxWidth = sizeWidth`, `sizeColumn.width = sizeWidth`, set `sizeColumn.headerCell.alignment = .right` so the `SIZE` header sits directly above the right-aligned numbers, and re-measure live whenever `@AppStorage("sizeUnitMode")` changes.
    * **`NAME` Column:** Configure `nameColumn.resizingMask = .autoresizingMask` with `minWidth = 120` so it automatically expands/contracts to fill 100% of remaining pane width without ever pushing `SIZE` offscreen (even when `Tree` mode disclosure indentation is deep).
    * **Truncation & View Config:** Add `@AppStorage("filenameTruncationMode")` supporting:
      * `.middle` (default — `NSLineBreakMode.byTruncatingMiddle`, `first…last`)
      * `.tail` (`byTruncatingTail`)
      * `.scrollName` (embeds only the filename text inside an isolated clipped horizontal scroll container within the `NAME` cell while `SIZE` stays 100% pinned). Expose this toggle in the **View** menu bar and Preferences.
    * **Icon Mode:** Enforce vertical-only scrolling with responsive grid columns, middle-truncated labels, monospaced sizes underneath, and full-filename hover tooltips.
    * **Hover Tooltip:** Set `cellView.toolTip = fullFilename` on every row/icon cell so hovering over any truncated filename displays the full untruncated name natively.
* **Acceptance Criteria**:
  * Resizing the split pane or window down to narrow widths smoothly shrinks only the `NAME` column (`first…last`), keeping `SIZE` 100% visible and right-aligned under its `SIZE` header across `List` and `Tree` modes.
  * Hovering over a long filename displays a native tooltip with the complete name.
* **Checks**:
  * `swift build --package-path mac-app`

---

## Phase 7 — "Marked for Trash" Rename & Single-Prompt TCC Permission Flow

**Phase Description**: Replace all "Collector" terminology with clear **"Marked for Trash"** / **"Trash Queue"** naming across both UI and Swift codebase, and eliminate annoying repeated macOS Documents/Downloads/Photos permission popups by presenting one upfront Full Disk Access prompt before scanning unprotected user/root targets.

**Phase Acceptance Criteria**:

* Zero occurrences of `"Collector"` remain in user-facing strings, Swift symbol names, tests, accessibility labels, or filenames.
* Starting a scan of `/` or `~` without Full Disk Access presents **one** clear upfront dialog explaining how to grant Full Disk Access once (noting macOS may prompt to reopen the app) to avoid repeated macOS folder prompts, with an option to continue with limited access and skip TCC-protected **descendant** folders cleanly (never skipping a folder the user explicitly picked as the target).

### Task 7.1: Rename "Collector" → "Marked for Trash" / "Trash Queue" (UI & Codebase)

* **What to Do**:
  * Rename files, types, methods, accessibility labels, and test suites across `mac-app/Sources/DiamondDisk/` and `mac-app/Tests/`:
    * `CollectorDrawerView.swift` → `TrashQueueDrawerView.swift`
    * `CollectorItem` → `TrashQueueItem`
    * `CollectorManager` / `DeletionManager` methods: `addToCollector` → `markForTrash`, `removeFromCollector` → `unmarkForTrash`, `collectorItems` → `markedForTrashItems`.
  * Update all UI strings:
    * Drawer header: **`MARKED FOR TRASH`** (`N items · X.XX GB`)
    * Collapsed dock pill / compact toolbar label: **`Trash Queue (N) · X.XX GB`**
    * Context menu & Menu Bar item (`Cmd+Backspace`): **`Mark for Trash`**
    * Primary drawer button: **`Move to Trash (X.XX GB)`**; secondary action: **`Delete Permanently…`**
    * Empty-state drop hint: **`Drag files here to mark for trash`**
* **Acceptance Criteria**:
  * `rg -i "collector" mac-app/` returns **0 matches**.
  * All existing safety stopper and deletion flow tests compile and pass under the new names.
* **Checks**:
  * `swift test --package-path mac-app`
  * `! rg -i "collector" mac-app/`

### Task 7.2: Upfront Single-Prompt Full Disk Access Guardrail (Eliminate TCC Popup Spam)

* **What to Do**:
  * Update `mac-app/Sources/DiamondDisk/Engine/PermissionManager.swift` and scan launch flow in `WorkspaceTabManager`:
    * Before launching a non-Admin scan, check if `hasFullDiskAccess == false` AND any target path is a strict ancestor of macOS TCC-protected folders (`~/Desktop`, `~/Documents`, `~/Downloads`, `~/Pictures/Photos Library.photoslibrary`, `~/Library/Calendars`, `~/Library/Contacts`, `~/Library/Mail`, `~/Library/Messages`, `~/Library/Reminders`, `~/Library/Safari`, or removable volumes under `/Volumes/`).
    * If so (and user hasn't checked *"Don't ask again for limited scans"*), present **one** clean sheet/alert before starting the Rust scanner:
      * **Title:** `"Avoid Repeated macOS Permission Popups"`
      * **Body:** `"Without Full Disk Access, macOS will ask separately for Documents, Downloads, Desktop, and Photos during the scan. Granting Full Disk Access once lets DiamondDisk scan everything smoothly now and in the future (macOS may prompt to reopen DiamondDisk)."`
      * **Primary Button:** `"Grant Full Disk Access"` (opens `x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles`, persists pending scan targets with a 5-minute TTL in `UserDefaults` in case macOS restarts the app, and polls live every 1s to auto-start if granted without restart).
      * **Secondary Button:** `"Scan with Limited Access"` (with default-checked option: `"Skip protected user folders to avoid system popups"` — which appends only **strict descendant** TCC-protected folders to `ScanConfig.exclude_paths` for that scan so explicitly-chosen targets like `~/Downloads` are never accidentally excluded, and surfaces skipped folders in the toolbar `⚠` popover as *"Skipped (Limited Access)"*).
* **Acceptance Criteria**:
  * Launching a scan of `/` without FDA shows the single upfront dialog; choosing "Skip protected user folders" completes the scan with **zero** cascading macOS Documents/Downloads/Photos popups and clearly lists skipped folders in the `⚠` popover.
  * Explicitly picking `~/Downloads` still scans `~/Downloads` without auto-excluding it.
  * Granting FDA eliminates the dialog permanently for all future scans.
* **Checks**:
  * `just bundle`
  * `just check`