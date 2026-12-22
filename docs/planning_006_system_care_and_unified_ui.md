# Planning 006: System Care Suite & Unified UI for DiamondDisk

## Purpose

Expand `DiamondDisk` from a pure disk-space analyzer into a complete, ultra-fast, 100% offline disk analyzer and system-care suite across **macOS** (`mac-app`), **Windows** (`windows-app`), and **Linux** (`linux-app`), powered by the shared Rust `scanner-core` engine.

Every new capability must preserve DiamondDisk's four non-negotiable engineering constraints:

1. **Minimal binary size** — stay within the ~2–7 MB native binary envelope (zero WebView runtime, zero heavy Rust crates, zero `serde`/`serde_json` in `scanner-core`).
2. **Minimal RAM footprint** — stay within ~150 MB for 5M files, keeping `FileNode` strictly **24 bytes**, reusing `ScanTree` where safe, and bounding all candidate/result sets and I/O buffers.
3. **Maximum performance & speed** — use kernel-level walkers (`getattrlistbulk`, raw `$MFT`, `getdents64`), native OS APIs instead of spawning PowerShell/shell processes on hot paths, and zero-allocation streaming hash buffers.
4. **100% offline privacy invariant** — zero cloud services, zero telemetry, zero API keys, and **zero linked network libraries** in `scanner-core` or any frontend build across macOS, Windows, and Linux.

## Context

DiamondDisk already delivers kernel-speed volume scanning (`scanner-core`), multi-tab analysis workspaces, four live visualizations (Sunburst, Treemap, Circle Packing, Icicle), a zero-hitch Tree/List/Icon explorer, Live Monitor, Hidden Space breakdown, and a safe Trash Queue across macOS, Windows, and Linux.

Users managing disk space also need higher-level maintenance, cleanup, and system-health workflows without switching to heavy, subscription-gated, or cloud-connected utilities.

### Complete 12-Screen Capability Map

| # | Screen / Surface | Core Purpose & User Actions |
| :--- | :--- | :--- |
| 1 | **Volumes & Folders (Home)** | Two-panel volume picker, recent scans, folder dropzone, "Scan as Administrator" checkbox, 140×140 circular Scan button, quick jump to Smart Scan |
| 2 | **Active Scan Tab (`AnalysisSplitView`) & Space Map** | Multi-tab deep analyzer with 5 maps (Sunburst, Treemap, Circle Packing, Icicle, **Bubble Physics**), Tree/List/Icon explorer, Search, Inspector, Live Monitor, Hidden Space, Reclaimable hints (`≥ 50 MiB`), Home/Drive source switch |
| 3 | **Smart Scan Dashboard** | One-tap overview with eased reclaimable counter (flicker-free unit), Scan/Clean/Rescan capsule, live Bubble preview, and 4 stale-while-revalidate summary cards (Cleanup, Speed, Protection, Large/Unused Apps) |
| 4 | **Cleanup** | Categorized junk checklist (`Safe` / `Review` / `Permanent` pills), `~`-shortened locations, Select All/None, TCC/Admin hint banner, confirmation sheet, async progress + Cancel, toast summary of freed/skipped items |
| 5 | **Large Files** | Home + fixed drives, configurable `large_file_min_mb`, 6 kind filter pills with live counts, Largest/Oldest sort, real OS icons, drive badges, Reveal, multi-select, Stage to Trash Queue / Move to Trash |
| 6 | **Duplicates** | Exact SHA-256 content groups over user media roots, wasted-space header, 3-phase progress + Cancel, 30/page pagination, Keep-copy radio selector (newest default), group skip toggle, Reveal, Stage/Move copies to Trash |
| 7 | **Speed (Startup)** | Impact-grouped (`High` / `Medium` / `Low`) startup items, real app icons, toggle switches with per-item pending state, admin/UAC lock badges, inline error recovery on cancelled elevation, Refresh |
| 8 | **Applications** | Installed apps with real icons (gradient-initial fallback), version, publisher, size, last-used relative age, search + Size/Name/Last-used sort, Reveal, safe uninstall (Trash on macOS, native uninstaller on Windows) |
| 9 | **Protection** | Animated 0–100 score ring (Reduced Motion aware), OS security posture rows (Gatekeeper/XProtect/SIP/Firewall on macOS; Defender/SecurityCenter2/Firewall on Windows; UFW/firewalld + AppArmor/SELinux on Linux), freshness notes, Refresh |
| 10 | **Offline Smart Advisor** | Instant (< 5 ms), 100% local deterministic Q&A over scanned context with quick-prompt chips, plain-text answer, and `Safe` / `Review` / `Keep` verdict cards with one-click Reveal / Jump-to-Cleanup / Stage actions |
| 11 | **Settings** | Appearance (`Light`/`Dark`/`System`), Ambient Surface (`Mist`/`Grid`/`Dots`/`Grain`), Large File Min MB (10–100,000), Confirm Before Clean toggle, plus existing DiamondDisk preferences (units, threads, hidden files, truncation, exclusions, FDA/helper status) |
| 12 | **Feedback & Support** | Validated feedback form (`Idea`/`Bug`/`Love`, 1–5 rating, message, optional email, system-info toggle excluding home/username) → `0600` local JSON + `mailto:` launch; Support screen with allowlisted `https://` browser link |

---

## Overall Unified UI & Navigation Architecture

### Unified Desktop Shell Wireframe

```text
+---------------------------------------------------------------------------------------------------+
| [Sidebar Toggle]  DiamondDisk   | [Home] [Macintosh HD x] [Downloads x] [+]            [Settings] |  <- 32pt WorkspaceTabBar (always accessible for open scan tabs)
+----------------------+----------------------------------------------------------------------------+
|  DIAMONDDISK         |  CURRENT SCREEN HEADER (Title, Subtitle, Primary Action / Rescan / Filter) |
|                      +----------------------------------------------------------------------------+
|  ANALYZE             |                                                                            |
|  ● Volumes & Folders |                                                                            |
|  ○ Space Map         |                     MAIN CONTENT STAGE                                     |
|                      |                                                                            |
|  CLEAN & OPTIMIZE    |   • Volumes & Folders: Signature 2-pane picker + 140x140 Scan button       |
|  ○ Smart Scan        |   • Active Scan Tab:   Split View (5 Maps + Tree/List/Icon Explorer)       |
|  ○ Cleanup   [4.2GB] |   • Smart Scan:        Hero eased counter + Bubble preview + 4 cards       |
|  ○ Large Files       |   • Cleanup:           Safe / Review / Permanent checklist + Clean bar     |
|  ○ Duplicates        |   • Large Files:       Kind filter pills + Sort + Real icons + Select      |
|  ○ Advisor           |   • Duplicates:        Wasted header + Keep-newest groups + Select         |
|                      |   • Speed:             Impact-grouped startup toggles + Admin badges       |
|  SYSTEM              |   • Applications:      Real icons + Size + Last used + Uninstall           |
|  ○ Speed             |   • Protection:        0-100 Score ring + OS security status rows          |
|  ○ Applications      |   • Advisor:           Offline Q&A + Safe/Review/Keep verdict cards        |
|  ○ Protection        |                                                                            |
|                      |                                                                            |
|  ──────────────────  +----------------------------------------------------------------------------+
|  DRIVES              |  [Trash Queue Drawer] 3 items staged (1.84 GB)   [Move to Trash] [Clear]  |  <- Shared collapsible window-level drawer across Analyze, Large Files, Duplicates
|  Macintosh HD        +----------------------------------------------------------------------------+
|  [██████████░░░]     |  (Sapphire = Used, Amber = Reclaimable Junk, Track = Free)
|  612 / 994 GB        |
|  4.2 GB reclaimable  |
|                      |
|  [Feedback] [Support]|
+----------------------+
```

### Navigation & State Flow

```mermaid
flowchart LR
    SB["Left Sidebar (208pt, collapsible)"]
    TB["Top WorkspaceTabBar (32pt)"]
    TQ["Window-Level Global Trash Queue"]

    SB --> A1["Volumes & Folders (Home Split)"]
    SB --> A2["Space Map (Active Scan Tab / Home Bubbles)"]
    SB --> C1["Smart Scan Dashboard"]
    SB --> C2["Cleanup (Junk Categories)"]
    SB --> C3["Large Files"]
    SB --> C4["Duplicates"]
    SB --> C5["Offline Advisor"]
    SB --> S1["Speed (Startup)"]
    SB --> S2["Applications"]
    SB --> S3["Protection"]
    SB --> U1["Feedback / Support / Settings"]

    A1 -->|"Circular Scan Button"| TB
    TB -->|"Active Scan Tab"| SPLIT["AnalysisSplitView (5 Maps + Explorer)"]
    SPLIT --> TQ
    C3 -->|"Stage / Move to Trash"| TQ
    C4 -->|"Stage Copies to Trash"| TQ
    TQ -->|"Notify Matching Open Tabs"| SPLIT
    C2 -->|"Direct Cache Clean (with Confirm)"| CLEAN["care_start_junk_clean"]
    C1 -->|"One-Tap Safe Clean"| CLEAN
    C1 -->|"Click Summary Cards"| C2 & S1 & S3 & S2
    C5 -->|"Click Verdict Action"| C2 & SPLIT & TQ
```

### Cross-Platform Interaction & Visual Invariants

1. **Zero Double Chrome:** The collapsible Left Sidebar (`208pt` ↔ `56pt` icon rail via `Cmd+Opt+S` / `Ctrl+Shift+S`) owns mode navigation and the Drive Capacity Dock; the 32pt `WorkspaceTabBar` owns open Scan Tabs. Switching to any Care/System screen preserves all open Scan Tab arenas without dropping them.
2. **Window-Level `GlobalTrashQueue`:** Keyed by canonical `fullPath` with optional `(tabId, nodeId)` back-references. Deduplicates parent/child selections across Analyze, Large Files, and Duplicates, executes deletions off the main thread, and notifies any matching open `ScanTabSession` to call `markDeleted(nodeId:)`.
3. **Zero Idle GPU/CPU:** Ambient surface styles (`Mist`, `Grid`, `Dots`, `Grain`) use native gradients/patterns (zero WebGL shaders). Bubble Physics and animated counters respect OS Reduced Motion and pause their display links the moment motion settles.
4. **Consistent Shortcuts (`Cmd` on macOS, `Ctrl` on Windows/Linux):** `T` (New Scan / Volumes), `W` (Close Scan Tab), `F` (Search / Filter), `,` (Settings), `Backspace` (Stage to Trash Queue), `Opt/Shift + S` (Toggle Sidebar).

---

## Security & Accidental-Deletion Threat Model

Every destructive or privileged path in `scanner-core` and all three frontends MUST enforce these non-negotiable invariants:

| Threat / Risk | Mitigation Enforced |
| :--- | :--- |
| **Untrusted UI path injection** | `clean_junk`, `set_startup_item`, and `uninstall_app` accept opaque backend IDs only; paths and commands are always re-derived from backend-owned registries. |
| **Symlink / Junction / TOCTOU escape** | Never follow symlinks or Windows reparse points (`lstat` + canonical `realpath` containment). On Unix cache deletion, prefer `openat`/`O_NOFOLLOW`/`unlinkat` where applicable; refuse any target resolving outside `root`. |
| **Windows path spoofing & long paths** | Strip safe extended-length local drive prefixes (`\\?\C:\...` returned by `std::fs::canonicalize`) before lexical/canonical validation, while strictly rejecting UNC (`\\server\share`, `\\?\UNC\...`), device namespace (`\\.\...`), alternate data streams (second `:`), trailing dots/spaces (`Windows.`, `Users `), and `SUBST` virtual drives. Re-prefix `\\?\` when passing ≥260-char paths to Win32 wide APIs. |
| **User folder / Secret destruction** | Hard-block drive roots, home root, top-level user folders (`Desktop`, `Documents`, `Downloads`, `Pictures`, `Movies`/`Videos`, `Music`, `OneDrive*`, `iCloud Drive`, `Dropbox`, `Google Drive`, `Creative Cloud Files`, `AppData`, `Library`, `.Trash`, `.local`, `.config`), second-level `AppData/*` & `Library/*`, and secret/keychain dirs (`.ssh`, `.gnupg`, `Library/Keychains`, Windows `Protect`/`Credentials`). |
| **Sync-state & Package corruption** | Exclude macOS sync/transfer dirs (`com.apple.bird`, `CloudKit`, `com.apple.cloudd`, `com.apple.nsurlsessiond`, `com.apple.akd`, `FamilyCircle`) from `mac-caches`. Skip macOS packages (`.app`, `.photoslibrary`, `.imovielibrary`, `.fcpbundle`, `.logicx`, `.xcodeproj`, `.sparsebundle`, `.vmwarevm`, `.utm`) and `node_modules` in Duplicate Finder. |
| **Running-app temp file deletion** | Keep temp files where `max(mtime, birthtime) >= now - 24h` (handles unpacked archives with old mtimes). Snapshot fresh directories (`keep_dirs`) **before** unlinking any child so parent mtime bumps don't cause false deletes. |
| **Premature Old Downloads erasure** | Check `max(mtime, birthtime, atime) < now - 90d` recursively for folders; abort early on any fresh child; treat truncated/unreadable folders as in use. Run Recycle Bin / Trash emptying strictly **before** moving Old Downloads to Trash. |
| **Cloud placeholder mass-download** | Skip macOS dataless iCloud files (`st_blocks == 0`) and Windows cloud placeholders (`OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS`) before opening or hashing in Duplicate Finder. |
| **Hard-link data loss in Duplicates** | Deduplicate by `(dev, ino)` (`u64`) in Stage 1 so two hard links to the same inode are never reported as duplicates. |
| **NTLM / SMB credential leak via icons** | Block indirect icon extensions (`.url`, `.website`, `.scf`, `.library-ms`, `.searchconnector-ms`, `.appref-ms`, `.application`, `.theme`, `.themepack`, `.deskthemepack`, `.desktop`, `.ini`, `.inf`), UNC/ADS paths, off-drive `.lnk` targets, and macOS autofs mounts (`/net`, `/Network`, `/home`) in all icon extractors. |
| **Linux XDG Trash corruption / `EXDEV`** | Emptying Trash removes both `files/` and `info/*.trashinfo`. Moving to Trash writes valid `.trashinfo` and handles cross-mount `EXDEV` via mount-local `.Trash-$UID` without silent permanent deletion. |
| **Privilege & Command injection** | Keep `DiamondDiskHelper` strictly read-only for scanning. Validate macOS LaunchAgent labels (`^[A-Za-z0-9][A-Za-z0-9._-]{0,200}$`) and `.plist` filenames before any `launchctl` or elevated call. Allowlist external URLs strictly to `https://` and `mailto:`. |
| **FFI use-after-free & mutation races** | Clone `Arc<RwLock<Option<ScanTree>>>` out of `ScanHandle` synchronously before spawning async `large_files` workers so closing a tab mid-query can never cause use-after-free. Serialize destructive operations (`junk_clean`, `uninstall_app`, `set_startup_item`) so concurrent clicks never race on disk. |
| **Hung OS subprocesses** | Every OS CLI probe (`launchctl`, `plutil`, `mdls`, `spctl`, `csrutil`, `socketfilterfw`, `ufw`/`firewall-cmd`) runs through a bounded-timeout, stdout-capped helper (`run_command_timeout`) that kills and reaps hung children. |

---

## Performance, RAM & Binary Size Budgets

| Metric | Budget | Measurement |
| :--- | :--- | :--- |
| `libscanner_core.a` release delta (all new core modules combined) | ≤ +350 KB (stripped, LTO fat) | `ls -l scanner-core/target/current/libscanner_core.a` before vs after |
| `FileNode` / `DirEntryMeta` struct sizes | Strictly 24 bytes / 16 bytes | Compile-time `const _: () = assert!(...)` |
| Base volume scan RSS (5M files) | No regression vs v0.1.8 (~150 MB) | `scanner-bench --print-rss` |
| Junk scan (typical dev machine) | < 400 ms macOS/Linux, < 1.2 s Windows | `scanner-bench --junk` |
| Large Files query from existing `ScanTree` (5M nodes) | < 50 ms, peak extra RAM < 2 MB | `scanner-bench --large-files` |
| Duplicate finder hash buffers | ≤ 1 MiB reusable buffer per worker thread | Integration bench + RSS delta |
| Privacy audit | 0 linked network symbols/libs on macOS, Linux, and Windows | `bash scripts/privacy_audit.sh` + Linux/Windows symbol checks |

---

## Phase 1: Core Safety, Environment, Zero-Dep Primitives & Async FFI Foundation (`scanner-core`)

### Task 1.1: Path Safety & Accidental-Deletion Guardrails
- **Description:** Expand `scanner-core/src/platform/safety.rs` to implement the full accidental-deletion protection matrix:
  - Protected top-level user folders, second-level `AppData/*` & `Library/*` roots, and secret/credential directories (`.ssh`, `.gnupg`, `Library/Keychains`, Windows `Protect`/`Credentials`).
  - Data-drive OS/installer/metadata top-level blocklists (`$`-prefixed on Windows, `.`-prefixed on macOS, `Backups.backupdb`, cloud-sync roots, redirected known folders).
  - Windows lexical & canonical guards: normalize extended-length local drive paths (`\\?\C:\...`, which `std::fs::canonicalize` always returns on Windows) to `C:\...` for validation, while strictly rejecting UNC (`\\server\share`, `\\?\UNC\...`), device namespace (`\\.\...`), alternate data streams (second `:`), trailing dots/spaces, and re-verifying after canonical `realpath` resolution so 8.3 short names and parent junctions cannot bypass checks.
  - Expose `is_safe_user_path(path, home, data_drives)` and `is_safe_cache_target(target, root)`.
- **Target files:** `scanner-core/src/platform/safety.rs`, `scanner-core/src/platform/mod.rs`.
- **Acceptance Criteria:**
  - All existing `safety.rs` tests pass.
  - Unit tests cover home root, drive roots, top-level protected folders, secret dirs & children, Windows `\\?\C:\...` normalization vs `\\?\UNC\...` / `\\.\...` / ADS / trailing-dot / 8.3 rejection, macOS `/Applications` root, and symlink escapes outside `root`.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml platform::safety`

### Task 1.2: Cross-Platform Environment, Known Folders, Fixed Drives & Cloud-Placeholder Detection
- **Description:** Create `scanner-core/src/env.rs` providing zero-dependency shared OS utilities:
  - `home_dir()`, `user_temp_dir()` (refuses drive roots, home, or known user folders if `TMPDIR`/`%TEMP%` is misconfigured), `local_app_data()`, `roaming_app_data()`.
  - `known_folders()` (`desktop`, `documents`, `downloads`, `pictures`, `videos`, `music`) honoring `XDG_*` on Linux, `SHGetKnownFolderPath`/env on Windows, and standard macOS paths.
  - `same_path(a, b)`, `is_inside(parent, child)`, `is_real_dir(p)`, `display_path(p)` (replaces home prefix with `~`).
  - `data_drive_mounts()` reusing `list_volumes()` to return fixed, writable, non-system local drives (`MEDIA_SSD`/`MEDIA_HDD`), filtering out `SUBST` drives (Windows `realpath` check), network/removable/optical drives, macOS mounted `.dmg` disk images (via `hdiutil info` through `run_command_timeout`), and Time Machine volumes (`Backups.backupdb` / Time Machine name patterns).
  - `is_cloud_placeholder(path, meta)` (macOS `st_blocks == 0` dataless check; Windows `FILE_ATTRIBUTE_OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS`).
  - `run_command_timeout(program, args, timeout, max_stdout_bytes)`: spawns a subprocess without shell, enforces a hard wall-clock timeout and stdout byte cap, and kills/reaps hung children so broken Spotlight/OS tools never wedge a worker thread.
- **Target files:** `scanner-core/src/env.rs`, `scanner-core/src/lib.rs`.
- **Acceptance Criteria:**
  - Zero new external crates added.
  - `user_temp_dir()` falls back safely on bad `TMPDIR`/`TEMP` values.
  - `is_inside()` rejects sibling prefix collisions (`/Users/a` vs `/Users/ab`) and self-equality.
  - `display_path()` redacts the home directory prefix on Unix and Windows.
  - `run_command_timeout` kills a long-sleeping child within the timeout window and returns a timeout error.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml env::`

### Task 1.3: Zero-Dependency JSON Writer & Minimal Windows Binding Features
- **Description:**
  - Create `scanner-core/src/json.rs` (~80–120 LOC, zero external crates): a compact RFC 8259 `JsonWriter` supporting nested objects, arrays, escaped UTF-8 strings (including control chars `< 0x20`), signed/unsigned integers, booleans, and nulls.
  - Add only `Win32_System_Registry`, `Win32_UI_Shell`, and `Win32_System_Com` to `[target.'cfg(target_os = "windows")'.dependencies]` in `scanner-core/Cargo.toml`.
- **Target files:** `scanner-core/src/json.rs`, `scanner-core/src/lib.rs`, `scanner-core/Cargo.toml`.
- **Acceptance Criteria:**
  - `scanner-core/Cargo.toml` adds zero new crates (no `serde`, no `serde_json`).
  - `JsonWriter` unit tests verify valid JSON escaping for quotes, backslashes, newlines, control chars, and multi-byte UTF-8.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml json::`

### Task 1.4: Zero-Dependency Streaming Hasher (64 KiB Edge Hash + Pure-Rust/CommonCrypto SHA-256)
- **Description:** Create `scanner-core/src/hash.rs` (~150–200 LOC, zero external crates):
  - `partial_hash(path, size, edge_buf: &mut [u8; 65536])`: hashes file size + first 64 KiB + last 64 KiB (single read if `size <= 64 KiB`) using `rustc-hash` / splitmix64 mixing.
  - `full_sha256(path, io_buf: &mut [u8])`: streaming FIPS 180-4 SHA-256 using caller-owned reusable 1 MiB buffer (zero per-file heap allocation), delegating to hardware-accelerated macOS `CommonCrypto` (`CC_SHA256_*` in system `libSystem`) on `cfg(target_os = "macos")` and pure Rust on Windows/Linux.
- **Target files:** `scanner-core/src/hash.rs`, `scanner-core/src/lib.rs`.
- **Acceptance Criteria:**
  - Matches NIST SHA-256 test vectors (empty, `"abc"`, 1M `'a'`).
  - `partial_hash` distinguishes files differing only in first or last 64 KiB and handles files `< 64 KiB` without out-of-bounds seeks.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml hash::`

### Task 1.5: Reusable Async `CareTaskHandle` Engine, Concurrency Guard & `CareContextCache`
- **Description:** Create `scanner-core/src/care_task.rs` mirroring `ScanHandle` for all non-instant care operations (`junk_scan`, `junk_clean`, `large_files`, `duplicates`, `apps_list`):
  - Holds `Arc<AtomicBool>` cancel flag, `Mutex<CareProgressState>` (state: `Running`/`Done`/`Cancelled`/`Error`, `done`, `total`, phase string, current display path, throttled to ≤ ~8 Hz), `Mutex<Option<String>>` JSON result/error payload, and `Option<JoinHandle<()>>`.
  - Enforce a mutation lock (`AtomicBool` / `Mutex`) serializing destructive operations (`junk_clean`, `uninstall_app`, `set_startup_item`) so double-clicks or concurrent UI triggers never race on disk.
  - Maintain a lightweight process-level `CareContextCache` (`RwLock<CareSnapshot>`) storing the latest bounded results of `junk_scan` (including per-root measured bytes), `space_summary`, `large_files`, `duplicates`, `apps_list`, and `protection` (invalidated/updated after `junk_clean` or `uninstall_app`), so the Offline Smart Advisor and Space Map reclaimable byte roll-up read fresh context with zero extra disk walks or FFI JSON round-trips.
  - Dropping or freeing a running handle sets cancel and joins safely without leaking threads or memory.
- **Target files:** `scanner-core/src/care_task.rs`, `scanner-core/src/lib.rs`.
- **Acceptance Criteria:**
  - Unit tests verify progress polling, mid-flight cancellation, concurrent mutation rejection, `CareContextCache` updates, result take-once semantics, and panic-safe error capture.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml care_task::`

### Task 1.6: Cross-Platform Native Trash Abstraction & macOS Callback Bridge
- **Description:** Create `scanner-core/src/platform/trash.rs` providing `move_to_trash(path, trash_cb)`:
  - Define the explicit `trash_cb` C status contract: `0 = ok, 1 = locked/in-use, 2 = denied/TCC, 3 = gone, 4 = other error`.
  - If `trash_cb: Option<extern "C" fn(*const c_char) -> i32>` is supplied (used on macOS to invoke `FileManager().trashItem(at:)` with zero ObjC in Rust), validate safety first and invoke `trash_cb`.
  - On Windows (`trash_cb == None`): initialize COM on the worker thread with an RAII `CoInitializeEx(COINIT_APARTMENTTHREADED)` / `CoUninitialize()` guard, then move to Recycle Bin via native COM `IFileOperation` with `FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT` (aborting safely instead of silently permanently deleting if the file exceeds Recycle Bin capacity or the bin is disabled; fallback `SHFileOperationW` must double-NUL terminate `pFrom` and reject >260-char paths safely rather than nuking).
  - On Linux (`trash_cb == None`): implement FreeDesktop Trash Spec 1.0 (`~/.local/share/Trash/files/` + `info/*.trashinfo`) with proper URL percent-encoding of `Path=`, atomic `.trashinfo` creation (`OpenOptions::create_new(true)`) before `rename` to prevent collision TOCTOU, and mount-local `.Trash-$UID` fallback on `EXDEV`.
  - Classify errors into `ok`, `locked`, `blocked`, `gone`, `failed`.
- **Target files:** `scanner-core/src/platform/trash.rs`, `scanner-core/src/platform/mod.rs`.
- **Acceptance Criteria:**
  - Refuses symlinks and unsafe paths before touching OS trash APIs.
  - Linux unit tests verify percent-encoded `Path=` (spaces, `%`, Unicode), atomic `.trashinfo` collision deduplication, and non-destructive error handling.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml platform::trash`

### Task 1.7: Complete C FFI Surface, Header Sync (`scanner_core.h`) & C# P/Invoke Contract
- **Description:** Create `scanner-core/src/care_ffi.rs` exposing all null-safe, `catch_unwind`-wrapped entry points and update `cbindgen.toml`, `mac-app/Sources/CScannerCore/scanner_core.h`, and `windows-app/DiamondDisk.Core/ScannerNative.cs`:
  - Async task API: `care_task_poll`, `care_task_cancel`, `care_task_take_result_json`, `care_task_free`, `scanner_free_string`.
  - Async launchers: `care_start_junk_scan`, `care_start_junk_clean`, `care_start_space_summary(scan_handle_opt, root_opt)` (clones `Arc<RwLock<Option<ScanTree>>>` synchronously if provided), `care_start_large_files` (clones `Arc<RwLock<Option<ScanTree>>>` synchronously before spawning the worker thread so `scanner_free(scan_handle)` mid-query can never cause use-after-free), `care_start_duplicates`, `care_start_apps_list`.
  - Sync fast API: `care_reclaimable_bytes_for_path(path) -> u64` (O(K_junk_roots) roll-up from `CareContextCache` returning exact reclaimable bytes for any ancestor/folder bubble in < 0.1 ms), `care_list_startup_json`, `care_set_startup_item`, `care_uninstall_app`, `care_get_protection_json`, `care_local_advice_json`, `care_save_feedback_json`, `care_is_allowed_external_url`.
  - Add `"CareTaskHandle"` and `"CareProgress"` to `[export] include` in `scanner-core/cbindgen.toml` so `just header` emits them into `scanner_core.h`.
- **Target files:** `scanner-core/src/care_ffi.rs`, `scanner-core/src/lib.rs`, `scanner-core/cbindgen.toml`, `mac-app/Sources/CScannerCore/scanner_core.h`, `windows-app/DiamondDisk.Core/ScannerNative.cs`.
- **Acceptance Criteria:**
  - `scanner_core.h` compiles without errors in `CScannerCore` and matches `ScannerNative.cs`.
  - Null pointers and invalid UTF-8 never panic across FFI.
- **Checks:**
  - `cargo test --manifest-path scanner-core/Cargo.toml care_ffi::`
  - `swift build --package-path mac-app`

---

## Phase 2: Core Cleaning & File-Discovery Engines (`scanner-core`)

### Task 2.1: Declarative Cross-Platform Junk Category Registry & Space-Map Reclaimable Matcher
- **Description:** Implement `scanner-core/src/cleaner/rules.rs` defining all OS junk categories as static structs (zero regex crate):
  - **Windows:** `win-temp` (24h keep-newer), `win-system-temp` (24h keep-newer), `browser-cache` (Chrome, Edge, Brave, Vivaldi all profiles `Default`/`Profile N`/`Guest Profile`/`System Profile` + user-data shader caches; Opera Stable/GX; Firefox `cache2`), `app-cache` (Discord, Slack, Teams classic & MSIX, Spotify classic & Store, VS Code, Zoom logs), `crash-reports` (`CrashDumps`, `WER\ReportArchive`, `WER\ReportQueue`), `win-update` (`SoftwareDistribution\Download`, `safe: false`, admin note), `dev-cache` (`npm-cache`, `pip`, `Yarn`, `pnpm`, `.gradle/caches`, `safe: false`), `recycle-bin` (`safe: false`, permanent), `old-downloads` (90+ days, `safe: false`, Trash).
  - **macOS:** `mac-caches` (`~/Library/Caches` excluding browser, dev, and sync/state dirs `com.apple.bird`, `CloudKit`, `com.apple.cloudd`, `com.apple.nsurlsessiond`, `com.apple.akd`, `FamilyCircle`), `mac-logs` (`~/Library/Logs`), `browser-cache` (Chrome, Brave, Edge, Arc, Safari, Firefox, Vivaldi, Opera across `Caches` and `Application Support`), `xcode` (`DerivedData`, `iOS DeviceSupport`, `CoreSimulator/Caches`, `safe: false`), `dev-cache` (`.npm/_cacache`, `Yarn`, `pnpm`, `pip`, `.gradle/caches`, `safe: false`), `trash` (`~/.Trash`, `safe: false`, permanent), `old-downloads` (90+ days, Trash).
  - **Linux:** `linux-cache` (`~/.cache` excluding browser/dev overlaps), `linux-logs` (user app logs), `browser-cache` (Chrome, Chromium, Brave, Firefox, Vivaldi under `~/.cache`), `dev-cache` (`.npm/_cacache`, `.cache/pip`, `.cache/yarn`, `.local/share/pnpm/store`, `.gradle/caches`, `safe: false`), `trash` (`~/.local/share/Trash/files` + `info`, `safe: false`, permanent), `old-downloads` (90+ days, Trash).
  - Provide fast `reclaimable_bytes_for_path(path, cached_junk_roots) -> u64` roll-up for Space Map / Bubble `−XX GB` badges (summing cached junk-root bytes whose path is equal to or inside `path`, zero extra disk walk).
- **Target files:** `scanner-core/src/cleaner/mod.rs`, `scanner-core/src/cleaner/rules.rs`, `scanner-core/src/lib.rs`.
- **Acceptance Criteria:**
  - No directory is double-counted across categories on any OS.
  - All 6 macOS sync/state dirs are excluded from `mac-caches`.
  - Symlinks and missing roots are skipped safely during root discovery.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml cleaner::rules`

### Task 2.2: Parallel Junk Measurer with 24h Freshness, Exclusions & TCC Tracking
- **Description:** Implement `scanner-core/src/cleaner/scan.rs`:
  - Walk resolved real roots using bounded parallelism (`crossbeam-deque`) with `lstat` symlink refusal, depth-1 exclusion sets, `1_500_000` entry cap per category, `AtomicBool` cancellation, and throttled progress updates (≤ 8 Hz).
  - Enforce freshness cutoff `max(mtime, birthtime) >= now - keep_newer_than_ms` so measured bytes match what `clean` will actually remove.
  - Record per-category `permission_denied: bool` when `EPERM`/`EACCES` blocks a root so macOS/Windows UIs can show a Full Disk Access / Admin hint.
  - Return categories sorted descending by `size_bytes`.
- **Target files:** `scanner-core/src/cleaner/scan.rs`.
- **Acceptance Criteria:**
  - Temp files created or modified within 24h are excluded from both byte size and top-level item count.
  - Tempdir fixture tests verify exact byte/count totals, exclusion matching, cancellation, and symlink refusal.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml cleaner::scan`

### Task 2.3: Recursive 90-Day Old Downloads Detector with Early Abort & Truncation Safety
- **Description:** Implement `scanner-core/src/cleaner/downloads.rs`:
  - Inspect top-level entries in `known_folders().downloads`, ignoring `desktop.ini`, `thumbs.db`, `.ds_store`, `.localized` and skipping symlinks.
  - For files: include only if `max(mtime, birthtime, atime) < now - 90d`.
  - For directories: walk up to `200_000` entries with early abort the instant any nested file has `max(mtime, birthtime, atime) >= now - 90d`; treat truncated or unreadable folders as **in use** (never include).
  - Filter final list through `is_safe_user_path`.
- **Target files:** `scanner-core/src/cleaner/downloads.rs`.
- **Acceptance Criteria:**
  - A directory containing 99 old files and 1 recently opened file is excluded.
  - Truncated walks are never returned for trashing.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml cleaner::downloads`

### Task 2.4: Native Windows Recycle Bin & Unix/Linux XDG Trash Measurer & Emptier
- **Description:** Implement `scanner-core/src/cleaner/bin.rs`:
  - **Windows:** measure Recycle Bin via native `SHQueryRecycleBinW` and empty via `SHEmptyRecycleBinW` (`SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND`) — zero PowerShell spawn.
  - **macOS:** measure and empty `~/.Trash` entries safely (skipping symlinks, reporting `permission_denied` if TCC blocks `~/.Trash`).
  - **Linux:** measure `~/.local/share/Trash/files` and empty both `files/` and matching `info/*.trashinfo` atomically so ghost items never remain in file managers.
- **Target files:** `scanner-core/src/cleaner/bin.rs`.
- **Acceptance Criteria:**
  - Linux emptying leaves zero orphaned `.trashinfo` files.
  - Windows compiles with zero PowerShell invocations.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml cleaner::bin`

### Task 2.5: Hardened Cache Cleaner with TOCTOU/Symlink Refusal, Fresh-Dir Snapshot & Strict Ordering
- **Description:** Implement `scanner-core/src/cleaner/clean.rs`:
  - Accept only category IDs; re-derive all root paths strictly from `rules.rs`.
  - Sort selected categories so `recycle`/`trash` runs strictly **before** `old-downloads`.
  - For every cache entry: verify `lstat` (non-symlink) + canonical `realpath` containment (`is_safe_cache_target`); on Unix prefer `openat`/`O_NOFOLLOW`/`unlinkat` for directory traversal/unlinking to close TOCTOU gaps.
  - When `keep_newer_than_ms` is set, snapshot fresh directories (`keep_dirs`) **before** unlinking any file so parent mtime updates don't hide fresh folders.
  - On Windows, retry `ERROR_ACCESS_DENIED` read-only files once after clearing the read-only attribute; classify locked files as `locked` and skip safely.
  - Remove empty non-kept directories bottom-up (deepest first).
  - Move `old-downloads` via `platform::trash::move_to_trash(path, trash_cb)`.
  - Return `CleanResult { freed, removed, failed, skipped_notes }`.
- **Target files:** `scanner-core/src/cleaner/clean.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Symlinks pointing outside `root` increment `refused` and leave target untouched.
  - Fresh temp files and fresh empty subdirs survive cleaning.
  - Ordering test proves `old-downloads` runs strictly after `trash`/`recycle`.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml cleaner::clean`

### Task 2.6: Large Files Top-N Engine (`ScanTree` Oversample Fast Path + Multi-Drive Fallback)
- **Description:** Implement `scanner-core/src/large_files.rs`:
  - Compile-time `match` extension classifier for all 8 kinds: `video`, `archive`, `disk-image`, `installer`, `audio`, `photo`, `document`, `other`.
  - Bounded min-heap (`BinaryHeap<Reverse<Candidate>>`) keeping memory O(300).
  - **Fast path (active `ScanTree`):** clone the `Arc<RwLock<Option<ScanTree>>>` from `ScanHandle` synchronously on launch (tab-close safe); scan non-dir/non-deleted/non-virtual nodes skipping caches/temp/Trash/OS roots; oversample top `max_results * 2` where `allocated_bytes >= min_bytes / 2` (accounting for APFS/NTFS compression), then call `fs::symlink_metadata` **only** on those ~600 candidates to get exact logical `st_size`, `mtime`, and `atime`, filtering `logical_size >= min_bytes` and trimming to top `max_results`.
  - **Fallback path (no `ScanTree`):** bounded parallel walk across `home_dir()` + fixed `data_drive_mounts()` skipping caches, temp, Trash, OS roots, and system files (`pagefile.sys`, `hiberfil.sys`, `swapfile.sys`, `DumpStack.log*`), capped at 4M entries total (2M per root).
- **Target files:** `scanner-core/src/large_files.rs`, `scanner-core/src/lib.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Querying a 5M-node `ScanTree` completes in < 50 ms with < 2 MB temporary heap allocation.
  - Compressed files whose logical size ≥ `min_bytes` are not missed.
  - Cancellation via `AtomicBool` halts fallback walks promptly.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml large_files::`

### Task 2.7: Exact Duplicate Finder — Stage 1 Direct Media Walk, Exact Size Bucketing & Safety Filters
- **Description:** Implement Stage 1 in `scanner-core/src/duplicates.rs`:
  - Deduplicate the 6 user media roots (`Desktop`, `Documents`, `Downloads`, `Pictures`, `Movies`/`Videos`, `Music`), dropping nested roots so nothing is walked twice.
  - Walk directly with `lstat` (never relying on `ScanTree` allocated bytes) to read exact logical `st_size`, `(dev, ino)` (`u64`), and cloud-placeholder flags.
  - Skip hidden entries (`.`-prefixed), `node_modules`, `$recycle.bin`, `system volume information`, `__pycache__`, `bower_components`, macOS bundle/library packages (`.app`, `.photoslibrary`, `.imovielibrary`, `.fcpbundle`, `.logicx`, `.xcodeproj`, `.sparsebundle`, `.vmwarevm`, `.utm`, etc.), symlinks/junctions, files `< min_bytes` (default 1 MiB), macOS dataless iCloud files (`st_blocks == 0`), Windows cloud placeholders (`OFFLINE | RECALL_*`), and hard-link duplicates (`(dev, ino)` set).
  - Bucket by exact logical `st_size`, keeping only buckets with `len > 1`, capped at `400_000` files.
- **Target files:** `scanner-core/src/duplicates.rs`, `scanner-core/src/lib.rs`.
- **Acceptance Criteria:**
  - Two hard links to the same inode are never placed in the same size bucket.
  - Files inside `.app` / `.photoslibrary` / `node_modules` / hidden dirs are never included.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml duplicates::stage1`

### Task 2.8: Exact Duplicate Finder — Stages 2 & 3 Parallel Edge + SHA-256 Hashing & Grouping
- **Description:** Complete `scanner-core/src/duplicates.rs`:
  - **Stage 2:** parallel 6-worker 64 KiB head+tail `partial_hash` using reusable stack/thread-local 64 KiB buffers; keep only `(size, partial_hash)` groups with `len > 1`.
  - **Stage 3:** parallel 4-worker streaming `full_sha256` using reusable 1 MiB buffers; group by exact SHA-256 digest.
  - Sort files inside each group newest-modified first; sort groups by wasted bytes `size * (count - 1)` descending; cap at `max_groups` (default 200); emit throttled phase progress (`Looking for files` → `Comparing files` → `Checking contents`) and honor `AtomicBool` cancel.
- **Target files:** `scanner-core/src/duplicates.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Files with identical size and identical head/tail 64 KiB but differing middle bytes are never reported as duplicates.
  - True byte-identical files are grouped accurately and sorted by wasted bytes descending.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml duplicates::`

### Task 2.9: Lightweight 2-Level Space Map Summary (`scanner-core/src/space_summary.rs`)
- **Description:** Implement `scanner-core/src/space_summary.rs` backing Smart Scan's live Bubble preview and cold-launch Space Map (when no full `ScanTabSession` is open yet) without allocating a multi-million-node `ScanTree`:
  - **Fast path (active `ScanTree` covering `root`):** clone `Arc<RwLock<Option<ScanTree>>>` synchronously; extract top 12 children + `N more`, `Loose files` (files `< 256 MiB` grouped), `reclaimable_bytes_for_path` per bubble from `CareContextCache`, and `System & apps` / `Hidden & reserved` remainder in < 5 ms.
  - **Cold-launch fallback (no `ScanTree`):** bounded parallel walk (`MAX_ENTRIES = 2_000_000`) accumulating only a 2-level child bucket map (< 4 MB RAM), skipping OS metadata/virtual mounts (`/System/Volumes`, `$Recycle.Bin`, `.Spotlight-V100`, etc.) and honoring `AtomicBool` cancel.
  - Wire async `care_start_space_summary`.
- **Target files:** `scanner-core/src/space_summary.rs`, `scanner-core/src/lib.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Cold-launch Home Space Map returns top 12 + `N more` + remainder bubble using < 4 MB temporary RAM.
  - Active `ScanTree` fast path completes in < 5 ms with zero disk I/O.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml space_summary::`

---

## Phase 3: System Maintenance, Security Posture & Offline Intelligence (`scanner-core/src/system/`)

### Task 3.1: Startup Impact Classifier, Pretty-Name Normalizer & Cross-Platform Model
- **Description:** Create `scanner-core/src/system/mod.rs` and `scanner-core/src/system/startup.rs` defining `StartupItem { id, name, command, location, enabled, impact, can_toggle, needs_admin }`:
  - Impact classifier (`High` for heavy sync/chat/game/IDE/cloud launchers; `Low` for updaters/helpers/tray/audio/bluetooth agents; `Medium` otherwise), sorted `High → Medium → Low` then alphabetically.
  - Pretty-name cleanup (`MicrosoftEdgeAutoLaunch_<hex>` → `Microsoft Edge`, `electron.app.Foo` → `Foo`, macOS `.app` bundle name extraction).
  - Server-side `Mutex<FxHashMap<String, StartupTarget>>` so toggling only ever accepts verified opaque IDs.
- **Target files:** `scanner-core/src/system/mod.rs`, `scanner-core/src/system/startup.rs`, `scanner-core/src/lib.rs`.
- **Acceptance Criteria:**
  - Unit tests cover impact ranking, sorting, pretty-name normalization, and rejection of unknown IDs.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml system::startup`

### Task 3.2: Startup Platform Backends (macOS LaunchAgents, Windows Native Registry, Linux XDG)
- **Description:** Implement OS backends under `scanner-core/src/system/`:
  - **macOS:** enumerate `~/Library/LaunchAgents/*.plist` and `/Library/LaunchAgents/*.plist` (skip symlinks), parse binary and XML plists natively via system `CoreFoundation` (`CFPropertyListCreateWithData` — zero `plutil` subprocesses, zero crates), inspect `launchctl list` + `launchctl print-disabled gui/<uid>` (via `run_command_timeout`), toggle with `launchctl enable/disable` + `bootstrap/bootout`. Enforce strict allowlist (`^[A-Za-z0-9][A-Za-z0-9._-]{0,200}$`) on label and `.plist` filename; request standard macOS admin authorization only for `/Library/LaunchAgents` (keeping `DiamondDiskHelper` read-only).
  - **Windows:** native `windows-sys` Registry (`RegOpenKeyExW`, `RegEnumValueW`, `RegSetValueExW` — zero `reg.exe`/`chcp.com` spawn) for `HKCU`/`HKLM` `Run`/`Run32` and 12-byte `StartupApproved` binary state (`0x02`/`0x03`), plus Startup folder entries (`%APPDATA%`/`%ProgramData%`). Handle UAC elevation for `HKLM` and verify final registry state after write.
  - **Linux:** enumerate `~/.config/autostart/*.desktop` and `/etc/xdg/autostart/*.desktop`; toggle by writing user override in `~/.config/autostart/` with `Hidden=true/false` and `X-GNOME-Autostart-enabled`.
- **Target files:** `scanner-core/src/system/startup.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Unit tests verify Windows 12-byte `StartupApproved` bit decoding, macOS safe-label validation, and Linux `.desktop` toggle round-trip.
  - Windows backend spawns zero `reg.exe`/`chcp.com` processes.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml system::startup`

### Task 3.3: Installed Applications Inventory — macOS `.app` Bundles & Fast Walker Sizing
- **Description:** Implement macOS app discovery in `scanner-core/src/system/apps.rs`:
  - Scan `/Applications` and `~/Applications` (including 1-level vendor subfolders, skipping `Utilities` and hidden dirs).
  - Parse binary and XML `Contents/Info.plist` natively via `CoreFoundation` (`CFPropertyListCreateWithData`) for `CFBundleDisplayName`, `CFBundleIdentifier`, `CFBundleShortVersionString` (zero `plutil` spawns).
  - Compute bundle sizes in parallel using `scanner-core`'s own walker (zero `du -sk` spawn) and fetch `kMDItemLastUsedDate` via batched `mdls` through `run_command_timeout` (15s cap).
  - Mark `com.apple.*` and `/System/*` as `can_uninstall = false`; uninstall strictly moves allowed `.app` bundles to Trash via `trash_cb`.
- **Target files:** `scanner-core/src/system/apps.rs`.
- **Acceptance Criteria:**
  - `is_allowed_app_path` blocks `/System/`, non-`.app` paths, and `com.apple.*` bundles.
  - Returns sorted app inventory with real sizes and last-used timestamps.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml system::apps`

### Task 3.4: Installed Applications Inventory — Windows Native Registry & Uninstaller Launch
- **Description:** Implement Windows app discovery in `scanner-core/src/system/apps.rs`:
  - Enumerate `HKLM\SOFTWARE\...\Uninstall`, `HKLM\SOFTWARE\WOW6432Node\...\Uninstall`, and `HKCU\Software\...\Uninstall` via native `windows-sys` Registry APIs.
  - Filter `SystemComponent == 1`, `ParentKeyName`, and `ReleaseType` update/hotfix; deduplicate by `(lowercase name, version)` keeping highest-score entry.
  - Resolve `icon_path` from `DisplayIcon` (skipping `.dll`) or `main_exe` heuristic (largest matching non-helper `.exe` in install folder or 1 level down).
  - Normalize uninstall command (`MsiExec /I` → `/X`, quote unquoted space-containing `.exe` paths) and launch detached without accepting any frontend command string.
- **Target files:** `scanner-core/src/system/apps.rs`.
- **Acceptance Criteria:**
  - Unit tests cover command normalization, `DisplayIcon` stripping, `main_exe` scoring, and deduplication.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml system::apps`

### Task 3.5: Installed Applications Inventory — Linux `.desktop` Scanner & Unified Async FFI
- **Description:**
  - Implement Linux `.desktop` enumeration across `/usr/share/applications` and `~/.local/share/applications` (skipping `NoDisplay=true`/`Hidden=true`, reading `Name`, `Icon`, `Exec`, `Comment`).
  - Wire async `care_start_apps_list` and sync `care_uninstall_app(id, trash_cb)` in `care_ffi.rs`.
- **Target files:** `scanner-core/src/system/apps.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Linux `.desktop` parser handles localized keys and skips hidden entries.
  - `care_uninstall_app` rejects unknown IDs safely.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml system::apps`

### Task 3.6: Cross-Platform System Protection Health Check & 0–100 Scoring Engine
- **Description:** Implement `scanner-core/src/system/protection.rs`:
  - Shared `ProtectionStatus { provider, enabled, realtime, firewall, definitions_updated, last_scan, score: u8, notes }` + `freshness()` and `age_label()` helpers.
  - **macOS:** Gatekeeper (`spctl --status`), Firewall (`socketfilterfw --getglobalstate`), SIP (`csrutil status`) via `run_command_timeout`, plus XProtect version & mtime parsed natively via `CoreFoundation` across all 3 known bundle paths. Score: Gatekeeper (30) + XProtect (20) + SIP (25/12/0) + Firewall (15) + XProtect freshness (10).
  - **Windows:** Read Firewall profiles (`Domain`/`Private`/`Public`) directly via native `RegOpenKeyExW` (`FirewallPolicy\*\EnableFirewall`), and query Microsoft Defender / SecurityCenter2 3rd-party AV `productState` bitflags (`bits 12..15 == 1` enabled, `bits 4..7 == 0` up-to-date) via a single bounded `run_command_timeout` query (15s timeout, cached in `CareContextCache`) with Registry Defender fallback. Score: AV (35) + realtime (25) + firewall share (20) + definitions freshness (10) + scan freshness (10).
  - **Linux:** Firewall (`ufw`/`firewalld`/`nftables`) + MAC (`AppArmor`/`SELinux`) status with clear informational notes.
- **Target files:** `scanner-core/src/system/protection.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Score always clamped `0..=100`; missing tools degrade gracefully with readable notes.
  - Unit tests cover freshness decay, AV bitflags, macOS output parsers, and Linux parsers.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml system::protection`

### Task 3.7: 100% Offline Deterministic Smart Advisor
- **Description:** Implement `scanner-core/src/system/advisor.rs`:
  - Accept user question (up to 2,000 chars), read live system-volume capacity via `list_volumes()` plus cached `CareContextCache` (`junk`, `spaces`, `large_files`, `duplicates`, `apps`) and match intents ("safe to delete", "biggest", "free space", "downloads", "caches", "duplicates", "unused apps", "dev caches").
  - Emit concise plain-text `answer` + up to 40 `suggestions[{ path, verdict: "safe" | "review" | "keep", reason, action_hint }]`.
  - Enforce strict safety rules: regenerable junk → `"safe"`, user files/duplicates → `"review"` (Trash reminder), OS/app/secret/cloud roots → `"keep"`, never invent unseen paths.
- **Target files:** `scanner-core/src/system/advisor.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Zero network calls, responds in < 5 ms.
  - Unit tests verify intent matching, empty-context guidance, and that secret/system/unseen paths are never marked `"safe"`.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml system::advisor`

### Task 3.8: Privacy-Safe Feedback Validator, `0600` Local Saver, `mailto:` Builder & External URL Allowlist
- **Description:** Implement `scanner-core/src/system/feedback.rs`:
  - Validate `kind` (`idea`|`bug`|`love`), `message` (3–4,000 chars), optional `rating` (1–5), optional `email`, and `include_system_info` (strictly strips home dir & username).
  - Save timestamped JSON record to app data dir (`0600` on Unix) via `JsonWriter` and return pre-built `mailto:` URL (body capped at 1,800 chars).
  - Implement `is_allowed_external_url(url)` permitting strictly `https://` and `mailto:`.
- **Target files:** `scanner-core/src/system/feedback.rs`, `scanner-core/src/care_ffi.rs`.
- **Acceptance Criteria:**
  - Rejects `file://`, `javascript:`, `smb://`, `http://`, and malformed inputs.
  - Saved JSON never contains the user's home path or account name.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml system::feedback`

---

## Phase 4: Native macOS Frontend (`mac-app` — SwiftUI / AppKit)

### Task 4.1: Unified Collapsible Sidebar, Drive Capacity Dock, Ambient Surface & Toast Stack
- **Description:**
  - Create `AppSidebarView.swift` (`208pt` ↔ `56pt` icon rail, `Cmd+Opt+S`) with **ANALYZE**, **CLEAN & OPTIMIZE**, and **SYSTEM** groups, live reclaimable pill on Cleanup, bottom **Drive Capacity Dock** (Sapphire used + Amber reclaimable bars per fixed drive, click-to-focus/scan), and footer (`Feedback`, `Support`, `Settings`).
  - Integrate into `WindowRootView` alongside the existing 32pt `WorkspaceTabBar` so open Scan Tabs persist independently when visiting any Care/System screen.
  - Add lightweight native `AmbientBackgroundView.swift` (`Mist`/`Grid`/`Dots`/`Grain` + `Light`/`Dark`/`System`, 0% idle GPU/CPU) and bottom-right `ToastOverlayView.swift`.
- **Target files:** `mac-app/Sources/DiamondDisk/App/DiamondDiskApp.swift`, `mac-app/Sources/DiamondDisk/Views/{AppSidebarView,AmbientBackgroundView,ToastOverlayView}.swift`.
- **Acceptance Criteria:**
  - All existing Home, Tabs, 4 Maps, Explorer, Search, Inspector, and Live Monitor flows continue working unchanged.
  - Sidebar collapse/expand preserves open scan tab arenas.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

### Task 4.2: Window-Level `GlobalTrashQueue` & Cross-Tab Deletion Synchronization
- **Description:**
  - Refactor `DeletionManager.swift` into a window-level `GlobalTrashQueue` keyed by canonical `fullPath` with optional `(tabId: String, nodeId: UInt32)` back-references and `unmark(path:)`.
  - Deduplicate parent/child paths globally, re-verify volume mount/read-only status and `evaluate_safety` before executing each queued item (preventing crashes if an external USB drive was ejected after staging), execute Trash / Permanent delete off the main thread, and notify any open `ScanTabSession` matching `tabId` or containing the deleted path to update its `ScanTree` and version token.
  - Wire `TrashQueueDrawerView` at the window level below Analyze, Large Files, and Duplicates, routing `dd-node:<id>` drops through the active `ScanTabSession`'s resolver.
- **Target files:** `mac-app/Sources/DiamondDisk/Engine/DeletionManager.swift`, `mac-app/Sources/DiamondDisk/State/WorkspaceTabManager.swift`, `mac-app/Sources/DiamondDisk/Views/{AnalysisSplitView,TrashQueueDrawerView}.swift`.
- **Acceptance Criteria:**
  - Staging a file from Large Files or Duplicates updates the shared drawer and removes it from any matching open scan tab upon execution.
  - Unit tests verify global path deduplication and parent/child collapsing.
- **Checks:** `swift test --package-path mac-app`

### Task 4.3: Secure Bounded `FileIconCache`
- **Description:** Create `FileIconCache.swift` using `NSWorkspace.shared.icon(forFile:)` with a bounded 3,000-entry LRU cache, 64×64 bitmap downscale, concurrency cap (6), and security/hang guards skipping autofs (`/net`, `/Network`, `/home`), indirect extensions, and unmounted `/Volumes/`.
- **Target files:** `mac-app/Sources/DiamondDisk/Engine/FileIconCache.swift`.
- **Acceptance Criteria:**
  - Cache size never exceeds 3,000 entries; icon extraction never blocks the main actor.
  - Autofs and indirect extension paths return `nil` without touching the filesystem.
- **Checks:** `swift test --package-path mac-app`

### Task 4.4: Swift Async Care Engine Bridge (`CareTaskClient` + `FileManager.trashItem` Callback)
- **Description:** Create `CareEngine.swift` wrapping `care_start_*`, `care_task_poll`, `care_task_cancel`, `care_task_take_result_json`, `care_task_free`, and all sync `care_*` FFI functions into clean Swift `async`/`await` APIs with `Codable` DTOs and a thread-safe `@convention(c)` `trash_cb` using a fresh `FileManager()` instance calling `trashItem(at:)` and mapping `NSCocoaErrorDomain` / `POSIX` errors to the `0..4` FFI status contract (`0=ok, 1=locked, 2=denied, 3=gone, 4=error`).
- **Target files:** `mac-app/Sources/DiamondDisk/Engine/CareEngine.swift`.
- **Acceptance Criteria:**
  - Task cancellation in Swift calls `care_task_cancel` and frees handles deterministically on exit.
  - JSON decoding tests cover every DTO including empty/error responses.
- **Checks:** `swift test --package-path mac-app`

### Task 4.5: 5th Visualization Mode — Interactive `BubblePhysicsCanvasView`
- **Description:** Add `BubblePhysicsCanvasView.swift` as the 5th option in `VisualizationContainerView.swift` and the `View` menu:
  - Top 12 children + `N more` bubble sized by `sqrt(bytes)`, real file icons on loose files, `−XX GB` reclaimable badge when `reclaimable >= 50 MiB`, tap-to-drill-down + breadcrumb navigation, Home / Fixed-Drive source switcher (backed by `care_start_space_summary` when opened from the sidebar Space Map), drag-and-throw spring collisions, and automatic sleep when settled or under `accessibilityDisplayShouldReduceMotion`.
- **Target files:** `mac-app/Sources/DiamondDisk/Views/BubblePhysicsCanvasView.swift`, `mac-app/Sources/DiamondDisk/Views/VisualizationContainerView.swift`, `mac-app/Sources/DiamondDisk/App/Preferences.swift`.
- **Acceptance Criteria:**
  - 0% idle CPU once bubbles settle or when Reduced Motion is enabled.
  - Reuses the exact same `ScannerEngineProtocol` child-slice API as the other 4 maps.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

### Task 4.6: Smart Scan Dashboard (`SmartScanView`)
- **Description:** Implement `SmartScanView.swift`:
  - Hero eased reclaimable byte counter (locks unit to target so unit never flickers mid-count, respects Reduced Motion), primary one-tap **Scan / Clean Safe / All Clear (Rescan)** capsule with confirmation arming.
  - Live interactive Bubble preview of top home folders with reclaimable badges.
  - 4 async summary cards (**Cleanup**, **Speed / Startup**, **Protection Score**, **Large/Unused Apps**) displaying stale-while-revalidate cached values and navigating to their dedicated screens on click.
- **Target files:** `mac-app/Sources/DiamondDisk/Views/SmartScanView.swift`, `mac-app/Sources/DiamondDisk/State/CareStore.swift`.
- **Acceptance Criteria:**
  - Navigating away and back shows cached card data immediately without flickering to blank spinners.
  - One-tap Clean cleans only `Safe` categories and updates the sidebar drive dock + reclaimable pill.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

### Task 4.7: Cleanup Screen (`CleanupView`)
- **Description:** Implement `CleanupView.swift`:
  - Auto-scan on first arrival, manual Rescan, category rows sorted Safe-first then size-descending, `Safe` / `Review` / `Permanent` pills, `~`-shortened locations tooltip, Select All/None, live selected bytes & item count footer.
  - Inline Full Disk Access banner reusing `PermissionManager` when any root reports `permission_denied`.
  - Confirmation sheet when `confirmBeforeClean` is enabled, async progress bar + Cancel button, and post-clean toast (`Freed X · N files in use, skipped`).
- **Target files:** `mac-app/Sources/DiamondDisk/Views/CleanupView.swift`.
- **Acceptance Criteria:**
  - Fresh scans pre-select `Safe` categories only; `Review` and `Permanent` start unchecked.
  - Cleaning passes category IDs only and refreshes disk free space afterward.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

### Task 4.8: Large Files & Duplicates Screens (`LargeFilesView`, `DuplicatesView`)
- **Description:**
  - `LargeFilesView.swift`: 6 filter pills with live counts (`All`, `Videos`, `Archives`, `Disk images`, `Installers`, `Other`), Largest/Oldest sort, real icons via `FileIconCache`, drive badges, Reveal in Finder, multi-select + Select Shown, Cancel during walk, Stage to `GlobalTrashQueue` or Move to Trash.
  - `DuplicatesView.swift`: wasted-space header, 3-phase progress + Cancel, 30/page pagination, Keep-copy radio selector (defaults to newest modified), group skip toggle, Reveal per copy, Stage non-kept copies to `GlobalTrashQueue` or Move to Trash, in-place prune on success.
- **Target files:** `mac-app/Sources/DiamondDisk/Views/{LargeFilesView,DuplicatesView}.swift`.
- **Acceptance Criteria:**
  - Large Files cache keys on `min_bytes` and automatically re-queries when `largeFileMinMb` changes in Settings; both views stay cached across screen switches otherwise.
  - Never permanently deletes user files by default.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

### Task 4.9: System Screens — Speed (`SpeedView`), Applications (`AppsView`) & Protection (`ProtectionView`)
- **Description:**
  - `SpeedView.swift`: summary header (`N of M on`, heavy count, Refresh), `High`/`Medium`/`Low` impact groups, real app icons, toggle switches with per-item pending spinner, lock badge + password hint for `/Library/LaunchAgents`, inline error banner if admin prompt is cancelled.
  - `AppsView.swift`: total size header, search input, `Size`/`Name`/`Last used` sort, real `.app` icons with gradient-initial fallback, version/size/last-used age, Reveal in Finder, Move to Trash uninstall (disabled for `com.apple.*`), confirmation sheet.
  - `ProtectionView.swift`: animated 0–100 score ring (Reduced Motion aware), Gatekeeper / XProtect / SIP / Firewall status rows, freshness notes, Refresh, honest built-in-security disclaimer.
- **Target files:** `mac-app/Sources/DiamondDisk/Views/{SpeedView,AppsView,ProtectionView}.swift`.
- **Acceptance Criteria:**
  - All three screens handle loading, empty, and error states gracefully and route actions exclusively through `CareEngine`.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

### Task 4.10: Offline Advisor, Extended Preferences, Feedback & Support Screens + Global Shortcuts
- **Description:**
  - `AdvisorView.swift`: quick-prompt chips + question input calling `care_local_advice_json`, rendering plain-text answer + `Safe`/`Review`/`Keep` verdict cards with one-click Reveal / Jump-to-Cleanup / Stage actions.
  - Extend `Preferences.swift` & `SettingsView.swift` reusing existing `AppThemeMode` (`appThemeModeRaw`) and adding only the new keys: `largeFileMinMb` (10–100,000, default 500), `confirmBeforeClean` (default `true`), and `backgroundStyle` (`.mist`/`.grid`/`.dots`/`.grain`).
  - `FeedbackView.swift` (kind, 1–5 rating, validated message, email, system-info toggle → local JSON + `mailto:`) and `SupportView.swift` (allowlisted `https://` browser link).
  - Wire unified `Cmd` shortcuts across all screens.
- **Target files:** `mac-app/Sources/DiamondDisk/Views/{AdvisorView,FeedbackView,SupportView,SettingsView}.swift`, `mac-app/Sources/DiamondDisk/App/{Preferences,DiamondDiskApp}.swift`.
- **Acceptance Criteria:**
  - Settings validate bounds and persist across launches.
  - All external links pass `care_is_allowed_external_url`.
- **Checks:** `swift build --package-path mac-app && swift test --package-path mac-app`

---

## Phase 5: Native Windows Frontend (`windows-app` — WinUI 3 / C#)

### Task 5.1: Unified Collapsible Sidebar, Drive Capacity Dock, Ambient Surface & Toast Stack
- **Description:** Update `MainWindow.xaml` / `MainWindow.xaml.cs` with the collapsible 208px Left Sidebar (`Ctrl+Shift+S`), **ANALYZE / CLEAN & OPTIMIZE / SYSTEM** groups, live Cleanup badge, bottom Drive Capacity Dock (Sapphire used + Amber reclaimable bars), footer (`Feedback`, `Support`, `Settings`), lightweight XAML ambient surface (`Mist`/`Grid`/`Dots`/`Grain`), and bottom-right toast stack, while keeping the 32px `TabStrip` and `MenuBar` intact.
- **Target files:** `windows-app/DiamondDisk/MainWindow.xaml`, `windows-app/DiamondDisk/MainWindow.xaml.cs`.
- **Acceptance Criteria:**
  - Existing Home, Scan Tabs, 4 Maps, Explorer, and MenuBar work unchanged.
- **Checks:** `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

### Task 5.2: Window-Level `GlobalTrashQueue` & P/Invoke Async `CareTaskClient`
- **Description:**
  - Promote `DiamondDisk.Core/TrashQueue.cs` to a window-level queue keyed by canonical path (`StringComparison.OrdinalIgnoreCase`) with optional `(tabId, nodeId)` back-references, fixing both ancestor-already-staged rejection and descendant collapsing, re-verifying volume mount/read-only status before execution, and adding cross-tab sync.
  - Add `CareEngine.cs` wrapping `ScannerNative.cs` async `CareTaskHandle` polling/cancellation and `System.Text.Json` DTO deserialization.
- **Target files:** `windows-app/DiamondDisk.Core/{TrashQueue,ScannerNative,CareEngine}.cs`, `windows-app/DiamondDisk.Tests/CoreTests.cs`.
- **Acceptance Criteria:**
  - Unit tests cover window-level deduplication, parent/child collapsing, and DTO deserialization.
- **Checks:** `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj`

### Task 5.3: Secure `ShellIconCache`
- **Description:** Implement `ShellIconCache.cs` with bounded 3,000-entry LRU cache, 64×64 icons, concurrency cap, and strict security guards blocking indirect extensions (`.url`, `.website`, `.scf`, `.library-ms`, `.ini`, `.inf`, etc.), UNC paths, alternate data streams, and `.lnk` targets pointing off fixed local drives.
- **Target files:** `windows-app/DiamondDisk.Core/ShellIconCache.cs`, `windows-app/DiamondDisk.Tests/CoreTests.cs`.
- **Acceptance Criteria:**
  - Unit tests verify rejection of UNC, ADS, indirect extensions, and off-drive shortcuts.
- **Checks:** `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj`

### Task 5.4: 5th Visualization Mode — Interactive Bubble Physics Canvas
- **Description:** Add Bubble Physics as the 5th visualization in `Layouts.cs` and `MainWindow` (`View` menu + toolbar): top 12 + `N more`, `sqrt(bytes)` sizing, real icons, `−XX GB` reclaimable badge (`≥ 50 MiB`), Home / Fixed-Drive source switcher (backed by `care_start_space_summary`), drag/throw spring physics, tap-to-drill-down, and idle/Reduced-Motion sleep.
- **Target files:** `windows-app/DiamondDisk.Core/Layouts.cs`, `windows-app/DiamondDisk/MainWindow.xaml`, `windows-app/DiamondDisk/MainWindow.xaml.cs`.
- **Acceptance Criteria:**
  - Layout math covered by unit tests in `CoreTests.cs`; 0% idle CPU when settled.
- **Checks:** `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj`

### Task 5.5: Smart Scan Dashboard & Cleanup Screen
- **Description:** Implement WinUI 3 **Smart Scan** (eased counter, one-tap Scan/Clean capsule, bubble preview, 4 cached summary cards) and **Cleanup** (`Safe`/`Review`/`Permanent` pills, Recycle Bin permanent warning, admin note for Windows Update, confirmation dialog, async Cancel, toast + drive-bar refresh).
- **Target files:** `windows-app/DiamondDisk/` SmartScan & Cleanup views.
- **Acceptance Criteria:**
  - Compiles in Release `x64`; Safe categories pre-selected, Review/Permanent unchecked.
- **Checks:** `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

### Task 5.6: Large Files & Duplicates Screens
- **Description:** Implement WinUI 3 **Large Files** (6 kind filter pills with counts, Largest/Oldest sort, drive badges, Reveal in Explorer, Stage to Trash Queue / Move to Recycle Bin) and **Duplicates** (wasted header, 3-phase progress + Cancel, 30/page pagination, Keep-newest radio selector, group skip, Reveal, Stage/Move to Recycle Bin).
- **Target files:** `windows-app/DiamondDisk/` LargeFiles & Duplicates views.
- **Acceptance Criteria:**
  - Large Files cache keys on `min_bytes` and re-queries when `LargeFileMinMb` changes; user files always route to Recycle Bin / Trash Queue with in-place list prune on success.
- **Checks:** `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

### Task 5.7: Speed (Startup) & Applications Screens
- **Description:**
  - **Speed:** `High`/`Medium`/`Low` groups, real icons, toggles, UAC shield badge on `HKLM` items, graceful message when UAC is declined, live refresh.
  - **Applications:** search + Size/Name/Last-used sort, real icons with initial fallback, version/publisher/size, Reveal install folder, detached native uninstaller launch via `care_uninstall_app` with confirmation.
- **Target files:** `windows-app/DiamondDisk/` Speed & Apps views.
- **Acceptance Criteria:**
  - Compiles in Release `x64`; never executes frontend-supplied command strings.
- **Checks:** `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

### Task 5.8: Protection & Offline Advisor Screens
- **Description:**
  - **Protection:** 0–100 score ring, Defender / 3rd-party AV + Realtime + Firewall profile status rows, freshness notes, Refresh.
  - **Advisor:** quick-prompt chips + question input calling `care_local_advice_json`, rendering `Safe`/`Review`/`Keep` verdict cards with one-click Reveal / Jump-to-Cleanup / Stage actions.
- **Target files:** `windows-app/DiamondDisk/` Protection & Advisor views.
- **Acceptance Criteria:**
  - Compiles in Release `x64`; zero network calls.
- **Checks:** `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

### Task 5.9: Extended Settings, Feedback, Support & `Ctrl` Shortcut Parity
- **Description:** Extend `AppPreferences.cs` and Settings dialog reusing existing theme preference and adding `LargeFileMinMb` (default 500), `ConfirmBeforeClean` (default `true`), and `BackgroundStyle` (`Mist`/`Grid`/`Dots`/`Grain`), add **Feedback** (local JSON + `mailto:`) and **Support** (allowlisted `https://`), and wire `Ctrl` shortcuts matching macOS.
- **Target files:** `windows-app/DiamondDisk.Core/AppPreferences.cs`, `windows-app/DiamondDisk/` Settings/Feedback/Support views, `windows-app/DiamondDisk.Tests/CoreTests.cs`.
- **Acceptance Criteria:**
  - Preference bounds and serialization verified by unit tests.
- **Checks:**
  - `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj`
  - `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

---

## Phase 6: Native Linux Frontend (`linux-app` — Rust egui / eframe)

### Task 6.1: Unified Collapsible Sidebar, Drive Capacity Dock, Ambient Surface & Toast Stack
- **Description:** Update `linux-app/src/app.rs` to add the collapsible Left Sidebar (`egui::SidePanel::left`, 208px ↔ 56px rail, `Ctrl+Shift+S`) with **ANALYZE / CLEAN & OPTIMIZE / SYSTEM** groups, live Cleanup badge, Drive Capacity Dock (Sapphire used + Amber reclaimable), footer (`Feedback`, `Support`, `Settings`), lightweight `egui::Painter` ambient surface (`Mist`/`Grid`/`Dots`/`Grain`), and bottom-right toast stack.
- **Target files:** `linux-app/src/app.rs`.
- **Acceptance Criteria:**
  - Existing Home, Tabs, 4 Maps, Explorer, Search, Inspector, and Trash Queue continue working unchanged.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings && cargo test --manifest-path linux-app/Cargo.toml`

### Task 6.2: Window-Level Trash Queue & Direct `scanner-core` Background Worker Bridge
- **Description:** Promote `linux-app`'s trash queue to a window-level canonical-path queue syncing open `ScanTab`s, refactor `linux-app/src/trash.rs` to delegate directly to `scanner_core::platform::trash` (eliminating duplicate XDG Trash logic and inheriting percent-encoding + atomic `.trashinfo` creation), and add `linux-app/src/care.rs` driving `scanner-core` directly (zero FFI/JSON overhead) on background threads with `AtomicBool` cancel and `ctx.request_repaint()` notifications.
- **Target files:** `linux-app/src/care.rs`, `linux-app/src/trash.rs`, `linux-app/src/app.rs`.
- **Acceptance Criteria:**
  - Zero new crates added to `linux-app/Cargo.toml`.
  - Background tasks cancel gracefully on tab/window close.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings && cargo test --manifest-path linux-app/Cargo.toml`

### Task 6.3: 5th Visualization Mode — Bubble Physics in `viz.rs`
- **Description:** Add Bubble Physics to `linux-app/src/layout.rs` and `linux-app/src/viz.rs`: top 12 + `N more`, `sqrt(bytes)` radii, `−XX GB` reclaimable badge (`≥ 50 MiB`), Home / Fixed-Drive source switcher, drag/throw spring solver, tap-to-drill-down, and repaint-only-while-moving idle sleep (0% CPU at rest).
- **Target files:** `linux-app/src/layout.rs`, `linux-app/src/viz.rs`.
- **Acceptance Criteria:**
  - Unit tests verify bubble packing and energy-decay sleep threshold.
- **Checks:** `cargo test --manifest-path linux-app/Cargo.toml`

### Task 6.4: Smart Scan Dashboard & Cleanup Screen
- **Description:** Implement `linux-app/src/screens/smart_scan.rs` (eased counter, Scan/Clean capsule, bubble preview, 4 cached summary cards) and `cleanup.rs` (`Safe`/`Review`/`Permanent` pills, XDG Trash `files/` + `info/` atomic emptying, confirmation dialog, async Cancel, toast + drive dock refresh).
- **Target files:** `linux-app/src/screens/{mod,smart_scan,cleanup}.rs`.
- **Acceptance Criteria:**
  - Compiles with `-D warnings`; Safe categories pre-selected, Review/Permanent unchecked.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings`

### Task 6.5: Large Files & Duplicates Screens
- **Description:** Implement `linux-app/src/screens/large_files.rs` (6 kind filters with counts, Largest/Oldest sort, Reveal via `open`, Stage to Trash Queue / XDG Trash) and `duplicates.rs` (wasted header, 3-phase progress + Cancel, 30/page pagination, Keep-newest selector, group skip, Reveal, XDG Trash with cross-mount safety).
- **Target files:** `linux-app/src/screens/{large_files,duplicates}.rs`.
- **Acceptance Criteria:**
  - Compiles with `-D warnings`; Large Files cache keys on `min_bytes` and re-queries when `large_file_min_mb` changes; handles cross-mount `EXDEV` safely.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings`

### Task 6.6: System Screens — Speed, Applications & Protection
- **Description:** Implement `linux-app/src/screens/{speed,apps,protection}.rs` wiring XDG autostart toggles, `.desktop` app inventory, and UFW/firewalld/nftables + AppArmor/SELinux 0–100 score ring with clear notes.
- **Target files:** `linux-app/src/screens/{speed,apps,protection}.rs`.
- **Acceptance Criteria:**
  - Compiles with `-D warnings`; handles missing Linux security tools gracefully.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings`

### Task 6.7: Offline Advisor, Extended Preferences, Feedback & Support Screens + Shortcut Parity
- **Description:** Implement `linux-app/src/screens/{advisor,feedback,support}.rs`, extend `prefs.rs` (`large_file_min_mb`, `confirm_before_clean`, `theme`, `background_style`), and wire `Ctrl` shortcuts matching macOS/Windows.
- **Target files:** `linux-app/src/screens/{advisor,feedback,support}.rs`, `linux-app/src/prefs.rs`, `linux-app/src/app.rs`.
- **Acceptance Criteria:**
  - All screens compile with `-D warnings` and `prefs.rs` round-trip tests pass.
- **Checks:** `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings && cargo test --manifest-path linux-app/Cargo.toml`

---

## Phase 7: Security Audit, Performance Benchmarks, Binary/RAM Budgets & Cross-Platform Release Gate

### Task 7.1: Adversarial Safety & Accidental-Deletion Test Matrix
- **Description:** Add dedicated integration tests in `scanner-core/tests/safety_matrix.rs` exercising every threat in the Threat Model: symlinks pointing outside cache root, nested symlink escapes, Windows 8.3/trailing-dot/ADS/UNC lexical guards, secret dirs, top-level protected folders, 24h fresh temp file & fresh subdir preservation, 90d Old Downloads early-abort on fresh nested file, bin-before-downloads ordering, hard-link non-duplication, and external URL allowlist rejection.
- **Target files:** `scanner-core/tests/safety_matrix.rs`.
- **Acceptance Criteria:**
  - 100% of adversarial scenarios pass with zero unintended deletions.
- **Checks:** `cargo test --manifest-path scanner-core/Cargo.toml --test safety_matrix`

### Task 7.2: `scanner-bench` Extensions & Throughput Verification
- **Description:** Add `--junk`, `--large-files`, and `--duplicates` modes to `scanner-core/src/bin/scanner-bench.rs` reporting wall-clock ms, files/sec, MB/sec, and peak RSS.
- **Target files:** `scanner-core/src/bin/scanner-bench.rs`.
- **Acceptance Criteria:**
  - Large Files query over 5M nodes completes in < 50 ms; Junk scan completes in < 400 ms on macOS/Linux (< 1.2 s Windows).
- **Checks:** `cargo run --release --manifest-path scanner-core/Cargo.toml --bin scanner-bench -- --junk --large-files --duplicates --print-rss`

### Task 7.3: Peak RSS & Memory Hygiene Verification
- **Description:** Verify that 5M-file base volume scan RSS does not regress vs v0.1.8 (~150 MB), Large Files adds < 2 MB temporary heap, Duplicate Finder stays bounded to ≤ 1 MiB reusable buffer per worker thread, and closing tabs/finishing care tasks returns pages to the OS (`reclaim_os_memory`).
- **Target files:** `scanner-core/src/bin/scanner-bench.rs`, `scripts/ci_local.sh`.
- **Acceptance Criteria:**
  - `FileNode` == 24 bytes, `DirEntryMeta` == 16 bytes, and RSS benchmarks meet all table budgets.
- **Checks:** `cargo run --release --manifest-path scanner-core/Cargo.toml --bin scanner-bench -- --print-rss`

### Task 7.4: Binary Size Audit Across macOS, Windows & Linux
- **Description:** Measure stripped release binaries before and after implementation (`libscanner_core.a`, `DiamondDisk.app`, Windows framework-dependent zip, Linux AppImage/binary) and verify `libscanner_core.a` delta ≤ +350 KB with LTO fat + strip + `panic = "abort"`.
- **Target files:** `scripts/ci_local.sh`.
- **Acceptance Criteria:**
  - `libscanner_core.a` delta ≤ +350 KB; native app binaries remain within the ~2–7 MB target envelope.
- **Checks:** `just build-release && ls -lh scanner-core/target/current/libscanner_core.a build/DiamondDisk.app/Contents/MacOS/DiamondDisk`

### Task 7.5: Cross-Platform Zero-Network Privacy Audit
- **Description:** Run `scripts/privacy_audit.sh` on macOS and add matching zero-network checks for Linux (`ldd`/`nm` verifying zero `libcurl`/`libssl`/`getaddrinfo` imports) and Windows (verifying zero `System.Net.Http` / `WinHttp` / `WinInet` references in `DiamondDisk.csproj` / binary imports).
- **Target files:** `scripts/privacy_audit.sh`, `scripts/ci_local.sh`.
- **Acceptance Criteria:**
  - Zero network entitlements, zero network library imports, and zero runtime sockets across all 3 platforms.
- **Checks:** `bash scripts/privacy_audit.sh`

### Task 7.6: End-to-End Accessibility, Reduced Motion & Full Suite Verification
- **Description:** Verify keyboard navigation, Reduced Motion behavior (static bubbles, instant counters/rings), light/dark theme contrast, all 12 screens' empty/loading/error states, and run the complete build/lint/test gate across Rust, Swift, C#, and Linux.
- **Target files:** `scripts/ci_local.sh`.
- **Acceptance Criteria:**
  - Zero compiler or clippy warnings; all Rust, Swift, C#, and Linux test suites pass.
- **Checks:**
  - `just check`
  - `bash scripts/ci_local.sh`
