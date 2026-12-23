# Planning 008: Cross-Platform UI Screen Parity (macOS, Windows, Linux)

## Purpose

Guarantee that every screen, visualization, shared chrome element, and user action on macOS (the source of truth) also exists as a real, interactive UI screen on **Windows** (`windows-app/DiamondDisk`) and **Linux** (`linux-app/src`), enforced automatically by a failing gate in **pre-commit**, **local CI**, and **GitHub Actions**.

A shared Rust API (`scanner-core`), C# P/Invoke wrapper (`ScannerNative.cs`), or Linux bridge (`linux-app/src/care.rs`) **never** counts as screen parity. All additions must preserve DiamondDisk's strict binary size ceilings (macOS < 4 MB, Linux < 8 MB), zero-network privacy guarantees, and zero new crates or NuGet packages.

## Context & Codebase Gaps Found

Auditing `windows-app`, `linux-app`, and `scanner-core` against macOS revealed five concrete gaps that must be closed for real feature parity:

1. **Windows UI Rendering & Missing Managed Care Client (`windows-app`):**
   - `MainWindow.xaml.cs` currently calls `Render()` on a 300 ms `DispatcherTimer` that clears and rebuilds `Body.Children` from scratch — which would destroy user typing, checkboxes, scroll positions, and 60 FPS Bubble Physics on any Care screen.
   - `DiamondDisk.Core` has raw P/Invoke declarations in `ScannerNative.cs`, but no managed async `CareClient.cs` (DTOs, `CancellationToken`, `care_task_poll_partial_json` streaming, GC-pinned `CareTrashCallback` delegate wired to Recycle Bin) and no `RustScannerEngine.WithNativeHandle<T>` for instant `ScanTree` reuse.
2. **Linux Synchronous Care Bridge (`linux-app`):**
   - `linux-app/src/care.rs` exposes blocking functions only. Calling them on `egui`'s UI thread would freeze the window. Linux needs a non-blocking `CareWorker<T>` runner (`std::thread` + `Arc<CareProgressTracker>` + `ctx.request_repaint()` + live partial streaming + cancel) and `Engine::tree_arc()` for `ScanTree` reuse.
3. **Cross-Platform Core Feature Gaps (`scanner-core`):**
   - `cleaner/leftovers.rs` currently scans only macOS (`#[cfg(target_os = "macos")]`) and returns an empty report on Windows and Linux. Windows (`C:\Windows.old`, stale `%LOCALAPPDATA%/*`, `%APPDATA%/*`) and Linux (stale `~/.local/share/*`, `~/.config/*`) need matching conservative leftover discovery and `is_safe_leftover_target` guards in `platform/safety.rs`.
   - `system/apps.rs` leaves `installed_ms` and `updated_ms` as `None` on Windows and Linux; Windows can populate them from Registry `InstallDate` + `InstallLocation` `mtime_ms`, and Linux from `.desktop` metadata.
4. **Bubble Physics Engine & Shared Chrome Missing on Windows and Linux:**
   - Neither Windows nor Linux has `Bubble Physics` (in Space Map or the analyzer visualization switcher), the collapsible left sidebar (`ANALYZE`, `CLEAN & OPTIMIZE`, `SYSTEM`, footer `Feedback`/`Support`/single bottom-left `Preferences`), the Sidebar Drive Dock (`DRIVES` + reclaimable bar), or the non-blocking Toast Overlay.
5. **Strict Enforcement Required:**
   - `scripts/check_screen_parity.py` must require **both** the exact navigation label and a real UI renderer symbol inside UI-only files (never matching comments or backend files).

## Design Philosophy

1. **macOS Sidebar Is the Source of Truth:** `scripts/check_screen_parity.py` dynamically parses `enum SidebarSection` (`CareStore.swift`) and `enum VisualizationKind` (`Preferences.swift`). Any new Mac-only screen fails CI immediately until added to `parity/screens.json` and implemented on Windows and Linux.
2. **UI-Only Verification (All Markers Required):** `parity/screens.json` excludes backend files (`linux-app/src/care.rs`, `linux-app/src/engine.rs`, `windows-app/DiamondDisk.Core/*`) and requires both the screen's display name and its UI renderer function/class in Windows and Linux UI sources.
3. **Same Names, Same Actions, OS-Native Details:** Screen names, groupings, and actions match macOS across all three apps; only OS mechanics differ (Trash vs Recycle Bin vs XDG Trash, Finder vs Explorer vs `xdg-open`, macOS bundle uninstall vs Windows uninstaller command vs Linux package-manager guidance).
4. **Zero New Dependencies:** Implement all Windows and Linux views using existing WinUI 3 (`Microsoft.UI.Xaml`) and `egui`/`eframe` primitives so binary sizes stay well under CI limits.

---

## Complete Mac Screen Parity Matrix

| Group | Screen / Element | Mac View / Enum | Core User Actions | OS Notes | Mac | Win | Linux |
| :--- | :--- | :--- | :--- | :--- | :---: | :---: | :---: |
| **ANALYZE** | **Volumes & Folders** | `HomeView` (`.volumes`) | Pick volume/folder, start/cancel/rescan, browse Tree/List/Icon, search, inspect, mark for Trash Queue, open tabs/recents | Drive letters on Windows, mount points on macOS/Linux | PASS | PARTIAL | PARTIAL |
| **ANALYZE** | **Space Map** | `SpaceMapScreen` (`.spaceMap`) | Pick source (Home or volume), Map Space / Rescan, click Bubble Physics canvas, reveal in file manager, view reclaimable badge | Finder / Explorer / `xdg-open` | PASS | PASS | PASS |
| **CLEAN & OPTIMIZE** | **Smart Scan** | `SmartScanView` (`.smartScan`) | Run combined scan (junk, large files, duplicates, apps, speed, protection), cancel, summary cards, jump, one-click Clean Safe Junk | — | PASS | PASS | PASS |
| **CLEAN & OPTIMIZE** | **Cleanup** | `CleanupView` (`.cleanup`) | Scan junk categories, toggle selections (`Review` unchecked), clean safe items to Trash/Recycle Bin, show permission guidance | Recycle Bin vs Trash | PASS | PASS | PASS |
| **CLEAN & OPTIMIZE** | **Large Files** | `LargeFilesView` (`.largeFiles`) | Inline threshold presets (`50 MB`–`2 GB`) + custom (`10`–`100,000` MB), live streaming banner + rows, cancel/rescan, filter type, sort Largest/Oldest with Modified Date column, reveal, move selected to Trash/Recycle Bin | Uses `fast_walk` + `care_task_poll_partial_json` | PASS | PASS | PASS |
| **CLEAN & OPTIMIZE** | **Duplicates** | `DuplicatesView` (`.duplicates`) | Scan exact duplicates (size -> partial hash -> SHA-256), Keep Newest / Keep Oldest, reveal, move selected to Trash/Recycle Bin | — | PASS | PASS | PASS |
| **CLEAN & OPTIMIZE** | **Advisor** | `AdvisorView` (`.advisor`) | Ask offline local advisor, review `safe`/`review`/`keep` suggestions, smart jump to relevant screen | 100% offline | PASS | PASS | PASS |
| **SYSTEM** | **Speed** | `SpeedView` (`.speed`) | List startup/login items with impact badge, toggle enabled/disabled, refresh | LaunchAgents / Run keys / XDG autostart | PASS | PASS | PASS |
| **SYSTEM** | **Applications** | `AppsView` (`.apps`) | Search, sort (Size/Name/Updated/Installed), view Installed/Updated dates & folder reconciliation, uninstall/move to Trash (or reason pill), **Leftovers & Migration** tab (Review-only, unchecked) | Uninstall cmd on Windows, package manager note on Linux, Trash bundle on macOS | PASS | PASS | PASS |
| **SYSTEM** | **Protection** | `ProtectionView` (`.protection`) | View offline security score, realtime/firewall/definitions notes, refresh | Gatekeeper / Defender / local checks | PASS | PASS | PASS |
| **FOOTER** | **Feedback** | `FeedbackView` (`.feedback`) | Select kind (`idea`/`bug`/`love`) + 1–5 rating, save locally offline | Local JSON save | PASS | PASS | PASS |
| **FOOTER** | **Support** | `SupportView` (`.support`) | View offline troubleshooting & version info, open allowlisted project URL (`diamond-disk`) | — | PASS | PASS | PASS |
| **VIZ** | **Sunburst** | `SunburstHost` | Drill down, hover, context menu, palette | — | PASS | PASS | PASS |
| **VIZ** | **Treemap** | `TreemapCanvasView` | Drill down, hover, context menu, palette | — | PASS | PASS | PASS |
| **VIZ** | **Circle Packing** | `CirclePackingCanvasView` | Drill down, hover, context menu, palette | — | PASS | PASS | PASS |
| **VIZ** | **Icicle** | `IcicleCanvasView` | Drill down, hover, context menu, palette | — | PASS | PASS | PASS |
| **VIZ** | **Bubble Physics** | `BubblePhysicsCanvasView` | Interactive spring bubbles, click to drill or reveal, reclaimable badges | Space Map and Analyzer split view | PASS | PASS | PASS |
| **CHROME** | **Trash Queue** | `TrashQueueDrawerView` | Mark items, review queued count/bytes, confirm & move to Trash / Recycle Bin | Shared across all 3 apps | PASS | PASS | PASS |
| **CHROME** | **Preferences** | `SettingsView` | Size units, delete action, exclusions, large-file threshold, theme, ambient background | Single bottom-left Settings icon | PASS | PASS | PASS |
| **CHROME** | **Sidebar Drive Dock** | `driveDock` | Top 3 drives with real `used/total` bar, click to open volume | Sidebar footer above Settings | PASS | PASS | PASS |
| **CHROME** | **Toast Overlay** | `ToastOverlayView` | Non-blocking success/error toast notifications | Auto-dismiss after 4 s | PASS | PASS | PASS |

---

## Phase 1: Automated Screen Parity Gate (`parity/` + CI)

### Phase 1 Goal & Acceptance Criteria
- Enforce that every macOS `SidebarSection`, `VisualizationKind`, and shared chrome element is checked against Windows and Linux UI sources in pre-commit, local CI, and GitHub Actions.

### Task 1.1: Hardened `parity/screens.json`, `scripts/check_screen_parity.py`, Pre-Commit & GitHub Actions Wiring
- **Description:** Maintain `parity/screens.json` (v2, requiring **all** listed markers per OS: both the exact UI label and the screen renderer symbol) and `scripts/check_screen_parity.py` (dynamically reading `SidebarSection` and `VisualizationKind` from Swift and excluding backend files). Wire into `scripts/ci_local.sh` (invoked by `scripts/pre-commit`) and `.github/workflows/ci.yml` (`screen-parity` job).
- **Target files:** `parity/screens.json`, `scripts/check_screen_parity.py`, `scripts/ci_local.sh`, `.github/workflows/ci.yml`.
- **Acceptance Criteria:**
  - `python3 scripts/check_screen_parity.py` exits `1` when any Mac screen/viz/chrome marker is missing on Windows or Linux, and `0` only when all rows are `PASS`.
  - Backend files (`linux-app/src/care.rs`, `windows-app/DiamondDisk.Core/*`) cannot satisfy any UI marker.
- **Checks:** `python3 scripts/check_screen_parity.py`

---

## Phase 2: Cross-Platform `scanner-core` Feature Parity (Windows & Linux)

### Phase 2 Goal & Acceptance Criteria
- Ensure Windows and Linux receive real, OS-appropriate data for Leftovers & Migration and App Installed/Updated timestamps rather than empty stubs.

### Task 2.1: Windows & Linux Leftovers Discovery + `is_safe_leftover_target` Guards
- **Description:** Extend `scanner-core/src/cleaner/leftovers.rs` and `scanner-core/src/platform/safety.rs`:
  - **Windows:** Detect `C:\Windows.old` (`kind: "migration"`, read-only/admin guidance on `Denied`) and stale (≥ 30 days, ≥ 5 MiB) folders in `%LOCALAPPDATA%\*` and `%APPDATA%\*` not matching any installed Registry app name/publisher or Windows/Microsoft/CLI allowlist.
  - **Linux:** Detect stale (≥ 30 days, ≥ 5 MiB) folders in `~/.local/share/*` and `~/.config/*` not matching any installed `.desktop` app or Linux desktop/runtime allowlist (`Trash`, `applications`, `icons`, `fonts`, `systemd`, `gtk-*`, `qt*`, `kde*`, `gnome*`, `dbus*`, `pulse`, `pipewire`, `diamonddisk`, etc.).
  - Extend `is_safe_leftover_target` in `platform/safety.rs` to permit only direct non-symlink children of those exact Windows/Linux leftover roots while blocking secret/system roots.
- **Target files:** `scanner-core/src/cleaner/leftovers.rs`, `scanner-core/src/platform/safety.rs`.
- **Acceptance Criteria:**
  - Unit tests verify Windows/Linux leftover normalization, recency guard, 5 MiB noise floor, and `is_safe_leftover_target` safety boundaries.
- **Checks:** `cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path scanner-core/Cargo.toml cleaner::leftovers && cargo test --manifest-path scanner-core/Cargo.toml platform::safety`

### Task 2.2: Populate Windows & Linux App Timestamps (`installed_ms` / `updated_ms`)
- **Description:** Populate `installed_ms` and `updated_ms` in `scanner-core/src/system/apps.rs`:
  - **Windows:** Parse Registry `InstallDate` (`YYYYMMDD`) into `installed_ms` (falling back to `InstallLocation` `birthtime_ms`) and `InstallLocation` `mtime_ms` into `updated_ms`.
  - **Linux:** Populate `installed_ms` / `updated_ms` from the `.desktop` file's `birthtime_ms` / `mtime_ms`.
- **Target files:** `scanner-core/src/system/apps.rs`.
- **Acceptance Criteria:**
  - Windows `YYYYMMDD` date parser handles valid dates and safely returns `None` on malformed strings; unit tests pass.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml system::apps`

---

## Phase 3: Windows UI Parity (`windows-app/DiamondDisk.Core` + `windows-app/DiamondDisk`)

### Phase 3 Goal & Acceptance Criteria
- Bring the WinUI 3 app to 100% parity with every macOS screen, visualization (`Bubble Physics`), and chrome element with zero `HttpClient`/`System.Net` references and all `DiamondDisk.Tests` passing.

### Task 3.1: Managed `CareClient.cs`, `BubblePhysicsLayout` & `RustScannerEngine.WithNativeHandle`
- **Description:** Build the shared Windows core groundwork in `windows-app/DiamondDisk.Core`:
  - Add `CareClient.cs` wrapping `ScannerNative.care_*` with typed `System.Text.Json` DTOs (matching all JSON payloads including `AppsInventoryDto` and `LeftoversReportDto`), `CancellationToken`-aware async polling, generation-gated `care_task_poll_partial_json` streaming, deterministic `care_task_free` / `scanner_free_string`, and a static GC-pinned `CareTrashCallback` wired to Windows Recycle Bin (`TrashQueue`).
  - Add `WithNativeHandle<T>(Func<IntPtr, T>)` on `RustScannerEngine.cs` so Space Map and Large Files safely reuse open `ScanTree`s.
  - Add deterministic `BubblePhysicsLayout` step/packing helper in `Layouts.cs` with unit tests in `CoreTests.cs` (zero-byte, finite bounds, no NaN).
- **Target files:** `windows-app/DiamondDisk.Core/CareClient.cs`, `windows-app/DiamondDisk.Core/RustScannerEngine.cs`, `windows-app/DiamondDisk.Core/Layouts.cs`, `windows-app/DiamondDisk.Tests/CoreTests.cs`.
- **Acceptance Criteria:**
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj` passes with new DTO deserialization and `BubblePhysicsLayout` tests.
  - Zero `System.Net` or `HttpClient` usages.
- **Checks:** `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj`

### Task 3.2: Windows Unified Sidebar Shell, Drive Dock, Toast Overlay & Non-Destructive View Switching
- **Description:** Refactor `MainWindow.xaml` and `MainWindow.xaml.cs`:
  - Add the collapsible left sidebar (`ANALYZE`: `Volumes & Folders`, `Space Map`; `CLEAN & OPTIMIZE`: `Smart Scan`, `Cleanup`, `Large Files`, `Duplicates`, `Advisor`; `SYSTEM`: `Speed`, `Applications`, `Protection`; `DRIVES` dock (`BuildDriveDock`); footer `Feedback`, `Support`, and single bottom-left `Preferences` gear button).
  - Add `ShowToast` non-blocking toast overlay in `MainWindow.xaml`.
  - Fix the 300 ms `DispatcherTimer` so it **only** refreshes active scan-tab progress/volumes and never clears/rebuilds active Care screen controls.
  - Add `"Bubble Physics"` to the `View` visualization menu and analyzer viz switcher (`BubblePhysicsView`).
- **Target files:** `windows-app/DiamondDisk/MainWindow.xaml`, `windows-app/DiamondDisk/MainWindow.xaml.cs`, `windows-app/DiamondDisk/Views/BubblePhysicsView.cs`.
- **Acceptance Criteria:**
  - Switching sidebar screens preserves state and never wipes inputs on timer ticks.
  - `Bubble Physics` renders interactively in the analyzer visualization switcher.
- **Checks:** `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

### Task 3.3: Windows Analyze & Clean Screens (`SpaceMapView`, `SmartScanView`, `CleanupView`, `LargeFilesView`, `DuplicatesView`, `AdvisorView`)
- **Description:** Implement dedicated WinUI views under `windows-app/DiamondDisk/Views/` backed by `CareClient.cs`:
  - `SpaceMapView`: source picker (`Home` or drives), `Map Space` / `Rescan`, interactive `BubblePhysicsView`, reveal in Explorer, reclaimable badges.
  - `SmartScanView`: combined scan, cancel, summary cards jumping to each section, one-click clean safe items.
  - `CleanupView`: scan categories, checkboxes (`Review` unchecked), clean selected to Recycle Bin, permission guidance.
  - `LargeFilesView`: inline threshold presets (`50 MB`–`2 GB`) + custom MB (`10`–`100,000`), live streaming banner + rows, cancel/rescan, type filters, `Largest` / `Oldest` sort with aligned `Modified` / `Reveal` / `Size` columns, move selected to Recycle Bin.
  - `DuplicatesView`: scan exact duplicates, keep newest/oldest auto-select, reveal, move selected to Recycle Bin.
  - `AdvisorView`: offline question input, `safe` / `review` / `keep` suggestion cards, jump to screen.
- **Target files:** `windows-app/DiamondDisk/Views/SpaceMapView.cs`, `windows-app/DiamondDisk/Views/SmartScanView.cs`, `windows-app/DiamondDisk/Views/CleanupView.cs`, `windows-app/DiamondDisk/Views/LargeFilesView.cs`, `windows-app/DiamondDisk/Views/DuplicatesView.cs`, `windows-app/DiamondDisk/Views/AdvisorView.cs`.
- **Acceptance Criteria:**
  - Every action matches the macOS matrix using Recycle Bin semantics and Explorer reveal.
  - `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64` succeeds cleanly.
- **Checks:** `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

### Task 3.4: Windows System & Footer Screens (`SpeedView`, `AppsView`, `ProtectionView`, `FeedbackView`, `SupportView`)
- **Description:** Implement the remaining WinUI views under `windows-app/DiamondDisk/Views/`:
  - `SpeedView`: startup items with impact badge, enable/disable toggle, refresh.
  - `AppsView`: **Installed Apps** | **Leftovers & Migration** tabs, search, icon-led sort (`Size`, `Name`, `Updated`, `Installed`), fixed-width aligned columns (`Dates`, `Size`, `Reveal`, `Action` with uninstaller launch or `Protected` pill), unchecked `Review` leftovers moving to Recycle Bin.
  - `ProtectionView`: offline Defender/security score, realtime/firewall/definitions notes, refresh.
  - `FeedbackView` & `SupportView`: local offline feedback save, allowlisted `mailto:` / external links, app version & troubleshooting.
- **Target files:** `windows-app/DiamondDisk/Views/SpeedView.cs`, `windows-app/DiamondDisk/Views/AppsView.cs`, `windows-app/DiamondDisk/Views/ProtectionView.cs`, `windows-app/DiamondDisk/Views/FeedbackView.cs`, `windows-app/DiamondDisk/Views/SupportView.cs`.
- **Acceptance Criteria:**
  - `python3 scripts/check_screen_parity.py` reports `PASS` for every Windows row.
  - `dotnet build` and `dotnet test` pass with zero `System.Net` / `HttpClient` references.
- **Checks:** `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64 && dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj`

---

## Phase 4: Linux UI Parity (`linux-app/src`)

### Phase 4 Goal & Acceptance Criteria
- Bring the `egui`/`eframe` Linux app to 100% parity with every macOS screen, visualization (`Bubble Physics`), and chrome element while keeping the release binary < 8 MB, zero new crates, and zero forbidden libraries (`libgtk`/`libcurl`/`libssl`/`libcrypto`).

### Task 4.1: Non-Blocking `CareWorker` Runner, `Engine::tree_arc()` & `BubblePhysics` Layout (`linux-app`)
- **Description:** Build the shared Linux groundwork:
  - Upgrade `linux-app/src/care.rs` with a non-blocking `CareWorker<T>` (spawns `std::thread` with `Arc<CareProgressTracker>`, `Arc<Mutex<Option<T>>>`, optional `poll_partial_json` live snapshot, cancel handle, and `egui::Context::request_repaint()`) so no scan ever blocks the UI thread.
  - Add `Engine::tree_arc()` in `linux-app/src/engine.rs` for instant `ScanTree` reuse in Space Map and Large Files.
  - Add deterministic `BubblePhysics` simulation/layout helpers in `linux-app/src/layout.rs` with unit tests in `linux-app/src/viz.rs` (zero-byte, finite coordinates, no NaN).
- **Target files:** `linux-app/src/care.rs`, `linux-app/src/engine.rs`, `linux-app/src/layout.rs`, `linux-app/src/viz.rs`.
- **Acceptance Criteria:**
  - `cargo test --manifest-path linux-app/Cargo.toml` passes including new `BubblePhysics` layout tests.
  - Zero new dependencies added to `linux-app/Cargo.toml`.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings && cargo test --manifest-path linux-app/Cargo.toml`

### Task 4.2: Linux Unified Sidebar Shell, Drive Dock, Toast Overlay & `Bubble Physics` Visualizer
- **Description:** Refactor `linux-app/src/app.rs` and create `linux-app/src/ui/mod.rs` + `linux-app/src/ui/bubble_physics.rs`:
  - Add the collapsible left sidebar (`ANALYZE`: `Volumes & Folders`, `Space Map`; `CLEAN & OPTIMIZE`: `Smart Scan`, `Cleanup`, `Large Files`, `Duplicates`, `Advisor`; `SYSTEM`: `Speed`, `Applications`, `Protection`; `DRIVES` dock `render_drive_dock`; footer `Feedback`, `Support`, and single bottom-left `Preferences` gear button).
  - Add `render_toasts` non-blocking toast overlay and wire `render_bubble_physics` into the analyzer visualization switcher (`"Bubble Physics"`).
- **Target files:** `linux-app/src/app.rs`, `linux-app/src/ui/mod.rs`, `linux-app/src/ui/bubble_physics.rs`.
- **Acceptance Criteria:**
  - All sidebar groups, drive dock, toasts, and `Bubble Physics` render cleanly without regressions to existing analyzer tabs or XDG Trash Queue.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings`

### Task 4.3: Linux Analyze & Clean Screens (`space_map`, `smart_scan`, `cleanup`, `large_files`, `duplicates`, `advisor`)
- **Description:** Implement dedicated `egui` UI modules under `linux-app/src/ui/`:
  - `space_map.rs` (`render_space_map`), `smart_scan.rs` (`render_smart_scan`), `cleanup.rs` (`render_cleanup`), `large_files.rs` (`render_large_files` with inline `50 MB`–`2 GB` + custom MB threshold, live streaming banner, `Largest`/`Oldest` sort, Modified Date column), `duplicates.rs` (`render_duplicates`), and `advisor.rs` (`render_advisor`).
  - Route deletions through XDG Trash (`linux-app/src/trash.rs`) and file reveal through `open::that_detached` on the parent directory.
- **Target files:** `linux-app/src/ui/space_map.rs`, `linux-app/src/ui/smart_scan.rs`, `linux-app/src/ui/cleanup.rs`, `linux-app/src/ui/large_files.rs`, `linux-app/src/ui/duplicates.rs`, `linux-app/src/ui/advisor.rs`.
- **Acceptance Criteria:**
  - Every action matches the macOS matrix with non-blocking scans and cancel support.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings && cargo test --manifest-path linux-app/Cargo.toml`

### Task 4.4: Linux System & Footer Screens (`speed`, `apps`, `protection`, `feedback`, `support`)
- **Description:** Implement the remaining `egui` UI modules under `linux-app/src/ui/`:
  - `speed.rs` (`render_speed`), `apps.rs` (`render_apps` with **Installed Apps** | **Leftovers & Migration** tabs, search, sort by Size/Name/Updated/Installed, aligned columns, `System` / `Package Manager` pill, and unchecked `Review` leftovers moving to XDG Trash), `protection.rs` (`render_protection`), `feedback.rs` (`render_feedback`), and `support.rs` (`render_support`).
- **Target files:** `linux-app/src/ui/speed.rs`, `linux-app/src/ui/apps.rs`, `linux-app/src/ui/protection.rs`, `linux-app/src/ui/feedback.rs`, `linux-app/src/ui/support.rs`.
- **Acceptance Criteria:**
  - `python3 scripts/check_screen_parity.py` reports `PASS` for every macOS, Windows, and Linux row (exit code `0`).
  - Linux release binary stays < 8 MB with zero forbidden dynamic libraries.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings && cargo test --manifest-path linux-app/Cargo.toml && python3 scripts/check_screen_parity.py`
