//! Null-safe, panic-free (`catch_unwind`) C FFI boundary matching `scanner_core.h`.
#![allow(clippy::missing_safety_doc)]

use crate::node::FileNode;
use crate::pool::run_scan;
use crate::progress::{volume_used_bytes_if_mount_point, ProgressCounters, ScanProgress, ScanState};
use crate::search::search_tree;
#[cfg(unix)]
use crate::snapshot::{open_mmap_fd, write_snapshot_fd};
use crate::tree::ScanTree;
pub use crate::watcher::LiveWatchStatus;
use crate::watcher::{live_watch_capability, LiveWatchState, LiveWatcher, UnsupportedReason};
use rustc_hash::FxHashSet;
use std::ffi::CStr;
pub use crate::platform::InspectorMeta;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};

pub const SCANNER_CORE_VERSION: u32 = 0x0001_0000; // 1.0.0

#[repr(C)]
pub struct ScanConfig {
    pub target_paths: *const *const std::os::raw::c_char,
    pub target_count: usize,
    pub exclude_paths: *const *const std::os::raw::c_char,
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

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RescanProgress {
    pub files_scanned: u64,
    pub bytes_scanned: u64,
    pub running: u8,
}

pub struct ScanHandle {
    progress: Arc<ProgressCounters>,
    cancel_flag: Arc<AtomicBool>,
    tree: Arc<RwLock<Option<ScanTree>>>,
    worker: Option<JoinHandle<()>>,
    rescan_busy: AtomicBool,
    rescan_cancel: Arc<AtomicBool>,
    rescan_progress: Mutex<Arc<ProgressCounters>>,
    excludes: Arc<FxHashSet<Vec<u8>>>,
    is_mmap_snapshot: bool,
    live_state: Arc<LiveWatchState>,
    live_watcher: Mutex<Option<LiveWatcher>>,
}

impl ScanHandle {
    fn new(
        progress: Arc<ProgressCounters>,
        cancel_flag: Arc<AtomicBool>,
        tree: Arc<RwLock<Option<ScanTree>>>,
        worker: Option<JoinHandle<()>>,
        excludes: Arc<FxHashSet<Vec<u8>>>,
        is_mmap_snapshot: bool,
    ) -> Self {
        Self {
            progress,
            cancel_flag,
            tree,
            worker,
            rescan_busy: AtomicBool::new(false),
            rescan_cancel: Arc::new(AtomicBool::new(false)),
            rescan_progress: Mutex::new(Arc::new(ProgressCounters::new(0))),
            excludes,
            is_mmap_snapshot,
            live_state: Arc::new(LiveWatchState::default()),
            live_watcher: Mutex::new(None),
        }
    }

    fn stop_live(&self) {
        if let Ok(mut slot) = self.live_watcher.lock() {
            if let Some(mut w) = slot.take() {
                w.stop();
            }
        }
        self.live_state.active.store(false, Ordering::Release);
    }

    fn wait_for_rescan(&self) {
        self.rescan_cancel.store(true, Ordering::Release);
        while self.rescan_busy.load(Ordering::Acquire) {
            thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    pub(crate) fn tree_arc(&self) -> Arc<RwLock<Option<ScanTree>>> {
        Arc::clone(&self.tree)
    }
}

unsafe fn copy_c_paths(ptr: *const *const std::os::raw::c_char, count: usize) -> Vec<Vec<u8>> {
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

        let excludes_arc = Arc::new(excludes);
        let ex_clone = Arc::clone(&excludes_arc);
        let worker = thread::spawn(move || {
            let (arenas, scan_state) = run_scan(
                targets,
                (*ex_clone).clone(),
                thread_count,
                Arc::clone(&p_clone),
                c_clone,
            );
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

        Box::into_raw(Box::new(ScanHandle::new(
            progress,
            cancel_flag,
            tree_slot,
            Some(worker),
            excludes_arc,
            false,
        )))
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
pub unsafe extern "C" fn scanner_poll_live_preview(
    handle: *const ScanHandle,
    out_nodes: *mut crate::preview::LivePreviewNode,
    max_nodes: usize,
    out_name_buf: *mut u8,
    name_buf_len: usize,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || out_nodes.is_null() || out_name_buf.is_null() || max_nodes == 0 {
            return 0;
        }
        let nodes = std::slice::from_raw_parts_mut(out_nodes, max_nodes);
        let names = std::slice::from_raw_parts_mut(out_name_buf, name_buf_len);
        let h: &ScanHandle = &*handle;
        h.progress.preview.poll(nodes, names)
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_cancel(handle: *mut ScanHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return;
        }
        (*handle).cancel_flag.store(true, Ordering::Release);
        (*handle).rescan_cancel.store(true, Ordering::Release);
    }));
}

#[no_mangle]
pub unsafe extern "C" fn scanner_free(handle: *mut ScanHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return;
        }
        (*handle).cancel_flag.store(true, Ordering::Release);
        (*handle).stop_live();
        (*handle).wait_for_rescan();
        let mut h = Box::from_raw(handle);
        if let Some(worker) = h.worker.take() {
            let _ = worker.join();
        }
        drop(h);
        crate::tree::release_unused_memory();
    }));
}

#[cfg(unix)]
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

#[cfg(unix)]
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

        Box::into_raw(Box::new(ScanHandle::new(
            progress,
            Arc::new(AtomicBool::new(false)),
            Arc::new(RwLock::new(Some(tree))),
            None,
            Arc::new(FxHashSet::default()),
            true,
        )))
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
                    *out_nodes.add(i) = node;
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
    query: *const std::os::raw::c_char,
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
        let h = &*handle;
        if h
            .rescan_busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        h.rescan_cancel.store(false, Ordering::Release);
        let progress = Arc::new(ProgressCounters::new(0));
        if let Ok(mut slot) = h.rescan_progress.lock() {
            *slot = Arc::clone(&progress);
        }
        let ok = rescan_unlocked(h, node_id, progress);
        h.rescan_busy.store(false, Ordering::Release);
        ok
    }))
    .unwrap_or(false)
}

fn rescan_unlocked(handle: &ScanHandle, node_id: u32, progress: Arc<ProgressCounters>) -> bool {
    let path = {
        let Ok(guard) = handle.tree.read() else {
            return false;
        };
        let Some(tree) = guard.as_ref() else {
            return false;
        };
        let Some(path) = tree.rescan_target(node_id) else {
            return false;
        };
        path
    };
    if !crate::platform::path_exists(&path) {
        let Ok(mut guard) = handle.tree.write() else {
            return false;
        };
        let Some(tree) = guard.as_mut() else {
            return false;
        };
        return tree.mark_deleted(node_id);
    }

    let cancel = Arc::clone(&handle.rescan_cancel);
    let (arenas, state) = run_scan(vec![path], FxHashSet::default(), 4, progress, cancel);
    if state != ScanState::Done {
        return false;
    }
    let sub = ScanTree::merge(arenas, 0);
    let Ok(mut guard) = handle.tree.write() else {
        return false;
    };
    let Some(tree) = guard.as_mut() else {
        return false;
    };
    tree.apply_rescan_subtree(node_id, &sub)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_poll_rescan_progress(
    handle: *const ScanHandle,
    out_progress: *mut RescanProgress,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || out_progress.is_null() {
            return;
        }
        let h = &*handle;
        let snap = h
            .rescan_progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot();
        *out_progress = RescanProgress {
            files_scanned: snap.files_scanned,
            bytes_scanned: snap.bytes_scanned,
            running: u8::from(h.rescan_busy.load(Ordering::Acquire)),
        };
    }));
}

#[no_mangle]
pub unsafe extern "C" fn scanner_rescan_in_progress(handle: *const ScanHandle) -> bool {
    if handle.is_null() {
        return false;
    }
    (*handle).rescan_busy.load(Ordering::Acquire)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_live_capability(
    handle: *const ScanHandle,
    out_reason: *mut u8,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            if !out_reason.is_null() {
                *out_reason = UnsupportedReason::PathNotFound as u8;
            }
            return false;
        }
        let h = &*handle;
        let (roots, dir_count) = {
            let Ok(guard) = h.tree.read() else {
                if !out_reason.is_null() {
                    *out_reason = UnsupportedReason::PathNotFound as u8;
                }
                return false;
            };
            let Some(ref tree) = *guard else {
                if !out_reason.is_null() {
                    *out_reason = UnsupportedReason::PathNotFound as u8;
                }
                return false;
            };
            (tree.watch_roots(), tree.dir_count())
        };
        match live_watch_capability(&roots, dir_count, h.is_mmap_snapshot) {
            Ok(()) => {
                if !out_reason.is_null() {
                    *out_reason = UnsupportedReason::None as u8;
                }
                true
            }
            Err(reason) => {
                if !out_reason.is_null() {
                    *out_reason = reason as u8;
                }
                false
            }
        }
    }))
    .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_live_start(handle: *mut ScanHandle) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return false;
        }
        let h = &*handle;
        h.stop_live();
        let (roots, dir_count) = {
            let Ok(guard) = h.tree.read() else {
                return false;
            };
            let Some(ref tree) = *guard else {
                return false;
            };
            (tree.watch_roots(), tree.dir_count())
        };
        if live_watch_capability(&roots, dir_count, h.is_mmap_snapshot).is_err() {
            return false;
        }
        match LiveWatcher::start(
            roots,
            Arc::clone(&h.excludes),
            Arc::clone(&h.tree),
            Arc::clone(&h.live_state),
        ) {
            Ok(w) => {
                if let Ok(mut slot) = h.live_watcher.lock() {
                    *slot = Some(w);
                }
                true
            }
            Err(reason) => {
                h.live_state.reason.store(reason as u8, Ordering::Release);
                false
            }
        }
    }))
    .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_live_stop(handle: *mut ScanHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return;
        }
        (*handle).stop_live();
    }));
}

#[no_mangle]
pub unsafe extern "C" fn scanner_live_poll(
    handle: *const ScanHandle,
    out_status: *mut LiveWatchStatus,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || out_status.is_null() {
            return;
        }
        *out_status = (*handle).live_state.snapshot();
    }));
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

/// Fixed-layout volume record for `scanner_list_volumes`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VolumeInfoC {
    pub mount_path: [u8; 512],
    pub display_name: [u8; 256],
    pub filesystem: [u8; 64],
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub purgeable_bytes: u64,
    pub media_class: u8,
    pub read_only: u8,
    pub recommended_threads: u8,
    pub _pad: u8,
}

fn copy_cstr_bytes(dst: &mut [u8], src: &str) {
    let bytes = src.as_bytes();
    let n = bytes.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&bytes[..n]);
    dst[n] = 0;
}

#[no_mangle]
pub unsafe extern "C" fn scanner_list_volumes(out: *mut VolumeInfoC, max_count: usize) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        let vols = crate::platform::list_volumes();
        if out.is_null() || max_count == 0 {
            return vols.len();
        }
        let n = vols.len().min(max_count);
        for (i, v) in vols.iter().take(n).enumerate() {
            let mut rec = VolumeInfoC {
                mount_path: [0; 512],
                display_name: [0; 256],
                filesystem: [0; 64],
                total_bytes: v.total_bytes,
                used_bytes: v.used_bytes,
                free_bytes: v.free_bytes,
                purgeable_bytes: v.purgeable_bytes,
                media_class: v.media_class,
                read_only: u8::from(v.read_only),
                recommended_threads: v.recommended_threads,
                _pad: 0,
            };
            copy_cstr_bytes(&mut rec.mount_path, &v.mount_path);
            copy_cstr_bytes(&mut rec.display_name, &v.display_name);
            copy_cstr_bytes(&mut rec.filesystem, &v.filesystem);
            *out.add(i) = rec;
        }
        n
    }))
    .unwrap_or(0)
}

/// Returns 0 = safe, 1 = soft warning, 2 = hard blocked.
#[no_mangle]
pub unsafe extern "C" fn scanner_evaluate_safety(
    path: *const std::os::raw::c_char,
    flags: u16,
    is_read_only: bool,
    is_ejected: bool,
) -> u8 {
    catch_unwind(AssertUnwindSafe(|| {
        if path.is_null() {
            return 2;
        }
        let s = CStr::from_ptr(path).to_str().unwrap_or("");
        match crate::platform::evaluate_safety(s, flags, is_read_only, is_ejected) {
            crate::platform::SafetyVerdict::Safe => 0,
            crate::platform::SafetyVerdict::SoftWarning => 1,
            crate::platform::SafetyVerdict::HardBlocked => 2,
        }
    }))
    .unwrap_or(2)
}

#[no_mangle]
pub unsafe extern "C" fn scanner_get_inspector_meta(
    path: *const std::os::raw::c_char,
    out_meta: *mut crate::platform::InspectorMeta,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if path.is_null() || out_meta.is_null() {
            return false;
        }
        let bytes = CStr::from_ptr(path).to_bytes();
        let Some(meta) = crate::platform::inspector_meta(bytes) else {
            return false;
        };
        *out_meta = meta;
        true
    }))
    .unwrap_or(false)
}

#[cfg(windows)]
#[no_mangle]
pub unsafe extern "C" fn scanner_write_snapshot_named(
    handle: *const ScanHandle,
    mapping_name_utf8: *const std::os::raw::c_char,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || mapping_name_utf8.is_null() {
            return false;
        }
        let Ok(guard) = (*handle).tree.read() else {
            return false;
        };
        let Some(ref tree) = *guard else {
            return false;
        };
        let name = CStr::from_ptr(mapping_name_utf8).to_str().unwrap_or("");
        crate::snapshot::write_snapshot_named(tree, name)
    }))
    .unwrap_or(false)
}

#[cfg(windows)]
#[no_mangle]
pub unsafe extern "C" fn scanner_open_mmap_named(
    mapping_name_utf8: *const std::os::raw::c_char,
) -> *mut ScanHandle {
    catch_unwind(AssertUnwindSafe(|| {
        if mapping_name_utf8.is_null() {
            return std::ptr::null_mut();
        }
        let name = CStr::from_ptr(mapping_name_utf8).to_str().unwrap_or("");
        let Some(tree) = crate::snapshot::open_mmap_named(name) else {
            return std::ptr::null_mut();
        };
        let files_count = tree.base_node_count() as u64;
        let bytes_count = tree.node(0).map(|n| n.size_bytes).unwrap_or(0);
        let denied_count = tree.denied_nodes.len() as u32;
        let progress = Arc::new(ProgressCounters::new(0));
        progress.flush_dir(files_count, bytes_count, denied_count);
        progress.set_state(ScanState::Done);
        Box::into_raw(Box::new(ScanHandle::new(
            progress,
            Arc::new(AtomicBool::new(false)),
            Arc::new(RwLock::new(Some(tree))),
            None,
            Arc::new(FxHashSet::default()),
            true,
        )))
    }))
    .unwrap_or(std::ptr::null_mut())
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
            assert_eq!(
                scanner_poll_live_preview(std::ptr::null(), std::ptr::null_mut(), 0, std::ptr::null_mut(), 0),
                0
            );
            scanner_free(std::ptr::null_mut());
            #[cfg(unix)]
            {
                assert!(!scanner_write_snapshot_fd(std::ptr::null(), -1));
                assert!(scanner_open_mmap_fd(-1).is_null());
            }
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
            scanner_poll_rescan_progress(std::ptr::null(), std::ptr::null_mut());
            assert!(!scanner_rescan_in_progress(std::ptr::null()));
            assert_eq!(scanner_get_denied_nodes(std::ptr::null(), 0, 10, std::ptr::null_mut()), 0);
            assert_eq!(scanner_evaluate_safety(std::ptr::null(), 0, false, false), 2);
            assert!(!scanner_get_inspector_meta(std::ptr::null(), std::ptr::null_mut()));
            let _ = scanner_list_volumes(std::ptr::null_mut(), 0);
        }
    }

    #[test]
    fn list_volumes_and_inspector_and_safety() {
        let n = unsafe { scanner_list_volumes(std::ptr::null_mut(), 0) };
        assert!(n > 0);
        let mut vols = vec![
            VolumeInfoC {
                mount_path: [0; 512],
                display_name: [0; 256],
                filesystem: [0; 64],
                total_bytes: 0,
                used_bytes: 0,
                free_bytes: 0,
                purgeable_bytes: 0,
                media_class: 0,
                read_only: 0,
                recommended_threads: 0,
                _pad: 0,
            };
            n
        ];
        let got = unsafe { scanner_list_volumes(vols.as_mut_ptr(), vols.len()) };
        assert_eq!(got, n);
        #[cfg(not(windows))]
        let root = CString::new("/").unwrap();
        #[cfg(windows)]
        let root = CString::new("C:\\").unwrap();
        unsafe {
            assert_eq!(scanner_evaluate_safety(root.as_ptr(), 0, false, false), 2);
            let mut meta = InspectorMeta::default();
            let tmp = CString::new(std::env::temp_dir().to_string_lossy().as_bytes()).unwrap();
            assert!(scanner_get_inspector_meta(tmp.as_ptr(), &mut meta));
        }
    }

    #[cfg(unix)]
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
            let mut name_buf = [0u8; 64];
            let nlen = scanner_get_node_name(mh, 1, name_buf.as_mut_ptr(), name_buf.len());
            assert!(nlen > 0);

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

    #[cfg(unix)]
    #[test]
    fn mmap_snapshot_keeps_hidden_space_overlay() {
        let mut arena = crate::node::ThreadArena::new(0);
        let r = arena.push_node(crate::node::NO_PARENT, b"/", 0, crate::node::FLAG_DIR);
        let _ = arena.push_node(arena.packed_ref(r), b"file.bin", 1000, 0);
        let tree = crate::tree::ScanTree::merge(vec![arena], 5000);
        let snap_path = std::env::temp_dir().join(format!("dd_hidden_snap_{}.bin", std::process::id()));
        let cpath = CString::new(snap_path.to_string_lossy().as_bytes()).unwrap();
        unsafe {
            let fd = libc::open(
                cpath.as_ptr(),
                libc::O_RDWR | libc::O_CREAT | libc::O_TRUNC,
                0o600,
            );
            assert!(fd >= 0);
            assert!(crate::snapshot::write_snapshot_fd(&tree, fd));
            let mapped = crate::snapshot::open_mmap_fd(fd).expect("mmap");
            libc::close(fd);
            let _ = std::fs::remove_file(&snap_path);
            let mut mapped = mapped;
            let (kids, count) = mapped.get_children_page(1, 0, 10, true);
            assert_eq!(count, 2);
            assert!(kids.iter().any(|&id| mapped.node_name(id) == b"Hidden Space"));
        }
    }

    #[test]
    fn rescan_does_not_block_readers() {
        let base = std::env::temp_dir().join(format!("dd_ffi_rescan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        for i in 0..12_000 {
            std::fs::write(base.join(format!("f{i:05}.bin")), b"x").unwrap();
        }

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

            let mut root_ids = [0u32; 1];
            let mut root_nodes = [FileNode {
                size_bytes: 0,
                parent: 0,
                name_offset: 0,
                name_len: 0,
                flags: 0,
            }; 1];
            let n = scanner_get_children(
                h,
                0,
                0,
                1,
                true,
                root_nodes.as_mut_ptr(),
                root_ids.as_mut_ptr(),
            );
            assert_eq!(n, 1);
            let root = root_ids[0];

            let handle_addr = h as usize;
            let worker = std::thread::spawn(move || {
                scanner_rescan_node(handle_addr as *mut ScanHandle, root)
            });

            let mut saw_busy = false;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while std::time::Instant::now() < deadline {
                if scanner_rescan_in_progress(h) {
                    saw_busy = true;
                    break;
                }
                if worker.is_finished() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert!(saw_busy, "rescan finished before a reader could observe it");
            assert!(
                !scanner_rescan_node(h, root),
                "a second rescan must be refused while one is running"
            );

            let started = std::time::Instant::now();
            let count = scanner_get_child_count(h, root, true);
            let elapsed = started.elapsed();
            assert!(count > 0);
            assert!(
                elapsed < std::time::Duration::from_millis(50),
                "child read during rescan took {elapsed:?}"
            );

            assert!(worker.join().unwrap());
            assert!(!scanner_rescan_in_progress(h));
            let after = scanner_get_child_count(h, root, true);
            assert_eq!(after, 12_000);
            scanner_free(h);
        }

        let _ = std::fs::remove_dir_all(&base);
    }
}
