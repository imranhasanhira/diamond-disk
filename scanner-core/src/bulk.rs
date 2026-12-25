//! macOS `getattrlistbulk(2)` high-throughput directory scanner with 256KB
//! 8-byte-aligned scratch buffer and strict bounds-checked packed record parser.

use crate::fd::{classify_errno, DirErrorKind};
use crate::node::{is_package_name, FLAG_DIR, FLAG_HIDDEN, FLAG_PACKAGE, FLAG_SIP, FLAG_SYMLINK};

/// 256 KB scratch buffer length in `u64` words (8-byte aligned).
pub const BULK_BUF_WORDS: usize = (256 * 1024) / 8;

/// `VREG` and `VDIR` and `VLNK` values from macOS `<sys/vnode.h>`.
const VREG: u32 = 1;
const VDIR: u32 = 2;
const VLNK: u32 = 5;

/// `SF_RESTRICTED` (System Integrity Protection) from macOS `<sys/stat.h>`.
const SF_RESTRICTED: u32 = 0x0008_0000;
/// `SF_DATALESS` (iCloud / FileProvider cloud-only placeholder) from macOS `<sys/stat.h>`.
const SF_DATALESS: u32 = 0x4000_0000;
/// `UF_HIDDEN` from macOS `<sys/stat.h>`.
const UF_HIDDEN: u32 = 0x0000_8000;
/// `ATTR_CMN_ERROR` from macOS `<sys/attr.h>` (missing in older `libc` versions).
const ATTR_CMN_ERROR: libc::attrgroup_t = 0x2000_0000;
/// Extended APFS attributes carried in `forkattr` when `FSOPT_ATTR_CMN_EXTENDED` is set.
const FSOPT_NOFOLLOW_VAL: u64 = 0x0000_0001;
const FSOPT_ATTR_CMN_EXTENDED_VAL: u64 = 0x0000_0020;
const ATTR_CMNEXT_CLONEID: libc::attrgroup_t = 0x0000_0100;
const ATTR_CMNEXT_EXT_FLAGS: libc::attrgroup_t = 0x0000_0200;
const EF_SHARES_ALL_BLOCKS: u64 = 0x0000_0040;

/// Single parsed entry produced by `getattrlistbulk` or `fallback`.
#[derive(Debug)]
pub struct DirEntry<'a> {
    pub name: &'a [u8],
    pub alloc_bytes: u64,
    pub flags: u16,
    pub file_id: u64,
    pub link_count: u32,
    pub clone_id: u64,
    pub shares_all_blocks: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AttrReference {
    attr_dataoffset: i32,
    attr_length: u32,
}

/// Reusable 256KB 8-byte-aligned scratch buffer per worker thread.
pub struct BulkBuffer {
    words: Vec<u64>,
}

impl Default for BulkBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl BulkBuffer {
    pub fn new() -> Self {
        Self {
            words: vec![0u64; BULK_BUF_WORDS],
        }
    }

    #[inline]
    pub fn as_mut_ptr_and_len(&mut self) -> (*mut libc::c_void, usize) {
        (
            self.words.as_mut_ptr() as *mut libc::c_void,
            self.words.len() * 8,
        )
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        let len = self.words.len() * 8;
        unsafe { std::slice::from_raw_parts(self.words.as_ptr() as *const u8, len) }
    }
}

/// Builds the canonical `libc::attrlist` requesting metadata in a single kernel round-trip.
#[inline]
fn build_attrlist(extended: bool) -> libc::attrlist {
    libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS
            | libc::ATTR_CMN_NAME
            | ATTR_CMN_ERROR
            | libc::ATTR_CMN_OBJTYPE
            | libc::ATTR_CMN_FILEID
            | libc::ATTR_CMN_FLAGS,
        volattr: 0,
        dirattr: 0,
        fileattr: libc::ATTR_FILE_ALLOCSIZE | libc::ATTR_FILE_LINKCOUNT,
        forkattr: if extended {
            ATTR_CMNEXT_CLONEID | ATTR_CMNEXT_EXT_FLAGS
        } else {
            0
        },
    }
}

#[inline]
fn read_unaligned<T: Copy>(buf: &[u8], offset: usize) -> Option<T> {
    let size = std::mem::size_of::<T>();
    if offset.checked_add(size)? > buf.len() {
        return None;
    }
    Some(unsafe { std::ptr::read_unaligned(buf.as_ptr().add(offset) as *const T) })
}

/// Scans an open directory FD using `getattrlistbulk(2)`, invoking `on_entry` for each item.
/// Returns `Ok(())` when the directory is fully consumed, or `Err(DirErrorKind)` on failure
/// (including `BulkUnsupported` so the caller can seamlessly invoke `fallback::scan_dir`).
pub fn scan_dir<F>(dir_fd: libc::c_int, buf: &mut BulkBuffer, mut on_entry: F) -> Result<(), DirErrorKind>
where
    F: FnMut(DirEntry<'_>),
{
    let mut use_extended = true;
    let mut attrlist = build_attrlist(use_extended);

    loop {
        let (ptr, cap) = buf.as_mut_ptr_and_len();
        let options = if use_extended {
            FSOPT_NOFOLLOW_VAL | FSOPT_ATTR_CMN_EXTENDED_VAL
        } else {
            FSOPT_NOFOLLOW_VAL
        };
        let count = unsafe {
            libc::getattrlistbulk(
                dir_fd,
                &mut attrlist as *mut libc::attrlist as *mut libc::c_void,
                ptr,
                cap,
                options,
            )
        };
        if count == 0 {
            return Ok(());
        }
        if count < 0 {
            let err = unsafe { *libc::__error() };
            if err == libc::EINTR {
                continue;
            }
            if use_extended && (err == libc::ENOTSUP || err == libc::EINVAL) {
                use_extended = false;
                attrlist = build_attrlist(false);
                continue;
            }
            return Err(classify_errno(err));
        }

        let bytes = buf.as_bytes();
        let mut record_start = 0usize;

        for _ in 0..count {
            let Some(entry_length) = read_unaligned::<u32>(bytes, record_start) else {
                break;
            };
            let entry_len = entry_length as usize;
            if entry_len < 4 {
                break;
            }
            let Some(record_end) = record_start.checked_add(entry_len) else {
                break;
            };
            if record_end > bytes.len() {
                break;
            }

            let record = &bytes[record_start..record_end];
            let mut cursor = 4usize;

            // 1. ATTR_CMN_RETURNED_ATTRS (attribute_set_t, 20 bytes)
            let Some(returned) = read_unaligned::<libc::attribute_set_t>(record, cursor) else {
                record_start = record_end;
                continue;
            };
            cursor += std::mem::size_of::<libc::attribute_set_t>();

            let cmn = returned.commonattr;
            let file = returned.fileattr;

            // 2. ATTR_CMN_ERROR (uint32_t) - Note: macOS emits ATTR_CMN_ERROR before NAME in returned order
            // Wait: actual macOS kernel attribute order in ATTR_CMN_* bit positions is:
            //   NAME       (0x00000001)
            //   OBJTYPE    (0x00000008)
            //   FLAGS      (0x00000200)
            //   FILEID     (0x02000000)
            //   RETURNED   (0x80000000) -- always first immediately after entry_length
            //   ERROR      (0x10000000) -- follows FILEID, precedes nothing else in commonattr!
            let mut name_slice: &[u8] = &[];
            if (cmn & libc::ATTR_CMN_NAME) != 0 {
                let ref_offset = cursor;
                if let Some(aref) = read_unaligned::<AttrReference>(record, ref_offset) {
                    cursor += std::mem::size_of::<AttrReference>();
                    if aref.attr_dataoffset >= 0 && aref.attr_length > 0 {
                        if let Some(start) = ref_offset.checked_add(aref.attr_dataoffset as usize) {
                            if let Some(end) = start.checked_add(aref.attr_length as usize) {
                                if end <= record.len() {
                                    let raw = &record[start..end];
                                    name_slice = match raw.iter().position(|&b| b == 0) {
                                        Some(nul) => &raw[..nul],
                                        None => raw,
                                    };
                                }
                            }
                        }
                    }
                } else {
                    record_start = record_end;
                    continue;
                }
            }

            // ATTR_CMN_OBJTYPE (fsobj_type_t / u32)
            let mut obj_type: u32 = 0;
            if (cmn & libc::ATTR_CMN_OBJTYPE) != 0 {
                if let Some(v) = read_unaligned::<u32>(record, cursor) {
                    obj_type = v;
                }
                cursor += 4;
            }

            // ATTR_CMN_FLAGS (u32)
            let mut bsd_flags: u32 = 0;
            if (cmn & libc::ATTR_CMN_FLAGS) != 0 {
                if let Some(v) = read_unaligned::<u32>(record, cursor) {
                    bsd_flags = v;
                }
                cursor += 4;
            }

            // ATTR_CMN_FILEID (u64)
            let mut file_id: u64 = 0;
            if (cmn & libc::ATTR_CMN_FILEID) != 0 {
                if let Some(v) = read_unaligned::<u64>(record, cursor) {
                    file_id = v;
                }
                cursor += 8;
            }

            // ATTR_CMN_ERROR (u32)
            let mut entry_error: u32 = 0;
            if (cmn & ATTR_CMN_ERROR) != 0 {
                if let Some(v) = read_unaligned::<u32>(record, cursor) {
                    entry_error = v;
                }
                cursor += 4;
            }

            // fileattr bits in ascending bit order:
            //   ATTR_FILE_LINKCOUNT (0x00000001) -> u32
            //   ATTR_FILE_ALLOCSIZE (0x00000004) -> i64 (off_t)
            let mut link_count: u32 = 1;
            if (file & libc::ATTR_FILE_LINKCOUNT) != 0 {
                if let Some(v) = read_unaligned::<u32>(record, cursor) {
                    link_count = v;
                }
                cursor += 4;
            }

            let mut alloc_bytes: u64 = 0;
            if (file & libc::ATTR_FILE_ALLOCSIZE) != 0 {
                if let Some(v) = read_unaligned::<i64>(record, cursor) {
                    if v > 0 {
                        alloc_bytes = v as u64;
                    }
                }
                cursor += 8;
            }

            // Extended forkattr bits (with FSOPT_ATTR_CMN_EXTENDED):
            //   ATTR_CMNEXT_CLONEID   (0x0100) -> u64
            //   ATTR_CMNEXT_EXT_FLAGS (0x0200) -> u64
            let fork = returned.forkattr;
            let mut clone_id: u64 = 0;
            let mut shares_all_blocks = false;
            if (fork & ATTR_CMNEXT_CLONEID) != 0 {
                if let Some(v) = read_unaligned::<u64>(record, cursor) {
                    clone_id = v;
                }
                cursor += 8;
            }
            if (fork & ATTR_CMNEXT_EXT_FLAGS) != 0 {
                if let Some(v) = read_unaligned::<u64>(record, cursor) {
                    shares_all_blocks = (v & EF_SHARES_ALL_BLOCKS) != 0;
                }
            }

            record_start = record_end;

            if entry_error != 0 || name_slice.is_empty() {
                continue;
            }
            if name_slice == b"." || name_slice == b".." {
                continue;
            }

            let mut flags = 0u16;
            match obj_type {
                VDIR => {
                    flags |= FLAG_DIR;
                    if is_package_name(name_slice) {
                        flags |= FLAG_PACKAGE;
                    }
                    alloc_bytes = 0;
                }
                VLNK => {
                    flags |= FLAG_SYMLINK;
                    alloc_bytes = 0;
                }
                VREG => {}
                _ => {
                    alloc_bytes = 0;
                }
            }

            if (bsd_flags & UF_HIDDEN) != 0 || name_slice.first() == Some(&b'.') {
                flags |= FLAG_HIDDEN;
            }
            if (bsd_flags & SF_RESTRICTED) != 0 {
                flags |= FLAG_SIP;
            }
            if (bsd_flags & SF_DATALESS) != 0 {
                flags |= crate::node::FLAG_CLOUD_PLACEHOLDER;
            }

            on_entry(DirEntry {
                name: name_slice,
                alloc_bytes,
                flags,
                file_id,
                link_count,
                clone_id,
                shares_all_blocks,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fd::open_dir_path;

    #[test]
    fn bulk_parses_real_apfs_directory() {
        let base = std::env::temp_dir().join(format!("dd_bulk_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("sub_dir")).unwrap();
        std::fs::write(base.join("hello.txt"), vec![b'A'; 8192]).unwrap();
        std::fs::write(base.join(".secret"), b"hidden").unwrap();
        std::os::unix::fs::symlink(base.join("hello.txt"), base.join("link.txt")).unwrap();
        // Long UTF-8 name near APFS 255-byte limit
        let long_name = format!("{}.dat", "é".repeat(120)); // 240 + 4 = 244 bytes
        std::fs::write(base.join(&long_name), b"long").unwrap();

        let fd = open_dir_path(&base).unwrap();
        let mut buf = BulkBuffer::new();
        let mut entries = Vec::new();
        scan_dir(fd.as_raw_fd(), &mut buf, |e| {
            entries.push((
                String::from_utf8_lossy(e.name).into_owned(),
                e.alloc_bytes,
                e.flags,
            ));
        })
        .unwrap();

        assert!(entries.iter().any(|(n, _, f)| n == "sub_dir" && (f & FLAG_DIR) != 0));
        assert!(entries.iter().any(|(n, b, f)| n == "hello.txt" && *b >= 8192 && (f & FLAG_DIR) == 0));
        assert!(entries.iter().any(|(n, _, f)| n == ".secret" && (f & FLAG_HIDDEN) != 0));
        assert!(entries.iter().any(|(n, _, f)| n == "link.txt" && (f & FLAG_SYMLINK) != 0));
        assert!(entries.iter().any(|(n, _, _)| n == &long_name));

        let _ = std::fs::remove_dir_all(&base);
    }
}
