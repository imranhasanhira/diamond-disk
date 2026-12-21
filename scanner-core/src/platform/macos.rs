//! macOS backend: `getattrlistbulk` with `fstatat` fallback, APFS mount policy, and volume listing.

use super::{
    DirEntry as PlatEntry, DirErrorKind as PlatErr, InspectorMeta, VolumeRecord, MEDIA_HDD,
    MEDIA_NETWORK, MEDIA_REMOVABLE, MEDIA_SSD,
};
use crate::bulk::{self, BulkBuffer, DirEntry};
use crate::fallback;
use crate::fd::{self, DirErrorKind};
use crate::mounts;
use std::ffi::CString;

pub use crate::mounts::MountPolicy;

pub struct ScanScratch {
    buf: BulkBuffer,
}

impl ScanScratch {
    pub fn new() -> Self {
        Self {
            buf: BulkBuffer::new(),
        }
    }
}

impl Default for ScanScratch {
    fn default() -> Self {
        Self::new()
    }
}

fn map_err(e: DirErrorKind) -> PlatErr {
    match e {
        DirErrorKind::Ephemeral => PlatErr::Ephemeral,
        DirErrorKind::PermDenied => PlatErr::PermDenied,
        DirErrorKind::DeviceLost(c) => PlatErr::DeviceLost(c),
        DirErrorKind::BulkUnsupported => PlatErr::BulkUnsupported,
        DirErrorKind::Other(c) => PlatErr::Other(c),
    }
}

pub fn raise_nofile_limit() {
    let _ = fd::raise_nofile_limit();
}

pub fn path_dev(path: &[u8]) -> Option<u64> {
    fd::lstat_path(path).map(|s| s.st_dev as u64)
}

pub fn path_exists(path: &[u8]) -> bool {
    fd::lstat_path(path).is_some()
}

pub fn scan_directory<F>(path: &[u8], scratch: &mut ScanScratch, mut on_entry: F) -> Result<(), PlatErr>
where
    F: FnMut(PlatEntry<'_>),
{
    let owned = fd::open_dir_safe(path).map_err(map_err)?;
    let mut wrap = |e: DirEntry<'_>| {
        on_entry(PlatEntry {
            name: e.name,
            alloc_bytes: e.alloc_bytes,
            flags: e.flags,
            file_id: e.file_id,
            link_count: e.link_count,
        });
    };
    match bulk::scan_dir(owned.as_raw_fd(), &mut scratch.buf, &mut wrap) {
        Ok(()) => Ok(()),
        Err(DirErrorKind::BulkUnsupported) => {
            let _ = unsafe { libc::lseek(owned.as_raw_fd(), 0, libc::SEEK_SET) };
            fallback::scan_dir(owned, wrap).map_err(map_err)
        }
        Err(e) => Err(map_err(e)),
    }
}

pub fn volume_used_bytes_if_mount_point(path: &[u8]) -> u64 {
    crate::progress::unix_volume_used_bytes_if_mount_point(path)
}

pub fn reclaim_os_memory() {
    crate::tree::macos_pressure_relief();
}

pub fn list_volumes() -> Vec<VolumeRecord> {
    let mut out = Vec::new();
    for (mnt, fs) in mounts::list_mounts() {
        if crate::mounts_skip_helper(&mnt) {
            continue;
        }
        let Ok(cstr) = CString::new(mnt.as_slice()) else {
            continue;
        };
        let mut svfs = unsafe { std::mem::zeroed::<libc::statvfs>() };
        if unsafe { libc::statvfs(cstr.as_ptr(), &mut svfs) } != 0 {
            continue;
        }
        let fr = if svfs.f_frsize > 0 {
            svfs.f_frsize as u64
        } else {
            svfs.f_bsize as u64
        };
        let total = (svfs.f_blocks as u64).saturating_mul(fr);
        let free = (svfs.f_bfree as u64).saturating_mul(fr);
        let used = total.saturating_sub(free);
        let path = String::from_utf8_lossy(&mnt).into_owned();
        let name = if path == "/" {
            "Macintosh HD".to_string()
        } else {
            std::path::Path::new(&path)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone())
        };
        let fs_s = String::from_utf8_lossy(&fs).into_owned();
        let (media, threads) = if path.starts_with("/Volumes/") {
            (MEDIA_REMOVABLE, 2)
        } else if fs_s.contains("smbfs") || fs_s.contains("nfs") || fs_s.contains("afp") {
            (MEDIA_NETWORK, 2)
        } else if fs_s.contains("hfs") {
            (MEDIA_HDD, 2)
        } else {
            (MEDIA_SSD, 10)
        };
        out.push(VolumeRecord {
            mount_path: path,
            display_name: name,
            filesystem: fs_s,
            total_bytes: total,
            used_bytes: used,
            free_bytes: free,
            purgeable_bytes: 0,
            media_class: media,
            read_only: (svfs.f_flag & libc::ST_RDONLY as libc::c_ulong) != 0,
            recommended_threads: threads,
        });
    }
    out
}

pub fn inspector_meta(path: &[u8]) -> Option<InspectorMeta> {
    let st = fd::lstat_path(path)?;
    let allocated = (st.st_blocks.max(0) as u64).saturating_mul(512);
    Some(InspectorMeta {
        allocated_bytes: allocated,
        logical_bytes: st.st_size.max(0) as u64,
        inode: st.st_ino,
        link_count: st.st_nlink as u32,
        created_epoch: st.st_birthtime,
        modified_epoch: st.st_mtime,
        mode_or_attrs: st.st_mode as u32,
    })
}
