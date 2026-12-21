# Final App Development Spec: DiamondDisk (Ultra-Fast, Low-Memory macOS Disk Scanner)

## 1. Locked-In Architecture, Branding, Toolchain & Targets

* **App Name:** **DiamondDisk**
* **Bundle / Targets:** `DiamondDisk.app` (`com.diamonddisk.app`), `DiamondDiskHelper` (`com.diamonddisk.app.helper`), `DiamondDisk.dmg`
* **Architecture:** **Rust Core (`libscanner_core.a`) + Thin Native macOS UI (Swift / AppKit / SwiftUI)** bridged via a zero-copy C FFI.
* **100% CLI Build Workflow (Zero Xcode IDE):**
  * **No `.xcodeproj`, no Interface Builder, no Xcode GUI.** Only macOS Command Line Tools (`xcode-select --install`), Rust (`rustup` with `aarch64-apple-darwin` & `x86_64-apple-darwin` targets), `cbindgen`, and `just` are required.
  * **Rust Core:** Fast host-arch builds for dev (`just build-debug`), and Universal static library (`arm64` + `x86_64` merged via `lipo`) for release (`just build-release`), both outputting to a stable path (`scanner-core/target/current/libscanner_core.a`) with C headers auto-generated via `cbindgen`.
  * **Swift UI & Helper:** Built with **Swift Package Manager (`mac-app/Package.swift`)** using `swift build -c release --arch arm64 --arch x86_64 -Xlinker -dead_strip` and a local C module target (`CScannerCore`). SwiftUI/AppKit live in macOS's `dyld` shared cache, adding \~0 bytes to the binary.
  * **Bundling, Dev Signing & Release:** Orchestrated via a single `justfile` that compiles Rust + Swift, assembles `DiamondDisk.app` (`Contents/MacOS`, `Contents/Resources`, `Contents/Library/LaunchDaemons`, `Contents/Library/HelperTools`, `Info.plist`, `AppIcon.icns` via `iconutil`), supports `just sign-dev` (required for local `SMAppService` helper testing), signs via `codesign`, notarizes via `xcrun notarytool`, and packages `DiamondDisk.dmg` via `hdiutil`.
* **Target Metrics (Realistic & Verified):**
  * **Release Bundle Size:** **\~1.5–3 MB** total (Universal `DiamondDisk` + `DiamondDiskHelper` both statically linking stripped `libscanner_core.a`)
  * **Idle RAM:** **< 10–15 MB**
  * **Peak Scan RAM:** **\~50–55 MB per 1M files** (\~150–170 MB for 3M files: 72 MB nodes + \~65 MB names + 12 MB CSR children + \~12 MB offsets/metadata)
  * **Scan Speed:** **1–2 seconds** for a 1TB APFS NVMe SSD (\~1.5M–4M files)
  * **UI Responsiveness:** **120Hz ProMotion** (zero main-thread blocking)
  * **Privacy:** **100% local & offline** (zero network calls, zero telemetry, zero cloud)

---

## 2. Branding & Icon Specification (All Situations)

### A. Visual Concept — The "DiamondDisk" Mark

* **Core Motif:** A precision-cut **faceted diamond core** nested at the center of a **concentric radial sunburst disk ring**.
* **Color Palette:**
  * **Primary Background (macOS Squircle):** Deep obsidian-slate radial gradient (`#0F172A` outer → `#1E293B` inner) with a subtle specular top highlight and 1px frosted edge rim.
  * **Radial Sunburst Ring:** Segmented arcs in crystalline cyan (`#22D3EE`), electric sapphire (`#3B82F6`), amethyst (`#8B5CF6`), and luminous mint (`#34D399`).
  * **Center Diamond:** Crisp white-to-ice-blue faceted gem (`#FFFFFF` top facet, `#BAE6FD` left, `#38BDF8` right, `#0284C7` bottom pavilion) conveying speed, clarity, and precision.
* **Tone & Personality:** Razor-sharp, trustworthy, minimalist, zero visual clutter—looks completely native alongside modern macOS Tahoe / Sequoia utilities.

### B. Icon Usage Matrix (Every Situation)

| Situation | Size / Format | Description & Adaptation |
| :--- | :--- | :--- |
| **App Icon (Primary)** | `1024×1024` master → `AppIcon.icns` (`16`, `32`, `64`, `128`, `256`, `512`, `@1x`/`@2x`) | Full macOS Big Sur+ rounded-rectangle squircle (824×824 safe canvas, subtle drop shadow). Obsidian base, 3-ring faceted sunburst, luminous central diamond. |
| **Small App Icon (`16×16` / `32×32`)** | `icon_16x16.png`, `icon_16x16@2x.png`, `icon_32x32.png` | Simplified high-contrast variant: removes outer hairline gaps and reduces sunburst to 4 bold solid arcs around a chunky white diamond so it never turns muddy in Finder list views. |
| **Dock Icon — Idle** | `128×128@2x` | Standard `AppIcon.icns` with clean silhouette. |
| **Dock Icon — Active Scan** | Dynamic `NSApp.dockTile` overlay | Renders a slim frosted horizontal progress bar (cyan → blue gradient fill) anchored to the bottom edge of the Dock tile; clears immediately on finish/cancel. |
| **Dock Icon — Admin Scan** | Subtle badge overlay | Adds a tiny amber-gold lock/shield pip at the top-right corner of the Dock tile while a privileged `DiamondDiskHelper` scan is running. |
| **In-App Brand Mark (Header / Onboarding / About)** | Vector SwiftUI `Shape` / `PDF` template (`28×28` to `96×96`) | Crisp borderless version of the sunburst ring + diamond without the outer squircle shadow. Adapts cleanly to Light Mode (deeper sapphire/teal strokes on white) and Dark Mode (luminous cyan/ice strokes on dark slate). |
| **Toolbar / Template / Monochrome Glyph** | `16×16`–`20×20` SF-compatible template | Single-color solid diamond centered inside a thin 3-arc broken ring (`isTemplate = true`). Automatically adopts macOS tint colors. |
| **DMG Installer Volume Icon** | `.VolumeIcon.icns` | Brushed silver/glass external-disk pedestal behind the **DiamondDisk** squircle mark so the mounted `.dmg` looks bespoke. |
| **Document / Export Icon (CSV/JSON)** | Optional file icon badge | Clean white page corner-folded silhouette with the small monochrome DiamondDisk glyph stamped bottom-right. |
| **Notification Icon** | System-supplied `AppIcon.icns` | Uses standard app icon automatically for completion alerts (scans > 15s while unfocused). |

### C. CLI Generation Notes

* Store source PNGs inside `resources/AppIcon.iconset/` (`icon_16x16.png` through `icon_512x512@2x.png`).
* Compile automatically during `scripts/bundle.sh` via `iconutil -c icns resources/AppIcon.iconset -o build/DiamondDisk.app/Contents/Resources/AppIcon.icns`.

---

## 3. Core Scanning Engine (Rust)

### A. Kernel-Level Traversal (`getattrlistbulk`)

* **Primary Path (APFS / HFS+):** Direct macOS **`getattrlistbulk(2)`** syscalls via `libc` using **256KB 8-byte-aligned scratch buffers** per worker thread.
* **Requested Attributes (Single Syscall per Batch):**
  * `commonattr`: `ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_NAME | ATTR_CMN_ERROR | ATTR_CMN_OBJTYPE | ATTR_CMN_FILEID | ATTR_CMN_FLAGS`
  * `fileattr`: `ATTR_FILE_ALLOCSIZE | ATTR_FILE_LINKCOUNT` (note: kernel only returns `fileattr` for regular files `VREG`, never directories/symlinks; parser strictly checks `returned_attrs` bitmasks and computes `ATTR_CMN_NAME` via `attrreference_t` relative offset).
* **Automatic Fallback Path:** Transparently falls back to `fdopendir`/`readdir` + `fstatat(AT_SYMLINK_NOFOLLOW)` if a volume (SMB, FUSE, exFAT, NTFS) returns `ENOTSUP`, `EINVAL`, or `EOPNOTSUPP`.
* **Mid-Scan Hardware Disconnect:** `EIO` / `ENXIO` / `ENODEV` errors abort the scan cleanly with an explicit `Error` state and `errno` instead of spamming permission errors.

### B. APFS Boot Volume Group, Firmlinks & Clones

* On macOS (Catalina+), `/` is a read-only Signed System Volume (SSV) paired with the writable Data volume at `/System/Volumes/Data`. Firmlinks (`/Users`, `/Applications`, `/Library`, `/private/var`, etc.) have a **different `st_dev`** than `/`.
* **Rule:** When scanning `/`, parse `/usr/share/firmlinks` (and `/etc/synthetic.conf`) to **allow crossing** from `root_dev` into the paired `data_dev` via firmlinks, while **explicitly skipping** `/System/Volumes/Data` itself, `/System/Volumes/{Preboot,VM,Recovery,Update,xarts,Hardware}`, `/dev`, `autofs`, and `/Volumes/*` (other mounts). This guarantees every boot-volume file is scanned **exactly once** without stopping at `/Users` or double-counting Data.
* **APFS Clones (`clonefile`):** Cloned files share physical extents on disk, so summed `ATTR_FILE_ALLOCSIZE` can occasionally exceed `volume_used_bytes`. `hidden_bytes` strictly uses `saturating_sub` (clamping to `0`, never underflowing).

### C. Adaptive Work-Stealing Concurrency & Cross-Arena Parent Encoding

* **Media-Aware Thread Pool:** Query `IOKit` / volume properties before scanning:
  * **NVMe / SATA SSDs:** **8–12 worker threads** (hard cap **16 threads**) via `crossbeam-deque` (`Worker::new_lifo()` for low peak directory-queue RAM).
  * **Rotational HDDs, Optical, USB Flash, Network (SMB/NFS/AFP):** Throttle to **1–2 threads**.
* **Lock-Free Cross-Arena Parent Linkage (Zero Extra Memory):**
  * Because Worker B can steal a directory created by Worker A, each queued `DirTask` carries `(parent_packed_ref: u32, path_bytes: Vec<u8>)` (only directories are queued, and `path_bytes` is dropped immediately after `open()`).
  * During scanning, `FileNode.parent` packs `(arena_id << 28) | local_idx` (4 bits = up to 16 worker arenas; 28 bits = up to 268M nodes per worker).
  * During `ScanTree::merge`, one linear pass remaps `node.parent = arena_base_offsets[(p >> 28)] + (p & 0x0FFF_FFFF)` in $O(N)$ with **zero locks and zero extra bytes per node**.

### D. Zero-Allocation Arena, Compact Data Model & `node_id` Stability

```rust
#[repr(C)]
pub struct FileNode {
    pub size_bytes: u64,   // 8 bytes (allocated bytes; rolled-up total for dirs)
    pub parent: u32,       // 4 bytes (packed (arena_id<<28)|local_idx during scan; global node_id post-merge)
    pub name_offset: u32,  // 4 bytes (byte offset into contiguous Vec<u8>, up to 4 GiB)
    pub name_len: u16,     // 2 bytes (max 255 bytes on APFS)
    pub flags: u16,        // 2 bytes (bitflags: dir, hidden, symlink, perm_denied, purgeable, sip, deleted, virtual, package)
} // 20 bytes raw / 24 bytes aligned
```

* **Directory Item Counts Without Bloating `FileNode`:** Store `item_count` only for directories in a compact side-table (`dir_item_counts: FxHashMap<u32, u32>`), keeping files at strictly 24 bytes. Rare per-file metadata (`logical_bytes`, `inode`, `link_count`, timestamps, POSIX mode, owner) is fetched on-demand via `lstat` only when the user opens the Inspector (`Cmd+I`).
* **`node_id` Stability Invariant:** After merge, the arena is **append-only**. `mark_deleted` flags nodes `FLAG_DELETED` and updates ancestor sizes/CSR slices without shifting indices; `rescan_node` marks old children `FLAG_DELETED` and appends newly scanned children to an overlay/tail. Existing UI `node_id`s in navigation history, selection, and the Deletion Collector never become stale.
* **O(1) Filtered Pagination Cache:** For directories with > 1,024 children when `include_hidden == false` or after deletions, cache the compact visible child slice for the most recently queried `parent_node_id` (invalidated on mutation) so scrolling a 500k-child folder stays strictly $O(1)$ per row.
* **Concurrency:** Post-merge `ScanTree` is wrapped in a `RwLock` so concurrent 120Hz Sunburst reads, List scrolling, and Search never block each other.

### E. Zero-Overhead Approximate Progress Tracking

1. **Before Scan:** For full volume root scans, fetch `total_volume_used_bytes` via `statvfs`. For sub-folder scans, set `total_volume_used_bytes = 0` (UI displays indeterminate progress and omits "Hidden Space").
2. **During Scan:** Each worker maintains register-local counters and flushes once per directory into shared `AtomicU64` totals with `Ordering::Relaxed`.
3. **UI Polling:** Swift reads `ScanProgress` at **30–60Hz** to render approximate progress.

### F. Zero-Copy Shared Memory Handoff (`MAP_PRIVATE` COW) for Admin Scans

* When running **"Scan as Administrator"**, `DiamondDiskHelper` runs the exact same Rust engine as root, writes the merged binary arena into an unlinked temporary file descriptor via `scanner_write_snapshot_fd`, and passes that FD over `NSXPCConnection` (`NSFileHandle`).
* `DiamondDisk.app` maps the FD into its Rust `ScanHandle` via `mmap(..., PROT_READ | PROT_WRITE, MAP_PRIVATE, fd, 0)` in **< 1 millisecond**:
  * **Copy-on-Write (`MAP_PRIVATE`):** `mark_deleted` mutates `flags`, `size_bytes`, and CSR sort order in-place without SIGSEGV or upfront copying (macOS only COW-faults the touched pages).
  * **Rescan Overlay:** `rescan_node` appends new nodes/names into a small heap overlay (`appended_nodes`, `appended_names`, `rescan_children_override`) rather than resizing the `mmap` region.

### G. Minimal Binary Release Profile (`scanner-core/Cargo.toml`)

```toml
[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"
```

---

## 4. Zero-Copy C FFI Boundary (`scanner_core.h`)

```c
typedef struct {
    const char** target_paths;
    size_t       target_count;
    const char** exclude_paths;
    size_t       exclude_count;
    uint8_t      thread_count; // 0 = auto (clamped to 1..=16)
} ScanConfig;

typedef struct {
    uint64_t files_scanned;
    uint64_t bytes_scanned;
    uint64_t total_volume_used_bytes; // 0 for sub-folder scans (indeterminate)
    uint32_t permission_denied_count;
    uint8_t  state;      // 0=Running, 1=Merging, 2=Done, 3=Cancelled, 4=Error
    int32_t  error_code; // errno when state == 4 (e.g., EIO/ENXIO on eject)
} ScanProgress;

typedef struct {
    uint64_t allocated_bytes;
    uint32_t item_count; // >0 for directories, 1 for files
    uint32_t parent_id;
    uint16_t flags;
} NodeSummary;

// Lifecycle, Control & Zero-Copy Shared Memory Handoff
uint32_t    scanner_version(void);
ScanHandle* scanner_start(const ScanConfig* config);
void        scanner_poll_progress(const ScanHandle* handle, ScanProgress* out_progress);
void        scanner_cancel(ScanHandle* handle);
void        scanner_free(ScanHandle* handle);
bool        scanner_write_snapshot_fd(const ScanHandle* handle, int fd);
ScanHandle* scanner_open_mmap_fd(int fd);

// Viewport-Only Tree Queries (Zero-Copy Reads)
// Note: scanner_get_node_name and scanner_get_full_path write raw UTF-8 (no NUL)
// and return the exact byte length required. If out_buf == NULL or buf_len == 0,
// they return required length without writing; otherwise they copy min(len, buf_len).
size_t      scanner_get_children(const ScanHandle* handle, uint32_t parent_node_id,
                                 uint32_t offset, uint32_t limit, bool include_hidden,
                                 FileNode* out_nodes, uint32_t* out_node_ids);
size_t      scanner_get_child_count(const ScanHandle* handle, uint32_t parent_node_id,
                                    bool include_hidden);
size_t      scanner_get_node_name(const ScanHandle* handle, uint32_t node_id,
                                  uint8_t* out_buf, size_t buf_len);
size_t      scanner_get_full_path(const ScanHandle* handle, uint32_t node_id,
                                  uint8_t* out_buf, size_t buf_len);
bool        scanner_get_node_summary(const ScanHandle* handle, uint32_t node_id,
                                     NodeSummary* out_summary);

// In-Memory Search & Live Mutation
size_t      scanner_search(const ScanHandle* handle, const char* query,
                           uint64_t min_size, uint16_t required_flags,
                           bool include_hidden, uint32_t max_results,
                           uint32_t* out_node_ids);
bool        scanner_mark_deleted(ScanHandle* handle, uint32_t node_id);
bool        scanner_rescan_node(ScanHandle* handle, uint32_t node_id);
size_t      scanner_get_denied_nodes(const ScanHandle* handle, uint32_t offset,
                                     uint32_t limit, uint32_t* out_node_ids);
```

---

## 5. Complete Screen-by-Screen UI/UX Inventory & Sample Layouts

All screens use native macOS translucency, SF Pro / SF Mono typography, and concise hierarchy.

### Screen 1: Home Screen (Drive & Folder Selector)

```text
+-----------------------------------------------------------------------------+
| (o)(o)(o)   ◆ DiamondDisk                   [● Full Disk Access]   [⚙] [+] |
+-----------------------------------------------------------------------------+
|                                                                             |
|  INTERNAL DISKS                                                             |
|  +-----------------------------------------------------------------------+  |
|  | [x]  [SSD]  Macintosh HD                        APFS · NVMe SSD       |  |
|  |             [███████████████████░░░-----------]  712 GB / 1 TB        |  |
|  |             Used 668 GB  ·  Purgeable 44 GB  ·  Free 288 GB           |  |
|  +-----------------------------------------------------------------------+  |
|                                                                             |
|  EXTERNAL & REMOVABLE                                                       |
|  +-----------------------------------------------------------------------+  |
|  | [ ]  [USB]  T7 Shield                         exFAT · Read/Write      |  |
|  |             [█████████------------------------]  420 GB / 2 TB        |  |
|  +-----------------------------------------------------------------------+  |
|  | [ ]  [TM ]  Time Machine Backup               APFS · Read-Only        |  |
|  |             [██████████████████████-----------]  1.4 TB / 2 TB        |  |
|  +-----------------------------------------------------------------------+  |
|                                                                             |
|  + - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - +    |
|  |        Drop folders or .photoslibrary bundles here to scan          |    |
|  |                     [ Choose Folder(s)... ]                         |    |
|  + - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - - +    |
|                                                                             |
+-----------------------------------------------------------------------------+
|  100% Local · Metadata Only     [ Scan as Administrator ]  [ Scan Selected ]|
+-----------------------------------------------------------------------------+
```

### Screen 2: Onboarding & Full Disk Access (FDA) Wizard (Dialogue)

```text
+------------------------------------------------------------+
|                  (◆)  Welcome to DiamondDisk               |
|         Ultra-fast, 100% local disk scanning for macOS     |
|                                                            |
|  +------------------------------------------------------+  |
|  | 🔒 Privacy Guarantee                                 |  |
|  | Reads only file names and sizes. Zero cloud sync,    |  |
|  | zero telemetry, zero internet access.                |  |
|  +------------------------------------------------------+  |
|                                                            |
|  Full Disk Access lets DiamondDisk scan Mail, Safari,      |
|  Photos Library, Trash, and protected system folders.      |
|                                                            |
|  Status:  ( ) Not Granted yet  (checking every 1s...)      |
|                                                            |
|     [ Continue with Limited Access ]   [ Open Settings ]   |
+------------------------------------------------------------+
```

### Screen 3: Active Scanning Overlay (and Eject/Error State)

```text
+-----------------------------------------------------------------------------+
| (o)(o)(o)   ◆ DiamondDisk — Scanning Macintosh HD                           |
+-----------------------------------------------------------------------------+
|                                                                             |
|                              .-------.                                      |
|                            .'  78%    '.                                    |
|                           /     (◆)     \                                   |
|                           \   Scanning  /                                   |
|                            '.         .'                                    |
|                              '-------'                                      |
|                                                                             |
|         Files Scanned     Data Scanned     Speed          Elapsed           |
|           1,842,910         564.2 GB     1.38M / sec       1.3 s            |
|                                                                             |
|                   ⚠ 3 protected folders skipped so far                      |
|                                                                             |
|                          [  Cancel Scan (Esc)  ]                            |
+-----------------------------------------------------------------------------+
```

*(Sub-folder scans replace the percentage ring with an indeterminate spinner. Hardware disconnect `EIO`/`ENXIO` swaps the card to `"Drive disconnected unexpectedly (EIO) — [Back to Drives]"`.)*

### Screen 4: Primary Analysis View (120Hz Sunburst + Virtualized List)

```text
+-----------------------------------------------------------------------------+
| (o)(o)(o) [<][>]  Macintosh HD > Users > alex    [Split|Ring|List] [.*] [↻] |
+-----------------------------------------------------------------------------+
| ⚠ 3 protected folders could not be scanned  [View Paths] [Grant FDA] [Admin]|
+-----------------------------------------------------------------------------+
|                                    |  NAME                    SIZE          |
|            .-'""""'-.              |  ------------------------------------  |
|         .'  Movies    '.           |  ▸ 📁 Library   [PKG]   142.8 GB ███   |
|        /  .-'""""'-.    \          |  ▸ 📁 Pictures  [.phl]  118.4 GB ██▌   |
|       |  /  alex    \    |         |  ▸ 📁 Movies    [.iml]   84.1 GB █▊    |
|       | |  394.2 GB  |   |         |  ▸ 📁 Projects           31.6 GB █     |
|       |  \          /    |         |  ▸ 📦 Downloads          12.9 GB ▍     |
|        \  '-.____.-'    /          |  ▸ 🙈 .Trash    [HDN]     4.4 GB ▏     |
|         '.  Hidden Sp. .'          |  ▸ ○ Hidden Space [VRT]  21.0 GB ▌     |
|            '-.____.-'              |  ------------------------------------  |
|                                    |  6 items · 394.2 GB                    |
| [ Hover: Pictures · 118.4 GB (30%) ]                                        |
+------------------------------------+----------------------------------------+
| [🗑 Collector: 2 items · 8.4 GB  [Clear]  [ Move to Trash (8.4 GB) ] ]      |
+-----------------------------------------------------------------------------+
```

*(When the volume is ejected while open, the top banner switches to `"⏏ Volume Ejected — Read-Only Snapshot"` and disables Delete, Rescan, and QuickLook.)*

### Screen 5: Deletion Collector (Staged Drawer & Permanent Delete Confirmation)

```text
Expanded Collector Drawer (bottom-left dock):
+--------------------------------------------------------+
| DELETION COLLECTOR                      2 items · 8.4 GB|
+--------------------------------------------------------+
|  [×]  Xcode/DerivedData                6.1 GB   [Safe] |
|  [×]  My.photoslibrary/tmp/cache       2.3 GB   [⚠Lib] |
+--------------------------------------------------------+
|  [ Clear All ]   [ Delete Permanently… ] [ Move to Trash ]
+--------------------------------------------------------+

Permanent Delete Confirmation Sheet:
+--------------------------------------------------------+
|            ⚠ Permanently Delete 2 Items?               |
|  You are about to permanently remove 8.4 GB.           |
|  This action bypasses the Trash and cannot be undone.  |
|                                                        |
|           [ Cancel ]      [ Delete Permanently ]       |
+--------------------------------------------------------+
```

### Screen 6: Hidden Space & APFS Snapshots Sheet (Dialogue)

```text
+--------------------------------------------------------------+
|  Hidden Space Breakdown — Macintosh HD                  [×]  |
+--------------------------------------------------------------+
|  Total Used (macOS)          712.0 GB                        |
|  - Scanned Files             668.0 GB                        |
|  = Hidden Space               44.0 GB                        |
|                                                              |
|  PURGEABLE SPACE             ~26.0 GB (managed by macOS)     |
|  RESTRICTED FOLDERS          3 paths  [Grant FDA] [Admin]    |
|                                                              |
|  LOCAL APFS SNAPSHOTS                                        |
|  +--------------------------------------------------------+  |
|  | com.apple.TimeMachine.2026-12-19-140000    [ Delete ]  |  |
|  | com.apple.os.update-MSU...                 [ Delete ]  |  |
|  +--------------------------------------------------------+  |
|  Note: APFS snapshots share extents; exclusive per-snapshot  |
|  sizes are not exposed by macOS.                             |
|                                                 [ Done ]     |
+--------------------------------------------------------------+
```

### Screen 7: QuickLook (`Space`) & File Inspector (`Cmd+I`) Popover

```text
+-------------------------------------------+
|  📄 archive_2026.dmg              [Done]  |
+-------------------------------------------+
|  Path:      /Users/alex/Downloads/...     |
|  Allocated: 4.21 GB  (Logical: 4.20 GB)   |
|  Items:     1 file                        |
|  Inode:     89412031  (Links: 1)          |
|  Created:   2026-11-04 09:12              |
|  Modified:  2026-12-12 18:45              |
|  Mode:      -rw-r--r--  (alex:staff)      |
|  Flags:     Standard                      |
+-------------------------------------------+
|  [ Reveal in Finder ]  [ Add to Collector]|
+-------------------------------------------+
```

### Screen 8: Instant In-Memory Search Overlay (`Cmd+F`)

```text
+--------------------------------------------------------------+
|  🔍  [ photoslibrary________________________________ ] [Esc] |
|  Filters: [All] [> 100 MB] [> 1 GB] [Hidden] [Packages]      |
+--------------------------------------------------------------+
|  📦 Photos Library.photoslibrary                  118.4 GB   |
|     /Users/alex/Pictures                                     |
|  📦 Photos Backup.photoslibrary                    42.1 GB   |
|     /Volumes/T7 Shield/Archives                              |
+--------------------------------------------------------------+
|  2 matches in 3.4 ms  ·  Enter to jump in Sunburst & List    |
+--------------------------------------------------------------+
```

### Screen 9: Preferences Window (`Cmd+,`)

```text
+--------------------------------------------------------------+
|   [General]    [Scanner]    [Permissions]    [Appearance]    |
+--------------------------------------------------------------+
|  Size Units:          (•) Decimal SI (GB)  ( ) Binary (GiB)  |
|  Show Hidden Files:   [x] Enabled by default                 |
|  Default Delete:      (•) Move to Trash    ( ) Always Ask    |
|  Worker Threads:      [ Auto (10) ▾ ]                        |
|  Excluded Paths:      [ /Users/alex/node_modules  ]  [+] [-] |
|  Sunburst Palette:    [ Vibrant ▾ ]  (Pastel / Colorblind)   |
|  Theme:               (•) System   ( ) Light   ( ) Dark      |
|  Admin Helper:        Installed   [ Uninstall Helper ]       |
+--------------------------------------------------------------+
```

### Screen 10: Permission Denied Paths Popover & Context Menu

```text
Permission Denied Popover:
+--------------------------------------------------+
|  3 Protected Folders Skipped                     |
|  /private/var/root              [Copy] [Reveal]  |
|  /Users/guest/Desktop           [Copy] [Reveal]  |
|  /Library/Application Support/… [Copy] [Reveal]  |
|         [ Grant Full Disk Access ]  [ Admin ]    |
+--------------------------------------------------+

Right-Click Context Menu (Sunburst & List):
+-----------------------------+
| QuickLook             Space |
| Reveal in Finder      ⇧⌘R   |
| Open                        |
| Copy Path             ⌥⌘C   |
|-----------------------------|
| Add to Collector      ⌘⌫    |
| Get Info              ⌘I    |
| Rescan Folder         ⌘R    |
|-----------------------------|
| Delete Immediately…         |
+-----------------------------+
```

---

## 6. Full Feature & Safety Matrix

* **Universal Disk Support:** Internal, External, Removable; NVMe/SATA SSD, HDD, Flash/SD/CF, Optical; USB, Thunderbolt, FireWire, Network (SMB, AFP, NFS, WebDAV, FUSE), Virtual (`.dmg`, FUSE); APFS, HFS+, HFS, NTFS, FAT, exFAT, Time Machine volumes (read-only).
* **System Libraries:** Full traversal into `.photoslibrary`, `.imovielibrary`, `.fcpbundle`, `.app`, hidden dotfiles, `~/.Trash`, and system folders.
* **Safety Stoppers:** Hard block on SIP (`SF_RESTRICTED`), `/System`, `/usr`, `/bin`, `/sbin`, `/Library/Apple`, `/private/var/vm`, `/dev`, `/`, read-only/ejected volumes, and the app bundle itself—canonicalizing parent directories while **preserving symlink leaf identity** so harmless user symlinks can still be deleted. Soft warnings on `~/Library`, `.photoslibrary`, `.imovielibrary`, and `.app` internals.
* **100% Local & Private:** Metadata-only reads, zero network entitlements, zero telemetry, no automated cleaning.

---

## 7. Agent-Ready 12-Phase CLI Engineering Plan

---

## Phase 1 — Zero-Xcode Monorepo, SPM Bridge & CLI Build Pipeline

**Phase Description**: Establish the complete CLI-only repository structure, fast host-arch dev + Universal release Rust library + `cbindgen` header pipeline, Swift Package Manager integration, `.app` bundle assembler, dev-signing recipe, and synthetic benchmark harness so every subsequent phase builds, tests, and measures binary size from the terminal without Xcode IDE.

**Phase Acceptance Criteria**:

* `just doctor` verifies macOS CLT, Rust `arm64`/`x86_64` targets, `cbindgen`, and `just`.
* `just build-debug` (fast single-arch) and `just bundle` produce a runnable `build/DiamondDisk.app` with zero Xcode IDE usage.
* `libscanner_core.a` compiles as a Universal Binary (`arm64` + `x86_64`) in release with `cbindgen` auto-generating `mac-app/Sources/CScannerCore/scanner_core.h`.
* `just check` runs Rust unit tests, Clippy, Swift tests, and prints exact stripped Mach-O binary sizes.

### Task 1.1: Monorepo Layout, Rust Workspace & Release Profile

* **What to Do**:
  * Create directory layout: `scanner-core/`, `mac-app/`, `scripts/`, `resources/`, and root `justfile`.
  * Initialize `scanner-core/Cargo.toml` as a `staticlib` + `rlib` crate (`name = "scanner_core"`) with minimal dependencies (`libc`, `crossbeam-deque`, `rustc-hash`) and release profile (`opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`).
  * Add `scanner-core/cbindgen.toml` configured for C language output, `#pragma once`, and explicit `ScanConfig`, `FileNode`, `ScanProgress`, and `NodeSummary` exports.
  * Create a minimal stub `scanner-core/src/ffi.rs` exporting `scanner_version() -> u32` to verify end-to-end linking.
* **Acceptance Criteria**:
  * `cargo build --release` emits `target/release/libscanner_core.a`.
  * `cbindgen --config scanner-core/cbindgen.toml scanner-core --output mac-app/Sources/CScannerCore/scanner_core.h` produces a valid C header with zero warnings.
* **Checks**:
  * `cargo clippy --manifest-path scanner-core/Cargo.toml --all-targets -- -D warnings`
  * `cargo test --manifest-path scanner-core/Cargo.toml`

### Task 1.2: Swift Package Manager (`Package.swift`) & C FFI Module Bridge

* **What to Do**:
  * Create `mac-app/Sources/CScannerCore/module.modulemap` exposing `header "scanner_core.h"` and `export *`.
  * Create `mac-app/Package.swift` (swift-tools-version: 5.10, platform `.macOS(.v13)`) defining:
    * `.target(name: "CScannerCore")` with linker settings pointing to `../scanner-core/target/current/libscanner_core.a` and system frameworks (`DiskArbitration`, `IOKit`, `Quartz`, `AppKit`, `UniformTypeIdentifiers`, `ServiceManagement`, `LocalAuthentication`).
    * `.executableTarget(name: "DiamondDisk", dependencies: ["CScannerCore"])` containing a minimal AppKit/SwiftUI entry point (`Sources/DiamondDisk/App/DiamondDiskApp.swift`) that calls `scanner_version()` on launch.
    * `.testTarget(name: "DiamondDiskTests", dependencies: ["DiamondDisk"])` asserting `scanner_version() > 0`.
* **Acceptance Criteria**:
  * `swift build` and `swift test` inside `mac-app/` link cleanly against `libscanner_core.a` with zero undefined symbols.
* **Checks**:
  * `swift build --package-path mac-app`
  * `swift test --package-path mac-app`

### Task 1.3: `justfile` Orchestration, Fast Dev + Universal Release & CLI `.app` Assembler

* **What to Do**:
  * Create `resources/Info.plist` (bundle ID `com.diamonddisk.app`, `LSMinimumSystemVersion = 13.0`, `NSHighResolutionCapable = true`, `LSApplicationCategoryType = public.app-category.utilities`, no network usage keys) and `resources/DiamondDisk.entitlements` (non-sandboxed hardened runtime, no `com.apple.security.network.client`).
  * Write `scripts/bundle.sh` to assemble `build/DiamondDisk.app/Contents/{MacOS,Resources,Library/LaunchDaemons,Library/HelperTools}`, copy compiled Swift executable(s), strip debug symbols in release (`strip -x`), copy `Info.plist`, and compile `resources/AppIcon.iconset` via `iconutil -c icns` if present.
  * Create root `justfile` with recipes: `doctor` (verifies toolchains & targets), `rust-debug` (fast host-arch build → `target/current/libscanner_core.a` + `cbindgen`), `rust-universal` (`arm64` + `x86_64` + `lipo` → `target/current/libscanner_core.a` + `cbindgen`), `build-debug`, `build-release` (`swift build -c release --arch arm64 --arch x86_64 -Xlinker -dead_strip`), `bundle`, `sign-dev` (signs with local Apple Development identity for testing `SMAppService`), `run`, `test`, and `check` (runs all tests + prints `ls -lh` and `size` of final Mach-O binaries).
* **Acceptance Criteria**:
  * `just build-debug` compiles incrementally using only host arch; `just bundle` creates a valid `build/DiamondDisk.app` that opens via `open build/DiamondDisk.app`.
  * `just check` prints exact binary sizes and exits 0.
* **Checks**:
  * `just doctor`
  * `just bundle`
  * `just check`

### Task 1.4: Synthetic Test Tree Generator & `scanner-bench` CLI

* **What to Do**:
  * Write `scripts/gen_test_tree.sh` that deterministically generates a test directory containing: configurable file counts (default 50k for fast CI, 500k for perf), 15-level nested folders, hard-linked files (`ln`), circular directory symlinks (`ln -s ..`), hidden dotfiles (`.hidden_dir/.secret`), `chflags hidden` files, 0-byte empty files, UTF-8/emoji/NFD filenames, a mock `.photoslibrary` bundle, and a `chmod 000` unreadable directory.
  * Add `scanner-core/src/bin/scanner-bench.rs` accepting `--path <dir> --threads <n> --exclude <path> --json`, printing elapsed milliseconds, files/sec, total allocated bytes, denied count, and peak RSS (`getrusage(RUSAGE_SELF).ru_maxrss`).
* **Acceptance Criteria**:
  * `scripts/gen_test_tree.sh /tmp/ds_test 10000` completes in < 5s and creates all edge-case fixtures.
  * `cargo run --release --bin scanner-bench -- --path /tmp/ds_test --json` runs cleanly and outputs valid JSON metrics.
* **Checks**:
  * `bash scripts/gen_test_tree.sh /tmp/ds_test 5000`
  * `cargo run --manifest-path scanner-core/Cargo.toml --bin scanner-bench -- --path /tmp/ds_test --json`

---

## Phase 2 — Rust Core: `getattrlistbulk` Traversal & Fallback Engine

**Phase Description**: Implement the high-throughput macOS `getattrlistbulk(2)` directory scanner with safe file-descriptor handling, automatic `fstatat` fallback for non-Apple filesystems, mid-scan I/O error handling, explicit permission-denied recording, and full traversal into macOS system library packages.

**Phase Acceptance Criteria**:

* Scanning an APFS directory uses `getattrlistbulk(2)` with zero per-file `stat()` calls.
* Symlink loops never hang or infinite-recurse; symlinks are recorded by metadata size without following.
* Unreadable (`EPERM`/`EACCES`) directories are recorded as explicit flagged nodes instead of silently dropped.
* `getattrlistbulk` and `fstatat` fallback paths produce 100% identical node counts, sizes, and flags on the synthetic test tree.

### Task 2.1: `getattrlistbulk(2)` Syscall Engine & Packed Record Parser

* **What to Do**:
  * Create `scanner-core/src/bulk.rs` defining the `libc::attrlist` configuration requesting:
    * `commonattr`: `ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_NAME | ATTR_CMN_ERROR | ATTR_CMN_OBJTYPE | ATTR_CMN_FILEID | ATTR_CMN_FLAGS`
    * `fileattr`: `ATTR_FILE_ALLOCSIZE | ATTR_FILE_LINKCOUNT`
  * Allocate a reusable 256KB 8-byte-aligned scratch buffer per worker (`Vec<u64>` of length 32,768) and loop `getattrlistbulk(dir_fd, &mut attrlist, buf_ptr, buf_len, 0)` until return value is `0`.
  * Parse each packed record strictly in macOS kernel attribute order:
    * Read `entry_length: u32`, then `returned_attrs: attribute_set_t`.
    * If `ATTR_CMN_ERROR` is set and non-zero for an entry, record/skip cleanly without aborting the batch.
    * For `ATTR_CMN_NAME`, read `attrreference_t { attr_dataoffset: i32, attr_length: u32 }` and slice the name bytes relative to the `attrreference_t` field's own address (`field_ptr + attr_dataoffset`), trimming the trailing NUL byte.
    * Only read `ATTR_FILE_ALLOCSIZE` / `ATTR_FILE_LINKCOUNT` when `returned_attrs.fileattr` has those bits set (directories and symlinks omit `fileattr`).
  * Guard all pointer/slice arithmetic with explicit bounds checks against `entry_length` and `buf_len`.
* **Acceptance Criteria**:
  * Unit tests parse real macOS APFS directories including files, directories, symlinks, and 255-byte UTF-8 names without panic or UB under `cargo test`.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml bulk::`
  * `cargo clippy --manifest-path scanner-core/Cargo.toml -- -D warnings`

### Task 2.2: Safe FD Lifecycle, `RLIMIT_NOFILE`, Eject Errors & Symlink Safety

* **What to Do**:
  * Open each popped `DirTask` path via `libc::open(path_cstr, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)` wrapped in an RAII `OwnedFd` guard closed immediately after reading that directory (never holding parent FDs open while recursing).
  * At engine initialization, raise `RLIMIT_NOFILE` soft limit up to `min(hard_limit, 10_240)` via `getrlimit`/`setrlimit`.
  * Classify errors cleanly:
    * `ENOENT` / `ESTALE` / `ENOTDIR`: ephemeral entry vanished or changed type mid-scan → ignore silently.
    * `EPERM` / `EACCES`: mark directory node `FLAG_PERM_DENIED` and increment `permission_denied_count`.
    * `EIO` / `ENXIO` / `ENODEV`: hardware/drive disconnect → store atomic `error_code` and trip `cancel_flag` to abort cleanly with `state = Error (4)`.
* **Acceptance Criteria**:
  * Scanning a tree with circular symlinks (`ln -s .. loop`) terminates immediately and records `loop` as a symlink node.
  * Scanning a `chmod 000` directory records the directory with `FLAG_PERM_DENIED` and `permission_denied_count == 1`.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml fd_safety`

### Task 2.3: Automatic `fdopendir` / `fstatat` Fallback Scanner

* **What to Do**:
  * Create `scanner-core/src/fallback.rs` invoked automatically whenever `getattrlistbulk` returns `-1` with `ENOTSUP`, `EINVAL`, or `EOPNOTSUPP` (SMB, AFP, exFAT, NTFS, FUSE).
  * Read entries via `fdopendir` + `readdir`, skip `.` and `..`, and fetch metadata via `fstatat(dir_fd, entry_name, &mut st, AT_SYMLINK_NOFOLLOW)` computing allocated bytes as `st.st_blocks as u64 * 512`.
  * Extract identical `FileNode` flags (`FLAG_DIR`, `FLAG_SYMLINK`, `FLAG_HIDDEN`, `FLAG_SIP`, `FLAG_PACKAGE`).
* **Acceptance Criteria**:
  * A forced-fallback integration test comparing `bulk::scan_dir` vs `fallback::scan_dir` on `/tmp/ds_test` asserts identical file counts, directory counts, total allocated bytes, and flag bitmasks.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml parity::`

### Task 2.4: Package/System Library Traversal & Flag Extraction

* **What to Do**:
  * Define canonical bitflags in `scanner-core/src/node.rs`: `FLAG_DIR (1<<0)`, `FLAG_HIDDEN (1<<1)`, `FLAG_SYMLINK (1<<2)`, `FLAG_PERM_DENIED (1<<3)`, `FLAG_PURGEABLE (1<<4)`, `FLAG_SIP (1<<5)`, `FLAG_DELETED (1<<6)`, `FLAG_VIRTUAL (1<<7)`, `FLAG_PACKAGE (1<<8)`.
  * Tag macOS bundle extensions (`.photoslibrary`, `.imovielibrary`, `.fcpbundle`, `.app`, `.bundle`, `.framework`, `.pkg`) with `FLAG_PACKAGE | FLAG_DIR` **and** traverse them completely internally (never treating packages as opaque leaves).
  * Mark any entry with `UF_HIDDEN` or filename starting with `.` as `FLAG_HIDDEN`.
* **Acceptance Criteria**:
  * Scanning a mock `.photoslibrary` with nested `originals/` files records the package with `FLAG_PACKAGE | FLAG_DIR` and sums all internal files accurately.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml packages::`

---

## Phase 3 — Rust Core: Lock-Free Arena, Work-Stealing Pool & Live Progress

**Phase Description**: Build the zero-allocation memory arena (`24-byte FileNode` + contiguous UTF-8 name buffer + compact directory item-count side-table), lock-free cross-arena parent encoding, adaptive media-aware work-stealing thread pool, zero-overhead approximate progress tracking, lock-free post-scan merge + CSR child indexing, and parallel size sorting.

**Phase Acceptance Criteria**:

* Scanning 500k synthetic files performs zero per-file `String`/`PathBuf` heap allocations in the hot loop.
* Peak RSS stays at **\~50–55 MB per 1M files** (\~150–170 MB for 3M files).
* Work stealing across multiple threads preserves 100% accurate parent-child tree topology via packed `(arena_id << 28) | local_idx` parent references.
* Live progress updates at 60Hz with < 1% measurable throughput impact, and cancellation halts all workers within < 20ms.

### Task 3.1: 24-Byte `FileNode`, Packed Cross-Arena Refs & Thread-Local Arenas

* **What to Do**:
  * In `scanner-core/src/node.rs`, implement `#[repr(C)] pub struct FileNode` with a compile-time `const _: () = assert!(std::mem::size_of::<FileNode>() == 24);`.
  * Implement packed cross-arena parent helpers: `pack_ref(arena_id: u8, local_idx: u32) -> u32` (`((arena_id as u32) << 28) | local_idx`) and `unpack_ref(packed: u32) -> (u8, u32)`, asserting `arena_id < 16` and `local_idx < (1 << 28)`.
  * Implement `ThreadArena` holding `arena_id: u8`, `nodes: Vec<FileNode>` (pre-allocated in 16,384-node chunks), `names: Vec<u8>` (pre-allocated in 512KB chunks), and a local `(dev, ino, local_node_idx)` candidate list only for files with `link_count > 1`.
  * Push filename bytes directly from the `getattrlistbulk` scratch buffer into `arena.names`, recording `(name_offset, name_len)`.
* **Acceptance Criteria**:
  * Compile-time assertion verifies `size_of::<FileNode>() == 24`.
  * Unit tests verify inserting 100k nodes + UTF-8 names into `ThreadArena` and packing/unpacking cross-arena parent refs accurately.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml node::`

### Task 3.2: Media-Aware Work-Stealing Pool, Exclusions & Cancellation

* **What to Do**:
  * Create `scanner-core/src/pool.rs` using `crossbeam_deque::{Injector, Worker::new_lifo, Stealer}` with `DirTask { parent_ref: u32, path: Vec<u8> }`.
  * Support explicit `thread_count` (`0` = auto `min(available_parallelism, 10)`, always clamped to `1..=16`) and canonicalized `exclude_paths: FxHashSet<Vec<u8>>` checked before enqueuing child directories.
  * Workers pop directories from local LIFO queue, fall back to global `Injector`, then steal from peers; track active workers via `AtomicUsize` + `Condvar`/parker so idle threads sleep cleanly and exit when active count hits 0 and all queues are empty.
  * Check `cancel_flag.load(Ordering::Relaxed)` before each directory pop so `scanner_cancel` exits all workers within < 20ms.
* **Acceptance Criteria**:
  * Stress test with 100k nested directories completes with zero deadlocks and identical tree topology across 1, 4, and 12 threads; excluded paths are skipped completely.
  * Calling `cancel()` mid-scan aborts within 20ms and leaks zero threads or memory.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml pool::`

### Task 3.3: Zero-Overhead Live Progress Tracking

* **What to Do**:
  * Before spawning workers, check whether each target path is a volume mount point (via `statfs` `f_mntonname`). Only sum `total_volume_used_bytes = (f_blocks - f_bfree) * f_frsize` via `statvfs` for volume root scans; leave as `0` for sub-folder scans.
  * Inside each worker's directory loop, accumulate `local_files: u64`, `local_bytes: u64`, `local_denied: u32` in registers and flush once per directory via `fetch_add(..., Ordering::Relaxed)` into shared `ProgressCounters`.
  * Expose atomic state transitions: `Running (0) -> Merging (1) -> Done (2) | Cancelled (3) | Error (4)`.
* **Acceptance Criteria**:
  * Polling `ProgressCounters` at 60Hz during a 500k-file scan shows monotonically increasing counts and < 1% runtime difference vs. polling disabled.
  * Sub-folder scans report `total_volume_used_bytes == 0`.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml progress::`

### Task 3.4: Lock-Free Arena Merge, CSR Child Index, `DirItemCounts` & Parallel Sort

* **What to Do**:
  * Create `scanner-core/src/tree.rs` implementing `ScanTree::merge(arenas: Vec<ThreadArena>)`:
    * Reserve index `0` for a synthetic virtual root (`FLAG_DIR | FLAG_VIRTUAL`) whose children are the scanned drive/folder roots.
    * Compute `arena_base_offsets[arena_id]` and concatenate `names` and `nodes`, remapping every `node.parent` from packed `(arena_id << 28) | local_idx` to its final global `node_id` and offsetting `name_offset += base_name_offset`.
    * Build a compact CSR adjacency index (`child_offsets: Vec<u32>`, `children: Vec<u32>`) and `dir_item_counts: FxHashMap<u32, u32>` populated during roll-up.
    * After bottom-up size roll-up, sort each directory's `children` slice descending by `size_bytes` in parallel across the thread pool.
  * Implement on-demand `reconstruct_path(node_id, out_buf)` walking `parent` pointers to the root (zero stored full paths in RAM).
* **Acceptance Criteria**:
  * `get_children(parent, 0, 50, true)` returns children strictly sorted descending by `size_bytes`.
  * `reconstruct_path` accurately rebuilds paths for deeply nested nodes and multi-root scans, even when directories were stolen across worker threads.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml tree::`
  * `cargo run --release --manifest-path scanner-core/Cargo.toml --bin scanner-bench -- --path /tmp/ds_test --json`

---

## Phase 4 — Rust Core: APFS Firmlinks, Deduplication, Hidden Space & Search

**Phase Description**: Make disk-usage accounting macOS-accurate by solving the APFS boot volume group / firmlink traversal trap, deduplicating hard links, computing Hidden Space safely on volume root scans, supporting `node_id`-stable live mutations + $O(1)$ filtered pagination, and implementing sub-millisecond case-insensitive search.

**Phase Acceptance Criteria**:

* Scanning `/` traverses `/Users`, `/Applications`, and `/Library` via firmlinks **without** stopping at the `st_dev` boundary, and **never** double-counts `/System/Volumes/Data` or recurses into `/dev`.
* Hard-linked files are counted exactly once per scan.
* `scanned_bytes + hidden_space_bytes == volume_used_bytes` holds for volume root scans (clamping safely to 0 on APFS clones); sub-folder scans do not fabricate Hidden Space.
* Case-insensitive in-memory search over 1M+ nodes returns top results in < 15ms.

### Task 4.1: APFS Boot Volume Group, Firmlinks & Mount Boundaries

* **What to Do**:
  * Create `scanner-core/src/mounts.rs` calling `libc::getfsstat` at scan start to map active mount points and their `st_dev` device IDs.
  * Parse `/usr/share/firmlinks` (and `/etc/synthetic.conf` if present) to build the boot volume group rule:
    * When a scan root is `/`, identify both `root_dev` (`stat("/").st_dev`) and `data_dev` (`stat("/System/Volumes/Data").st_dev`).
    * **Allow** crossing from `root_dev` into `data_dev` on firmlinked directories (`/Users`, `/Applications`, `/Library`, `/private/var`, etc.).
    * **Skip** `/System/Volumes/Data` itself, `/System/Volumes/{Preboot,VM,Recovery,Update,xarts,Hardware}`, synthetic kernel mounts (`devfs`, `autofs`, `volfs`), and any other foreign `st_dev` mount (e.g., `/Volumes/ExternalSSD`) unless that mount was explicitly selected by the user.
* **Acceptance Criteria**:
  * Integration test on macOS verifies scanning `/` includes `/Users` and `/Applications`, skips `/dev` and `/System/Volumes/Data`, and never double-counts files.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml mounts::`

### Task 4.2: Hard-Link Deduplication & Dataless/Sparse File Accuracy

* **What to Do**:
  * During the merge phase, iterate only over collected `link_count > 1` candidates and deduplicate `(st_dev, file_id)` using `rustc_hash::FxHashSet<(u64, u64)>` so subsequent hard links record `size_bytes = 0` (keeping the node visible while preventing double-counting).
  * Verify `ATTR_FILE_ALLOCSIZE` reports `0` for iCloud dataless (`SF_DATALESS`) and sparse file holes, matching Finder's "Size on disk".
* **Acceptance Criteria**:
  * A test directory with a 10MB file hard-linked 5 times reports total directory size of \~10MB (not 50MB) while still listing all 5 filenames.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml dedup::`

### Task 4.3: Bottom-Up Roll-Up, Hidden Space Virtual Nodes & Denied Index

* **What to Do**:
  * Perform a single $O(N)$ bottom-up pass rolling up `size_bytes` and `dir_item_counts` into every ancestor directory.
  * **Only for volume root scans** (`volume_used_bytes > 0`): compute `hidden_bytes = volume_used_bytes.saturating_sub(root.size_bytes)`. If `hidden_bytes > 0`, insert a synthetic `FLAG_VIRTUAL` child node named `"Hidden Space"` with `size_bytes = hidden_bytes` and re-sort root children.
  * Collect all `node_id`s with `FLAG_PERM_DENIED` into `denied_nodes: Vec<u32>` sorted by path depth for instant UI retrieval.
* **Acceptance Criteria**:
  * On a volume scan, `root.size_bytes` (excluding virtual node) + `hidden_node.size_bytes == volume_used_bytes` (or `hidden_bytes == 0` if APFS clones exceed `volume_used_bytes`).
  * On a sub-folder scan, no `"Hidden Space"` virtual node is created.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml rollup::`


* **What to Do**:
  * Wrap post-merge `ScanTree` in `std::sync::RwLock<ScanTree>`.
  * Implement `mark_deleted(node_id)`: flag `node_id` and its subtree `FLAG_DELETED`, subtract `node.size_bytes` and `item_count` from every ancestor up to root in $O(\text{depth})$, re-sort affected ancestors' child slices (preserving all `node_id`s), and invalidate the filtered-children cache.
  * Implement `rescan_node(node_id)`: run a targeted scan on `reconstruct_path(node_id)` (if `ENOENT`, call `mark_deleted` instead); flag old children `FLAG_DELETED`, append new nodes/names to the heap overlay/tail (preserving `node_id` stability and working seamlessly on both `Owned` and `MmapCow` trees!), update `rescan_children_override`, and propagate the size/item delta upward.
  * Add a single-entry `VisibleChildrenCache { parent_id, include_hidden, node_ids: Vec<u32> }` for directories with > 1,024 children so filtered `offset` pagination stays strictly $O(1)$.
  * Create `scanner-core/src/search.rs` performing fast **case-insensitive** substring matching (lowercasing each candidate name into a `[u8; 256]` stack buffer for zero heap allocations, with UTF-8 fallback for non-ASCII), filtering out `FLAG_DELETED`, respecting `min_size`, `required_flags`, and `include_hidden`, and returning top `max_results` sorted descending by `size_bytes`.
* **Acceptance Criteria**:
  * Deleting or rescanning a folder updates ancestor totals immediately without shifting any existing `node_id`.
  * Case-insensitive search (`"PhotosLibrary"` matching `"My.photoslibrary"`) across 500k nodes completes in < 10ms.
* **Checks**:
  * `cargo test --manifest-path scanner-core/Cargo.toml search::`
  * `cargo test --manifest-path scanner-core/Cargo.toml mutations::`

---

## Phase 5 — Zero-Copy C FFI, `MAP_PRIVATE` Snapshots & Swift Wrapper

**Phase Description**: Expose the complete Rust engine through a null-safe, panic-free C FFI (including zero-copy `MAP_PRIVATE` COW `mmap` snapshot serialization/loading for the Admin Helper) and wrap it in an idiomatic Swift `ScannerEngine` with reusable scratch buffers and a mock protocol for UI testing.

**Phase Acceptance Criteria**:

* Zero Rust panics can unwind across `extern "C"`.
* Swift viewport queries (`getChildren`, `getNodeName`, `getFullPath`) allocate zero intermediate buffers per call and execute in < 0.05ms.
* Writing a 500k-node `ScanTree` to a shared-memory FD, opening it via `scanner_open_mmap_fd`, and executing `mark_deleted` + `rescan_node` completes in < 5ms with zero SIGSEGV and 100% data fidelity.

### Task 5.1: Complete C FFI Surface & Zero-Copy `MAP_PRIVATE` Snapshot Format

* **What to Do**:
  * Implement all functions declared in Section 4 in `scanner-core/src/ffi.rs` with explicit UTF-8 length-return semantics for `scanner_get_node_name` and `scanner_get_full_path`.
  * Abstract `ScanTree` storage over `ArenaStorage::Owned` and `ArenaStorage::MmapCow` (mapped with `PROT_READ | PROT_WRITE, MAP_PRIVATE` and `munmap` on `Drop`), paired with the rescan overlay so `mark_deleted` and `rescan_node` work identically on both owned and mmap-backed scans.
  * Implement `scanner_write_snapshot_fd(handle, fd)` and `scanner_open_mmap_fd(fd)` using a 64-byte aligned binary header (`magic`, `version`, section offsets/lengths for `nodes`, `names`, `child_offsets`, `children`, `dir_item_counts`, `denied_nodes`).
  * Validate all raw pointers for null before dereferencing; regenerate `mac-app/Sources/CScannerCore/scanner_core.h`.
* **Acceptance Criteria**:
  * Passing `NULL` pointers or out-of-range `node_id`s never crashes.
  * Round-trip test writing a 100k-node scan to an unlinked temp FD, opening via `scanner_open_mmap_fd`, calling `mark_deleted` and `rescan_node`, and querying children/search succeeds with zero crashes.
* **Checks**:
  * `just rust-debug`
  * `cargo test --manifest-path scanner-core/Cargo.toml ffi::`

### Task 5.2: Swift `ScannerEngine` & Reusable Scratch Buffers

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Engine/ScannerEngine.swift` defining `ScannerEngineProtocol` and `RustScannerEngine` wrapping `OpaquePointer` (`ScanHandle`), supporting initialization from either `ScanConfig` or a shared-memory `FileHandle` (`scanner_open_mmap_fd`).
  * Manage lifecycle strictly in `deinit` (`scanner_cancel` + `scanner_free`).
  * Pre-allocate reusable `UnsafeMutableBufferPointer<FileNode>` (256 slots), `UnsafeMutableBufferPointer<UInt32>` (256 slots), and `UnsafeMutableBufferPointer<UInt8>` (4096 bytes) for viewport reads and UTF-8 decoding (growing dynamically only if a returned length exceeds 4096).
  * Publish a `@MainActor ObservableObject` `ScanSession` that polls `scanner_poll_progress` on a 30–60Hz `Timer` while `state == .running || state == .merging` and stops immediately upon `.done` / `.cancelled` / `.error`.
* **Acceptance Criteria**:
  * `RustScannerEngine` cleanly starts, polls progress, queries filtered/sorted children, searches, marks deleted, rescans, and frees memory on `deinit`.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 5.3: Mock Engine & FFI Integration Test Suite

* **What to Do**:
  * Create `MockScannerEngine` conforming to `ScannerEngineProtocol` with a deterministic 10,000-node synthetic tree (including Hidden Space, 0-byte files, `.photoslibrary`, and Permission Denied nodes) for rapid UI/layout testing.
  * Add `mac-app/Tests/DiamondDiskTests/FFIIntegrationTests.swift` testing:
    * Real scan of `/tmp/ds_test` via `RustScannerEngine` (with and without exclusions).
    * UTF-8, emoji, and NFD filename round-tripping.
    * 20 rapid back-to-back `start -> sleep(5ms) -> cancel -> deinit` cycles with zero crashes or leaks.
* **Acceptance Criteria**:
  * All FFI integration tests pass cleanly under `swift test`.
* **Checks**:
  * `swift test --package-path mac-app --filter FFIIntegrationTests`

---

## Phase 6 — Disk Discovery, Live Volume Monitoring & Home Screen UI

**Phase Description**: Build real-time macOS volume discovery (`DiskArbitration` + `IOKit`), physical media classification, volume-ejection broadcasting, the native Home Screen with multi-drive selection and drag-and-drop folder picking, and the first-launch Full Disk Access (FDA) onboarding wizard.

**Phase Acceptance Criteria**:

* Plugging in or ejecting a USB drive updates the Home Screen within 1 second and notifies any open analysis window for that volume.
* Internal macOS helper volumes (`Preboot`, `VM`, `Update`, `xarts`) are filtered out; Internal, External/Removable, and Network groups display accurate Used/Purgeable/Free bars and Read-Only/Time Machine badges.
* Users can select 1+ drives OR drop/pick 1+ custom folders (including hidden folders and `.photoslibrary`).
* FDA status is detected reliably and deep-links directly to macOS System Settings.

### Task 6.1: Live `VolumeMonitor` (`DiskArbitration` + `IOKit`) & Eject Events

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Engine/VolumeMonitor.swift` (`@MainActor ObservableObject`) using `DASessionCreate` + `DARegisterDiskAppearedCallback` / `DARegisterDiskDisappearedCallback` / `DARegisterDiskDescriptionChangedCallback` on a background dispatch queue.
  * Query `URL.resourceValues(forKeys:)` for capacity, `volumeAvailableCapacityKey`, and `volumeAvailableCapacityForImportantUsageKey` (deriving `purgeable = max(0, importantAvailable - available)`), filesystem name (`statfs`), read-only status (including Time Machine backup volumes), and native `NSWorkspace.shared.icon(forFile:)`.
  * Use `IOKit` (`kIOPropertyMediumTypeKey`, protocol characteristics) to classify media (`nvmeSSD`, `sataSSD`, `hdd`, `flash`, `optical`, `network`, `diskImage`) and compute recommended thread count (10 for SSD, 2 for HDD/USB/Network).
  * Filter out internal APFS system helper roles (`Preboot`, `VM`, `Recovery`, `Update`, `xarts`, `Hardware`) and publish a `volumeDidDisappear` Combine subject so open scan windows react immediately to unmounts.
* **Acceptance Criteria**:
  * Unit/smoke tests verify the startup volume is detected with valid capacity, purgeable estimate, filesystem (`apfs`), and media classification, and helper mounts are excluded.
* **Checks**:
  * `swift test --package-path mac-app --filter VolumeMonitorTests`

### Task 6.2: `PermissionManager` & First-Launch Onboarding / FDA Wizard

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Engine/PermissionManager.swift` checking Full Disk Access accurately by probing a TCC-protected path (e.g., `/Library/Application Support/com.apple.TCC/TCC.db` or `~/Library/Safari/CloudTabs.db`) via `open(..., O_RDONLY)` without triggering a dialog, distinguishing `EPERM`/`EACCES` (no FDA) from success or `ENOENT`.
  * Build `mac-app/Sources/DiamondDisk/Views/OnboardingFDAView.swift` matching Screen 2 wireframe:
    * Displays the **DiamondDisk** mark and 100% Local & Privacy banner (*"Metadata only. Zero internet access."*).
    * Live FDA status badge polling every 1 second while visible.
    * Primary button opening `x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles`.
    * Secondary **"Continue with Limited Access"** button persisting `hasCompletedOnboarding = true` in `UserDefaults`.
* **Acceptance Criteria**:
  * Launching for the first time presents the FDA wizard; toggling FDA in System Settings flips the live badge to green within 2 seconds.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 6.3: Home Screen UI, Multi-Drive Selection & Folder Dropzone

* **What to Do**:
  * Build `mac-app/Sources/DiamondDisk/Views/HomeView.swift` matching Screen 1 wireframe:
    * Grouped list of volumes (`Internal Disks`, `External & Removable`, `Network Volumes`) with checkbox multi-selection, native volume icon, filesystem & Read-Only/Time Machine badges, and segmented capacity bar (Used / Purgeable / Free).
    * Interactive dropzone + **"Choose Folder(s)..."** button opening `NSOpenPanel` (`canChooseDirectories = true`, `canChooseFiles = false`, `allowsMultipleSelection = true`, `showsHiddenFiles = true`, `treatsFilePackagesAsDirectories = true`).
    * Action bar with **"Scan Selected"** primary button, **"Scan as Administrator"** option, and live FDA status pill.
    * Support multiple independent scan windows via `WindowGroup` (`Cmd+N`).
* **Acceptance Criteria**:
  * Selecting two drives or dropping a `.photoslibrary` onto the Home Screen initiates a scan with the exact target paths, user exclusions, and media-appropriate thread count.
  * Cold launch to Home Screen takes < 300ms and uses < 15 MB RSS.
* **Checks**:
  * `just bundle`

---

## Phase 7 — Active Scanning Overlay & Permission UX

**Phase Description**: Build the 60Hz live scanning progress overlay, instant cancellation, mid-scan error handling, sleep prevention, Dock progress indicator, and clear non-silent permission-denied feedback.

**Phase Acceptance Criteria**:

* Scanning displays smooth live telemetry (Files Scanned, Data Scanned, Elapsed Time, Speed, Denied Folders) at 60Hz without frame drops.
* Pressing `Esc` or `Cmd+.` cancels immediately and returns cleanly to the Home Screen; mid-scan drive disconnects display a clear recovery message.
* Protected folders never fail silently—users see an actionable Permission Denied banner and path list immediately after scanning.

### Task 7.1: 60Hz `ScanningOverlayView`, Cancellation, Error State & Sleep Guard

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/ScanningOverlayView.swift` matching Screen 3 wireframe:
    * Determinate animated progress ring/bar when `totalVolumeUsedBytes > 0` (clamped smoothly to `0.0...0.98` during `Running`, `0.99` during `Merging`), and indeterminate spinner for custom folder or network scans.
    * Monospaced live counters: Files Scanned, Bytes Scanned (`ByteCountFormatter`), Elapsed Time, Files/sec, and Protected/Denied count.
    * Handle `state == .error` (e.g., `EIO`/`ENXIO` from an unplugged USB drive) with a clean error card and "Back to Drives" action.
    * **"Cancel Scan"** button bound to `Esc` and `Cmd+.` calling `engine.cancel()`.
  * Hold `ProcessInfo.processInfo.beginActivity(options: .userInitiated, reason: "Disk scan in progress")` during active scans and release on completion/cancel/error.
  * Update `NSApp.dockTile` with the slim cyan→blue bottom progress bar (and amber lock pip for Admin scans) during scans; post a local `UNUserNotificationCenter` completion alert only if the scan ran > 15s and the app is unfocused.
* **Acceptance Criteria**:
  * Cancelling mid-scan frees the Rust arena and restores idle RAM within 200ms.
  * Empty folders and 100%-full volumes render cleanly with zero divide-by-zero NaNs.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 7.2: Permission Denied Banner, Path Inspector & TCC Library Guardrails

* **What to Do**:
  * Create a reusable conditional top banner in `AnalysisSplitView` shown whenever `deniedCount > 0`: *"X protected folders could not be scanned — \[View Paths\] \[Grant Full Disk Access\] \[Rescan as Admin\]"*.
  * Build a lightweight popover/sheet matching Screen 10 wireframe querying `scanner_get_denied_nodes(offset, limit)` and `scanner_get_full_path` to list every unreadable folder with copy-path and reveal-in-Finder actions.
  * Add a pre-scan guardrail: if the user explicitly picks `.photoslibrary`, `~/Library/Mail`, or `~/Library/Messages` while `PermissionManager.hasFullDiskAccess == false`, show an inline alert offering to open System Settings first instead of returning an empty 0-byte scan.
* **Acceptance Criteria**:
  * Scanning `/tmp/ds_test` (which has a `chmod 000` dir) displays the Permission Banner with count `1` and lists the exact unreadable path in the popover.
* **Checks**:
  * `swift test --package-path mac-app --filter PermissionUXTests`

---

## Phase 8 — 120Hz Sunburst Visualization & Virtualized List View

**Phase Description**: Implement the signature interactive radial Sunburst map (120Hz hardware-accelerated) paired with a high-FPS virtualized `NSTableView` list, bidirectional hover/selection sync, breadcrumb navigation, ejected-volume awareness, and full keyboard control.

**Phase Acceptance Criteria**:

* Sunburst renders 4–5 depth rings at **< 8.3ms per frame (120Hz)** on Retina displays even when the underlying scan holds 3M+ files.
* Empty or 0-byte-only directories render cleanly with zero `NaN` geometry; clicking `"Smaller items (N)"` scrolls the List directly to the aggregated tail.
* Clicking any directory slice smoothly zooms into it; clicking the center disk zooms up one level.
* Hovering a slice highlights the corresponding List row and vice versa; Breadcrumb bar, Hidden toggle, and `Cmd+[` / `Cmd+]` history stay 100% in sync.


* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/SunburstLayout.swift` computing up to 5 concentric rings starting from `currentRootNodeId` using only viewport queries (`scanner_get_children(..., includeHidden:)`).
  * Guard `parent.sizeBytes == 0` cleanly (emit an empty layout flag rather than dividing by zero so 0-byte folders render an empty-state ring while the List still displays all 0-byte items).
  * Aggregate trailing tiny siblings whose angular sweep is `< 1.2°` into a single synthetic `"Smaller items (N)"` arc storing `firstAggregatedRowIndex` so clicking it scrolls `FileListTableView` straight to those items.
  * Store computed `SunburstArc(nodeId, depth, startAngle, endAngle, innerRadius, outerRadius, colorIndex, isAggregate, firstAggregatedRowIndex)` in a flat array grouped by ring depth for $O(\log K)$ polar coordinate hit-testing (`atan2(dy, dx)`, `hypot(dx, dy)`).
* **Acceptance Criteria**:
  * Layout computation for a directory with 100k children takes < 2ms; 0-byte directories produce 0 arcs and zero `NaN`s.
  * Hit-testing returns the exact hovered `nodeId`, aggregate arc, or center-back action across all 5 rings.
* **Checks**:
  * `swift test --package-path mac-app --filter SunburstLayoutTests`

### Task 8.2: 120Hz Hardware-Accelerated `SunburstCanvasView`

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/SunburstCanvasView.swift` using SwiftUI `Canvas` with `.drawingGroup()` (Metal-backed) or a custom `NSView` backed by `CALayer`/`CAMetalLayer`.
  * Render concentric arcs with harmonious depth-stepped color palettes (Vibrant, Pastel, High-Contrast, Colorblind-Safe), subtle 1px separators, center summary circle (current folder name + total size + Back icon on hover), empty-state ring for 0-byte folders, and radial/curved labels on arcs > 18°.
  * Implement smooth 220ms ease-out zoom animations on drill-down / zoom-out (respecting `NSWorkspace.shared.accessibilityDisplayShouldReduceMotion`).
  * Render a floating tooltip on hover showing exact name, formatted size, percentage of parent, and item count.
* **Acceptance Criteria**:
  * Rapidly hovering and zooming across deep trees maintains fluid 60–120fps with zero main-thread stalls.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 8.3: Virtualized `NSTableView` List Pane & Async Icon Cache

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/FileListTableView.swift` wrapping `NSTableView` (`NSViewRepresentable`) so folders with 500,000+ direct children scroll at 120Hz with near-zero memory.
  * Fetch rows on demand via 128-row page caching over `scanner_get_children(currentRoot, pageOffset, 128, includeHidden)` (invalidated on root/hidden/delete/rescan changes).
  * Display per row: async-loaded native file icon (cached in an `NSCache<NSString, NSImage>` keyed by file extension/UTI to avoid per-file disk I/O), filename, crisp badges (Hidden, Package, Symlink, SIP, Denied), proportional size bar, and formatted byte size.
  * Support double-click / `Right Arrow` / `Enter` to drill into folders, `Left Arrow` / `Backspace` to go up, and programmatic `scrollToRow` when clicking a `"Smaller items"` Sunburst arc.
* **Acceptance Criteria**:
  * Opening a directory containing 100k files renders immediately (< 16ms) and scrolls smoothly with flat memory usage.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 8.4: `AnalysisSplitView`, Breadcrumb Bar, History & Eject Banner

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/AnalysisSplitView.swift` matching Screen 4 wireframe, coordinating `SunburstCanvasView` and `FileListTableView` via shared `AnalysisViewModel` (`currentRootId`, `hoveredNodeId`, `selectedNodeId`, `backStack`, `forwardStack`, `showHiddenFiles`, `viewMode`, `isVolumeEjected`).
  * Add top navigation toolbar: Back/Forward buttons (`Cmd+[` / `Cmd+]`, plus 2-finger trackpad swipe), clickable Breadcrumb Path Bar, View Mode segmented control (Split / Sunburst / List), Toggle Hidden Files (`Cmd+Shift+.`), Rescan Current Folder (`Cmd+R`), and Search trigger (`Cmd+F`).
  * Subscribe to `VolumeMonitor.volumeDidDisappear`: if the scanned volume is ejected while viewing results, show a non-destructive *"Volume Ejected — Read-Only Snapshot"* banner and disable Deletion, Rescan, and QuickLook safely.
* **Acceptance Criteria**:
  * Hovering in the List highlights the exact slice in the Sunburst and vice versa.
  * Navigating Back/Forward and toggling Hidden Files updates both panes instantaneously via the Rust FFI `include_hidden` flag.
* **Checks**:
  * `just bundle`

---

## Phase 9 — QuickLook, File Inspector, Instant Search & Context Menus

**Phase Description**: Add native macOS `QLPreviewPanel` previewing, a non-blocking on-demand `lstat` File Inspector popover, sub-millisecond in-memory search across the entire scan, rich right-click context menus, and offline CSV/JSON export.

**Phase Acceptance Criteria**:

* Pressing `Space` opens native QuickLook for the selected item, and `Up`/`Down` arrow keys update the preview live.
* `Cmd+F` searches across millions of scanned nodes in < 15ms and clicking a result jumps directly to that node in both Sunburst and List.
* All right-click context actions (Reveal in Finder, Copy Path, Inspect, Add to Collector, Rescan) work identically on Sunburst slices and List rows.

### Task 9.1: Native QuickLook (`QLPreviewPanel`) & File Inspector (`Cmd+I`)

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/QuickLookController.swift` conforming to `QLPreviewPanelDataSource` and `QLPreviewPanelDelegate`, wired into the window's responder chain so `Space` toggles `QLPreviewPanel.shared()`.
  * Update `panel.reloadData()` automatically whenever `selectedNodeId` changes via keyboard arrows; ignore virtual nodes (`Hidden Space`, `Smaller items`) and ejected volumes.
  * Create `mac-app/Sources/DiamondDisk/Views/FileInspectorPopover.swift` (`Cmd+I`, Screen 7 wireframe) combining `scanner_get_node_summary` (`allocated_bytes`, `item_count`, `flags`) with an async background `lstat` lookup to display full path, allocated vs. logical size, item count, inode/hard-link count, creation/modification dates, POSIX permissions (`rwxr-xr-x`), owner/group, and SIP/immutable flags.
* **Acceptance Criteria**:
  * Pressing `Space` on a PDF, image, or video previews it instantly; pressing `Down` updates QuickLook to the next file without closing the panel.
  * Pressing `Cmd+I` opens the popover with accurate on-demand `lstat` metadata and zero main-thread hitch.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 9.2: Instant In-Memory Search Overlay (`Cmd+F`)

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/SearchOverlayView.swift` (Screen 8 wireframe) presented via `Cmd+F` (dismissed via `Esc`).
  * Debounce text input by 50ms and invoke `scanner_search` on a background queue with filter chips: Minimum Size (`All`, `> 100MB`, `> 1GB`), Kind/Flags (`Hidden`, `Packages`, `Permission Denied`).
  * Display top 200 matches (largest first) with truncated parent path and size; clicking or pressing `Enter` navigates `AnalysisViewModel` to that item's parent directory and selects/highlights the item.
* **Acceptance Criteria**:
  * Typing `"dmg"` or filtering `> 1GB` displays matching files in < 20ms and jumping to a result focuses both Sunburst and List.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 9.3: Context Menus, Standard macOS Menus & Local CSV/JSON Export

* **What to Do**:
  * Attach a shared right-click context menu (Screen 10 wireframe) to both `SunburstCanvasView` and `FileListTableView`: QuickLook (`Space`), Reveal in Finder (`Cmd+Shift+R`), Open, Copy Path (`Cmd+Opt+C`), Add to Collector (`Cmd+Backspace`), Inspect (`Cmd+I`), Rescan Folder, and Delete Immediately (disabled with tooltip on hard-blocked SIP/system paths).
  * Wire up standard macOS menu bar items in `DiamondDiskApp.swift` (App, File → New Window / Scan Folder / Export Summary CSV or JSON, Edit, View, Go, Window, Help).
  * Implement streaming CSV/JSON export writing directly from the Rust arena to a user-selected `NSSavePanel` URL (100% offline).
* **Acceptance Criteria**:
  * Exporting a scanned directory to CSV or JSON produces a valid file containing path, allocated bytes, type, and flags without spiking RAM.
* **Checks**:
  * `swift test --package-path mac-app --filter ExportTests`

---

## Phase 10 — Deletion Collector, Safety Stoppers & Live Tree Updates

**Phase Description**: Implement the safe Deletion Collector staging drawer, strict hard/soft macOS safety stoppers (with symlink-safe canonicalization), background Trash/Permanent deletion, and instant `node_id`-stable tree updates with smooth shrinking animations.

**Phase Acceptance Criteria**:

* Single-clicking or dragging never deletes anything immediately; items are staged in the Collector first.
* Hard safety stoppers block deletion of SIP-protected paths, OS roots, `/System`, `/usr`, `/bin`, `/sbin`, `/Library/Apple`, `/private/var/vm`, `/dev`, read-only/ejected volumes, and the app bundle itself—while still allowing users to delete harmless symlinks in their own folders.
* Deleting staged items updates the Rust tree and animates the Sunburst and List immediately without rescanning.

### Task 10.1: `DeletionManager` & Symlink-Safe Hard/Soft Safety Stoppers

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Engine/DeletionManager.swift` with `evaluateSafety(nodeId, fullPath, flags, isVolumeReadOnly, isVolumeEjected) -> SafetyVerdict` (`.safe`, `.softWarning(reason)`, `.hardBlocked(reason)`).
  * Canonicalize safely: if `FLAG_SYMLINK` is set, resolve symlinks on the **parent directory only** (`url.deletingLastPathComponent().resolvingSymlinksInPath().appendingPathComponent(url.lastPathComponent).standardizedFileURL`) so deleting `~/Desktop/my_link -> /usr` is allowed (only the symlink is removed), whereas directory-traversal tricks (`/tmp/../System`) are resolved and blocked! For non-symlinks, resolve full path.
  * Enforce rules:
    * **Hard Block:** `FLAG_SIP`, `FLAG_VIRTUAL`, read-only/Time Machine or ejected volume, exact or ancestor match against `/`, `/System`, `/usr`, `/bin`, `/sbin`, `/Library/Apple`, `/private/var/vm`, `/dev`, or `Bundle.main.bundlePath`.
    * **Soft Warning:** paths inside `~/Library`, `.photoslibrary`, `.imovielibrary`, or `.app` internals.
  * Implement automatic parent/child deduplication when staging (if `/a/b` is already staged and user stages `/a`, remove `/a/b` so reclaimed space is never double-counted).
* **Acceptance Criteria**:
  * Automated unit tests confirm every hard-blocked path (including `/System/../System`, read-only volumes, and `FLAG_SIP` nodes) returns `.hardBlocked`, while a symlink `~/Desktop/test_link -> /usr` returns `.safe`.
* **Checks**:
  * `swift test --package-path mac-app --filter SafetyStopperTests`

### Task 10.2: `CollectorDrawerView`, Drag-and-Drop & Live Post-Delete Animation

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/CollectorDrawerView.swift` (Screen 5 wireframe) docked at the bottom-left of `AnalysisSplitView`:
    * Accepts drag-and-drop from Sunburst slices and List rows, plus `Cmd+Backspace` shortcut.
    * Displays staged items count, total reclaimable size, warning icons for `.softWarning` items, individual remove (`X`) buttons, and a "Clear All" action.
    * Primary button: **"Move to Trash (X.XX GB)"** executing `FileManager.default.trashItem(at:resultingItemURL:)` on a background queue.
    * Secondary action (Option-click or menu): **"Delete Permanently..."** gated behind an explicit destructive confirmation sheet listing item count and total size.
  * On each successful deletion, call `engine.markDeleted(nodeId)` and trigger a smooth 250ms animation updating Sunburst arcs, List rows, and reclaimed space totals; display a clear summary alert if any item failed (e.g., locked file).
* **Acceptance Criteria**:
  * Moving a staged 50MB folder from `/tmp/ds_test` to Trash removes it from disk, shrinks the Sunburst immediately without rescanning, and updates the root total by exactly 50MB.
* **Checks**:
  * `swift test --package-path mac-app --filter DeletionFlowTests`

---

## Phase 11 — Hidden Space Inspector, APFS Snapshots & Privileged Admin Helper

**Phase Description**: Deliver full visibility and control over macOS "Hidden Space" (Purgeable bytes, APFS local snapshots, and permission-restricted folders) plus a hardened, on-demand Privileged Admin Helper (`SMAppService.daemon`) that hands off root scans via zero-copy `MAP_PRIVATE` shared memory.

**Phase Acceptance Criteria**:

* Clicking the "Hidden Space" segment opens a clear breakdown matching macOS volume accounting.
* Local APFS/Time Machine snapshots are listed with name and timestamp and can be deleted individually with confirmation via the privileged helper (refreshing volume capacity immediately).
* "Scan as Administrator" authenticates via Touch ID / macOS prompt, runs a root-privileged scan through the hardened XPC helper, and maps the result into the UI in < 5ms via `MAP_PRIVATE` shared memory.

### Task 11.1: `SnapshotManager` & `HiddenSpaceSheet`

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Engine/SnapshotManager.swift`:
    * Enumerate local APFS snapshots on a target volume via `fs_snapshot_list` (with `tmutil listlocalsnapshots <mount>` fallback when non-root lacks direct snapshot FD permission), extracting snapshot name and creation timestamp (note: APFS does not expose exclusive per-snapshot byte sizes via a cheap syscall because extents are shared).
    * Expose `deleteSnapshot(name, volume)` routing through `DiamondDiskHelper` (which calls `fs_snapshot_delete` / `tmutil deletelocalsnapshots` as root) and immediately refreshes volume capacity via `statvfs`.
  * Create `mac-app/Sources/DiamondDisk/Views/HiddenSpaceSheet.swift` (Screen 6 wireframe) triggered by clicking the `"Hidden Space"` virtual node:
    * Shows the accounting equation: `Total Used - Scanned Files = Hidden Space` (with a clear info note if APFS clones cause `Scanned > Total Used`).
    * Breaks down **Purgeable Space**, **APFS Local Snapshots** (name, creation date, Delete button), **APFS Shared Container** note if multiple volumes share a container, and **Restricted/Unreadable Folders** (with one-click "Grant Full Disk Access" or "Scan as Administrator").
* **Acceptance Criteria**:
  * Opening Hidden Space on a scanned APFS volume displays accurate capacity math and lists any active local snapshots without blocking the UI.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 11.2: Privileged Admin Helper (`SMAppService.daemon`), Hardened XPC & `mmap` Handoff

* **What to Do**:
  * Add a second executable target `DiamondDiskHelper` in `mac-app/Package.swift` linking `CScannerCore` (reusing the exact same Rust `getattrlistbulk` engine), bundled at `Contents/Library/HelperTools/DiamondDiskHelper` with LaunchDaemon plist in `Contents/Library/LaunchDaemons/com.diamonddisk.app.helper.plist` (`BundleProgram`, `MachServices`).
  * Define `@objc protocol DiamondDiskHelperProtocol` for `NSXPCConnection` restricted strictly to 3 operations:
    1. `startAdminScan(paths:exclusions:threadCount:progressReply:completion:)` → streams lightweight `ScanProgress` structs over XPC, then writes the merged arena via `scanner_write_snapshot_fd` to an unlinked temp file and returns its `NSFileHandle` for zero-copy `MAP_PRIVATE` `scanner_open_mmap_fd` in the UI.
    2. `deleteAPFSSnapshot(name:volume:reply:)`
    3. `deleteRootNonSIPItem(path:reply:)` (re-verifying symlink-safe hard SIP/system stoppers inside the helper itself).
  * Enforce caller code-signing validation in `NSXPCListenerDelegate.listener(_:shouldAcceptNewConnection:)` using `auditToken` + `SecCodeCopyGuestWithAttributes` + `SecCodeCheckValidity` matching our exact Team ID and Bundle Identifier (`com.diamonddisk.app`).
  * Register/manage the daemon via `SMAppService.daemon(plistName:)` (note: requires a signed bundle via `just sign-dev` or `scripts/sign.sh` to test registration locally).
* **Acceptance Criteria**:
  * Unauthorized XPC callers are rejected immediately; signed `DiamondDisk.app` (`just sign-dev`) connects, runs a root scan, and maps the resulting arena in < 5ms.
* **Checks**:
  * `swift build --package-path mac-app --product DiamondDiskHelper`
  * `swift test --package-path mac-app --filter HelperSecurityTests`

### Task 11.3: Administrator Mode UX & Session Lifecycle

* **What to Do**:
  * Wire **"Scan as Administrator"** on the Home Screen and Permission Banner to prompt via `LocalAuthentication` / `SMAppService` only when explicitly requested by the user.
  * Display a subtle **"Administrator Mode"** badge in the window title bar (and amber lock pip on the Dock icon) when viewing an admin scan, route confirmed non-SIP root deletions through the helper, and automatically `munmap`/release the `ScanHandle` when the window closes.
* **Acceptance Criteria**:
  * Running an Admin Scan on `/` eliminates permission-denied entries on `/private/var/root` and other users' home directories, and closing the window frees all mapped memory cleanly.
* **Checks**:
  * `just bundle`

---

## Phase 12 — Preferences, Accessibility, CLI Signing, Notarization & Release

**Phase Description**: Complete the Preferences window, full macOS accessibility & inclusive design, deterministic offline privacy verification, and the 100% CLI code-signing, notarization, and `.dmg` release pipeline.

**Phase Acceptance Criteria**:

* All user preferences persist across launches and apply live without restarting.
* Full keyboard-only navigation, VoiceOver labels, Reduce Motion, and Colorblind-Safe palette work seamlessly.
* `scripts/privacy_audit.sh` confirms **zero** network entitlements, direct network imports, or runtime sockets.
* `just release` produces a signed, notarized, stapled Universal `DiamondDisk.dmg` that passes `spctl --assess` on clean Apple Silicon and Intel macOS systems.

### Task 12.1: Preferences Window (`Cmd+,`) & Persistent Settings

* **What to Do**:
  * Create `mac-app/Sources/DiamondDisk/Views/SettingsView.swift` (Screen 9 wireframe) backed by `@AppStorage` (`UserDefaults`) with 4 native tabs:
    * **General:** Size units (Decimal SI `1000` vs. Binary `1024`), default delete action (Trash vs. Ask), show hidden files by default.
    * **Scanner:** Custom exclusion paths list (passed directly into `ScanConfig.exclude_paths`), thread count override (`Auto`, `Low (2)`, `High (12)`).
    * **Permissions:** Live Full Disk Access status + System Settings button, Privileged Admin Helper install/uninstall toggle.
    * **Appearance:** Sunburst color palette (`Vibrant`, `Pastel`, `High-Contrast`, `Colorblind-Safe`), Theme (`System`, `Light`, `Dark`).
* **Acceptance Criteria**:
  * Switching Decimal SI ↔ Binary GiB or changing Sunburst palettes updates open analysis windows live; adding an exclusion path skips that folder on the next scan.
* **Checks**:
  * `swift build --package-path mac-app`

### Task 12.2: Accessibility, Inclusive Design & Offline Privacy Audit

* **What to Do**:
  * Add descriptive `.accessibilityLabel`, `.accessibilityValue`, and `.accessibilityHint` to every volume row, capacity bar, Sunburst slice, List row, Collector item, and toolbar control.
  * Verify full keyboard-only traversal (`Tab`, Arrows, `Space`, `Enter`, `Cmd+Backspace`, `Cmd+F`, `Cmd+I`, `Cmd+[`/`]`) and `accessibilityDisplayShouldReduceMotion` fallback (crossfade instead of zoom).
  * Write and run `scripts/privacy_audit.sh` verifying: zero network entitlements in `codesign -d --entitlements -`, zero direct network API imports (`NSURLSession`, `CFNetwork`, `NWConnection`, `getaddrinfo`) in `nm -u` of `DiamondDisk` and `DiamondDiskHelper`, and zero active sockets via `lsof -i -a -p <pid>` during a full scan.
* **Acceptance Criteria**:
  * `scripts/privacy_audit.sh` passes with 0 network imports, 0 network entitlements, and 0 open sockets.
* **Checks**:
  * `bash scripts/privacy_audit.sh build/DiamondDisk.app`

### Task 12.3: CLI Code Signing, Notarization & `.dmg` Release Pipeline

* **What to Do**:
  * Create `scripts/sign.sh` signing inside-out with `Developer ID Application` + `--options runtime` + `--timestamp`: `DiamondDiskHelper` → `DiamondDisk` → `DiamondDisk.app` (with `resources/DiamondDisk.entitlements`).
  * Create `scripts/release.sh` and `just release` recipe to:
    1. Build Universal release binary (`arm64` + `x86_64`) and assemble `DiamondDisk.app`.
    2. Sign via `scripts/sign.sh` and verify with `codesign --verify --deep --strict`.
    3. Package a clean `.dmg` with Applications symlink and `.VolumeIcon.icns` via `hdiutil create -volname "DiamondDisk" -srcfolder ... -ov -format UDZO`.
    4. Submit via `xcrun notarytool submit DiamondDisk.dmg --keychain-profile "notary-profile" --wait`.
    5. Staple via `xcrun stapler staple DiamondDisk.dmg` and verify Gatekeeper via `spctl --assess --type open --context context:primary-signature -vv DiamondDisk.dmg`.
    6. Archive dSYMs locally and verify final bundle size (< 3 MB).
* **Acceptance Criteria**:
  * `just release` completes end-to-end from the CLI with zero Xcode GUI interaction and passes both `codesign --verify --deep --strict` and `spctl --assess`.
* **Checks**:
  * `just check`
  * `codesign --verify --deep --strict --verbose=2 build/DiamondDisk.app`
  * `spctl --assess --type execute -vv build/DiamondDisk.app`