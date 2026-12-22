# Planning 007: Fast Kernel Walker Everywhere, Applications Polish & Reconciliation, Migration Leftovers, and Streaming Large Files

## Purpose

Resolve the UI polish defects observed in the macOS **Applications** and **Large Files** screens, remove duplicate Settings chrome, add **First Installed vs Last Updated** timestamps and **folder-vs-app size reconciliation**, introduce **Migration & Orphaned App Leftovers** discovery, and unify DiamondDisk's care scanners onto a **shared zero-arena kernel-speed parallel walker** (`getattrlistbulk` / `getdents64` / `FindFirstFileExW`) with live progressive streaming and an inline threshold picker in **Large Files**.

All changes preserve DiamondDisk's core constraints: minimal native binary size (zero new crates, zero `serde`/`serde_json` in `scanner-core`), minimal RAM footprint (< 4 MB peak for care walks; 24-byte `FileNode` untouched), maximum kernel-level scan speed, and 100% offline privacy (zero network libraries).

## Context & Root Causes

| Issue Observed | Exact Root Cause in Code |
| :--- | :--- |
| **"Sort" text wraps vertically (`Sor\nt`)** in `AppsView` and `LargeFilesView` | `Picker("Sort", ...)` placed inside an `HStack` next to an unbounded `TextField` / narrow frame without `.labelsHidden()`, `.fixedSize()`, or a sort icon (`AppsView.swift`, `LargeFilesView.swift`). |
| **Size & Reveal columns shift horizontally** on rows without `Move to Trash` | Trailing `HStack` omits the button completely when `!app.canUninstall` instead of reserving a fixed-width action column (`AppsView.swift`). |
| **Duplicate Settings gear icon** (top-right and bottom-left) | `WorkspaceTabBar.swift` (lines 35–45) still renders the legacy top-right gear button after `AppSidebarView.swift` added the sidebar footer gear button. |
| **Missing "First Installed" vs "Last Updated" dates** | `scanner-core/src/system/apps.rs` only populates `installed_ms` from `app_path` `birthtime_ms` and leaves `last_used_ms: None` without computing `updated_ms` or an explicit `uninstall_reason`. |
| **Slow sequential app sizing & no `/Applications` folder reconciliation** | `apps.rs` sizes every `.app` sequentially with single-threaded `std::fs::read_dir` + `symlink_metadata` (capped at `100_000` entries), skips `Utilities`, and never compares summed app sizes against actual `/Applications` + `~/Applications` folder totals. |
| **No discovery of old-machine migration / orphaned app leftovers** | No scanner currently inspects `~/Library/Application Support`, `~/Library/Containers`, `~/Library/Group Containers`, `~/Library/Saved Application State`, `/Users/Deleted Users`, or `/Previous System*` for space-meaningful items unlinked from installed apps. |
| **Large Files scan is slow, blank while scanning, and locks threshold to 500 MB** | 1. `CareEngine.findLargeFiles` always passes `nil` for `scan_handle`, and `ScannerEngineProtocol` does not expose a thread-safe native handle closure to reuse an open `ScanTree`.<br>2. `walk_large_files` in `scanner-core/src/large_files.rs` (as well as `cleaner/scan.rs` and `apps.rs`) uses single-threaded `std::fs::read_dir` + `symlink_metadata` instead of `scanner-core`'s kernel `platform::scan_directory` (`getattrlistbulk` / `getdents64` / `FindFirstFileExW`) in a work-stealing pool.<br>3. `CareProgress` has no generation-gated partial-results channel, and `LargeFilesView.swift` hides progress/Cancel as soon as `largeFiles != nil`.<br>4. `LargeFilesView.swift` has no inline size-threshold picker (`50 MB`–`2 GB` / custom) and no modified-date column when sorting by `Oldest`. |

## Design Philosophy

1. **Zero-Arena Kernel Walker (`fast_walk.rs`), Not Full `ThreadArena` Allocation:** `pool::run_scan` allocates a full 24-byte-per-node `ThreadArena` (~150 MB for 5M files) because the main Space Map needs the entire tree in RAM. Care scanners (Large Files, Junk Scan, Space Summary, App Bundle Sizing, Folder Reconciliation, Leftovers) only need aggregate bytes or top-N matches. Building a shared, zero-arena parallel work-stealing walker directly on `platform::scan_directory` (`getattrlistbulk` / `getdents64` / `FindFirstFileExW`) + `crossbeam-deque` achieves full multi-core kernel throughput at **< 4 MB peak RAM** and enables live streaming without waiting for an arena merge.
2. **Reuse Active `ScanTree` Safely First:** When an open, completed `ScanTabSession` already covers `/` or `~`, Large Files queries that `ScanTree` in < 100 ms via a lock-scoped `withNativeHandle` closure that synchronously clones `Arc<RwLock<Option<ScanTree>>>` (zero use-after-free risk if the tab closes mid-query).
3. **Zero Layout Jumps:** Data rows across `AppsView`, Leftovers, and `LargeFilesView` use fixed-width trailing columns (`Date`, `Size`, `Reveal`, `Action`) aligned to a subtle column header strip so values never shift horizontally.
4. **Conservative Leftover Safety:** Orphaned/migration leftovers are **always** marked `Review` (never pre-selected, never auto-deleted), protected against false positives via Apple TeamID/group-container prefix normalization, a 30-day recency guard, a 5 MB noise floor (skipping tiny noisy `.plist` files), and a strict system/CLI/vendor allowlist. Removal always moves to system Trash / Recycle Bin via validated paths.
5. **Honest Numbers & Same-Metric Reconciliation:** Both `sum_app_bytes` and `folder_total_bytes` are measured with the exact same `fast_walk` allocated-bytes metric (matching APFS disk usage and DiamondDisk's main scanner), and any delta > 50 MiB breaks down *why* (`Utilities`, non-app folders/files, or permission-denied items).

---

## Phase 1: Shared Zero-Arena Parallel Kernel Walker (`scanner-core`)

### Phase 1 Goal & Acceptance Criteria
- Establish one reusable, low-RAM (< 4 MB), multi-core kernel directory walker (`scanner-core/src/fast_walk.rs`) built on `platform::scan_directory` + `crossbeam-deque` that powers Large Files, App Bundle Sizing + Folder Reconciliation, Leftovers Sizing, and non-freshness Junk/Space walks.
- All unit tests pass with zero clippy warnings and zero new crate dependencies.

### Task 1.1: Implement `scanner-core/src/fast_walk.rs` (Zero-Arena Work-Stealing Kernel Walker)
- **Description:** Create `scanner-core/src/fast_walk.rs` and expose it from `scanner-core/src/lib.rs`:
  - Build a lightweight work-stealing worker pool (`crossbeam_deque::{Injector, Stealer, Worker}`, capped at `min(num_cpus, 8)` threads) where each worker owns a single reusable `platform::ScanScratch` (64 KiB `getattrlistbulk` buffer on macOS, `getdents64` on Linux, `FindFirstFileExW` on Windows).
  - Support a caller-supplied directory filter (`should_descend(path: &[u8], name: &[u8], depth: u32) -> bool`), entry visitor (`on_file(parent: &[u8], entry: &platform::DirEntry<'_>, depth: u32)`), cancellation (`Arc<AtomicBool>` / `&CareProgressTracker`), optional entry cap, optional `MountPolicy` same-device guard (never crossing into `/Volumes` or synthetic mounts during root walks), and `permission_denied` counter.
  - Skip symlinks (`FLAG_SYMLINK`) and virtual/cloud-only placeholders (`FLAG_VIRTUAL`) unconditionally, and avoid per-file `lstat` calls during traversal (use `DirEntry.alloc_bytes`, `DirEntry.flags`, `DirEntry.file_id`, and `DirEntry.link_count` straight from the bulk syscall).
  - **Hardlink Deduplication:** When `entry.link_count > 1` and `entry.file_id != 0`, deduplicate by `file_id` (via a lightweight shared `Mutex<FxHashSet<u64>>` only touched when `link_count > 1`, so zero lock contention on normal files) so bundles like Xcode, Homebrew, or Python frameworks are never over-counted 2–3×.
  - Provide two convenience wrappers on top of the walker:
    1. `fast_dir_stats(root: &Path, cancel: &AtomicBool, cap: usize) -> (u64, u64, bool)` returning `(alloc_bytes, file_count, permission_denied)` in parallel.
    2. `fast_walk_roots(roots: &[PathBuf], opts: FastWalkOpts, should_descend, on_file)` for streaming scans like Large Files.
- **Target files:** `scanner-core/src/fast_walk.rs`, `scanner-core/src/lib.rs`.
- **Acceptance Criteria:**
  - `fast_dir_stats` accurately sums file sizes in nested temp directories, deduplicates hardlinks (`link_count > 1`), skips symlinks (no symlink loops) and virtual placeholders, respects `cancel`, and reports `permission_denied` cleanly.
  - Zero `ThreadArena` allocation; peak heap memory stays bounded regardless of directory tree size.
  - Compiles cleanly on macOS, Linux, and Windows targets via `platform::scan_directory`.
- **Checks:** `cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path scanner-core/Cargo.toml fast_walk::`

### Task 1.2: Upgrade `cleaner/scan.rs`, `space_summary.rs` & `duplicates.rs` to Use `fast_walk`
- **Description:** Accelerate all remaining care scanners that currently use single-threaded `std::fs::read_dir` + `symlink_metadata` so **every** disk-walking feature in DiamondDisk shares the same kernel-speed `fast_walk` engine:
  - In `scanner-core/src/cleaner/scan.rs` and `scanner-core/src/cleaner/bin.rs`: for cache definitions with `keep_newer_than_ms.is_none()` and empty exclusion sets (plus `~/.Trash` subfolder sizing in `bin.rs`), measure root sizes via `fast_walk::fast_dir_stats` instead of single-threaded `read_dir` + `symlink_metadata` (keep the existing freshness-aware path only for 24h temp rules that require `mtime`/`birthtime`). Update `measure_root_respects_exclusions_and_symlinks` for APFS block-allocated sizes (`alloc_bytes` ≥ logical size while strictly excluding `keep_me` and symlink targets).
  - In `scanner-core/src/space_summary.rs`: when no `ScanTree` is passed (or when `from_tree` cannot match `root_override` to the tree root), measure each top-level home/root folder using `fast_walk::fast_dir_stats` so Space Map opens rapidly even before a full disk scan; also ensure `from_tree` only returns children of `root` (never silently returning `/` children when `root` is `~`).
  - In `scanner-core/src/duplicates.rs`: upgrade Stage 1 (`find_duplicates_in`) from single-threaded `std::fs::read_dir` to `fast_walk::fast_walk_roots` (skipping symlinks, `is_skip_dir`, `is_package_dir`, and entries with `alloc_bytes == 0` or `alloc_bytes < min_sz / 2`), calling `symlink_metadata` + `is_cloud_placeholder` only on files above `min_sz / 2` before bucketing by exact logical `st_size` and `(dev, ino)` dedup.
- **Target files:** `scanner-core/src/cleaner/scan.rs`, `scanner-core/src/cleaner/bin.rs`, `scanner-core/src/space_summary.rs`, `scanner-core/src/duplicates.rs`.
- **Acceptance Criteria:**
  - Junk scan, standalone Space Summary, and Duplicates Stage 1 produce identical classifications/groups while running multi-threaded via `getattrlistbulk` / `getdents64` / `FindFirstFileExW`.
  - 24h freshness rules (`keep_newer_than_ms`) continue to protect recent temp files, and `duplicates.rs` continues to skip cloud placeholders, packages, and hardlinks.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml cleaner:: && cargo test --manifest-path scanner-core/Cargo.toml space_summary:: && cargo test --manifest-path scanner-core/Cargo.toml duplicates::`

---

## Phase 2: Chrome & Applications Screen Layout Polish (`mac-app`)

### Phase 2 Goal & Acceptance Criteria
- Eliminate duplicate Settings chrome, fix broken `"Sor\nt"` wrapping in both `AppsView` and `LargeFilesView`, and lock every row column to fixed horizontal coordinates so zero layout jump occurs.

### Task 2.1: Remove Duplicate Settings Gear Icon from `WorkspaceTabBar`
- **Description:** Remove the trailing divider and `gearshape` button from `mac-app/Sources/DiamondDisk/Views/WorkspaceTabBar.swift` (lines 35–45) so **only one** Settings icon exists in the bottom-left sidebar footer (`AppSidebarView.swift`). Preserve `Cmd+,` shortcut and the `Settings` menu item.
- **Target files:** `mac-app/Sources/DiamondDisk/Views/WorkspaceTabBar.swift`.
- **Acceptance Criteria:**
  - Only one Settings gear button appears in the main window (bottom-left of `AppSidebarView`).
  - `Cmd+,` still opens Preferences.
- **Checks:** `swift build --package-path mac-app`

### Task 2.2: Compact Icon-Led Sort Controls & Fixed-Width Columns in `AppsView`
- **Description:** Refactor the toolbar and row layout in `mac-app/Sources/DiamondDisk/Views/AppsView.swift`:
  - Replace `Picker("Sort", ...)` with a compact leading `Image(systemName: "arrow.up.arrow.down")` icon (with `.help("Sort applications")`) + `.labelsHidden()` segmented `Picker` wrapped in `.fixedSize(horizontal: true, vertical: false)`. Include `Size`, `Name`, `Updated`, and `Installed` sort options.
  - Lock trailing columns to strict fixed widths with a matching subtle column header strip above the list:
    - **App Info (flexible):** app icon + name + version/publisher.
    - **Installed / Updated (`width: 126, alignment: .trailing`):** compact two-line or single-line muted dates (e.g., `Upd. 3d ago` / `Inst. 2023`, with full exact timestamps in `.help(...)` tooltip).
    - **Size (`width: 84, alignment: .trailing`):** monospaced digits.
    - **Reveal (`width: 28, alignment: .center`):** folder icon button (or invisible `Color.clear` spacer of width 28 when no path).
    - **Action (`width: 112, alignment: .trailing`):** `Move to Trash` button when `canUninstall`, otherwise a concise muted 1–2 word capsule pill explaining why (`System`, `Protected`, `Read-only`).
- **Target files:** `mac-app/Sources/DiamondDisk/Views/AppsView.swift`.
- **Acceptance Criteria:**
  - Sort control never wraps vertically even at minimum window width (`860pt`).
  - Size text, reveal icon, and action column align on the exact same vertical rulers on every row regardless of `canUninstall`.
- **Checks:** `swift build --package-path mac-app`

---

## Phase 3: App Timestamps, Parallel Sizing & Folder Reconciliation (`scanner-core` + Frontends)

### Phase 3 Goal & Acceptance Criteria
- Populate accurate `installed_ms`, `updated_ms`, and `uninstall_reason` on every app; size app bundles in parallel via `fast_walk`; reconcile summed app bytes against `/Applications` + `~/Applications` folder totals using the same allocated-bytes metric; and keep all platform bindings in sync.

### Task 3.1: Parallel App Sizing, `installed_ms` / `updated_ms` / `uninstall_reason`, and `/Applications` Folder Reconciliation (`scanner-core`)
- **Description:** Upgrade `scanner-core/src/system/apps.rs` and `scanner-core/src/care_ffi.rs`:
  - Add fields to `InstalledApp`: `pub updated_ms: Option<u64>` and `pub uninstall_reason: Option<&'static str>` (`Some("system")` for `com.apple.*` / `/System/`, `Some("protected")` for read-only/unowned/non-removable locations, `None` when `can_uninstall == true`).
  - On macOS:
    - `installed_ms`: earliest reliable non-zero `birthtime_ms` across `app_path` and `Contents/_MASReceipt/receipt` (where present).
    - `updated_ms`: latest `mtime_ms` across `app_path`, `Contents/Info.plist`, and `Contents/MacOS` (2–3 fast `lstat` calls).
    - Replace sequential `fast_dir_size(&app_path, 100_000)` with `fast_walk::fast_dir_stats(&app_path, cancel, 1_000_000)` so large suites (Xcode, Adobe) are never truncated at 100k entries, hardlinks are deduplicated, and sizing runs multi-threaded at `getattrlistbulk` speed.
    - Check `symlink_metadata(&app_path)` before sizing: if an `.app` entry in `/Applications` is a symlink (e.g., Homebrew Cask or Steam alias), do not add its external target's bytes into `sum_app_bytes` (prevents `sum_app_bytes > folder_total_bytes` since `folder_total_bytes` skips symlinks).
  - Introduce `AppsInventory` returned by `list_installed_apps(progress)` and serialized by `care_start_apps_list`:
    - `apps`: array of `InstalledApp` (with `installed`, `updated`, `uninstallReason`)
    - `sum_app_bytes`: sum of discovered `InstalledApp.size`
    - `folder_total_bytes`: actual `fast_walk::fast_dir_stats` total of `/Applications` + `~/Applications` (same allocated-bytes metric, non-symlink, deduped)
    - `utilities_bytes`: size of `/Applications/Utilities` (when present)
    - `unaccounted_bytes`: `folder_total_bytes.saturating_sub(sum_app_bytes)`
    - `other_bytes`: `unaccounted_bytes.saturating_sub(utilities_bytes)`
    - `permission_denied`: `bool` if any `/Applications` or `~/Applications` subtree returned `EACCES`/`EPERM`.
  - Keep Windows and Linux `list_platform_apps` returning `AppsInventory` (`folder_total_bytes: None` on OSes where apps are registry/package-based rather than a single folder).
- **Target files:** `scanner-core/src/system/apps.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - `installed_ms`, `updated_ms`, and `uninstall_reason` are populated and serialized to JSON (`installed`, `updated`, `uninstallReason`).
  - `sum_app_bytes` and `folder_total_bytes` use the exact same `fast_walk` metric; unit tests verify reconciliation math (`folder_total_bytes == sum_app_bytes + utilities_bytes + other_bytes` when `folder_total_bytes >= sum_app_bytes`).
  - Non-removable apps carry `"system"` or `"protected"` reason codes.
- **Checks:** `cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path scanner-core/Cargo.toml system::apps`

### Task 3.2: Wire `AppsInventory`, Timestamps & Reconciliation Banner into `mac-app`, Windows & Linux Bindings
- **Description:** Update the `care_start_apps_list` consumers across frontends so the upgraded `AppsInventory` JSON payload decodes cleanly everywhere:
  - `mac-app`: Update `InstalledAppDTO` (`updated: UInt64?`, `uninstallReason: String?`), add `AppsInventoryDTO`, update `CareEngine.listApps()` and `CareStore` (`appsInventory`, keeping `apps` convenience accessor, storing `appsTask` so repeated Refresh cancels any in-flight scan cleanly, plus `removeInstalledApp(id:)` which removes the app and atomically decrements `sumAppBytes` and `folderTotalBytes` so the header stays accurate immediately after trashing an app).
  - In `AppsView.swift` header: display `84 apps · 42.1 GB in apps` when `folderTotalBytes == nil` or `|folderTotalBytes - sumAppBytes| <= 50 MiB`; otherwise display `84 apps · 42.1 GB in apps · 46.8 GB folder total (4.7 GB other)` with an info popover/tooltip breaking down `Utilities`, non-`.app` folders/files, and any permission-denied note.
  - Render `Installed` / `Updated` dates in the aligned date column and map `uninstallReason` (`"system"` -> `"System"`, `"protected"` -> `"Protected"`, default -> `"Read-only"`).
  - Update `linux-app/src/care.rs` (`load_apps` return type `Vec<InstalledApp>` → `AppsInventory`, plus `run_leftovers_scan` / `run_trash_leftovers` wrappers in Phase 4) and `windows-app/DiamondDisk.Core/ScannerNative.cs` to reflect the `AppsInventory` object shape.
- **Target files:** `mac-app/Sources/DiamondDisk/Engine/CareEngine.swift`, `mac-app/Sources/DiamondDisk/State/CareStore.swift`, `mac-app/Sources/DiamondDisk/Views/AppsView.swift`, `linux-app/src/care.rs`, `windows-app/DiamondDisk.Core/ScannerNative.cs`.
- **Acceptance Criteria:**
  - `AppsView` decodes `AppsInventoryDTO` cleanly, displays honest folder-vs-apps reconciliation when delta > 50 MiB, and shows exact `System`/`Protected` pills and `Inst.`/`Upd.` dates.
  - All Swift tests pass with zero warnings.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

---

## Phase 4: Migration & Orphaned App Leftovers Finder (`scanner-core` + `mac-app`)

### Phase 4 Goal & Acceptance Criteria
- Discover old-machine migration remnants and space-meaningful orphaned app data conservatively (zero false positives on Apple/active/sandboxed apps, ≥ 5 MB noise floor, 30-day recency guard), surface them in an aligned **Leftovers & Migration** tab inside `AppsView`, and trash selected items safely with explicit path validation and graceful permission handling.

### Task 4.1: Conservative Leftovers & Migration Engine (`scanner-core/src/cleaner/leftovers.rs`) + Safe Trash FFI
- **Description:** Create `scanner-core/src/cleaner/leftovers.rs` and wire FFI in `care_ffi.rs` + `platform/safety.rs`:
  - **Installed App Fingerprint Set:** Collect normalized `CFBundleIdentifier`, `CFBundleName`, `CFBundleDisplayName`, `.app` stem, and reverse-DNS vendor/product tokens from `/Applications`, `~/Applications`, `/System/Applications`, and `/System/Library/CoreServices`.
  - **Target Locations (non-symlink, measured in parallel via `fast_walk::fast_dir_stats`, tracking `permission_denied`):**
    - **Migration Remnants (`kind: "migration"`):** `/Users/Deleted Users/*`, `/Previous System*`, `/Recovered Items*` (macOS); `C:\Windows.old` read-only informational notice on Windows.
    - **Orphaned App Support / Containers / Group Containers / Saved State (`kind: "orphaned-data" | "orphaned-container" | "orphaned-state"`):** `~/Library/Application Support/*`, `~/Library/Containers/*`, `~/Library/Group Containers/*`, `~/Library/Saved Application State/*.savedState`.
  - **False-Positive Defenses (all required):**
    1. **Noise Floor:** Skip orphaned `~/Library/*` entries smaller than **5 MiB** (avoids spamming hundreds of tiny 4 KB `.plist` files and cache stubs; migration remnants show down to 1 MiB).
    2. **30-Day Recency Guard (Container-Aware):** Skip any `~/Library/*` entry whose `mtime_ms` (and for `~/Library/Containers/<dir>`, `max(dir mtime, dir/Data mtime)`) is within the last **30 days** (protects active sandboxed apps, background agents, CLI tools, and extensions whose outer container dir `mtime` rarely updates).
    3. **Container Metadata, TeamID & Group Normalization:** For `~/Library/Containers/<dir>`, read `MCMMetadataIdentifier` from `.com.apple.containermanagerd.metadata.plist` via `system::plist::read_plist_keys` when present so UUID-named containers resolve to their real `CFBundleIdentifier`. Strip leading `group.` and leading 10-character Apple TeamID prefixes (`^[A-Z0-9]{10}\.`), strip common extension suffixes (`.widget`, `.helper`, `.extension`, `.shareextension`, `.quicklook`), and match prefix/base bundle IDs against installed fingerprints so sandboxed suites (Microsoft Office, 1Password, Slack, Chrome, etc.) are never falsely flagged.
    4. **Hard Never-Flag Allowlist:** `com.apple.*`, `group.com.apple.*`, `apple`, `icloud`, `clouddocs`, `mobilesync`, `knowledge`, `mail`, `safari`, `messages`, `photos`, `keychains`, `crashreporter`, `addressbook`, `calendars`, `accounts`, `coredata`, `diamonddisk`, `com.diamonddisk.*`, plus common developer/CLI runtimes (`code`, `cursor`, `antigravity`, `docker`, `jetbrains`, `google`, `microsoft`, `adobe`, `mozilla`, `homebrew`, `cargo`, `rustup`, `npm`, `pip`, `steam`, `unity`, `blender`).
  - **Safety & Trash FFI:**
    - Add `is_safe_leftover_target(path: &Path, home: &Path) -> bool` in `scanner-core/src/platform/safety.rs` allowing **only** direct non-symlink children of the exact leftover roots (`~/Library/Application Support/*`, `~/Library/Containers/*`, `~/Library/Group Containers/*`, `~/Library/Saved Application State/*`, `/Users/Deleted Users/*`, `/Previous System*`, `/Recovered Items*`) while rejecting `is_hard_blocked`, `is_secret_path`, and symlinks.
    - Expose `care_start_leftovers_scan() -> *mut CareTaskHandle` and `care_trash_leftovers(paths: *const *const c_char, count: usize, trash_cb: TrashCallback) -> *mut CareTaskHandle` in `care_ffi.rs` (using the existing `TrashCallback` FFI typedef, serialized by `MutationGuard`, re-validating every path with `is_safe_leftover_target`, returning per-path `TrashOutcome` so admin-protected `/Users/Deleted Users/*` items report `"Reveal in Finder to remove with administrator permission"` on `Denied`).
- **Target files:** `scanner-core/src/cleaner/leftovers.rs`, `scanner-core/src/cleaner/mod.rs`, `scanner-core/src/platform/safety.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Unit tests using tempdir fixtures verify: installed bundle IDs (including `UBF8T346G9.com.vendor.app` TeamID containers and `group.com.vendor.app`) are **never** flagged; `com.apple.*` and items modified within 30 days or < 5 MiB are **never** flagged; stale unreferenced reverse-DNS containers ≥ 5 MiB are flagged with `safe: false` and a human-readable `reason`.
  - `is_safe_leftover_target` rejects `~/Library`, `~/Library/Keychains/*`, `/System/*`, and symlink escapes while allowing valid leftover child paths.
- **Checks:** `cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path scanner-core/Cargo.toml cleaner::leftovers && cargo test --manifest-path scanner-core/Cargo.toml platform::safety`

### Task 4.2: Leftovers & Migration Tab Inside `AppsView` (`mac-app`)
- **Description:** Add a clean segmented switcher at the top of `AppsView`: **Installed Apps** | **Leftovers & Migration** (with count/size badge once scanned):
  - Wire `LeftoverItemDTO`, `LeftoversReportDTO`, `CareEngine.scanLeftovers`, `CareEngine.trashLeftovers`, and `CareStore` state (`leftoversReport`, `leftoversBusy`, `leftoversProgress`, `leftoversTask` with cancellation on refresh, `loadLeftovers`, `trashLeftovers`).
  - Display leftovers grouped into **Migration Remnants** and **Orphaned App Data** with fixed-width aligned columns (`Last Changed`, `Size`, `Reveal`, `Status/Review`), checkbox selection (every item starts **unchecked**), explanation subtitle (`No installed app matches com.oldvendor.app`), and an FDA guidance banner if `permissionDenied == true`.
  - Confirm before trashing selected items (`prefs.confirmBeforeClean`); if any migration item returns `Denied`, show a clear toast guiding the user to Reveal in Finder for administrator removal.
- **Target files:** `mac-app/Sources/DiamondDisk/Engine/CareEngine.swift`, `mac-app/Sources/DiamondDisk/State/CareStore.swift`, `mac-app/Sources/DiamondDisk/Views/AppsView.swift`.
- **Acceptance Criteria:**
  - All leftovers start unchecked (`Review` only) and always route through Trash (never permanent delete).
  - Zero horizontal layout shift across rows; Reveal in Finder works on every item.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

---

## Phase 5: Fast Parallel Streaming Large Files & Inline Threshold Control

### Phase 5 Goal & Acceptance Criteria
- Make Large Files reuse any open `ScanTabSession` covering `/` or `~` (< 100 ms), fall back to `fast_walk` (multi-core kernel `getattrlistbulk` / `getdents64` / `FindFirstFileExW` at < 4 MB RAM), stream discovered files live into `LargeFilesView` via generation-gated partial polling, and provide a debounced inline threshold picker (`50 MB`–`2 GB` + custom).

### Task 5.1: Generation-Gated Live Partial Streaming in `care_task.rs` + `fast_walk` in `large_files.rs`
- **Description:** Upgrade `scanner-core/src/care_task.rs`, `scanner-core/src/large_files.rs`, and `scanner-core/src/care_ffi.rs`:
  - **Generation-Gated Partial Snapshot (`care_task.rs`):** Add `partial: Mutex<(u64, Option<String>)>` + `partial_gen: AtomicU64` to `CareProgressTracker` with `set_partial_json(&self, json: String)` and `poll_partial_json(&self, last_seen_gen: u64) -> Option<(u64, String)>`. Expose `care_task_poll_partial_json(handle: *const CareTaskHandle, last_seen_gen: u64, out_gen: *mut u64) -> *mut c_char` in `care_ffi.rs` — returning `NULL` in O(1) when `current_gen == last_seen_gen` (zero allocation/JSON-parse churn when nothing changed).
  - **Parallel Kernel Fallback (`large_files.rs`):** Replace the single-threaded `std::fs::read_dir` + `symlink_metadata` loops in `walk_large_files` with `fast_walk::fast_walk_roots` (`getattrlistbulk` / `getdents64` / `FindFirstFileExW`):
    - Each worker filters `alloc_bytes >= min_bytes / 2` (skipping `alloc_bytes == 0` macOS iCloud dataless placeholders, `FLAG_VIRTUAL`, cache dirs inside `~/Library`/`AppData`, skip-exact roots, and system files) and only calls `symlink_metadata` + `is_cloud_placeholder` on candidate files above the threshold to verify exact logical `meta.len() >= min_bytes`, `mtime_ms`, and `atime_ms`.
    - Merge verified candidates into a shared top-N `Mutex<BinaryHeap<...>>`; whenever the heap changes and ≥ 250 ms has elapsed since the last publish, serialize the sorted top-N JSON into `progress.set_partial_json(...)` alongside live `files_scanned` (`done`) and current directory (`current`).
    - Enforce `MountPolicy` same-device checks so root/home walks never cross into `/Volumes` or network mounts unless explicitly listed in `data_drive_mounts()`.
- **Target files:** `scanner-core/src/care_task.rs`, `scanner-core/src/large_files.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - `care_task_poll_partial_json` returns `NULL` when `last_seen_gen` matches the current generation and returns valid JSON when updated.
  - Standalone `walk_large_files` uses `fast_walk` across multiple threads, skips symlinks and cache dirs, streams partial snapshots while walking, and finds exact logical sizes ≥ `min_bytes`.
  - Unit tests verify partial generation gating and `fast_walk`-backed large-file discovery on a tempdir fixture.
- **Checks:** `cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path scanner-core/Cargo.toml care_task:: && cargo test --manifest-path scanner-core/Cargo.toml large_files::`

### Task 5.2: Safe `ScanHandle` Reuse, Live Streaming UI & Inline Threshold Picker (`mac-app`)
- **Description:** Connect active `ScanTree` reuse, live partial streaming, and inline threshold UX in `mac-app`:
  - **UAF-Proof `ScanHandle` Reuse (Large Files & Space Map):** Add `func withNativeHandle<R>(_ body: (OpaquePointer?) -> R) -> R` to `ScannerEngineProtocol` (defaulting to `body(nil)`, implemented under `lock` in `RustScannerEngine`). Add `coveringScanEngine(forPath: String?) -> ScannerEngineProtocol?` on `WorkspaceTabManager` returning a completed (`progress.state == .done`, `skippedProtectedFolders.isEmpty`) `ScanTabSession.engine` whose `targets` matches `forPath` (or covers `/` or `NSHomeDirectory()` for Large Files; exact root match for Space Map so a `/` tree never misrenders as `~`). Pass this provider from `WindowRootView.careScreen` into both `LargeFilesView` and `SpaceMapScreen` so `CareEngine.findLargeFiles` and `CareEngine.spaceSummary` start their Rust tasks inside `withNativeHandle` (synchronously cloning `Arc<RwLock<Option<ScanTree>>>` in Rust).
  - **Reusable Live Streaming Poll Loop (`CareEngine.swift` & `CareStore.swift`):** Extend `CareEngine.runAsync` with an optional `onPartial: ((Data) -> Void)? = nil` hook that polls `care_task_poll_partial_json(ptr, lastSeenGen, &nextGen)` on each tick without duplicating the poll loop, and wire `onPartial` in `CareEngine.findLargeFiles` + `CareStore.loadLargeFiles` to update `care.largeFiles` progressively on the main actor. Clear stale rows when `minBytes` changes.
  - **Inline Threshold & Polished Rows (`LargeFilesView.swift`):**
    - Add an inline threshold selector in the header: quick presets (`50 MB`, `100 MB`, `250 MB`, `500 MB`, `1 GB`, `2 GB`) + `Custom…` popover with MB stepper/field (`10...100_000`, matching `SettingsView.swift`, debounced 350 ms or applied on Enter) synced to `prefs.largeFileMinMb`.
    - Replace `Picker("Sort", ...)` with the compact icon-led `arrow.up.arrow.down` + `.labelsHidden()` segmented control (`Largest` / `Oldest`) with `.fixedSize(horizontal: true, vertical: false)`.
    - Always show a compact **live scanning banner** at the top of the list whenever `care.largeFilesBusy` is `true` (spinner, `X files scanned`, current `~` path, live count found, Cancel button) while rendering all streamed rows underneath immediately.
    - Lock row trailing columns to fixed widths: **Modified Date (`width: 96, alignment: .trailing`)**, **Reveal (`width: 28, alignment: .center`)**, **Size (`width: 84, alignment: .trailing`)**.
- **Target files:** `mac-app/Sources/DiamondDisk/Engine/ScannerEngine.swift`, `mac-app/Sources/DiamondDisk/State/WorkspaceTabManager.swift`, `mac-app/Sources/DiamondDisk/Engine/CareEngine.swift`, `mac-app/Sources/DiamondDisk/State/CareStore.swift`, `mac-app/Sources/DiamondDisk/Views/LargeFilesView.swift`, `mac-app/Sources/DiamondDisk/Views/SpaceMapScreen.swift`, `mac-app/Sources/DiamondDisk/App/DiamondDiskApp.swift`.
- **Acceptance Criteria:**
  - When a completed scan tab covers `/` or `~`, Large Files completes in < 100 ms with zero UAF risk even if the tab closes immediately after launch.
  - When no covering scan tab exists, Large Files streams discovered files live into the UI from the first second alongside live progress count and a working Cancel button.
  - Changing threshold presets in `LargeFilesView` persists to `prefs.largeFileMinMb` and rescans immediately; custom input does not fire overlapping walks on every keystroke.
  - Sort control never wraps; Modified Date, Reveal, and Size columns align vertically on every row.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

---

## Phase 6: Header Generation, Cross-Platform Binding Sync & Full Local Verification

### Phase 6 Goal & Acceptance Criteria
- Regenerate `scanner_core.h`, sync all new FFI symbols across Windows and Linux core wrappers, and verify zero header drift, zero clippy warnings, zero network symbols, and all Rust + Swift tests passing.

### Task 6.1: Regenerate `scanner_core.h`, Sync Windows/Linux Bindings & Run Local CI
- **Description:**
  - Regenerate `mac-app/Sources/CScannerCore/scanner_core.h` with `cbindgen --config scanner-core/cbindgen.toml --crate scanner-core --output mac-app/Sources/CScannerCore/scanner_core.h scanner-core`.
  - Mirror all new FFI exports (`care_start_leftovers_scan`, `care_trash_leftovers`, `care_task_poll_partial_json`) in `windows-app/DiamondDisk.Core/ScannerNative.cs` and `linux-app/src/care.rs`.
  - Run `bash scripts/ci_local.sh --skip-linux` and `bash scripts/privacy_audit.sh scanner-core/target/release/libscanner_core.a` (after release build) to verify zero header drift, zero clippy warnings, zero network symbols, and 100% test pass rate.
- **Target files:** `mac-app/Sources/CScannerCore/scanner_core.h`, `windows-app/DiamondDisk.Core/ScannerNative.cs`, `linux-app/src/care.rs`.
- **Acceptance Criteria:**
  - `macOS header drift`: PASS
  - `macOS scanner-core clippy`: PASS (0 warnings)
  - `macOS scanner-core tests`: PASS
  - `macOS swift tests`: PASS
  - `PRIVACY PASS`: zero network symbols in `libscanner_core.a`.
- **Checks:** `bash scripts/ci_local.sh --skip-linux`
