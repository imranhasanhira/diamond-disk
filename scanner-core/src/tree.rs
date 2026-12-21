//! Ultra-compact SoA + Parent-Grouped + LZ4-Blocked `ScanTree` with `ArenaStorage`
//! (`Owned` + `MmapCow`), dir-only sorted table, hard-link deduplication, bottom-up roll-up,
//! Hidden Space virtual nodes, `node_id`-stable mutations, and O(1) filtered pagination cache.

use crate::names::{BlockedNameWriter, NameCache};
use crate::node::{
    unpack_ref, FileNode, ThreadArena, FLAG_DELETED, FLAG_DIR, FLAG_PERM_DENIED, FLAG_VIRTUAL,
    NO_PARENT,
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

/// Compact 16-byte directory entry in the sorted dir-only table.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirEntryMeta {
    pub node_id: u32,
    pub first_child: u32,
    pub child_count: u32,
    pub item_count: u32,
}

const _: () = assert!(std::mem::size_of::<DirEntryMeta>() == 16);

/// Column-by-column heap memory report for `scanner-bench --print-rss`.
#[derive(Clone, Copy, Debug, Default)]
pub struct TreeMemoryBreakdown {
    pub node_count: usize,
    pub dir_count: usize,
    pub size_lo_bytes: usize,
    pub large_sizes_bytes: usize,
    pub parent_bytes: usize,
    pub name_ref_bytes: usize,
    pub name_len_bytes: usize,
    pub flags_bytes: usize,
    pub dirs_bytes: usize,
    pub names_compressed_bytes: usize,
    pub names_offsets_bytes: usize,
    pub total_bytes: usize,
}

/// Calls macOS `malloc_zone_pressure_relief` to return freed heap pages to the OS immediately.
#[cfg(target_os = "macos")]
#[inline]
pub fn macos_pressure_relief() {
    extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut libc::c_void, goal: libc::size_t)
            -> libc::size_t;
    }
    unsafe {
        malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

#[inline]
pub fn release_unused_memory() {
    crate::platform::reclaim_os_memory();
}

/// Backing storage for the merged SoA arena.
pub enum ArenaStorage {
    Owned {
        size_lo: Vec<u32>,
        parent: Vec<u32>,
        name_ref: Vec<u32>,
        name_len: Vec<u8>,
        flags: Vec<u16>,
        dirs: Vec<DirEntryMeta>,
        names_data: Vec<u8>,
        names_offsets: Vec<u32>,
    },
    /// Zero-copy `MAP_PRIVATE` COW mapping (`PROT_READ | PROT_WRITE`).
    MmapCow {
        ptr: *mut u8,
        len: usize,
        node_count: usize,
        size_lo_offset: usize,
        parent_offset: usize,
        name_ref_offset: usize,
        name_len_offset: usize,
        flags_offset: usize,
        dirs_offset: usize,
        dirs_count: usize,
        names_data_offset: usize,
        names_data_len: usize,
        names_offsets_offset: usize,
        names_offsets_count: usize,
    },
}

unsafe impl Send for ArenaStorage {}
unsafe impl Sync for ArenaStorage {}

impl Drop for ArenaStorage {
    fn drop(&mut self) {
        if let ArenaStorage::MmapCow { ptr, len, .. } = *self {
            if !ptr.is_null() && len > 0 {
                crate::snapshot::unmap_cow(ptr, len);
            }
        }
    }
}

impl ArenaStorage {
    #[inline]
    pub fn base_node_count(&self) -> usize {
        match self {
            ArenaStorage::Owned { size_lo, .. } => size_lo.len(),
            ArenaStorage::MmapCow { node_count, .. } => *node_count,
        }
    }

    #[inline]
    pub fn size_lo(&self) -> &[u32] {
        match self {
            ArenaStorage::Owned { size_lo, .. } => size_lo,
            ArenaStorage::MmapCow {
                ptr,
                size_lo_offset,
                node_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts(ptr.add(*size_lo_offset) as *const u32, *node_count)
            },
        }
    }

    #[inline]
    pub fn size_lo_mut(&mut self) -> &mut [u32] {
        match self {
            ArenaStorage::Owned { size_lo, .. } => size_lo,
            ArenaStorage::MmapCow {
                ptr,
                size_lo_offset,
                node_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts_mut(ptr.add(*size_lo_offset) as *mut u32, *node_count)
            },
        }
    }

    #[inline]
    pub fn parent(&self) -> &[u32] {
        match self {
            ArenaStorage::Owned { parent, .. } => parent,
            ArenaStorage::MmapCow {
                ptr,
                parent_offset,
                node_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts(ptr.add(*parent_offset) as *const u32, *node_count)
            },
        }
    }

    #[inline]
    pub fn name_ref(&self) -> &[u32] {
        match self {
            ArenaStorage::Owned { name_ref, .. } => name_ref,
            ArenaStorage::MmapCow {
                ptr,
                name_ref_offset,
                node_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts(ptr.add(*name_ref_offset) as *const u32, *node_count)
            },
        }
    }

    #[inline]
    pub fn name_len(&self) -> &[u8] {
        match self {
            ArenaStorage::Owned { name_len, .. } => name_len,
            ArenaStorage::MmapCow {
                ptr,
                name_len_offset,
                node_count,
                ..
            } => unsafe { std::slice::from_raw_parts(ptr.add(*name_len_offset), *node_count) },
        }
    }

    #[inline]
    pub fn flags(&self) -> &[u16] {
        match self {
            ArenaStorage::Owned { flags, .. } => flags,
            ArenaStorage::MmapCow {
                ptr,
                flags_offset,
                node_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts(ptr.add(*flags_offset) as *const u16, *node_count)
            },
        }
    }

    #[inline]
    pub fn flags_mut(&mut self) -> &mut [u16] {
        match self {
            ArenaStorage::Owned { flags, .. } => flags,
            ArenaStorage::MmapCow {
                ptr,
                flags_offset,
                node_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts_mut(ptr.add(*flags_offset) as *mut u16, *node_count)
            },
        }
    }

    #[inline]
    pub fn dirs(&self) -> &[DirEntryMeta] {
        match self {
            ArenaStorage::Owned { dirs, .. } => dirs,
            ArenaStorage::MmapCow {
                ptr,
                dirs_offset,
                dirs_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts(
                    ptr.add(*dirs_offset) as *const DirEntryMeta,
                    *dirs_count,
                )
            },
        }
    }

    #[inline]
    pub fn dirs_mut(&mut self) -> &mut [DirEntryMeta] {
        match self {
            ArenaStorage::Owned { dirs, .. } => dirs,
            ArenaStorage::MmapCow {
                ptr,
                dirs_offset,
                dirs_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts_mut(
                    ptr.add(*dirs_offset) as *mut DirEntryMeta,
                    *dirs_count,
                )
            },
        }
    }

    #[inline]
    pub fn names_data(&self) -> &[u8] {
        match self {
            ArenaStorage::Owned { names_data, .. } => names_data,
            ArenaStorage::MmapCow {
                ptr,
                names_data_offset,
                names_data_len,
                ..
            } => unsafe {
                std::slice::from_raw_parts(ptr.add(*names_data_offset), *names_data_len)
            },
        }
    }

    #[inline]
    pub fn names_offsets(&self) -> &[u32] {
        match self {
            ArenaStorage::Owned { names_offsets, .. } => names_offsets,
            ArenaStorage::MmapCow {
                ptr,
                names_offsets_offset,
                names_offsets_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts(
                    ptr.add(*names_offsets_offset) as *const u32,
                    *names_offsets_count,
                )
            },
        }
    }
}

/// Single-entry cache for filtered pagination on large directories (> 1,024 children).
pub(crate) struct VisibleChildrenCache {
    parent_id: u32,
    include_hidden: bool,
    node_ids: Vec<u32>,
}

/// Merged, ultra-compact, `node_id`-stable disk tree.
pub struct ScanTree {
    pub storage: ArenaStorage,
    /// Overflow map only for nodes whose exact byte size is `>= u32::MAX` (4 GiB).
    pub large_sizes: FxHashMap<u32, u64>,
    /// Rare overflow map only for filenames/target paths exceeding 255 UTF-8 bytes.
    pub long_names: FxHashMap<u32, Box<[u8]>>,
    /// Thread-safe 16-slot LRU cache of decompressed 64 KiB filename blocks.
    pub name_cache: NameCache,
    /// Pre-indexed permission-denied nodes sorted by path depth.
    pub denied_nodes: Vec<u32>,
    /// Heap overlay for `rescan_node` and synthetic nodes appended after merge.
    pub appended_nodes: Vec<FileNode>,
    pub appended_names: Vec<u8>,
    pub appended_item_counts: FxHashMap<u32, u32>,
    /// Child-order overrides populated only for directories mutated post-merge (or containing `"Hidden Space"`).
    pub mutated_children_override: FxHashMap<u32, Vec<u32>>,
    pub(crate) visible_cache: Option<VisibleChildrenCache>,
}

impl ScanTree {
    /// Streaming consume-and-drop merge into a parent-grouped SoA + LZ4-blocked `ScanTree`.
    pub fn merge(arenas: Vec<ThreadArena>, total_volume_used_bytes: u64) -> Self {
        let mut base_offsets = [0u32; 16];
        let mut total_nodes = 1usize; // node 0 = synthetic virtual root
        let mut total_compressed_bytes = 0usize;
        let mut total_blocks = 1usize; // block 0 starts with root "/"

        for arena in &arenas {
            base_offsets[arena.arena_id as usize] = total_nodes as u32;
            total_nodes += arena.len();
            total_compressed_bytes += arena.names.approx_bytes();
            total_blocks += 4;
        }

        // Staging SoA buffers (consumed and dropped right after scatter).
        let mut st_size_lo = Vec::with_capacity(total_nodes);
        let mut st_large_sizes: FxHashMap<u32, u64> = FxHashMap::default();
        let mut st_parent = Vec::with_capacity(total_nodes);
        let mut st_name_ref = Vec::with_capacity(total_nodes);
        let mut st_name_len = Vec::with_capacity(total_nodes);
        let mut st_flags = Vec::with_capacity(total_nodes);
        let mut st_long_names: FxHashMap<u32, Box<[u8]>> = FxHashMap::default();

        // Merged LZ4-blocked filename buffer.
        let mut merged_names_data = Vec::with_capacity(total_compressed_bytes);
        let mut merged_names_offsets = Vec::with_capacity(total_blocks + 1);
        merged_names_offsets.push(0u32);

        // Node 0: synthetic virtual root "/"
        let mut root_writer = BlockedNameWriter::new();
        let (root_nref, root_nlen) = root_writer.push(b"/");
        let (root_data, root_offsets) = root_writer.finish();
        merged_names_data.extend_from_slice(&root_data);
        for &off in &root_offsets[1..] {
            merged_names_offsets.push(off);
        }
        st_size_lo.push(0u32);
        st_parent.push(NO_PARENT);
        st_name_ref.push(root_nref);
        st_name_len.push(root_nlen);
        st_flags.push(FLAG_DIR | FLAG_VIRTUAL);

        let mut all_hardlinks: Vec<(u64, u64, u32)> = Vec::new();

        // Consume one arena at a time and drop immediately to minimize merge peak RAM.
        for arena in arenas {
            let aid = arena.arena_id as usize;
            let node_base = base_offsets[aid];
            let block_base = (merged_names_offsets.len() - 1) as u32;
            let data_base = merged_names_data.len() as u32;

            let ThreadArena {
                arena_id: _,
                size_lo,
                large_sizes,
                parent,
                name_ref,
                name_len,
                flags,
                names,
                long_names,
                hardlink_candidates,
            } = arena;

            let (a_data, a_offsets) = names.finish();
            merged_names_data.extend_from_slice(&a_data);
            for &off in &a_offsets[1..] {
                merged_names_offsets.push(data_base + off);
            }
            drop(a_data);
            drop(a_offsets);

            for hl in hardlink_candidates {
                all_hardlinks.push((hl.dev, hl.file_id, node_base + hl.local_node_idx));
            }
            for (local_idx, sz) in large_sizes {
                st_large_sizes.insert(node_base + local_idx, sz);
            }
            for (local_idx, lname) in long_names {
                st_long_names.insert(node_base + local_idx, lname);
            }

            st_size_lo.extend_from_slice(&size_lo);
            drop(size_lo);

            st_name_len.extend_from_slice(&name_len);
            drop(name_len);

            st_flags.extend_from_slice(&flags);
            drop(flags);

            for p in parent {
                if p == NO_PARENT {
                    st_parent.push(0);
                } else {
                    let (pa, pidx) = unpack_ref(p);
                    st_parent.push(base_offsets[pa as usize] + pidx);
                }
            }

            for r in name_ref {
                let bid = (r >> 16) + block_base;
                let off = r & 0xFFFF;
                debug_assert!(bid <= u16::MAX as u32, "exceeded 65536 merged filename blocks");
                st_name_ref.push((bid << 16) | off);
            }
        }

        // Hard-link deduplication: keep first seen (dev, file_id), zero subsequent duplicates.
        if !all_hardlinks.is_empty() {
            let mut seen =
                FxHashSet::with_capacity_and_hasher(all_hardlinks.len(), Default::default());
            for (dev, file_id, global_id) in all_hardlinks {
                if !seen.insert((dev, file_id)) {
                    let idx = global_id as usize;
                    if idx < st_size_lo.len() {
                        st_size_lo[idx] = 0;
                        st_large_sizes.remove(&global_id);
                    }
                }
            }
        }

        let n_nodes = st_size_lo.len();

        // Build temporary CSR child index strictly for roll-up and BFS parent-grouped reordering.
        let mut counts = vec![0u32; n_nodes];
        for &p in &st_parent[1..] {
            if (p as usize) < n_nodes {
                counts[p as usize] += 1;
            }
        }
        let mut offsets = vec![0u32; n_nodes + 1];
        for i in 0..n_nodes {
            offsets[i + 1] = offsets[i] + counts[i];
        }
        let mut tmp_children = vec![0u32; offsets[n_nodes] as usize];
        let mut write_cursor = offsets[..n_nodes].to_vec();
        for (id, &p) in st_parent.iter().enumerate().skip(1) {
            let pi = p as usize;
            if pi < n_nodes {
                let pos = write_cursor[pi] as usize;
                tmp_children[pos] = id as u32;
                write_cursor[pi] += 1;
            }
        }
        drop(counts);
        drop(write_cursor);

        // BFS topological order for bottom-up roll-up.
        let mut order = Vec::with_capacity(n_nodes);
        let mut queue = VecDeque::new();
        queue.push_back(0u32);
        while let Some(id) = queue.pop_front() {
            order.push(id);
            let s = offsets[id as usize] as usize;
            let e = offsets[id as usize + 1] as usize;
            for &cid in &tmp_children[s..e] {
                if (st_flags[cid as usize] & FLAG_DIR) != 0 {
                    queue.push_back(cid);
                }
            }
        }

        let mut st_item_counts: FxHashMap<u32, u32> = FxHashMap::default();
        for &id in order.iter().rev() {
            let s = offsets[id as usize] as usize;
            let e = offsets[id as usize + 1] as usize;
            let mut sum_size = 0u64;
            let mut sum_items = 0u32;
            for &cid in &tmp_children[s..e] {
                let ci = cid as usize;
                let lo = st_size_lo[ci];
                let csize = if lo == u32::MAX {
                    st_large_sizes.get(&cid).copied().unwrap_or(u32::MAX as u64)
                } else {
                    lo as u64
                };
                sum_size = sum_size.saturating_add(csize);
                if (st_flags[ci] & FLAG_DIR) != 0 {
                    sum_items = sum_items
                        .saturating_add(st_item_counts.get(&cid).copied().unwrap_or(0))
                        .saturating_add(1);
                } else {
                    sum_items = sum_items.saturating_add(1);
                }
            }
            if sum_size >= u32::MAX as u64 {
                st_size_lo[id as usize] = u32::MAX;
                st_large_sizes.insert(id, sum_size);
            } else {
                st_size_lo[id as usize] = sum_size as u32;
                st_large_sizes.remove(&id);
            }
            st_item_counts.insert(id, sum_items);
        }
        drop(order);

        // Sort each directory's staging children descending by rolled-up size BEFORE assigning final IDs.
        for id in 0..n_nodes {
            let s = offsets[id] as usize;
            let e = offsets[id + 1] as usize;
            if e - s > 1 {
                tmp_children[s..e].sort_unstable_by(|&a, &b| {
                    let sa = if st_size_lo[a as usize] == u32::MAX {
                        st_large_sizes.get(&a).copied().unwrap_or(u32::MAX as u64)
                    } else {
                        st_size_lo[a as usize] as u64
                    };
                    let sb = if st_size_lo[b as usize] == u32::MAX {
                        st_large_sizes.get(&b).copied().unwrap_or(u32::MAX as u64)
                    } else {
                        st_size_lo[b as usize] as u64
                    };
                    sb.cmp(&sa)
                });
            }
        }

        // Assign parent-grouped contiguous IDs in BFS order.
        let mut old_to_new = vec![0u32; n_nodes];
        let mut next_slot = 1u32; // 0 is synthetic virtual root
        let mut dirs: Vec<DirEntryMeta> = Vec::with_capacity(st_item_counts.len());
        queue.push_back(0u32);

        while let Some(old_id) = queue.pop_front() {
            let new_id = old_to_new[old_id as usize];
            let s = offsets[old_id as usize] as usize;
            let e = offsets[old_id as usize + 1] as usize;
            let count = (e - s) as u32;
            let first_child = next_slot;
            if count > 0 {
                for (k, &old_cid) in tmp_children[s..e].iter().enumerate() {
                    let new_cid = first_child + (k as u32);
                    old_to_new[old_cid as usize] = new_cid;
                    if (st_flags[old_cid as usize] & FLAG_DIR) != 0 {
                        queue.push_back(old_cid);
                    }
                }
                next_slot += count;
            }
            if (st_flags[old_id as usize] & FLAG_DIR) != 0 {
                dirs.push(DirEntryMeta {
                    node_id: new_id,
                    first_child,
                    child_count: count,
                    item_count: st_item_counts.get(&old_id).copied().unwrap_or(0),
                });
            }
        }
        drop(queue);
        drop(tmp_children);
        drop(offsets);
        drop(st_item_counts);

        // Scatter SoA columns directly into final compact buffers.
        let mut size_lo = vec![0u32; n_nodes];
        let mut parent = vec![NO_PARENT; n_nodes];
        let mut name_ref = vec![0u32; n_nodes];
        let mut name_len = vec![0u8; n_nodes];
        let mut flags = vec![0u16; n_nodes];

        for old_id in 0..n_nodes {
            let ni = old_to_new[old_id] as usize;
            size_lo[ni] = st_size_lo[old_id];
            let op = st_parent[old_id];
            parent[ni] = if op == NO_PARENT {
                NO_PARENT
            } else {
                old_to_new[op as usize]
            };
            name_ref[ni] = st_name_ref[old_id];
            name_len[ni] = st_name_len[old_id];
            flags[ni] = st_flags[old_id];
        }
        drop(st_size_lo);
        drop(st_parent);
        drop(st_name_ref);
        drop(st_name_len);
        drop(st_flags);

        let mut large_sizes = FxHashMap::with_capacity_and_hasher(st_large_sizes.len(), Default::default());
        for (old_id, sz) in st_large_sizes {
            large_sizes.insert(old_to_new[old_id as usize], sz);
        }
        let mut long_names = FxHashMap::with_capacity_and_hasher(st_long_names.len(), Default::default());
        for (old_id, nm) in st_long_names {
            long_names.insert(old_to_new[old_id as usize], nm);
        }
        drop(old_to_new);

        // Keep `dirs` strictly sorted by `node_id` for O(log D) binary search.
        dirs.sort_unstable_by_key(|d| d.node_id);

        // Collect denied nodes sorted by path depth.
        let mut denied_with_depth: Vec<(u32, u32)> = Vec::new();
        for (id, &fl) in flags.iter().enumerate() {
            if (fl & FLAG_PERM_DENIED) != 0 {
                let mut depth = 0u32;
                let mut cur = parent[id];
                while cur != NO_PARENT && (cur as usize) < n_nodes {
                    depth += 1;
                    cur = parent[cur as usize];
                }
                denied_with_depth.push((depth, id as u32));
            }
        }
        denied_with_depth.sort_unstable();
        let mut denied_nodes: Vec<u32> = denied_with_depth.into_iter().map(|(_, id)| id).collect();

        // Shrink all retained vectors.
        size_lo.shrink_to_fit();
        parent.shrink_to_fit();
        name_ref.shrink_to_fit();
        name_len.shrink_to_fit();
        flags.shrink_to_fit();
        dirs.shrink_to_fit();
        merged_names_data.shrink_to_fit();
        merged_names_offsets.shrink_to_fit();
        denied_nodes.shrink_to_fit();
        large_sizes.shrink_to_fit();
        long_names.shrink_to_fit();

        let mut tree = Self {
            storage: ArenaStorage::Owned {
                size_lo,
                parent,
                name_ref,
                name_len,
                flags,
                dirs,
                names_data: merged_names_data,
                names_offsets: merged_names_offsets,
            },
            large_sizes,
            long_names,
            name_cache: NameCache::new(),
            denied_nodes,
            appended_nodes: Vec::new(),
            appended_names: Vec::new(),
            appended_item_counts: FxHashMap::default(),
            mutated_children_override: FxHashMap::default(),
            visible_cache: None,
        };

        // Add synthetic "Hidden Space" virtual node ONLY for volume root scans.
        if total_volume_used_bytes > 0 {
            let root_bytes = tree.node_size(0);
            let hidden_bytes = total_volume_used_bytes.saturating_sub(root_bytes);
            if hidden_bytes > 0 {
                let attach_parent = match tree.dir_meta(0) {
                    Some(m) if m.child_count == 1 => m.first_child,
                    _ => 0,
                };
                let mut updated = tree.raw_children_vec(attach_parent);
                let name_off = tree.appended_names.len() as u32;
                let label = b"Hidden Space";
                tree.appended_names.extend_from_slice(label);
                let new_id = tree.total_node_count() as u32;
                tree.appended_nodes.push(FileNode {
                    size_bytes: hidden_bytes,
                    parent: attach_parent,
                    name_offset: name_off,
                    name_len: label.len() as u16,
                    flags: FLAG_VIRTUAL,
                });
                updated.push(new_id);
                updated.sort_unstable_by_key(|&b| std::cmp::Reverse(tree.node_size(b)));
                tree.mutated_children_override.insert(attach_parent, updated);
            }
        }

        release_unused_memory();
        tree
    }

    pub fn memory_breakdown(&self) -> TreeMemoryBreakdown {
        let node_count = self.storage.base_node_count();
        let dir_count = self.storage.dirs().len();
        let size_lo_bytes = std::mem::size_of_val(self.storage.size_lo());
        let large_sizes_bytes = self.large_sizes.capacity()
            * (std::mem::size_of::<u32>() + std::mem::size_of::<u64>() + 1);
        let parent_bytes = std::mem::size_of_val(self.storage.parent());
        let name_ref_bytes = std::mem::size_of_val(self.storage.name_ref());
        let name_len_bytes = std::mem::size_of_val(self.storage.name_len());
        let flags_bytes = std::mem::size_of_val(self.storage.flags());
        let dirs_bytes = std::mem::size_of_val(self.storage.dirs());
        let names_compressed_bytes = self.storage.names_data().len();
        let names_offsets_bytes = std::mem::size_of_val(self.storage.names_offsets());
        let total_bytes = size_lo_bytes
            + large_sizes_bytes
            + parent_bytes
            + name_ref_bytes
            + name_len_bytes
            + flags_bytes
            + dirs_bytes
            + names_compressed_bytes
            + names_offsets_bytes;
        TreeMemoryBreakdown {
            node_count,
            dir_count,
            size_lo_bytes,
            large_sizes_bytes,
            parent_bytes,
            name_ref_bytes,
            name_len_bytes,
            flags_bytes,
            dirs_bytes,
            names_compressed_bytes,
            names_offsets_bytes,
            total_bytes,
        }
    }

    #[inline]
    pub fn total_node_count(&self) -> usize {
        self.storage.base_node_count() + self.appended_nodes.len()
    }

    #[inline]
    pub fn base_node_count(&self) -> usize {
        self.storage.base_node_count()
    }

    #[inline]
    pub fn dir_meta(&self, node_id: u32) -> Option<DirEntryMeta> {
        let dirs = self.storage.dirs();
        let idx = dirs.binary_search_by_key(&node_id, |d| d.node_id).ok()?;
        Some(dirs[idx])
    }

    #[inline]
    fn dir_meta_idx(&self, node_id: u32) -> Option<usize> {
        self.storage
            .dirs()
            .binary_search_by_key(&node_id, |d| d.node_id)
            .ok()
    }

    #[inline]
    pub fn node_size(&self, node_id: u32) -> u64 {
        let base_len = self.storage.base_node_count();
        let idx = node_id as usize;
        if idx < base_len {
            let lo = self.storage.size_lo()[idx];
            if lo == u32::MAX {
                self.large_sizes.get(&node_id).copied().unwrap_or(u32::MAX as u64)
            } else {
                lo as u64
            }
        } else {
            self.appended_nodes
                .get(idx - base_len)
                .map(|n| n.size_bytes)
                .unwrap_or(0)
        }
    }

    #[inline]
    fn set_node_size(&mut self, node_id: u32, size: u64) {
        let base_len = self.storage.base_node_count();
        let idx = node_id as usize;
        if idx < base_len {
            if size >= u32::MAX as u64 {
                self.storage.size_lo_mut()[idx] = u32::MAX;
                self.large_sizes.insert(node_id, size);
            } else {
                self.storage.size_lo_mut()[idx] = size as u32;
                self.large_sizes.remove(&node_id);
            }
        } else if let Some(n) = self.appended_nodes.get_mut(idx - base_len) {
            n.size_bytes = size;
        }
    }

    #[inline]
    pub fn node_flags(&self, node_id: u32) -> u16 {
        let base_len = self.storage.base_node_count();
        let idx = node_id as usize;
        if idx < base_len {
            self.storage.flags()[idx]
        } else {
            self.appended_nodes
                .get(idx - base_len)
                .map(|n| n.flags)
                .unwrap_or(0)
        }
    }

    #[inline]
    pub fn node_parent(&self, node_id: u32) -> u32 {
        let base_len = self.storage.base_node_count();
        let idx = node_id as usize;
        if idx < base_len {
            self.storage.parent()[idx]
        } else {
            self.appended_nodes
                .get(idx - base_len)
                .map(|n| n.parent)
                .unwrap_or(NO_PARENT)
        }
    }

    /// Materializes a 24-byte `FileNode` DTO for C FFI transfer.
    #[inline]
    pub fn node(&self, node_id: u32) -> Option<FileNode> {
        let base_len = self.storage.base_node_count();
        let idx = node_id as usize;
        if idx < base_len {
            let lo = self.storage.size_lo()[idx];
            let size_bytes = if lo == u32::MAX {
                self.large_sizes.get(&node_id).copied().unwrap_or(u32::MAX as u64)
            } else {
                lo as u64
            };
            let nlen = if let Some(long) = self.long_names.get(&node_id) {
                long.len().min(u16::MAX as usize) as u16
            } else {
                self.storage.name_len()[idx] as u16
            };
            Some(FileNode {
                size_bytes,
                parent: self.storage.parent()[idx],
                name_offset: self.storage.name_ref()[idx],
                name_len: nlen,
                flags: self.storage.flags()[idx],
            })
        } else {
            self.appended_nodes.get(idx - base_len).copied()
        }
    }

    /// Passes the UTF-8 name slice of `node_id` to `f` (hitting the 16-slot LRU cache).
    #[inline]
    pub fn with_node_name<R>(&self, node_id: u32, f: impl FnOnce(&[u8]) -> R) -> R {
        let base_len = self.storage.base_node_count();
        let idx = node_id as usize;
        if idx < base_len {
            if let Some(long) = self.long_names.get(&node_id) {
                return f(long);
            }
            let nref = self.storage.name_ref()[idx];
            let nlen = self.storage.name_len()[idx];
            self.name_cache.with_name(
                self.storage.names_data(),
                self.storage.names_offsets(),
                nref,
                nlen,
                f,
            )
        } else if let Some(n) = self.appended_nodes.get(idx - base_len) {
            let s = n.name_offset as usize;
            let e = (s + n.name_len as usize).min(self.appended_names.len());
            f(&self.appended_names[s..e])
        } else {
            f(&[])
        }
    }

    /// Returns an owned copy of `node_id`'s filename bytes.
    pub fn node_name(&self, node_id: u32) -> Vec<u8> {
        self.with_node_name(node_id, |b| b.to_vec())
    }

    /// Copies the raw child IDs of `parent_id` into a temporary Vec (zero-alloc if small).
    fn raw_children_vec(&self, parent_id: u32) -> Vec<u32> {
        if let Some(ov) = self.mutated_children_override.get(&parent_id) {
            return ov.clone();
        }
        if let Some(meta) = self.dir_meta(parent_id) {
            let end = meta.first_child.saturating_add(meta.child_count);
            return (meta.first_child..end).collect();
        }
        Vec::new()
    }

    #[inline]
    fn raw_child_count(&self, parent_id: u32) -> usize {
        if let Some(ov) = self.mutated_children_override.get(&parent_id) {
            return ov.len();
        }
        self.dir_meta(parent_id)
            .map(|m| m.child_count as usize)
            .unwrap_or(0)
    }

    /// Reconstructs the full POSIX path of `node_id` on demand by walking `parent` pointers.
    pub fn reconstruct_path(&self, node_id: u32, out_buf: &mut Vec<u8>) {
        out_buf.clear();
        if node_id == 0 {
            out_buf.push(b'/');
            return;
        }
        let mut parts: Vec<Vec<u8>> = Vec::with_capacity(16);
        let mut cur = node_id;
        let total = self.total_node_count();
        let mut guard = 0usize;
        while cur != 0 && cur != NO_PARENT && (cur as usize) < total && guard < 1024 {
            parts.push(self.node_name(cur));
            cur = self.node_parent(cur);
            guard += 1;
        }
        for (i, part) in parts.iter().rev().enumerate() {
            if i == 0 {
                out_buf.extend_from_slice(part);
            } else {
                if !out_buf.ends_with(b"/") {
                    out_buf.push(b'/');
                }
                out_buf.extend_from_slice(part);
            }
        }
    }

    /// Returns visible (non-deleted, optionally including hidden) child IDs,
    /// using a single-entry cache for large directories (> 1,024 children).
    pub fn get_children_page(
        &mut self,
        parent_id: u32,
        offset: u32,
        limit: u32,
        include_hidden: bool,
    ) -> (Vec<u32>, usize) {
        let raw_len = self.raw_child_count(parent_id);
        let is_visible = |tree: &ScanTree, cid: u32| -> bool {
            let fl = tree.node_flags(cid);
            (fl & FLAG_DELETED) == 0 && (include_hidden || (fl & 2 /* FLAG_HIDDEN */) == 0)
        };

        if raw_len > 1_024 {
            let cache_hit = self
                .visible_cache
                .as_ref()
                .map(|c| c.parent_id == parent_id && c.include_hidden == include_hidden)
                .unwrap_or(false);
            if !cache_hit {
                let ids: Vec<u32> = if let Some(ov) = self.mutated_children_override.get(&parent_id)
                {
                    ov.iter()
                        .copied()
                        .filter(|&cid| is_visible(self, cid))
                        .collect()
                } else if let Some(meta) = self.dir_meta(parent_id) {
                    (meta.first_child..meta.first_child + meta.child_count)
                        .filter(|&cid| is_visible(self, cid))
                        .collect()
                } else {
                    Vec::new()
                };
                self.visible_cache = Some(VisibleChildrenCache {
                    parent_id,
                    include_hidden,
                    node_ids: ids,
                });
            }
            let cached = &self.visible_cache.as_ref().unwrap().node_ids;
            let total = cached.len();
            let s = (offset as usize).min(total);
            let e = s.saturating_add(limit as usize).min(total);
            return (cached[s..e].to_vec(), total);
        }

        let mut visible = Vec::with_capacity(raw_len);
        if let Some(ov) = self.mutated_children_override.get(&parent_id) {
            for &cid in ov {
                if is_visible(self, cid) {
                    visible.push(cid);
                }
            }
        } else if let Some(meta) = self.dir_meta(parent_id) {
            for cid in meta.first_child..meta.first_child + meta.child_count {
                if is_visible(self, cid) {
                    visible.push(cid);
                }
            }
        }
        let total = visible.len();
        let s = (offset as usize).min(total);
        let e = s.saturating_add(limit as usize).min(total);
        (visible[s..e].to_vec(), total)
    }

    pub fn get_child_count(&mut self, parent_id: u32, include_hidden: bool) -> usize {
        self.get_children_page(parent_id, 0, 0, include_hidden).1
    }

    pub fn item_count(&self, node_id: u32) -> u32 {
        let total = self.total_node_count();
        if (node_id as usize) >= total {
            return 0;
        }
        let fl = self.node_flags(node_id);
        if (fl & FLAG_DIR) != 0 {
            if let Some(&cnt) = self.appended_item_counts.get(&node_id) {
                return cnt;
            }
            self.dir_meta(node_id).map(|m| m.item_count).unwrap_or(0)
        } else {
            1
        }
    }

    fn set_item_count(&mut self, node_id: u32, count: u32) {
        if let Some(idx) = self.dir_meta_idx(node_id) {
            self.storage.dirs_mut()[idx].item_count = count;
        } else {
            self.appended_item_counts.insert(node_id, count);
        }
    }

    fn set_flag_deleted(&mut self, node_id: u32) {
        let base_len = self.storage.base_node_count();
        let idx = node_id as usize;
        if idx < base_len {
            self.storage.flags_mut()[idx] |= FLAG_DELETED;
        } else if let Some(n) = self.appended_nodes.get_mut(idx - base_len) {
            n.flags |= FLAG_DELETED;
        }
    }

    /// Marks `node_id` and its subtree `FLAG_DELETED`, updating ancestor totals and sort order
    /// without shifting any existing `node_id`.
    pub fn mark_deleted(&mut self, node_id: u32) -> bool {
        if node_id == 0 || (node_id as usize) >= self.total_node_count() {
            return false;
        }
        let flags = self.node_flags(node_id);
        if (flags & (FLAG_DELETED | FLAG_VIRTUAL)) != 0 {
            return false;
        }
        let parent_id = self.node_parent(node_id);
        let size_delta = self.node_size(node_id);
        let items_delta = if (flags & FLAG_DIR) != 0 {
            self.item_count(node_id).saturating_add(1)
        } else {
            1
        };

        // Flag subtree deleted iteratively.
        let mut stack = vec![node_id];
        while let Some(id) = stack.pop() {
            self.set_flag_deleted(id);
            for cid in self.raw_children_vec(id) {
                if (self.node_flags(cid) & FLAG_DELETED) == 0 {
                    stack.push(cid);
                }
            }
        }

        // Propagate deltas upward and re-sort each affected ancestor via override.
        let mut cur = parent_id;
        let mut guard = 0usize;
        while cur != NO_PARENT && (cur as usize) < self.total_node_count() && guard < 1024 {
            let new_sz = self.node_size(cur).saturating_sub(size_delta);
            self.set_node_size(cur, new_sz);
            let new_cnt = self.item_count(cur).saturating_sub(items_delta);
            self.set_item_count(cur, new_cnt);
            self.sort_children_of(cur);
            cur = self.node_parent(cur);
            guard += 1;
        }

        self.visible_cache = None;
        true
    }

    fn sort_children_of(&mut self, parent_id: u32) {
        let mut kids = self.raw_children_vec(parent_id);
        if kids.len() <= 1 {
            return;
        }
        kids.sort_unstable_by_key(|&b| std::cmp::Reverse(self.node_size(b)));
        self.mutated_children_override.insert(parent_id, kids);
    }

    /// Path of a real directory that can be rescanned. `None` if `node_id` is not one.
    pub fn rescan_target(&self, node_id: u32) -> Option<Vec<u8>> {
        if node_id == 0 || (node_id as usize) >= self.total_node_count() {
            return None;
        }
        let flags = self.node_flags(node_id);
        if (flags & FLAG_VIRTUAL) != 0 || (flags & FLAG_DIR) == 0 {
            return None;
        }
        let mut path_buf = Vec::new();
        self.reconstruct_path(node_id, &mut path_buf);
        Some(path_buf)
    }

    /// Replaces `node_id`'s children with `sub`, keeping `node_id` stable.
    /// Call only after the disk walk has finished, so a failed walk leaves the old children.
    pub fn apply_rescan_subtree(&mut self, node_id: u32, sub: &ScanTree) -> bool {
        if self.rescan_target(node_id).is_none() {
            return false;
        }
        let parent_id = self.node_parent(node_id);
        let sub_root_id = sub.raw_children_vec(0).first().copied().unwrap_or(0);

        // Flag old children deleted.
        for cid in self.raw_children_vec(node_id) {
            let mut stack = vec![cid];
            while let Some(id) = stack.pop() {
                self.set_flag_deleted(id);
                for k in self.raw_children_vec(id) {
                    if (self.node_flags(k) & FLAG_DELETED) == 0 {
                        stack.push(k);
                    }
                }
            }
        }

        let old_size = self.node_size(node_id);
        let old_items = self.item_count(node_id);

        let new_size = sub.node_size(sub_root_id);
        let new_items = sub.item_count(sub_root_id);

        // Append subtree into overlay.
        let base_id = self.total_node_count() as u32;
        let mut id_map = FxHashMap::default();
        let mut direct_children = Vec::new();
        let mut queue = VecDeque::new();
        for cid in sub.raw_children_vec(sub_root_id) {
            queue.push_back((cid, node_id));
        }

        while let Some((sub_id, new_parent)) = queue.pop_front() {
            let Some(sn) = sub.node(sub_id) else {
                continue;
            };
            let sname = sub.node_name(sub_id);
            let name_off = self.appended_names.len() as u32;
            self.appended_names.extend_from_slice(&sname);
            let new_id = base_id + (id_map.len() as u32);
            id_map.insert(sub_id, new_id);
            self.appended_nodes.push(FileNode {
                size_bytes: sn.size_bytes,
                parent: new_parent,
                name_offset: name_off,
                name_len: sname.len().min(u16::MAX as usize) as u16,
                flags: sn.flags,
            });
            if new_parent == node_id {
                direct_children.push(new_id);
            }
            if sn.is_dir() {
                self.appended_item_counts
                    .insert(new_id, sub.item_count(sub_id));
                for k in sub.raw_children_vec(sub_id) {
                    queue.push_back((k, new_id));
                }
            }
        }

        for (&sub_id, &new_id) in &id_map {
            let kids: Vec<u32> = sub
                .raw_children_vec(sub_id)
                .into_iter()
                .filter_map(|k| id_map.get(&k).copied())
                .collect();
            if !kids.is_empty() {
                self.mutated_children_override.insert(new_id, kids);
            }
        }

        direct_children.sort_unstable_by_key(|&b| std::cmp::Reverse(self.node_size(b)));
        self.mutated_children_override
            .insert(node_id, direct_children);

        self.set_node_size(node_id, new_size);
        self.set_item_count(node_id, new_items);

        let mut cur = parent_id;
        let mut guard = 0usize;
        while cur != NO_PARENT && (cur as usize) < self.total_node_count() && guard < 1024 {
            let updated_sz = self
                .node_size(cur)
                .saturating_sub(old_size)
                .saturating_add(new_size);
            self.set_node_size(cur, updated_sz);
            let updated_cnt = self
                .item_count(cur)
                .saturating_sub(old_items)
                .saturating_add(new_items);
            self.set_item_count(cur, updated_cnt);
            self.sort_children_of(cur);
            cur = self.node_parent(cur);
            guard += 1;
        }

        self.visible_cache = None;
        true
    }

    /// Rescans `node_id` on disk using the heap overlay (preserving `node_id` stability).
    /// The disk walk happens before any child is marked deleted.
    pub fn rescan_node(&mut self, node_id: u32) -> bool {
        let Some(path_buf) = self.rescan_target(node_id) else {
            return false;
        };
        if !crate::platform::path_exists(&path_buf) {
            return self.mark_deleted(node_id);
        }

        let progress = std::sync::Arc::new(crate::progress::ProgressCounters::new(0));
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (arenas, state) = crate::pool::run_scan(
            vec![path_buf],
            FxHashSet::default(),
            4,
            progress,
            cancel,
        );
        if state != crate::progress::ScanState::Done {
            return false;
        }
        let sub = ScanTree::merge(arenas, 0);
        self.apply_rescan_subtree(node_id, &sub)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::FLAG_PACKAGE;
    use crate::pool::run_scan;
    use crate::progress::ProgressCounters;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    #[test]
    fn dedup_hardlinks_counts_once() {
        let base = std::env::temp_dir().join(format!("dd_dedup_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let orig = base.join("orig.bin");
        std::fs::write(&orig, vec![7u8; 64 * 1024]).unwrap();
        std::fs::hard_link(&orig, base.join("hl1.bin")).unwrap();
        std::fs::hard_link(&orig, base.join("hl2.bin")).unwrap();

        let (arenas, _) = run_scan(
            vec![base.to_string_lossy().as_bytes().to_vec()],
            FxHashSet::default(),
            2,
            Arc::new(ProgressCounters::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let mut tree = ScanTree::merge(arenas, 0);
        let root_size = tree.node_size(0);
        assert!((64 * 1024..128 * 1024).contains(&root_size));
        let (kids, count) = tree.get_children_page(1, 0, 10, true);
        assert_eq!(count, 3);
        assert_eq!(kids.len(), 3);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn large_sizes_over_4gib_preserved() {
        let mut arena = ThreadArena::new(0);
        let root = arena.push_node(NO_PARENT, b"/vol", 0, FLAG_DIR);
        let big_size = 5u64 * 1024 * 1024 * 1024 + 12345;
        let _big = arena.push_node(arena.packed_ref(root), b"huge.iso", big_size, 0);
        let _small = arena.push_node(arena.packed_ref(root), b"tiny.txt", 42, 0);

        let mut tree = ScanTree::merge(vec![arena], 0);
        assert_eq!(tree.node_size(0), big_size + 42);
        let (kids, count) = tree.get_children_page(1, 0, 10, true);
        assert_eq!(count, 2);
        assert_eq!(tree.node_size(kids[0]), big_size);
        assert_eq!(tree.node_size(kids[1]), 42);
        assert_eq!(tree.node_name(kids[0]), b"huge.iso");
    }

    #[test]
    fn packages_rollup_and_mutations() {
        let base = std::env::temp_dir().join(format!("dd_tree_mut_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Test.photoslibrary/originals")).unwrap();
        std::fs::write(
            base.join("Test.photoslibrary/originals/a.heic"),
            vec![1u8; 16_384],
        )
        .unwrap();
        std::fs::write(base.join("small.txt"), b"hi").unwrap();

        let (arenas, _) = run_scan(
            vec![base.to_string_lossy().as_bytes().to_vec()],
            FxHashSet::default(),
            2,
            Arc::new(ProgressCounters::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let mut tree = ScanTree::merge(arenas, 0);
        let (kids, _) = tree.get_children_page(1, 0, 10, true);
        let pkg_id = kids[0];
        let pkg_node = tree.node(pkg_id).unwrap();
        assert_ne!(pkg_node.flags & FLAG_PACKAGE, 0);
        assert!(pkg_node.size_bytes >= 16_384);

        let mut pbuf = Vec::new();
        tree.reconstruct_path(pkg_id, &mut pbuf);
        assert!(String::from_utf8_lossy(&pbuf).ends_with("Test.photoslibrary"));

        let before = tree.node_size(1);
        assert!(tree.mark_deleted(pkg_id));
        let after = tree.node_size(1);
        assert!(after < before);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rollup_hidden_space_for_volume_scan_only() {
        let mut arena = ThreadArena::new(0);
        let r = arena.push_node(NO_PARENT, b"/", 0, FLAG_DIR);
        let _ = arena.push_node(arena.packed_ref(r), b"file.bin", 1000, 0);

        let mut sub_tree = ScanTree::merge(vec![arena], 0);
        assert_eq!(sub_tree.get_child_count(1, true), 1);

        let mut arena2 = ThreadArena::new(0);
        let r2 = arena2.push_node(NO_PARENT, b"/", 0, FLAG_DIR);
        let _ = arena2.push_node(arena2.packed_ref(r2), b"file.bin", 1000, 0);
        let mut vol_tree = ScanTree::merge(vec![arena2], 5000);
        let (kids, count) = vol_tree.get_children_page(1, 0, 10, true);
        assert_eq!(count, 2);
        let hidden = vol_tree.node(kids[0]).unwrap();
        assert_ne!(hidden.flags & FLAG_VIRTUAL, 0);
        assert_eq!(hidden.size_bytes, 4000);
    }

    #[test]
    fn children_sorted_descending_and_rescan_keeps_ids() {
        let base = std::env::temp_dir().join(format!("dd_tree_rescan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("small.bin"), vec![1u8; 1024]).unwrap();
        std::fs::write(base.join("large.bin"), vec![2u8; 32_768]).unwrap();

        let (arenas, _) = run_scan(
            vec![base.to_string_lossy().as_bytes().to_vec()],
            FxHashSet::default(),
            2,
            Arc::new(ProgressCounters::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let mut tree = ScanTree::merge(arenas, 0);
        let (kids, _) = tree.get_children_page(1, 0, 10, true);
        assert_eq!(kids.len(), 2);
        assert!(tree.node_size(kids[0]) >= tree.node_size(kids[1]));
        let stable_root = 1u32;
        let old_small = kids
            .iter()
            .copied()
            .find(|&id| tree.node_name(id) == b"small.bin")
            .unwrap();

        std::fs::write(base.join("added.bin"), vec![3u8; 2048]).unwrap();
        assert!(tree.rescan_node(stable_root));
        let (after, _) = tree.get_children_page(stable_root, 0, 10, true);
        assert!(after.iter().any(|&id| tree.node_name(id) == b"added.bin"));
        assert!(tree.node(old_small).is_some());
        assert_eq!(tree.node_flags(old_small) & crate::node::FLAG_DELETED, crate::node::FLAG_DELETED);

        let _ = std::fs::remove_dir_all(&base);
    }
}
