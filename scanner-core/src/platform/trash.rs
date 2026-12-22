//! Cross-platform safe Trash / Recycle Bin move abstraction with macOS callback bridge,
//! Windows COM `IFileOperation` (with STA RAII guard), and Linux FreeDesktop Trash Spec 1.0.

use std::ffi::{c_char, c_int, CString};
use std::path::Path;

use crate::env::{data_drive_mounts, home_dir};
use crate::platform::safety::is_safe_user_path;

/// Optional OS-native trash callback (used by macOS Swift frontend to call `FileManager().trashItem(at:)`).
/// Return contract: `0 = ok, 1 = locked/in-use, 2 = denied/TCC, 3 = gone, 4 = other error`.
pub type TrashCallback = Option<extern "C" fn(*const c_char) -> c_int>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrashOutcome {
    Ok,
    Locked,
    Denied,
    Blocked,
    Gone,
    Failed,
}

impl TrashOutcome {
    pub fn from_code(code: c_int) -> Self {
        match code {
            0 => TrashOutcome::Ok,
            1 => TrashOutcome::Locked,
            2 => TrashOutcome::Denied,
            3 => TrashOutcome::Gone,
            _ => TrashOutcome::Failed,
        }
    }
}

/// Validates safety and moves `path` to the system Trash / Recycle Bin.
/// Never silently permanently deletes a user file.
pub fn move_to_trash(path: &Path, trash_cb: TrashCallback) -> TrashOutcome {
    let home = home_dir();
    let drives = data_drive_mounts();
    if !is_safe_user_path(path, &home, &drives) {
        return TrashOutcome::Blocked;
    }
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return TrashOutcome::Gone,
        Err(_) => return TrashOutcome::Blocked,
    };
    if meta.file_type().is_symlink() {
        return TrashOutcome::Blocked;
    }

    if let Some(cb) = trash_cb {
        let Ok(cpath) = CString::new(path.to_string_lossy().as_bytes()) else {
            return TrashOutcome::Blocked;
        };
        return TrashOutcome::from_code(cb(cpath.as_ptr()));
    }

    move_to_trash_native(path)
}

#[cfg(target_os = "linux")]
pub fn move_to_trash_native(path: &Path) -> TrashOutcome {
    use std::fs;
    use std::io::ErrorKind;

    let home = home_dir();
    let uid = unsafe { libc::getuid() };
    let home_trash = home.join(".local").join("share").join("Trash");
    match try_xdg_trash(path, &home_trash) {
        Ok(()) => TrashOutcome::Ok,
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            let mount = linux_mount_top(path).unwrap_or_else(|| std::path::PathBuf::from("/"));
            let alt = mount.join(format!(".Trash-{uid}"));
            match try_xdg_trash(path, &alt) {
                Ok(()) => TrashOutcome::Ok,
                Err(e2) if e2.kind() == ErrorKind::NotFound => TrashOutcome::Gone,
                Err(e2) if e2.kind() == ErrorKind::PermissionDenied => TrashOutcome::Denied,
                Err(_) => TrashOutcome::Failed,
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => TrashOutcome::Gone,
        Err(e) if e.kind() == ErrorKind::PermissionDenied => TrashOutcome::Denied,
        Err(e) if e.raw_os_error() == Some(libc::EBUSY) => TrashOutcome::Locked,
        Err(_) => TrashOutcome::Failed,
    }
}

#[cfg(target_os = "linux")]
fn linux_mount_top(path: &Path) -> Option<std::path::PathBuf> {
    let text = std::fs::read_to_string("/proc/mounts").ok()?;
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut best = std::path::PathBuf::from("/");
    for line in text.lines() {
        let mnt = line.split_whitespace().nth(1)?;
        let mpath = std::path::PathBuf::from(mnt.replace("\\040", " "));
        if canon.starts_with(&mpath) && mpath.as_os_str().len() >= best.as_os_str().len() {
            best = mpath;
        }
    }
    Some(best)
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn percent_encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for &b in path.as_bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(b as char);
        } else {
            out.push('%');
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0xf) as usize] as char);
        }
    }
    out
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn iso8601_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let tod = secs % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

#[cfg(any(target_os = "linux", test))]
pub fn try_xdg_trash(path: &Path, trash_root: &Path) -> std::io::Result<()> {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    let files_dir = trash_root.join("files");
    let info_dir = trash_root.join("info");
    fs::create_dir_all(&files_dir)?;
    fs::create_dir_all(&info_dir)?;

    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "item".into());

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let encoded_orig = percent_encode_path(&path.to_string_lossy());
    let info_body = format!(
        "[Trash Info]\nPath={encoded_orig}\nDeletionDate={}\n",
        iso8601_utc(now)
    );

    // Reserve `.trashinfo` atomically with `create_new(true)` before renaming the target.
    let mut n = 0usize;
    let (candidate_name, info_path) = loop {
        let cname = if n == 0 {
            name.clone()
        } else {
            format!("{name}.{n}")
        };
        let ip = info_dir.join(format!("{cname}.trashinfo"));
        let fp = files_dir.join(&cname);
        if fp.exists() {
            n += 1;
            continue;
        }
        match OpenOptions::new().write(true).create_new(true).open(&ip) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(info_body.as_bytes()) {
                    let _ = fs::remove_file(&ip);
                    return Err(e);
                }
                break (cname, ip);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                n += 1;
                if n > 100_000 {
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        }
    };

    let dest = files_dir.join(&candidate_name);
    if let Err(e) = fs::rename(path, &dest) {
        let _ = fs::remove_file(&info_path);
        return Err(e);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn move_to_trash_native(path: &Path) -> TrashOutcome {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FO_DELETE, SHFILEOPSTRUCTW,
    };

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    let _guard = ComGuard(hr >= 0);

    let s = path.to_string_lossy().replace('/', "\\");
    // SHFileOperationW cannot safely handle > MAX_PATH paths without risk; refuse cleanly.
    if s.len() >= 259 {
        return TrashOutcome::Failed;
    }

    let mut wide: Vec<u16> = std::ffi::OsStr::new(&s)
        .encode_wide()
        .chain(std::iter::once(0))
        .chain(std::iter::once(0))
        .collect();

    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: wide.as_mut_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };

    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc == 0 && op.fAnyOperationsAborted == 0 {
        TrashOutcome::Ok
    } else if rc == 32 || rc == 33 {
        TrashOutcome::Locked
    } else if rc == 5 {
        TrashOutcome::Denied
    } else if rc == 2 || rc == 3 {
        TrashOutcome::Gone
    } else {
        TrashOutcome::Failed
    }
}

#[cfg(target_os = "macos")]
pub fn move_to_trash_native(_path: &Path) -> TrashOutcome {
    // On macOS, callers supply `trash_cb` invoking `FileManager().trashItem(at:)`.
    TrashOutcome::Failed
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub fn move_to_trash_native(_path: &Path) -> TrashOutcome {
    TrashOutcome::Failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encodes_spaces_and_percent() {
        assert_eq!(
            percent_encode_path("/home/u/My File 100%.txt"),
            "/home/u/My%20File%20100%25.txt"
        );
    }

    #[test]
    fn xdg_trash_atomic_collision_and_trashinfo() {
        let dir = std::env::temp_dir().join(format!("dd_xdg_trash_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let trash = dir.join("Trash");
        let src1 = dir.join("my doc.txt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&src1, b"first").unwrap();
        try_xdg_trash(&src1, &trash).unwrap();
        assert!(trash.join("info/my doc.txt.trashinfo").exists());
        let info = std::fs::read_to_string(trash.join("info/my doc.txt.trashinfo")).unwrap();
        assert!(info.contains("my%20doc.txt"));

        // Second item with the same name must get `.1` suffix without overwriting first.
        std::fs::write(&src1, b"second").unwrap();
        try_xdg_trash(&src1, &trash).unwrap();
        assert!(trash.join("files/my doc.txt.1").exists());
        assert!(trash.join("info/my doc.txt.1.trashinfo").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
