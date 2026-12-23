//! Conservative offline discovery & safe Trash removal of migration remnants
//! and orphaned application support / container / saved-state folders.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::care_task::{CareProgressTracker, MutationGuard};
use crate::env::{home_dir, mtime_ms, now_ms};
use crate::fast_walk::fast_dir_stats;
use crate::platform::is_safe_leftover_target;
use crate::platform::trash::{TrashCallback, TrashOutcome};

const ORPHAN_MIN_BYTES: u64 = 5 * 1024 * 1024;
#[cfg(any(target_os = "macos", target_os = "windows"))]
const MIGRATION_MIN_BYTES: u64 = 1024 * 1024;
const RECENCY_GUARD_MS: u64 = 30 * 24 * 60 * 60 * 1000;
const DIR_SIZE_CAP: usize = 300_000;

const HARD_ALLOWLIST: &[&str] = &[
    "apple",
    "icloud",
    "clouddocs",
    "mobilesync",
    "knowledge",
    "mail",
    "safari",
    "messages",
    "photos",
    "keychains",
    "crashreporter",
    "addressbook",
    "calendars",
    "accounts",
    "coredata",
    "diamonddisk",
    "code",
    "cursor",
    "antigravity",
    "docker",
    "jetbrains",
    "google",
    "microsoft",
    "adobe",
    "mozilla",
    "homebrew",
    "cargo",
    "rustup",
    "npm",
    "pip",
    "steam",
    "unity",
    "blender",
];

#[derive(Clone, Debug)]
pub struct LeftoverItem {
    pub path: String,
    pub name: String,
    pub kind: &'static str, // "migration" | "orphaned-data" | "orphaned-container" | "orphaned-state"
    pub size: u64,
    pub last_modified_ms: u64,
    pub reason: String,
    pub safe: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LeftoversReport {
    pub items: Vec<LeftoverItem>,
    pub total_bytes: u64,
    pub permission_denied: bool,
}

#[derive(Clone, Debug)]
pub struct TrashLeftoverOutcome {
    pub path: String,
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct TrashLeftoversResult {
    pub trashed: u64,
    pub failed: u64,
    pub outcomes: Vec<TrashLeftoverOutcome>,
}

/// Strips `group.` and leading 10-char Apple TeamID (`^[A-Z0-9]{10}\.`),
/// plus common app-extension suffixes, returning lowercase normalized candidate IDs.
pub fn normalize_container_id(raw: &str) -> String {
    let mut s = raw.trim().to_ascii_lowercase();
    if let Some(rest) = s.strip_suffix(".savedstate") {
        s = rest.to_string();
    }
    if let Some(rest) = s.strip_prefix("group.") {
        s = rest.to_string();
    }
    // Strip leading 10-char alphanumeric TeamID prefix like `ubf8t346g9.`
    if s.len() > 11 && s.as_bytes()[10] == b'.' && s[..10].bytes().all(|b| b.is_ascii_alphanumeric()) {
        s = s[11..].to_string();
    }
    for suffix in [
        ".widgetextension",
        ".widget",
        ".shareextension",
        ".quicklook",
        ".helper",
        ".extension",
        ".launcher",
    ] {
        if let Some(rest) = s.strip_suffix(suffix) {
            s = rest.to_string();
            break;
        }
    }
    s
}

fn is_allowlisted(normalized: &str) -> bool {
    if normalized.starts_with("com.apple.")
        || normalized.starts_with("group.com.apple.")
        || normalized.starts_with("com.diamonddisk.")
    {
        return true;
    }
    HARD_ALLOWLIST.iter().any(|tok| {
        normalized == *tok
            || normalized.starts_with(&format!("{tok}."))
            || normalized.contains(&format!(".{tok}."))
            || normalized.ends_with(&format!(".{tok}"))
    })
}

fn matches_installed(normalized: &str, installed: &HashSet<String>) -> bool {
    if normalized.is_empty() || is_allowlisted(normalized) {
        return true;
    }
    if installed.contains(normalized) {
        return true;
    }
    for id in installed {
        if id.len() >= 4
            && (normalized.starts_with(&format!("{id}."))
                || normalized.contains(&format!(".{id}"))
                || id.starts_with(&format!("{normalized}.")))
        {
            return true;
        }
    }
    false
}

#[cfg(target_os = "macos")]
fn collect_installed_fingerprints() -> HashSet<String> {
    use crate::system::plist::{get_str, read_plist_keys};

    let mut set = HashSet::new();
    let roots = [
        PathBuf::from("/Applications"),
        home_dir().join("Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Library/CoreServices"),
    ];
    let mut stack = Vec::new();
    for r in roots {
        stack.push((r, 0u8));
    }
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let p = entry.path();
            if name.ends_with(".app") {
                if let Some(stem) = p.file_stem() {
                    set.insert(stem.to_string_lossy().to_ascii_lowercase());
                }
                let plist = p.join("Contents/Info.plist");
                if let Some(dict) = read_plist_keys(
                    &plist,
                    &["CFBundleIdentifier", "CFBundleName", "CFBundleDisplayName"],
                ) {
                    for k in ["CFBundleIdentifier", "CFBundleName", "CFBundleDisplayName"] {
                        if let Some(v) = get_str(&dict, k) {
                            let low = v.trim().to_ascii_lowercase();
                            if !low.is_empty() {
                                set.insert(low);
                            }
                        }
                    }
                }
            } else if depth == 0 && p.is_dir() {
                stack.push((p, 1));
            }
        }
    }
    set
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn collect_installed_fingerprints() -> HashSet<String> {
    HashSet::new()
}

pub fn scan_leftovers(progress: &CareProgressTracker) -> LeftoversReport {
    #[cfg(target_os = "macos")]
    {
        let home = home_dir();
        let installed = collect_installed_fingerprints();
        let now = now_ms();
        let mut report = scan_leftovers_in(&home, &installed, now, progress);
        // Check macOS migration roots at `/` and `/Users/Deleted Users`.
        let cancel = AtomicBool::new(progress.is_cancelled());
        for mig_root in [PathBuf::from("/Users/Deleted Users")] {
            if progress.is_cancelled() {
                break;
            }
            if let Ok(rd) = std::fs::read_dir(&mig_root) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if let Ok(meta) = std::fs::symlink_metadata(&p) {
                        if meta.file_type().is_symlink() {
                            continue;
                        }
                        let stats = fast_dir_stats(&p, &cancel, DIR_SIZE_CAP);
                        if stats.permission_denied {
                            report.permission_denied = true;
                        }
                        if stats.alloc_bytes >= MIGRATION_MIN_BYTES {
                            let name = entry.file_name().to_string_lossy().into_owned();
                            report.total_bytes = report.total_bytes.saturating_add(stats.alloc_bytes);
                            report.items.push(LeftoverItem {
                                path: p.to_string_lossy().into_owned(),
                                name,
                                kind: "migration",
                                size: stats.alloc_bytes,
                                last_modified_ms: mtime_ms(&meta),
                                reason: "Previous user account from an earlier Mac or migration".to_string(),
                                safe: false,
                            });
                        }
                    }
                }
            }
        }
        if let Ok(rd) = std::fs::read_dir("/") {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let low = name.to_ascii_lowercase();
                if !(low.starts_with("previous system") || low.starts_with("recovered items")) {
                    continue;
                }
                let p = entry.path();
                if let Ok(meta) = std::fs::symlink_metadata(&p) {
                    if meta.file_type().is_symlink() {
                        continue;
                    }
                    let stats = fast_dir_stats(&p, &cancel, DIR_SIZE_CAP);
                    if stats.permission_denied {
                        report.permission_denied = true;
                    }
                    if stats.alloc_bytes >= MIGRATION_MIN_BYTES {
                        report.total_bytes = report.total_bytes.saturating_add(stats.alloc_bytes);
                        report.items.push(LeftoverItem {
                            path: p.to_string_lossy().into_owned(),
                            name,
                            kind: "migration",
                            size: stats.alloc_bytes,
                            last_modified_ms: mtime_ms(&meta),
                            reason: "Old system migration folder".to_string(),
                            safe: false,
                        });
                    }
                }
            }
        }
        report.items.sort_by_key(|i| std::cmp::Reverse(i.size));
        progress.update("Done", report.items.len() as u64, report.items.len() as u64, None, true);
        report
    }
    #[cfg(target_os = "windows")]
    {
        let home = home_dir();
        let now = now_ms();
        let cutoff = now.saturating_sub(RECENCY_GUARD_MS);
        let cancel = AtomicBool::new(progress.is_cancelled());
        let mut items = Vec::new();
        let mut total_bytes = 0u64;
        let mut permission_denied = false;

        let _ = home;
        let win_old = PathBuf::from(r"C:\Windows.old");
        if win_old.is_dir() && !progress.is_cancelled() {
            progress.update("Checking migration folders", 0, 3, Some(r"C:\Windows.old"), true);
            let stats = fast_dir_stats(&win_old, &cancel, DIR_SIZE_CAP);
            if stats.permission_denied {
                permission_denied = true;
            }
            if stats.alloc_bytes >= MIGRATION_MIN_BYTES {
                let last_mod = std::fs::symlink_metadata(&win_old).ok().map(|m| mtime_ms(&m)).unwrap_or(0);
                total_bytes = total_bytes.saturating_add(stats.alloc_bytes);
                items.push(LeftoverItem {
                    path: win_old.to_string_lossy().into_owned(),
                    name: "Windows.old".to_string(),
                    kind: "migration",
                    size: stats.alloc_bytes,
                    last_modified_ms: last_mod,
                    reason: "Previous Windows installation (use Disk Cleanup / Storage Sense to remove)".to_string(),
                    safe: false,
                });
            }
        }

        let installed = collect_win_installed_tokens();
        let roots = [
            (crate::env::local_app_data(), "Local AppData"),
            (crate::env::roaming_app_data(), "Roaming AppData"),
        ];
        for (idx, (root, label)) in roots.iter().enumerate() {
            if progress.is_cancelled() {
                break;
            }
            progress.update(&format!("Checking {label}"), (idx + 1) as u64, 3, None, true);
            let Ok(rd) = std::fs::read_dir(root) else {
                continue;
            };
            for entry in rd.flatten() {
                if progress.is_cancelled() {
                    cancel.store(true, std::sync::atomic::Ordering::Release);
                    break;
                }
                let raw_name = entry.file_name().to_string_lossy().into_owned();
                let low = raw_name.to_ascii_lowercase();
                if matches!(
                    low.as_str(),
                    "temp" | "packages" | "programs" | "connecteddevicesplatform" | "comms"
                        | "d3dscache" | "history" | "internet explorer" | "publisher" | "microsoft"
                ) || is_allowlisted(&low)
                    || matches_installed(&low, &installed)
                {
                    continue;
                }
                let p = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    continue;
                }
                let last_mod = mtime_ms(&meta);
                if last_mod >= cutoff {
                    continue;
                }
                let stats = fast_dir_stats(&p, &cancel, DIR_SIZE_CAP);
                if stats.permission_denied {
                    permission_denied = true;
                }
                if stats.alloc_bytes < ORPHAN_MIN_BYTES {
                    continue;
                }
                total_bytes = total_bytes.saturating_add(stats.alloc_bytes);
                items.push(LeftoverItem {
                    path: p.to_string_lossy().into_owned(),
                    name: raw_name.clone(),
                    kind: "orphaned-data",
                    size: stats.alloc_bytes,
                    last_modified_ms: last_mod,
                    reason: format!("Stale {label} folder untouched for over 30 days"),
                    safe: false,
                });
            }
        }
        items.sort_by_key(|i| std::cmp::Reverse(i.size));
        progress.update("Done", items.len() as u64, items.len() as u64, None, true);
        LeftoversReport {
            items,
            total_bytes,
            permission_denied,
        }
    }
    #[cfg(target_os = "linux")]
    {
        let home = home_dir();
        let now = now_ms();
        let cutoff = now.saturating_sub(RECENCY_GUARD_MS);
        let cancel = AtomicBool::new(progress.is_cancelled());
        let mut items = Vec::new();
        let mut total_bytes = 0u64;
        let mut permission_denied = false;

        let installed = collect_linux_desktop_tokens(&home);
        let roots = [
            (home.join(".local/share"), "Local Share"),
            (home.join(".config"), "Config"),
        ];
        for (idx, (root, label)) in roots.iter().enumerate() {
            if progress.is_cancelled() {
                break;
            }
            progress.update(&format!("Checking {label}"), idx as u64, 2, None, true);
            let rd = match std::fs::read_dir(root) {
                Ok(r) => r,
                Err(e) => {
                    if e.kind() == std::io::ErrorKind::PermissionDenied {
                        permission_denied = true;
                    }
                    continue;
                }
            };
            for entry in rd.flatten() {
                if progress.is_cancelled() {
                    cancel.store(true, std::sync::atomic::Ordering::Release);
                    break;
                }
                let raw_name = entry.file_name().to_string_lossy().into_owned();
                let low = raw_name.to_ascii_lowercase();
                if matches!(
                    low.as_str(),
                    "trash" | "applications" | "icons" | "fonts" | "themes" | "systemd"
                        | "pulse" | "pipewire" | "keyrings" | "mime"
                        | "flatpak" | "gvfs-metadata" | "dconf" | "autostart"
                ) || low.starts_with("dbus")
                    || low.starts_with("gtk-")
                    || low.starts_with("qt")
                    || low.starts_with("kde")
                    || low.starts_with("gnome")
                    || matches_installed(&low, &installed)
                {
                    continue;
                }
                let p = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    continue;
                }
                let last_mod = mtime_ms(&meta);
                if last_mod >= cutoff {
                    continue;
                }
                let stats = fast_dir_stats(&p, &cancel, DIR_SIZE_CAP);
                if stats.permission_denied {
                    permission_denied = true;
                }
                if stats.alloc_bytes < ORPHAN_MIN_BYTES {
                    continue;
                }
                total_bytes = total_bytes.saturating_add(stats.alloc_bytes);
                items.push(LeftoverItem {
                    path: p.to_string_lossy().into_owned(),
                    name: raw_name.clone(),
                    kind: "orphaned-data",
                    size: stats.alloc_bytes,
                    last_modified_ms: last_mod,
                    reason: format!("No installed desktop app matches {raw_name}"),
                    safe: false,
                });
            }
        }
        items.sort_by_key(|i| std::cmp::Reverse(i.size));
        progress.update("Done", items.len() as u64, items.len() as u64, None, true);
        LeftoversReport {
            items,
            total_bytes,
            permission_denied,
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (progress, collect_installed_fingerprints, ORPHAN_MIN_BYTES, MIGRATION_MIN_BYTES);
        progress.update("Done", 0, 0, None, true);
        LeftoversReport::default()
    }
}

#[cfg(target_os = "windows")]
fn collect_win_installed_tokens() -> HashSet<String> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
    };
    fn wide(s: &str) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }
    fn get_str(hkey: HKEY, name: &str) -> Option<String> {
        let wname = wide(name);
        let mut typ = 0u32;
        let mut buf = vec![0u8; 1024];
        let mut len = buf.len() as u32;
        let rc = unsafe { RegQueryValueExW(hkey, wname.as_ptr(), std::ptr::null(), &mut typ, buf.as_mut_ptr(), &mut len) };
        if rc != 0 || typ != REG_SZ {
            return None;
        }
        let u16s: Vec<u16> = buf[..len as usize]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&c| c != 0)
            .collect();
        let s = String::from_utf16_lossy(&u16s).trim().to_ascii_lowercase();
        if s.len() >= 3 { Some(s) } else { None }
    }

    let mut set = HashSet::new();
    let roots = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (hive, sub) in roots {
        let mut root_key: HKEY = std::ptr::null_mut();
        let wsub = wide(sub);
        if unsafe { RegOpenKeyExW(hive as HKEY, wsub.as_ptr(), 0, KEY_READ, &mut root_key) } != 0 {
            continue;
        }
        let mut idx = 0u32;
        loop {
            let mut kbuf = vec![0u16; 256];
            let mut klen = kbuf.len() as u32;
            let rc = unsafe {
                RegEnumKeyExW(
                    root_key,
                    idx,
                    kbuf.as_mut_ptr(),
                    &mut klen,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if rc != 0 {
                break;
            }
            idx += 1;
            let child = String::from_utf16_lossy(&kbuf[..klen as usize]);
            let mut ckey: HKEY = std::ptr::null_mut();
            let wchild = wide(&child);
            if unsafe { RegOpenKeyExW(root_key, wchild.as_ptr(), 0, KEY_READ, &mut ckey) } != 0 {
                continue;
            }
            for field in ["DisplayName", "Publisher"] {
                if let Some(v) = get_str(ckey, field) {
                    set.insert(v);
                }
            }
            unsafe { RegCloseKey(ckey) };
        }
        unsafe { RegCloseKey(root_key) };
    }
    set
}

#[cfg(target_os = "linux")]
fn collect_linux_desktop_tokens(home: &Path) -> HashSet<String> {
    let mut set = HashSet::new();
    for root in [
        home.join(".local/share/applications"),
        PathBuf::from("/usr/share/applications"),
    ] {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if let Some(stem) = fname.strip_suffix(".desktop") {
                set.insert(stem.to_ascii_lowercase());
                if let Ok(text) = std::fs::read_to_string(entry.path()) {
                    for line in text.lines() {
                        let t = line.trim();
                        if let Some(v) = t.strip_prefix("Name=").or_else(|| t.strip_prefix("StartupWMClass=")) {
                            let tok = v.trim().to_ascii_lowercase();
                            if tok.len() >= 3 {
                                set.insert(tok);
                            }
                        }
                    }
                }
            }
        }
    }
    set
}

/// Testable core scanner for `home/Library/*` leftover roots.
pub fn scan_leftovers_in(
    home: &Path,
    installed: &HashSet<String>,
    now_ms_val: u64,
    progress: &CareProgressTracker,
) -> LeftoversReport {
    let lib = home.join("Library");
    let targets = [
        (lib.join("Application Support"), "orphaned-data", "Application Support"),
        (lib.join("Containers"), "orphaned-container", "App Container"),
        (lib.join("Group Containers"), "orphaned-container", "Group Container"),
        (lib.join("Saved Application State"), "orphaned-state", "Saved State"),
    ];
    let cutoff = now_ms_val.saturating_sub(RECENCY_GUARD_MS);
    let cancel = AtomicBool::new(progress.is_cancelled());
    let mut items = Vec::new();
    let mut total_bytes = 0u64;
    let mut permission_denied = false;

    for (idx, (root, kind, label)) in targets.iter().enumerate() {
        if progress.is_cancelled() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
            break;
        }
        progress.update(&format!("Checking {label}"), idx as u64, targets.len() as u64, None, true);
        let rd = match std::fs::read_dir(root) {
            Ok(r) => r,
            Err(e) => {
                if e.kind() == std::io::ErrorKind::PermissionDenied {
                    permission_denied = true;
                }
                continue;
            }
        };
        for entry in rd.flatten() {
            if progress.is_cancelled() {
                cancel.store(true, std::sync::atomic::Ordering::Release);
                break;
            }
            let raw_name = entry.file_name().to_string_lossy().into_owned();
            if raw_name.starts_with('.') {
                continue;
            }
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }

            // Recency guard: check outer dir and `Data/` subdir for Containers.
            let mut last_mod = mtime_ms(&meta);
            if *kind == "orphaned-container" {
                if let Ok(dm) = std::fs::symlink_metadata(p.join("Data")) {
                    last_mod = last_mod.max(mtime_ms(&dm));
                }
            }
            if last_mod >= cutoff {
                continue;
            }

            // Resolve UUID-named macOS containers via containermanagerd metadata plist when present.
            #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
            let mut effective_id = raw_name.clone();
            #[cfg(target_os = "macos")]
            if *kind == "orphaned-container" {
                let meta_plist = p.join(".com.apple.containermanagerd.metadata.plist");
                if let Some(dict) =
                    crate::system::plist::read_plist_keys(&meta_plist, &["MCMMetadataIdentifier"])
                {
                    if let Some(mid) = crate::system::plist::get_str(&dict, "MCMMetadataIdentifier") {
                        effective_id = mid;
                    }
                }
            }

            let normalized = normalize_container_id(&effective_id);
            if matches_installed(&normalized, installed) {
                continue;
            }

            let stats = fast_dir_stats(&p, &cancel, DIR_SIZE_CAP);
            if stats.permission_denied {
                permission_denied = true;
            }
            if stats.alloc_bytes < ORPHAN_MIN_BYTES {
                continue;
            }

            total_bytes = total_bytes.saturating_add(stats.alloc_bytes);
            items.push(LeftoverItem {
                path: p.to_string_lossy().into_owned(),
                name: raw_name,
                kind,
                size: stats.alloc_bytes,
                last_modified_ms: last_mod,
                reason: format!("No installed app matches {effective_id}"),
                safe: false,
            });
        }
    }

    items.sort_by_key(|i| std::cmp::Reverse(i.size));
    LeftoversReport {
        items,
        total_bytes,
        permission_denied,
    }
}

pub fn trash_leftovers(
    paths: &[String],
    trash_cb: TrashCallback,
    progress: &CareProgressTracker,
) -> Result<TrashLeftoversResult, String> {
    let Some(_guard) = MutationGuard::try_acquire() else {
        return Err("Another system action is already running".to_string());
    };
    let home = home_dir();
    let total = paths.len() as u64;
    let mut out = TrashLeftoversResult::default();

    for (idx, path_str) in paths.iter().enumerate() {
        if progress.is_cancelled() {
            break;
        }
        progress.update("Moving leftovers to Trash", idx as u64, total, Some(path_str), false);
        let p = Path::new(path_str);
        if !is_safe_leftover_target(p, &home) {
            out.failed += 1;
            out.outcomes.push(TrashLeftoverOutcome {
                path: path_str.clone(),
                ok: false,
                message: "Blocked by safety check".to_string(),
            });
            continue;
        }
        let Some(cb) = trash_cb else {
            out.failed += 1;
            out.outcomes.push(TrashLeftoverOutcome {
                path: path_str.clone(),
                ok: false,
                message: "Trash handler unavailable".to_string(),
            });
            continue;
        };
        let Ok(cpath) = std::ffi::CString::new(path_str.as_bytes()) else {
            out.failed += 1;
            out.outcomes.push(TrashLeftoverOutcome {
                path: path_str.clone(),
                ok: false,
                message: "Invalid path".to_string(),
            });
            continue;
        };
        match TrashOutcome::from_code(cb(cpath.as_ptr())) {
            TrashOutcome::Ok => {
                out.trashed += 1;
                out.outcomes.push(TrashLeftoverOutcome {
                    path: path_str.clone(),
                    ok: true,
                    message: "Moved to Trash".to_string(),
                });
            }
            TrashOutcome::Denied => {
                out.failed += 1;
                out.outcomes.push(TrashLeftoverOutcome {
                    path: path_str.clone(),
                    ok: false,
                    message: "Reveal in Finder to remove with administrator permission".to_string(),
                });
            }
            TrashOutcome::Gone => {
                out.trashed += 1;
                out.outcomes.push(TrashLeftoverOutcome {
                    path: path_str.clone(),
                    ok: true,
                    message: "Already removed".to_string(),
                });
            }
            _ => {
                out.failed += 1;
                out.outcomes.push(TrashLeftoverOutcome {
                    path: path_str.clone(),
                    ok: false,
                    message: "Could not move item to Trash".to_string(),
                });
            }
        }
    }
    progress.update("Done", total, total, None, true);
    Ok(out)
}

/// Cross-platform stale-folder scanner used on Windows/Linux (and unit-tested on every OS).
pub fn scan_stale_dirs_in(
    roots: &[(PathBuf, &'static str)],
    installed: &HashSet<String>,
    now_ms_val: u64,
    is_skip: impl Fn(&str) -> bool,
    progress: &CareProgressTracker,
) -> LeftoversReport {
    let cutoff = now_ms_val.saturating_sub(RECENCY_GUARD_MS);
    let cancel = AtomicBool::new(progress.is_cancelled());
    let mut items = Vec::new();
    let mut total_bytes = 0u64;
    let mut permission_denied = false;

    for (idx, (root, label)) in roots.iter().enumerate() {
        if progress.is_cancelled() {
            break;
        }
        progress.update(&format!("Checking {label}"), idx as u64, roots.len() as u64, None, true);
        let rd = match std::fs::read_dir(root) {
            Ok(r) => r,
            Err(e) => {
                if e.kind() == std::io::ErrorKind::PermissionDenied {
                    permission_denied = true;
                }
                continue;
            }
        };
        for entry in rd.flatten() {
            if progress.is_cancelled() {
                cancel.store(true, std::sync::atomic::Ordering::Release);
                break;
            }
            let raw_name = entry.file_name().to_string_lossy().into_owned();
            let low = raw_name.to_ascii_lowercase();
            if is_skip(&low) || is_allowlisted(&low) || matches_installed(&low, installed) {
                continue;
            }
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            let last_mod = mtime_ms(&meta);
            if last_mod >= cutoff {
                continue;
            }
            let stats = fast_dir_stats(&p, &cancel, DIR_SIZE_CAP);
            if stats.permission_denied {
                permission_denied = true;
            }
            if stats.alloc_bytes < ORPHAN_MIN_BYTES {
                continue;
            }
            total_bytes = total_bytes.saturating_add(stats.alloc_bytes);
            items.push(LeftoverItem {
                path: p.to_string_lossy().into_owned(),
                name: raw_name.clone(),
                kind: "orphaned-data",
                size: stats.alloc_bytes,
                last_modified_ms: last_mod,
                reason: format!("No installed app matches {raw_name} (untouched ≥ 30 days)"),
                safe: false,
            });
        }
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.size));
    LeftoversReport {
        items,
        total_bytes,
        permission_denied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn normalizes_team_id_and_group_prefixes() {
        assert_eq!(normalize_container_id("UBF8T346G9.com.microsoft.Word"), "com.microsoft.word");
        assert_eq!(normalize_container_id("group.com.vendor.app"), "com.vendor.app");
        assert_eq!(normalize_container_id("com.old.app.savedState"), "com.old.app");
        assert_eq!(normalize_container_id("com.vendor.app.WidgetExtension"), "com.vendor.app");
    }

    #[test]
    fn stale_dirs_scanner_enforces_installed_skip_recency_and_floor() {
        let base = std::env::temp_dir().join(format!("dd_stale_leftovers_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("data");
        let keep_installed = root.join("my_installed_app");
        let keep_sys = root.join("systemd");
        let tiny_orphan = root.join("tiny_orphan");
        let stale_orphan = root.join("abandoned_big_app");
        for d in [&keep_installed, &keep_sys, &tiny_orphan, &stale_orphan] {
            std::fs::create_dir_all(d).unwrap();
        }
        let big = vec![9u8; 6 * 1024 * 1024];
        std::fs::write(keep_installed.join("a.bin"), &big).unwrap();
        std::fs::write(keep_sys.join("a.bin"), &big).unwrap();
        std::fs::write(tiny_orphan.join("a.bin"), vec![1u8; 1024]).unwrap();
        std::fs::write(stale_orphan.join("a.bin"), &big).unwrap();

        let mut installed = HashSet::new();
        installed.insert("my_installed_app".to_string());
        let tracker = CareProgressTracker::new(Arc::new(AtomicBool::new(false)));
        let roots = [(root.clone(), "Test Root")];

        // Future `now`: only `abandoned_big_app` passes all guards.
        let future = now_ms() + (90 * 24 * 60 * 60 * 1000);
        let rep = scan_stale_dirs_in(&roots, &installed, future, |n| n == "systemd", &tracker);
        assert_eq!(rep.items.len(), 1);
        assert_eq!(rep.items[0].name, "abandoned_big_app");
        assert!(!rep.items[0].safe);

        // Current `now`: recency guard suppresses fresh orphan.
        let fresh = scan_stale_dirs_in(&roots, &installed, now_ms(), |n| n == "systemd", &tracker);
        assert!(fresh.items.is_empty());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn scan_leftovers_keeps_installed_and_flags_stale_orphan() {
        let base = std::env::temp_dir().join(format!("dd_leftovers_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let containers = base.join("Library/Containers");
        let keep_dir = containers.join("UBF8T346G9.com.installed.app");
        let apple_dir = containers.join("com.apple.something");
        let orphan_dir = containers.join("com.oldvendor.abandoned");
        std::fs::create_dir_all(&keep_dir).unwrap();
        std::fs::create_dir_all(&apple_dir).unwrap();
        std::fs::create_dir_all(&orphan_dir).unwrap();

        let big = vec![7u8; 6 * 1024 * 1024];
        std::fs::write(keep_dir.join("data.bin"), &big).unwrap();
        std::fs::write(apple_dir.join("data.bin"), &big).unwrap();
        std::fs::write(orphan_dir.join("data.bin"), &big).unwrap();

        let mut installed = HashSet::new();
        installed.insert("com.installed.app".to_string());

        let tracker = CareProgressTracker::new(Arc::new(AtomicBool::new(false)));
        // Advance `now` far into the future so all fixture dirs look >30 days old.
        let future_now = now_ms() + (90 * 24 * 60 * 60 * 1000);
        let rep = scan_leftovers_in(&base, &installed, future_now, &tracker);
        assert_eq!(rep.items.len(), 1);
        assert_eq!(rep.items[0].name, "com.oldvendor.abandoned");
        assert!(!rep.items[0].safe);

        // With current time, recency guard must protect the newly written orphan dir.
        let fresh_rep = scan_leftovers_in(&base, &installed, now_ms(), &tracker);
        assert!(fresh_rep.items.is_empty());

        let _ = std::fs::remove_dir_all(&base);
    }
}
