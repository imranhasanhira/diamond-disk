//! Post-merge `ScanTree` with `ArenaStorage` (`Owned` + `MmapCow`), CSR child index,
//! hard-link deduplication, bottom-up roll-up, Hidden Space virtual nodes,
//! `node_id`-stable live mutations (`mark_deleted`, `rescan_node`), and O(1) filtered pagination cache.

use crate::node::{
    unpack_ref, FileNode, ThreadArena, FLAG_DELETED, FLAG_DIR, FLAG_VIRTUAL, NO_PARENT,
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

/// Backing storage for the merged arena.
pub enum ArenaStorage {
    Owned {
        nodes: Vec<FileNode>,
        names: Vec<u8>,
        child_offsets: Vec<u32>,
        children: Vec<u32>,
    },
    /// Zero-copy `MAP_PRIVATE` COW mapping (`PROT_READ | PROT_WRITE`).
    /// Mutations touch COW pages in-place without SIGSEGV or upfront copying.
    MmapCow {
        ptr: *mut u8,
        len: usize,
        nodes_offset: usize,
        nodes_count: usize,
        names_offset: usize,
        names_len: usize,
        child_offsets_offset: usize,
        child_offsets_count: usize,
        children_offset: usize,
        children_count: usize,
    },
}

unsafe impl Send for ArenaStorage {}
unsafe impl Sync for ArenaStorage {}

impl Drop for ArenaStorage {
    fn drop(&mut self) {
        if let ArenaStorage::MmapCow { ptr, len, .. } = *self {
            if !ptr.is_null() && len > 0 {
                unsafe {
                    libc::munmap(ptr as *mut libc::c_void, len);
                }
            }
        }
    }
}

impl ArenaStorage {
    #[inline]
    pub fn base_nodes(&self) -> &[FileNode] {
        match self {
            ArenaStorage::Owned { nodes, .. } => nodes,
            ArenaStorage::MmapCow {
                ptr,
                nodes_offset,
                nodes_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts(ptr.add(*nodes_offset) as *const FileNode, *nodes_count)
            },
        }
    }

    #[inline]
    pub fn base_nodes_mut(&mut self) -> &mut [FileNode] {
        match self {
            ArenaStorage::Owned { nodes, .. } => nodes,
            ArenaStorage::MmapCow {
                ptr,
                nodes_offset,
                nodes_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts_mut(ptr.add(*nodes_offset) as *mut FileNode, *nodes_count)
            },
        }
    }

    #[inline]
    pub fn base_names(&self) -> &[u8] {
        match self {
            ArenaStorage::Owned { names, .. } => names,
            ArenaStorage::MmapCow {
                ptr,
                names_offset,
                names_len,
                ..
            } => unsafe { std::slice::from_raw_parts(ptr.add(*names_offset), *names_len) },
        }
    }

    #[inline]
    pub fn base_child_offsets(&self) -> &[u32] {
        match self {
            ArenaStorage::Owned { child_offsets, .. } => child_offsets,
            ArenaStorage::MmapCow {
                ptr,
                child_offsets_offset,
                child_offsets_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts(
                    ptr.add(*child_offsets_offset) as *const u32,
                    *child_offsets_count,
                )
            },
        }
    }

    #[inline]
    pub fn base_children(&self) -> &[u32] {
        match self {
            ArenaStorage::Owned { children, .. } => children,
            ArenaStorage::MmapCow {
                ptr,
                children_offset,
                children_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts(ptr.add(*children_offset) as *const u32, *children_count)
            },
        }
    }

    #[inline]
    pub fn base_children_mut(&mut self) -> &mut [u32] {
        match self {
            ArenaStorage::Owned { children, .. } => children,
            ArenaStorage::MmapCow {
                ptr,
                children_offset,
                children_count,
                ..
            } => unsafe {
                std::slice::from_raw_parts_mut(ptr.add(*children_offset) as *mut u32, *children_count)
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

/// Merged, queryable, `node_id`-stable disk tree.
pub struct ScanTree {
    pub storage: ArenaStorage,
    /// Directory-only item counts (keeps regular files at strictly 24 bytes).
    pub dir_item_counts: FxHashMap<u32, u32>,
    /// Pre-indexed permission-denied nodes sorted by path depth.
    pub denied_nodes: Vec<u32>,
    /// Heap overlay for `rescan_node` and synthetic nodes appended after merge (keeps `mmap` fixed).
    pub appended_nodes: Vec<FileNode>,
    pub appended_names: Vec<u8>,
    pub rescan_children_override: FxHashMap<u32, Vec<u32>>,
    pub(crate) visible_cache: Option<VisibleChildrenCache>,
}

impl ScanTree {
    /// Merges per-worker arenas into a single `ScanTree` with synthetic virtual root `0`,
    /// deduplicates hard links, rolls up sizes bottom-up, sorts children descending by size,
    /// and optionally adds a `"Hidden Space"` virtual node on volume root scans.
    pub fn merge(arenas: Vec<ThreadArena>, total_volume_used_bytes: u64) -> Self {
        let mut base_offsets = [0u32; 16];
        let mut total_nodes = 1usize; // node 0 = synthetic virtual root
        let mut total_names = 1usize; // 1 byte name "/"

        for arena in &arenas {
            base_offsets[arena.arena_id as usize] = total_nodes as u32;
            total_nodes += arena.nodes.len();
            total_names += arena.names.len();
        }

        let mut nodes = Vec::with_capacity(total_nodes);
        let mut names = Vec::with_capacity(total_names);

        // Node 0: synthetic virtual root
        names.push(b'/');
        nodes.push(FileNode {
            size_bytes: 0,
            parent: NO_PARENT,
            name_offset: 0,
            name_len: 1,
            flags: FLAG_DIR | FLAG_VIRTUAL,
        });

        let mut all_hardlinks = Vec::new();
        for arena in arenas {
            let aid = arena.arena_id as usize;
            let node_base = base_offsets[aid];
            let name_base = names.len() as u32;

            for hl in arena.hardlink_candidates {
                all_hardlinks.push((hl.dev, hl.file_id, node_base + hl.local_node_idx));
            }

            names.extend_from_slice(&arena.names);

            for mut n in arena.nodes {
                n.name_offset += name_base;
                if n.parent == NO_PARENT {
                    n.parent = 0; // direct child of synthetic virtual root
                } else {
                    let (pa, pidx) = unpack_ref(n.parent);
                    n.parent = base_offsets[pa as usize] + pidx;
                }
                nodes.push(n);
            }
        }

        // Hard-link deduplication: keep first seen (dev, file_id), zero subsequent duplicates.
        if !all_hardlinks.is_empty() {
            let mut seen = FxHashSet::with_capacity_and_hasher(all_hardlinks.len(), Default::default());
            for (dev, file_id, global_id) in all_hardlinks {
                if !seen.insert((dev, file_id)) {
                    if let Some(n) = nodes.get_mut(global_id as usize) {
                        n.size_bytes = 0;
                    }
                }
            }
        }

        let n_nodes = nodes.len();

        // Build CSR child index
        let mut counts = vec![0u32; n_nodes];
        for n in &nodes[1..] {
            if (n.parent as usize) < n_nodes {
                counts[n.parent as usize] += 1;
            }
        }

        let mut child_offsets = vec![0u32; n_nodes + 1];
        for i in 0..n_nodes {
            child_offsets[i + 1] = child_offsets[i] + counts[i];
        }

        let mut children = vec![0u32; child_offsets[n_nodes] as usize];
        let mut write_cursor = child_offsets[..n_nodes].to_vec();
        for (id, n) in nodes.iter().enumerate().skip(1) {
            let p = n.parent as usize;
            if p < n_nodes {
                let pos = write_cursor[p] as usize;
                children[pos] = id as u32;
                write_cursor[p] += 1;
            }
        }

        // Bottom-up roll-up using BFS topological order reversed
        let mut order = Vec::with_capacity(n_nodes);
        let mut queue = VecDeque::new();
        queue.push_back(0u32);
        while let Some(id) = queue.pop_front() {
            order.push(id);
            let s = child_offsets[id as usize] as usize;
            let e = child_offsets[id as usize + 1] as usize;
            for &cid in &children[s..e] {
                if nodes[cid as usize].is_dir() {
                    queue.push_back(cid);
                }
            }
        }

        let mut dir_item_counts = FxHashMap::default();
        for &id in order.iter().rev() {
            let s = child_offsets[id as usize] as usize;
            let e = child_offsets[id as usize + 1] as usize;
            let mut sum_size = 0u64;
            let mut sum_items = 0u32;
            for &cid in &children[s..e] {
                let cn = &nodes[cid as usize];
                sum_size = sum_size.saturating_add(cn.size_bytes);
                if cn.is_dir() {
                    sum_items = sum_items.saturating_add(*dir_item_counts.get(&cid).unwrap_or(&0));
                    sum_items = sum_items.saturating_add(1);
                } else {
                    sum_items = sum_items.saturating_add(1);
                }
            }
            nodes[id as usize].size_bytes = sum_size;
            dir_item_counts.insert(id, sum_items);
        }

        // Collect denied nodes sorted by path depth
        let mut denied_with_depth: Vec<(u32, u32)> = Vec::new();
        for (id, n) in nodes.iter().enumerate() {
            if n.is_perm_denied() {
                let mut depth = 0u32;
                let mut cur = n.parent;
                while cur != NO_PARENT && (cur as usize) < n_nodes {
                    depth += 1;
                    cur = nodes[cur as usize].parent;
                }
                denied_with_depth.push((depth, id as u32));
            }
        }
        denied_with_depth.sort_unstable();
        let denied_nodes: Vec<u32> = denied_with_depth.into_iter().map(|(_, id)| id).collect();

        // Sort each directory's children descending by size_bytes
        for id in 0..n_nodes {
            let s = child_offsets[id] as usize;
            let e = child_offsets[id + 1] as usize;
            if e - s > 1 {
                children[s..e].sort_unstable_by(|&a, &b| {
                    nodes[b as usize].size_bytes.cmp(&nodes[a as usize].size_bytes)
                });
            }
        }

        let mut tree = Self {
            storage: ArenaStorage::Owned {
                nodes,
                names,
                child_offsets,
                children,
            },
            dir_item_counts,
            denied_nodes,
            appended_nodes: Vec::new(),
            appended_names: Vec::new(),
            rescan_children_override: FxHashMap::default(),
            visible_cache: None,
        };

        // Add synthetic "Hidden Space" virtual node ONLY for volume root scans
        if total_volume_used_bytes > 0 {
            let root_bytes = tree.node(0).map(|n| n.size_bytes).unwrap_or(0);
            let hidden_bytes = total_volume_used_bytes.saturating_sub(root_bytes);
            if hidden_bytes > 0 {
                // Attach under the first volume root if single-root, else under synthetic root 0
                let attach_parent = {
                    let s = tree.storage.base_child_offsets()[0] as usize;
                    let e = tree.storage.base_child_offsets()[1] as usize;
                    if e - s == 1 {
                        tree.storage.base_children()[s]
                    } else {
                        0
                    }
                };
                let existing: Vec<u32> = tree.raw_children_slice(attach_parent).to_vec();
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
                let mut updated = existing;
                updated.push(new_id);
                updated.sort_unstable_by(|&a, &b| {
                    let sa = tree.node(a).map(|n| n.size_bytes).unwrap_or(0);
                    let sb = tree.node(b).map(|n| n.size_bytes).unwrap_or(0);
                    sb.cmp(&sa)
                });
                tree.rescan_children_override.insert(attach_parent, updated);
            }
        }

        tree
    }

    #[inline]
    pub fn total_node_count(&self) -> usize {
        self.storage.base_nodes().len() + self.appended_nodes.len()
    }

    #[inline]
    pub fn base_node_count(&self) -> usize {
        self.storage.base_nodes().len()
    }

    #[inline]
    pub fn node(&self, node_id: u32) -> Option<&FileNode> {
        let base_len = self.storage.base_nodes().len();
        let idx = node_id as usize;
        if idx < base_len {
            Some(&self.storage.base_nodes()[idx])
        } else {
            self.appended_nodes.get(idx - base_len)
        }
    }

    #[inline]
    pub fn node_mut(&mut self, node_id: u32) -> Option<&mut FileNode> {
        let base_len = self.storage.base_nodes().len();
        let idx = node_id as usize;
        if idx < base_len {
            Some(&mut self.storage.base_nodes_mut()[idx])
        } else {
            self.appended_nodes.get_mut(idx - base_len)
        }
    }

    #[inline]
    pub fn node_name(&self, node_id: u32) -> &[u8] {
        let base_len = self.storage.base_nodes().len();
        let idx = node_id as usize;
        if idx < base_len {
            let n = &self.storage.base_nodes()[idx];
            let names = self.storage.base_names();
            let s = n.name_offset as usize;
            let e = (s + n.name_len as usize).min(names.len());
            &names[s..e]
        } else if let Some(n) = self.appended_nodes.get(idx - base_len) {
            let s = n.name_offset as usize;
            let e = (s + n.name_len as usize).min(self.appended_names.len());
            &self.appended_names[s..e]
        } else {
            &[]
        }
    }

    #[inline]
    pub fn raw_children_slice(&self, parent_id: u32) -> &[u32] {
        if let Some(ov) = self.rescan_children_override.get(&parent_id) {
            return ov.as_slice();
        }
        let offsets = self.storage.base_child_offsets();
        let idx = parent_id as usize;
        if idx + 1 >= offsets.len() {
            return &[];
        }
        let s = offsets[idx] as usize;
        let e = offsets[idx + 1] as usize;
        let children = self.storage.base_children();
        if e <= children.len() && s <= e {
            &children[s..e]
        } else {
            &[]
        }
    }

    /// Reconstructs the full POSIX path of `node_id` on demand by walking `parent` pointers.
    pub fn reconstruct_path(&self, node_id: u32, out_buf: &mut Vec<u8>) {
        out_buf.clear();
        if node_id == 0 {
            out_buf.push(b'/');
            return;
        }
        let mut parts: Vec<&[u8]> = Vec::with_capacity(16);
        let mut cur = node_id;
        let total = self.total_node_count();
        let mut guard = 0usize;
        while cur != 0 && cur != NO_PARENT && (cur as usize) < total && guard < 1024 {
            parts.push(self.node_name(cur));
            cur = self.node(cur).map(|n| n.parent).unwrap_or(NO_PARENT);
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
        let raw_len = self.raw_children_slice(parent_id).len();
        if raw_len > 1_024 {
            let cache_hit = self
                .visible_cache
                .as_ref()
                .map(|c| c.parent_id == parent_id && c.include_hidden == include_hidden)
                .unwrap_or(false);
            if !cache_hit {
                let ids: Vec<u32> = self
                    .raw_children_slice(parent_id)
                    .iter()
                    .copied()
                    .filter(|&cid| {
                        let Some(n) = self.node(cid) else {
                            return false;
                        };
                        !n.is_deleted() && (include_hidden || !n.is_hidden())
                    })
                    .collect();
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
        for &cid in self.raw_children_slice(parent_id) {
            if let Some(n) = self.node(cid) {
                if !n.is_deleted() && (include_hidden || !n.is_hidden()) {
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
        match self.node(node_id) {
            Some(n) if n.is_dir() => *self.dir_item_counts.get(&node_id).unwrap_or(&0),
            Some(_) => 1,
            None => 0,
        }
    }

    /// Marks `node_id` and its subtree `FLAG_DELETED`, updating ancestor totals and sort order
    /// without shifting any existing `node_id`.
    pub fn mark_deleted(&mut self, node_id: u32) -> bool {
        if node_id == 0 {
            return false;
        }
        let Some(target) = self.node(node_id).copied() else {
            return false;
        };
        if target.is_deleted() || target.is_virtual() {
            return false;
        }

        let size_delta = target.size_bytes;
        let items_delta = if target.is_dir() {
            self.dir_item_counts.get(&node_id).copied().unwrap_or(0).saturating_add(1)
        } else {
            1
        };

        // Flag subtree deleted iteratively
        let mut stack = vec![node_id];
        while let Some(id) = stack.pop() {
            if let Some(n) = self.node_mut(id) {
                n.flags |= FLAG_DELETED;
            }
            let children_copy = self.raw_children_slice(id).to_vec();
            for cid in children_copy {
                if let Some(cn) = self.node(cid) {
                    if !cn.is_deleted() {
                        stack.push(cid);
                    }
                }
            }
        }

        // Propagate size/item deltas upward and re-sort each affected ancestor
        let mut cur = target.parent;
        let mut guard = 0usize;
        while cur != NO_PARENT && (cur as usize) < self.total_node_count() && guard < 1024 {
            if let Some(pn) = self.node_mut(cur) {
                pn.size_bytes = pn.size_bytes.saturating_sub(size_delta);
            }
            if let Some(cnt) = self.dir_item_counts.get_mut(&cur) {
                *cnt = cnt.saturating_sub(items_delta);
            }
            self.sort_children_of(cur);
            cur = self.node(cur).map(|n| n.parent).unwrap_or(NO_PARENT);
            guard += 1;
        }

        self.visible_cache = None;
        true
    }

    fn sort_children_of(&mut self, parent_id: u32) {
        if let Some(mut ov) = self.rescan_children_override.remove(&parent_id) {
            ov.sort_unstable_by(|&a, &b| {
                let sa = self.node(a).map(|n| n.size_bytes).unwrap_or(0);
                let sb = self.node(b).map(|n| n.size_bytes).unwrap_or(0);
                sb.cmp(&sa)
            });
            self.rescan_children_override.insert(parent_id, ov);
            return;
        }

        let offsets = self.storage.base_child_offsets();
        let idx = parent_id as usize;
        if idx + 1 >= offsets.len() {
            return;
        }
        let s = offsets[idx] as usize;
        let e = offsets[idx + 1] as usize;
        if e - s <= 1 {
            return;
        }
        // Snapshot sizes to satisfy borrow checker cleanly for both Owned and MmapCow
        let ids: Vec<u32> = self.storage.base_children()[s..e].to_vec();
        let mut pairs: Vec<(u64, u32)> = ids
            .into_iter()
            .map(|id| (self.node(id).map(|n| n.size_bytes).unwrap_or(0), id))
            .collect();
        pairs.sort_unstable_by_key(|b| std::cmp::Reverse(b.0));
        let dest = &mut self.storage.base_children_mut()[s..e];
        for (i, (_, id)) in pairs.into_iter().enumerate() {
            dest[i] = id;
        }
    }

    /// Rescans `node_id` on disk using the heap overlay (preserving `node_id` stability
    /// and working cleanly on both `Owned` and `MmapCow` trees).
    pub fn rescan_node(&mut self, node_id: u32) -> bool {
        if node_id == 0 {
            return false;
        }
        let Some(target) = self.node(node_id).copied() else {
            return false;
        };
        if target.is_virtual() || !target.is_dir() {
            return false;
        }

        let mut path_buf = Vec::new();
        self.reconstruct_path(node_id, &mut path_buf);
        if crate::fd::lstat_path(&path_buf).is_none() {
            return self.mark_deleted(node_id);
        }

        // Flag old children deleted
        let old_children = self.raw_children_slice(node_id).to_vec();
        for cid in old_children {
            let mut stack = vec![cid];
            while let Some(id) = stack.pop() {
                if let Some(n) = self.node_mut(id) {
                    n.flags |= FLAG_DELETED;
                }
                let kids = self.raw_children_slice(id).to_vec();
                for k in kids {
                    if let Some(kn) = self.node(k) {
                        if !kn.is_deleted() {
                            stack.push(k);
                        }
                    }
                }
            }
        }

        let old_size = target.size_bytes;
        let old_items = self.dir_item_counts.get(&node_id).copied().unwrap_or(0);

        // Perform targeted scan of `path_buf`
        let progress = std::sync::Arc::new(crate::progress::ProgressCounters::new(0));
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (arenas, _) = crate::pool::run_scan(
            vec![path_buf],
            FxHashSet::default(),
            4,
            progress,
            cancel,
        );
        let sub = ScanTree::merge(arenas, 0);
        let sub_root_id = sub.raw_children_slice(0).first().copied().unwrap_or(0);

        let new_size = sub.node(sub_root_id).map(|n| n.size_bytes).unwrap_or(0);
        let new_items = sub.dir_item_counts.get(&sub_root_id).copied().unwrap_or(0);

        // Append subtree into overlay
        let base_id = self.total_node_count() as u32;
        let mut id_map = FxHashMap::default();
        let mut direct_children = Vec::new();
        let mut queue = VecDeque::new();
        for &cid in sub.raw_children_slice(sub_root_id) {
            queue.push_back((cid, node_id));
        }

        while let Some((sub_id, new_parent)) = queue.pop_front() {
            let Some(sn) = sub.node(sub_id) else {
                continue;
            };
            let sname = sub.node_name(sub_id);
            let name_off = self.appended_names.len() as u32;
            self.appended_names.extend_from_slice(sname);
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
                if let Some(&cnt) = sub.dir_item_counts.get(&sub_id) {
                    self.dir_item_counts.insert(new_id, cnt);
                }
                for &k in sub.raw_children_slice(sub_id) {
                    queue.push_back((k, new_id));
                }
            }
        }

        // Record child overrides for appended internal directories
        for (&sub_id, &new_id) in &id_map {
            let kids: Vec<u32> = sub
                .raw_children_slice(sub_id)
                .iter()
                .filter_map(|k| id_map.get(k).copied())
                .collect();
            if !kids.is_empty() {
                self.rescan_children_override.insert(new_id, kids);
            }
        }

        direct_children.sort_unstable_by(|&a, &b| {
            let sa = self.node(a).map(|n| n.size_bytes).unwrap_or(0);
            let sb = self.node(b).map(|n| n.size_bytes).unwrap_or(0);
            sb.cmp(&sa)
        });
        self.rescan_children_override.insert(node_id, direct_children);

        // Update node_id and propagate delta upward
        if let Some(n) = self.node_mut(node_id) {
            n.size_bytes = new_size;
        }
        self.dir_item_counts.insert(node_id, new_items);

        let mut cur = target.parent;
        let mut guard = 0usize;
        while cur != NO_PARENT && (cur as usize) < self.total_node_count() && guard < 1024 {
            if let Some(pn) = self.node_mut(cur) {
                pn.size_bytes = pn.size_bytes.saturating_sub(old_size).saturating_add(new_size);
            }
            if let Some(cnt) = self.dir_item_counts.get_mut(&cur) {
                *cnt = cnt.saturating_sub(old_items).saturating_add(new_items);
            }
            self.sort_children_of(cur);
            cur = self.node(cur).map(|n| n.parent).unwrap_or(NO_PARENT);
            guard += 1;
        }

        let _ = base_id;
        self.visible_cache = None;
        true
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
        let root_size = tree.node(0).unwrap().size_bytes;
        assert!((64 * 1024..128 * 1024).contains(&root_size));
        let (kids, count) = tree.get_children_page(1, 0, 10, true);
        assert_eq!(count, 3);
        assert_eq!(kids.len(), 3);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn packages_rollup_and_mutations() {
        let base = std::env::temp_dir().join(format!("dd_tree_mut_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Test.photoslibrary/originals")).unwrap();
        std::fs::write(base.join("Test.photoslibrary/originals/a.heic"), vec![1u8; 16_384]).unwrap();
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
        // Sorted descending: package first
        let pkg_id = kids[0];
        let pkg_node = tree.node(pkg_id).unwrap();
        assert_ne!(pkg_node.flags & FLAG_PACKAGE, 0);
        assert!(pkg_node.size_bytes >= 16_384);

        let mut pbuf = Vec::new();
        tree.reconstruct_path(pkg_id, &mut pbuf);
        assert!(String::from_utf8_lossy(&pbuf).ends_with("Test.photoslibrary"));

        let before = tree.node(1).unwrap().size_bytes;
        assert!(tree.mark_deleted(pkg_id));
        let after = tree.node(1).unwrap().size_bytes;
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
}
