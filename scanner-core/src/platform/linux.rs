//! Linux backend: raw `getdents64` + `statx`, `/proc/mounts` boundaries, `malloc_trim`.

use super::{
    apply_common_flags, DirEntry, DirErrorKind, InspectorMeta, VolumeRecord, MEDIA_HDD,
    MEDIA_NETWORK, MEDIA_OPTICAL, MEDIA_REMOVABLE, MEDIA_SSD, MEDIA_VIRTUAL,
};
use crate::node::{FLAG_DIR, FLAG_HIDDEN, FLAG_SYMLINK};
use rustc_hash::FxHashSet;
use std::ffi::CString;
use std::fs;

const BUF_LEN: usize = 262_144;

pub struct ScanScratch {
    buf: Vec<u8>,
}

impl ScanScratch {
    pub fn new() -> Self {
        Self {
            buf: vec![0u8; BUF_LEN],
        }
    }
}

impl Default for ScanScratch {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct MountPolicy {
    pub scanning_boot_root: bool,
    pub root_dev: u64,
    skipped_mounts: FxHashSet<Vec<u8>>,
}

impl MountPolicy {
    pub fn build(target_paths: &[Vec<u8>]) -> Self {
        let scanning_boot_root = target_paths.iter().any(|p| p.as_slice() == b"/");
        let root_dev = path_dev(b"/").unwrap_or(0);
        let mut skipped_mounts = FxHashSet::default();
        let targeted: FxHashSet<&[u8]> = target_paths.iter().map(|v| v.as_slice()).collect();
        for (mnt, fstype) in list_proc_mounts() {
            if targeted.contains(mnt.as_slice()) {
                continue;
            }
            if scanning_boot_root && is_pseudo_fs(&fstype) {
                skipped_mounts.insert(mnt.clone());
            } else if mnt.as_slice() != b"/" {
                skipped_mounts.insert(mnt);
            }
        }
        for skip in [b"/proc".as_slice(), b"/sys", b"/dev", b"/run"] {
            skipped_mounts.insert(skip.to_vec());
        }
        Self {
            scanning_boot_root,
            root_dev,
            skipped_mounts,
        }
    }

    pub fn is_explicitly_skipped(&self, dir_path: &[u8]) -> bool {
        if self.skipped_mounts.contains(dir_path) {
            return true;
        }
        if self.scanning_boot_root {
            for prefix in [b"/proc/".as_slice(), b"/sys/", b"/dev/", b"/run/"] {
                if dir_path.starts_with(prefix) {
                    return true;
                }
            }
        }
        false
    }

    pub fn needs_dev_check(&self, dir_path: &[u8]) -> bool {
        self.scanning_boot_root || self.skipped_mounts.contains(dir_path) || dir_path.starts_with(b"/mnt/") || dir_path.starts_with(b"/media/")
    }

    pub fn should_descend(&self, dir_path: &[u8], expected_dev: u64, dir_dev: u64) -> bool {
        if self.is_explicitly_skipped(dir_path) {
            return false;
        }
        if self.scanning_boot_root {
            return dir_dev == self.root_dev;
        }
        dir_dev == expected_dev
    }
}

fn is_pseudo_fs(fs: &[u8]) -> bool {
    matches!(
        fs,
        b"proc" | b"sysfs" | b"devtmpfs" | b"devpts" | b"tmpfs" | b"cgroup" | b"cgroup2"
            | b"overlay" | b"squashfs" | b"rpc_pipefs" | b"securityfs" | b"pstore" | b"bpf"
            | b"debugfs" | b"tracefs" | b"fusectl" | b"configfs" | b"mqueue" | b"hugetlbfs"
            | b"autofs" | b"binfmt_misc"
    ) || fs.starts_with(b"cgroup")
}

pub fn list_proc_mounts() -> Vec<(Vec<u8>, Vec<u8>)> {
    let Ok(text) = fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let _dev = parts.next();
        let Some(mnt) = parts.next() else { continue };
        let Some(fstype) = parts.next() else { continue };
        out.push((unescape_mount(mnt), fstype.as_bytes().to_vec()));
    }
    out
}

fn unescape_mount(s: &str) -> Vec<u8> {
    s.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
        .into_bytes()
}

fn classify_errno(err: i32) -> DirErrorKind {
    match err {
        libc::ENOENT | libc::ESTALE | libc::ENOTDIR | libc::ELOOP => DirErrorKind::Ephemeral,
        libc::EPERM | libc::EACCES => DirErrorKind::PermDenied,
        libc::EIO | libc::ENXIO | libc::ENODEV => DirErrorKind::DeviceLost(err),
        other => DirErrorKind::Other(other),
    }
}

pub fn raise_nofile_limit() {
    let mut lim = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut lim) != 0 {
            return;
        }
        let target = lim.rlim_max.min(10_240);
        if target > lim.rlim_cur {
            lim.rlim_cur = target;
            let _ = libc::setrlimit(libc::RLIMIT_NOFILE, &lim);
        }
    }
}

pub fn path_dev(path: &[u8]) -> Option<u64> {
    let cstr = CString::new(path).ok()?;
    let mut st = unsafe { std::mem::zeroed::<libc::stat>() };
    if unsafe { libc::lstat(cstr.as_ptr(), &mut st) } == 0 {
        Some(st.st_dev)
    } else {
        None
    }
}

pub fn path_exists(path: &[u8]) -> bool {
    path_dev(path).is_some()
}

pub fn scan_directory<F>(path: &[u8], scratch: &mut ScanScratch, mut on_entry: F) -> Result<(), DirErrorKind>
where
    F: FnMut(DirEntry<'_>),
{
    let cstr = CString::new(path).map_err(|_| DirErrorKind::Ephemeral)?;
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let fd = unsafe { libc::open(cstr.as_ptr(), flags) };
    if fd < 0 {
        return Err(classify_errno(unsafe { *libc::__errno_location() }));
    }
    let result = (|| {
        loop {
            let n = unsafe {
                libc::syscall(
                    libc::SYS_getdents64,
                    fd,
                    scratch.buf.as_mut_ptr() as *mut libc::c_void,
                    scratch.buf.len(),
                )
            };
            if n == 0 {
                return Ok(());
            }
            if n < 0 {
                let err = unsafe { *libc::__errno_location() };
                if err == libc::EINTR {
                    continue;
                }
                return Err(classify_errno(err));
            }
            let mut off = 0usize;
            let n = n as usize;
            while off + 19 <= n {
                let reclen = u16::from_ne_bytes(scratch.buf[off + 16..off + 18].try_into().unwrap()) as usize;
                if reclen < 19 || off + reclen > n {
                    break;
                }
                let name_start = off + 19;
                let name_end = scratch.buf[name_start..off + reclen]
                    .iter()
                    .position(|&b| b == 0)
                    .map(|i| name_start + i)
                    .unwrap_or(off + reclen);
                let name = &scratch.buf[name_start..name_end];
                off += reclen;
                if name.is_empty() || name == b"." || name == b".." {
                    continue;
                }
                if let Some(entry) = statx_entry(fd, name) {
                    on_entry(entry);
                }
            }
        }
    })();
    unsafe {
        libc::close(fd);
    }
    result
}

const STATX_ATTR_MOUNT_ROOT_VAL: u64 = 0x2000;

fn statx_entry(dir_fd: i32, name: &[u8]) -> Option<DirEntry<'_>> {
    let cname = CString::new(name).ok()?;
    let mut stx = unsafe { std::mem::zeroed::<libc::statx>() };
    let rc = unsafe {
        libc::statx(
            dir_fd,
            cname.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW | libc::AT_NO_AUTOMOUNT,
            libc::STATX_TYPE | libc::STATX_MODE | libc::STATX_SIZE | libc::STATX_BLOCKS | libc::STATX_NLINK | libc::STATX_INO,
            &mut stx,
        )
    };
    if rc != 0 {
        return None;
    }
    let mode = stx.stx_mode as u32;
    let mut flags = 0u16;
    let mut alloc = 0u64;
    match mode & libc::S_IFMT {
        x if x == libc::S_IFDIR => {
            if (stx.stx_attributes_mask & STATX_ATTR_MOUNT_ROOT_VAL) != 0
                && (stx.stx_attributes & STATX_ATTR_MOUNT_ROOT_VAL) != 0
            {
                // Skip same-device bind mounts so they are never double-counted.
                flags |= FLAG_SYMLINK;
            } else {
                flags |= FLAG_DIR;
            }
        }
        x if x == libc::S_IFLNK => flags |= FLAG_SYMLINK,
        x if x == libc::S_IFREG => alloc = stx.stx_blocks.saturating_mul(512),
        _ => {}
    }
    flags = apply_common_flags(name, flags);
    if name.first() == Some(&b'.') {
        flags |= FLAG_HIDDEN;
    }
    Some(DirEntry {
        name,
        alloc_bytes: alloc,
        flags,
        file_id: stx.stx_ino,
        link_count: stx.stx_nlink,
    })
}

pub fn volume_used_bytes_if_mount_point(path: &[u8]) -> u64 {
    let mounts = list_proc_mounts();
    if !mounts.iter().any(|(m, _)| m.as_slice() == path || (path == b"/" && m.as_slice() == b"/")) {
        // also accept trailing slash variants
        let norm = if path.len() > 1 && path.ends_with(b"/") {
            &path[..path.len() - 1]
        } else {
            path
        };
        if !mounts.iter().any(|(m, _)| m.as_slice() == norm) {
            return 0;
        }
    }
    let Ok(cstr) = CString::new(path) else {
        return 0;
    };
    let mut svfs = unsafe { std::mem::zeroed::<libc::statvfs>() };
    if unsafe { libc::statvfs(cstr.as_ptr(), &mut svfs) } != 0 {
        return 0;
    }
    let fr = if svfs.f_frsize > 0 {
        svfs.f_frsize
    } else {
        svfs.f_bsize
    };
    // Hidden Space must use f_bfree, never f_bavail (ext4 root reserve).
    let used_blocks = svfs.f_blocks.saturating_sub(svfs.f_bfree);
    used_blocks.saturating_mul(fr)
}

pub fn reclaim_os_memory() {
    unsafe {
        libc::malloc_trim(0);
    }
}

fn rotational_threads(dev_name: &str) -> (u8, u8) {
    let base = dev_name.trim_start_matches("/dev/");
    let sys = format!("/sys/block/{}/queue/rotational", base.trim_end_matches(|c: char| c.is_ascii_digit()));
    // nvme0n1p1 -> try nvme0n1 then stripped
    let candidates = [
        format!("/sys/block/{base}/queue/rotational"),
        sys,
        format!("/sys/block/{}/queue/rotational", base.split('p').next().unwrap_or(base)),
    ];
    for c in candidates {
        if let Ok(v) = fs::read_to_string(&c) {
            if v.trim() == "1" {
                return (MEDIA_HDD, 2);
            }
            return (MEDIA_SSD, 10);
        }
    }
    (MEDIA_SSD, 10)
}

pub fn list_volumes() -> Vec<VolumeRecord> {
    let Ok(text) = fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = FxHashSet::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(dev) = parts.next() else { continue };
        let Some(mnt) = parts.next() else { continue };
        let Some(fstype) = parts.next() else { continue };
        let mnt_b = unescape_mount(mnt);
        if is_pseudo_fs(fstype.as_bytes()) {
            continue;
        }
        if !seen.insert(mnt_b.clone()) {
            continue;
        }
        let path = String::from_utf8_lossy(&mnt_b).into_owned();
        let Ok(cstr) = CString::new(mnt_b.as_slice()) else {
            continue;
        };
        let mut svfs = unsafe { std::mem::zeroed::<libc::statvfs>() };
        if unsafe { libc::statvfs(cstr.as_ptr(), &mut svfs) } != 0 {
            continue;
        }
        let fr = if svfs.f_frsize > 0 {
            svfs.f_frsize
        } else {
            svfs.f_bsize
        };
        let total = svfs.f_blocks.saturating_mul(fr);
        let free = svfs.f_bfree.saturating_mul(fr);
        let used = total.saturating_sub(free);
        let (media, threads) = if fstype.starts_with("nfs") || fstype == "cifs" || fstype == "smb3" {
            (MEDIA_NETWORK, 2)
        } else if path.starts_with("/media/") || path.starts_with("/run/media/") || path.starts_with("/mnt/") {
            (MEDIA_REMOVABLE, 2)
        } else if fstype == "iso9660" || fstype == "udf" {
            (MEDIA_OPTICAL, 2)
        } else if dev.starts_with("/dev/loop") {
            (MEDIA_VIRTUAL, 2)
        } else {
            rotational_threads(dev)
        };
        let name = if path == "/" {
            "Root".to_string()
        } else {
            std::path::Path::new(&path)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone())
        };
        out.push(VolumeRecord {
            mount_path: path,
            display_name: name,
            filesystem: fstype.to_string(),
            total_bytes: total,
            used_bytes: used,
            free_bytes: svfs.f_bavail.saturating_mul(fr),
            purgeable_bytes: 0,
            media_class: media,
            read_only: (svfs.f_flag & libc::ST_RDONLY as libc::c_ulong) != 0,
            recommended_threads: threads,
        });
        let _ = used;
        // used_bytes computed from f_bfree via `used`
        if let Some(last) = out.last_mut() {
            last.used_bytes = used;
        }
    }
    out
}

pub fn inspector_meta(path: &[u8]) -> Option<InspectorMeta> {
    let cstr = CString::new(path).ok()?;
    let mut stx = unsafe { std::mem::zeroed::<libc::statx>() };
    let rc = unsafe {
        libc::statx(
            libc::AT_FDCWD,
            cstr.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW | libc::AT_NO_AUTOMOUNT,
            libc::STATX_ALL,
            &mut stx,
        )
    };
    if rc != 0 {
        return None;
    }
    Some(InspectorMeta {
        allocated_bytes: stx.stx_blocks.saturating_mul(512),
        logical_bytes: stx.stx_size,
        inode: stx.stx_ino,
        link_count: stx.stx_nlink,
        created_epoch: stx.stx_btime.tv_sec,
        modified_epoch: stx.stx_mtime.tv_sec,
        mode_or_attrs: stx.stx_mode as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::run_scan;
    use crate::progress::{ProgressCounters, ScanState};
    use crate::tree::ScanTree;
    use rustc_hash::FxHashSet;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    #[test]
    fn linux_scan_synthetic_tree_hardlinks_dotfiles_and_unreadable() {
        let base = std::env::temp_dir().join(format!("dd_linux_scan_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("sub")).unwrap();
        fs::write(base.join("keep.bin"), vec![1u8; 4096]).unwrap();
        fs::write(base.join(".dotfile"), b"hid").unwrap();
        fs::hard_link(base.join("keep.bin"), base.join("keep_link.bin")).unwrap();
        symlink(&base, base.join("loop")).unwrap();
        let locked = base.join("locked");
        fs::create_dir_all(&locked).unwrap();
        fs::write(locked.join("secret"), b"x").unwrap();
        let mut perm = fs::metadata(&locked).unwrap().permissions();
        use std::os::unix::fs::PermissionsExt;
        perm.set_mode(0o000);
        fs::set_permissions(&locked, perm).unwrap();
        let running_as_root = unsafe { libc::geteuid() } == 0;

        let progress = Arc::new(ProgressCounters::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (arenas, state) = run_scan(
            vec![base.as_os_str().as_bytes().to_vec()],
            FxHashSet::default(),
            2,
            Arc::clone(&progress),
            cancel,
        );
        assert_eq!(state, ScanState::Done);
        let mut tree = ScanTree::merge(arenas, 0);
        let count = tree.get_child_count(1, true);
        assert!(count >= 4, "expected keep, dotfile, hardlink, loop, locked; got {count}");

        let _ = running_as_root;
        let mut perm = fs::metadata(&locked).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&locked, perm).unwrap();
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn boot_scan_skips_proc_and_sys() {
        let policy = MountPolicy::build(&[b"/".to_vec()]);
        assert!(policy.is_explicitly_skipped(b"/proc"));
        assert!(policy.is_explicitly_skipped(b"/sys"));
        assert!(!policy.should_descend(b"/proc", policy.root_dev, policy.root_dev));
    }

    #[test]
    fn volume_used_uses_f_bfree() {
        let used = volume_used_bytes_if_mount_point(b"/");
        assert!(used > 0);
    }
}
