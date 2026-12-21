//! Compact 24-byte `FileNode`, canonical bitflags, cross-arena parent encoding,
//! package detection, and thread-local bump arena.

pub const FLAG_DIR: u16 = 1 << 0;
pub const FLAG_HIDDEN: u16 = 1 << 1;
pub const FLAG_SYMLINK: u16 = 1 << 2;
pub const FLAG_PERM_DENIED: u16 = 1 << 3;
pub const FLAG_PURGEABLE: u16 = 1 << 4;
pub const FLAG_SIP: u16 = 1 << 5;
pub const FLAG_DELETED: u16 = 1 << 6;
pub const FLAG_VIRTUAL: u16 = 1 << 7;
pub const FLAG_PACKAGE: u16 = 1 << 8;

/// Sentinel parent value for synthetic root node (index 0).
pub const NO_PARENT: u32 = u32::MAX;

/// Maximum arenas encodable in the top 4 bits of `FileNode::parent`.
pub const MAX_ARENAS: usize = 16;

/// Maximum local nodes per arena (28 bits = 268,435,456).
pub const LOCAL_IDX_MASK: u32 = 0x0FFF_FFFF;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileNode {
    pub size_bytes: u64,
    pub parent: u32,
    pub name_offset: u32,
    pub name_len: u16,
    pub flags: u16,
}

const _: () = assert!(std::mem::size_of::<FileNode>() == 24);

impl FileNode {
    #[inline]
    pub fn is_dir(&self) -> bool {
        (self.flags & FLAG_DIR) != 0
    }

    #[inline]
    pub fn is_hidden(&self) -> bool {
        (self.flags & FLAG_HIDDEN) != 0
    }

    #[inline]
    pub fn is_deleted(&self) -> bool {
        (self.flags & FLAG_DELETED) != 0
    }

    #[inline]
    pub fn is_virtual(&self) -> bool {
        (self.flags & FLAG_VIRTUAL) != 0
    }

    #[inline]
    pub fn is_perm_denied(&self) -> bool {
        (self.flags & FLAG_PERM_DENIED) != 0
    }

    #[inline]
    pub fn is_package(&self) -> bool {
        (self.flags & FLAG_PACKAGE) != 0
    }
}

/// Packs `(arena_id, local_idx)` into a single `u32` (4 bits arena, 28 bits index).
#[inline]
pub fn pack_ref(arena_id: u8, local_idx: u32) -> u32 {
    debug_assert!((arena_id as usize) < MAX_ARENAS);
    debug_assert!(local_idx <= LOCAL_IDX_MASK);
    ((arena_id as u32) << 28) | (local_idx & LOCAL_IDX_MASK)
}

/// Unpacks a packed parent ref into `(arena_id, local_idx)`.
#[inline]
pub fn unpack_ref(packed: u32) -> (u8, u32) {
    let arena_id = (packed >> 28) as u8;
    let local_idx = packed & LOCAL_IDX_MASK;
    (arena_id, local_idx)
}

/// Returns true if a directory name corresponds to a macOS bundle/library package.
/// Packages are tagged `FLAG_PACKAGE | FLAG_DIR` and still traversed internally.
#[inline]
pub fn is_package_name(name: &[u8]) -> bool {
    const EXTS: &[&[u8]] = &[
        b".photoslibrary",
        b".imovielibrary",
        b".fcpbundle",
        b".app",
        b".bundle",
        b".framework",
        b".pkg",
    ];
    for ext in EXTS {
        if name.len() > ext.len() && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext) {
            return true;
        }
    }
    false
}

/// Candidate entry for hard-link deduplication (only recorded when `link_count > 1`).
#[derive(Clone, Copy, Debug)]
pub struct HardLinkCandidate {
    pub dev: u64,
    pub file_id: u64,
    pub local_node_idx: u32,
}

/// Per-worker contiguous arena with zero per-file heap allocations in the hot loop.
pub struct ThreadArena {
    pub arena_id: u8,
    pub nodes: Vec<FileNode>,
    pub names: Vec<u8>,
    pub hardlink_candidates: Vec<HardLinkCandidate>,
}

impl ThreadArena {
    pub fn new(arena_id: u8) -> Self {
        debug_assert!((arena_id as usize) < MAX_ARENAS);
        Self {
            arena_id,
            nodes: Vec::with_capacity(16_384),
            names: Vec::with_capacity(512 * 1024),
            hardlink_candidates: Vec::new(),
        }
    }

    #[inline]
    pub fn push_node(
        &mut self,
        parent_packed_ref: u32,
        name: &[u8],
        size_bytes: u64,
        flags: u16,
    ) -> u32 {
        let local_idx = self.nodes.len() as u32;
        let name_offset = self.names.len() as u32;
        let copy_len = name.len().min(u16::MAX as usize);
        self.names.extend_from_slice(&name[..copy_len]);
        self.nodes.push(FileNode {
            size_bytes,
            parent: parent_packed_ref,
            name_offset,
            name_len: copy_len as u16,
            flags,
        });
        local_idx
    }

    #[inline]
    pub fn record_hardlink(&mut self, dev: u64, file_id: u64, local_node_idx: u32) {
        self.hardlink_candidates.push(HardLinkCandidate {
            dev,
            file_id,
            local_node_idx,
        });
    }

    #[inline]
    pub fn packed_ref(&self, local_idx: u32) -> u32 {
        pack_ref(self.arena_id, local_idx)
    }

    #[inline]
    pub fn name_slice(&self, node: &FileNode) -> &[u8] {
        let start = node.name_offset as usize;
        let end = start + node.name_len as usize;
        &self.names[start..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filenode_size_is_24_bytes() {
        assert_eq!(std::mem::size_of::<FileNode>(), 24);
    }

    #[test]
    fn pack_unpack_round_trip() {
        for arena in 0u8..16 {
            for idx in [0u32, 1, 42, 100_000, LOCAL_IDX_MASK] {
                let packed = pack_ref(arena, idx);
                let (a2, i2) = unpack_ref(packed);
                assert_eq!((arena, idx), (a2, i2));
            }
        }
    }

    #[test]
    fn package_extension_detection() {
        assert!(is_package_name(b"Photos Library.photoslibrary"));
        assert!(is_package_name(b"Movie.iMovieLibrary"));
        assert!(is_package_name(b"Safari.app"));
        assert!(is_package_name(b"Foo.fcpbundle"));
        assert!(is_package_name(b"Core.framework"));
        assert!(is_package_name(b"Plugin.bundle"));
        assert!(is_package_name(b"Install.pkg"));
        assert!(!is_package_name(b".app"));
        assert!(!is_package_name(b"Documents"));
    }

    #[test]
    fn arena_insert_100k_nodes_and_utf8_names() {
        let mut arena = ThreadArena::new(3);
        for i in 0u32..100_000 {
            let name = if i % 10 == 0 {
                "café_💎.txt"
            } else {
                "sample_file.bin"
            };
            let idx = arena.push_node(pack_ref(1, i), name.as_bytes(), i as u64 * 512, 0);
            assert_eq!(idx, i);
        }
        assert_eq!(arena.nodes.len(), 100_000);
        let first_name = std::str::from_utf8(arena.name_slice(&arena.nodes[0])).unwrap();
        assert_eq!(first_name, "café_💎.txt");
        assert_eq!(unpack_ref(arena.nodes[42].parent), (1, 42));
    }
}
