//! Fast case-insensitive in-memory substring search with stack-buffer lowercasing.

use crate::tree::ScanTree;

/// Returns `true` if `haystack` contains `needle_lower` (already lowercased).
/// Uses a 256-byte stack buffer for ASCII names (zero heap allocations) with UTF-8 fallback.
#[inline]
fn contains_case_insensitive(haystack: &[u8], needle_lower: &[u8]) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.len() < needle_lower.len() {
        return false;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() && haystack.len() <= 256 {
        let mut buf = [0u8; 256];
        for (dst, &b) in buf.iter_mut().zip(haystack.iter()) {
            *dst = b.to_ascii_lowercase();
        }
        return buf[..haystack.len()]
            .windows(needle_lower.len())
            .any(|w| w == needle_lower);
    }
    let h = String::from_utf8_lossy(haystack).to_lowercase();
    let n = String::from_utf8_lossy(needle_lower).to_lowercase();
    h.contains(&n)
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
    let needle_bytes = needle_lower.as_bytes();
    let total = tree.total_node_count();

    let mut matches: Vec<(u64, u32)> = Vec::new();
    for id in 1..(total as u32) {
        let Some(node) = tree.node(id) else {
            continue;
        };
        if node.is_deleted() || node.is_virtual() {
            continue;
        }
        if !include_hidden && node.is_hidden() {
            continue;
        }
        if node.size_bytes < min_size {
            continue;
        }
        if required_flags != 0 && (node.flags & required_flags) != required_flags {
            continue;
        }
        let name = tree.node_name(id);
        if !needle_bytes.is_empty() && !contains_case_insensitive(name, needle_bytes) {
            continue;
        }
        matches.push((node.size_bytes, id));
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
}
