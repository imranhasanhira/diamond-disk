//! Zero-overhead atomic progress tracking and volume-root capacity detection.

#[cfg(target_os = "macos")]
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanState {
    Running = 0,
    Merging = 1,
    Done = 2,
    Cancelled = 3,
    Error = 4,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ScanProgress {
    pub files_scanned: u64,
    pub bytes_scanned: u64,
    pub total_volume_used_bytes: u64,
    pub permission_denied_count: u32,
    pub state: u8,
    pub error_code: i32,
}

/// Shared atomic progress counters updated once per directory by workers.
pub struct ProgressCounters {
    pub files_scanned: AtomicU64,
    pub bytes_scanned: AtomicU64,
    pub total_volume_used_bytes: AtomicU64,
    pub permission_denied_count: AtomicU32,
    pub state: AtomicU8,
    pub error_code: AtomicI32,
    pub preview: crate::preview::LivePreviewState,
}

impl Default for ProgressCounters {
    fn default() -> Self {
        Self::new(0)
    }
}

impl ProgressCounters {
    pub fn new(total_volume_used_bytes: u64) -> Self {
        Self {
            files_scanned: AtomicU64::new(0),
            bytes_scanned: AtomicU64::new(0),
            total_volume_used_bytes: AtomicU64::new(total_volume_used_bytes),
            permission_denied_count: AtomicU32::new(0),
            state: AtomicU8::new(ScanState::Running as u8),
            error_code: AtomicI32::new(0),
            preview: crate::preview::LivePreviewState::new(),
        }
    }

    #[inline]
    pub fn flush_dir(&self, files: u64, bytes: u64, denied: u32) {
        if files > 0 {
            self.files_scanned.fetch_add(files, Ordering::Relaxed);
        }
        if bytes > 0 {
            self.bytes_scanned.fetch_add(bytes, Ordering::Relaxed);
        }
        if denied > 0 {
            self.permission_denied_count
                .fetch_add(denied, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn set_state(&self, state: ScanState) {
        self.state.store(state as u8, Ordering::Release);
    }

    #[inline]
    pub fn set_error(&self, errno: i32) {
        self.error_code.store(errno, Ordering::Release);
        self.state.store(ScanState::Error as u8, Ordering::Release);
    }

    #[inline]
    pub fn snapshot(&self) -> ScanProgress {
        ScanProgress {
            files_scanned: self.files_scanned.load(Ordering::Relaxed),
            bytes_scanned: self.bytes_scanned.load(Ordering::Relaxed),
            total_volume_used_bytes: self.total_volume_used_bytes.load(Ordering::Relaxed),
            permission_denied_count: self.permission_denied_count.load(Ordering::Relaxed),
            state: self.state.load(Ordering::Acquire),
            error_code: self.error_code.load(Ordering::Acquire),
        }
    }
}

/// Returns `used_bytes` ONLY if `path` is a volume mount point.
/// Returns `0` for sub-folder scans (indeterminate progress, no fabricated Hidden Space).
pub fn volume_used_bytes_if_mount_point(path: &[u8]) -> u64 {
    crate::platform::volume_used_bytes_if_mount_point(path)
}

/// macOS `statfs`/`statvfs` implementation used by the macOS backend.
#[cfg(target_os = "macos")]
pub fn unix_volume_used_bytes_if_mount_point(path: &[u8]) -> u64 {
    let Ok(cstr) = CString::new(path) else {
        return 0;
    };
    let mut sfs = unsafe { std::mem::zeroed::<libc::statfs>() };
    if unsafe { libc::statfs(cstr.as_ptr(), &mut sfs) } != 0 {
        return 0;
    }
    let mnt_on = unsafe { CStr::from_ptr(sfs.f_mntonname.as_ptr()) }.to_bytes();
    let norm_path = if path.len() > 1 && path.ends_with(b"/") {
        &path[..path.len() - 1]
    } else {
        path
    };
    if mnt_on != norm_path {
        return 0;
    }
    let mut svfs = unsafe { std::mem::zeroed::<libc::statvfs>() };
    if unsafe { libc::statvfs(cstr.as_ptr(), &mut svfs) } != 0 {
        return 0;
    }
    let frsize = if svfs.f_frsize > 0 {
        svfs.f_frsize as u64
    } else {
        svfs.f_bsize as u64
    };
    let used_blocks = (svfs.f_blocks as u64).saturating_sub(svfs.f_bfree as u64);
    used_blocks.saturating_mul(frsize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subfolder_reports_zero_volume_used_bytes() {
        let tmp = std::env::temp_dir();
        let bytes = volume_used_bytes_if_mount_point(tmp.to_string_lossy().as_bytes());
        assert_eq!(bytes, 0);
    }

    #[test]
    fn root_volume_reports_nonzero_used_bytes() {
        #[cfg(not(windows))]
        let root: &[u8] = b"/";
        #[cfg(windows)]
        let root: &[u8] = b"C:\\";
        let bytes = volume_used_bytes_if_mount_point(root);
        assert!(bytes > 0);
    }
}
