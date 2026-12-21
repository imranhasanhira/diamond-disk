//! Safe RAII file descriptor management, `RLIMIT_NOFILE` raising, and error classification.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// RAII wrapper around a POSIX file descriptor.
pub struct OwnedFd(pub libc::c_int);

impl OwnedFd {
    #[inline]
    pub fn as_raw_fd(&self) -> libc::c_int {
        self.0
    }

    /// Consumes the guard and returns the raw FD without closing it.
    #[inline]
    pub fn into_raw_fd(self) -> libc::c_int {
        let fd = self.0;
        std::mem::forget(self);
        fd
    }
}

impl Drop for OwnedFd {
    fn drop(&mut self) {
        if self.0 >= 0 {
            unsafe {
                libc::close(self.0);
            }
        }
    }
}

/// Classification of directory open / traversal errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirErrorKind {
    /// Entry vanished or changed type mid-scan (`ENOENT`, `ESTALE`, `ENOTDIR`, `ELOOP`).
    Ephemeral,
    /// Access denied (`EPERM`, `EACCES`).
    PermDenied,
    /// Hardware / volume disconnected mid-scan (`EIO`, `ENXIO`, `ENODEV`).
    DeviceLost(i32),
    /// Filesystem does not support `getattrlistbulk` (`ENOTSUP`, `EINVAL`, `EOPNOTSUPP`).
    BulkUnsupported,
    /// Any other unexpected errno.
    Other(i32),
}

#[inline]
pub fn classify_errno(errno: i32) -> DirErrorKind {
    match errno {
        libc::ENOENT | libc::ESTALE | libc::ENOTDIR | libc::ELOOP => DirErrorKind::Ephemeral,
        libc::EPERM | libc::EACCES => DirErrorKind::PermDenied,
        libc::EIO | libc::ENXIO | libc::ENODEV => DirErrorKind::DeviceLost(errno),
        libc::ENOTSUP | libc::EINVAL | libc::EOPNOTSUPP => DirErrorKind::BulkUnsupported,
        other => DirErrorKind::Other(other),
    }
}

/// Opens a directory safely without following symlinks and with close-on-exec.
pub fn open_dir_safe(path: &[u8]) -> Result<OwnedFd, DirErrorKind> {
    let cstr = match CString::new(path) {
        Ok(c) => c,
        Err(_) => return Err(DirErrorKind::Ephemeral),
    };
    let flags =
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
    let fd = unsafe { libc::open(cstr.as_ptr(), flags) };
    if fd >= 0 {
        Ok(OwnedFd(fd))
    } else {
        let err = unsafe { *libc::__error() };
        Err(classify_errno(err))
    }
}

/// Convenience helper for opening a `std::path::Path`.
pub fn open_dir_path(path: &Path) -> Result<OwnedFd, DirErrorKind> {
    open_dir_safe(path.as_os_str().as_bytes())
}

/// Raises the soft `RLIMIT_NOFILE` limit up to `min(hard_limit, 10_240)`.
pub fn raise_nofile_limit() -> u64 {
    let mut lim = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut lim) != 0 {
            return 0;
        }
        let target = lim.rlim_max.min(10_240);
        if target > lim.rlim_cur {
            lim.rlim_cur = target;
            let _ = libc::setrlimit(libc::RLIMIT_NOFILE, &lim);
        }
        lim.rlim_cur
    }
}

/// Reads `lstat` device ID (`st_dev`) and file flags for a path without following symlinks.
pub fn lstat_path(path: &[u8]) -> Option<libc::stat> {
    let cstr = CString::new(path).ok()?;
    let mut st = unsafe { std::mem::zeroed::<libc::stat>() };
    let rc = unsafe { libc::lstat(cstr.as_ptr(), &mut st) };
    if rc == 0 {
        Some(st)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_errors_accurately() {
        assert_eq!(classify_errno(libc::ENOENT), DirErrorKind::Ephemeral);
        assert_eq!(classify_errno(libc::ESTALE), DirErrorKind::Ephemeral);
        assert_eq!(classify_errno(libc::ENOTDIR), DirErrorKind::Ephemeral);
        assert_eq!(classify_errno(libc::EPERM), DirErrorKind::PermDenied);
        assert_eq!(classify_errno(libc::EACCES), DirErrorKind::PermDenied);
        assert_eq!(classify_errno(libc::EIO), DirErrorKind::DeviceLost(libc::EIO));
        assert_eq!(
            classify_errno(libc::ENXIO),
            DirErrorKind::DeviceLost(libc::ENXIO)
        );
        assert_eq!(
            classify_errno(libc::ENODEV),
            DirErrorKind::DeviceLost(libc::ENODEV)
        );
        assert_eq!(
            classify_errno(libc::ENOTSUP),
            DirErrorKind::BulkUnsupported
        );
    }

    #[test]
    fn raise_nofile_succeeds() {
        let cur = raise_nofile_limit();
        assert!(cur >= 256);
    }

    #[test]
    fn fd_safety_symlink_and_unreadable() {
        let base = std::env::temp_dir().join(format!("dd_fd_safety_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let link = base.join("loop_link");
        std::os::unix::fs::symlink(&base, &link).unwrap();
        let res = open_dir_path(&link);
        assert!(matches!(
            res,
            Err(DirErrorKind::Ephemeral) | Err(DirErrorKind::Other(_))
        ));

        let _ = std::fs::remove_dir_all(&base);
    }
}
