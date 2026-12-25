//! Windows backend: parallel `FindFirstFileExW`, optional raw NTFS `$MFT` turbo path,
//! volume discovery, and `HeapCompact` RAM reclamation.

use super::ntfs::{self, parse_record, resolve_records, MftRecord};
use super::{
    apply_common_flags, DirEntry, DirErrorKind, InspectorMeta, VolumeRecord, MEDIA_HDD,
    MEDIA_NETWORK, MEDIA_OPTICAL, MEDIA_REMOVABLE, MEDIA_SSD, MEDIA_VIRTUAL,
};
use crate::node::{ThreadArena, FLAG_DIR, FLAG_HIDDEN, FLAG_SYMLINK, NO_PARENT};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE, MAX_PATH,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FindClose, FindFirstFileExW, FindNextFileW,
    GetCompressedFileSizeW, GetDiskFreeSpaceExW, GetDriveTypeW, GetFileAttributesW,
    GetFileInformationByHandle, GetLogicalDrives, GetVolumeInformationW,
    FILE_ATTRIBUTE_COMPRESSED, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN,
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SPARSE_FILE, FILE_ATTRIBUTE_SYSTEM,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FIND_FIRST_EX_LARGE_FETCH, FindExInfoBasic, FindExSearchNameMatch, OPEN_EXISTING,
    WIN32_FIND_DATAW,
};
use windows_sys::Win32::System::Ioctl::{FSCTL_GET_NTFS_VOLUME_DATA, NTFS_VOLUME_DATA_BUFFER};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Memory::HeapCompact;
use windows_sys::Win32::System::Memory::GetProcessHeap;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

pub struct ScanScratch {
    _priv: (),
}

impl ScanScratch {
    pub fn new() -> Self {
        Self { _priv: () }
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
}

impl MountPolicy {
    pub fn build(target_paths: &[Vec<u8>]) -> Self {
        let scanning_boot_root = target_paths.iter().any(|p| is_volume_root(p));
        let root_dev = target_paths
            .first()
            .and_then(|p| path_dev(p))
            .unwrap_or(0);
        Self {
            scanning_boot_root,
            root_dev,
        }
    }

    pub fn is_explicitly_skipped(&self, _dir_path: &[u8]) -> bool {
        false
    }

    pub fn needs_dev_check(&self, _dir_path: &[u8]) -> bool {
        true
    }

    pub fn should_descend(&self, _dir_path: &[u8], expected_dev: u64, dir_dev: u64) -> bool {
        dir_dev == 0 || expected_dev == 0 || dir_dev == expected_dev
    }
}

fn is_volume_root(path: &[u8]) -> bool {
    let s = String::from_utf8_lossy(path);
    let t = s.trim_end_matches(['\\', '/']);
    t.len() == 2 && t.as_bytes()[1] == b':'
}

fn to_wide(path: &[u8]) -> Vec<u16> {
    let s = String::from_utf8_lossy(path);
    let mut p = s.replace('/', "\\");
    if p.len() >= MAX_PATH as usize && !p.starts_with(r"\\?\") {
        p = format!(r"\\?\{}", p);
    }
    std::ffi::OsStr::new(&p)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn wide_to_utf8(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    std::ffi::OsString::from_wide(&w[..end])
        .to_string_lossy()
        .into_owned()
}

fn classify_win(err: u32) -> DirErrorKind {
    match err {
        2 | 3 | 267 => DirErrorKind::Ephemeral, // NOT_FOUND / PATH / INVALID_NAME
        5 => DirErrorKind::PermDenied,
        21 | 55 | 433 | 1117 => DirErrorKind::DeviceLost(err as i32),
        other => DirErrorKind::Other(other as i32),
    }
}

pub fn raise_nofile_limit() {}

pub fn path_dev(path: &[u8]) -> Option<u64> {
    let s = String::from_utf8_lossy(path);
    let letter = s.chars().next()?.to_ascii_uppercase() as u64;
    Some(letter)
}

pub fn path_exists(path: &[u8]) -> bool {
    let w = to_wide(path);
    unsafe { GetFileAttributesW(w.as_ptr()) != u32::MAX }
}

fn allocated_for(path_wide: &[u16], data: &WIN32_FIND_DATAW) -> u64 {
    let attrs = data.dwFileAttributes;
    if attrs & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN) != 0 {
        return 0;
    }
    if attrs & (FILE_ATTRIBUTE_SPARSE_FILE | FILE_ATTRIBUTE_COMPRESSED) != 0 {
        let mut high = 0u32;
        let low = unsafe { GetCompressedFileSizeW(path_wide.as_ptr(), &mut high) };
        if low != u32::MAX || unsafe { windows_sys::Win32::Foundation::GetLastError() } == 0 {
            return ((high as u64) << 32) | (low as u64);
        }
    }
    ((data.nFileSizeHigh as u64) << 32) | (data.nFileSizeLow as u64)
}

pub fn scan_directory<F>(path: &[u8], _scratch: &mut ScanScratch, mut on_entry: F) -> Result<(), DirErrorKind>
where
    F: FnMut(DirEntry<'_>),
{
    let mut pattern = path.to_vec();
    if !pattern.ends_with(b"\\") && !pattern.ends_with(b"/") {
        pattern.push(b'\\');
    }
    pattern.extend_from_slice(b"*");
    let wide = to_wide(&pattern);
    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    let handle = unsafe {
        FindFirstFileExW(
            wide.as_ptr(),
            FindExInfoBasic,
            &mut data as *mut _ as *mut _,
            FindExSearchNameMatch,
            std::ptr::null(),
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        return Err(classify_win(err));
    }
    loop {
        let name_utf8 = wide_to_utf8(&data.cFileName);
        if name_utf8 != "." && name_utf8 != ".." {
            let name_bytes = name_utf8.as_bytes();
            // DirEntry borrows name; keep owned buffer for this iteration.
            let owned = name_bytes.to_vec();
            let attrs = data.dwFileAttributes;
            let mut flags = 0u16;
            let reparse = attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0;
            if reparse {
                flags |= FLAG_SYMLINK;
            } else if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
                flags |= FLAG_DIR;
            }
            if attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
                flags |= FLAG_HIDDEN;
            }
            let is_cloud = attrs
                & (FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
                    | FILE_ATTRIBUTE_RECALL_ON_OPEN)
                != 0;
            if is_cloud {
                flags |= crate::node::FLAG_CLOUD_PLACEHOLDER;
            }
            flags = apply_common_flags(&owned, flags);
            let mut child = path.to_vec();
            if !child.ends_with(b"\\") && !child.ends_with(b"/") {
                child.push(b'\\');
            }
            child.extend_from_slice(&owned);
            let child_w = to_wide(&child);
            let alloc = if reparse || is_cloud || (flags & FLAG_DIR) != 0 {
                0
            } else {
                allocated_for(&child_w, &data)
            };
            let (file_id, link_count) = if reparse || is_cloud || (flags & FLAG_DIR) != 0 {
                (0, 1)
            } else {
                file_id_and_links(&child_w)
            };
            on_entry(DirEntry {
                name: &owned,
                alloc_bytes: alloc,
                flags,
                file_id,
                link_count,
            });
        }
        let ok = unsafe { FindNextFileW(handle, &mut data) };
        if ok == 0 {
            break;
        }
    }
    unsafe {
        FindClose(handle);
    }
    Ok(())
}

fn file_id_and_links(path_w: &[u16]) -> (u64, u32) {
    let handle = unsafe {
        CreateFileW(
            path_w.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return (0, 1);
    }
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(handle, &mut info) };
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 {
        return (0, 1);
    }
    let id = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
    (id, info.nNumberOfLinks.max(1))
}

pub fn volume_used_bytes_if_mount_point(path: &[u8]) -> u64 {
    if !is_volume_root(path) {
        return 0;
    }
    let mut root = path.to_vec();
    if !root.ends_with(b"\\") {
        root.push(b'\\');
    }
    let w = to_wide(&root);
    let mut free_avail = 0u64;
    let mut total = 0u64;
    let mut free = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free_avail, &mut total, &mut free) };
    if ok == 0 {
        return 0;
    }
    total.saturating_sub(free)
}

pub fn reclaim_os_memory() {
    unsafe {
        let heap = GetProcessHeap();
        if !heap.is_null() {
            HeapCompact(heap, 0);
        }
    }
}

fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

/// Attempts a raw `$MFT` scan of a local NTFS volume root. Returns `None` to fall back.
pub fn try_mft_scan(target: &[u8]) -> Option<ThreadArena> {
    if !is_elevated() || !is_volume_root(target) {
        return None;
    }
    let letter = String::from_utf8_lossy(target)
        .chars()
        .next()?
        .to_ascii_uppercase();
    let vol = format!(r"\\.\{letter}:");
    let wide = to_wide(vol.as_bytes());
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut vol_data: NTFS_VOLUME_DATA_BUFFER = unsafe { std::mem::zeroed() };
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_GET_NTFS_VOLUME_DATA,
            std::ptr::null(),
            0,
            &mut vol_data as *mut _ as *mut _,
            std::mem::size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        unsafe { CloseHandle(handle) };
        return None;
    }
    let rec_size = vol_data.BytesPerFileRecordSegment as usize;
    if rec_size < 512 {
        unsafe { CloseHandle(handle) };
        return None;
    }
    let mft_bytes = vol_data.MftValidDataLength as u64;
    let count = (mft_bytes / rec_size as u64).min(8_000_000) as usize;
    let start_lcn = vol_data.MftStartLcn as u64;
    let cluster = vol_data.BytesPerCluster as u64;
    let mut records = Vec::with_capacity(count.min(100_000));
    // shortcut: read sequential records from MftStartLcn, upgrade when $MFT is fragmented.
    for i in 0..count {
        let offset = start_lcn.saturating_mul(cluster) + (i as u64) * rec_size as u64;
        let mut buf = vec![0u8; rec_size];
        let mut read = 0u32;
        unsafe {
            windows_sys::Win32::Storage::FileSystem::SetFilePointerEx(
                handle,
                offset as i64,
                std::ptr::null_mut(),
                0,
            );
            let rok = windows_sys::Win32::Storage::FileSystem::ReadFile(
                handle,
                buf.as_mut_ptr(),
                rec_size as u32,
                &mut read,
                std::ptr::null_mut(),
            );
            if rok == 0 || read as usize != rec_size {
                break;
            }
        }
        if let Some(rec) = parse_record(i as u64, &buf) {
            records.push(rec);
        }
    }
    unsafe { CloseHandle(handle) };
    if records.is_empty() {
        return None;
    }
    Some(arena_from_mft(target, &records))
}

fn arena_from_mft(target: &[u8], records: &[MftRecord]) -> ThreadArena {
    let mut arena = ThreadArena::new(0);
    let root = arena.push_node(NO_PARENT, target, 0, FLAG_DIR);
    let root_pref = arena.packed_ref(root);
    let resolved = resolve_records(records);
    use std::collections::HashMap;
    let mut id_of: HashMap<u64, u32> = HashMap::new();
    id_of.insert(ntfs::ROOT_RECORD, root_pref);
    // Insert directories first so parents exist; multiple passes for out-of-order.
    for _ in 0..8 {
        for n in &resolved {
            if id_of.contains_key(&n.record) && n.is_dir {
                continue;
            }
            let Some(&parent_pref) = id_of.get(&n.parent) else {
                continue;
            };
            let flags = if n.is_dir { FLAG_DIR } else { 0 };
            let idx = arena.push_node(parent_pref, n.name.as_bytes(), n.allocated, flags);
            id_of.insert(n.record, arena.packed_ref(idx));
        }
    }
    arena
}

pub fn list_volumes() -> Vec<VolumeRecord> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let w = to_wide(root.as_bytes());
        let dtype = unsafe { GetDriveTypeW(w.as_ptr()) };
        let mut total = 0u64;
        let mut free = 0u64;
        let mut avail = 0u64;
        unsafe {
            GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free);
        }
        let mut fs_name = [0u16; 64];
        let mut vol_name = [0u16; 64];
        let mut serial = 0u32;
        let mut max_comp = 0u32;
        let mut flags = 0u32;
        unsafe {
            GetVolumeInformationW(
                w.as_ptr(),
                vol_name.as_mut_ptr(),
                vol_name.len() as u32,
                &mut serial,
                &mut max_comp,
                &mut flags,
                fs_name.as_mut_ptr(),
                fs_name.len() as u32,
            );
        }
        let (media, threads) = match dtype {
            DRIVE_REMOVABLE => (MEDIA_REMOVABLE, 2),
            DRIVE_REMOTE => (MEDIA_NETWORK, 2),
            DRIVE_CDROM => (MEDIA_OPTICAL, 2),
            DRIVE_RAMDISK => (MEDIA_VIRTUAL, 2),
            DRIVE_FIXED => (MEDIA_SSD, 10),
            _ => (MEDIA_HDD, 2),
        };
        let display = {
            let n = wide_to_utf8(&vol_name);
            if n.is_empty() {
                format!("{letter}:")
            } else {
                n
            }
        };
        out.push(VolumeRecord {
            mount_path: format!("{letter}:\\"),
            display_name: display,
            filesystem: wide_to_utf8(&fs_name),
            total_bytes: total,
            used_bytes: total.saturating_sub(free),
            free_bytes: avail,
            purgeable_bytes: 0,
            media_class: media,
            read_only: false,
            recommended_threads: threads,
        });
    }
    out
}

pub fn inspector_meta(path: &[u8]) -> Option<InspectorMeta> {
    let mut trimmed = path;
    while trimmed.len() > 3 && (trimmed.ends_with(b"\\") || trimmed.ends_with(b"/")) {
        trimmed = &trimmed[..trimmed.len() - 1];
    }
    let w = to_wide(trimmed);
    let attrs = unsafe { GetFileAttributesW(w.as_ptr()) };
    if attrs == u32::MAX {
        return None;
    }
    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    let h = unsafe {
        FindFirstFileExW(
            w.as_ptr(),
            FindExInfoBasic,
            &mut data as *mut _ as *mut _,
            FindExSearchNameMatch,
            std::ptr::null(),
            0,
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    unsafe { FindClose(h) };
    let logical = ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64;
    Some(InspectorMeta {
        allocated_bytes: allocated_for(&w, &data),
        logical_bytes: logical,
        inode: 0,
        link_count: 1,
        created_epoch: filetime_to_epoch(data.ftCreationTime),
        modified_epoch: filetime_to_epoch(data.ftLastWriteTime),
        mode_or_attrs: attrs,
    })
}

fn filetime_to_epoch(ft: windows_sys::Win32::Foundation::FILETIME) -> i64 {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    (ticks / 10_000_000) as i64 - 11_644_473_600
}

#[cfg(test)]
mod tests {
    use crate::pool::run_scan;
    use crate::progress::{ProgressCounters, ScanState};
    use rustc_hash::FxHashSet;
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    #[test]
    fn windows_scan_hidden_and_long_path() {
        let base = std::env::temp_dir().join(format!("dd_win_scan_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("keep.bin"), vec![1u8; 2048]).unwrap();
        fs::write(base.join(".dotfile"), b"hid").unwrap();
        let long_dir = base.join("a".repeat(80)).join("b".repeat(80)).join("c".repeat(80));
        fs::create_dir_all(&long_dir).unwrap();
        fs::write(long_dir.join("deep.bin"), vec![2u8; 512]).unwrap();
        let progress = Arc::new(ProgressCounters::new(0));
        let (arenas, state) = run_scan(
            vec![base.to_string_lossy().as_bytes().to_vec()],
            FxHashSet::default(),
            2,
            progress,
            Arc::new(AtomicBool::new(false)),
        );
        assert_eq!(state, ScanState::Done);
        let mut tree = crate::tree::ScanTree::merge(arenas, 0);
        assert!(tree.get_child_count(1, true) >= 3);
        let (kids, _) = tree.get_children_page(1, 0, 32, true);
        let keep = kids
            .iter()
            .copied()
            .find(|&id| tree.node_name(id) == b"keep.bin")
            .expect("keep.bin");
        assert_eq!(tree.node(keep).unwrap().size_bytes, 2048);
        let _ = fs::remove_dir_all(&base);
    }
}
