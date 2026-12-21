//! Lock-free progressive live-scan preview: depth-1 / depth-2 byte buckets inherited by
//! deeper directories, updated with two relaxed atomic adds per scanned directory.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const MAX_D1: usize = 64;
pub const MAX_D2: usize = 256;
/// "Other" overflow slot for depth-1 buckets (and direct files of scan roots).
pub const OTHER_D1: u8 = 63;
/// Sentinel: bucket not assigned at this depth.
pub const NO_BUCKET: u8 = u8::MAX;
/// Sentinel: directory is deeper than depth 2 (or d2 table full); contributes to d1 only.
pub const NO_D2: u8 = 254;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LivePreviewNode {
    pub name_offset: u32,
    pub name_len: u16,
    pub depth: u8,
    /// For depth-2 nodes: index of its depth-1 parent within the output array.
    pub parent_idx: u8,
    pub bytes: u64,
}

struct Names {
    d1: Vec<Vec<u8>>,
    d2: Vec<(u8, Vec<u8>)>,
}

pub struct LivePreviewState {
    d1_bytes: [AtomicU64; MAX_D1],
    d2_bytes: [AtomicU64; MAX_D2],
    names: Mutex<Names>,
}

impl Default for LivePreviewState {
    fn default() -> Self {
        Self::new()
    }
}

impl LivePreviewState {
    pub fn new() -> Self {
        Self {
            d1_bytes: std::array::from_fn(|_| AtomicU64::new(0)),
            d2_bytes: std::array::from_fn(|_| AtomicU64::new(0)),
            names: Mutex::new(Names {
                d1: Vec::new(),
                d2: Vec::new(),
            }),
        }
    }

    /// Registers a depth-1 directory (called once per enqueue; cold path).
    pub fn register_d1(&self, name: &[u8]) -> u8 {
        let Ok(mut n) = self.names.lock() else {
            return OTHER_D1;
        };
        if n.d1.len() >= OTHER_D1 as usize {
            return OTHER_D1;
        }
        n.d1.push(name.to_vec());
        (n.d1.len() - 1) as u8
    }

    /// Registers a depth-2 directory under `d1` (called once per enqueue; cold path).
    pub fn register_d2(&self, d1: u8, name: &[u8]) -> u8 {
        if d1 == OTHER_D1 || d1 == NO_BUCKET {
            return NO_D2;
        }
        let Ok(mut n) = self.names.lock() else {
            return NO_D2;
        };
        if n.d2.len() >= MAX_D2 - 2 {
            return NO_D2;
        }
        n.d2.push((d1, name.to_vec()));
        (n.d2.len() - 1) as u8
    }

    /// Hot path: two relaxed atomic adds.
    #[inline]
    pub fn add_bytes(&self, d1: u8, d2: u8, bytes: u64) {
        if bytes == 0 {
            return;
        }
        let a = if d1 == NO_BUCKET { OTHER_D1 } else { d1 };
        self.d1_bytes[a as usize].fetch_add(bytes, Ordering::Relaxed);
        if d2 < NO_D2 {
            self.d2_bytes[d2 as usize].fetch_add(bytes, Ordering::Relaxed);
        }
    }

    /// Writes up to `max_nodes` preview nodes (depth-1 first, then depth-2) into `out_nodes`
    /// and names into `out_names`. Returns the number of nodes written.
    pub fn poll(&self, out_nodes: &mut [LivePreviewNode], out_names: &mut [u8]) -> usize {
        let Ok(n) = self.names.lock() else {
            return 0;
        };
        let mut count = 0usize;
        let mut name_cursor = 0usize;
        let mut write = |name: &[u8], depth: u8, parent_idx: u8, bytes: u64, count: &mut usize| -> bool {
            if *count >= out_nodes.len() || name_cursor + name.len() > out_names.len() {
                return false;
            }
            out_names[name_cursor..name_cursor + name.len()].copy_from_slice(name);
            out_nodes[*count] = LivePreviewNode {
                name_offset: name_cursor as u32,
                name_len: name.len().min(u16::MAX as usize) as u16,
                depth,
                parent_idx,
                bytes,
            };
            name_cursor += name.len();
            *count += 1;
            true
        };

        let mut d1_out_idx = [NO_BUCKET; MAX_D1];
        for (i, name) in n.d1.iter().enumerate() {
            let b = self.d1_bytes[i].load(Ordering::Relaxed);
            let idx = count;
            if !write(name, 1, 0, b, &mut count) {
                return count;
            }
            d1_out_idx[i] = idx.min(254) as u8;
        }
        let other = self.d1_bytes[OTHER_D1 as usize].load(Ordering::Relaxed);
        if other > 0 {
            let idx = count;
            if !write(b"Other", 1, 0, other, &mut count) {
                return count;
            }
            d1_out_idx[OTHER_D1 as usize] = idx.min(254) as u8;
        }
        for (i, (p, name)) in n.d2.iter().enumerate() {
            let b = self.d2_bytes[i].load(Ordering::Relaxed);
            let parent_idx = d1_out_idx[*p as usize];
            if parent_idx == NO_BUCKET {
                continue;
            }
            if !write(name, 2, parent_idx, b, &mut count) {
                return count;
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inherited_buckets_accumulate_nested_bytes() {
        let st = LivePreviewState::new();
        let a = st.register_d1(b"Users");
        let b = st.register_d1(b"System");
        let a1 = st.register_d2(a, b"alice");
        st.add_bytes(a, a1, 100); // deep dir inherits (a, a1)
        st.add_bytes(a, NO_BUCKET, 50); // direct file in Users
        st.add_bytes(b, NO_BUCKET, 7);
        st.add_bytes(NO_BUCKET, NO_BUCKET, 3); // root-level file -> Other

        let mut nodes = [LivePreviewNode::default(); 16];
        let mut names = [0u8; 256];
        let n = st.poll(&mut nodes, &mut names);
        assert_eq!(n, 4); // Users, System, Other, alice
        assert_eq!(nodes[0].bytes, 150);
        assert_eq!(nodes[1].bytes, 7);
        assert_eq!(nodes[2].bytes, 3);
        assert_eq!(nodes[3].depth, 2);
        assert_eq!(nodes[3].bytes, 100);
        assert_eq!(nodes[3].parent_idx, 0);
        let nm = &names[nodes[3].name_offset as usize..][..nodes[3].name_len as usize];
        assert_eq!(nm, b"alice");
    }
}
