//! 64 KB LZ4-blocked filename compression with a 16-slot thread-safe LRU cache
//! and zero-allocation streaming decompression for search.

use lz4_flex::block::{compress_prepend_size, decompress_size_prepended};
use std::sync::Mutex;

/// Maximum uncompressed size of a single filename block (64 KiB).
pub const BLOCK_SIZE: usize = 65_536;

/// Number of decompressed blocks retained in the viewport LRU cache (16 × 64 KiB = 1 MiB).
const LRU_CACHE_SLOTS: usize = 16;

/// Packs `(block_id, offset_in_block)` into a single `u32`.
#[inline]
pub fn pack_name_ref(block_id: u16, offset_in_block: u16) -> u32 {
    ((block_id as u32) << 16) | (offset_in_block as u32)
}

/// Unpacks a `name_ref` into `(block_id, offset_in_block)`.
#[inline]
pub fn unpack_name_ref(name_ref: u32) -> (u16, u16) {
    ((name_ref >> 16) as u16, (name_ref & 0xFFFF) as u16)
}

/// Per-arena streaming filename writer that compresses each 64 KiB block with LZ4
/// as soon as it fills, minimizing both peak scan RAM and post-merge RAM.
pub struct BlockedNameWriter {
    active: Vec<u8>,
    compressed_data: Vec<u8>,
    block_offsets: Vec<u32>,
}

impl Default for BlockedNameWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockedNameWriter {
    pub fn new() -> Self {
        let mut block_offsets = Vec::with_capacity(64);
        block_offsets.push(0);
        Self {
            active: Vec::with_capacity(BLOCK_SIZE),
            compressed_data: Vec::with_capacity(64 * 1024),
            block_offsets,
        }
    }

    /// Appends a UTF-8 filename (capped at 255 bytes) and returns `(name_ref, name_len)`.
    #[inline]
    pub fn push(&mut self, name: &[u8]) -> (u32, u8) {
        let copy_len = name.len().min(u8::MAX as usize);
        if self.active.len() + copy_len > BLOCK_SIZE && !self.active.is_empty() {
            self.seal_active_block();
        }
        let block_idx = self.block_offsets.len() - 1;
        debug_assert!(block_idx <= u16::MAX as usize, "exceeded 65536 filename blocks");
        let offset = self.active.len();
        debug_assert!(offset + copy_len <= BLOCK_SIZE);
        self.active.extend_from_slice(&name[..copy_len]);
        (pack_name_ref(block_idx as u16, offset as u16), copy_len as u8)
    }

    /// Reads back a filename from this writer (used by unit tests before sealing/merge).
    pub fn get(&self, name_ref: u32, name_len: u8) -> Vec<u8> {
        let (block_id, offset) = unpack_name_ref(name_ref);
        let active_block_id = (self.block_offsets.len() - 1) as u16;
        if block_id == active_block_id {
            let s = offset as usize;
            let e = (s + name_len as usize).min(self.active.len());
            return self.active[s..e].to_vec();
        }
        let bi = block_id as usize;
        if bi + 1 >= self.block_offsets.len() {
            return Vec::new();
        }
        let cs = self.block_offsets[bi] as usize;
        let ce = self.block_offsets[bi + 1] as usize;
        match decompress_size_prepended(&self.compressed_data[cs..ce]) {
            Ok(raw) => {
                let s = offset as usize;
                let e = (s + name_len as usize).min(raw.len());
                raw[s..e].to_vec()
            }
            Err(_) => Vec::new(),
        }
    }

    #[inline]
    pub fn seal_active_block(&mut self) {
        if self.active.is_empty() {
            return;
        }
        let compressed = compress_prepend_size(&self.active);
        self.compressed_data.extend_from_slice(&compressed);
        self.block_offsets.push(self.compressed_data.len() as u32);
        self.active.clear();
    }

    /// Seals any remaining active bytes and returns `(compressed_data, block_offsets)`.
    pub fn finish(mut self) -> (Vec<u8>, Vec<u32>) {
        if !self.active.is_empty() {
            self.seal_active_block();
        }
        self.compressed_data.shrink_to_fit();
        self.block_offsets.shrink_to_fit();
        (self.compressed_data, self.block_offsets)
    }

    pub fn approx_bytes(&self) -> usize {
        self.active.len() + self.compressed_data.len() + self.block_offsets.len() * 4
    }
}

struct LruSlot {
    block_id: u32,
    stamp: u64,
    data: Vec<u8>,
}

/// Thread-safe 16-slot LRU cache of decompressed 64 KiB filename blocks.
pub struct BlockLruCache {
    slots: Vec<LruSlot>,
    clock: u64,
}

impl Default for BlockLruCache {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockLruCache {
    pub fn new() -> Self {
        Self {
            slots: Vec::with_capacity(LRU_CACHE_SLOTS),
            clock: 0,
        }
    }

    #[inline]
    fn get_or_decompress<R>(
        &mut self,
        block_id: u16,
        compressed_data: &[u8],
        block_offsets: &[u32],
        f: impl FnOnce(&[u8]) -> R,
    ) -> R {
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        let bid = block_id as u32;

        if let Some(slot) = self.slots.iter_mut().find(|s| s.block_id == bid) {
            slot.stamp = stamp;
            return f(&slot.data);
        }

        let bi = block_id as usize;
        if bi + 1 >= block_offsets.len() {
            return f(&[]);
        }
        let cs = block_offsets[bi] as usize;
        let ce = block_offsets[bi + 1] as usize;
        if ce > compressed_data.len() || cs > ce {
            return f(&[]);
        }

        let raw = decompress_size_prepended(&compressed_data[cs..ce]).unwrap_or_default();
        if self.slots.len() < LRU_CACHE_SLOTS {
            self.slots.push(LruSlot {
                block_id: bid,
                stamp,
                data: raw,
            });
            return f(&self.slots.last().unwrap().data);
        }

        let mut victim_idx = 0usize;
        let mut oldest_stamp = u64::MAX;
        for (i, s) in self.slots.iter().enumerate() {
            if s.stamp < oldest_stamp {
                oldest_stamp = s.stamp;
                victim_idx = i;
            }
        }
        let slot = &mut self.slots[victim_idx];
        slot.block_id = bid;
        slot.stamp = stamp;
        slot.data = raw;
        f(&slot.data)
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.slots.shrink_to_fit();
    }

    /// Decompresses `name_ref`'s 64 KiB block (LRU hit or miss) and borrows the name bytes.
    #[inline]
    pub fn with_name<R>(
        &mut self,
        compressed_data: &[u8],
        block_offsets: &[u32],
        name_ref: u32,
        name_len: u8,
        f: impl FnOnce(&[u8]) -> R,
    ) -> R {
        let (block_id, offset) = unpack_name_ref(name_ref);
        self.get_or_decompress(block_id, compressed_data, block_offsets, |block| {
            let s = offset as usize;
            let e = (s + name_len as usize).min(block.len());
            if s <= e {
                f(&block[s..e])
            } else {
                f(&[])
            }
        })
    }
}

/// Read helper wrapper combining a thread-safe LRU cache with borrowed slices.
pub struct NameCache {
    inner: Mutex<BlockLruCache>,
}

impl Default for NameCache {
    fn default() -> Self {
        Self::new()
    }
}

impl NameCache {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(BlockLruCache::new()),
        }
    }

    #[inline]
    pub fn with_name<R>(
        &self,
        compressed_data: &[u8],
        block_offsets: &[u32],
        name_ref: u32,
        name_len: u8,
        f: impl FnOnce(&[u8]) -> R,
    ) -> R {
        let (block_id, offset) = unpack_name_ref(name_ref);
        let mut guard = self.inner.lock().unwrap();
        guard.get_or_decompress(block_id, compressed_data, block_offsets, |block| {
            let s = offset as usize;
            let e = (s + name_len as usize).min(block.len());
            if s <= e {
                f(&block[s..e])
            } else {
                f(&[])
            }
        })
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.clear();
        }
    }
}

/// Decompresses a single block into `out` (reusing its allocation for zero-growth search).
#[inline]
pub fn decompress_block_into(
    compressed_data: &[u8],
    block_offsets: &[u32],
    block_id: u16,
    out: &mut Vec<u8>,
) -> bool {
    out.clear();
    let bi = block_id as usize;
    if bi + 1 >= block_offsets.len() {
        return false;
    }
    let cs = block_offsets[bi] as usize;
    let ce = block_offsets[bi + 1] as usize;
    if ce > compressed_data.len() || cs > ce {
        return false;
    }
    let slice = &compressed_data[cs..ce];
    if slice.len() < 4 {
        return false;
    }
    let expected_len = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize;
    if expected_len > BLOCK_SIZE {
        return false;
    }
    out.resize(expected_len, 0);
    match lz4_flex::block::decompress_into(&slice[4..], out) {
        Ok(n) => {
            out.truncate(n);
            true
        }
        Err(_) => {
            out.clear();
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compress_500k_names_roundtrip_and_ratio() {
        let mut writer = BlockedNameWriter::new();
        let samples: &[&str] = &[
            "index.html",
            "main.bundle.js.map",
            "IMG_2026_12_20_001.HEIC",
            "café_💎_report.pdf",
            "node_modules_cache_entry.json",
            "libFoundation.dylib",
            "Cargo.lock",
            "document_backup_2026.tar.gz",
            "Screen Shot 2026-01-01 at 12.00.00.png",
            "e\u{0301}cole_nfd_name.txt", // NFD combining acute
        ];

        let count = 500_000usize;
        let mut refs = Vec::with_capacity(count);
        let mut raw_bytes = 0usize;
        for i in 0..count {
            let name = samples[i % samples.len()];
            raw_bytes += name.len();
            let (r, l) = writer.push(name.as_bytes());
            refs.push((r, l));
        }

        let (data, offsets) = writer.finish();
        let ratio = (raw_bytes as f64) / (data.len() as f64);
        assert!(
            ratio >= 2.5,
            "expected >= 2.5x compression ratio, got {ratio:.2}x (raw={raw_bytes}, compressed={})",
            data.len()
        );

        let cache = NameCache::new();
        for i in (0..count).step_by(37) {
            let expected = samples[i % samples.len()].as_bytes();
            let (r, l) = refs[i];
            cache.with_name(&data, &offsets, r, l, |got| {
                assert_eq!(got, expected);
            });
        }
    }

    #[test]
    fn decompress_into_reuses_buffer() {
        let mut writer = BlockedNameWriter::new();
        let (r1, l1) = writer.push(b"alpha.txt");
        let (r2, l2) = writer.push(b"beta.txt");
        let (data, offsets) = writer.finish();

        let mut buf = Vec::with_capacity(BLOCK_SIZE);
        let (b1, o1) = unpack_name_ref(r1);
        assert!(decompress_block_into(&data, &offsets, b1, &mut buf));
        assert_eq!(&buf[o1 as usize..o1 as usize + l1 as usize], b"alpha.txt");

        let (b2, o2) = unpack_name_ref(r2);
        assert!(decompress_block_into(&data, &offsets, b2, &mut buf));
        assert_eq!(&buf[o2 as usize..o2 as usize + l2 as usize], b"beta.txt");
    }
}
