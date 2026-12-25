//! Automatic `fdopendir` / `readdir` + `fstatat(AT_SYMLINK_NOFOLLOW)` fallback
//! used when `getattrlistbulk` returns `ENOTSUP`, `EINVAL`, or `EOPNOTSUPP`.

use crate::bulk::DirEntry;
use crate::fd::{classify_errno, DirErrorKind, OwnedFd};
use crate::node::{is_package_name, FLAG_DIR, FLAG_HIDDEN, FLAG_PACKAGE, FLAG_SIP, FLAG_SYMLINK};
use std::ffi::CStr;

const SF_RESTRICTED: u32 = 0x0008_0000;
const UF_HIDDEN: u32 = 0x0000_8000;

/// Scans a directory via `fdopendir`/`readdir` + `fstatat(AT_SYMLINK_NOFOLLOW)`.
/// Takes ownership of `owned_fd` (closed automatically by `closedir`).
pub fn scan_dir<F>(owned_fd: OwnedFd, mut on_entry: F) -> Result<(), DirErrorKind>
where
    F: FnMut(DirEntry<'_>),
{
    let raw_fd = owned_fd.into_raw_fd();
    let dir_ptr = unsafe { libc::fdopendir(raw_fd) };
    if dir_ptr.is_null() {
        let err = unsafe { *libc::__error() };
        unsafe {
            libc::close(raw_fd);
        }
        return Err(classify_errno(err));
    }

    let result = (|| -> Result<(), DirErrorKind> {
        let dfd = unsafe { libc::dirfd(dir_ptr) };
        loop {
            unsafe {
                *libc::__error() = 0;
            }
            let ent = unsafe { libc::readdir(dir_ptr) };
            if ent.is_null() {
                let err = unsafe { *libc::__error() };
                if err == 0 {
                    return Ok(());
                }
                return Err(classify_errno(err));
            }

            let name_ptr = unsafe { (*ent).d_name.as_ptr() };
            let name_cstr = unsafe { CStr::from_ptr(name_ptr) };
            let name_bytes = name_cstr.to_bytes();
            if name_bytes.is_empty() || name_bytes == b"." || name_bytes == b".." {
                continue;
            }

            let mut st = unsafe { std::mem::zeroed::<libc::stat>() };
            let rc = unsafe {
                libc::fstatat(dfd, name_cstr.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW)
            };
            if rc != 0 {
                let err = unsafe { *libc::__error() };
                match classify_errno(err) {
                    DirErrorKind::Ephemeral | DirErrorKind::PermDenied => continue,
                    DirErrorKind::DeviceLost(code) => return Err(DirErrorKind::DeviceLost(code)),
                    _ => continue,
                }
            }

            let mode_type = st.st_mode & libc::S_IFMT;
            let mut flags = 0u16;
            let mut alloc_bytes = 0u64;

            match mode_type {
                libc::S_IFDIR => {
                    flags |= FLAG_DIR;
                    if is_package_name(name_bytes) {
                        flags |= FLAG_PACKAGE;
                    }
                }
                libc::S_IFLNK => {
                    flags |= FLAG_SYMLINK;
                }
                libc::S_IFREG => {
                    alloc_bytes = (st.st_blocks.max(0) as u64) * 512;
                }
                _ => {}
            }

            if (st.st_flags & UF_HIDDEN) != 0 || name_bytes.first() == Some(&b'.') {
                flags |= FLAG_HIDDEN;
            }
            if (st.st_flags & SF_RESTRICTED) != 0 {
                flags |= FLAG_SIP;
            }
            if (st.st_flags & 0x4000_0000) != 0 {
                flags |= crate::node::FLAG_CLOUD_PLACEHOLDER;
            }

            on_entry(DirEntry {
                name: name_bytes,
                alloc_bytes,
                flags,
                file_id: st.st_ino,
                link_count: st.st_nlink as u32,
                clone_id: 0,
                shares_all_blocks: false,
            });
        }
    })();

    unsafe {
        libc::closedir(dir_ptr);
    }
    result
}

#[cfg(test)]
mod parity {
    use super::*;
    use crate::bulk::{self, BulkBuffer};
    use crate::fd::open_dir_path;
    use std::collections::BTreeMap;

    #[test]
    fn bulk_and_fallback_produce_identical_results() {
        let base = std::env::temp_dir().join(format!("dd_parity_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Sample.photoslibrary")).unwrap();
        std::fs::write(base.join("a.bin"), vec![1u8; 4096]).unwrap();
        std::fs::write(base.join("empty.dat"), b"").unwrap();
        std::fs::write(base.join(".dotfile"), b"hid").unwrap();
        std::os::unix::fs::symlink("a.bin", base.join("sym")).unwrap();

        let mut bulk_map = BTreeMap::new();
        {
            let fd = open_dir_path(&base).unwrap();
            let mut buf = BulkBuffer::new();
            bulk::scan_dir(fd.as_raw_fd(), &mut buf, |e| {
                bulk_map.insert(e.name.to_vec(), (e.alloc_bytes, e.flags));
            })
            .unwrap();
        }

        let mut fb_map = BTreeMap::new();
        {
            let fd = open_dir_path(&base).unwrap();
            scan_dir(fd, |e| {
                fb_map.insert(e.name.to_vec(), (e.alloc_bytes, e.flags));
            })
            .unwrap();
        }

        assert_eq!(bulk_map, fb_map);
        let _ = std::fs::remove_dir_all(&base);
    }
}
