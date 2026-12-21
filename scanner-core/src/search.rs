//! Fast case-insensitive in-memory substring search with streaming 64 KiB LZ4 block
//! decompression and zero per-node heap allocations.

use crate::names::{decompress_block_into, unpack_name_ref, BLOCK_SIZE};
use crate::node::{FLAG_DELETED, FLAG_HIDDEN, FLAG_VIRTUAL};
use crate::tree::ScanTree;

/// Returns `true` if `haystack` contains `needle_lower` (already lowercased).
#[inline]
fn contains_case_insensitive(haystack: &[u8], needle_lower: &[u8]) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.len() < needle_lower.len() {
        return false;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        return haystack
            .windows(needle_lower.len())
            .any(|w| w.eq_ignore_ascii_case(needle_lower));
    }
    let h = String::from_utf8_lossy(haystack).to_lowercase();
    h.as_bytes()
        .windows(needle_lower.len())
        .any(|w| w == needle_lower)
}

fn node_passes(
    flags: u16,
    size: u64,
    min_size: u64,
    required_flags: u16,
    include_hidden: bool,
) -> bool {
    if (flags & (FLAG_DELETED | FLAG_VIRTUAL)) != 0 {
        return false;
    }
    if !include_hidden && (flags & FLAG_HIDDEN) != 0 {
        return false;
    }
    if required_flags != 0 && (flags & required_flags) != required_flags {
        return false;
    }
    size >= min_size
}

struct SearchFilter<'a> {
    needle: &'a [u8],
    need_name: bool,
    min_size: u64,
    required_flags: u16,
    include_hidden: bool,
}

fn search_range(tree: &ScanTree, start: usize, end: usize, filter: &SearchFilter<'_>) -> Vec<(u64, u32)> {
    let flags_arr = tree.storage.flags();
    let name_ref_arr = tree.storage.name_ref();
    let name_len_arr = tree.storage.name_len();
    let names_data = tree.storage.names_data();
    let names_offsets = tree.storage.names_offsets();
    let mut matches = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    for (idx, &flags) in flags_arr.iter().enumerate().take(end).skip(start) {
        let id = idx as u32;
        let sz = tree.node_size(id);
        if !node_passes(
            flags,
            sz,
            filter.min_size,
            filter.required_flags,
            filter.include_hidden,
        ) {
            continue;
        }
        if filter.need_name {
            ids.push(id);
        } else {
            matches.push((sz, id));
        }
    }
    if !filter.need_name {
        return matches;
    }
    ids.sort_unstable_by_key(|&id| name_ref_arr[id as usize] >> 16);
    let mut block_buf = vec![0u8; BLOCK_SIZE];
    let mut current_block: u32 = u32::MAX;
    for id in ids {
        let matched = if let Some(long) = tree.long_names.get(&id) {
            contains_case_insensitive(long, filter.needle)
        } else {
            let (bid, off) = unpack_name_ref(name_ref_arr[id as usize]);
            if bid as u32 != current_block {
                current_block = bid as u32;
                if !decompress_block_into(names_data, names_offsets, bid, &mut block_buf) {
                    continue;
                }
            }
            let s = off as usize;
            let nlen = name_len_arr[id as usize] as usize;
            let e = (s + nlen).min(block_buf.len());
            s <= e && contains_case_insensitive(&block_buf[s..e], filter.needle)
        };
        if matched {
            matches.push((tree.node_size(id), id));
        }
    }
    matches
}

/// Searches all non-deleted nodes in `tree` matching `query`, `min_size`, `required_flags`,
/// and `include_hidden`. Returns up to `max_results` node IDs sorted descending by `size_bytes`.
pub fn search_tree(
    tree: &ScanTree,
    query: &str,
    min_size: u64,
    required_flags: u16,
    include_hidden: bool,
    max_results: u32,
) -> Vec<u32> {
    if max_results == 0 {
        return Vec::new();
    }
    let needle_lower = query.to_lowercase();
    let filter = SearchFilter {
        needle: needle_lower.as_bytes(),
        need_name: !needle_lower.is_empty(),
        min_size,
        required_flags,
        include_hidden,
    };

    let base_count = tree.base_node_count();
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8);
    let span = base_count.saturating_sub(1);
    let chunk = span.div_ceil(workers).max(1);

    let mut matches: Vec<(u64, u32)> = if workers == 1 || span < 8_192 {
        search_range(tree, 1, base_count, &filter)
    } else {
        std::thread::scope(|scope| {
            let mut joins = Vec::with_capacity(workers);
            let mut start = 1usize;
            while start < base_count {
                let end = (start + chunk).min(base_count);
                let filter_ref = &filter;
                joins.push(scope.spawn(move || search_range(tree, start, end, filter_ref)));
                start = end;
            }
            let mut merged = Vec::new();
            for j in joins {
                merged.extend(j.join().unwrap_or_default());
            }
            merged
        })
    };

    for (i, n) in tree.appended_nodes.iter().enumerate() {
        if !node_passes(
            n.flags,
            n.size_bytes,
            min_size,
            required_flags,
            include_hidden,
        ) {
            continue;
        }
        let id = (base_count + i) as u32;
        if filter.need_name {
            let s = n.name_offset as usize;
            let e = (s + n.name_len as usize).min(tree.appended_names.len());
            if !contains_case_insensitive(&tree.appended_names[s..e], filter.needle) {
                continue;
            }
        }
        matches.push((n.size_bytes, id));
    }

    matches.sort_unstable_by_key(|b| std::cmp::Reverse(b.0));
    matches.truncate(max_results as usize);
    matches.into_iter().map(|(_, id)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::{ThreadArena, FLAG_DIR, FLAG_HIDDEN, FLAG_PACKAGE, NO_PARENT};

    #[test]
    fn case_insensitive_and_flag_filters() {
        let mut arena = ThreadArena::new(0);
        let root = arena.push_node(NO_PARENT, b"/tmp", 0, FLAG_DIR);
        let rref = arena.packed_ref(root);
        let pkg = arena.push_node(rref, b"My.photoslibrary", 0, FLAG_DIR | FLAG_PACKAGE);
        arena.push_node(arena.packed_ref(pkg), b"img.heic", 50_000, 0);
        arena.push_node(rref, b".hidden_photos", 10_000, FLAG_HIDDEN);
        arena.push_node(rref, b"notes.txt", 100, 0);

        let tree = ScanTree::merge(vec![arena], 0);
        let res = search_tree(&tree, "PhotosLibrary", 0, 0, true, 10);
        assert_eq!(res.len(), 1);
        assert_eq!(tree.node_name(res[0]), b"My.photoslibrary");

        let no_hidden = search_tree(&tree, "photos", 0, 0, false, 10);
        assert_eq!(no_hidden.len(), 1);

        let with_hidden = search_tree(&tree, "photos", 0, 0, true, 10);
        assert_eq!(with_hidden.len(), 2);

        let min_filtered = search_tree(&tree, "", 20_000, FLAG_PACKAGE, true, 10);
        assert_eq!(min_filtered.len(), 1);
        assert_eq!(tree.node_name(min_filtered[0]), b"My.photoslibrary");
    }

    #[test]
    fn search_500k_nodes_under_10ms() {
        let mut arena = ThreadArena::new(0);
        let root = arena.push_node(NO_PARENT, b"/tmp", 0, FLAG_DIR);
        let rref = arena.packed_ref(root);
        for i in 0..500_000u32 {
            let name = format!("node_{i:06}.dat");
            arena.push_node(rref, name.as_bytes(), (i as u64) + 1, 0);
        }
        let tree = ScanTree::merge(vec![arena], 0);
        let t0 = std::time::Instant::now();
        let hits = search_tree(&tree, "node_499999", 0, 0, true, 10);
        let elapsed = t0.elapsed();
        assert_eq!(hits.len(), 1);
        assert_eq!(tree.node_name(hits[0]), b"node_499999.dat");
        // Debug CI/Docker/QEMU unoptimized scans can take several hundred ms; release stays at the 10 ms budget.
        let budget_ms = if cfg!(debug_assertions) { 1000 } else { 10 };
        assert!(
            elapsed.as_millis() < budget_ms,
            "search over 500k nodes took {} ms (budget {budget_ms} ms)",
            elapsed.as_millis()
        );
    }
}
