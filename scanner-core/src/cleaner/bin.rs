//! Native Recycle Bin (Windows) and Trash (macOS / Linux XDG) measurement and emptying.

#[cfg(unix)]
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct BinMeasure {
    pub bytes: u64,
    pub count: u64,
    pub location: String,
    pub permission_denied: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BinEmptyResult {
    pub freed: u64,
    pub removed: u64,
    pub ok: bool,
}

pub fn measure_bin() -> BinMeasure {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            i64Size: 0,
            i64NumItems: 0,
        };
        let hr = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) };
        if hr == 0 {
            return BinMeasure {
                bytes: info.i64Size.max(0) as u64,
                count: info.i64NumItems.max(0) as u64,
                location: "Recycle Bin".to_string(),
                permission_denied: false,
            };
        }
        BinMeasure {
            location: "Recycle Bin".to_string(),
            ..Default::default()
        }
    }
    #[cfg(target_os = "macos")]
    {
        let trash = crate::env::home_dir().join(".Trash");
        measure_dir_shallow(&trash, "~/.Trash")
    }
    #[cfg(target_os = "linux")]
    {
        let trash = crate::env::home_dir().join(".local/share/Trash/files");
        measure_dir_shallow(&trash, "~/.local/share/Trash")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        BinMeasure::default()
    }
}

pub fn empty_bin() -> BinEmptyResult {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Shell::{
            SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND,
        };
        let before = measure_bin();
        let hr = unsafe {
            SHEmptyRecycleBinW(
                std::ptr::null_mut(),
                std::ptr::null(),
                SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
            )
        };
        let after = measure_bin();
        BinEmptyResult {
            freed: before.bytes.saturating_sub(after.bytes),
            removed: before.count.saturating_sub(after.count),
            ok: hr == 0 || after.count == 0,
        }
    }
    #[cfg(target_os = "macos")]
    {
        let trash = crate::env::home_dir().join(".Trash");
        empty_unix_trash_dirs(&[trash])
    }
    #[cfg(target_os = "linux")]
    {
        let base = crate::env::home_dir().join(".local/share/Trash");
        empty_unix_trash_dirs(&[base.join("files"), base.join("info")])
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        BinEmptyResult { ok: true, ..Default::default() }
    }
}

#[cfg(unix)]
fn measure_dir_shallow(root: &Path, label: &str) -> BinMeasure {
    let mut out = BinMeasure {
        location: label.to_string(),
        ..Default::default()
    };
    let rd = match std::fs::read_dir(root) {
        Ok(r) => r,
        Err(e) => {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                out.permission_denied = true;
            }
            return out;
        }
    };
    let mut stack: Vec<PathBuf> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        out.count += 1;
        if meta.is_file() {
            out.bytes = out.bytes.saturating_add(meta.len());
        } else if meta.is_dir() {
            stack.push(p);
        }
    }
    let cancel = std::sync::atomic::AtomicBool::new(false);
    for dir in stack {
        let stats = crate::fast_walk::fast_dir_stats(&dir, &cancel, 500_000);
        out.bytes = out.bytes.saturating_add(stats.alloc_bytes);
        if stats.permission_denied {
            out.permission_denied = true;
        }
    }
    out
}

#[cfg(unix)]
pub fn empty_unix_trash_dirs(roots: &[PathBuf]) -> BinEmptyResult {
    let mut freed = 0u64;
    let mut removed = 0u64;
    let mut ok = true;
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file() {
                let sz = meta.len();
                match std::fs::remove_file(&p) {
                    Ok(()) => {
                        freed = freed.saturating_add(sz);
                        removed += 1;
                    }
                    Err(_) => ok = false,
                }
            } else if meta.is_dir() {
                let sz = crate::cleaner::clean::delete_dir_contents_safe(&p, root, None);
                freed = freed.saturating_add(sz.freed);
                removed = removed.saturating_add(sz.removed);
                if sz.denied > 0 || sz.locked > 0 {
                    ok = false;
                }
            }
        }
    }
    BinEmptyResult { freed, removed, ok }
}
