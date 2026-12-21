//! Null-safe, panic-free (`catch_unwind`) C FFI boundary matching `scanner_core.h`.
#![allow(clippy::missing_safety_doc)]

use crate::node::FileNode;
use crate::pool::run_scan;
use crate::progress::{volume_used_bytes_if_mount_point, ProgressCounters, ScanProgress, ScanState};
use crate::search::search_tree;
use crate::snapshot::{open_mmap_fd, write_snapshot_fd};
use crate::tree::ScanTree;
use rustc_hash::FxHashSet;
use std::ffi::CStr;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

pub const SCANNER_CORE_VERSION: u32 = 0x0001_0000; // 1.0.0

#[repr(C)]
pub struct ScanConfig {
    pub target_paths: *const *const libc::c_char,
    pub target_count: usize,
    pub exclude_paths: *const *const libc::c_char,
    pub exclude_count: usize,
    pub thread_count: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct NodeSummary {
    pub allocated_bytes: u64,
    pub item_count: u32,
    pub parent_id: u32,
    pub flags: u16,
}

pub struct ScanHandle {
    progress: Arc<ProgressCounters>,
    cancel_flag: Arc<AtomicBool>,
    tree: Arc<RwLock<Option<ScanTree>>>,
    worker: Option<JoinHandle<()>>,
}

unsafe fn copy_c_paths(ptr: *const *const libc::c_char, count: usize) -> Vec<Vec<u8>> {
    if ptr.is_null() || count == 0 {
        return Vec::new();
    }
    let slice = std::slice::from_raw_parts(ptr, count);
    let mut out = Vec::with_capacity(count);
    for &p in slice {
        if !p.is_null() {
            let bytes = CStr::from_ptr(p).to_bytes();
            if !bytes.is_empty() {
                out.push(bytes.to_vec());
            }
        }
    }
    out
}

#[no_mangle]
pub extern "C" fn scanner_version() -> u32 {
    SCANNER_CORE_VERSION
}

#[no_mangle]
pub unsafe extern "C" fn scanner_start(config: *const ScanConfig) -> *mut ScanHandle {
    catch_unwind(AssertUnwindSafe(|| {
        if config.is_null() {
            return std::ptr::null_mut();
        }
        let cfg = &*config;
        let targets = copy_c_paths(cfg.target_paths, cfg.target_count);
        if targets.is_empty() {
            return std::ptr::null_mut();
        }
        let excludes_vec = copy_c_paths(cfg.exclude_paths, cfg.exclude_count);
        let mut excludes = FxHashSet::default();
        for ex in excludes_vec {
            let norm = if ex.len() > 1 && ex.ends_with(b"/") {
                ex[..ex.len() - 1].to_vec()
            } else {
                ex
            };
            excludes.insert(norm);
        }

        let mut total_vol_used = 0u64;
        for t in &targets {
            total_vol_used = total_vol_used.saturating_add(volume_used_bytes_if_mount_point(t));
        }

        let progress = Arc::new(ProgressCounters::new(total_vol_used));
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let tree_slot: Arc<RwLock<Option<ScanTree>>> = Arc::new(RwLock::new(None));

        let p_clone = Arc::clone(&progress);
        let c_clone = Arc::clone(&cancel_flag);
        let t_clone = Arc::clone(&tree_slot);
        let thread_count = cfg.thread_count;

        let worker = thread::spawn(move || {
            let (arenas, scan_state) =
                run_scan(targets, excludes, thread_count, Arc::clone(&p_clone), c_clone);
            match scan_state {
                ScanState::Done => {
                    p_clone.set_state(ScanState::Merging);
                    let merged = ScanTree::merge(arenas, total_vol_used);
                    if let Ok(mut guard) = t_clone.write() {
                        *guard = Some(merged);
                    }
                    p_clone.set_state(ScanState::Done);
                }
                other => {
                    p_clone.set_state(other);
                }
            }
        });

        Box::into_raw(Box::new(ScanHandle {
            progress,
            cancel_flag,
            tree: tree_slot,
            worker: Some(worker),
        }))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn scanner_poll_progress(
    handle: *const ScanHandle,
    out_progress: *mut ScanProgress,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || out_progress.is_null() {
            return;
        }
        *out_progress = (*handle).progress.snapshot();
    }));
}

#[no_mangle]
pub unsafe extern "C" fn scanner_cancel(handle: *mut ScanHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return;
        }
        (*handle).cancel_flag.store(true, Ordering::Release);
    }));
}

#[no_mangle]
pub unsafe extern "C" fn scanner_free(handle: *mut ScanHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return;
        }
        let mut h = Box::from_raw(handle);
        h.cancel_flag.store(true, Ordering::Release);
        if let Some(worker) = h.worker.take() {
            let _ = worker.join();
        }
    }));
}

#[no_mangle]
pub unsafe extern "C" fn scanner_write_snapshot_fd(
    handle: *const ScanHandle,
    fd: libc::c_int,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || fd < 0 {
            return false;
        }
        let Ok(guard) = (*handle).tree.read() else {
            return false;
        };
        let Some(ref tree) = *guard else {
            return false;
        };
        write_snapshot_fd(tree, fd)
    }))
    .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_open_mmap_fd(fd: libc::c_int) -> *mut ScanHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(tree) = open_mmap_fd(fd) else {
            return std::ptr::null_mut();
        };
        let files_count = tree.base_node_count() as u64;
        let bytes_count = tree.node(0).map(|n| n.size_bytes).unwrap_or(0);
        let denied_count = tree.denied_nodes.len() as u32;
        let progress = Arc::new(ProgressCounters::new(0));
        progress.flush_dir(files_count, bytes_count, denied_count);
        progress.set_state(ScanState::Done);

        Box::into_raw(Box::new(ScanHandle {
            progress,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            tree: Arc::new(RwLock::new(Some(tree))),
            worker: None,
        }))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn scanner_get_children(
    handle: *const ScanHandle,
    parent_node_id: u32,
    offset: u32,
    limit: u32,
    include_hidden: bool,
    out_nodes: *mut FileNode,
    out_node_ids: *mut u32,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || limit == 0 {
            return 0;
        }
        let Ok(mut guard) = (*handle).tree.write() else {
            return 0;
        };
        let Some(ref mut tree) = *guard else {
            return 0;
        };
        let (ids, _) = tree.get_children_page(parent_node_id, offset, limit, include_hidden);
        let n = ids.len();
        for (i, &id) in ids.iter().enumerate() {
            if !out_node_ids.is_null() {
                *out_node_ids.add(i) = id;
            }
            if !out_nodes.is_null() {
                if let Some(node) = tree.node(id) {
                    *out_nodes.add(i) = *node;
                }
            }
        }
        n
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_get_child_count(
    handle: *const ScanHandle,
    parent_node_id: u32,
    include_hidden: bool,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 0;
        }
        let Ok(mut guard) = (*handle).tree.write() else {
            return 0;
        };
        let Some(ref mut tree) = *guard else {
            return 0;
        };
        tree.get_child_count(parent_node_id, include_hidden)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_get_node_name(
    handle: *const ScanHandle,
    node_id: u32,
    out_buf: *mut u8,
    buf_len: usize,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 0;
        }
        let Ok(guard) = (*handle).tree.read() else {
            return 0;
        };
        let Some(ref tree) = *guard else {
            return 0;
        };
        let name = tree.node_name(node_id);
        let required = name.len();
        if !out_buf.is_null() && buf_len > 0 && required > 0 {
            let to_copy = required.min(buf_len);
            std::ptr::copy_nonoverlapping(name.as_ptr(), out_buf, to_copy);
        }
        required
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_get_full_path(
    handle: *const ScanHandle,
    node_id: u32,
    out_buf: *mut u8,
    buf_len: usize,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 0;
        }
        let Ok(guard) = (*handle).tree.read() else {
            return 0;
        };
        let Some(ref tree) = *guard else {
            return 0;
        };
        let mut path = Vec::with_capacity(128);
        tree.reconstruct_path(node_id, &mut path);
        let required = path.len();
        if !out_buf.is_null() && buf_len > 0 && required > 0 {
            let to_copy = required.min(buf_len);
            std::ptr::copy_nonoverlapping(path.as_ptr(), out_buf, to_copy);
        }
        required
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_get_node_summary(
    handle: *const ScanHandle,
    node_id: u32,
    out_summary: *mut NodeSummary,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || out_summary.is_null() {
            return false;
        }
        let Ok(guard) = (*handle).tree.read() else {
            return false;
        };
        let Some(ref tree) = *guard else {
            return false;
        };
        let Some(node) = tree.node(node_id) else {
            return false;
        };
        *out_summary = NodeSummary {
            allocated_bytes: node.size_bytes,
            item_count: tree.item_count(node_id),
            parent_id: node.parent,
            flags: node.flags,
        };
        true
    }))
    .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_search(
    handle: *const ScanHandle,
    query: *const libc::c_char,
    min_size: u64,
    required_flags: u16,
    include_hidden: bool,
    max_results: u32,
    out_node_ids: *mut u32,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || max_results == 0 {
            return 0;
        }
        let q = if query.is_null() {
            ""
        } else {
            CStr::from_ptr(query).to_str().unwrap_or("")
        };
        let Ok(guard) = (*handle).tree.read() else {
            return 0;
        };
        let Some(ref tree) = *guard else {
            return 0;
        };
        let results = search_tree(tree, q, min_size, required_flags, include_hidden, max_results);
        if !out_node_ids.is_null() {
            for (i, &id) in results.iter().enumerate() {
                *out_node_ids.add(i) = id;
            }
        }
        results.len()
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_mark_deleted(handle: *mut ScanHandle, node_id: u32) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return false;
        }
        let Ok(mut guard) = (*handle).tree.write() else {
            return false;
        };
        let Some(ref mut tree) = *guard else {
            return false;
        };
        tree.mark_deleted(node_id)
    }))
    .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_rescan_node(handle: *mut ScanHandle, node_id: u32) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return false;
        }
        let Ok(mut guard) = (*handle).tree.write() else {
            return false;
        };
        let Some(ref mut tree) = *guard else {
            return false;
        };
        tree.rescan_node(node_id)
    }))
    .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_get_denied_nodes(
    handle: *const ScanHandle,
    offset: u32,
    limit: u32,
    out_node_ids: *mut u32,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 0;
        }
        let Ok(guard) = (*handle).tree.read() else {
            return 0;
        };
        let Some(ref tree) = *guard else {
            return 0;
        };
        let denied = &tree.denied_nodes;
        let total = denied.len();
        if limit == 0 || out_node_ids.is_null() {
            return total;
        }
        let s = (offset as usize).min(total);
        let e = s.saturating_add(limit as usize).min(total);
        let count = e - s;
        for (i, &id) in denied[s..e].iter().enumerate() {
            *out_node_ids.add(i) = id;
        }
        count
    }))
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn null_pointers_never_crash() {
        unsafe {
            assert!(scanner_version() > 0);
            assert!(scanner_start(std::ptr::null()).is_null());
            scanner_poll_progress(std::ptr::null(), std::ptr::null_mut());
            scanner_cancel(std::ptr::null_mut());
            scanner_free(std::ptr::null_mut());
            assert!(!scanner_write_snapshot_fd(std::ptr::null(), -1));
            assert!(scanner_open_mmap_fd(-1).is_null());
            assert_eq!(scanner_get_child_count(std::ptr::null(), 0, true), 0);
            assert_eq!(
                scanner_get_children(std::ptr::null(), 0, 0, 10, true, std::ptr::null_mut(), std::ptr::null_mut()),
                0
            );
            assert_eq!(scanner_get_node_name(std::ptr::null(), 0, std::ptr::null_mut(), 0), 0);
            assert_eq!(scanner_get_full_path(std::ptr::null(), 0, std::ptr::null_mut(), 0), 0);
            assert!(!scanner_get_node_summary(std::ptr::null(), 0, std::ptr::null_mut()));
            assert_eq!(
                scanner_search(std::ptr::null(), std::ptr::null(), 0, 0, true, 10, std::ptr::null_mut()),
                0
            );
            assert!(!scanner_mark_deleted(std::ptr::null_mut(), 0));
            assert!(!scanner_rescan_node(std::ptr::null_mut(), 0));
            assert_eq!(scanner_get_denied_nodes(std::ptr::null(), 0, 10, std::ptr::null_mut()), 0);
        }
    }

    #[test]
    fn mmap_cow_snapshot_round_trip_and_mutations() {
        let base = std::env::temp_dir().join(format!("dd_ffi_mmap_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("sub")).unwrap();
        std::fs::write(base.join("sub/big.bin"), vec![3u8; 32_768]).unwrap();
        std::fs::write(base.join("small.txt"), b"ok").unwrap();

        let cpath = CString::new(base.to_string_lossy().as_bytes()).unwrap();
        let targets = [cpath.as_ptr()];
        let cfg = ScanConfig {
            target_paths: targets.as_ptr(),
            target_count: 1,
            exclude_paths: std::ptr::null(),
            exclude_count: 0,
            thread_count: 2,
        };

        unsafe {
            let h = scanner_start(&cfg);
            assert!(!h.is_null());
            let mut prog = ScanProgress::default();
            loop {
                scanner_poll_progress(h, &mut prog);
                if prog.state >= 2 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert_eq!(prog.state, 2);

            let snap_path = CString::new(
                std::env::temp_dir()
                    .join(format!("dd_snap_{}.bin", std::process::id()))
                    .to_string_lossy()
                    .as_bytes(),
            )
            .unwrap();
            let fd = libc::open(
                snap_path.as_ptr(),
                libc::O_RDWR | libc::O_CREAT | libc::O_TRUNC,
                0o600,
            );
            assert!(fd >= 0);
            libc::unlink(snap_path.as_ptr());

            assert!(scanner_write_snapshot_fd(h, fd));
            scanner_free(h);

            let mh = scanner_open_mmap_fd(fd);
            libc::close(fd);
            assert!(!mh.is_null());

            let count = scanner_get_child_count(mh, 1, true);
            assert_eq!(count, 2);

            let mut ids = [0u32; 4];
            let mut nodes = [FileNode::default(); 4];
            let got = scanner_get_children(mh, 1, 0, 4, true, nodes.as_mut_ptr(), ids.as_mut_ptr());
            assert_eq!(got, 2);

            // COW mark_deleted on mmap-backed tree
            assert!(scanner_mark_deleted(mh, ids[0]));
            assert_eq!(scanner_get_child_count(mh, 1, true), 1);

            scanner_free(mh);
        }

        let _ = std::fs::remove_dir_all(&base);
    }
}
