//! Cross-platform Installed Applications inventory & safe ID-only uninstall.

use std::collections::HashMap;
use std::hash::Hasher;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use rustc_hash::FxHasher;

use crate::care_task::{care_cache, CareProgressTracker, MutationGuard};
use crate::platform::trash::TrashCallback;
#[cfg(target_os = "macos")]
use crate::platform::trash::TrashOutcome;

#[derive(Clone, Debug)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub size: Option<u64>,
    pub installed_ms: Option<u64>,
    pub updated_ms: Option<u64>,
    pub last_used_ms: Option<u64>,
    pub path: Option<String>,
    pub icon_path: Option<String>,
    pub can_uninstall: bool,
    pub uninstall_reason: Option<&'static str>,
}

#[derive(Clone, Debug, Default)]
pub struct AppsInventory {
    pub apps: Vec<InstalledApp>,
    pub sum_app_bytes: u64,
    pub folder_total_bytes: Option<u64>,
    pub utilities_bytes: u64,
    pub unaccounted_bytes: u64,
    pub other_bytes: u64,
    pub permission_denied: bool,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
enum UninstallTarget {
    #[cfg(target_os = "macos")]
    MacBundle(String),
    #[cfg(target_os = "windows")]
    WinCommand(String),
}

static UNINSTALL_MAP: OnceLock<Mutex<HashMap<String, UninstallTarget>>> = OnceLock::new();

fn uninstall_map() -> &'static Mutex<HashMap<String, UninstallTarget>> {
    UNINSTALL_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn short_id(prefix: &str, key: &str) -> String {
    let mut h = FxHasher::default();
    h.write(key.as_bytes());
    format!("{prefix}:{:016x}", h.finish())
}

pub fn list_installed_apps(progress: &CareProgressTracker) -> AppsInventory {
    if let Ok(mut map) = uninstall_map().lock() {
        map.clear();
    }
    progress.update("Listing applications", 0, 0, None, true);
    let mut inv = list_platform_apps(progress);
    inv.apps.sort_by_key(|a| a.name.to_ascii_lowercase());

    if let Ok(mut cache) = care_cache().write() {
        cache.app_count = inv.apps.len();
    }
    progress.update("Done", inv.apps.len() as u64, inv.apps.len() as u64, None, true);
    inv
}

pub fn uninstall_app(id: &str, trash_cb: TrashCallback) -> (bool, String) {
    let Some(_guard) = MutationGuard::try_acquire() else {
        return (false, "Another system action is already running".to_string());
    };
    let target = uninstall_map().lock().ok().and_then(|m| m.get(id).cloned());
    let Some(target) = target else {
        return (false, "This application cannot be removed here".to_string());
    };
    run_uninstall(id, target, trash_cb)
}

#[cfg(target_os = "macos")]
pub fn is_allowed_mac_app_path(p: &str) -> bool {
    let home_apps = format!("{}/Applications/", crate::env::home_dir().to_string_lossy());
    p.ends_with(".app")
        && (p.starts_with("/Applications/") || p.starts_with(&home_apps))
        && !p.starts_with("/System/")
}

#[cfg(target_os = "macos")]
fn list_platform_apps(progress: &CareProgressTracker) -> AppsInventory {
    use crate::env::{birthtime_ms, home_dir, mtime_ms};
    use crate::fast_walk::fast_dir_stats;
    use crate::system::plist::{get_str, read_plist_keys};
    use std::sync::atomic::AtomicBool;

    let sys_apps = std::path::PathBuf::from("/Applications");
    let user_apps = home_dir().join("Applications");
    let roots = [sys_apps.clone(), user_apps.clone()];
    let mut bundles = Vec::new();
    for root in &roots {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let p = entry.path();
            if name.ends_with(".app") {
                bundles.push(p);
                continue;
            }
            if name == "Utilities" {
                continue;
            }
            if let Ok(sub_rd) = std::fs::read_dir(&p) {
                for sub in sub_rd.flatten() {
                    let sname = sub.file_name().to_string_lossy().into_owned();
                    if sname.ends_with(".app") && sub.path().is_dir() {
                        bundles.push(sub.path());
                    }
                }
            }
        }
    }

    let cancel = AtomicBool::new(progress.is_cancelled());
    let total = bundles.len() as u64;
    let mut apps = Vec::with_capacity(bundles.len());
    let mut sum_app_bytes = 0u64;
    let mut permission_denied = false;

    for (idx, app_path) in bundles.into_iter().enumerate() {
        if progress.is_cancelled() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
            break;
        }
        let fallback = app_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        progress.update("Reading applications", idx as u64, total, Some(&fallback), false);

        let plist_path = app_path.join("Contents/Info.plist");
        let dict = read_plist_keys(
            &plist_path,
            &["CFBundleDisplayName", "CFBundleIdentifier", "CFBundleShortVersionString", "CFBundleVersion"],
        );
        let name = dict.as_ref().and_then(|d| get_str(d, "CFBundleDisplayName")).unwrap_or(fallback);
        let bundle_id = dict.as_ref().and_then(|d| get_str(d, "CFBundleIdentifier"));
        let version = dict
            .as_ref()
            .and_then(|d| get_str(d, "CFBundleShortVersionString").or_else(|| get_str(d, "CFBundleVersion")));
        let is_apple = bundle_id.as_deref().is_some_and(|b| b.starts_with("com.apple."));
        let path_str = app_path.to_string_lossy().into_owned();
        let id = short_id("mac", &path_str);

        // Symlinked `.app` entries (e.g. Homebrew/Steam aliases) must not add external bytes into `sum_app_bytes`.
        let root_meta = std::fs::symlink_metadata(&app_path).ok();
        let is_symlink = root_meta.as_ref().is_some_and(|m| m.file_type().is_symlink());
        let size = if is_symlink {
            0
        } else {
            let stats = fast_dir_stats(&app_path, &cancel, 1_000_000);
            if stats.permission_denied {
                permission_denied = true;
            }
            stats.alloc_bytes
        };
        sum_app_bytes = sum_app_bytes.saturating_add(size);

        // First installed date: earliest reliable birthtime across app root & MAS receipt.
        let mut installed_ms = root_meta.as_ref().map(birthtime_ms).filter(|&v| v > 0);
        if let Ok(rm) = std::fs::symlink_metadata(app_path.join("Contents/_MASReceipt/receipt")) {
            let rb = birthtime_ms(&rm);
            if rb > 0 {
                installed_ms = Some(installed_ms.map_or(rb, |cur| cur.min(rb)));
            }
        }
        // Last updated date: latest mtime across app root, Info.plist, and Contents/MacOS.
        let mut updated_ms = root_meta.as_ref().map(mtime_ms).filter(|&v| v > 0);
        for rel in ["Contents/Info.plist", "Contents/MacOS"] {
            if let Ok(m) = std::fs::symlink_metadata(app_path.join(rel)) {
                let mt = mtime_ms(&m);
                if mt > 0 {
                    updated_ms = Some(updated_ms.map_or(mt, |cur| cur.max(mt)));
                }
            }
        }

        let allowed = is_allowed_mac_app_path(&path_str);
        let can_uninstall = !is_apple && allowed;
        let uninstall_reason = if can_uninstall {
            None
        } else if is_apple || path_str.starts_with("/System/") {
            Some("system")
        } else {
            Some("protected")
        };

        if can_uninstall {
            if let Ok(mut map) = uninstall_map().lock() {
                map.insert(id.clone(), UninstallTarget::MacBundle(path_str.clone()));
            }
        }
        apps.push(InstalledApp {
            id,
            name,
            version,
            publisher: if is_apple { Some("Apple".to_string()) } else { None },
            size: Some(size),
            installed_ms,
            updated_ms,
            last_used_ms: None,
            icon_path: Some(path_str.clone()),
            path: Some(path_str),
            can_uninstall,
            uninstall_reason,
        });
    }

    // Reconcile summed app sizes against actual `/Applications` + `~/Applications` folder totals
    // using the exact same `fast_walk` allocated-bytes metric.
    let mut folder_total = 0u64;
    if !progress.is_cancelled() {
        progress.update("Reconciling folder size", total, total, None, true);
        for root in &roots {
            if root.is_dir() {
                let stats = fast_dir_stats(root, &cancel, 2_000_000);
                folder_total = folder_total.saturating_add(stats.alloc_bytes);
                if stats.permission_denied {
                    permission_denied = true;
                }
            }
        }
    }
    let util_path = sys_apps.join("Utilities");
    let utilities_bytes = if util_path.is_dir() && !progress.is_cancelled() {
        let s = fast_dir_stats(&util_path, &cancel, 500_000);
        if s.permission_denied {
            permission_denied = true;
        }
        s.alloc_bytes
    } else {
        0
    };
    let unaccounted_bytes = folder_total.saturating_sub(sum_app_bytes);
    let other_bytes = unaccounted_bytes.saturating_sub(utilities_bytes);

    AppsInventory {
        apps,
        sum_app_bytes,
        folder_total_bytes: Some(folder_total),
        utilities_bytes,
        unaccounted_bytes,
        other_bytes,
        permission_denied,
    }
}

#[cfg(target_os = "macos")]
fn run_uninstall(id: &str, target: UninstallTarget, trash_cb: TrashCallback) -> (bool, String) {
    let UninstallTarget::MacBundle(path_str) = target;
    if !is_allowed_mac_app_path(&path_str) {
        return (false, "This application cannot be removed here".to_string());
    }
    let p = Path::new(&path_str);
    if !p.exists() {
        return (false, "The application is already gone".to_string());
    }
    if let Some(cb) = trash_cb {
        let Ok(cpath) = std::ffi::CString::new(path_str.as_bytes()) else {
            return (false, "Invalid application path".to_string());
        };
        match TrashOutcome::from_code(cb(cpath.as_ptr())) {
            TrashOutcome::Ok => {
                if let Ok(mut map) = uninstall_map().lock() {
                    map.remove(id);
                }
                if let Ok(mut cache) = care_cache().write() {
                    cache.app_count = cache.app_count.saturating_sub(1);
                }
                (true, "Moved to Trash. You can restore it from there.".to_string())
            }
            TrashOutcome::Denied => (false, "macOS needs permission. Drag the app to Trash in Finder.".to_string()),
            _ => (false, "Could not move application to Trash.".to_string()),
        }
    } else {
        (false, "Trash handler unavailable".to_string())
    }
}

#[cfg(target_os = "windows")]
pub fn normalize_win_uninstall_cmd(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(pos) = lower.find("msiexec") {
        if let Some(i_pos) = trimmed[pos..].find("/I").or_else(|| trimmed[pos..].find("/i")) {
            let abs = pos + i_pos;
            let mut out = String::with_capacity(trimmed.len());
            out.push_str(&trimmed[..abs]);
            out.push_str("/X");
            out.push_str(&trimmed[abs + 2..]);
            return out;
        }
    }
    if !trimmed.starts_with('"') {
        if let Some(exe_pos) = lower.find(".exe") {
            let exe = &trimmed[..exe_pos + 4];
            if exe.contains(' ') && Path::new(exe).exists() {
                return format!("\"{exe}\"{}", &trimmed[exe_pos + 4..]);
            }
        }
    }
    trimmed.to_string()
}

#[cfg(target_os = "windows")]
pub fn parse_win_install_date_ms(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: u32 = s[4..6].parse().ok()?;
    let d: u32 = s[6..8].parse().ok()?;
    if !(1970..=2100).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant civil-from-days inverse for UTC epoch days.
    let y_adj = y - i64::from(m <= 2);
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let m_adj = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * m_adj + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400_000)
}

#[cfg(target_os = "windows")]
fn list_platform_apps(_progress: &CareProgressTracker) -> AppsInventory {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_SZ,
    };
    fn wide(s: &str) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }
    fn get_str(hkey: HKEY, name: &str) -> Option<String> {
        let wname = wide(name);
        let mut typ = 0u32;
        let mut buf = vec![0u8; 2048];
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
        let s = String::from_utf16_lossy(&u16s).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
    fn get_dword(hkey: HKEY, name: &str) -> Option<u32> {
        let wname = wide(name);
        let mut typ = 0u32;
        let mut val = 0u32;
        let mut len = 4u32;
        let rc = unsafe { RegQueryValueExW(hkey, wname.as_ptr(), std::ptr::null(), &mut typ, &mut val as *mut u32 as *mut u8, &mut len) };
        if rc == 0 && typ == REG_DWORD { Some(val) } else { None }
    }

    let roots = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];

    let mut by_key: HashMap<String, (InstalledApp, Option<String>, u8)> = HashMap::new();
    for (hive, sub) in roots {
        let mut root_key: HKEY = std::ptr::null_mut();
        let wsub = wide(sub);
        if unsafe { RegOpenKeyExW(hive as HKEY, wsub.as_ptr(), 0, KEY_READ, &mut root_key) } != 0 {
            continue;
        }
        let mut idx = 0u32;
        loop {
            let mut kbuf = vec![0u16; 512];
            let mut klen = kbuf.len() as u32;
            let rc = unsafe { RegEnumKeyExW(root_key, idx, kbuf.as_mut_ptr(), &mut klen, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
            if rc != 0 {
                break;
            }
            idx += 1;
            let child_name = String::from_utf16_lossy(&kbuf[..klen as usize]);
            let mut ckey: HKEY = std::ptr::null_mut();
            let wchild = wide(&child_name);
            if unsafe { RegOpenKeyExW(root_key, wchild.as_ptr(), 0, KEY_READ, &mut ckey) } != 0 {
                continue;
            }
            let name = get_str(ckey, "DisplayName");
            let sys_comp = get_dword(ckey, "SystemComponent") == Some(1);
            let has_parent = get_str(ckey, "ParentKeyName").is_some();
            let release_type = get_str(ckey, "ReleaseType").unwrap_or_default().to_ascii_lowercase();
            if let Some(app_name) = name {
                if !sys_comp && !has_parent && !release_type.contains("update") && !release_type.contains("hotfix") {
                    let version = get_str(ckey, "DisplayVersion");
                    let publisher = get_str(ckey, "Publisher");
                    let size = get_dword(ckey, "EstimatedSize").map(|kb| kb as u64 * 1024);
                    let path = get_str(ckey, "InstallLocation").map(|s| s.trim_matches('"').to_string());
                    let cmd = get_str(ckey, "UninstallString").or_else(|| get_str(ckey, "QuietUninstallString"));
                    let no_remove = get_dword(ckey, "NoRemove") == Some(1);
                    let can_uninstall = cmd.is_some() && !no_remove;
                    let score = (if size.is_some() { 2 } else { 0 }) + (if cmd.is_some() { 4 } else { 0 }) + (if publisher.is_some() { 1 } else { 0 });
                    let dedupe = format!("{}|{}", app_name.to_ascii_lowercase(), version.as_deref().unwrap_or(""));
                    let id = short_id("win", &format!("{sub}\\{child_name}"));
                    let icon_path = get_str(ckey, "DisplayIcon").filter(|d| !d.to_ascii_lowercase().contains(".dll"));
                    let loc_meta = path.as_deref().and_then(|p| std::fs::symlink_metadata(p).ok());
                    let installed_ms = get_str(ckey, "InstallDate")
                        .as_deref()
                        .and_then(parse_win_install_date_ms)
                        .or_else(|| loc_meta.as_ref().map(crate::env::birthtime_ms).filter(|&v| v > 0));
                    let updated_ms = loc_meta
                        .as_ref()
                        .map(crate::env::mtime_ms)
                        .filter(|&v| v > 0);
                    let entry = InstalledApp {
                        id,
                        name: app_name,
                        version,
                        publisher,
                        size,
                        installed_ms,
                        updated_ms,
                        last_used_ms: None,
                        path,
                        icon_path,
                        can_uninstall,
                        uninstall_reason: if can_uninstall { None } else { Some("protected") },
                    };
                    let replace = by_key.get(&dedupe).map(|(_, _, prev)| score > *prev).unwrap_or(true);
                    if replace {
                        by_key.insert(dedupe, (entry, cmd, score));
                    }
                }
            }
            unsafe { RegCloseKey(ckey) };
        }
        unsafe { RegCloseKey(root_key) };
    }

    let mut out = Vec::with_capacity(by_key.len());
    for (_, (app, cmd, _)) in by_key {
        if app.can_uninstall {
            if let Some(c) = cmd {
                if let Ok(mut map) = uninstall_map().lock() {
                    map.insert(app.id.clone(), UninstallTarget::WinCommand(c));
                }
            }
        }
        out.push(app);
    }
    let sum_app_bytes = out.iter().filter_map(|a| a.size).sum();
    AppsInventory {
        apps: out,
        sum_app_bytes,
        folder_total_bytes: None,
        utilities_bytes: 0,
        unaccounted_bytes: 0,
        other_bytes: 0,
        permission_denied: false,
    }
}

#[cfg(target_os = "windows")]
fn run_uninstall(_id: &str, target: UninstallTarget, _trash_cb: TrashCallback) -> (bool, String) {
    let UninstallTarget::WinCommand(raw) = target;
    let cmd = normalize_win_uninstall_cmd(&raw);
    match std::process::Command::new("cmd.exe").args(["/C", &cmd]).spawn() {
        Ok(_) => (true, "The uninstaller is open".to_string()),
        Err(_) => (false, "Could not start the uninstaller".to_string()),
    }
}

#[cfg(target_os = "linux")]
fn list_platform_apps(_progress: &CareProgressTracker) -> AppsInventory {
    let roots = [
        crate::env::home_dir().join(".local/share/applications"),
        std::path::PathBuf::from("/usr/share/applications"),
    ];
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in rd.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if !fname.ends_with(".desktop") || !seen.insert(fname.clone()) {
                continue;
            }
            let p = entry.path();
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            if let Some(app) = parse_desktop_app(&text, &p, &fname) {
                out.push(app);
            }
        }
    }
    AppsInventory {
        apps: out,
        sum_app_bytes: 0,
        folder_total_bytes: None,
        utilities_bytes: 0,
        unaccounted_bytes: 0,
        other_bytes: 0,
        permission_denied: false,
    }
}

#[cfg(target_os = "linux")]
fn parse_desktop_app(text: &str, path: &Path, fname: &str) -> Option<InstalledApp> {
    let mut name = None;
    let mut icon = None;
    let mut no_display = false;
    let mut hidden = false;
    let mut in_main = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_main = t == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        if let Some(v) = t.strip_prefix("Name=") {
            if name.is_none() && !v.trim().is_empty() {
                name = Some(v.trim().to_string());
            }
        } else if let Some(v) = t.strip_prefix("Icon=") {
            if !v.trim().is_empty() {
                icon = Some(v.trim().to_string());
            }
        } else if let Some(v) = t.strip_prefix("NoDisplay=") {
            no_display = v.trim().eq_ignore_ascii_case("true");
        } else if let Some(v) = t.strip_prefix("Hidden=") {
            hidden = v.trim().eq_ignore_ascii_case("true");
        }
    }
    if no_display || hidden {
        return None;
    }
    let name = name.unwrap_or_else(|| fname.trim_end_matches(".desktop").to_string());
    let meta = std::fs::symlink_metadata(path).ok();
    let installed_ms = meta.as_ref().map(crate::env::birthtime_ms).filter(|&v| v > 0);
    let updated_ms = meta.as_ref().map(crate::env::mtime_ms).filter(|&v| v > 0);
    Some(InstalledApp {
        id: short_id("linux", &path.to_string_lossy()),
        name,
        version: None,
        publisher: None,
        size: None,
        installed_ms,
        updated_ms,
        last_used_ms: None,
        path: Some(path.to_string_lossy().into_owned()),
        icon_path: icon,
        can_uninstall: false,
        uninstall_reason: Some("system"),
    })
}

#[cfg(target_os = "linux")]
fn run_uninstall(_id: &str, _target: UninstallTarget, _trash_cb: TrashCallback) -> (bool, String) {
    (false, "Use your system package manager to remove Linux apps".to_string())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn list_platform_apps(_progress: &CareProgressTracker) -> AppsInventory {
    AppsInventory::default()
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn run_uninstall(_id: &str, _target: UninstallTarget, _trash_cb: TrashCallback) -> (bool, String) {
    (false, "Uninstalling is not supported on this OS".to_string())
}

#[derive(Clone, Debug)]
pub struct AppRemovalItem {
    pub path: String,
    pub kind: &'static str, // "bundle" | "cache" | "state" | "personal" | "launch-agent"
    pub size: u64,
    pub selected_by_default: bool,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct ConfigReference {
    pub file: String,
    pub line_number: usize,
    pub snippet: String,
}

#[derive(Clone, Debug)]
pub struct AppRemovalPlan {
    pub app_id: String,
    pub app_name: String,
    pub is_running: bool,
    pub items: Vec<AppRemovalItem>,
    pub config_refs: Vec<ConfigReference>,
    pub package_manager_cmd: Option<String>,
}

const HELD_BACK_DATA_TOKENS: &[&str] = &[
    "com.spotify.client",
    "com.raycast.macos",
    "mullvadbrowser",
    "buzz",
    "com.isaacmarovitz.whisky",
    "com.utmapp.utm",
    "crossover",
    "virtualbuddy",
    "openemu",
    "dolphin",
    "pcsx2",
    "retroarch",
    "prismlauncher",
    "minecraft",
    "google/chrome",
    "bravesoftware",
    "microsoft edge",
    "com.operasoftware.opera",
    "chromium",
    "vivaldi",
    "arc",
    "firefox",
    "zen",
    "orion",
    "group containers",
];

pub fn is_held_back_app_data(path: &str) -> bool {
    let low = path.to_ascii_lowercase().replace('\\', "/");
    HELD_BACK_DATA_TOKENS.iter().any(|tok| low.contains(tok))
}

fn find_config_refs(needle: &str) -> Vec<ConfigReference> {
    let mut out = Vec::new();
    let n_low = needle.trim().to_ascii_lowercase();
    if n_low.len() < 3 {
        return out;
    }
    let home = crate::env::home_dir();
    let files = [
        home.join(".zshrc"),
        home.join(".bashrc"),
        home.join(".zprofile"),
        home.join(".profile"),
    ];
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        for (idx, line) in text.lines().enumerate() {
            if line.to_ascii_lowercase().contains(&n_low) {
                let snippet: String = line.trim().chars().take(120).collect();
                out.push(ConfigReference {
                    file: f.to_string_lossy().into_owned(),
                    line_number: idx + 1,
                    snippet,
                });
                if out.len() >= 12 {
                    return out;
                }
            }
        }
    }
    out
}

pub fn inspect_app_removal(id: &str) -> Option<AppRemovalPlan> {
    let target = uninstall_map().lock().ok().and_then(|m| m.get(id).cloned())?;
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut items = Vec::new();
    #[allow(unused_mut, unused_assignments)]
    let mut app_name = id.to_string();
    #[allow(unused_mut, unused_assignments)]
    let mut pkg_cmd = None;
    let is_running = false;

    #[cfg(target_os = "macos")]
    {
        let UninstallTarget::MacBundle(ref app_path_str) = target;
        let app_path = Path::new(app_path_str);
        app_name = app_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| id.to_string());
        items.push(AppRemovalItem {
            path: app_path_str.clone(),
            kind: "bundle",
            size: std::fs::symlink_metadata(app_path).map(|m| m.len()).unwrap_or(0),
            selected_by_default: true,
            reason: "Application bundle".to_string(),
        });
        let plist = app_path.join("Contents/Info.plist");
        let bundle_id = crate::system::plist::read_plist_keys(&plist, &["CFBundleIdentifier"])
            .and_then(|d| crate::system::plist::get_str(&d, "CFBundleIdentifier"));
        if let Some(bid) = bundle_id {
            let home = crate::env::home_dir();
            let lib = home.join("Library");
            let candidates = [
                (lib.join("Caches").join(&bid), "cache", "App cache"),
                (lib.join("Preferences").join(format!("{bid}.plist")), "state", "App preferences"),
                (lib.join("Saved Application State").join(format!("{bid}.savedState")), "state", "Saved window state"),
                (lib.join("WebKit").join(&bid), "state", "WebKit storage"),
                (lib.join("HTTPStorages").join(&bid), "state", "HTTP storage"),
                (lib.join("Containers").join(&bid), "state", "App container"),
                (lib.join("Application Support").join(&app_name), "personal", "Application Support data"),
            ];
            for (p, kind, reason) in candidates {
                if p.exists() {
                    let ps = p.to_string_lossy().into_owned();
                    let held_back = kind == "personal" || is_held_back_app_data(&ps);
                    items.push(AppRemovalItem {
                        path: ps,
                        kind,
                        size: std::fs::symlink_metadata(&p).map(|m| m.len()).unwrap_or(0),
                        selected_by_default: !held_back,
                        reason: if held_back {
                            format!("{reason} (kept by default)")
                        } else {
                            reason.to_string()
                        },
                    });
                }
            }
        }
        let _ = &mut pkg_cmd;
    }

    #[cfg(target_os = "windows")]
    {
        let UninstallTarget::WinCommand(ref cmd) = target;
        let _ = cmd;
        let home = crate::env::home_dir();
        let _ = &home;
        pkg_cmd = None;
    }

    #[cfg(target_os = "linux")]
    {
        let _ = &target;
        pkg_cmd = Some("Use your distribution package manager or Flatpak to uninstall system apps".to_string());
    }

    let config_refs = find_config_refs(&app_name);
    Some(AppRemovalPlan {
        app_id: id.to_string(),
        app_name,
        is_running,
        items,
        config_refs,
        package_manager_cmd: pkg_cmd,
    })
}

pub fn uninstall_app_with_plan(
    id: &str,
    approved_paths: &[String],
    trash_cb: TrashCallback,
) -> (bool, String) {
    let Some(plan) = inspect_app_removal(id) else {
        return uninstall_app(id, trash_cb);
    };
    let Some(_guard) = MutationGuard::try_acquire() else {
        return (false, "Another system action is already running".to_string());
    };
    let allowed: std::collections::HashSet<&str> = plan.items.iter().map(|i| i.path.as_str()).collect();
    let started = crate::env::now_ms();
    let mut removed = 0u64;
    let mut failed = 0u64;
    let mut freed = 0u64;
    let home = crate::env::home_dir();

    for p_str in approved_paths {
        if !allowed.contains(p_str.as_str()) {
            failed += 1;
            continue;
        }
        let p = Path::new(p_str);
        #[cfg(target_os = "macos")]
        let safe = is_allowed_mac_app_path(p_str) || crate::platform::is_safe_leftover_target(p, &home);
        #[cfg(not(target_os = "macos"))]
        let safe = crate::platform::is_safe_leftover_target(p, &home);
        if !safe {
            failed += 1;
            continue;
        }
        let sz = std::fs::symlink_metadata(p).map(|m| m.len()).unwrap_or(0);
        match crate::platform::trash::move_to_trash(p, trash_cb) {
            crate::platform::trash::TrashOutcome::Ok => {
                freed = freed.saturating_add(sz);
                removed += 1;
            }
            crate::platform::trash::TrashOutcome::Gone => {}
            _ => failed += 1,
        }
    }

    crate::cleaner::history::record_operation(
        "uninstall",
        started,
        freed,
        removed,
        failed,
        0,
        &format!("Removed {removed} item(s) for {}", plan.app_name),
    );
    (removed > 0 || failed == 0, format!("Moved {removed} item(s) to Trash ({failed} failed)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_app_uninstall_guard_blocks_system() {
        assert!(is_allowed_mac_app_path("/Applications/Demo.app"));
        assert!(!is_allowed_mac_app_path("/System/Applications/Safari.app"));
        assert!(!is_allowed_mac_app_path("/Applications/NotAnApp"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn win_install_date_parser_validates_format() {
        assert_eq!(parse_win_install_date_ms("19700101"), Some(0));
        assert!(parse_win_install_date_ms("20240615").is_some());
        assert_eq!(parse_win_install_date_ms("20241301"), None);
        assert_eq!(parse_win_install_date_ms("bad"), None);
    }

    #[test]
    fn short_id_is_deterministic() {
        assert_eq!(short_id("mac", "/Applications/Foo.app"), short_id("mac", "/Applications/Foo.app"));
        assert_ne!(short_id("mac", "/Applications/A.app"), short_id("mac", "/Applications/B.app"));
    }

    #[test]
    fn high_value_app_data_is_held_back_by_default() {
        assert!(is_held_back_app_data("/Users/a/Library/Caches/com.spotify.client/Data"));
        assert!(is_held_back_app_data("/Users/a/Library/Application Support/Google/Chrome"));
        assert!(is_held_back_app_data("/Users/a/Library/Group Containers/UBF8T346G9.Office"));
        assert!(!is_held_back_app_data("/Users/a/Library/Caches/com.example.TempApp"));
    }
}
