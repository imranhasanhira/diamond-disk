//! 64-byte aligned binary snapshot writer and zero-copy `MAP_PRIVATE` COW mmap loader
//! for privileged `DiamondDiskHelper` -> `DiamondDisk.app` shared-memory handoff.

use crate::tree::{ArenaStorage, ScanTree};
use rustc_hash::FxHashMap;
use std::io::{self, Write};

const MAGIC: [u8; 8] = *b"DDSNAP01";
const VERSION: u32 = 1;

#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct SnapshotHeader {
    magic: [u8; 8],
    version: u32,
    _pad: u32,
    nodes_offset: u64,
    nodes_count: u64,
    names_offset: u64,
    names_len: u64,
    child_offsets_offset: u64,
    child_offsets_count: u64,
    children_offset: u64,
    children_count: u64,
    dir_counts_offset: u64,
    dir_counts_count: u64,
    denied_offset: u64,
    denied_count: u64,
    total_len: u64,
}

#[inline]
fn align_up(val: usize, align: usize) -> usize {
    (val + (align - 1)) & !(align - 1)
}

fn write_all_fd(fd: libc::c_int, data: &[u8]) -> io::Result<()> {
    let mut written = 0usize;
    while written < data.len() {
        let rc = unsafe {
            libc::write(
                fd,
                data.as_ptr().add(written) as *const libc::c_void,
                data.len() - written,
            )
        };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
        written += rc as usize;
    }
    Ok(())
}

fn write_padding_fd(fd: libc::c_int, bytes: usize) -> io::Result<()> {
    if bytes == 0 {
        return Ok(());
    }
    let zeros = [0u8; 64];
    let mut rem = bytes;
    while rem > 0 {
        let chunk = rem.min(zeros.len());
        write_all_fd(fd, &zeros[..chunk])?;
        rem -= chunk;
    }
    Ok(())
}

/// Serializes `tree` into `fd` with 64-byte aligned sections for direct `MAP_PRIVATE` mapping.
pub fn write_snapshot_fd(tree: &ScanTree, fd: libc::c_int) -> bool {
    let res = (|| -> io::Result<()> {
        unsafe {
            libc::lseek(fd, 0, libc::SEEK_SET);
            libc::ftruncate(fd, 0);
        }

        let nodes = tree.storage.base_nodes();
        let names = tree.storage.base_names();
        let child_offsets = tree.storage.base_child_offsets();
        let children = tree.storage.base_children();

        let dir_counts: Vec<(u32, u32)> = tree.dir_item_counts.iter().map(|(&k, &v)| (k, v)).collect();
        let denied = &tree.denied_nodes;

        let nodes_bytes = std::mem::size_of_val(nodes);
        let names_bytes = names.len();
        let child_offsets_bytes = std::mem::size_of_val(child_offsets);
        let children_bytes = std::mem::size_of_val(children);
        let dir_counts_bytes = dir_counts.len() * std::mem::size_of::<(u32, u32)>();
        let denied_bytes = denied.len() * std::mem::size_of::<u32>();

        let mut cursor = align_up(std::mem::size_of::<SnapshotHeader>(), 64);
        let nodes_offset = cursor;
        cursor = align_up(cursor + nodes_bytes, 64);
        let names_offset = cursor;
        cursor = align_up(cursor + names_bytes, 64);
        let child_offsets_offset = cursor;
        cursor = align_up(cursor + child_offsets_bytes, 64);
        let children_offset = cursor;
        cursor = align_up(cursor + children_bytes, 64);
        let dir_counts_offset = cursor;
        cursor = align_up(cursor + dir_counts_bytes, 64);
        let denied_offset = cursor;
        cursor = align_up(cursor + denied_bytes, 64);
        let total_len = cursor;

        let hdr = SnapshotHeader {
            magic: MAGIC,
            version: VERSION,
            _pad: 0,
            nodes_offset: nodes_offset as u64,
            nodes_count: nodes.len() as u64,
            names_offset: names_offset as u64,
            names_len: names.len() as u64,
            child_offsets_offset: child_offsets_offset as u64,
            child_offsets_count: child_offsets.len() as u64,
            children_offset: children_offset as u64,
            children_count: children.len() as u64,
            dir_counts_offset: dir_counts_offset as u64,
            dir_counts_count: dir_counts.len() as u64,
            denied_offset: denied_offset as u64,
            denied_count: denied.len() as u64,
            total_len: total_len as u64,
        };

        let hdr_bytes = unsafe {
            std::slice::from_raw_parts(
                &hdr as *const SnapshotHeader as *const u8,
                std::mem::size_of::<SnapshotHeader>(),
            )
        };
        write_all_fd(fd, hdr_bytes)?;
        write_padding_fd(fd, nodes_offset - hdr_bytes.len())?;

        let raw_nodes = unsafe { std::slice::from_raw_parts(nodes.as_ptr() as *const u8, nodes_bytes) };
        write_all_fd(fd, raw_nodes)?;
        write_padding_fd(fd, names_offset - (nodes_offset + nodes_bytes))?;

        write_all_fd(fd, names)?;
        write_padding_fd(fd, child_offsets_offset - (names_offset + names_bytes))?;

        let raw_co = unsafe {
            std::slice::from_raw_parts(child_offsets.as_ptr() as *const u8, child_offsets_bytes)
        };
        write_all_fd(fd, raw_co)?;
        write_padding_fd(fd, children_offset - (child_offsets_offset + child_offsets_bytes))?;

        let raw_ch = unsafe {
            std::slice::from_raw_parts(children.as_ptr() as *const u8, children_bytes)
        };
        write_all_fd(fd, raw_ch)?;
        write_padding_fd(fd, dir_counts_offset - (children_offset + children_bytes))?;

        let raw_dc = unsafe {
            std::slice::from_raw_parts(dir_counts.as_ptr() as *const u8, dir_counts_bytes)
        };
        write_all_fd(fd, raw_dc)?;
        write_padding_fd(fd, denied_offset - (dir_counts_offset + dir_counts_bytes))?;

        let raw_dn = unsafe { std::slice::from_raw_parts(denied.as_ptr() as *const u8, denied_bytes) };
        write_all_fd(fd, raw_dn)?;
        write_padding_fd(fd, total_len - (denied_offset + denied_bytes))?;

        let _ = io::stdout().flush();
        Ok(())
    })();

    res.is_ok()
}

/// Maps a snapshot FD via `MAP_PRIVATE` (`PROT_READ | PROT_WRITE`) into a live `ScanTree`.
pub fn open_mmap_fd(fd: libc::c_int) -> Option<ScanTree> {
    if fd < 0 {
        return None;
    }
    let mut st = unsafe { std::mem::zeroed::<libc::stat>() };
    if unsafe { libc::fstat(fd, &mut st) } != 0 {
        return None;
    }
    let file_len = st.st_size as usize;
    if file_len < std::mem::size_of::<SnapshotHeader>() {
        return None;
    }

    let mapped = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            file_len,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE,
            fd,
            0,
        )
    };
    if mapped == libc::MAP_FAILED || mapped.is_null() {
        return None;
    }

    let ptr = mapped as *mut u8;
    let hdr = unsafe { std::ptr::read(ptr as *const SnapshotHeader) };
    if hdr.magic != MAGIC || hdr.version != VERSION || (hdr.total_len as usize) > file_len {
        unsafe {
            libc::munmap(mapped, file_len);
        }
        return None;
    }

    // Load side-tables into compact heap maps (tiny compared to nodes/names).
    let mut dir_item_counts = FxHashMap::with_capacity_and_hasher(
        hdr.dir_counts_count as usize,
        Default::default(),
    );
    let dc_slice = unsafe {
        std::slice::from_raw_parts(
            ptr.add(hdr.dir_counts_offset as usize) as *const (u32, u32),
            hdr.dir_counts_count as usize,
        )
    };
    for &(k, v) in dc_slice {
        dir_item_counts.insert(k, v);
    }

    let denied_slice = unsafe {
        std::slice::from_raw_parts(
            ptr.add(hdr.denied_offset as usize) as *const u32,
            hdr.denied_count as usize,
        )
    };
    let denied_nodes = denied_slice.to_vec();

    let storage = ArenaStorage::MmapCow {
        ptr,
        len: file_len,
        nodes_offset: hdr.nodes_offset as usize,
        nodes_count: hdr.nodes_count as usize,
        names_offset: hdr.names_offset as usize,
        names_len: hdr.names_len as usize,
        child_offsets_offset: hdr.child_offsets_offset as usize,
        child_offsets_count: hdr.child_offsets_count as usize,
        children_offset: hdr.children_offset as usize,
        children_count: hdr.children_count as usize,
    };

    Some(ScanTree {
        storage,
        dir_item_counts,
        denied_nodes,
        appended_nodes: Vec::new(),
        appended_names: Vec::new(),
        rescan_children_override: FxHashMap::default(),
        visible_cache: None,
    })
}
