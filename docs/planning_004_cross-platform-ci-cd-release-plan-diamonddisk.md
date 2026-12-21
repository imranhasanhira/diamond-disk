# DiamondDisk — Cross-Platform, 1:1 UI Parity & GitHub CI/CD Release Plan

## 1. Locked-In Cross-Platform Architecture & Binary Targets

DiamondDisk uses **one shared Rust core (`scanner-core`)** with OS-specific kernel traversal backends and **3 native/GPU frontends** (zero Electron, zero browser engines, 100% offline privacy, and **1:1 identical UI/UX across macOS, Windows, and Linux**):

| Platform | Fast Kernel Traversal Backend (`scanner-core`) | UI Frontend | Release Artifacts | Est. Binary / Bundle Size |
| :--- | :--- | :--- | :--- | :--- |
| **macOS** *(existing + Home v2.1 update)* | `getattrlistbulk(2)` + `fstatat` fallback | **SwiftUI + AppKit** (`mac-app/`) | Universal `DiamondDisk-macOS-universal.dmg` (`arm64` + `x86_64`) | **\~1.5–3 MB** |
| **Windows** | Raw **NTFS `$MFT`** stream reader (when elevated, Win32/POSIX names only) + parallel `FindFirstFileExW` (`LARGE_FETCH`) fallback | **WinUI 3** (`windows-app/`, C# + .NET 8 CLI, unpackaged, linking `scanner_core.dll`) | **Both builds published automatically:**<br>1. `DiamondDisk-win-x64-framework-dependent.zip` *(requires .NET 8 + Windows App Runtime)*<br>2. `DiamondDisk-win-x64-self-contained.zip` *(zero extra downloads)* | **\~4–8 MB** *(framework-dep)*<br>**\~60–85 MB** *(self-contained)* |
| **Linux** *(all distros)* | Raw **`getdents64(2)`** + `statx(2)` fallback | **Rust `egui` / `eframe` (`glow`)** (`linux-app/`, links `scanner-core` directly) | `DiamondDisk-linux-x86_64.AppImage`, `.deb` (Ubuntu/Debian), `.rpm` (Fedora/RHEL) | **\~4–7 MB** *(single binary / `.deb` / `.rpm`)* |

*Why Rust `egui` (`glow`) for Linux?* One single UI binary works identically across **all** Linux distributions and desktop environments (Ubuntu/GNOME, Fedora, Debian, Arch, Mint, KDE, XFCE, Wayland, X11) with zero GTK3/GTK4 version mismatches and \~4–7 MB binary size.

---

## 2. Canonical 1:1 Cross-Platform UI/UX Specification

Every screen, panel proportion, color token, toolbar control, menu item, and interaction below **must match 1:1 across macOS, Windows, and Linux** (with only platform-standard modifier key mapping: `Cmd` on macOS ↔ `Ctrl` on Windows/Linux).

### A. Two-Panel Home Screen with Signature Circular Scan Button (macOS, Windows & Linux)

Replaces the blank single-column Home layout with a balanced **two-panel split** (`~64%` left / `~36%` right; right panel clamped `minWidth: 290 pt, idealWidth: 340 pt, maxWidth: 380 pt` so drive cards never crush at `860 pt` and the right dock never over-stretches on ultrawide monitors, separated by a crisp 1px hairline divider):

```text
+-----------------------------------------------------------------------------+
| [Home]  [Macintosh HD ×]                                                [+] |
+-----------------------------------------------------------------------------+
| ◆ DiamondDisk                                  [● Full Disk Access]  [⚙]    |
+-----------------------------------------------+-----------------------------+
|  INTERNAL DISKS                               |                             |
|  +-----------------------------------------+  |       READY TO SCAN         |
|  | [x] [SSD] Macintosh HD    APFS·NVMe SSD |  |      Macintosh HD           |
|  |     [█████████████████████░-] 976/994GB |  |      976.18 GB used         |
|  |     Used 976GB · Purgeable 945MB · Free |  |                             |
|  +-----------------------------------------+  |          .-------.          |
|                                               |        .'   (◆)   '.        |
|  EXTERNAL & REMOVABLE                         |       /             \       |
|  +-----------------------------------------+  |      |     SCAN      |      |
|  | [ ] [USB] T7 Shield       exFAT · R/W   |  |       \             /       |
|  |     [████████---------------] 420GB/2TB |  |        '.         .'        |
|  +-----------------------------------------+  |          '-------'          |
|                                               |                             |
|  + - - - - - - - - - - - - - - - - - - - - +  |   [ ] Scan as Administrator |
|  |  Drop folders or libraries here to scan |  |                             |
|  |           [ Choose Folder(s)... ]       |  |                             |
|  + - - - - - - - - - - - - - - - - - - - - +  |  100% Local · Metadata Only |
+-----------------------------------------------+-----------------------------+
```

* **Left Panel (Scrollable):** Grouped drives (`Internal Disks`, `External & Removable`, `Network Volumes`) + Dropzone with `Choose Folder(s)...`.
  * Single-click on a drive row = **0ms focus/highlight** (never flips checkbox).
  * Checkbox = **multi-select toggle** (never triggers double-click).
  * Double-click on a drive row = **immediately opens a normal scan tab** for that drive (independent of the Admin checkbox).
* **Right Panel (Action Dock, Vertically Centered):**
  * **Selection Summary:** Shows target count/name + used size (e.g., `Macintosh HD · 976.18 GB used`, `2 Drives Selected`, or `Select a drive or folder` when empty).
  * **Signature Circular `Scan` Button (`140 pt` diameter):**
    * Deep sapphire-to-cyan radial gradient fill (`#0EA5E9` → `#2563EB`) with a crystalline faceted outer accent ring (`#22D3EE`) and subtle ambient glow on hover; crisp press scale (`0.97`).
    * Centered DiamondDisk glyph (`22 pt`) above bold **`Scan`** label (`18 pt`, semibold, white).
    * When **`Scan as Administrator`** is checked, the outer accent ring shifts smoothly to **amber-gold (`#F59E0B`)** with a subtle shield indicator so elevated mode is unmistakable.
    * Disabled (muted slate, 40% opacity) when nothing is checked or focused. Bound to `Return`/`Enter`.
  * **`[ ] Scan as Administrator` Checkbox:** Centered cleanly directly beneath the circle button (`18 pt` gap). Applies to the circular `Scan` button and `Return` shortcut.
  * **Bottom Privacy Caption:** `100% Local · Metadata Only` pinned unobtrusively at the bottom of the right panel.

### B. Shared 1:1 UI Parity Matrix (Every Screen & Control)

| Area | Canonical Behavior Identical on macOS, Windows & Linux |
| :--- | :--- |
| **Window Chrome & Tabs** | **One** tab bar (`32 pt` fixed height, zero native duplicate window tabs, with draggable titlebar space to the right of tabs): pinned non-closable **Home** tab + closable scan tabs + `+` button (`Cmd/Ctrl+T`). `Cmd/Ctrl+W` closes active scan tab and frees RAM immediately; `Cmd/Ctrl+1..9` switches tabs. |
| **Menu Bar** | **One** `View` menu containing Visualization (`Sunburst`, `Treemap`, `Circle Packing`, `Icicle`), Pane Layout (`Split`, `Left`, `Right`), Browser (`Tree`, `List`, `Icon`), `Show Hidden Files` (`Cmd/Ctrl+Shift+.`), and `Filename Truncation` (`Middle`, `Tail`, `Scroll Name`) — 100% synced with toolbar preferences. |
| **Analysis Toolbar (`38 pt`)** | Fixed-height, zero-jump row: **Left** (`Home`, `<`, `>`) · **Center** (Visualization Picker \[dimmed in `Right`-only\], `Split \| Left \| Right`, `Tree \| List \| Icon` \[dimmed in `Left`-only\]) · **Right** (reserved `⚠` superscript protected-folder badge, Show Hidden, Search `Cmd/Ctrl+F`, Rescan `Cmd/Ctrl+R` \[spinner + disabled while rescanning\], compact `~28 pt` Export CSV/JSON icon menu). |
| **4 Visualizations** | **Sunburst** (default, center split into top 1/3 `↑ Up` + 1px divider + bottom 2/3 folder name & size), **Treemap** (squarified stock heatmap), **Circle Packing**, and **Icicle**. Shared palette (`Vibrant`, `Pastel`, `High-Contrast`, `Colorblind-Safe`), hover sync, click-to-drill, `"Smaller items (N)"` scroll-to-tail, `"Hidden Space"` sheet, context menu, and drag-to-Trash-Queue. |
| **Left Summary Footer (`28 pt`)** | Fixed height with compact `↑ Up` button on left. **While scanning:** shows live `ScanProgress` `files_scanned` & `bytes_scanned` (never preview-bucket counts). **While browsing:** shows `Current` (folder items & size) · `Selected` (name & size, or `—`) · `Total` (scan root items & size). |
| **Live Progressive Scan & Handoff** | 3.3 Hz live background visualization (`scanner_poll_live_preview`) behind a translucent frosted scan HUD. When scan finishes, clearing preview bumps display generation & checks engine identity so Tree, List, Icon, and all 4 visualization caches reload real children immediately. |
| **Background Folder Rescan** | Lock-free disk walk (`scanner_rescan_node`) + \~5 Hz `scanner_poll_rescan_progress`. UI never freezes; second `Cmd/Ctrl+R` is ignored while running; one-line footer (`Rescanning <folder>… <files> files · <bytes>`) appears above Trash Queue and vanishes on finish. |
| **Right-Pane Explorer** | Top `30 pt` `↑ Up` + clickable ancestor breadcrumb header. Virtualized `Tree \| List \| Icon` with **zero horizontal row scrolling**, pinned minimal right-aligned `SIZE` column (`~84–88 pt`, header flush right), `NAME` middle-truncated (`first…last`) by default with native full-name hover tooltip and live View truncation toggle. |
| **Trash Queue & Safety** | Always named **"Marked for Trash"** / **"Trash Queue"** (never "Collector"). Stage via drag, context menu, or `Cmd/Ctrl+Backspace`. Primary action: **Move to Trash / Recycle Bin**; secondary confirmed action: **Delete Permanently…**. Hard OS safety stoppers enforced identically via Rust core. |
| **Search, Inspector, Preview & Prefs** | `Cmd/Ctrl+F` instant search (< 25ms across 5M nodes) with size/flag chips; `Cmd/Ctrl+I` File Inspector popover; `Space` quick preview (macOS `QLPreviewPanel`; Windows/Linux lightweight built-in image/text preview popover + native open); `Cmd/Ctrl+,` Preferences (`General`, `Scanner`, `Permissions`, `Appearance`). |

---

## 3. Factual Comparison with Existing Disk Analyzers

Existing tools like **DaisyDisk**, **WizTree**, **GrandPerspective**, **Baobab**, **QDirStat**, and **ncdu** are mature, well-crafted utilities that shaped this category. DiamondDisk aims to bring the strongest engineering traits of each together in one open-source, cross-platform, memory-disciplined tool:

| Dimension | DiamondDisk | DaisyDisk | WizTree | GrandPerspective | Baobab / QDirStat / Filelight | ncdu |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Platforms** | macOS, Windows, Linux | macOS only | Windows only | macOS only | Linux *(primary)* | macOS, Linux, BSD |
| **License & Cost** | Free & Open Source (MIT) | Paid, Closed Source | Free (Personal) / Paid (Pro), Closed Source | Free / Paid (App Store), Open Source | Free & Open Source | Free & Open Source |
| **Fast Kernel Path** | `getattrlistbulk` (macOS), raw `$MFT` (Windows), `getdents64` (Linux) | Low-level macOS APIs | Raw NTFS `$MFT` | Standard macOS traversal | Standard POSIX traversal | Standard POSIX traversal |
| **Visualizations** | **4 built-in:** Sunburst, Treemap, Circle Packing, Icicle (+ Tree/List/Icon) | Sunburst (+ list) | Treemap (+ tree/file list) | Treemap | 1–2 views (Ring or Treemap) | Terminal list only |
| **Live Progressive Map** | Yes (2–4 Hz background map during scan) | No (progress ring only) | No (progress bar only) | No | No | Live counter only |
| **Background Folder Rescan** | Non-blocking (lock-free disk walk + live footer) | Full/partial rescan | Re-reads volume | Full rescan | Full/folder rescan | Folder rescan |
| **Memory Architecture** | SoA + contiguous children + 64 KB LZ4 filenames (\~150–180 MB for 5M files); OS page reclamation on tab close | Low native footprint | Low native footprint | Moderate–high on large trees | Standard per-node heap structs | Very low (terminal) |
| **Multi-Scan Tabs** | Pinned Home tab + independent scan tabs (RAM freed on close) | Single/multi-window | Single view | Multi-window | Single/multi-window | Single session |
| **Privacy Guarantee** | 100% offline, metadata-only, CI-audited zero network imports | Local + optional Cloud Scan | Local (optional update check) | 100% local | 100% local | 100% local |

**Summary of objective differences (facts only):**

* **Cross-platform with native kernel speed:** One shared Rust engine using each OS's fastest metadata path instead of locking users to a single platform.
* **All four major space-map layouts in one app:** Sunburst, Treemap, Circle Packing, and Icicle side-by-side without installing separate utilities.
* **Audited zero-network privacy:** CI fails automatically if any platform binary links a network library or declares a network entitlement.
* **Explicit memory reclamation & non-blocking rescan:** Compressed SoA storage keeps 5M-file scans around \~150–180 MB, closing a tab returns pages to the OS immediately, and rescanning a folder never freezes the UI.

---

## 4. How GitHub Automation & Marketing-Grade `README.md` Work

* **On every `git push` / PR (`.github/workflows/ci.yml`):** Automatically builds and tests `scanner-core` (including lock-free background rescan concurrency tests and `scanner_core.h` header-drift check) and all 3 frontends on `macos-latest`, `windows-latest`, and `ubuntu-22.04`, enforces binary size budgets, and runs 3-OS offline privacy audits.
* **On every version tag (`git tag v1.0.0 && git push --tags`) (`.github/workflows/release.yml`):** Stamps `X.Y.Z` into every OS manifest, builds all 6 platform installers (macOS universal `.dmg`, **both** Windows WinUI 3 zips, Linux `.AppImage`/`.deb`/`.rpm` built on `ubuntu-22.04` for wide glibc 2.35+ compatibility), verifies `lipo -info` for macOS Universal binaries, writes flat `SHA256SUMS.txt`, marks `-rc`/`-beta` tags as pre-releases automatically, and publishes a GitHub Release with auto-generated release notes.
* **`README.md` Storefront:** Crisp, non-verbose, humble and factual marketing page with evergreen `/releases/latest` links and collapsible `<details>` blocks for install/build steps so you never need to edit `README.md` just for version bumps.

---

## 5. Agent-Ready 8-Phase Cross-Platform, UI Parity & Release Plan

---

## Phase 1 — Two-Panel Home Screen & Circular Scan Button (macOS Reference Update)

**Phase Description**: Upgrade the existing macOS `HomeView.swift` to the new **two-panel layout** (drives & folder dropzone on the left; selection summary, signature circular `Scan` button, `Scan as Administrator` checkbox, and privacy footer on the right) so macOS immediately eliminates the blank empty canvas and serves as the visual reference for Windows and Linux.

**Phase Acceptance Criteria**:

* Home screen displays a clean two-panel layout (\~64% left / \~36% right, right panel clamped `290–380 pt`) with zero wasted empty canvas and zero bottom action bar clutter.
* Primary `Scan` action is a distinctive `140 pt` circular button with the DiamondDisk crystalline gradient/ring aesthetic, hover glow, pressed scale, and amber-gold accent ring when `Scan as Administrator` is checked.
* `Return` triggers Scan; double-clicking a drive still launches a normal scan immediately; single-clicking focuses without toggling the checkbox; disabled state works cleanly when nothing is selected or focused.

### Task 1.1: Implement Two-Panel `HomeView` & `CircularScanButton` on macOS

* **What to Do**:
  * Update `mac-app/Sources/DiamondDisk/Views/HomeView.swift`:
    * Keep the top `DiamondDisk` header row (brand mark + title on left; `Full Disk Access` status pill and Preferences `⚙` button on right; remove the old bottom-right scan bar).
    * Split the body into an `HStack(spacing: 0)`:
      * **Left Panel (`frame(maxWidth: .infinity)`):** Scrollable grouped drive cards (`Internal Disks`, `External & Removable`, `Network Volumes`) + drag-and-drop folder dropzone with `Choose Folder(s)...`.
      * **Divider:** Crisp 1px vertical separator.
      * **Right Panel (`frame(minWidth: 290, idealWidth: 340, maxWidth: 380)`):** Subtle elevated surface tint containing:
        1. **Selection Summary Block:** Dynamic title (`"Ready to Scan"` / `"Select a Drive or Folder"`), target label (e.g., `"Macintosh HD"` or `"2 Drives Selected"`), and formatted used-space subtitle.
        2. **Signature `CircularScanButton` (`140×140 pt`):** Custom SwiftUI `ButtonStyle` rendering a radial sapphire→cyan gradient circle, subtle faceted outer ring (`#22D3EE` normally; `#F59E0B` amber-gold when `scanAsAdmin == true`), centered DiamondDisk vector glyph + bold `"Scan"` label, smooth hover glow, and `0.97` press scale.
        3. **`Toggle("Scan as Administrator", isOn: $scanAsAdmin)`** checkbox centered directly beneath the circle (`18 pt` spacing).
        4. **Bottom Caption:** `"100% Local · Metadata Only"` pinned to the bottom of the right panel.
  * Preserve all existing keyboard shortcuts (`Return` to scan, `Up`/`Down` focus, `Space` checkbox toggle) and add a SwiftUI layout/state test verifying selection summary text and enabled/disabled button state in both Light and Dark modes.
* **Acceptance Criteria**:
  * `HomeView` compiles cleanly, fills the window harmoniously at both `860×600` and ultrawide sizes, and passes unit tests for selection summary & admin toggle state.
* **Checks**:
  * `swift build --package-path mac-app`
  * `swift test --package-path mac-app`

---

## Phase 2 — Cross-Platform `scanner-core` Backends & Shared Safety/Volume/Inspector FFI

**Phase Description**: Isolate macOS syscalls behind `#[cfg(target_os = "macos")]`, implement equally fast native backends for Windows (raw NTFS `$MFT` + parallel `FindFirstFileExW` with cloud-placeholder and sparse/compressed accuracy) and Linux (`getdents64` + `statx`), provide OS-appropriate zero-copy COW shared-memory snapshot handoff (`MAP_PRIVATE` FD on Unix; named `CreateFileMappingW` + `FILE_MAP_COPY` on Windows), and expose shared UTF-8 Rust FFI helpers for **volume enumeration**, **symlink-safe OS safety stoppers**, and **on-demand File Inspector metadata**.

**Phase Acceptance Criteria**:

* `scanner-core` compiles and passes all unit/integration tests (including `rescan_does_not_block_readers` and `children_sorted_descending_and_rescan_keeps_ids`) on `macos-latest`, `windows-latest`, and `ubuntu-22.04`.
* `scanner_core.h` exports cross-platform UTF-8 volume listing, safety evaluation, File Inspector metadata, live preview, non-blocking background rescan (`scanner_poll_rescan_progress`), and OS-native COW snapshot handoff.
* OS memory page reclamation runs after merge and `scanner_free` on all three OSes.

### Task 2.1: Platform Abstraction Layer, Cargo Crate Types & Shared Volume/Safety/Inspector FFI

* **What to Do**:
  * Refactor `scanner-core/src/` into `platform/mod.rs` + `platform/macos.rs` (`#[cfg(target_os = "macos")]`), keeping `tree.rs`, `names.rs`, `pool.rs`, `search.rs`, `preview.rs`, `progress.rs`, and `ffi.rs` 100% platform-agnostic. All `const char*` paths crossing C FFI are strictly UTF-8 on every OS.
  * Update `scanner-core/Cargo.toml`:
    * Set `crate-type = ["staticlib", "cdylib", "rlib"]` (macOS staticlib, Windows `scanner_core.dll`, Linux direct `rlib`).
    * Keep `scanner-core` and `linux-app` as separate Cargo manifests so macOS/Windows never resolve Linux GUI deps.
    * Guard OS deps under `[target.'cfg(target_os = "windows")'.dependencies]` (`windows-sys`) and `[target.'cfg(unix)'.dependencies]` (`libc`).
  * Add cross-platform FFI helpers in `scanner-core/src/ffi.rs` (and regenerate `scanner_core.h` via `cbindgen`; note macOS continues using `DiskArbitration` for live mount callbacks while sharing the canonical safety/inspector rules):
    * `scanner_list_volumes(...)` returning mount path, display name, filesystem type, total/used/free/purgeable bytes, media class (`SSD`, `HDD`, `Removable`, `Network`, `Optical`, `Virtual`), read-only flag, and recommended thread count.
    * `scanner_evaluate_safety(path, flags, is_read_only, is_ejected)` enforcing identical symlink/junction-safe hard blocks and soft warnings per OS.
    * `scanner_get_inspector_meta(path, out_meta)` fetching on-demand allocated vs. logical bytes, inode/file-index, link count, created/modified epoch timestamps, and mode/attribute bits.
    * **Cross-Platform COW Snapshot Handoff:** Keep `scanner_write_snapshot_fd` / `scanner_open_mmap_fd` (`MAP_PRIVATE`) on `#[cfg(unix)]`, and add `scanner_write_snapshot_named(handle, mapping_name_utf8)` / `scanner_open_mmap_named(mapping_name_utf8)` on `#[cfg(windows)]` using `CreateFileMappingW` (with a security descriptor granting the calling user SID `FILE_MAP_READ | FILE_MAP_COPY` so an unelevated UI can open an elevated helper's mapping without `ERROR_ACCESS_DENIED`) + `MapViewOfFile(..., FILE_MAP_COPY, 0, 0, 0)`.
* **Acceptance Criteria**:
  * `cargo test` and `cargo clippy` pass on macOS with zero regressions to SoA/LZ4/live-preview/lock-free rescan.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml`
  * `cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings`

### Task 2.2: Windows Fast Backend (Raw NTFS `$MFT` + Parallel `FindFirstFileExW` + `HeapCompact`)

* **What to Do**:
  * Create `scanner-core/src/platform/windows.rs` (`#[cfg(target_os = "windows")]`):
    * **Standard Path (Non-Admin, FAT/exFAT/ReFS/SMB, Sub-Folders & Rescans):** Parallel work-stealing traversal via `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`), automatic `\\?\` long-path prefixing (> 260 chars), UTF-16 ↔ UTF-8 conversion, `FILE_ATTRIBUTE_HIDDEN`/`SYSTEM` flag mapping, and recording reparse points (`FILE_ATTRIBUTE_REPARSE_POINT`) as `FLAG_SYMLINK` with `size = 0` without following them (preventing NTFS junction loops such as `C:\Documents and Settings`).
    * **Cloud Placeholder & Sparse/Compressed Accuracy:** Report `0` allocated bytes for OneDrive/cloud-only placeholder files (`FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN`, matching macOS `SF_DATALESS`). When `FILE_ATTRIBUTE_SPARSE_FILE | FILE_ATTRIBUTE_COMPRESSED` is set (rare), query `GetCompressedFileSizeW` for exact on-disk allocated bytes without slowing down normal files.
    * **Turbo Path (Elevated Admin on Local NTFS Volume Roots):** Open `\\.\<Drive>:` and stream raw `$MFT` records via `FSCTL_GET_NTFS_VOLUME_DATA` + `FSCTL_GET_RETRIEVAL_POINTERS`. Strictly skip unused/deleted records (flags bit 0 == 0), select Win32/POSIX `$FILE_NAME` namespaces over DOS 8.3 (`PROGRA~1`), deduplicate NTFS hard links by assigning `$DATA` size to the first Win32 `$FILE_NAME` and `0` to additional hard-link names on the same record, parse resident and non-resident `$DATA` allocated sizes (including `$ATTRIBUTE_LIST` extensions), resolve out-of-order MFT parent links in one $O(N)$ pass while discarding orphan records whose ancestor chain does not reach root record `#5`, and fall back cleanly to parallel `FindFirstFileExW` if not elevated, not NTFS, or any IOCTL fails.
    * **Volume Discovery, Safety & Memory Reclamation:** `GetLogicalDrives` + `GetDiskFreeSpaceExW` (computing `used = total - free` for accurate Hidden Space) + `GetVolumeInformationW` + `IOCTL_STORAGE_QUERY_PROPERTY` (SSD vs. HDD thread tuning); hard-block `C:\Windows`, `C:\Program Files`, `C:\Program Files (x86)`, `C:\ProgramData`, drive roots, and read-only volumes; implement `reclaim_os_memory()` via `HeapCompact(GetProcessHeap(), 0)`.
* **Acceptance Criteria**:
  * `cargo test` on `windows-latest` scans synthetic trees (hidden files, junctions, `\\?\` long paths, sparse files) with exact byte totals, tests `$MFT` out-of-order parent/orphan resolution on a synthetic record buffer, and passes `rescan_does_not_block_readers`.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml` *(on Windows)*

### Task 2.3: Linux Fast Backend (`getdents64` + `statx` + `/proc/mounts` + `malloc_trim`)

* **What to Do**:
  * Create `scanner-core/src/platform/linux.rs` (`#[cfg(target_os = "linux")]`):
    * **Fast Traversal:** Open directories with `O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`, batch-read via raw `libc::syscall(libc::SYS_getdents64, fd, buf, 262144)`, and query `statx(dir_fd, name, AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT, ...)` using `stx_blocks * 512` for allocated bytes.
    * **Mount Boundaries & Accurate ext4 Volume Accounting:** Parse `/proc/mounts` to skip `/proc`, `/sys`, `/dev`, `/run`, `tmpfs`, `cgroup*`, `overlay`, `squashfs` (unless explicitly targeted) and stay on the target `st_dev` when scanning `/`. Compute `volume_used_bytes = (f_blocks - f_bfree) * f_frsize` via `statvfs` (strictly using `f_bfree`, **never** `f_bavail`, so ext4's 5% root-reserved blocks aren't misreported as Hidden Space).
    * **Volume Discovery, Safety & Memory Reclamation:** Detect SSD vs. HDD via `/sys/block/<dev>/queue/rotational` (10 threads SSD, 2 threads HDD); hard-block `/`, `/bin`, `/boot`, `/dev`, `/etc`, `/lib*`, `/proc`, `/sbin`, `/sys`, `/usr`; implement `reclaim_os_memory()` via `libc::malloc_trim(0)`.
* **Acceptance Criteria**:
  * `cargo test` on `ubuntu-22.04` scans synthetic trees (circular symlinks, hard links, dotfiles, `chmod 000` dirs) with identical counts/sizes, skips `/proc`/`/sys`, and passes `rescan_does_not_block_readers`.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml` *(on Linux)*

---

## Phase 3 — Windows WinUI 3 Frontend (`windows-app/`) — Full 1:1 Parity & Dual Builds

**Phase Description**: Build the native Windows 10/11 WinUI 3 frontend (`windows-app/`) in C# (.NET 8) using 100% CLI tooling (`dotnet build` / `dotnet publish`) with a clean **`DiamondDisk.Core` (headless-testable)** + **`DiamondDisk` (WinUI 3)** project split, achieving **1:1 visual and behavioral parity** with macOS while publishing **both** framework-dependent (\~4–8 MB) and self-contained (\~60–85 MB) builds.

**Phase Acceptance Criteria**:

* Both `SelfContained=false` (\~4–8 MB) and `SelfContained=true` (\~60–85 MB) unpackaged builds compile cleanly from CLI with `scanner_core.dll` and native `Win2D` (`Microsoft.Graphics.Canvas.dll`) bundled.
* All unit/regression tests in `DiamondDisk.Tests` run cleanly via headless `dotnet test` on `windows-latest` CI.
* Every item in Section 2's 1:1 UI Parity Matrix works identically to macOS, including single tab bar with draggable titlebar region, single View menu, two-panel Home screen with circular Scan button, 4 `Win2D` visualizations, live scan handoff, non-blocking rescan, and Recycle Bin Trash Queue.

### Task 3.1: WinUI 3 Unpackaged Scaffold, `DiamondDisk.Core` Split, Dual Publish & P/Invoke Engine

* **What to Do**:
  * Create three projects under `windows-app/`:
    * `DiamondDisk.Core/DiamondDisk.Core.csproj` (`net8.0-windows10.0.19041.0`, **no** `<UseWinUI>`): holds `ScannerNative.cs` (`[LibraryImport("scanner_core.dll")]` with UTF-8 string marshaling), `RustScannerEngine.cs`, all 4 pure-math visualization layout engines, `ScanFooterFormatter`, `PreviewHandoff` state machine, `HomeSelectionState`, `TrashQueue` safety/export logic, and `AppPreferences`.
    * `DiamondDisk.Tests/DiamondDisk.Tests.csproj` (xUnit referencing `DiamondDisk.Core` so `dotnet test` runs fast and reliably on headless `windows-latest` CI).
    * `DiamondDisk/DiamondDisk.csproj` (`net8.0-windows10.0.19041.0`, `<UseWinUI>true</UseWinUI>`, **`<WindowsPackageType>None</WindowsPackageType>`**, **`<WindowsAppSdkBootstrapInitialize Condition="'$(WindowsAppSDKSelfContained)' != 'true'">true</WindowsAppSdkBootstrapInitialize>`** \[preventing the MSBuild self-contained bootstrapper conflict!\], `Microsoft.WindowsAppSDK`, `Microsoft.Graphics.Win2D`, automatic copy of `scanner_core.dll` and `x64` native Win2D binaries).
  * Verify both CLI publish commands (`SelfContained=false / WindowsAppSDKSelfContained=false` and `SelfContained=true / WindowsAppSDKSelfContained=true`).
* **Acceptance Criteria**:
  * Both publish targets succeed on `windows-latest`, include `scanner_core.dll`, and `dotnet test` passes P/Invoke smoke tests.
* **Checks**:
  * `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`
  * `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj`

### Task 3.2: Single Tab Bar (with Drag Region), Single View Menu, Preferences & Shortcuts

* **What to Do**:
  * Build `MainWindow.xaml` with `ExtendsContentIntoTitleBar = true` and **one** titlebar-integrated `TabView` (`32 pt` fixed height) with an explicit `TabStripFooter` drag region passed to `SetTitleBar(CustomDragRegion)` so the window remains smoothly draggable: pinned non-closable **Home** tab + closable scan tabs (`Ctrl+W` calls `session.Teardown()` immediately and frees RAM; `Ctrl+T` jumps to Home; `Ctrl+1..9` switches tabs).
  * Build **one** compact `MenuBar` directly beneath the tab strip with a single `View` menu containing Visualization (`Sunburst`, `Treemap`, `Circle Packing`, `Icicle`), Pane Layout (`Split`, `Left`, `Right`), Browser (`Tree`, `List`, `Icon`), `Show Hidden Files` (`Ctrl+Shift+.`), and `Filename Truncation` (`Middle`, `Tail`, `Scroll Name`) — two-way bound to the exact same `AppPreferences` as the toolbar.
  * Build `SettingsWindow.xaml` (`Ctrl+,`) with 4 tabs (`General`, `Scanner`, `Permissions`, `Appearance`) persisting to `%LOCALAPPDATA%\DiamondDisk\prefs.json` (`Size Units`, `Default Delete`, `Show Hidden`, `Excluded Paths`, `Thread Override`, `Palette`, `Theme: System | Light | Dark`).
* **Acceptance Criteria**:
  * Menu bar contains exactly one `View` menu; window drags cleanly from the tab strip whitespace; toggling any View option updates the toolbar and open scan tabs live with 0 px layout jump.
* **Checks**:
  * `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

### Task 3.3: Two-Panel Home Screen, Live Drive Monitor & Circular Scan Button + UAC Elevation

* **What to Do**:
  * Build `HomeView.xaml` matching the exact Section 2A two-panel layout (\~64% left / \~36% right, right panel `MinWidth=290`, `MaxWidth=380`):
    * **Left Panel:** Live volume monitor (`WM_DEVICECHANGE` hot-plug/eject broadcasting + `scanner_list_volumes`) grouped into `Internal Disks`, `External & Removable`, `Network Volumes` with 0ms single-click focus, checkbox multi-select, double-click immediate normal scan, capacity bar, and folder drag-and-drop dropzone + `Choose Folder(s)...` (`FolderPicker`).
    * **Right Panel:** Dynamic selection summary + **Signature `140×140 pt` Circular `Scan` Button** (sapphire→cyan radial gradient, crystalline outer ring shifting to amber-gold when elevated, DiamondDisk glyph + bold `"Scan"`, hover glow, press scale, `Return` shortcut) + centered `Scan as Administrator` checkbox + `"100% Local · Metadata Only"` footer.
  * Implement clean Windows Admin elevation: when `Scan as Administrator` is checked and the process is not elevated, launch an elevated worker (`DiamondDisk.exe --helper-scan --pipe <random_id>` via `ShellExecuteEx` `"runas"`) that streams progress over a user-SID-restricted named pipe and hands back the merged Rust arena via a CSPRNG-named `CreateFileMappingW` section (created with explicit user-SID `FILE_MAP_COPY` DACL) mapped copy-on-write via `scanner_open_mmap_named`, enabling < 1s raw NTFS `$MFT` scans without restarting open tabs.
* **Acceptance Criteria**:
  * Plugging/unplugging a USB drive updates the Home screen and notifies open scan tabs; Home screen matches macOS 1:1.
* **Checks**:
  * `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj --filter Home`

### Task 3.4: 4 `Win2D` Visualizations, Split Sunburst Center & Left Summary Footer

* **What to Do**:
  * Implement all 4 visualizations using hardware-accelerated `Win2D` (`CanvasControl`) backed by the pure-C# layout engines in `DiamondDisk.Core`, sharing one `VisualizationContainer`:
    * **Sunburst** (default, center split into top 1/3 `↑ Up` + 1px divider + bottom 2/3 folder name & size, clipped hover highlight).
    * **Treemap** (squarified stock heatmap), **Circle Packing** (deterministic front-chain), and **Icicle** (5-level proportional bars).
  * Enforce the full unified interaction contract (hover sync, click folder to drill, click `"Smaller items (N)"` to scroll right pane, click `"Hidden Space"` to open breakdown sheet, right-click context menu, drag-to-Trash-Queue, active-only geometry caching).
  * Build the fixed-height `28 pt` `VisualizationSummaryBar` with compact `↑ Up` button on left: shows live `ScanProgress` counts during scan (never preview-bucket counts) and `Current` / `Selected` / `Total` while browsing.
* **Acceptance Criteria**:
  * Unit tests verify all 4 layout engines handle 0-byte folders with zero NaNs and `ScanFooter` formats progress counters during scan and Current/Selected/Total while browsing.
* **Checks**:
  * `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj --filter Visualization`

### Task 3.5: Live Progressive Scan Overlay, Preview→Real Handoff & Non-Blocking Rescan

* **What to Do**:
  * Layer `ScanningOverlayView` (translucent Acrylic card with progress ring, files/bytes/speed/elapsed, `Cancel Scan (Esc)`) over `VisualizationContainer`, polling `scanner_poll_live_preview` at 3.3 Hz while the tab is active (pausing on background tabs).
  * Track `engineIdentity` + `displayGeneration` so clearing the preview engine on completion immediately reloads Tree, List, Icon, and all 4 visualization caches with real node IDs (zero stale preview rows).
  * Implement non-blocking folder rescan (`Ctrl+R` / toolbar / context menu): runs `scanner_rescan_node` off the UI thread, polls `scanner_poll_rescan_progress` at \~5 Hz, turns the toolbar rescan icon into a disabled spinner (ignoring duplicate starts), shows the one-line footer (`Rescanning <folder>… <files> files · <bytes>`) above Trash Queue, and reloads on completion.
* **Acceptance Criteria**:
  * Regression tests verify preview→real handoff reloads real children even when root ID stays `1`, and rescan keeps the UI responsive.
* **Checks**:
  * `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj --filter "PreviewHandoff|Rescan"`

### Task 3.6: Right-Pane Explorer (`↑ Up`, Zero Horizontal Scroll, Minimal `SIZE`, Middle Truncation)

* **What to Do**:
  * Build the fixed `30 pt` `RightPaneHeaderBar` (`↑ Up` button + clickable ancestor breadcrumb) above virtualized `Tree`, `List`, and `Icon` views (`ItemsRepeater` / virtualized `ListView` + `TreeView` with collapsed-subtree purging).
  * Enforce zero horizontal row scrolling across all 3 modes (including deeply indented `Tree` rows); lock `SIZE` column to exact measured width of `"999.99 GB"`/`"999.99 GiB"` + `16 pt` padding with right-aligned header flush above values; let `NAME` fill remaining width.
  * Default filenames to middle truncation (`first…last`) with native `ToolTipService` full-name hover tooltips and live switching to `Tail` or cell-isolated `Scroll Name` from the `View` menu.
* **Acceptance Criteria**:
  * Resizing the split pane or expanding 10+ Tree levels never clips `SIZE` or triggers row-level horizontal scrolling.
* **Checks**:
  * `dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64`

### Task 3.7: Search, File Inspector, Quick Preview, Export, `⚠` Badge & Trash Queue

* **What to Do**:
  * Build fixed-height `38 pt` analysis toolbar with compact `~28 pt` Export CSV/JSON icon flyout and reserved leftmost-right amber `⚠` superscript badge popover (clear `"Scan as Administrator"` action + skipped paths list).
  * Build `Ctrl+F` instant search overlay (size/flag filter chips, click/Enter jumps to node), `Ctrl+I` File Inspector popover (calling `scanner_get_inspector_meta`), `Space` lightweight built-in image/text preview popover (+ Open in Default App), and shared right-click context menu (`Reveal in Explorer`, `Open`, `Copy Path`, `Mark for Trash`, `Get Info`, `Rescan Folder`, `Delete Permanently…`).
  * Build **Marked for Trash / Trash Queue** drawer docked bottom-left using `scanner_evaluate_safety` hard/soft stoppers, moving items to Windows Recycle Bin via `IFileOperation` (`FOF_ALLOWUNDO`) or confirmed Permanent Delete, and calling `scanner_mark_deleted` for instant live updates.
* **Acceptance Criteria**:
  * Zero occurrences of `"Collector"` exist in `windows-app/`; all safety, search, and export tests pass.
* **Checks**:
  * `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj`

---

## Phase 4 — Linux Universal Frontend (`linux-app/`, Rust `egui`) — Full 1:1 Parity & Packaging

**Phase Description**: Build the Linux frontend (`linux-app/`) in pure Rust using `eframe`/`egui` (`glow` OpenGL backend) + GTK-free `rfd` (`xdg-portal`) linking `scanner-core` directly (zero FFI overhead, \~4–7 MB stripped binary) with **1:1 visual and behavioral parity** with macOS and Windows across all Linux distributions, plus headless-CI packaging for `.AppImage`, `.deb`, and `.rpm`.

**Phase Acceptance Criteria**:

* Single stripped binary is **≤ 7 MB**, links zero GTK3/GTK4 libraries, and runs identically on GNOME, KDE, XFCE, Wayland, and X11 with crisp HiDPI rendering and clean sans/mono/Unicode symbol typography (zero missing-glyph tofu boxes).
* Matches Section 2's 1:1 UI Parity Matrix completely (two-panel Home screen with circular Scan button, single tab bar, single View menu, 4 visualizations, live scan, non-blocking background rescan, zero-horizontal-scroll explorer, Trash Queue).
* `scripts/package-linux.sh` emits `.AppImage` (via clean `AppDir` + `appimagetool` with `APPIMAGE_EXTRACT_AND_RUN=1`), `.deb`, and `.rpm` cleanly on `ubuntu-22.04`.

### Task 4.1: `linux-app` Scaffold, Unicode/Symbol Fonts, Single Tab Bar, Single View Menu & Preferences

* **What to Do**:
  * Create `linux-app/Cargo.toml` depending on `scanner-core = { path = "../scanner-core" }`, `eframe` (`glow`, minimal features), `rfd = { version = "...", default-features = false, features = ["xdg-portal"] }` (native GNOME/KDE/Wayland/X11 folder picker via D-Bus with **zero GTK3 dependency**), `open`, and minimal release profile (`opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`).
  * Configure crisp HiDPI scaling, `System | Light | Dark` theme matching DiamondDisk's obsidian/slate/cyan/sapphire palette, and **system font fallback loading** (probing standard Noto/DejaVu/Liberation sans, mono, and symbol paths so arrows `↑`, warning icons `⚠`, breadcrumbs `›`, and international/CJK filenames render cleanly without `□` tofu boxes).
  * Build the single `32 pt` `WorkspaceTabBar` (pinned **Home** tab + closable scan tabs dropping `ScanHandle` + calling `malloc_trim(0)` immediately on close; `Ctrl+T`, `Ctrl+W`, `Ctrl+1..9`), single top `View` menu synced with toolbar preferences, and `Ctrl+,` Preferences window (`General`, `Scanner`, `Permissions`, `Appearance` persisted to `~/.config/diamonddisk/prefs.json`).
* **Acceptance Criteria**:
  * `linux-app` compiles cleanly with zero Clippy warnings and renders crisp Light/Dark tabs, menus, and Unicode glyphs.
* **Checks**:
  * `cargo clippy --manifest-path linux-app/Cargo.toml -- -D warnings`

### Task 4.2: Two-Panel Home Screen, Live Mount Monitor, Dropzone & Circular Scan Button + `pkexec` Helper

* **What to Do**:
  * Build `linux-app/src/views/home.rs` matching the exact Section 2A two-panel layout (\~64% left / \~36% right, right panel clamped `290..=380 pt`):
    * **Left Panel:** Live `/proc/mounts` monitor (polling every 2s + broadcasting unmount events to open tabs) via `scanner_core::platform::list_volumes()`, grouped into `Internal Disks`, `External & Removable`, `Network Volumes` with 0ms single-click focus, checkbox multi-select, double-click immediate normal scan, capacity bar, and drag-and-drop dropzone (`ctx.input(|i| i.raw.dropped_files)`) + `Choose Folder(s)...` (`rfd::FileDialog`).
    * **Right Panel:** Dynamic selection summary + **Signature `140×140 pt` Circular `Scan` Button** painted via `egui::Painter` (radial sapphire→cyan gradient, crystalline outer ring shifting to amber-gold when elevated, DiamondDisk glyph + bold `"Scan"`, hover glow, press scale, `Enter` shortcut) + centered `Scan as Administrator` checkbox + `"100% Local · Metadata Only"` footer.
  * Implement clean Linux elevation: when `Scan as Administrator` is checked, spawn `pkexec <exec_path> --helper-scan --socket <unix_socket_path>` where `<exec_path>` resolves `std::env::var("APPIMAGE")` first (when running from an `.AppImage`, because root cannot read a user-owned `/tmp/.mount_*` FUSE mount) and falls back to `std::env::current_exe()`. The root helper streams progress and passes an unlinked `memfd` snapshot FD back via `SCM_RIGHTS` so the GUI **never** runs as root.
* **Acceptance Criteria**:
  * Two-panel Home screen matches macOS & Windows 1:1; dropping a folder or clicking the circular Scan button opens a new scan tab.
* **Checks**:
  * `cargo test --manifest-path linux-app/Cargo.toml home::`

### Task 4.3: 4 GPU Visualizations (`egui::Painter`), Split Sunburst Center & Left Summary Footer

* **What to Do**:
  * Implement all 4 visualizations via hardware-accelerated `egui::Painter` sharing one `VisualizationContainer`:
    * **Sunburst** (default, center split into top 1/3 `↑ Up` + 1px divider + bottom 2/3 folder name & size, clipped hover highlight).
    * **Treemap** (squarified stock heatmap), **Circle Packing**, and **Icicle**.
  * Enforce the full unified interaction contract (hover sync, click-to-drill, `"Smaller items (N)"` scroll-to-tail, `"Hidden Space"` modal, right-click context menu, drag-to-Trash-Queue, active-only geometry cache).
  * Build the fixed-height `28 pt` `VisualizationSummaryBar` with compact `↑ Up` button on left: shows live `ScanProgress` counts during scan (never preview-bucket counts) and `Current` / `Selected` / `Total` while browsing.
* **Acceptance Criteria**:
  * Unit tests verify all 4 layout engines handle 0-byte folders cleanly and footer formatting matches macOS & Windows 1:1.
* **Checks**:
  * `cargo test --manifest-path linux-app/Cargo.toml viz::`

### Task 4.4: Live Progressive Scan Overlay, Preview→Real Handoff & Non-Blocking Rescan

* **What to Do**:
  * Layer translucent frosted `ScanningOverlay` (progress ring, live files/bytes/speed/elapsed, `Cancel Scan (Esc)`) over the active visualization, polling live preview at 3.3 Hz while the tab is active (pausing on background tabs).
  * Track `engine_id` + `display_generation` so clearing preview on completion immediately reloads Tree, List, Icon, and all 4 visualization caches with real node IDs.
  * Implement non-blocking folder rescan (`Ctrl+R` / toolbar / context menu) polling `rescan_progress` at \~5 Hz, replacing the toolbar rescan icon with a disabled spinner (ignoring duplicate starts), and showing the one-line footer (`Rescanning <folder>… <files> files · <bytes>`) above Trash Queue.
* **Acceptance Criteria**:
  * Regression tests verify preview→real handoff reloads real children and background rescan never blocks UI rendering.
* **Checks**:
  * `cargo test --manifest-path linux-app/Cargo.toml rescan::`

### Task 4.5: Right-Pane Explorer (`↑ Up`, Zero Horizontal Scroll, Minimal `SIZE`, Middle Truncation)

* **What to Do**:
  * Build the fixed `30 pt` `RightPaneHeaderBar` (`↑ Up` + clickable ancestor breadcrumb) above strictly virtualized `Tree`, `List`, and `Icon` views (`egui::ScrollArea::vertical().show_rows(...)`, zero horizontal row scrolling).
  * Lock `SIZE` column to exact measured width of `"999.99 GB"`/`"999.99 GiB"` + `16 pt` padding with right-aligned header flush above values; clamp `Tree` indentation so deep trees never push `SIZE` offscreen.
  * Default filenames to middle truncation (`first…last`) with full-name `.on_hover_text(full_name)` tooltip and live `View` menu toggle (`Middle` / `Tail` / cell-isolated `Scroll Name`).
* **Acceptance Criteria**:
  * Narrow split widths and 10+ nested Tree levels keep `SIZE` 100% pinned and visible with zero row horizontal scroll.
* **Checks**:
  * `cargo test --manifest-path linux-app/Cargo.toml explorer::`

### Task 4.6: Search, File Inspector, Quick Preview, Export, `⚠` Badge & Trash Queue

* **What to Do**:
  * Build fixed-height `38 pt` analysis toolbar with compact `~28 pt` Export CSV/JSON icon menu and reserved leftmost-right amber `⚠` superscript badge popover (clear `"Scan as Administrator"` action + skipped paths list).
  * Build `Ctrl+F` instant search modal (size/flag chips, click/Enter jumps to node), `Ctrl+I` File Inspector popover (calling `scanner_core::platform::inspector_meta`), `Space` lightweight built-in image/text preview modal (+ Open with default app), and shared context menu (`Reveal in File Manager`, `Open`, `Copy Path`, `Mark for Trash`, `Get Info`, `Rescan Folder`, `Delete Permanently…`).
  * Build **Marked for Trash / Trash Queue** drawer using shared Rust `evaluate_safety` stoppers, moving items to FreeDesktop Trash (`~/.local/share/Trash/{files,info}` with `.trashinfo` spec, and handling cross-filesystem `EXDEV` mounts via `<mount_top>/.Trash-$UID/{files,info}` per FreeDesktop Trash Spec 1.0 before falling back cleanly) or confirmed Permanent Delete, and calling `mark_deleted` for instant live updates.
* **Acceptance Criteria**:
  * Zero occurrences of `"Collector"` exist in `linux-app/`; stripped release binary is **≤ 7 MB**.
* **Checks**:
  * `cargo build --release --manifest-path linux-app/Cargo.toml`
  * `cargo test --manifest-path linux-app/Cargo.toml`

### Task 4.7: Linux Packaging Scripts (`.AppImage`, `.deb`, `.rpm`) & Desktop Metadata

* **What to Do**:
  * Add `resources/linux/com.diamonddisk.app.desktop`, `resources/linux/com.diamonddisk.app.metainfo.xml`, `resources/linux/nfpm.yaml`, and `resources/linux/diamonddisk.png` (`256×256` + `512×512`).
  * Write `scripts/package-linux.sh <version>` accepting the release version string and producing:
    * `.deb` and `.rpm` cleanly via **`nfpm`** (zero `rpmbuild` dependency on Ubuntu runners).
    * `.AppImage` by assembling a clean `AppDir` (`AppRun`, `usr/bin/diamonddisk`, `.desktop`, icon — without bundling distro `libc`/`libGL`) and packing directly with `appimagetool` under **`APPIMAGE_EXTRACT_AND_RUN=1`** (mandatory for headless GitHub Actions runners without FUSE).
  * Verify `ldd` shows only universal system libs (`libc`, `libm`, `libGL`, `libX11`/`libwayland`) and zero GTK or network libraries (`libcurl`, `libssl`).
* **Acceptance Criteria**:
  * `bash scripts/package-linux.sh 0.1.0` emits `.AppImage`, `.deb`, and `.rpm` cleanly on `ubuntu-22.04`.
* **Checks**:
  * `bash scripts/package-linux.sh 0.1.0`

---

## Phase 5 — GitHub Actions CI (`ci.yml`) — Auto-Check Every Push & PR

**Phase Description**: Create a fast, cached GitHub Actions CI workflow that automatically builds, lints, checks C header drift, tests (including rescan concurrency, scan footer, preview handoff, and two-panel Home tests), checks binary size budgets, and runs 3-OS offline privacy audits on every push and pull request.

**Phase Acceptance Criteria**:

* Pushing to `main` or opening a PR triggers parallel jobs on `macos-latest`, `windows-latest`, and `ubuntu-22.04`.
* Uses `Swatinem/rust-cache` (targeting `scanner-core` and `linux-app`) plus NuGet/SwiftPM caching.
* Fails if `scanner_core.h` drifts from `ffi.rs` or if any platform binary links a network library/entitlement.

### Task 5.1: Multi-OS CI Workflow (`.github/workflows/ci.yml`)

* **What to Do**:
  * Create `.github/workflows/ci.yml` triggered on `push` (`main`) and `pull_request` with `concurrency` cancellation of stale runs:
    * **Job `macos` (`macos-latest`):** Install `cbindgen` & `just`, restore Rust cache (`workspaces: "scanner-core"`), verify `cbindgen` produces zero diff on `mac-app/Sources/CScannerCore/scanner_core.h`, run `cargo test` (including `rescan_does_not_block_readers`), `cargo clippy`, `swift test` (including `ScanFooter`, `PreviewHandoff`, `Rescan`), assemble `DiamondDisk.app`, run `scripts/privacy_audit.sh`, and assert binary size < 4 MB.
    * **Job `windows` (`windows-latest`):** Restore Rust & NuGet caches, build `scanner_core.dll`, run `cargo test` (including `rescan_does_not_block_readers`), build `windows-app/DiamondDisk/DiamondDisk.csproj` and run `dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj`, and run a deterministic privacy check using `objdump -p` (Git Bash/MinGW, always available on `windows-latest`) on `scanner_core.dll` confirming zero `ws2_32.dll`/`winhttp.dll`/`wininet.dll` imports, plus ripgrep confirming zero `HttpClient`/`System.Net` references in `windows-app/`.
    * **Job `linux` (`ubuntu-22.04`):** Install OpenGL/X11/Wayland/xkb dev libs (`libxkbcommon-dev`, `libgl1-mesa-dev`, `libwayland-dev`, `libx11-dev`), restore Rust caches (`workspaces: "scanner-core\nlinux-app"`), run `cargo test` & `cargo clippy`, build release binary, assert stripped size < 8 MB, and verify zero network library links via `ldd`/`nm`.
* **Acceptance Criteria**:
  * Workflow passes YAML validation and runs green across all 3 runners on push.
* **Checks**:
  * `python3 -c "import yaml; yaml.safe_load(open('.github/workflows/ci.yml'))"`

---

## Phase 6 — Automated Multi-Platform Release Pipeline (`release.yml`)

**Phase Description**: Create a tag-triggered GitHub Actions release pipeline (`git tag vX.Y.Z && git push --tags`) that automatically stamps numeric `X.Y.Z` into all OS manifests, builds all 6 platform packages (including both Windows WinUI 3 variants and glibc-2.35-compatible Linux packages on `ubuntu-22.04`), verifies macOS Universal `lipo -info`, optionally signs/notarizes, computes flat `SHA256SUMS.txt`, marks `-rc`/`-beta` tags as pre-releases automatically, and publishes a GitHub Release with auto-generated notes.

**Phase Acceptance Criteria**:

* Pushing any `v*` tag (or invoking `workflow_dispatch` with an explicit `version` input) automatically stamps `X.Y.Z` into `Info.plist` (`CFBundleShortVersionString` & `CFBundleVersion`), `DiamondDisk.csproj`, and Linux packages, then publishes:
  * `DiamondDisk-macOS-universal.dmg` (verified `arm64 x86_64` via `lipo -info`; signed & notarized if Apple secrets exist; clean unsigned fallback otherwise)
  * `DiamondDisk-win-x64-framework-dependent.zip` (\~4–8 MB)
  * `DiamondDisk-win-x64-self-contained.zip` (\~60–85 MB)
  * `DiamondDisk-linux-x86_64.AppImage`, `.deb`, and `.rpm`
  * Flat `SHA256SUMS.txt` + auto-generated Release Notes.

### Task 6.1: Tag-Driven Release Workflow (`.github/workflows/release.yml` & `.github/release.yml`)

* **What to Do**:
  * Create `.github/release.yml` configuring categorized release notes (`🚀 Features`, `⚡ Performance & Memory`, `🐛 Bug Fixes`, `🛠 Maintenance`).
  * Create `.github/workflows/release.yml` triggered on `push.tags: ['v*']` + `workflow_dispatch` (with optional `inputs.version` defaulting to `0.0.0-dev` so manual test runs never pass non-numeric `main` to MSBuild) with `permissions: contents: write`:
    * Derive `VERSION` (`inputs.version` on manual dispatch, else `${GITHUB_REF_NAME#v}`) and numeric `MSBUILD_VERSION` (stripping any `-rc`/`-beta` suffix for Windows `AssemblyVersion`/`FileVersion`) and stamp into `Info.plist`, `DiamondDisk.csproj`, and `scripts/package-linux.sh "$VERSION"`.
    * **`build-macos` (`macos-latest`):** Add `aarch64-apple-darwin` & `x86_64-apple-darwin` targets, build Universal `DiamondDisk.app` & `.dmg`, assert `lipo -info` contains both `arm64` and `x86_64`, sign/notarize/staple if `secrets.APPLE_CERTIFICATE_P12` is present, upload artifact.
    * **`build-windows` (`windows-latest`):** Build `scanner_core.dll`, run **both** `dotnet publish` commands (`SelfContained=false / WindowsAppSDKSelfContained=false` and `SelfContained=true / WindowsAppSDKSelfContained=true`), optionally Authenticode-sign if `secrets.WINDOWS_CERT_PFX` is set, zip and upload both artifacts.
    * **`build-linux` (`ubuntu-22.04`):** Build release `linux-app` (glibc 2.35 baseline for broad distro compatibility), run `APPIMAGE_EXTRACT_AND_RUN=1 bash scripts/package-linux.sh "$VERSION"`, upload `.AppImage`, `.deb`, `.rpm`.
    * **`publish-release` (`ubuntu-22.04`):** Download all artifacts flattened into `dist/` (`merge-multiple: true`), run `(cd dist && sha256sum * > SHA256SUMS.txt)`, and publish via `softprops/action-gh-release@v2` (`files: dist/*`, `generate_release_notes: true`, `prerelease: ${{ contains(github.ref_name, '-') }}`).
* **Acceptance Criteria**:
  * Pushing a pre-release tag (`v0.1.0-rc1`) produces a GitHub Pre-release with all 6 installers + flat `SHA256SUMS.txt` + auto-generated release notes without overwriting `/releases/latest`.
* **Checks**:
  * `python3 -c "import yaml; yaml.safe_load(open('.github/workflows/release.yml'))"`
  * `python3 -c "import yaml; yaml.safe_load(open('.github/release.yml'))"`

---

## Phase 7 — Marketing-Grade `README.md`, Visual Assets & Repo Hygiene

**Phase Description**: Craft a flagship, marketing-page-quality `README.md` that is crisp, modern, humble, and strictly factual—zero verbose walls of text—backed by Light/Dark screenshots (including the Two-Panel Home Screen and 4-visualization Analysis View), a 4-metric strip, a respectful comparison table, evergreen one-click downloads, collapsible install/build sections, plus `docs/RELEASING.md`, `CONTRIBUTING.md`, `LICENSE`, and `.gitignore`.

**Phase Acceptance Criteria**:

* `README.md` is scannable in < 15 seconds (\~130–175 lines excluding collapsible `<details>` blocks) and renders cleanly in both GitHub Dark and Light modes.
* All download links point to evergreen `/releases/latest` URLs; `docs/RELEASING.md`, `CONTRIBUTING.md`, `LICENSE`, and `.gitignore` are complete.

### Task 7.1: Author Marketing-Grade `README.md` & Visual Asset Structure

* **What to Do**:
  * Create `docs/media/` placeholder checklist for high-DPI visuals (`hero-dark.png`, `hero-light.png`, `home-dark.png`, `home-light.png` via GitHub `<picture>` light/dark switching, plus optional 4-visualization collage).
  * Author root `README.md` following this exact **tight, humble & factual storefront structure**:
    1. **Centered Hero (`<div align="center">`):** DiamondDisk mark (`88×88`), `# DiamondDisk`, 1-line tagline (*"Fast, low-memory, 100% offline disk analyzer for macOS, Windows, and Linux."*), 1 row of `flat-square` badges (Latest Release, CI, MIT License, Platforms, 100% Offline), quick nav links, and full-width Light/Dark hero `<picture>`.
    2. **4-Metric At-a-Glance Strip:** **`< 2 sec`** *(1 TB NVMe scan)* | **`~150 MB`** *(RAM for 5M files)* | **`~2–7 MB`** *(native binary)* | **`0 bytes`** *(telemetry / network)*.
    3. **Compact 6-Item Feature Grid** (max 1–2 crisp lines each): Kernel-Speed Rust Core · 4 Interactive Visualizations + Live Scan · Tabbed Workspace & Non-Blocking Rescans · Zero-Hitch Explorer · Safe Trash Queue · 100% Private & Offline.
    4. **Humble, Factual "How It Compares" Table** (from Section 3, acknowledging existing tools respectfully and sticking strictly to verifiable facts).
    5. **Evergreen Download Matrix (`/releases/latest`):** macOS Universal `.dmg`, Windows Standard (\~4–8 MB) & Standalone (\~60–85 MB) zips, Linux `.AppImage` / `.deb` / `.rpm` — followed immediately by a collapsed `<details><summary>Installation & First-Launch Notes (Gatekeeper / SmartScreen / AppImage)</summary>`.
    6. **Collapsible `<details><summary>Build from Source (3 Commands)</summary>`** for macOS, Windows, and Linux.
    7. **Minimal Footer:** License + `CONTRIBUTING.md`.
* **Acceptance Criteria**:
  * `README.md` is concise, visually sharp, humble, and every command/link matches the repo.
* **Checks**:
  * `test -f README.md && wc -l README.md`

### Task 7.2: `docs/RELEASING.md`, `CONTRIBUTING.md`, `LICENSE` & Root `.gitignore`

* **What to Do**:
  * Write `docs/RELEASING.md` documenting the 2-command release flow (`git tag vX.Y.Z && git push origin vX.Y.Z`) and optional signing secrets (`APPLE_CERTIFICATE_P12`, `WINDOWS_CERT_PFX`).
  * Add `CONTRIBUTING.md` (PR checklist, per-OS `just check`, privacy rules), `LICENSE` (MIT), and root `.gitignore` excluding `target/`, `.build/`, `build/`, `dist/`, `windows-app/*/bin/`, `windows-app/*/obj/`, and `.DS_Store`.
* **Acceptance Criteria**:
  * `git status --short` after local builds shows zero untracked build artifacts.
* **Checks**:
  * `just check`
  * `git status --short`

---

## Phase 8 — Cross-Platform 1:1 Parity, Memory & Privacy Sign-Off

**Phase Description**: Execute a final verification gate across macOS, Windows, and Linux to confirm identical UI/UX parity, memory targets, non-blocking rescan responsiveness, binary size budgets, and zero-network privacy guarantees before cutting `v1.0.0`.

**Phase Acceptance Criteria**:

* All 3 OS builds pass CI green, meet their binary size budgets, pass offline privacy audits, and match Section 2's 1:1 UI Parity Matrix with zero missing screens or controls.

### Task 8.1: 3-OS Parity, RSS, Rescan & Privacy Verification Checklist

* **What to Do**:
  * Verify on macOS, Windows 11, and Ubuntu/Fedora Linux:
    1. **Two-Panel Home Screen:** Left drives + dropzone, right selection summary + `140 pt` circular `Scan` button + `Scan as Administrator` checkbox (amber ring when checked), balanced at both `860 pt` and ultrawide widths.
    2. **Chrome & Menus:** Single tab bar (pinned Home + closable scan tabs + draggable titlebar whitespace), single `View` menu 100% synced with toolbar, Preferences (`System | Light | Dark`, `SI | Binary`, Palette) synced live, zero layout jumps.
    3. **Visualizations & Live Scan:** All 4 charts (`Sunburst` with 1/3 `↑ Up` + 2/3 info center, `Treemap`, `Circle Packing`, `Icicle`), 3.3 Hz progressive scan behind translucent HUD, clean preview→real handoff with zero stale rows, progress-driven scan footer switching to Current/Selected/Total while browsing.
    4. **Background Rescan & Explorer:** Lock-free folder rescan with live one-line footer (window remains scrollable), right-pane `↑ Up` + breadcrumb, zero horizontal row scroll, minimal right-aligned `SIZE`, middle truncation + tooltips, compact Export menu, `⚠` badge popover, and **Marked for Trash / Trash Queue** (0 occurrences of `"Collector"`).
    5. **Memory & Privacy:** Post-scan RSS \~150–180 MB for 5M files, immediate RAM reclamation on tab close, and 0 network imports/entitlements on all 3 OSes.
* **Acceptance Criteria**:
  * Every checklist item passes across macOS, Windows, and Linux with CI green.
* **Checks**:
  * `just check`
  * `bash scripts/privacy_audit.sh build/DiamondDisk.app`

---

## Implementation Status

### Task 1.1
* Status: done. Swift tests 26 passed after the two-panel Home and circular Scan button landed.
* Verified: `swift build --package-path mac-app`, `swift test --package-path mac-app`.
* Not verified: live window screenshots at 860 pt and ultrawide.

### Task 2.1
* Status: done. Platform modules, crate types, volume/safety/inspector FFI, and named Windows snapshot APIs are in tree. `scanner_core.h` regenerates with cbindgen 0.29.4 and matches the checked-in header.
* Verified: macOS `cargo test` 32 passed, clippy `-D warnings` clean.
* Not verified: Windows runtime handoff of a named mapping.

### Task 2.2
* Status: partial. Windows backend and MFT parser compile for `x86_64-pc-windows-gnu`; `$MFT` still reads sequentially from `MftStartLcn`.
* Verified: Windows GNU `cargo check` and clippy `-D warnings`.
* Not verified: `cargo test` on `windows-latest`.

### Task 2.3
* Status: done. Linux `getdents64`/`statx` backend, mount skips, and `f_bfree` accounting are in tree.
* Verified: Docker `ubuntu`/`rust:1.92` `cargo test` 29 passed, clippy clean.

### Task 3.1–3.7
* Status: partial. WinUI 3 unpackaged project, Core/Tests split, P/Invoke engine, Home selection, four layout engines, Trash Queue, and helper named-pipe handoff are written. The window is still code-built rather than full XAML Home/Settings/Win2D `TabView`.
* Verified: source review and YAML/CI wiring. Host has no Windows SDK.
* Not verified: `dotnet build`, `dotnet test`, dual publish, USB hot-plug, Recycle Bin.

### Task 4.1–4.6
* Status: done for the checks this host can run. Linux egui app, Home, four maps, rescan, explorer, trash, and helper handoff compile and test.
* Verified: Docker `cargo test` 10 passed, clippy `-D warnings` clean, release binary 7,291,864 bytes.
* Not verified: live desktop on GNOME/KDE/Wayland/X11.

### Task 4.7
* Status: done on this host’s aarch64 Docker. `scripts/package-linux.sh 0.1.0` emitted AppImage, deb, and rpm. Filenames keep the plan’s `linux-x86_64` names; the CI `ubuntu-22.04` runner is the x86_64 producer.
* Verified: packaging script, `ldd` showed libc/libm/libgcc only.

### Task 5.1
* Status: done. `.github/workflows/ci.yml` covers macOS, Windows, and Linux, header drift, caches, size, and privacy.
* Verified: Ruby YAML load.
* Not verified: a GitHub Actions run.

### Task 6.1
* Status: done. Tag/`workflow_dispatch` release builds the six artifacts and `SHA256SUMS.txt`. Signing runs only when secrets exist.
* Verified: Ruby YAML load.
* Not verified: a tag push or GitHub Release.

### Task 7.1
* Status: partial. `README.md` is 132 lines and points at `/releases/latest`. `docs/media/` still has a screenshot checklist and no PNGs.
* Verified: `wc -l README.md`.

### Task 7.2
* Status: done. `docs/RELEASING.md`, `CONTRIBUTING.md`, `LICENSE`, and `.gitignore` are present.
* Verified: `git status --short` after local builds showed no untracked `target/`, `.build/`, `build/`, or `dist/`. `just` is not installed, so `just check` was not run; the same commands ran directly.

### Task 8.1
* Status: partial. macOS privacy audit passed. Linux size and privacy checks passed in Docker.
* Verified: `bash scripts/privacy_audit.sh build/DiamondDisk.app`.
* Not verified: Windows/Linux GUI visual parity, 5M-file RSS, and GitHub CI green on all three runners. Needs a Windows machine, a Linux desktop, and a CI run. Agent part: local macOS/Linux checks above.