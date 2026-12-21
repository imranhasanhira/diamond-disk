//! Portable NTFS `$MFT` record parser. Syscalls live in `windows.rs`; this module
//! resolves parent links, hard-link namespaces, and orphan records from raw buffers.

pub const FILE_SIGNATURE: &[u8; 4] = b"FILE";
pub const ATTR_ATTRIBUTE_LIST: u32 = 0x20;
pub const ATTR_FILE_NAME: u32 = 0x30;
pub const ATTR_DATA: u32 = 0x80;
pub const ATTR_END: u32 = 0xFFFF_FFFF;
pub const ROOT_RECORD: u64 = 5;

pub const NS_POSIX: u8 = 0;
pub const NS_WIN32: u8 = 1;
pub const NS_DOS: u8 = 2;
pub const NS_WIN32_DOS: u8 = 3;

#[derive(Clone, Debug)]
pub struct MftName {
    pub parent: u64,
    pub namespace: u8,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct MftRecord {
    pub index: u64,
    pub in_use: bool,
    pub is_dir: bool,
    pub names: Vec<MftName>,
    pub allocated: u64,
    pub logical: u64,
}

#[derive(Clone, Debug)]
pub struct ResolvedNode {
    pub record: u64,
    pub parent: u64,
    pub name: String,
    pub is_dir: bool,
    pub allocated: u64,
}

fn u16_at(buf: &[u8], off: usize) -> Option<u16> {
    buf.get(off..off + 2)?.try_into().ok().map(u16::from_le_bytes)
}
fn u32_at(buf: &[u8], off: usize) -> Option<u32> {
    buf.get(off..off + 4)?.try_into().ok().map(u32::from_le_bytes)
}
fn u64_at(buf: &[u8], off: usize) -> Option<u64> {
    buf.get(off..off + 8)?.try_into().ok().map(u64::from_le_bytes)
}

fn file_ref_index(raw: u64) -> u64 {
    raw & 0x0000_FFFF_FFFF_FFFF
}

/// Parses one MFT FILE record. Unused / non-FILE records return `in_use = false`.
pub fn parse_record(index: u64, rec: &[u8]) -> Option<MftRecord> {
    if rec.len() < 0x30 || &rec[0..4] != FILE_SIGNATURE {
        return Some(MftRecord {
            index,
            in_use: false,
            is_dir: false,
            names: Vec::new(),
            allocated: 0,
            logical: 0,
        });
    }
    let flags = u16_at(rec, 0x16)?;
    if flags & 0x01 == 0 {
        return Some(MftRecord {
            index,
            in_use: false,
            is_dir: false,
            names: Vec::new(),
            allocated: 0,
            logical: 0,
        });
    }
    let is_dir = flags & 0x02 != 0;
    let mut off = u16_at(rec, 0x14)? as usize;
    let mut names = Vec::new();
    let mut allocated = 0u64;
    let mut logical = 0u64;
    while off + 8 <= rec.len() {
        let ty = u32_at(rec, off)?;
        if ty == ATTR_END || ty == 0 {
            break;
        }
        let len = u32_at(rec, off + 4)? as usize;
        if len < 16 || off + len > rec.len() {
            break;
        }
        let non_resident = rec[off + 8] != 0;
        if ty == ATTR_FILE_NAME && !non_resident {
            let content_off = u16_at(rec, off + 0x14)? as usize;
            let content = off + content_off;
            if content + 0x42 <= rec.len() {
                let parent = file_ref_index(u64_at(rec, content)?);
                let name_len = rec[content + 0x40] as usize;
                let ns = rec[content + 0x41];
                let name_bytes = rec.get(content + 0x42..content + 0x42 + name_len * 2)?;
                let utf16: Vec<u16> = name_bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect();
                names.push(MftName {
                    parent,
                    namespace: ns,
                    name: String::from_utf16_lossy(&utf16),
                });
            }
        } else if ty == ATTR_DATA {
            if !non_resident {
                let content_len = u32_at(rec, off + 0x10).unwrap_or(0) as u64;
                logical = content_len;
                allocated = content_len;
            } else if off + 0x40 <= rec.len() {
                allocated = u64_at(rec, off + 0x28).unwrap_or(0);
                logical = u64_at(rec, off + 0x30).unwrap_or(allocated);
            }
        }
        off += len;
    }
    Some(MftRecord {
        index,
        in_use: true,
        is_dir,
        names,
        allocated,
        logical,
    })
}

fn preferred_name(names: &[MftName]) -> Option<&MftName> {
    names
        .iter()
        .find(|n| n.namespace == NS_WIN32 || n.namespace == NS_WIN32_DOS || n.namespace == NS_POSIX)
        .or_else(|| names.iter().find(|n| n.namespace != NS_DOS))
        .or_else(|| names.first())
}

/// Resolves out-of-order parents in one pass and drops orphans whose chain never reaches record 5.
/// Hard links: first preferred name keeps `$DATA` size; extra names get 0.
pub fn resolve_records(records: &[MftRecord]) -> Vec<ResolvedNode> {
    use std::collections::HashMap;
    let mut by_id: HashMap<u64, &MftRecord> = HashMap::new();
    for r in records {
        if r.in_use {
            by_id.insert(r.index, r);
        }
    }
    let mut parent_of: HashMap<u64, u64> = HashMap::new();
    for r in records {
        if !r.in_use {
            continue;
        }
        if let Some(n) = preferred_name(&r.names) {
            parent_of.insert(r.index, n.parent);
        }
    }

    fn reaches_root(id: u64, parent_of: &HashMap<u64, u64>) -> bool {
        let mut cur = id;
        for _ in 0..4096 {
            if cur == ROOT_RECORD {
                return true;
            }
            match parent_of.get(&cur) {
                Some(&p) if p != cur => cur = p,
                _ => return false,
            }
        }
        false
    }

    let mut out = Vec::new();
    for r in records {
        if !r.in_use || r.index == ROOT_RECORD {
            continue;
        }
        if !reaches_root(r.index, &parent_of) {
            continue;
        }
        let preferred = preferred_name(&r.names);
        let mut first = true;
        for n in &r.names {
            if n.namespace == NS_DOS && r.names.iter().any(|o| o.namespace != NS_DOS) {
                continue;
            }
            let is_pref = preferred.map(|p| p.name == n.name && p.namespace == n.namespace).unwrap_or(false);
            if !is_pref && n.namespace == NS_DOS {
                continue;
            }
            let size = if first && !r.is_dir { r.allocated } else { 0 };
            if is_pref || n.namespace != NS_DOS {
                out.push(ResolvedNode {
                    record: r.index,
                    parent: n.parent,
                    name: n.name.clone(),
                    is_dir: r.is_dir,
                    allocated: size,
                });
                first = false;
            }
        }
    }
    out
}

/// Builds a synthetic in-use FILE record for tests.
pub fn synth_record(index: u64, parent: u64, name: &str, is_dir: bool, allocated: u64) -> Vec<u8> {
    let mut rec = vec![0u8; 1024];
    rec[0..4].copy_from_slice(FILE_SIGNATURE);
    rec[0x14] = 0x38;
    rec[0x16] = 0x01 | if is_dir { 0x02 } else { 0 };
    let utf16: Vec<u16> = name.encode_utf16().collect();
    let name_bytes = utf16.len() * 2;
    // FILE_NAME resident attribute at 0x38
    let fn_len = 0x18 + 0x42 + name_bytes;
    let fn_len_aligned = (fn_len + 7) & !7;
    rec[0x38..0x3C].copy_from_slice(&ATTR_FILE_NAME.to_le_bytes());
    rec[0x3C..0x40].copy_from_slice(&(fn_len_aligned as u32).to_le_bytes());
    rec[0x40] = 0; // resident
    rec[0x48..0x4C].copy_from_slice(&((0x42 + name_bytes) as u32).to_le_bytes());
    rec[0x4C..0x4E].copy_from_slice(&0x18u16.to_le_bytes());
    let content = 0x38 + 0x18;
    rec[content..content + 8].copy_from_slice(&parent.to_le_bytes());
    rec[content + 0x40] = utf16.len() as u8;
    rec[content + 0x41] = NS_WIN32;
    for (i, u) in utf16.iter().enumerate() {
        rec[content + 0x42 + i * 2..content + 0x44 + i * 2].copy_from_slice(&u.to_le_bytes());
    }
    let data_off = 0x38 + fn_len_aligned;
    rec[data_off..data_off + 4].copy_from_slice(&ATTR_DATA.to_le_bytes());
    rec[data_off + 4..data_off + 8].copy_from_slice(&0x20u32.to_le_bytes());
    rec[data_off + 0x10..data_off + 0x14].copy_from_slice(&(allocated as u32).to_le_bytes());
    rec[data_off + 0x14..data_off + 0x16].copy_from_slice(&0x18u16.to_le_bytes());
    let end = data_off + 0x20;
    rec[end..end + 4].copy_from_slice(&ATTR_END.to_le_bytes());
    let _ = index;
    rec
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mft_out_of_order_parents_and_orphans() {
        // Record 5 = root. Child 20's parent is 10, but 10 appears after 20. Orphan 99 points at 50 (missing).
        let recs = vec![
            parse_record(20, &synth_record(20, 10, "late_child", false, 100)).unwrap(),
            parse_record(10, &synth_record(10, 5, "folder", true, 0)).unwrap(),
            parse_record(5, &synth_record(5, 5, ".", true, 0)).unwrap(),
            parse_record(99, &synth_record(99, 50, "orphan", false, 9)).unwrap(),
        ];
        let resolved = resolve_records(&recs);
        assert!(resolved.iter().any(|n| n.name == "folder" && n.parent == 5));
        assert!(resolved.iter().any(|n| n.name == "late_child" && n.parent == 10));
        assert!(!resolved.iter().any(|n| n.name == "orphan"));
    }

    #[test]
    fn unused_records_are_skipped() {
        let mut raw = synth_record(8, 5, "gone", false, 4);
        raw[0x16] = 0; // not in use
        let rec = parse_record(8, &raw).unwrap();
        assert!(!rec.in_use);
        assert!(resolve_records(&[rec]).is_empty());
    }
}
