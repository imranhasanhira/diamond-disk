# Planning 009: Developer Artifact Purge, Deep App Uninstall, Map Filtering, and Care Safety Controls

## Purpose

Expand DiamondDisk's analyzer and system-care suite with high-impact, 100% offline capabilities across **macOS, Windows, and Linux** that reclaim significantly more disk space, improve storage measurement accuracy, and strengthen cleanup safety—without altering DiamondDisk's core Rust-engine architecture, SoA `ScanTree` / `MmapCow` memory budget, 24-byte `FileNode` FFI DTO, or offline-only privacy contract.

## Context

DiamondDisk currently provides:
- A fast, low-memory cross-platform Rust scanner (`scanner-core`) backed by SoA + LZ4-blocked `ArenaStorage` (`Owned` and `MmapCow`), a 24-byte `FileNode` FFI DTO, live preview streaming, Sunburst/Treemap/Circle Packing/Icicle/Bubble Physics visualizations, and a Trash Queue across `mac-app` (SwiftUI/AppKit), `windows-app` (WinUI 3 + `DiamondDisk.Core`), and `linux-app` (`egui`).
- A care suite covering coarse junk caches (`scanner-core/src/cleaner/rules.rs`), 90-day Old Downloads, Large Files, exact SHA-256 Duplicates, Applications inventory, 30-day-guarded Leftovers, Startup items (`Speed`), OS security posture (`Protection`), and an offline `Advisor`, enforced for 3-OS UI parity by `parity/screens.json` and `scripts/check_screen_parity.py`.

Several high-value gaps remain for everyday and developer users across all three operating systems:
1. **Scan accuracy, cloud safety, snapshots & completeness signaling:**
   - On macOS APFS volumes, `getattrlistbulk` in `scanner-core/src/bulk.rs` deduplicates hard links via `link_count` but does not deduplicate copy-on-write APFS clones (`EF_SHARES_ALL_BLOCKS`), causing summed folder sizes to exceed actual volume usage. It also does not guard against `SF_DATALESS` cloud-only directories. In `SnapshotManager.swift`, calling `tmutil listlocalsnapshots` unconditionally while a network share is mounted triggers macOS's network-volume TCC prompt, and filtering strictly to `com.apple.*` hides third-party backup APFS snapshots.
   - On Windows, OneDrive/iCloud Files On-Demand cloud placeholders need an explicit marker propagated to bloat/purge guards, and Hidden Space lacks a read-only Volume Shadow Copy (VSS) / `hiberfil.sys` / `pagefile.sys` summary.
   - On Linux, same-device bind mounts need `statx` `STATX_ATTR_MOUNT_ROOT` guarding alongside `/proc/mounts`, and Hidden Space lacks a read-only Btrfs/ZFS/Timeshift local snapshot summary.
   - Across all three OSes, directories with skipped, denied, or timed-out descendants do not propagate an explicit `FLAG_PARTIAL` (`+`) completeness indicator or clickable Skipped Folders list.
2. **Developer, AI model & high-impact storage bloat:** Cleanup misses multi-gigabyte per-project build artifacts (`node_modules`, Rust `target`, Flutter/Gradle/Maven/CMake/Web/Python/Terraform/Zig/SwiftPM/.NET), local AI model stores (Ollama, LM Studio, Hugging Face, Whisper), broader package caches (Cargo, Go, Maven, Bun, Pub, NuGet, uv, Playwright, Homebrew, JetBrains, CocoaPods, Flatpak), and platform-native high-impact storage insights (macOS iOS Backups/Docker/OrbStack/Xcode; Windows Docker WSL2 VHDX/WSL distros/iOS Backups/Steam caches; Linux Docker/Podman storage/Flatpak caches/Steam shader caches).
3. **Analyzer filtering & inline bloat visibility:** `scanner-core/src/search.rs` filters only by filename substring, size threshold, hidden flag, and packages, and returns a flat jump list. Users on macOS, Windows, and Linux cannot filter the active map by category or age, toggle a **Matches Only** map resize mode, or see rebuildable bloat highlighted directly inside the disk map with a plain-English remedy.
4. **Deep App Uninstaller:** Removing an app currently trashes only the `.app` bundle on macOS, runs only the vendor uninstaller on Windows without reviewing leftover AppData, and shows only a static package-manager note on Linux without discovering user-side `~/.cache`/`~/.config`/`~/.local/share`/`~/.var/app` data or handling user-owned AppImages.
5. **Cleanup trust & safety controls:** Users have no cross-platform exclusion/whitelist, no per-path dry-run review before cleanup, and no persistent local operation history log.
6. **Installer & Disk Image accumulation:** `.dmg`, `.pkg`, `.iso`, `.xip`, `.msi`, `.exe` setups, `.deb`, `.rpm`, `.AppImage`, and installer `.zip` files accumulate rapidly across user download/desktop/messaging folders well before the 90-day Old Downloads threshold.
7. **System maintenance & offline Git worktree inspection:** The `Speed` screen manages login/startup items on all three OSes but does not detect broken/missing-target startup entries or offer bounded, safe OS-native maintenance actions. Developers using parallel Git worktrees also have no offline inspector across macOS, Windows, and Linux.
8. **Scriptable headless mode & parity gate:** `scanner-core` has no user-facing cross-platform CLI (`diamonddisk-cli`), and every new UI modal/panel must be registered in `parity/screens.json` so CI enforces 100% 3-platform parity.

## Design Philosophy

- **Full 3-OS Parity by Construction:** Every user-facing feature in this plan ships on **macOS, Windows, and Linux** with matching names, workflows, safety guarantees, and CI parity checks (`scripts/check_screen_parity.py`). Only low-level OS mechanics differ (Trash vs. Recycle Bin vs. XDG Trash; Finder vs. Explorer vs. `xdg-open`; APFS vs. VSS vs. Btrfs/ZFS snapshots; LaunchAgents vs. Registry Run keys vs. XDG autostart).
- **Additive, not architectural churn:** Every new capability lives in `scanner-core` behind existing `ffi.rs` / `care_ffi.rs` patterns and plugs into existing desktop screens (`mac-app`, `windows-app`, `linux-app`) without introducing new crates, NuGet packages, or parallel runtimes.
- **Strict FFI / ABI Header Synchronization:** Whenever a core task adds `FLAG_*` bits in `scanner-core/src/node.rs` or `#[no_mangle] pub unsafe extern "C" fn` exports in `scanner-core/src/ffi.rs` or `care_ffi.rs`, the same task updates `mac-app/Sources/CScannerCore/scanner_core.h` and `windows-app/DiamondDisk.Core/ScannerNative.cs` in lockstep so Swift and C# bindings never drift.
- **Strict 100% offline guarantee:** Zero network libraries, zero remote API calls, zero telemetry. All inspections (including Git worktree checks) operate strictly on local filesystem state and cached refs.
- **Preserve the SoA / `MmapCow` / 24-byte `FileNode` memory budget:** New per-node attributes use spare `flags` bits (`bits 9..=15`) and compact sparse or dir-only side-tables on `ScanTree` so per-file heap memory and `MmapCow` snapshot layouts do not regress.
- **Fail-closed safety by default:**
  - User-created files, app bundles/AppImages, installers, and personal app data always route to the OS Trash / Recycle Bin, never permanent unlink.
  - If a user whitelist file exists but cannot be read or parsed, automated cleanup refuses to run rather than running unprotected.
  - Project artifact purging protects recently active projects (default 7-day guard), nested Git repositories, Git-tracked files, cloud-synced/dataless folders, and directories containing keypair/credential files.
  - `CACHEDIR.TAG` is never treated as proof of rebuildable build output on its own; only verified build-tool signatures (`Signature: 8a477f597d28d172789f06886806bc55` naming Cargo or Swift Package Manager) qualify.
  - Shared app data, browser profiles, VM disks, game libraries, and high-value caches are held back unselected by default during uninstall.

## Cross-Platform Parity Matrix

| Feature Area | macOS (`mac-app`) | Windows (`windows-app`) | Linux (`linux-app`) | Shared Core (`scanner-core`) |
| :--- | :--- | :--- | :--- | :--- |
| **Scan Accuracy & Cloud Guard** | Single-pass APFS clone dedup (`EF_SHARES_ALL_BLOCKS`) + `SF_DATALESS` guard | Cloud placeholder flag (`RECALL_ON_DATA_ACCESS`/`OFFLINE`) + hardlink dedup | `statx` `STATX_ATTR_MOUNT_ROOT` same-device bind-mount guard + hardlink dedup | `FLAG_PARTIAL`, `FLAG_BLOAT`, `FLAG_CLOUD_PLACEHOLDER`, `ScanCompleteness` |
| **Hidden Space & Snapshots** | Network-safe `tmutil` + Time Machine & 3rd-party APFS snapshots | Read-only VSS/Restore Points + `hiberfil.sys`/`pagefile.sys`/`Windows.old` breakdown | Read-only Btrfs/ZFS/Timeshift local snapshot summary | `space_summary.rs` + platform snapshot probes |
| **Inline Bloat & Filterable Maps** | Category/Age filter chips + **Matches Only** map + Bloat Inspector | Category/Age filter chips + **Matches Only** map + Bloat Inspector | Category/Age filter chips + **Matches Only** map + Bloat Inspector | `bloat.rs`, `search.rs`, dir-only `u16` age table, `filtered_subtree_sizes` |
| **Whitelist, Dry-Run & History** | Per-path Cleanup review + Protected Paths in Settings + History sheet | Per-path Cleanup review + Protected Paths in Settings + History modal | Per-path Cleanup review + Protected Paths in Settings + History modal | `cleaner/whitelist.rs`, `cleaner/history.rs` (OS config/data dirs) |
| **Dev/AI Caches & Storage Insights** | Expanded dev + AI models + iOS Backups / Docker / OrbStack / Xcode / Simulators | Expanded dev + AI models + Docker WSL2 VHDX / WSL / iOS Backups / Steam / JetBrains | Expanded dev + AI models + Docker/Podman / Flatpak / Steam / JetBrains | `cleaner/rules.rs`, `system/advisor.rs` |
| **Project Artifact Purge** | Grouped project UI + custom roots + 7d/Git/keypair/CloudStorage guards | Grouped project UI + custom roots + 7d/Git/keypair/OneDrive guards | Grouped project UI + custom roots + 7d/Git/keypair/GVFS guards | `cleaner/purge.rs` |
| **Installer & Disk Image Finder** | `.dmg`/`.pkg`/`.mpkg`/`.iso`/`.xip`/installer `.zip` -> Trash | `.msi`/setup `.exe`/`.msix`/`.iso`/installer `.zip` -> Recycle Bin | `.deb`/`.rpm`/`.AppImage`/`.iso`/`.flatpakref`/installer `.zip` -> XDG Trash | `cleaner/installers.rs` (native ZIP header parser) |
| **Deep App Uninstaller** | Uninstall Review Sheet (bundle + exact ID state + held-back personal data + shell refs) | Uninstall Review Dialog (native uninstaller + post-uninstall AppData review + `$PROFILE` refs) | Uninstall Review Modal (pkg cmd or AppImage Trash + `~/.cache`/`~/.config`/`~/.local/share`/`~/.var/app` review + shell refs) | `system/apps.rs` (`inspect_app_removal`, `uninstall_app_with_plan`) |
| **Broken Startup & Maintenance** | Missing-binary LaunchAgents + QuickLook/Icons, DNS, Idle SQLite, `.DS_Store` | Missing-target Run/Startup entries + Thumb/Icon cache, DNS, Idle SQLite, Explorer hygiene | Missing-binary `.desktop` autostart + Thumbnails/Icons, DNS (`resolvectl`), Idle SQLite, broken symlinks | `system/startup.rs`, `system/maintenance.rs` |
| **Offline Git Worktree Inspector** | Local `git` inspection in File Inspector (0 network) | Local `git.exe` (`CREATE_NO_WINDOW`) in File Inspector (0 network) | Local `git` in File Inspector (0 network) | `system/worktrees.rs` |
| **Headless Offline CLI** | `diamonddisk-cli` (`arm64`/`x64`) | `diamonddisk-cli.exe` (`x64`) | `diamonddisk-cli` (`x86_64`) | `src/bin/diamonddisk-cli.rs` |

---

## Phase 1: Scan Accuracy, Cloud Safety, Snapshots, Completeness Signaling, and Inline Bloat Tagging

**Phase Description:** Upgrade `scanner-core` and all three desktop apps for accurate extent/mount/cloud-placeholder accounting, cross-platform Hidden Space snapshot visibility, explicit scan completeness (`complete` | `partial` | `unavailable`), and zero-overhead inline bloat classification.

**Phase Acceptance Criteria:**
- macOS deduplicates APFS clones in a single `getattrlistbulk` pass and guards `SF_DATALESS` dirs; Windows propagates cloud-placeholder flags (`RECALL_ON_DATA_ACCESS`/`OFFLINE`); Linux guards same-device bind mounts via `statx` `STATX_ATTR_MOUNT_ROOT`.
- Directories with skipped, denied, or timed-out descendants are marked `FLAG_PARTIAL` and show `+` indicators + Skipped Folders UI on macOS, Windows, and Linux.
- Hidden Space displays OS-native local snapshot summaries safely on macOS, Windows, and Linux.
- `FileNode` remains strictly 24 bytes and `DirEntryMeta` remains 16 bytes.

### Task 1.1: Cross-Platform Extent/Mount Accuracy & Cloud-Placeholder Guards (`scanner-core`)
- **What to Do:** Reserve `FLAG_CLOUD_PLACEHOLDER` (`1 << 11`) in `scanner-core/src/node.rs` and update platform walkers:
  1. **macOS (`bulk.rs`, `platform/macos.rs`):** Pass `FSOPT_NOFOLLOW | FSOPT_ATTR_CMN_EXTENDED` to `getattrlistbulk(2)` and request `ATTR_CMNEXT_CLONEID` (`0x100`) and `ATTR_CMNEXT_EXT_FLAGS` (`0x200`) in `forkattr` (with automatic retry without `FSOPT_ATTR_CMN_EXTENDED` on `ENOTSUP`/`EINVAL`). Deduplicate regular files with `EF_SHARES_ALL_BLOCKS` (`0x40`) and non-zero `clone_id` via a `(dev, clone_id)` seen-set. Check `SF_DATALESS` (`0x4000_0000`) in `ATTR_CMN_FLAGS`: tag `FLAG_CLOUD_PLACEHOLDER` and skip descending into dataless directories.
  2. **Windows (`platform/windows.rs`, `platform/ntfs.rs`):** Tag entries carrying `FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN` with `FLAG_CLOUD_PLACEHOLDER`, skip descending into cloud-only placeholder directories during normal/purge scans, and verify hardlink deduplication consistency between Win32 and `$MFT` walks.
  3. **Linux (`platform/linux.rs`):** Check `STATX_ATTR_MOUNT_ROOT` (`0x2000`) from `statx` in addition to `/proc/mounts` so same-device bind mounts are never double-counted or crossed, and verify `(dev, ino)` hardlink deduplication.
- **Acceptance Criteria:**
  - macOS: Scanning an original 1 MB file + APFS `cp -c` clone counts allocated blocks once; mutating one clone causes both to be counted.
  - Windows: Entries with cloud-recall attributes are tagged `FLAG_CLOUD_PLACEHOLDER` and never hydrated during scan.
  - Linux: Same-device bind-mount directories are skipped cleanly via `STATX_ATTR_MOUNT_ROOT`.
  - `FileNode` (`24` bytes) and `DirEntryMeta` (`16` bytes) size assertions still pass.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml`

### Task 1.2: Explicit Scan Completeness Status (`complete` | `partial` | `unavailable`) Across All 3 Platforms
- **What to Do:**
  1. **Core (`node.rs`, `tree.rs`, `space_summary.rs`, `ffi.rs`, `care_ffi.rs`):** Reserve `FLAG_PARTIAL` (`1 << 9`) and propagate it upward during tree rollup whenever any descendant encounters `PermissionDenied`, `IoError`, or a scan timeout. Add `ScanCompleteness` (`Complete`, `Partial`, `Unavailable`) to `ScanTree` and `SpaceSummary`, record up to 256 skipped root paths, and ensure cached folder summaries never overwrite a `Complete` entry with a `Partial` or `Unavailable` result.
  2. **UI Wiring (macOS, Windows, Linux):** Display a `+` lower-bound indicator on partial folder sizes and a clickable **"Skipped folders"** popover/dialog in the scan header and File Inspector.
- **Split:** Core first, then 3 platform UI agents: (1) macOS (`RightPaneHeaderBar.swift`, `FileInspectorPopover.swift`, `ScannerEngine.swift`), (2) Windows (`ScannerNative.cs`, `RustScannerEngine.cs`, `MainWindow.xaml.cs`), (3) Linux (`engine.rs`, `explorer.rs`, `app.rs`).
- **Acceptance Criteria:**
  - Any directory with an unreadable child is flagged `FLAG_PARTIAL`, and all ancestors inherit `FLAG_PARTIAL`.
  - An unreadable root reports `Unavailable` rather than `0 B` empty.
  - Partial/timed-out rescans never clobber a previously cached `Complete` measurement.
  - All three desktop UIs render `+` badges and list skipped paths.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml tree`
  - `swift test --package-path mac-app` (macOS)
  - `cargo test --manifest-path linux-app/Cargo.toml` (Linux)
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj` (Windows)

### Task 1.3: Zero-Overhead Inline Bloat Classifier & Runtime Display Names (macOS, Windows, Linux)
- **What to Do:**
  1. Add `scanner-core/src/bloat.rs` defining `BloatKind` (`NodeModules`, `RustBuild`, `WebBuild`, `PythonEnv`, `GoCache`, `JavaBuild`, `FlutterBuild`, `CppBuild`, `Terraform`, `PackageCache`, `Xcode`, `AiModels`, `AppCache`, `Trash`, `GitWorktree`), human labels, plain-English remedies, and whether each kind is safe to move to Trash.
  2. Classify folders using cheap sibling/child marker bitmasks (`package.json`, `Cargo.toml`, `pubspec.yaml`, `build.gradle`, `pom.xml`, `Podfile`, `CMakeCache.txt`, `pyvenv.cfg`, `.git`, `.csproj`/`.fsproj`/`.sln`) across case-sensitive (Linux) and case-insensitive (macOS/Windows) filesystems while respecting project-root boundaries (never tagging inside `.app`, `Library`, `Program Files`, `Windows`, `/usr`, or `FLAG_CLOUD_PLACEHOLDER` dirs). For `CACHEDIR.TAG`, only classify as build output after a bounded 1 KiB `O_NOFOLLOW` read verifies `Signature: 8a477f597d28d172789f06886806bc55` and a build-tool writer (`created by cargo` or `Swift Package Manager`).
  3. Include OS-specific cache patterns: macOS (`~/Library/Caches/*`, `Xcode`), Windows (`%LOCALAPPDATA%\go-build`, `.nuget\packages`, `npm-cache\_cacache`, `AppData\Local\Temp`), and Linux (`~/.cache/*`, `~/.var/app/*/cache` Flatpak app caches).
  4. Reserve `FLAG_BLOAT` (`1 << 10`) on `FileNode` and store `(node_id -> BloatKind)` in a sparse `FxHashMap<u32, BloatKind>` on `ScanTree` (preserving `MmapCow` layout). Expose FFI queries for bloat kind, label, remedy, and per-category byte totals.
  5. On macOS, resolve UUID folder names under `~/Library/Developer/CoreSimulator/Devices/<UUID>/device.plist` (via `system/plist.rs`, `O_NOFOLLOW`, 64 KiB cap) into human-readable display labels like `"iPhone 16 Pro (iOS 18.2)"`.
- **Acceptance Criteria:**
  - `node_modules` beside `package.json` is tagged `NodeModules` on macOS, Windows, and Linux; `node_modules` inside `.app`, `Library`, or `Program Files` is not tagged.
  - Generic backup `CACHEDIR.TAG` files are never tagged; verified Cargo/SwiftPM `CACHEDIR.TAG` files are tagged.
  - Local AI model caches (`~/.ollama/models`, `~/.lmstudio/models`, `~/.cache/huggingface`) are tagged `AiModels` on all three OSes.
  - `FileNode` remains 24 bytes; scan throughput regression on a 100k-file tree is < 3%.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml bloat`
  - `cargo test --manifest-path scanner-core/Cargo.toml node`

### Task 1.4: Cross-Platform Hidden Space & Local Snapshot Visibility (macOS, Windows, Linux)
- **What to Do:**
  1. **Core (`scanner-core/src/system/snapshots.rs` + `care_ffi.rs`):** Add a unified read-only `LocalSnapshotsReport` (`snapshots: Vec<SnapshotEntry>`, `skipped_reason: Option<String>`, `system_reserved_notes: Vec<String>`):
     - **macOS:** Inspect the kernel's cached mount table (`getmntinfo(MNT_NOWAIT)` / `/sbin/mount`) before calling `/usr/bin/tmutil listlocalsnapshots`. If any non-`autofs` volume lacks the `local` flag (SMB, NFS, AFP, WebDAV, FUSE), skip `tmutil` and return `skipped_reason` (preventing macOS's network-volume TCC dialog). Parse `com.apple.TimeMachine.*` snapshots and third-party backup APFS snapshots (Carbon Copy Cloner, Synology Active Backup, grouped by vendor prefix), while excluding Apple's transient OS-update `com.apple.*` snapshots.
     - **Windows:** Report read-only Volume Shadow Copy (`VSS`) / Restore Point count and allocated storage when readable (with a clear non-admin note if elevation is required) plus exact sizes of `hiberfil.sys`, `pagefile.sys`, `swapfile.sys`, and `C:\Windows.old` explaining Hidden Space.
     - **Linux:** Detect read-only local snapshots on Btrfs (`btrfs subvolume list -s` when available), ZFS (`zfs list -t snapshot` when available), or Timeshift (`/timeshift/snapshots`), reporting count and owner without requiring root when unavailable.
  2. **UI Wiring:** Update `SnapshotManager.swift` + `HiddenSpaceSheet.swift` (macOS), Hidden Space modal in `windows-app/DiamondDisk/Views/AnalyzeCleanViews.cs` (Windows), and Hidden Space modal in `linux-app/src/ui/mod.rs` (Linux) to consume `LocalSnapshotsReport`.
- **Split:** Core first, then 3 platform UI agents (macOS, Windows, Linux).
- **Acceptance Criteria:**
  - macOS: Mounted SMB/NFS share skips `tmutil` with an inline explanation; third-party APFS snapshots appear alongside Time Machine snapshots.
  - Windows & Linux: Hidden Space modal displays OS-native snapshot/reserved-space breakdowns cleanly without failing when unprivileged or when Btrfs/ZFS/VSS is absent.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml system::snapshots`
  - `swift test --package-path mac-app` (macOS)
  - `cargo test --manifest-path linux-app/Cargo.toml` (Linux)
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj` (Windows)

---

## Phase 2: Analyzer Map Filtering ("Matches Only"), Age Filters, and Bloat Overlay

**Phase Description:** Evolve the Disk Analyzer's search and map views across macOS, Windows, and Linux so users can filter by bloat category, file kind, size, and staleness age—and dynamically resize/highlight the active map to show only matching items.

**Phase Acceptance Criteria:**
- Users on macOS, Windows, and Linux can combine text search, bloat/file category chips, minimum size, and staleness age filters in the Analyzer.
- Toggling **Matches Only** recomputes map weights over matching nodes and their ancestor chains without rescanning disk.
- Bloat-tagged tiles show a subtle visual badge/accent and display their rebuild remedy in the File Inspector on all three OSes.

### Task 2.1: Filtered Tree Projection & Dir-Only Age Side-Table (`scanner-core`)
- **What to Do:**
  1. Add an optional dir-only `dir_newest_days: Vec<u16>` side-table (days since Unix epoch, 2 bytes per directory, ~200 KB for 100k directories) populated from `ATTR_CMN_MODTIME` / `stat` / `WIN32_FIND_DATAW` during scan and stored outside the `MmapCow` fixed columns so existing snapshot compatibility is preserved.
  2. Extend `scanner-core/src/search.rs` with a structured `NodeFilter` (text query, `min_size`, `min_age_days`, `bloat_kinds` bitmask, `file_kinds` bitmask, `include_hidden`, `packages_only`).
  3. Add a `filtered_subtree_sizes` projection on `ScanTree` that computes aggregated matching byte totals per ancestor node for **Matches Only** visualization mode, and expose it via `scanner-core/src/ffi.rs`.
- **Acceptance Criteria:**
  - Per-file RAM usage does not increase; dir-only age tracking adds <= 2 bytes per directory.
  - Filtering by `BloatKind::NodeModules` + `min_age_days: 30` returns only matching folders and computes exact parent-chain totals in < 50 ms on a 500k-node tree.
  - Clearing the filter restores original tree totals immediately with zero disk I/O.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml search`

### Task 2.2: Filter Bar, "Matches Only" Map Mode, and Bloat Remedy UI (macOS, Windows, Linux)
- **What to Do:** Update Analyzer search, map containers, and file inspector views on all three platforms to:
  1. Add category filter chips (All, Build Artifacts, AI Models, Caches, Installers, Large Media) and age chips (`> 30d`, `> 90d`, `> 1y`).
  2. Add a **Matches Only** toggle that feeds the filtered projection from Task 2.1 into Sunburst, Treemap, and Icicle layouts.
  3. Render a subtle reclaimable accent/indicator on `FLAG_BLOAT` tiles and show the bloat category + remedy sentence in the File Inspector, with a one-click "Stage in Trash Queue" action for drainable bloat kinds.
- **Split:** 3 platform agents after Task 2.1 lands:
  - **macOS:** `SearchOverlayView.swift`, `VisualizationContainerView.swift`, `FileInspectorPopover.swift`, `ScannerEngine.swift`.
  - **Windows:** `ScannerNative.cs`, `RustScannerEngine.cs`, `AnalyzeCleanViews.cs`, `MainWindow.xaml.cs`.
  - **Linux:** `engine.rs`, `explorer.rs`, `viz.rs`, `app.rs`.
- **Acceptance Criteria:**
  - Enabling **Matches Only** with a filter active visibly resizes Sunburst/Treemap/Icicle on macOS, Windows, and Linux; disabling it restores the full disk map.
  - Selecting a bloat-tagged tile shows its category label and rebuild remedy in the inspector.
  - Non-drainable categories (`Trash`, `GitWorktree`) disable direct trash-staging and show their guidance note instead.
- **Checks:**
  - `swift test --package-path mac-app` (macOS)
  - `cargo test --manifest-path linux-app/Cargo.toml` (Linux)
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj` (Windows)

---

## Phase 3: Cleanup Safety Controls — Protection Whitelist, Dry-Run Review, and Operation History

**Phase Description:** Add user-configurable protection rules, per-path pre-action review, and a persistent local audit log across macOS, Windows, and Linux so users can trust every automated and manual cleanup action.

**Phase Acceptance Criteria:**
- Users on all three OSes can protect specific paths, categories (including Trash/Recycle Bin), or path prefixes via a persistent local whitelist file.
- Cleanup fails closed if the whitelist file exists but is unreadable or malformed.
- Every cleanup, purge, uninstall, and Trash Queue execution writes a structured local audit entry viewable in a History modal/sheet on macOS, Windows, and Linux.

### Task 3.1: Fail-Closed Protection Whitelist Engine (`scanner-core`)
- **What to Do:** Create `scanner-core/src/cleaner/whitelist.rs` supporting a UTF-8 line-based whitelist file in the OS-native config dir (macOS `~/Library/Application Support/DiamondDisk/whitelist.txt`, Windows `%APPDATA%\DiamondDisk\whitelist.txt`, Linux `$XDG_CONFIG_HOME/diamonddisk/whitelist.txt`) with exact paths, `~`-prefixed paths, and category IDs (e.g., `category:trash`, `category:recycle-bin`). Enforce fail-closed semantics: if the whitelist file exists on disk but fails to open or parse, `clean_junk`, `purge_artifacts`, and `trash_leftovers` must abort with an explicit error rather than running without protections. Check both lexical paths and canonicalized physical paths (resolving the deepest existing parent prefix for paths not yet created, preventing symlink/junction escapes). Expose list/add/remove FFI functions in `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - A whitelisted cache directory or category is skipped during both scan-preview and cleanup, and reported in `CleanResult.skipped` with reason `"Protected by whitelist"`.
  - A symlink or Windows junction pointing to a whitelisted directory is also skipped.
  - An unreadable or invalid whitelist file causes `clean_junk` to return `Err(...)` and delete 0 files.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml whitelist`

### Task 3.2: Local Operation History Audit Log (`scanner-core`)
- **What to Do:** Create `scanner-core/src/cleaner/history.rs` that appends structured JSONL session records (`run_id`, `started_at_ms`, `ended_at_ms`, `operation` (`cleanup` | `purge` | `uninstall` | `installers` | `leftovers` | `trash-queue`), `freed_bytes`, `removed_count`, `failed_count`, `skipped_count`, and bounded per-item summary entries) to a local log file in the OS-native app data dir (macOS `~/Library/Application Support/DiamondDisk/history.jsonl`, Windows `%LOCALAPPDATA%\DiamondDisk\history.jsonl`, Linux `$XDG_DATA_HOME/diamonddisk/history.jsonl`, rotated at 5 MB). Wire all mutating care functions (`clean_junk`, `trash_leftovers`, `uninstall_app`, project purge, installer cleanup) to emit start/end records. Expose `get_operation_history(limit)` and `clear_operation_history()` via `care_ffi.rs`.
- **Acceptance Criteria:**
  - Running any cleanup or uninstall writes a valid JSONL record with accurate `freed_bytes` and `removed_count`.
  - Log rotation prevents unbounded growth beyond 5 MB.
  - Reading history returns newest sessions first and handles truncated/partial trailing lines gracefully.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml history`

### Task 3.3: Per-Path Dry-Run Review, Whitelist Manager, and History UI (macOS, Windows, Linux)
- **What to Do:** Add UI support for cleanup transparency and auditability on all three platforms:
  1. Expandable category rows in Cleanup showing individual discovered paths and sizes, with per-path checkboxes and an inline **"Protect (Add to Whitelist)"** action.
  2. A **Protected Paths** section in Settings/Preferences to view, add, or remove whitelisted paths and categories.
  3. A **Cleanup History** sheet/modal accessible from Smart Scan and Cleanup showing cumulative space reclaimed, past runs, and skipped-item reasons.
- **Split:** 3 platform agents after Tasks 3.1–3.2 land:
  - **macOS:** `CleanupView.swift`, `SettingsView.swift`, `SmartScanView.swift`, `CareEngine.swift`, `CareStore.swift`.
  - **Windows:** `ScannerNative.cs`, `CareClient.cs`, `AnalyzeCleanViews.cs`, `SystemFooterViews.cs`.
  - **Linux:** `care.rs` (worker bridge), `prefs.rs` (persistence), `ui/mod.rs` & `app.rs` (UI modals/settings panels—matching `parity/screens.json` UI globs).
- **Acceptance Criteria:**
  - Users on macOS, Windows, and Linux can inspect exact paths before clicking Clean and uncheck or whitelist individual paths.
  - Protecting a path immediately excludes it from the next cleanup run.
  - Cleanup History displays recent runs with timestamps, operation type, and space freed on all three platforms.
- **Checks:**
  - `swift build --package-path mac-app && swift test --package-path mac-app` (macOS)
  - `cargo test --manifest-path linux-app/Cargo.toml` (Linux)
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj` (Windows)

---

## Phase 4: Developer Artifact Purge, Expanded Caches, Storage Insights, and Installer Finder

**Phase Description:** Dramatically expand reclaimable space discovery across macOS, Windows, and Linux by adding dedicated Project Artifact Purge, Local AI Model & Developer Cache rules, OS-native High-Impact Storage Insights, and a cross-location Installer & Disk Image Finder.

**Phase Acceptance Criteria:**
- Cleanup includes expanded global developer caches, Local AI Model stores (`safe: false`), and read-only/Review High-Impact Storage Insights tailored to macOS, Windows, and Linux.
- A dedicated **Project Artifacts** (`Purge`) workflow discovers rebuildable build directories across OS-appropriate user project roots with 7-day activity protection and Git/keypair/cloud-root safety guards.
- A dedicated **Installers** finder locates OS-native installer packages and verified installer `.zip` files, moving confirmed items to Trash / Recycle Bin.

### Task 4.1: Expand Global Developer Caches, Local AI Models & High-Impact Storage Insights (`scanner-core`)
- **What to Do:** Extend `scanner-core/src/cleaner/rules.rs` and `scanner-core/src/system/advisor.rs` with full 3-OS parity:
  - **Expanded `dev-cache` roots:**
    - **macOS:** `~/.cargo/registry/cache`, `~/.cargo/git/checkouts`, `~/go/pkg/mod`, `~/Library/Caches/go-build`, `~/.m2/repository`, `~/.bun/install/cache`, `~/.pub-cache`, `~/.nuget/packages`, `~/.cache/uv`, `~/Library/Caches/ms-playwright`, `~/Library/Caches/node-gyp`, `~/Library/Caches/Homebrew`, `~/Library/Caches/JetBrains`, `~/Library/Caches/CocoaPods`.
    - **Windows:** `%USERPROFILE%\.cargo\registry\cache`, `%USERPROFILE%\.cargo\git\checkouts`, `%USERPROFILE%\go\pkg\mod`, `%LOCALAPPDATA%\go-build`, `%USERPROFILE%\.m2\repository`, `%USERPROFILE%\.bun\install\cache`, `%LOCALAPPDATA%\Pub\Cache`, `%USERPROFILE%\.nuget\packages`, `%LOCALAPPDATA%\uv\cache`, `%LOCALAPPDATA%\ms-playwright`, `%LOCALAPPDATA%\node-gyp`, `%LOCALAPPDATA%\JetBrains`.
    - **Linux:** `~/.cargo/registry/cache`, `~/.cargo/git/checkouts`, `~/go/pkg/mod`, `~/.cache/go-build`, `~/.m2/repository`, `~/.bun/install/cache`, `~/.pub-cache`, `~/.nuget/packages`, `~/.cache/uv`, `~/.cache/ms-playwright`, `~/.cache/node-gyp`, `~/.cache/JetBrains`, `~/.var/app/*/cache` (Flatpak app caches).
  - **New `ai-models` category (`safe: false`, Review group, all 3 OSes):** `.ollama/models`, `.lmstudio/models`, `.cache/huggingface/hub`, and `.cache/whisper` (plus `/usr/share/ollama/.ollama/models` read-only check on Linux).
  - **High-Impact Storage Insights (read-only / Review, never auto-deleted):**
    - **macOS:** iOS Backups (`~/Library/Application Support/MobileSync/Backup`), Xcode Archives (`~/Library/Developer/Xcode/Archives`), CoreSimulator Devices, Docker Data (`com.docker.docker/Data`), OrbStack Data (`*dev.orbstack/data`).
    - **Windows:** Docker Desktop WSL2 VHDX (`%LOCALAPPDATA%\Docker\wsl\disk\docker_data.vhdx`), WSL2 distro VHDXs (`%LOCALAPPDATA%\Packages\*Canonical*` / `ext4.vhdx`), iOS Backups (`%APPDATA%\Apple Computer\MobileSync\Backup`, `%USERPROFILE%\Apple\MobileSync\Backup`), Steam shader/workshop caches.
    - **Linux:** Docker/Podman storage (`~/.local/share/containers/storage`, `/var/lib/docker`), Steam shader cache (`~/.local/share/Steam/steamapps/shadercache`), Flatpak runtime store (`~/.local/share/flatpak`).
  - Update per-OS generic cache exclude lists so new categories never double-count with generic user caches.
- **Acceptance Criteria:**
  - Every new root is deduplicated (`same_path`), excluded from generic user caches, and respects the Phase 3 whitelist on macOS, Windows, and Linux.
  - `ai-models` is marked `safe: false`, and High-Impact Storage Insights are strictly read-only/Review so Smart Scan never deletes them automatically.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml cleaner::rules`
  - `cargo test --manifest-path scanner-core/Cargo.toml advisor`

### Task 4.2: Cross-Platform Project Artifact Purge Engine with Safety Guards (`scanner-core`)
- **What to Do:** Create `scanner-core/src/cleaner/purge.rs` to discover rebuildable project artifacts (`node_modules`, Rust `target`, Flutter `build`/`.dart_tool`, Gradle/Maven `build`/`target`, CocoaPods `Pods`, CMake build dirs, `.next`/`.nuxt`/`.output`/`.turbo`/`.svelte-kit`/`.angular`/`.parcel-cache`/`.astro`/`.expo`/`.cxx`, Python `.venv`/`venv`/`__pycache__`/`.pytest_cache`/`.mypy_cache`/`.ruff_cache`/`.tox`/`.nox`, `.terraform`/`.terragrunt-cache`, `.zig-cache`/`zig-out`, guarded `.NET` `bin`/`obj` strictly beside `.csproj`/`.fsproj`/`.sln`, and surgical SwiftPM `.build` compiler/index outputs `out`, `index-build`, `arm64-apple-macosx`, `x86_64-apple-macosx`, `aarch64-unknown-linux-gnu`, `x86_64-unknown-linux-gnu`—never deleting `.build/checkouts`, `.build/repositories`, or `workspace-state.json`) up to 6 levels deep under user-configured workspace roots:
  - **macOS default roots:** `~/Projects`, `~/Developer`, `~/Code`, `~/GitHub`, `~/dev`, `~/workspace`, `~/Repos`, `~/www` + `~/.codex/worktrees`, `~/.claude/worktrees`, `~/.t3/worktrees`. **Excluded by default:** `~/Library/CloudStorage`, `~/Library/Mobile Documents`.
  - **Windows default roots:** `%USERPROFILE%\Projects`, `%USERPROFILE%\source\repos`, `%USERPROFILE%\Code`, `%USERPROFILE%\dev`, `%USERPROFILE%\GitHub`, `%USERPROFILE%\workspace`, `%USERPROFILE%\Repos` + `%USERPROFILE%\.codex\worktrees`, `%USERPROFILE%\.claude\worktrees`, `%USERPROFILE%\.t3\worktrees`. **Excluded by default:** `%OneDrive%`, `%OneDriveCommercial%`, `%USERPROFILE%\OneDrive*`, `%USERPROFILE%\Dropbox`, `%USERPROFILE%\Google Drive`, `%USERPROFILE%\iCloudDrive`.
  - **Linux default roots:** `~/Projects`, `~/dev`, `~/Code`, `~/GitHub`, `~/workspace`, `~/Repos`, `~/src`, `~/www` + `~/.codex/worktrees`, `~/.claude/worktrees`, `~/.t3/worktrees`. **Excluded by default:** `/run/user/*/gvfs`, `~/Dropbox`, `~/Nextcloud`.
  - Enforce strict safety guards on all three OSes: (1) 7-day project recency guard (`selected_by_default = false`), (2) nested `.git` / Git-tracked files / `FLAG_CLOUD_PLACEHOLDER` / deployment keypair (`*.pem`, `*.key`, `id_rsa`, `id_ed25519`, `*.p12`, `*.jks`) refusal, (3) Phase 3 whitelist enforcement and Operation History logging.
- **Acceptance Criteria:**
  - Artifacts modified < 7 days ago are returned with `selected_by_default = false`.
  - A `build/` folder containing a nested `.git` or `deploy.pem` is never offered for deletion.
  - SwiftPM `.build` purge preserves `checkouts/`, `repositories/`, and `workspace-state.json`.
  - Cloud-synced directories are skipped during default discovery on macOS, Windows, and Linux.
  - Custom scan roots persist in local preferences and override defaults when configured.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml purge`

### Task 4.3: Cross-Platform Installer & Disk Image Finder (`scanner-core`)
- **What to Do:** Create `scanner-core/src/cleaner/installers.rs` to scan bounded OS-specific user locations:
  - **macOS:** `~/Downloads`, `~/Desktop`, `~/Public`, `~/Library/Caches/Homebrew`, Mail Downloads, Telegram Desktop downloads — matching `.dmg`, `.pkg`, `.mpkg`, `.iso`, `.xip`, and verified installer `.zip`.
  - **Windows:** `%USERPROFILE%\Downloads`, `%USERPROFILE%\Desktop`, `%USERPROFILE%\Public`, Telegram Desktop downloads — matching `.msi`, `.msix`, `.msixbundle`, `.iso`, verified installer `.zip`, and setup/installer `.exe` **only** when the filename carries an explicit installer token (`setup`, `install`, `installer`, `redist`, `vcredist`, `bootstrapper`) or a verified PE installer marker (NSIS / Inno Setup / WiX Burn / InstallShield), keeping Desktop `.exe` entries unselected by default so portable tools are never accidentally targeted.
  - **Linux:** `~/Downloads`, `~/Desktop`, `~/Public`, Telegram Desktop downloads — matching `.deb`, `.rpm`, `.AppImage`, `.iso`, `.flatpakref`, and verified installer `.zip`.
  - Verify `.zip` archives using native, zero-subprocess Rust central-directory parsing inspecting at most the first 50 entries for OS installer payloads (`.app`/`.pkg`/`.dmg`/`.xip`/`.msi`/`.exe`/`.deb`/`.rpm`/`.AppImage`), skipping corrupt/encrypted/unreadable zips. Do not follow symlinks/junctions beneath scan roots; enforce a cumulative scan timeout (discarding partial/failed lists rather than pre-selecting them); verify file `(dev, ino)` / size identity immediately before moving to OS Trash / Recycle Bin. Expose via `care_ffi.rs`.
- **Acceptance Criteria:**
  - Finds OS-native installers regardless of age on macOS, Windows, and Linux.
  - Corrupt `.zip` files and normal document `.zip` files are skipped safely without panics.
  - Symlinks/junctions inside Downloads are never followed or unlinked outside root.
  - Confirmed removals verify file identity, move files to OS Trash / Recycle Bin, and log to Operation History.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml installers`

### Task 4.4: Project Artifacts, Installers & Storage Insights UI Integration (macOS, Windows, Linux)
- **What to Do:** Integrate Project Artifacts, Installers, and High-Impact Storage Insights into the existing Clean & Optimize flow (`CleanupView` / `SmartScanView` tabs or sub-sections) on all three platforms:
  - Project-grouped artifact list showing project path, artifact type badge, size, age, and "Active (< 7d)" unselected state, plus a "Configure Project Folders…" modal/sheet.
  - Installers list showing filename, source badge (Downloads / Desktop / Homebrew / etc.), size, date, Reveal in Finder/Explorer/File Manager, and Move to Trash / Recycle Bin.
  - High-Impact Storage Insights cards with Reveal actions.
- **Split:** 3 platform agents after Tasks 4.1–4.3 land:
  - **macOS:** `CleanupView.swift`, `SmartScanView.swift`, `CareStore.swift`, `CareEngine.swift`.
  - **Windows:** `ScannerNative.cs`, `CareClient.cs`, `AnalyzeCleanViews.cs`.
  - **Linux:** `care.rs`, `ui/mod.rs`.
- **Acceptance Criteria:**
  - Smart Scan overview includes Project Artifacts, Installers, and Storage Insights on macOS, Windows, and Linux.
  - Users can configure custom project folders, review grouped artifacts, and clean selected items with progress and cancellation support on all three OSes.
- **Checks:**
  - `swift test --package-path mac-app` (macOS)
  - `cargo test --manifest-path linux-app/Cargo.toml` (Linux)
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj` (Windows)

---

## Phase 5: Deep App Uninstaller with Associated Data Preview (macOS, Windows, Linux)

**Phase Description:** Upgrade the Applications uninstaller across all three operating systems from basic removal to a transparent, review-first uninstaller that discovers associated app data, protects shared/personal/high-value data by default, checks for running processes, and surfaces read-only config reference notices.

**Phase Acceptance Criteria:**
- Selecting Uninstall / Remove Data on an app opens a structured review modal on macOS, Windows, and Linux showing the app target, disposable app-owned state (selected by default), and held-back personal/shared data (unselected by default, opt-in per path).
- Browser profiles, VM disks, game libraries, shared App Groups/vendor folders, and known user-data caches are never pre-selected on any OS.
- Running apps are detected before uninstall and clearly flagged on all three OSes.
- All app-data removals route to Trash / Recycle Bin and are recorded in Operation History.

### Task 5.1: Cross-Platform Associated App Data Resolver & Shared-Data Guard (`scanner-core`)
- **What to Do:** Extend `scanner-core/src/system/apps.rs` with `inspect_app_removal(id)` returning an `AppRemovalPlan` and `uninstall_app_with_plan(id, approved_paths, trash_cb)` across all three OSes:
  - **macOS:**
    - Bundle target (`.app` + direct Finder alias in `/Applications` or `~/Applications`).
    - Disposable/app-owned state (default selected): exact bundle-ID matches—plus verified embedded extension/XPC bundle IDs read from inside the `.app` bundle starting with `<bundle_id>.` (never blind prefix matching)—in `~/Library/Caches`, `~/Library/Preferences/<id>.plist`, `~/Library/Saved Application State/<id>.savedState`, `~/Library/WebKit/<id>`, `~/Library/HTTPStorages/<id>`, `~/Library/Cookies/<id>.binarycookies`, `~/Library/Containers/<id>`, `~/Library/Application Scripts/<id>`, and `~/Library/LaunchAgents/<id>*.plist`.
    - Holdbacks (default unselected): user-data caches (`com.spotify.client`, `com.raycast.macos`, `MullvadBrowser`, `Buzz`), browser profile roots (Chrome/Brave/Edge/Opera/Vivaldi/Arc/Dia/Firefox/Zen/Orion/Safari Tech Preview/Kagi/Helium/DuckDuckGo), VM/game libraries (`com.utmapp.utm`, `VirtualBuddy`, `Whisky`, `CrossOver`, `OpenEmu`, `RetroArch`, `Dolphin`, `PrismLauncher`, `Minecraft`), all `~/Library/Group Containers/*`, and name-matched `Application Support`/`Logs` or folders shared with another installed app.
    - Running check via native process table + read-only `~/.zshrc`/`~/.bashrc`/`~/.zprofile` reference notices.
  - **Windows:**
    - Native Registry uninstall command + `InstallLocation`.
    - Associated app-data discovery in `%LOCALAPPDATA%\<AppName>`, `%APPDATA%\<AppName>`, and `%LOCALAPPDATA%\<AppName>\Cache*` (holding back browser profile roots, VM/game libraries, and multi-app publisher folders such as `Microsoft`, `Adobe`, `Google`, `JetBrains` unselected by default; checking against other installed Registry apps so shared folders are protected).
    - Running check via Win32 `CreateToolhelp32Snapshot` matching `InstallLocation` / executable name + read-only PowerShell `$PROFILE` reference notices.
    - Supports 2-step removal: launch native Windows uninstaller, then optionally move user-approved leftover AppData paths to Recycle Bin.
  - **Linux:**
    - Detect install source (Flatpak app ID, Snap, system package, or user-owned AppImage in `~/Applications` / `~/.local/bin` / `~/.local/share/applications/*.desktop`).
    - Associated user-data discovery in `~/.cache/<app>` (default selected except held-back caches), `~/.config/<app>`, `~/.local/share/<app>`, and `~/.var/app/<flatpak_id>` (held back unselected by default, plus browser/VM/game holdbacks and cross-check against remaining `.desktop` entries).
    - Running check via `/proc/*/comm` and `/proc/*/exe` + read-only `~/.bashrc`/`~/.zshrc` reference notices.
    - Provides exact copyable package-manager removal command (`flatpak uninstall`, `apt`/`dnf`/`pacman` guidance) for system-managed apps or direct XDG Trash removal for user-owned AppImages/`.desktop` files, plus XDG Trash removal for user-approved app-data paths.
  - Validate every path passed to `uninstall_app_with_plan` strictly against the server-derived plan for `id` + `platform/safety.rs` guards.
- **Acceptance Criteria:**
  - Never includes paths belonging to another installed app or OS-protected directories on macOS, Windows, or Linux.
  - Browser profiles, VM/game libraries, shared vendor/Group Containers, and held-back caches are never pre-selected on any OS.
  - `uninstall_app_with_plan` refuses any path not present in the server-derived plan for `id`.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml system::apps`

### Task 5.2: Deep Uninstall Review Modal UI (macOS, Windows, Linux)
- **What to Do:** Replace basic uninstall confirmations with a structured **Uninstall Review** sheet/modal on all three platforms:
  - Displays app icon/name, bundle/install size, and total reclaimable size.
  - Warns if the app is currently running (with a "Re-check" button).
  - Lists **App & Caches (Selected)** and **Personal Data (Kept by default)** as two collapsible sections with per-path checkboxes and Reveal-in-Finder/Explorer/File Manager buttons.
  - On Windows, offers "Run Uninstaller & Trash Selected Data"; on Linux, displays the copyable package-manager command (or Trash AppImage) alongside "Trash Selected User Data".
  - After uninstall, displays a summary toast/sheet including any read-only shell/profile reference notices.
- **Split:** 3 platform agents after Task 5.1 lands:
  - **macOS:** `AppsView.swift`, `CareStore.swift`, `CareEngine.swift`.
  - **Windows:** `ScannerNative.cs`, `CareClient.cs`, `SystemFooterViews.cs`.
  - **Linux:** `care.rs`, `ui/mod.rs`.
- **Acceptance Criteria:**
  - Users on macOS, Windows, and Linux can toggle individual personal data paths on or off before confirming.
  - Confirming moves only checked items to Trash / Recycle Bin and refreshes the Applications list and cached app count.
- **Checks:**
  - `swift build --package-path mac-app && swift test --package-path mac-app` (macOS)
  - `cargo test --manifest-path linux-app/Cargo.toml` (Linux)
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj` (Windows)

---

## Phase 6: Safe System Maintenance & Offline Git Worktree Inspector (macOS, Windows, Linux)

**Phase Description:** Enhance the `Speed` screen across all three OSes with broken-startup detection and a curated, safe OS-native maintenance catalog, and add a strictly offline Git Worktree Inspector in the Analyzer File Inspector on macOS, Windows, and Linux.

**Phase Acceptance Criteria:**
- `Speed` flags startup entries whose target executable no longer exists on macOS, Windows, and Linux, with one-click Reveal or safe removal.
- Maintenance tasks run individually or in batch on all three OSes, skip safely when owning apps are active, and report explicit outcomes (`applied` | `unchanged` | `skipped` | `unavailable`).
- Git Worktree Inspector runs only on user demand, uses zero network access, and works identically on macOS, Windows, and Linux.

### Task 6.1: Cross-Platform Broken Startup Audit & Safe Maintenance Catalog (`scanner-core`)
- **What to Do:**
  1. Extend `scanner-core/src/system/startup.rs` so each `StartupItem` includes `target_missing: bool`:
     - **macOS:** Verify `Program`/`ProgramArguments[0]` exists on disk; allow moving user-owned broken `~/Library/LaunchAgents/*.plist` to Trash.
     - **Windows:** Parse executable path from Registry `Run`/`Run32` command strings and Startup folder `.lnk` targets; verify existence on disk and allow disabling or removing broken HKCU entries.
     - **Linux:** Parse `Exec=` binary from `~/.config/autostart/*.desktop` (resolving PATH when bare); allow moving user-owned broken `.desktop` files to XDG Trash.
  2. Create `scanner-core/src/system/maintenance.rs` with a small, strictly safe catalog of bounded maintenance actions (each individually toggleable, with explicit `MaintenanceOutcome` status and timeout) across all 3 OSes:
     - **Thumbnail & Icon Cache Refresh:** macOS (`qlmanage -r` + IconServices); Windows (safe unlink of unlocked `thumbcache_*.db` / `iconcache_*.db` in `%LOCALAPPDATA%\Microsoft\Windows\Explorer`); Linux (`~/.cache/thumbnails` cleanup + `update-desktop-database` / `gtk-update-icon-cache` when present).
     - **DNS Cache Flush:** macOS (`dscacheutil -flushcache`); Windows (`ipconfig /flushdns` with `CREATE_NO_WINDOW`); Linux (`resolvectl flush-caches` when `systemd-resolved` is active, else `unavailable`).
     - **Idle App SQLite Vacuum:** Vacuum supported user app SQLite databases *only* after verifying the owning app is not running (macOS: Safari/Mail/Messages; Windows & Linux: Firefox/Thunderbird/Chromium-family profile DBs).
     - **OS Hygiene:** macOS (`DSDontWriteNetworkStores` / `DSDontWriteUSBStores` Finder toggle); Windows (stale Explorer recent/automatic-destinations cache cleanup); Linux (broken user symlinks audit in `~/.local/share/applications` + orphaned `~/.local/share/Trash/info` cleanup).
  3. Expose via `care_ffi.rs`.
- **Acceptance Criteria:**
  - Startup entries pointing to non-existent executables are flagged `target_missing = true` on macOS, Windows, and Linux.
  - SQLite vacuum is skipped with reason `"App is running"` when the owning process is active.
  - Every maintenance task respects timeouts and reports `applied`, `unchanged`, `skipped`, or `unavailable`.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml system::startup`
  - `cargo test --manifest-path scanner-core/Cargo.toml system::maintenance`

### Task 6.2: Broken Startup & Maintenance UI Integration (macOS, Windows, Linux)
- **What to Do:** Add a **Broken Startup Entries** badge/filter and a **System Maintenance** section (with individual toggles, Run Selected, and per-task outcome pills) inside `Speed` on all three platforms.
- **Split:** 3 platform agents after Task 6.1 lands:
  - **macOS:** `SpeedView.swift`, `CareStore.swift`, `CareEngine.swift`.
  - **Windows:** `ScannerNative.cs`, `CareClient.cs`, `SystemFooterViews.cs`.
  - **Linux:** `care.rs`, `ui/mod.rs`.
- **Acceptance Criteria:**
  - All three platforms display broken startup warnings, allow safe removal of user-owned broken entries, and run bounded maintenance tasks with clear status pills.
- **Checks:**
  - `swift test --package-path mac-app` (macOS)
  - `cargo test --manifest-path linux-app/Cargo.toml` (Linux)
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj` (Windows)

### Task 6.3: Offline Local Git Worktree Inspector (macOS, Windows, Linux)
- **What to Do:**
  1. **Core (`scanner-core/src/system/worktrees.rs` + `care_ffi.rs`):** Inspect a detected Git worktree directory strictly on demand and 100% offline. Invoke local `git` (macOS `/usr/bin/git`, Windows `git.exe` via PATH or `C:\Program Files\Git\cmd\git.exe` with `CREATE_NO_WINDOW`, Linux `git` via PATH) with strict safety flags (`GIT_NO_LAZY_FETCH=1`, `GIT_ALLOW_PROTOCOL=`, `--no-optional-locks`, `-c core.fsmonitor=false`, `-c core.hooksPath=/dev/null`, bounded 6s timeout) to report branch / `Detached HEAD`, working tree state (`Clean`, `Ignored files present`, `Local changes or untracked files`), lock or in-progress operation (`locked`, `MERGE_HEAD`, `rebase-merge`, `CHERRY_PICK_HEAD`, `BISECT_LOG`), cached upstream status (`0 ahead` vs `N ahead` vs `Contained in cached remote branch`), and conservative verdict (`Keep · <reason>` vs. `Clean · review for removal`).
  2. **UI Wiring (macOS, Windows, Linux):** Wire into the File Inspector when a `BloatKind::GitWorktree` folder is selected (inspection-only + Reveal in Finder/Explorer/File Manager; never auto-deletes worktrees).
- **Split:** Core first, then 3 platform UI agents: (1) macOS (`FileInspectorPopover.swift`), (2) Windows (`MainWindow.xaml.cs` / `AnalyzeCleanViews.cs`), (3) Linux (`explorer.rs`).
- **Acceptance Criteria:**
  - Never invokes network protocols, never fetches/pushes, never executes repository hooks, and never deletes a worktree automatically.
  - Dirty, locked, detached, or mid-rebase worktrees always receive a `Keep` verdict on macOS, Windows, and Linux.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml system::worktrees`
  - `swift test --package-path mac-app` (macOS)
  - `cargo test --manifest-path linux-app/Cargo.toml` (Linux)
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj` (Windows)

---

## Phase 7: Headless Offline CLI & Automated 3-OS Parity Gate

**Phase Description:** Expose `scanner-core`'s analyzer, dry-run cleanup, project purge, installers, and operation history through a lightweight, zero-network cross-platform CLI binary, and update the automated CI screen parity gate so every new UI surface is verified across macOS, Windows, and Linux.

**Phase Acceptance Criteria:**
- `diamonddisk-cli` builds and runs on macOS, Windows, and Linux with `--json` output and dry-run-by-default safety.
- `python3 scripts/check_screen_parity.py` verifies every new UI surface added in Phases 1–6 across macOS, Windows, and Linux and exits `0`.
- CI's zero-network-linkage privacy check and binary size ceilings pass on all three platforms.

### Task 7.1: Cross-Platform `diamonddisk-cli` Binary on `scanner-core`
- **What to Do:** Add `scanner-core/src/bin/diamonddisk-cli.rs` with subcommands:
  - `scan <path> [--json] [--depth N] [--min-size BYTES]` — runs the native `scanner-core` walker and prints top entries, bloat summary, large files, and explicit `scan_status` (`complete` | `partial` | `unavailable`).
  - `clean [--dry-run] [--json]` — previews (or executes with `--yes`) whitelisted-safe junk cleanup.
  - `purge [path...] [--dry-run] [--json]` — previews project build artifacts with age and safety guards.
  - `installers [--dry-run] [--json]` — lists discovered OS-native installer files.
  - `history [--json] [--limit N]` — prints local Operation History sessions.
  Keep zero new third-party dependencies (use existing `scanner-core` modules and `json.rs` serializer).
- **Acceptance Criteria:**
  - `diamonddisk-cli scan <dir> --json` emits valid JSON containing `scan_status`, `total_bytes`, `entries`, and `bloat_summary` on macOS, Windows, and Linux.
  - Running `clean`, `purge`, or `installers` without `--yes` performs a read-only dry-run and modifies 0 files.
  - Binary links zero networking libraries (passes existing offline privacy verification).
- **Checks:**
  - `cargo build --manifest-path scanner-core/Cargo.toml --bin diamonddisk-cli`
  - `cargo test --manifest-path scanner-core/Cargo.toml`
  - Smoke check: `./scanner-core/target/debug/diamonddisk-cli scan ./scanner-core/src --json`

### Task 7.2: Update Automated 3-Platform Parity Gate (`parity/screens.json` & CI)
- **What to Do:** Register every new UI surface and interactive feature added in Phases 1–6 (`Skipped Folders`, `Matches Only` filter bar, `Protected Paths` in Settings, `Cleanup History`, `Project Artifacts`, `Installers`, `Storage Insights`, `Uninstall Review`, `System Maintenance`, `Git Worktree Inspector`) under the appropriate `shared_chrome` / `sidebar_screens` sections in `parity/screens.json` with required UI-only markers for macOS, Windows, and Linux (respecting `linux_exclude` and `windows_exclude` so backend files cannot satisfy UI checks), and verify `scripts/check_screen_parity.py` passes cleanly.
- **Acceptance Criteria:**
  - `python3 scripts/check_screen_parity.py` exits `0` with `PASS` for macOS, Windows, and Linux on every registered surface.
  - Removing any new Windows or Linux UI renderer marker causes `check_screen_parity.py` to fail with exit code `1`.
- **Checks:**
  - `python3 scripts/check_screen_parity.py`

---

## Sequencing & Dependencies

```mermaid
flowchart LR
  P1["Phase 1: 3-OS Accuracy, Cloud Safety, Snapshots, Bloat Classifier"] --> P2["Phase 2: 3-OS Map Filters & Matches Only UI"]
  P1 --> P4["Phase 4: 3-OS Project Purge, AI Models, Insights & Installers"]
  P3["Phase 3: 3-OS Whitelist, Dry-Run & History"] --> P4
  P3 --> P5["Phase 5: 3-OS Deep App Uninstaller"]
  P1 --> P6["Phase 6: 3-OS Maintenance & Offline Worktrees"]
  P3 --> P6
  P4 --> P7["Phase 7: 3-OS CLI & Automated Parity Gate"]
  P5 --> P7
  P6 --> P7
```

- **Start with Phase 1 & Phase 3 in parallel:** They establish the shared `scanner-core` foundations (3-OS extent/mount/cloud/partial accounting, snapshot reports, verified bloat classification, fail-closed whitelist, and operation history) that Phases 2, 4, 5, 6, and 7 build upon cleanly.
- **Parallel platform execution:** After each phase's `scanner-core` task lands, macOS, Windows, and Linux UI tasks run in parallel against the same FFI/bridge contract and close with `python3 scripts/check_screen_parity.py`.
- **No external dependencies or network permissions required** across any phase.
