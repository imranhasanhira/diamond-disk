//! Symlink/junction-safe hard blocks, soft warnings, user-data guards, and cache containment checks,
//! shared by every frontend via FFI.

use std::path::{Path, PathBuf};

use crate::env::{is_inside, is_root_path, known_folders, normalize_lexical, same_path, strip_win_extended_prefix};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafetyVerdict {
    Safe,
    SoftWarning,
    HardBlocked,
}

const FLAG_SYMLINK: u16 = 1 << 2;
const FLAG_SIP: u16 = 1 << 5;
const FLAG_VIRTUAL: u16 = 1 << 7;

const PROTECTED_TOP_USER: &[&str] = &[
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "videos",
    "movies",
    "music",
    "appdata",
    "library",
    "applications",
    "onedrive",
    "icloud drive",
    "iclouddrive",
    "dropbox",
    "google drive",
    "creative cloud files",
    "public",
    "favorites",
    "contacts",
    "links",
    "saved games",
    "searches",
    "3d objects",
    ".trash",
    ".local",
    ".config",
];

const SECRET_DIRS_UNIX: &[&str] = &[".ssh", ".gnupg", "Library/Keychains"];
const SECRET_DIRS_WIN: &[&str] = &[
    r"AppData\Roaming\Microsoft\Protect",
    r"AppData\Roaming\Microsoft\Credentials",
    r"AppData\Local\Microsoft\Credentials",
];

const DRIVE_PROTECTED_TOP_WIN: &[&str] = &[
    "windows",
    "windows.old",
    "program files",
    "program files (x86)",
    "programdata",
    "recovery",
    "boot",
    "efi",
    "system volume information",
    "users",
    "documents and settings",
    "perflogs",
    "config.msi",
    "msocache",
    "windowsapps",
    "wpsystem",
    "xboxgames",
    "onedrivetemp",
    "bootmgr",
    "bootnxt",
    "bootsect.bak",
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
    "dumpstack.log",
    "dumpstack.log.tmp",
    "desktop.ini",
    "autorun.inf",
];

const DRIVE_PROTECTED_TOP_UNIX: &[&str] = &[
    "system",
    "library",
    "applications",
    "users",
    "private",
    "backups.backupdb",
    "cores",
    "usr",
    "bin",
    "sbin",
    "etc",
    "var",
    "opt",
];

/// Evaluates whether `path` may be moved to Trash / Recycle Bin.
pub fn evaluate_safety(path: &str, flags: u16, is_read_only: bool, is_ejected: bool) -> SafetyVerdict {
    if is_ejected || is_read_only {
        return SafetyVerdict::HardBlocked;
    }
    if (flags & FLAG_VIRTUAL) != 0 || (flags & FLAG_SIP) != 0 {
        return SafetyVerdict::HardBlocked;
    }
    let is_symlink = (flags & FLAG_SYMLINK) != 0;
    if has_disallowed_lexical_pattern(path) {
        return SafetyVerdict::HardBlocked;
    }
    let canonical = canonicalize(path, is_symlink);
    if has_disallowed_lexical_pattern(&canonical) || is_hard_blocked(&canonical) {
        return SafetyVerdict::HardBlocked;
    }
    if is_secret_path(&canonical) {
        return SafetyVerdict::HardBlocked;
    }
    if is_soft_warning(&canonical) {
        return SafetyVerdict::SoftWarning;
    }
    SafetyVerdict::Safe
}

/// Checks for UNC paths, device namespaces (`\\.\`), Windows ADS (second `:`), or trailing dots/spaces.
pub fn has_disallowed_lexical_pattern(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 4096 || raw.contains('\0') {
        return true;
    }
    let s = strip_win_extended_prefix(raw);
    if s.starts_with(r"\\.\") || s.starts_with(r"\\?\UNC\") || s.starts_with("//./") {
        return true;
    }
    // Plain UNC `\\server\share`
    if (s.starts_with(r"\\") && !s.starts_with(r"\\?\")) || (s.starts_with("//") && !s.starts_with("///")) {
        return true;
    }
    // Windows drive-letter checks (ADS / trailing dots or spaces)
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        if s[2..].contains(':') {
            return true; // Alternate Data Stream
        }
        for seg in s[2..].split(['\\', '/']) {
            if !seg.is_empty() && (seg.ends_with('.') || seg.ends_with(' ')) {
                // Allow pure "." and ".." only if normalized later; block "Windows." / "Users "
                if seg != "." && seg != ".." {
                    return true;
                }
            }
        }
    }
    false
}

/// Lexical + canonical guard for user-owned files targeted for Trash / Recycle Bin.
/// Allows only paths strictly inside `home` (outside OS/protected-top/secret dirs)
/// or strictly inside a fixed non-system data drive (outside OS/metadata/cloud roots).
pub fn is_safe_user_path(path: &Path, home: &Path, data_drives: &[PathBuf]) -> bool {
    let raw = path.to_string_lossy();
    if has_disallowed_lexical_pattern(&raw) || !path.is_absolute() {
        return false;
    }
    let abs = normalize_lexical(path);
    if is_root_path(&abs) {
        return false;
    }
    if is_safe_home_path(&abs, home) {
        return true;
    }
    data_drives.iter().any(|m| {
        !same_path(home, m)
            && !is_inside(home, m)
            && !is_inside(m, home)
            && is_safe_drive_path(&raw, &abs, m)
    })
}

/// Verifies `target` is a non-symlink strictly contained inside `root`, even after `realpath`.
pub fn is_safe_cache_target(target: &Path, root: &Path) -> bool {
    let raw_t = target.to_string_lossy();
    if has_disallowed_lexical_pattern(&raw_t) {
        return false;
    }
    let Ok(st) = std::fs::symlink_metadata(target) else {
        return false;
    };
    if st.file_type().is_symlink() || !is_inside(root, target) {
        return false;
    }
    let Ok(real_root) = std::fs::canonicalize(root) else {
        return false;
    };
    let Ok(real_target) = std::fs::canonicalize(target) else {
        return false;
    };
    let real_root_n = normalize_lexical(&real_root);
    let real_target_n = normalize_lexical(&real_target);
    if is_secret_path(&real_target_n.to_string_lossy()) {
        return false;
    }
    is_inside(&real_root_n, &real_target_n)
}

/// Validates that `target` is a direct, non-symlink child of an allowed leftover or migration root.
/// Rejects symlinks, secret directories, hard-blocked OS roots, and the root containers themselves.
pub fn is_safe_leftover_target(target: &Path, home: &Path) -> bool {
    let raw = target.to_string_lossy();
    if has_disallowed_lexical_pattern(&raw) || !target.is_absolute() {
        return false;
    }
    let abs = normalize_lexical(target);
    let abs_str = abs.to_string_lossy();
    if is_root_path(&abs) || is_hard_blocked(&abs_str) || is_secret_path(&abs_str) {
        return false;
    }
    // Reject symlinks directly.
    if let Ok(st) = std::fs::symlink_metadata(&abs) {
        if st.file_type().is_symlink() {
            return false;
        }
    }
    let Some(parent) = abs.parent() else {
        return false;
    };
    #[cfg(target_os = "macos")]
    {
        let lib = home.join("Library");
        let allowed_parents = [
            lib.join("Application Support"),
            lib.join("Containers"),
            lib.join("Group Containers"),
            lib.join("Saved Application State"),
        ];
        if allowed_parents.iter().any(|root| same_path(parent, root)) {
            return true;
        }
        if same_path(parent, Path::new("/Users/Deleted Users")) {
            return true;
        }
        if same_path(parent, Path::new("/")) {
            if let Some(name) = abs.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()) {
                return name.starts_with("previous system") || name.starts_with("recovered items");
            }
        }
        false
    }
    #[cfg(target_os = "linux")]
    {
        let allowed_parents = [home.join(".local/share"), home.join(".config")];
        if allowed_parents.iter().any(|root| same_path(parent, root)) {
            if let Some(name) = abs.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()) {
                if matches!(
                    name.as_str(),
                    "trash" | "applications" | "icons" | "fonts" | "themes" | "systemd"
                        | "dbus" | "dbus-1" | "pulse" | "pipewire" | "keyrings" | "mime"
                        | "flatpak" | "gvfs-metadata" | "dconf" | "autostart"
                ) || name.starts_with("gtk-")
                    || name.starts_with("qt")
                    || name.starts_with("kde")
                    || name.starts_with("gnome")
                {
                    return false;
                }
            }
            return true;
        }
        false
    }
    #[cfg(target_os = "windows")]
    {
        let allowed_parents = [
            home.join("AppData").join("Local"),
            home.join("AppData").join("Roaming"),
        ];
        if allowed_parents.iter().any(|root| same_path(parent, root)) {
            if let Some(name) = abs.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()) {
                if matches!(
                    name.as_str(),
                    "temp" | "packages" | "programs" | "connecteddevicesplatform" | "comms"
                        | "d3dscache" | "history" | "internet explorer" | "publisher" | "microsoft"
                ) {
                    return false;
                }
            }
            return true;
        }
        false
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = (parent, home);
        false
    }
}

fn is_safe_home_path(abs: &Path, home: &Path) -> bool {
    if same_path(abs, home) || !is_inside(home, abs) {
        return false;
    }
    let s = abs.to_string_lossy();
    if is_hard_blocked(&s) || is_secret_path(&s) {
        return false;
    }
    let Ok(rel) = abs.strip_prefix(home) else {
        return false;
    };
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    if parts.is_empty() {
        return false;
    }
    if parts.len() == 1 {
        let top = &parts[0];
        if PROTECTED_TOP_USER.contains(&top.as_str()) || top.starts_with("onedrive - ") {
            return false;
        }
    }
    if parts.len() == 2 && (parts[0] == "appdata" || parts[0] == "library") {
        return false;
    }
    for k in known_folders().all() {
        if same_path(abs, k) {
            return false;
        }
    }
    true
}

fn is_safe_drive_path(_raw: &str, abs: &Path, mount: &Path) -> bool {
    if !is_inside(mount, abs) {
        return false;
    }
    let Ok(rel) = abs.strip_prefix(mount) else {
        return false;
    };
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let Some(top) = parts.first() else {
        return false;
    };
    let top_low = top.to_ascii_lowercase();
    if cfg!(windows) {
        if top.starts_with('$') || DRIVE_PROTECTED_TOP_WIN.contains(&top_low.as_str()) {
            return false;
        }
    } else if top.starts_with('.') || DRIVE_PROTECTED_TOP_UNIX.contains(&top_low.as_str()) {
        return false;
    }
    if parts.len() == 1 && is_cloud_sync_name(&top_low) {
        return false;
    }
    for k in known_folders().all() {
        if same_path(abs, k) || is_inside(abs, k) {
            return false;
        }
    }
    !is_hard_blocked(&abs.to_string_lossy())
}

fn is_cloud_sync_name(lower: &str) -> bool {
    matches!(
        lower,
        "onedrive"
            | "dropbox"
            | "google drive"
            | "my drive"
            | "icloud drive"
            | "iclouddrive"
            | "creative cloud files"
            | "yandex.disk"
            | "yandexdisk"
    ) || lower.starts_with("onedrive - ")
}

fn is_secret_path(canonical: &str) -> bool {
    let home = crate::env::home_dir();
    let p = Path::new(strip_win_extended_prefix(canonical));
    for rel in SECRET_DIRS_UNIX {
        let sp = home.join(rel);
        if same_path(p, &sp) || is_inside(&sp, p) {
            return true;
        }
    }
    for rel in SECRET_DIRS_WIN {
        let sp = home.join(rel);
        if same_path(p, &sp) || is_inside(&sp, p) {
            return true;
        }
    }
    false
}

fn canonicalize(path: &str, is_symlink: bool) -> String {
    let p = Path::new(path);
    let raw = if is_symlink {
        let parent = p.parent().unwrap_or(p);
        let resolved = std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        let name = p.file_name().unwrap_or_default();
        resolved.join(name).to_string_lossy().into_owned()
    } else {
        std::fs::canonicalize(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .into_owned()
    };
    strip_win_extended_prefix(&raw).to_string()
}

fn is_hard_blocked(canonical: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        const ROOTS: &[&str] = &[
            "/",
            "/System",
            "/usr",
            "/bin",
            "/sbin",
            "/Library/Apple",
            "/private/var/vm",
            "/dev",
        ];
        if canonical == "/Applications" || canonical == "/Applications/" {
            return true;
        }
        blocked_unix(canonical, ROOTS)
    }
    #[cfg(target_os = "linux")]
    {
        const ROOTS: &[&str] = &[
            "/", "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/proc", "/sbin", "/sys",
            "/usr",
        ];
        blocked_unix(canonical, ROOTS)
    }
    #[cfg(target_os = "windows")]
    {
        let upper_owned = strip_win_extended_prefix(canonical)
            .replace('/', "\\")
            .to_ascii_uppercase();
        let upper = upper_owned.as_str();
        if upper.len() == 3 && upper.as_bytes()[1] == b':' && upper.as_bytes()[2] == b'\\' {
            return true;
        }
        if upper.len() == 2 && upper.as_bytes()[1] == b':' {
            return true;
        }
        const ROOTS: &[&str] = &[
            "C:\\WINDOWS",
            "C:\\PROGRAM FILES",
            "C:\\PROGRAM FILES (X86)",
            "C:\\PROGRAMDATA",
            "C:\\$RECYCLE.BIN",
            "C:\\SYSTEM VOLUME INFORMATION",
            "C:\\RECOVERY",
        ];
        for root in ROOTS {
            if upper == *root || upper.starts_with(&format!("{root}\\")) {
                return true;
            }
        }
        false
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = canonical;
        false
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn blocked_unix(canonical: &str, roots: &[&str]) -> bool {
    if canonical == "/" {
        return true;
    }
    for root in roots {
        if *root == "/" {
            continue;
        }
        if canonical == *root || canonical.starts_with(&format!("{root}/")) {
            return true;
        }
    }
    false
}

fn is_soft_warning(canonical: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        let home = crate::env::home_dir();
        let lib = home.join("Library");
        let p = Path::new(canonical);
        if same_path(p, &lib) || is_inside(&lib, p) {
            return true;
        }
        let lower = canonical.to_ascii_lowercase();
        lower.contains(".photoslibrary")
            || lower.contains(".imovielibrary")
            || lower.contains(".fcpbundle")
            || lower.contains(".app/")
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = canonical;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_blocks_root_and_allows_user_symlink_flag() {
        #[cfg(not(windows))]
        let root = "/";
        #[cfg(windows)]
        let root = "C:\\";
        assert_eq!(evaluate_safety(root, 0, false, false), SafetyVerdict::HardBlocked);
        assert_eq!(evaluate_safety("/tmp/dd_user_link", FLAG_SYMLINK, false, false), SafetyVerdict::Safe);
        assert_eq!(evaluate_safety("/tmp/x", 0, true, false), SafetyVerdict::HardBlocked);
    }

    #[test]
    fn blocks_windows_spoofing_and_allows_extended_local_prefix() {
        assert!(has_disallowed_lexical_pattern(r"\\server\share\file"));
        assert!(has_disallowed_lexical_pattern(r"\\.\PhysicalDrive0"));
        assert!(has_disallowed_lexical_pattern(r"\\?\UNC\server\share"));
        assert!(has_disallowed_lexical_pattern(r"C:\Temp\file.txt:hidden"));
        assert!(has_disallowed_lexical_pattern(r"C:\Windows.\System32"));
        assert!(has_disallowed_lexical_pattern(r"C:\Users "));
        assert!(!has_disallowed_lexical_pattern(r"\\?\C:\Users\alice\Downloads\file.zip"));
    }

    #[test]
    fn blocks_protected_top_and_secret_dirs() {
        let home = crate::env::home_dir();
        assert!(!is_safe_user_path(&home, &home, &[]));
        assert!(!is_safe_user_path(&home.join("Downloads"), &home, &[]));
        assert!(!is_safe_user_path(&home.join(".ssh"), &home, &[]));
        assert!(!is_safe_user_path(&home.join(".ssh/id_rsa"), &home, &[]));
        assert!(is_safe_user_path(&home.join("Downloads/old.dmg"), &home, &[]));
    }

    #[test]
    fn leftover_target_guard_only_allows_direct_children() {
        let home = crate::env::home_dir();
        #[cfg(target_os = "macos")]
        {
            assert!(!is_safe_leftover_target(&home.join("Library"), &home));
            assert!(!is_safe_leftover_target(&home.join("Library/Containers"), &home));
            assert!(!is_safe_leftover_target(&home.join("Library/Keychains/login.keychain-db"), &home));
            assert!(!is_safe_leftover_target(&home.join("Library/Containers/a/b"), &home));
            assert!(!is_safe_leftover_target(Path::new("/System/Library"), &home));
            assert!(is_safe_leftover_target(&home.join("Library/Containers/com.old.app"), &home));
            assert!(is_safe_leftover_target(&home.join("Library/Application Support/OldApp"), &home));
            assert!(is_safe_leftover_target(&home.join("Library/Group Containers/group.com.old.app"), &home));
            assert!(is_safe_leftover_target(&home.join("Library/Saved Application State/com.old.app.savedState"), &home));
            assert!(is_safe_leftover_target(Path::new("/Users/Deleted Users/olduser"), &home));
            assert!(is_safe_leftover_target(Path::new("/Previous System"), &home));
        }
        #[cfg(target_os = "linux")]
        {
            assert!(!is_safe_leftover_target(&home.join(".local/share"), &home));
            assert!(!is_safe_leftover_target(&home.join(".local/share/Trash"), &home));
            assert!(!is_safe_leftover_target(&home.join(".config/systemd"), &home));
            assert!(!is_safe_leftover_target(&home.join(".config/gtk-3.0"), &home));
            assert!(!is_safe_leftover_target(&home.join(".config/old/nested"), &home));
            assert!(is_safe_leftover_target(&home.join(".local/share/old_app"), &home));
            assert!(is_safe_leftover_target(&home.join(".config/old_app"), &home));
        }
        #[cfg(target_os = "windows")]
        {
            assert!(!is_safe_leftover_target(&home.join("AppData").join("Local"), &home));
            assert!(!is_safe_leftover_target(&home.join("AppData").join("Local").join("Temp"), &home));
            assert!(!is_safe_leftover_target(&home.join("AppData").join("Local").join("Microsoft"), &home));
            assert!(!is_safe_leftover_target(Path::new(r"C:\Windows\System32"), &home));
            assert!(is_safe_leftover_target(&home.join("AppData").join("Local").join("OldVendorApp"), &home));
        }
    }

    #[test]
    fn cache_containment_rejects_symlink_escape() {
        #[cfg(unix)]
        {
            let base = std::env::temp_dir().join(format!("dd_safety_esc_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let root = base.join("cache");
            let outside = base.join("outside");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            let secret = outside.join("keep.txt");
            std::fs::write(&secret, b"important").unwrap();
            let link = root.join("evil");
            std::os::unix::fs::symlink(&secret, &link).unwrap();
            assert!(!is_safe_cache_target(&link, &root));
            let real_child = root.join("temp.bin");
            std::fs::write(&real_child, b"ok").unwrap();
            assert!(is_safe_cache_target(&real_child, &root));
            let _ = std::fs::remove_dir_all(&base);
        }
    }
}
