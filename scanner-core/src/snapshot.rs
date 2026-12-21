//! 64-byte aligned binary snapshot writer and zero-copy `MAP_PRIVATE` COW mmap loader
//! for the SoA + Parent-Grouped + LZ4-Blocked `ScanTree` format (`DDSNAP02`).

use crate::names::NameCache;
use crate::node::FileNode;
use crate::tree::{ArenaStorage, DirEntryMeta, ScanTree};
use rustc_hash::FxHashMap;
use std::io::{self, Write};

/// Unmaps a COW snapshot view on the current OS.
pub fn unmap_cow(ptr: *mut u8, len: usize) {
    #[cfg(unix)]
    unsafe {
        libc::munmap(ptr as *mut libc::c_void, len);
    }
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Memory::UnmapViewOfFile(
            windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS {
                Value: ptr as *mut _,
            },
        );
        let _ = len;
    }
}

const MAGIC: [u8; 8] = *b"DDSNAP02";
const VERSION: u32 = 3;

#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct SnapshotHeader {
    magic: [u8; 8],
    version: u32,
    _pad: u32,
    node_count: u64,
    size_lo_offset: u64,
    parent_offset: u64,
    name_ref_offset: u64,
    name_len_offset: u64,
    flags_offset: u64,
    dirs_offset: u64,
    dirs_count: u64,
    names_data_offset: u64,
    names_data_len: u64,
    names_offsets_offset: u64,
    names_offsets_count: u64,
    large_sizes_offset: u64,
    large_sizes_count: u64,
    denied_offset: u64,
    denied_count: u64,
    long_names_offset: u64,
    long_names_count: u64,
    appended_nodes_offset: u64,
    appended_nodes_count: u64,
    appended_names_offset: u64,
    appended_names_len: u64,
    appended_counts_offset: u64,
    appended_counts_count: u64,
    override_offset: u64,
    override_count: u64,
    total_len: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LargeSizeEntry {
    node_id: u32,
    _pad: u32,
    size_bytes: u64,
}

#[inline]
fn align_up(val: usize, align: usize) -> usize {
    (val + (align - 1)) & !(align - 1)
}

#[cfg(unix)]
struct FdWriter(libc::c_int);

#[cfg(unix)]
impl Write for FdWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let rc = unsafe { libc::write(self.0, buf.as_ptr() as *const libc::c_void, buf.len()) };
        if rc < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(rc as usize)
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn write_padding<W: Write>(w: &mut W, bytes: usize) -> io::Result<()> {
    if bytes == 0 {
        return Ok(());
    }
    let zeros = [0u8; 64];
    let mut rem = bytes;
    while rem > 0 {
        let chunk = rem.min(zeros.len());
        w.write_all(&zeros[..chunk])?;
        rem -= chunk;
    }
    Ok(())
}

fn write_slice_section<W: Write, T>(w: &mut W, slice: &[T], pad_after: usize) -> io::Result<()> {
    let byte_len = std::mem::size_of_val(slice);
    if byte_len > 0 {
        let raw = unsafe { std::slice::from_raw_parts(slice.as_ptr() as *const u8, byte_len) };
        w.write_all(raw)?;
    }
    write_padding(w, pad_after)
}

/// Serializes `tree` into any writer with 64-byte aligned SoA sections.
pub fn write_snapshot<W: Write>(tree: &ScanTree, w: &mut W) -> bool {
    write_snapshot_inner(tree, w).is_ok()
}

/// Serializes `tree` into `fd` with 64-byte aligned SoA sections for direct `MAP_PRIVATE` mapping.
#[cfg(unix)]
pub fn write_snapshot_fd(tree: &ScanTree, fd: libc::c_int) -> bool {
    unsafe {
        libc::lseek(fd, 0, libc::SEEK_SET);
        libc::ftruncate(fd, 0);
    }
    let mut w = FdWriter(fd);
    write_snapshot(tree, &mut w)
}

fn write_snapshot_inner<W: Write>(tree: &ScanTree, w: &mut W) -> io::Result<()> {
    let res = (|| -> io::Result<()> {

        let size_lo = tree.storage.size_lo();
        let parent = tree.storage.parent();
        let name_ref = tree.storage.name_ref();
        let name_len = tree.storage.name_len();
        let flags = tree.storage.flags();
        let dirs = tree.storage.dirs();
        let names_data = tree.storage.names_data();
        let names_offsets = tree.storage.names_offsets();

        let large_sizes: Vec<LargeSizeEntry> = tree
            .large_sizes
            .iter()
            .map(|(&node_id, &size_bytes)| LargeSizeEntry {
                node_id,
                _pad: 0,
                size_bytes,
            })
            .collect();
        let denied = &tree.denied_nodes;
        let long_names_blob = encode_long_names(&tree.long_names);
        let appended_nodes = tree.appended_nodes.as_slice();
        let appended_names = tree.appended_names.as_slice();
        let appended_counts = encode_u32_map_bytes(&tree.appended_item_counts);
        let override_blob = encode_child_overrides(&tree.mutated_children_override);

        let mut cursor = align_up(std::mem::size_of::<SnapshotHeader>(), 64);

        let size_lo_offset = cursor;
        let size_lo_bytes = std::mem::size_of_val(size_lo);
        cursor = align_up(cursor + size_lo_bytes, 64);

        let parent_offset = cursor;
        let parent_bytes = std::mem::size_of_val(parent);
        cursor = align_up(cursor + parent_bytes, 64);

        let name_ref_offset = cursor;
        let name_ref_bytes = std::mem::size_of_val(name_ref);
        cursor = align_up(cursor + name_ref_bytes, 64);

        let name_len_offset = cursor;
        let name_len_bytes = std::mem::size_of_val(name_len);
        cursor = align_up(cursor + name_len_bytes, 64);

        let flags_offset = cursor;
        let flags_bytes = std::mem::size_of_val(flags);
        cursor = align_up(cursor + flags_bytes, 64);

        let dirs_offset = cursor;
        let dirs_bytes = std::mem::size_of_val(dirs);
        cursor = align_up(cursor + dirs_bytes, 64);

        let names_data_offset = cursor;
        let names_data_bytes = names_data.len();
        cursor = align_up(cursor + names_data_bytes, 64);

        let names_offsets_offset = cursor;
        let names_offsets_bytes = std::mem::size_of_val(names_offsets);
        cursor = align_up(cursor + names_offsets_bytes, 64);

        let large_sizes_offset = cursor;
        let large_sizes_bytes = std::mem::size_of_val(large_sizes.as_slice());
        cursor = align_up(cursor + large_sizes_bytes, 64);

        let denied_offset = cursor;
        let denied_bytes = std::mem::size_of_val(denied.as_slice());
        cursor = align_up(cursor + denied_bytes, 64);

        let long_names_offset = cursor;
        let long_names_bytes = long_names_blob.len();
        cursor = align_up(cursor + long_names_bytes, 64);

        let appended_nodes_offset = cursor;
        let appended_nodes_bytes = std::mem::size_of_val(appended_nodes);
        cursor = align_up(cursor + appended_nodes_bytes, 64);

        let appended_names_offset = cursor;
        let appended_names_bytes = appended_names.len();
        cursor = align_up(cursor + appended_names_bytes, 64);

        let appended_counts_offset = cursor;
        let appended_counts_bytes = appended_counts.len();
        cursor = align_up(cursor + appended_counts_bytes, 64);

        let override_offset = cursor;
        let override_bytes = override_blob.len();
        cursor = align_up(cursor + override_bytes, 64);

        let total_len = cursor;

        let hdr = SnapshotHeader {
            magic: MAGIC,
            version: VERSION,
            _pad: 0,
            node_count: size_lo.len() as u64,
            size_lo_offset: size_lo_offset as u64,
            parent_offset: parent_offset as u64,
            name_ref_offset: name_ref_offset as u64,
            name_len_offset: name_len_offset as u64,
            flags_offset: flags_offset as u64,
            dirs_offset: dirs_offset as u64,
            dirs_count: dirs.len() as u64,
            names_data_offset: names_data_offset as u64,
            names_data_len: names_data_bytes as u64,
            names_offsets_offset: names_offsets_offset as u64,
            names_offsets_count: names_offsets.len() as u64,
            large_sizes_offset: large_sizes_offset as u64,
            large_sizes_count: large_sizes.len() as u64,
            denied_offset: denied_offset as u64,
            denied_count: denied.len() as u64,
            long_names_offset: long_names_offset as u64,
            long_names_count: tree.long_names.len() as u64,
            appended_nodes_offset: appended_nodes_offset as u64,
            appended_nodes_count: appended_nodes.len() as u64,
            appended_names_offset: appended_names_offset as u64,
            appended_names_len: appended_names_bytes as u64,
            appended_counts_offset: appended_counts_offset as u64,
            appended_counts_count: tree.appended_item_counts.len() as u64,
            override_offset: override_offset as u64,
            override_count: tree.mutated_children_override.len() as u64,
            total_len: total_len as u64,
        };

        let hdr_bytes = unsafe {
            std::slice::from_raw_parts(
                &hdr as *const SnapshotHeader as *const u8,
                std::mem::size_of::<SnapshotHeader>(),
            )
        };
        w.write_all(hdr_bytes)?;
        write_padding(w, size_lo_offset - hdr_bytes.len())?;

        write_slice_section(w, size_lo, parent_offset - (size_lo_offset + size_lo_bytes))?;
        write_slice_section(w, parent, name_ref_offset - (parent_offset + parent_bytes))?;
        write_slice_section(w, name_ref, name_len_offset - (name_ref_offset + name_ref_bytes))?;
        write_slice_section(w, name_len, flags_offset - (name_len_offset + name_len_bytes))?;
        write_slice_section(w, flags, dirs_offset - (flags_offset + flags_bytes))?;
        write_slice_section(w, dirs, names_data_offset - (dirs_offset + dirs_bytes))?;
        write_slice_section(
            w,
            names_data,
            names_offsets_offset - (names_data_offset + names_data_bytes),
        )?;
        write_slice_section(
            w,
            names_offsets,
            large_sizes_offset - (names_offsets_offset + names_offsets_bytes),
        )?;
        write_slice_section(
            w,
            large_sizes.as_slice(),
            denied_offset - (large_sizes_offset + large_sizes_bytes),
        )?;
        write_slice_section(
            w,
            denied.as_slice(),
            long_names_offset - (denied_offset + denied_bytes),
        )?;
        write_slice_section(
            w,
            long_names_blob.as_slice(),
            appended_nodes_offset - (long_names_offset + long_names_bytes),
        )?;
        write_slice_section(
            w,
            appended_nodes,
            appended_names_offset - (appended_nodes_offset + appended_nodes_bytes),
        )?;
        write_slice_section(
            w,
            appended_names,
            appended_counts_offset - (appended_names_offset + appended_names_bytes),
        )?;
        write_slice_section(
            w,
            appended_counts.as_slice(),
            override_offset - (appended_counts_offset + appended_counts_bytes),
        )?;
        write_slice_section(
            w,
            override_blob.as_slice(),
            total_len - (override_offset + override_bytes),
        )?;

        Ok(())
    })();

    res
}

/// Maps a `DDSNAP02` snapshot FD via `MAP_PRIVATE` (`PROT_READ | PROT_WRITE`) into a live `ScanTree`.
#[cfg(unix)]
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

    unsafe { tree_from_mapped(mapped as *mut u8, file_len) }
}

/// Builds a `ScanTree` from an already-mapped COW view. Unmaps on header mismatch.
///
/// # Safety
/// `ptr` must point at `file_len` writable mapped bytes that stay alive for the returned tree.
pub unsafe fn tree_from_mapped(ptr: *mut u8, file_len: usize) -> Option<ScanTree> {
    let hdr = unsafe { std::ptr::read(ptr as *const SnapshotHeader) };
    if hdr.magic != MAGIC || hdr.version != VERSION || (hdr.total_len as usize) > file_len {
        unmap_cow(ptr, file_len);
        return None;
    }

    let mut large_sizes = FxHashMap::with_capacity_and_hasher(
        hdr.large_sizes_count as usize,
        Default::default(),
    );
    if hdr.large_sizes_count > 0 {
        let ls_slice = unsafe {
            std::slice::from_raw_parts(
                ptr.add(hdr.large_sizes_offset as usize) as *const LargeSizeEntry,
                hdr.large_sizes_count as usize,
            )
        };
        for entry in ls_slice {
            large_sizes.insert(entry.node_id, entry.size_bytes);
        }
    }

    let denied_nodes = if hdr.denied_count > 0 {
        unsafe {
            std::slice::from_raw_parts(
                ptr.add(hdr.denied_offset as usize) as *const u32,
                hdr.denied_count as usize,
            )
            .to_vec()
        }
    } else {
        Vec::new()
    };

    let storage = ArenaStorage::MmapCow {
        ptr,
        len: file_len,
        node_count: hdr.node_count as usize,
        size_lo_offset: hdr.size_lo_offset as usize,
        parent_offset: hdr.parent_offset as usize,
        name_ref_offset: hdr.name_ref_offset as usize,
        name_len_offset: hdr.name_len_offset as usize,
        flags_offset: hdr.flags_offset as usize,
        dirs_offset: hdr.dirs_offset as usize,
        dirs_count: hdr.dirs_count as usize,
        names_data_offset: hdr.names_data_offset as usize,
        names_data_len: hdr.names_data_len as usize,
        names_offsets_offset: hdr.names_offsets_offset as usize,
        names_offsets_count: hdr.names_offsets_count as usize,
    };

    // Sanity check DirEntryMeta alignment in case of corrupted file.
    // `%` keeps this compiling on toolchains before `is_multiple_of`.
    #[allow(unknown_lints, clippy::manual_is_multiple_of)]
    if (hdr.dirs_offset as usize) % std::mem::align_of::<DirEntryMeta>() != 0 {
        drop(storage);
        return None;
    }

    let long_names = decode_long_names(ptr, file_len, hdr.long_names_offset, hdr.long_names_count);
    let appended_nodes = read_pod_vec::<FileNode>(
        ptr,
        file_len,
        hdr.appended_nodes_offset,
        hdr.appended_nodes_count,
    );
    let appended_names = read_bytes(ptr, file_len, hdr.appended_names_offset, hdr.appended_names_len);
    let appended_item_counts = decode_u32_map_bytes(
        ptr,
        file_len,
        hdr.appended_counts_offset,
        hdr.appended_counts_count,
    );
    let mutated_children_override =
        decode_child_overrides(ptr, file_len, hdr.override_offset, hdr.override_count);

    Some(ScanTree {
        storage,
        large_sizes,
        long_names,
        name_cache: NameCache::new(),
        denied_nodes,
        appended_nodes,
        appended_names,
        appended_item_counts,
        mutated_children_override,
        visible_cache: None,
    })
}

fn encode_long_names(map: &FxHashMap<u32, Box<[u8]>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_unstable_by_key(|(id, _)| **id);
    for (id, name) in entries {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name);
    }
    out
}

fn encode_u32_map_bytes(map: &FxHashMap<u32, u32>) -> Vec<u8> {
    let mut entries: Vec<_> = map.iter().map(|(&k, &v)| (k, v)).collect();
    entries.sort_unstable_by_key(|e| e.0);
    let mut out = Vec::with_capacity(entries.len() * 8);
    for (k, v) in entries {
        out.extend_from_slice(&k.to_le_bytes());
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn encode_child_overrides(map: &FxHashMap<u32, Vec<u32>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_unstable_by_key(|(id, _)| **id);
    for (parent, kids) in entries {
        out.extend_from_slice(&parent.to_le_bytes());
        out.extend_from_slice(&(kids.len() as u32).to_le_bytes());
        for id in kids {
            out.extend_from_slice(&id.to_le_bytes());
        }
    }
    out
}

fn slice_ok(file_len: usize, offset: u64, bytes: u64) -> Option<(usize, usize)> {
    let off = offset as usize;
    let n = bytes as usize;
    if off > file_len || n > file_len.saturating_sub(off) {
        return None;
    }
    Some((off, n))
}

fn read_bytes(ptr: *mut u8, file_len: usize, offset: u64, len: u64) -> Vec<u8> {
    let Some((off, n)) = slice_ok(file_len, offset, len) else {
        return Vec::new();
    };
    if n == 0 {
        return Vec::new();
    }
    unsafe { std::slice::from_raw_parts(ptr.add(off), n).to_vec() }
}

fn read_pod_vec<T: Copy>(ptr: *mut u8, file_len: usize, offset: u64, count: u64) -> Vec<T> {
    let bytes = count.saturating_mul(std::mem::size_of::<T>() as u64);
    let Some((off, n)) = slice_ok(file_len, offset, bytes) else {
        return Vec::new();
    };
    if n == 0 {
        return Vec::new();
    }
    unsafe { std::slice::from_raw_parts(ptr.add(off) as *const T, count as usize).to_vec() }
}

fn decode_long_names(
    ptr: *mut u8,
    file_len: usize,
    offset: u64,
    count: u64,
) -> FxHashMap<u32, Box<[u8]>> {
    let mut map = FxHashMap::with_capacity_and_hasher(count as usize, Default::default());
    let blob = read_bytes(ptr, file_len, offset, (file_len as u64).saturating_sub(offset));
    let mut i = 0usize;
    for _ in 0..count {
        if i + 8 > blob.len() {
            break;
        }
        let id = u32::from_le_bytes(blob[i..i + 4].try_into().unwrap());
        let len = u32::from_le_bytes(blob[i + 4..i + 8].try_into().unwrap()) as usize;
        i += 8;
        if i + len > blob.len() {
            break;
        }
        map.insert(id, blob[i..i + len].into());
        i += len;
    }
    map
}

fn decode_u32_map_bytes(
    ptr: *mut u8,
    file_len: usize,
    offset: u64,
    count: u64,
) -> FxHashMap<u32, u32> {
    let mut map = FxHashMap::with_capacity_and_hasher(count as usize, Default::default());
    let blob = read_bytes(ptr, file_len, offset, count.saturating_mul(8));
    let mut i = 0usize;
    for _ in 0..count {
        if i + 8 > blob.len() {
            break;
        }
        let k = u32::from_le_bytes(blob[i..i + 4].try_into().unwrap());
        let v = u32::from_le_bytes(blob[i + 4..i + 8].try_into().unwrap());
        map.insert(k, v);
        i += 8;
    }
    map
}

fn decode_child_overrides(
    ptr: *mut u8,
    file_len: usize,
    offset: u64,
    count: u64,
) -> FxHashMap<u32, Vec<u32>> {
    let mut map = FxHashMap::with_capacity_and_hasher(count as usize, Default::default());
    let blob = read_bytes(ptr, file_len, offset, (file_len as u64).saturating_sub(offset));
    let mut i = 0usize;
    for _ in 0..count {
        if i + 8 > blob.len() {
            break;
        }
        let parent = u32::from_le_bytes(blob[i..i + 4].try_into().unwrap());
        let n = u32::from_le_bytes(blob[i + 4..i + 8].try_into().unwrap()) as usize;
        i += 8;
        let bytes = n.saturating_mul(4);
        if i + bytes > blob.len() {
            break;
        }
        let mut kids = Vec::with_capacity(n);
        for _ in 0..n {
            kids.push(u32::from_le_bytes(blob[i..i + 4].try_into().unwrap()));
            i += 4;
        }
        map.insert(parent, kids);
    }
    map
}

/// Writes a named pagefile-backed mapping for unelevated UI handoff on Windows.
#[cfg(windows)]
pub fn write_snapshot_named(tree: &ScanTree, mapping_name_utf8: &str) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_WRITE, PAGE_READWRITE,
        MEMORY_MAPPED_VIEW_ADDRESS,
    };
    let mut bytes = Vec::new();
    if !write_snapshot(tree, &mut bytes) {
        return false;
    }
    let wide: Vec<u16> = mapping_name_utf8
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let mut sd = std::ptr::null_mut();
        let sa = user_mapping_sa(&mut sd);
        let handle = CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            sa.as_ref().map(|s| s as *const _).unwrap_or(std::ptr::null()),
            PAGE_READWRITE,
            0,
            bytes.len() as u32,
            wide.as_ptr(),
        );
        if !sd.is_null() {
            windows_sys::Win32::Foundation::LocalFree(sd as _);
        }
        if handle.is_null() {
            return false;
        }
        let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, bytes.len());
        if view.Value.is_null() {
            CloseHandle(handle);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), view.Value as *mut u8, bytes.len());
        UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: view.Value });
        // Keep the section alive for the UI by leaking the handle for process lifetime of the helper.
        // shortcut: helper process exits after handoff; GUI holds its own OpenFileMapping handle.
        let _ = handle;
        true
    }
}

/// Grants the calling user SID `FILE_MAP_READ | FILE_MAP_COPY` on the named section.
#[cfg(windows)]
fn user_mapping_sa(
    sd_out: &mut windows_sys::Win32::Security::PSECURITY_DESCRIPTOR,
) -> Option<windows_sys::Win32::Security::SECURITY_ATTRIBUTES> {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut needed = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr() as *mut _,
            needed,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_str = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid_str) == 0 {
            return None;
        }
        let sid = {
            let mut n = 0usize;
            while *sid_str.add(n) != 0 {
                n += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(sid_str, n))
        };
        LocalFree(sid_str as _);
        // FILE_MAP_COPY (0x1) | FILE_MAP_READ (0x4)
        let sddl = format!("D:P(A;;0x5;;;{sid})");
        let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide.as_ptr(),
            SDDL_REVISION_1,
            sd_out,
            std::ptr::null_mut(),
        ) == 0
        {
            return None;
        }
        Some(SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: *sd_out,
            bInheritHandle: 0,
        })
    }
}

#[cfg(windows)]
pub fn open_mmap_named(mapping_name_utf8: &str) -> Option<ScanTree> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{
        MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_COPY, MEMORY_MAPPED_VIEW_ADDRESS,
    };
    let wide: Vec<u16> = mapping_name_utf8
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let handle = OpenFileMappingW(FILE_MAP_COPY, 0, wide.as_ptr());
        if handle.is_null() {
            return None;
        }
        let view = MapViewOfFile(handle, FILE_MAP_COPY, 0, 0, 0);
        CloseHandle(handle);
        if view.Value.is_null() {
            return None;
        }
        let ptr = view.Value as *mut u8;
        let hdr = std::ptr::read(ptr as *const SnapshotHeader);
        let file_len = hdr.total_len as usize;
        if file_len < std::mem::size_of::<SnapshotHeader>() {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: view.Value });
            return None;
        }
        // SAFETY: view stays mapped for the ScanTree lifetime
        tree_from_mapped(ptr, file_len)
    }
}
