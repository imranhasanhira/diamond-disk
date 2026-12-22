//! Zero-dependency cross-platform environment, known folders, path utilities,
//! fixed-drive classification, cloud-placeholder detection, and bounded subprocess runner.

use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::platform::{list_volumes, MEDIA_HDD, MEDIA_SSD};

pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;
pub const OLD_DOWNLOAD_MS: u64 = 90 * DAY_MS;

/// Returns the user's home directory, if available.
pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(p) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return PathBuf::from(p);
        }
        let drive = std::env::var_os("HOMEDRIVE").unwrap_or_default();
        let path = std::env::var_os("HOMEPATH").unwrap_or_default();
        if !drive.is_empty() && !path.is_empty() {
            let mut combined = drive;
            combined.push(path);
            return PathBuf::from(combined);
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(p) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(p);
        }
    }
    PathBuf::from(if cfg!(windows) { r"C:\" } else { "/" })
}

/// Windows `%LOCALAPPDATA%` with safe fallback under home.
pub fn local_app_data() -> PathBuf {
    if let Some(p) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    home_dir().join("AppData").join("Local")
}

/// Windows `%APPDATA%` with safe fallback under home.
pub fn roaming_app_data() -> PathBuf {
    if let Some(p) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    home_dir().join("AppData").join("Roaming")
}

/// Standard user folders honoring XDG on Linux and environment overrides.
#[derive(Clone, Debug)]
pub struct KnownFolders {
    pub desktop: PathBuf,
    pub documents: PathBuf,
    pub downloads: PathBuf,
    pub pictures: PathBuf,
    pub videos: PathBuf,
    pub music: PathBuf,
}

impl KnownFolders {
    pub fn all(&self) -> [&Path; 6] {
        [
            &self.desktop,
            &self.documents,
            &self.downloads,
            &self.pictures,
            &self.videos,
            &self.music,
        ]
    }
}

#[cfg(target_os = "linux")]
fn xdg_dir(key: &str, home: &Path, fallback: &str) -> PathBuf {
    let cfg = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let file = cfg.join("user-dirs.dirs");
    if let Ok(content) = std::fs::read_to_string(file) {
        let prefix = format!("{key}=");
        for line in content.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix(&prefix) {
                let val = rest.trim().trim_matches('"');
                if !val.is_empty() {
                    let expanded = if let Some(sub) = val.strip_prefix("$HOME/") {
                        home.join(sub)
                    } else if val == "$HOME" {
                        home.to_path_buf()
                    } else {
                        PathBuf::from(val)
                    };
                    if expanded.is_absolute() {
                        return expanded;
                    }
                }
            }
        }
    }
    home.join(fallback)
}

pub fn known_folders() -> KnownFolders {
    let home = home_dir();
    #[cfg(target_os = "linux")]
    {
        KnownFolders {
            desktop: xdg_dir("XDG_DESKTOP_DIR", &home, "Desktop"),
            documents: xdg_dir("XDG_DOCUMENTS_DIR", &home, "Documents"),
            downloads: xdg_dir("XDG_DOWNLOAD_DIR", &home, "Downloads"),
            pictures: xdg_dir("XDG_PICTURES_DIR", &home, "Pictures"),
            videos: xdg_dir("XDG_VIDEOS_DIR", &home, "Videos"),
            music: xdg_dir("XDG_MUSIC_DIR", &home, "Music"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        KnownFolders {
            desktop: home.join("Desktop"),
            documents: home.join("Documents"),
            downloads: home.join("Downloads"),
            pictures: home.join("Pictures"),
            videos: home.join("Movies"),
            music: home.join("Music"),
        }
    }
    #[cfg(windows)]
    {
        KnownFolders {
            desktop: home.join("Desktop"),
            documents: home.join("Documents"),
            downloads: home.join("Downloads"),
            pictures: home.join("Pictures"),
            videos: home.join("Videos"),
            music: home.join("Music"),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        KnownFolders {
            desktop: home.join("Desktop"),
            documents: home.join("Documents"),
            downloads: home.join("Downloads"),
            pictures: home.join("Pictures"),
            videos: home.join("Videos"),
            music: home.join("Music"),
        }
    }
}

/// Validates that a temp path looks like a real temp directory and never a root, home, or known user folder.
pub fn validate_temp_dir(candidate: &Path, fallback: &Path, home: &Path, known: &KnownFolders) -> PathBuf {
    if same_path(candidate, fallback) {
        return candidate.to_path_buf();
    }
    if is_root_path(candidate) || same_path(candidate, home) || is_inside(candidate, home) {
        return fallback.to_path_buf();
    }
    for k in known.all() {
        if same_path(candidate, k) || is_inside(candidate, k) || is_inside(k, candidate) {
            return fallback.to_path_buf();
        }
    }
    if cfg!(windows) {
        let local = local_app_data();
        if is_inside(home, candidate) && !is_inside(&local, candidate) {
            return fallback.to_path_buf();
        }
    }
    let name = candidate
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name == "tmp" || name == "temp" || name == "t" {
        candidate.to_path_buf()
    } else {
        fallback.to_path_buf()
    }
}

pub fn user_temp_dir() -> PathBuf {
    let home = home_dir();
    let known = known_folders();
    let fallback = if cfg!(windows) {
        local_app_data().join("Temp")
    } else {
        PathBuf::from("/tmp")
    };
    let cand = std::env::temp_dir();
    validate_temp_dir(&cand, &fallback, &home, &known)
}

/// Normalizes lexical path separators and `.` / `..` segments without touching the filesystem.
pub fn normalize_lexical(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    let s = strip_win_extended_prefix(&s);
    let mut out = PathBuf::new();
    for comp in Path::new(s).components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// Strips Windows extended-length local drive prefix `\\?\C:\` -> `C:\`.
/// Leaves `\\?\UNC\...` and `\\.\...` intact so callers still reject them.
pub fn strip_win_extended_prefix(s: &str) -> &str {
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
            return rest;
        }
    }
    s
}

/// True if path is a filesystem root (`/` or `C:\`).
pub fn is_root_path(path: &Path) -> bool {
    let s = strip_win_extended_prefix(&path.to_string_lossy()).replace('/', if cfg!(windows) { "\\" } else { "/" });
    if cfg!(windows) {
        let trimmed = s.trim_end_matches('\\');
        return trimmed.len() == 2 && trimmed.as_bytes()[0].is_ascii_alphabetic() && trimmed.as_bytes()[1] == b':';
    }
    s == "/" || s.is_empty()
}

fn norm_key(path: &Path) -> String {
    let n = normalize_lexical(path).to_string_lossy().into_owned();
    let trimmed = if n.len() > 1 {
        n.trim_end_matches(['/', '\\']).to_string()
    } else {
        n
    };
    if cfg!(any(windows, target_os = "macos")) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed
    }
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    norm_key(a) == norm_key(b)
}

/// True when `child` is strictly inside `parent` (lexical comparison).
pub fn is_inside(parent: &Path, child: &Path) -> bool {
    let p = norm_key(parent);
    let c = norm_key(child);
    if p.is_empty() || c.is_empty() || p == c {
        return false;
    }
    if p == "/" {
        return c.starts_with('/');
    }
    if cfg!(windows) {
        let p_root = p.len() == 2 && p.as_bytes()[1] == b':';
        if p_root {
            return c.starts_with(&format!("{p}\\"));
        }
        return c.starts_with(&format!("{p}\\")) || c.starts_with(&format!("{p}/"));
    }
    c.starts_with(&format!("{p}/"))
}

/// Checks if a path is an existing directory and NOT a symlink or reparse point.
pub fn is_real_dir(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => meta.is_dir() && !meta.file_type().is_symlink(),
        Err(_) => false,
    }
}

/// Display path replacing home directory prefix with `~` to hide the account name.
pub fn display_path(path: &Path) -> String {
    let home = home_dir();
    let p_str = path.to_string_lossy();
    let h_str = home.to_string_lossy();
    if same_path(path, &home) {
        return "~".to_string();
    }
    if is_inside(&home, path) {
        let h_len = h_str.trim_end_matches(['/', '\\']).len();
        if p_str.len() > h_len {
            return format!("~{}", &p_str[h_len..]);
        }
    }
    p_str.into_owned()
}

/// System mount root (`/` on Unix, `C:\` fallback on Windows).
pub fn system_mount() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(d) = std::env::var_os("SystemDrive") {
            let s = d.to_string_lossy();
            if s.len() == 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':' {
                return PathBuf::from(format!("{}\\", s.to_ascii_uppercase()));
            }
        }
        return PathBuf::from(r"C:\");
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/")
    }
}

/// Returns fixed, writable, non-system local data drive mounts.
/// Filters out network, removable, optical, virtual, disk images (macOS `.dmg`), and Time Machine drives.
pub fn data_drive_mounts() -> Vec<PathBuf> {
    let sys = system_mount();
    let home = home_dir();

    #[cfg(target_os = "macos")]
    let dmg_mounts: Vec<String> = {
        let mut set = Vec::new();
        if let Ok(out) = run_command_timeout("/usr/bin/hdiutil", &["info"], Duration::from_secs(5), 512 * 1024) {
            for line in out.lines() {
                if let Some(idx) = line.rfind('\t') {
                    let tail = line[idx + 1..].trim();
                    if tail.starts_with("/Volumes/") {
                        set.push(tail.to_string());
                    }
                }
            }
        }
        set
    };

    let mut out = Vec::new();
    for v in list_volumes() {
        if v.read_only || (v.media_class != MEDIA_SSD && v.media_class != MEDIA_HDD) {
            continue;
        }
        let mount = PathBuf::from(&v.mount_path);
        if same_path(&mount, &sys) || same_path(&mount, &home) || is_inside(&mount, &home) {
            continue;
        }
        #[cfg(target_os = "macos")]
        {
            if !v.mount_path.starts_with("/Volumes/") {
                continue;
            }
            if dmg_mounts.iter().any(|m| m == &v.mount_path) {
                continue;
            }
            let lower = v.display_name.to_ascii_lowercase();
            if lower.contains("time machine") || lower.starts_with("backups of ") || mount.join("Backups.backupdb").exists() {
                continue;
            }
            if !is_real_dir(&mount) {
                continue;
            }
        }
        #[cfg(windows)]
        {
            if let Ok(real) = std::fs::canonicalize(&mount) {
                if !same_path(&real, &mount) {
                    continue; // SUBST virtual drive
                }
            }
        }
        out.push(mount);
    }
    out
}

/// Returns true if the file is an un-materialized cloud placeholder (avoid downloading on read/hash).
pub fn is_cloud_placeholder(meta: &std::fs::Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::MetadataExt;
        meta.len() > 0 && meta.blocks() == 0
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const CLOUD_ATTRS: u32 = 0x1000 | 0x40000 | 0x400000; // OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS
        (meta.file_attributes() & CLOUD_ATTRS) != 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = meta;
        false
    }
}

/// Runs an external program directly (no shell) with a hard wall-clock timeout and stdout byte cap.
/// Kills and reaps hung children so OS tools can never wedge a worker thread.
pub fn run_command_timeout(
    program: &str,
    args: &[&str],
    timeout: Duration,
    max_stdout_bytes: usize,
) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn {program}: {e}"))?;

    let mut stdout = child.stdout.take();
    let deadline = Instant::now() + timeout;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];

    let reader = stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            while out.len() < max_stdout_bytes {
                match pipe.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let take = n.min(max_stdout_bytes - out.len());
                        out.extend_from_slice(&chunk[..take]);
                    }
                }
            }
            out
        })
    });

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if let Some(h) = reader {
                    buf = h.join().unwrap_or_default();
                }
                if !status.success() && buf.is_empty() {
                    return Err(format!("{program} exited with {status}"));
                }
                return Ok(String::from_utf8_lossy(&buf).into_owned());
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(h) = reader {
                        let _ = h.join();
                    }
                    return Err(format!("{program} timed out after {timeout:?}"));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("wait {program}: {e}"));
            }
        }
    }
}

/// Returns file modification time in epoch milliseconds (0 if unavailable).
pub fn mtime_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Returns file access time in epoch milliseconds (0 if unavailable).
pub fn atime_ms(meta: &std::fs::Metadata) -> u64 {
    meta.accessed()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Returns file creation/birth time in epoch milliseconds (0 if unavailable).
pub fn birthtime_ms(meta: &std::fs::Metadata) -> u64 {
    meta.created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Current wall-clock epoch milliseconds.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_rejects_sibling_prefix_and_self() {
        assert!(is_inside(Path::new("/Users/alice"), Path::new("/Users/alice/Downloads")));
        assert!(!is_inside(Path::new("/Users/alice"), Path::new("/Users/alice")));
        assert!(!is_inside(Path::new("/Users/alice"), Path::new("/Users/alice2/Downloads")));
    }

    #[test]
    fn display_path_redacts_home() {
        let home = home_dir();
        let child = home.join("Downloads").join("file.zip");
        assert!(display_path(&child).starts_with('~'));
        assert_eq!(display_path(&home), "~");
    }

    #[test]
    fn validate_temp_dir_rejects_home_and_known_folders() {
        let home = PathBuf::from("/Users/alice");
        let fallback = PathBuf::from("/tmp");
        let known = KnownFolders {
            desktop: home.join("Desktop"),
            documents: home.join("Documents"),
            downloads: home.join("Downloads"),
            pictures: home.join("Pictures"),
            videos: home.join("Movies"),
            music: home.join("Music"),
        };
        assert_eq!(validate_temp_dir(&home, &fallback, &home, &known), fallback);
        assert_eq!(validate_temp_dir(&home.join("Documents/tmp"), &fallback, &home, &known), fallback);
        assert_eq!(validate_temp_dir(Path::new("/var/tmp"), &fallback, &home, &known), PathBuf::from("/var/tmp"));
    }

    #[test]
    fn run_command_timeout_kills_slow_process() {
        #[cfg(unix)]
        {
            let start = Instant::now();
            let res = run_command_timeout("/bin/sleep", &["5"], Duration::from_millis(80), 1024);
            assert!(res.is_err());
            assert!(start.elapsed() < Duration::from_secs(2));
        }
    }
}
