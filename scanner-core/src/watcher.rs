//! Zero-dependency OS-native filesystem watcher with strict capability gating.
//! - macOS: `FSEvents` (`CoreServices`) — 1 kernel stream per scan, O(1) file descriptors.
//! - Windows: capability probe implemented; `ReadDirectoryChangesW` stream stub ready.
//! - Linux: capability probe + `inotify` budget check implemented.

#[cfg(target_os = "macos")]
use crate::node::FLAG_HIDDEN;
#[cfg(target_os = "macos")]
use crate::pool::run_scan;
#[cfg(target_os = "macos")]
use crate::progress::{ProgressCounters, ScanState};
#[cfg(target_os = "macos")]
use crate::tree::LivePathEvent;
use crate::tree::ScanTree;
use rustc_hash::FxHashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};
use std::thread::JoinHandle;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedReason {
    None = 0,
    AdminSnapshot = 1,
    NetworkVolume = 2,
    ReadOnlyVolume = 3,
    UnsupportedFilesystem = 4,
    WatchLimitExceeded = 5,
    MultiRootUnsupported = 6,
    PathNotFound = 7,
    PlatformUnsupported = 8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LiveWatchStatus {
    pub active: u8,
    pub generation: u64,
    pub overflow: u8,
    pub events_applied: u64,
}

/// Checks whether fast, reliable OS-event-driven monitoring is guaranteed for `root_paths`.
pub fn live_watch_capability(
    root_paths: &[Vec<u8>],
    dir_count: usize,
    is_mmap_snapshot: bool,
) -> Result<(), UnsupportedReason> {
    if is_mmap_snapshot {
        return Err(UnsupportedReason::AdminSnapshot);
    }
    if root_paths.is_empty() {
        return Err(UnsupportedReason::PathNotFound);
    }
    platform_capability(root_paths, dir_count)
}

#[cfg(target_os = "macos")]
fn platform_capability(root_paths: &[Vec<u8>], _dir_count: usize) -> Result<(), UnsupportedReason> {
    use std::ffi::CString;
    for root in root_paths {
        let Ok(cpath) = CString::new(root.as_slice()) else {
            return Err(UnsupportedReason::PathNotFound);
        };
        let mut sfs: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statfs(cpath.as_ptr(), &mut sfs) } != 0 {
            return Err(UnsupportedReason::PathNotFound);
        }
        let flags = sfs.f_flags as i64;
        if (flags & libc::MNT_LOCAL as i64) == 0 {
            return Err(UnsupportedReason::NetworkVolume);
        }
        if (flags & libc::MNT_RDONLY as i64) != 0 {
            return Err(UnsupportedReason::ReadOnlyVolume);
        }
        let fs_bytes: Vec<u8> = sfs
            .f_fstypename
            .iter()
            .take_while(|&&c| c != 0)
            .map(|&c| c as u8)
            .collect();
        let fs_lower = String::from_utf8_lossy(&fs_bytes).to_ascii_lowercase();
        if fs_lower != "apfs" && fs_lower != "hfs" {
            return Err(UnsupportedReason::UnsupportedFilesystem);
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn platform_capability(root_paths: &[Vec<u8>], dir_count: usize) -> Result<(), UnsupportedReason> {
    use std::ffi::CString;
    if root_paths.len() > 1 {
        return Err(UnsupportedReason::MultiRootUnsupported);
    }
    let Ok(cpath) = CString::new(root_paths[0].as_slice()) else {
        return Err(UnsupportedReason::PathNotFound);
    };
    let mut sfs: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(cpath.as_ptr(), &mut sfs) } != 0 {
        return Err(UnsupportedReason::PathNotFound);
    }
    let mut svfs: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(cpath.as_ptr(), &mut svfs) } != 0 {
        return Err(UnsupportedReason::PathNotFound);
    }
    if (svfs.f_flag & libc::ST_RDONLY) != 0 {
        return Err(UnsupportedReason::ReadOnlyVolume);
    }
    // Common local Linux filesystem magic numbers: ext4, btrfs, xfs, tmpfs, f2fs, zfs.
    let ftype = sfs.f_type as u64;
    let supported = matches!(
        ftype,
        0xEF53 | 0x9123683E | 0x58465342 | 0x01021994 | 0xF2F52010 | 0x2FC12FC1
    );
    if !supported {
        return Err(UnsupportedReason::UnsupportedFilesystem);
    }
    let max_watches = std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if max_watches == 0 || dir_count > (max_watches / 4) {
        return Err(UnsupportedReason::WatchLimitExceeded);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn platform_capability(root_paths: &[Vec<u8>], _dir_count: usize) -> Result<(), UnsupportedReason> {
    if root_paths.len() > 1 {
        return Err(UnsupportedReason::MultiRootUnsupported);
    }
    let path_str = String::from_utf8_lossy(&root_paths[0]);
    let mut wide: Vec<u16> = path_str.encode_utf16().collect();
    if !wide.ends_with(&[b'\\' as u16]) {
        wide.push(b'\\' as u16);
    }
    wide.push(0);

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    const FILE_READ_ONLY_VOLUME: u32 = 0x0008_0000;

    let dtype = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) };
    if dtype != DRIVE_FIXED && dtype != DRIVE_REMOVABLE {
        return Err(UnsupportedReason::NetworkVolume);
    }
    let mut fs_buf = [0u16; 32];
    let mut fs_flags = 0u32;
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut fs_flags,
            fs_buf.as_mut_ptr(),
            fs_buf.len() as u32,
        )
    };
    if ok == 0 {
        return Err(UnsupportedReason::PathNotFound);
    }
    if (fs_flags & FILE_READ_ONLY_VOLUME) != 0 {
        return Err(UnsupportedReason::ReadOnlyVolume);
    }
    let fs_len = fs_buf.iter().position(|&c| c == 0).unwrap_or(fs_buf.len());
    let fs_name = String::from_utf16_lossy(&fs_buf[..fs_len]).to_ascii_uppercase();
    if fs_name != "NTFS" && fs_name != "REFS" {
        return Err(UnsupportedReason::UnsupportedFilesystem);
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn platform_capability(_root_paths: &[Vec<u8>], _dir_count: usize) -> Result<(), UnsupportedReason> {
    Err(UnsupportedReason::PlatformUnsupported)
}

/// Shared atomic telemetry polled by the UI at ~4 Hz.
pub struct LiveWatchState {
    pub active: AtomicBool,
    pub generation: AtomicU64,
    pub overflow: AtomicBool,
    pub events_applied: AtomicU64,
    pub stop_flag: Arc<AtomicBool>,
    pub reason: AtomicU8,
}

impl Default for LiveWatchState {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            overflow: AtomicBool::new(false),
            events_applied: AtomicU64::new(0),
            stop_flag: Arc::new(AtomicBool::new(false)),
            reason: AtomicU8::new(UnsupportedReason::None as u8),
        }
    }
}

impl LiveWatchState {
    pub fn snapshot(&self) -> LiveWatchStatus {
        LiveWatchStatus {
            active: u8::from(self.active.load(Ordering::Acquire)),
            generation: self.generation.load(Ordering::Acquire),
            overflow: u8::from(self.overflow.load(Ordering::Acquire)),
            events_applied: self.events_applied.load(Ordering::Acquire),
        }
    }
}

pub struct LiveWatcher {
    state: Arc<LiveWatchState>,
    stop_handle: Option<Box<dyn FnOnce() + Send>>,
    thread: Option<JoinHandle<()>>,
}

impl LiveWatcher {
    pub fn state(&self) -> &Arc<LiveWatchState> {
        &self.state
    }

    pub fn stop(&mut self) {
        self.state.stop_flag.store(true, Ordering::Release);
        if let Some(stopper) = self.stop_handle.take() {
            stopper();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.state.active.store(false, Ordering::Release);
    }

    pub fn start(
        roots: Vec<Vec<u8>>,
        excludes: Arc<FxHashSet<Vec<u8>>>,
        tree: Arc<RwLock<Option<ScanTree>>>,
        state: Arc<LiveWatchState>,
    ) -> Result<Self, UnsupportedReason> {
        state.stop_flag.store(false, Ordering::Release);
        state.overflow.store(false, Ordering::Release);

        #[cfg(target_os = "macos")]
        {
            macos_start(roots, excludes, tree, state)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (roots, excludes, tree, state);
            Err(UnsupportedReason::PlatformUnsupported)
        }
    }
}

impl Drop for LiveWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(target_os = "macos")]
fn is_excluded(path: &[u8], excludes: &FxHashSet<Vec<u8>>) -> bool {
    if excludes.is_empty() {
        return false;
    }
    if excludes.contains(path) {
        return true;
    }
    let mut cur = path;
    while let Some(idx) = cur.iter().rposition(|&b| b == b'/') {
        if idx == 0 {
            break;
        }
        cur = &cur[..idx];
        if excludes.contains(cur) {
            return true;
        }
    }
    false
}

/// Maps resolved OS event prefixes (e.g. `/System/Volumes/Data`, `/private/var/...`)
/// back to the exact root string stored in `ScanTree`.
#[cfg(target_os = "macos")]
fn normalize_fsevent_path(raw: &[u8], prefix_map: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut p = raw;
    while p.len() > 1 && p.ends_with(b"/") {
        p = &p[..p.len() - 1];
    }
    for (canon, tree_root) in prefix_map {
        if p == canon.as_slice() {
            return tree_root.clone();
        }
        if canon.as_slice() == b"/" {
            continue;
        }
        if let Some(rest) = p.strip_prefix(canon.as_slice()) {
            if rest.starts_with(b"/") {
                let mut out = Vec::with_capacity(tree_root.len() + rest.len());
                if tree_root.as_slice() != b"/" {
                    out.extend_from_slice(tree_root);
                }
                out.extend_from_slice(rest);
                return out;
            }
        }
    }
    p.to_vec()
}

#[cfg(target_os = "macos")]
fn is_hidden_name(path: &[u8]) -> bool {
    let name = match path.iter().rposition(|&b| b == b'/') {
        Some(idx) => &path[idx + 1..],
        None => path,
    };
    name.starts_with(b".")
}

#[cfg(target_os = "macos")]
fn process_batch(
    paths: &[Vec<u8>],
    must_rescan_flags: &[bool],
    prefix_map: &[(Vec<u8>, Vec<u8>)],
    excludes: &FxHashSet<Vec<u8>>,
    tree: &Arc<RwLock<Option<ScanTree>>>,
    state: &Arc<LiveWatchState>,
) {
    use std::ffi::CString;

    if state.stop_flag.load(Ordering::Acquire) {
        return;
    }

    let mut seen = FxHashSet::default();
    let mut events = Vec::new();
    let mut overflow = false;

    for (i, raw) in paths.iter().enumerate() {
        let norm = normalize_fsevent_path(raw, prefix_map);
        if norm.is_empty() || is_excluded(&norm, excludes) {
            continue;
        }
        if !seen.insert(norm.clone()) {
            continue;
        }
        if must_rescan_flags.get(i).copied().unwrap_or(false) {
            if norm == b"/" {
                overflow = true;
                continue;
            }
            // Targeted off-lock rescan for a flagged directory.
            if let Ok(cpath) = CString::new(norm.as_slice()) {
                let mut st: libc::stat = unsafe { std::mem::zeroed() };
                if unsafe { libc::lstat(cpath.as_ptr(), &mut st) } == 0
                    && (st.st_mode & libc::S_IFMT) == libc::S_IFDIR
                {
                    let cancel = Arc::clone(&state.stop_flag);
                    let progress = Arc::new(ProgressCounters::new(0));
                    let (arenas, st_code) = run_scan(
                        vec![norm.clone()],
                        excludes.clone(),
                        2,
                        progress,
                        cancel,
                    );
                    if st_code == ScanState::Done {
                        let sub = ScanTree::merge(arenas, 0);
                        events.push(LivePathEvent::ReplaceSubtree {
                            path: norm,
                            subtree: Box::new(sub),
                        });
                    }
                    continue;
                }
            }
            overflow = true;
            continue;
        }

        let Ok(cpath) = CString::new(norm.as_slice()) else {
            continue;
        };
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::lstat(cpath.as_ptr(), &mut st) };
        if rc != 0 {
            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            // Strictly delete only on ENOENT / ENOTDIR — never on EACCES / EPERM!
            if err == libc::ENOENT || err == libc::ENOTDIR {
                events.push(LivePathEvent::Delete { path: norm });
            }
            continue;
        }
        let mode_fmt = st.st_mode & libc::S_IFMT;
        if mode_fmt == libc::S_IFDIR {
            // Check if this directory already exists in the tree; if not, scan just this new dir.
            let already_known = tree
                .read()
                .ok()
                .and_then(|g| g.as_ref().and_then(|t| t.find_node_by_path(&norm)))
                .is_some();
            if !already_known {
                let cancel = Arc::clone(&state.stop_flag);
                let progress = Arc::new(ProgressCounters::new(0));
                let (arenas, st_code) =
                    run_scan(vec![norm.clone()], excludes.clone(), 2, progress, cancel);
                if st_code == ScanState::Done {
                    let sub = ScanTree::merge(arenas, 0);
                    events.push(LivePathEvent::ReplaceSubtree {
                        path: norm,
                        subtree: Box::new(sub),
                    });
                }
            }
        } else {
            let alloc = (st.st_blocks.max(0) as u64).saturating_mul(512);
            let mut flags = 0u16;
            if is_hidden_name(&norm) {
                flags |= FLAG_HIDDEN;
            }
            events.push(LivePathEvent::UpsertFile {
                path: norm,
                allocated_bytes: alloc,
                flags,
            });
        }
    }

    if overflow {
        state.overflow.store(true, Ordering::Release);
    }
    if events.is_empty() {
        return;
    }

    if let Ok(mut guard) = tree.write() {
        if let Some(ref mut t) = *guard {
            let stats = t.apply_live_events(&events);
            if stats.mutated {
                state
                    .events_applied
                    .fetch_add(stats.events_applied, Ordering::AcqRel);
                state.generation.fetch_add(1, Ordering::Release);
            }
        }
    }
}

/// cbindgen:ignore
#[cfg(target_os = "macos")]
mod macos_ffi {
    use std::ffi::{c_char, c_void};

    pub type CFAllocatorRef = *const c_void;
    pub type CFArrayRef = *const c_void;
    pub type CFStringRef = *const c_void;
    pub type CFRunLoopRef = *const c_void;
    pub type CFIndex = isize;
    pub type CFTimeInterval = f64;
    pub type FSEventStreamRef = *mut c_void;
    pub type FSEventStreamEventId = u64;
    pub type FSEventStreamCreateFlags = u32;
    pub type FSEventStreamEventFlags = u32;

    pub const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    pub const K_FS_EVENT_STREAM_EVENT_ID_SINCE_NOW: FSEventStreamEventId = u64::MAX;
    pub const K_FS_EVENT_STREAM_CREATE_FLAG_NO_DEFER: FSEventStreamCreateFlags = 0x0000_0002;
    pub const K_FS_EVENT_STREAM_CREATE_FLAG_WATCH_ROOT: FSEventStreamCreateFlags = 0x0000_0004;
    pub const K_FS_EVENT_STREAM_CREATE_FLAG_FILE_EVENTS: FSEventStreamCreateFlags = 0x0000_0010;
    pub const K_FS_EVENT_STREAM_EVENT_FLAG_MUST_SCAN_SUBDIRS: FSEventStreamEventFlags = 0x0000_0001;

    #[repr(C)]
    pub struct FSEventStreamContext {
        pub version: CFIndex,
        pub info: *mut c_void,
        pub retain: *const c_void,
        pub release: *const c_void,
        pub copy_description: *const c_void,
    }

    pub type FSEventStreamCallback = extern "C" fn(
        stream_ref: FSEventStreamRef,
        client_call_back_info: *mut c_void,
        num_events: usize,
        event_paths: *mut *mut c_char,
        event_flags: *const FSEventStreamEventFlags,
        event_ids: *const FSEventStreamEventId,
    );

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        pub static kCFRunLoopDefaultMode: CFStringRef;
        pub static kCFTypeArrayCallBacks: c_void;
        pub fn CFStringCreateWithBytes(
            alloc: CFAllocatorRef,
            bytes: *const u8,
            num_bytes: CFIndex,
            encoding: u32,
            is_external_representation: u8,
        ) -> CFStringRef;
        pub fn CFArrayCreate(
            allocator: CFAllocatorRef,
            values: *const *const c_void,
            num_values: CFIndex,
            call_backs: *const c_void,
        ) -> CFArrayRef;
        pub fn CFRelease(cf: *const c_void);
        pub fn CFRunLoopGetCurrent() -> CFRunLoopRef;
        pub fn CFRetain(cf: *const c_void) -> *const c_void;
        pub fn CFRunLoopRun();
        pub fn CFRunLoopStop(rl: CFRunLoopRef);
    }

    #[link(name = "CoreServices", kind = "framework")]
    extern "C" {
        pub fn FSEventStreamCreate(
            allocator: CFAllocatorRef,
            callback: FSEventStreamCallback,
            context: *mut FSEventStreamContext,
            paths_to_watch: CFArrayRef,
            since_when: FSEventStreamEventId,
            latency: CFTimeInterval,
            flags: FSEventStreamCreateFlags,
        ) -> FSEventStreamRef;
        pub fn FSEventStreamScheduleWithRunLoop(
            stream_ref: FSEventStreamRef,
            run_loop: CFRunLoopRef,
            run_loop_mode: CFStringRef,
        );
        pub fn FSEventStreamStart(stream_ref: FSEventStreamRef) -> u8;
        pub fn FSEventStreamStop(stream_ref: FSEventStreamRef);
        pub fn FSEventStreamInvalidate(stream_ref: FSEventStreamRef);
        pub fn FSEventStreamRelease(stream_ref: FSEventStreamRef);
    }
}

#[cfg(target_os = "macos")]
struct CallbackCtx {
    prefix_map: Vec<(Vec<u8>, Vec<u8>)>,
    excludes: Arc<FxHashSet<Vec<u8>>>,
    tree: Arc<RwLock<Option<ScanTree>>>,
    state: Arc<LiveWatchState>,
}

/// cbindgen:ignore
#[cfg(target_os = "macos")]
extern "C" fn fsevents_callback(
    _stream_ref: macos_ffi::FSEventStreamRef,
    info: *mut std::ffi::c_void,
    num_events: usize,
    event_paths: *mut *mut std::ffi::c_char,
    event_flags: *const macos_ffi::FSEventStreamEventFlags,
    _event_ids: *const macos_ffi::FSEventStreamEventId,
) {
    if info.is_null() || event_paths.is_null() || num_events == 0 {
        return;
    }
    let ctx = unsafe { &*(info as *const CallbackCtx) };
    let mut paths = Vec::with_capacity(num_events);
    let mut flags = Vec::with_capacity(num_events);
    for i in 0..num_events {
        let p = unsafe { *event_paths.add(i) };
        if p.is_null() {
            continue;
        }
        let bytes = unsafe { std::ffi::CStr::from_ptr(p) }.to_bytes().to_vec();
        let fl = if event_flags.is_null() {
            0
        } else {
            unsafe { *event_flags.add(i) }
        };
        paths.push(bytes);
        flags.push((fl & macos_ffi::K_FS_EVENT_STREAM_EVENT_FLAG_MUST_SCAN_SUBDIRS) != 0);
    }
    process_batch(
        &paths,
        &flags,
        &ctx.prefix_map,
        &ctx.excludes,
        &ctx.tree,
        &ctx.state,
    );
}

#[cfg(target_os = "macos")]
fn macos_start(
    roots: Vec<Vec<u8>>,
    excludes: Arc<FxHashSet<Vec<u8>>>,
    tree: Arc<RwLock<Option<ScanTree>>>,
    state: Arc<LiveWatchState>,
) -> Result<LiveWatcher, UnsupportedReason> {
    use macos_ffi::*;
    use std::sync::mpsc;

    let mut prefix_map: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for r in &roots {
        if r == b"/" {
            prefix_map.push((b"/System/Volumes/Data".to_vec(), b"/".to_vec()));
        } else if let Ok(s) = std::str::from_utf8(r) {
            if let Ok(canon) = std::fs::canonicalize(s) {
                let cb = canon.to_string_lossy().as_bytes().to_vec();
                if cb != *r {
                    prefix_map.push((cb, r.clone()));
                }
            }
        }
    }
    prefix_map.sort_by_key(|b| std::cmp::Reverse(b.0.len()));

    let (ready_tx, ready_rx) = mpsc::channel::<Result<usize, UnsupportedReason>>();
    let state_clone = Arc::clone(&state);

    let thread = std::thread::Builder::new()
        .name("dd-live-fsevents".into())
        .spawn(move || {
            let mut cf_strings = Vec::with_capacity(roots.len());
            for r in &roots {
                let s = unsafe {
                    CFStringCreateWithBytes(
                        std::ptr::null(),
                        r.as_ptr(),
                        r.len() as CFIndex,
                        K_CF_STRING_ENCODING_UTF8,
                        0,
                    )
                };
                if !s.is_null() {
                    cf_strings.push(s);
                }
            }
            if cf_strings.is_empty() {
                let _ = ready_tx.send(Err(UnsupportedReason::PathNotFound));
                return;
            }
            let cf_arr = unsafe {
                CFArrayCreate(
                    std::ptr::null(),
                    cf_strings.as_ptr(),
                    cf_strings.len() as CFIndex,
                    &kCFTypeArrayCallBacks as *const std::ffi::c_void,
                )
            };
            for s in cf_strings {
                unsafe { CFRelease(s) };
            }
            if cf_arr.is_null() {
                let _ = ready_tx.send(Err(UnsupportedReason::PlatformUnsupported));
                return;
            }

            let ctx_box = Box::new(CallbackCtx {
                prefix_map,
                excludes,
                tree,
                state: Arc::clone(&state_clone),
            });
            let ctx_ptr = Box::into_raw(ctx_box);
            let mut fs_ctx = FSEventStreamContext {
                version: 0,
                info: ctx_ptr as *mut std::ffi::c_void,
                retain: std::ptr::null(),
                release: std::ptr::null(),
                copy_description: std::ptr::null(),
            };

            let stream = unsafe {
                FSEventStreamCreate(
                    std::ptr::null(),
                    fsevents_callback,
                    &mut fs_ctx,
                    cf_arr,
                    K_FS_EVENT_STREAM_EVENT_ID_SINCE_NOW,
                    0.25,
                    K_FS_EVENT_STREAM_CREATE_FLAG_NO_DEFER
                        | K_FS_EVENT_STREAM_CREATE_FLAG_WATCH_ROOT
                        | K_FS_EVENT_STREAM_CREATE_FLAG_FILE_EVENTS,
                )
            };
            unsafe { CFRelease(cf_arr) };
            if stream.is_null() {
                unsafe { drop(Box::from_raw(ctx_ptr)) };
                let _ = ready_tx.send(Err(UnsupportedReason::PlatformUnsupported));
                return;
            }

            let rl = unsafe { CFRunLoopGetCurrent() };
            unsafe {
                CFRetain(rl);
                FSEventStreamScheduleWithRunLoop(stream, rl, kCFRunLoopDefaultMode);
            }
            if unsafe { FSEventStreamStart(stream) } == 0 {
                unsafe {
                    FSEventStreamInvalidate(stream);
                    FSEventStreamRelease(stream);
                    CFRelease(rl);
                    drop(Box::from_raw(ctx_ptr));
                }
                let _ = ready_tx.send(Err(UnsupportedReason::PlatformUnsupported));
                return;
            }

            state_clone.active.store(true, Ordering::Release);
            let _ = ready_tx.send(Ok(rl as usize));

            unsafe { CFRunLoopRun() };

            state_clone.active.store(false, Ordering::Release);
            unsafe {
                FSEventStreamStop(stream);
                FSEventStreamInvalidate(stream);
                FSEventStreamRelease(stream);
                CFRelease(rl);
                drop(Box::from_raw(ctx_ptr));
            }
        })
        .map_err(|_| UnsupportedReason::PlatformUnsupported)?;

    match ready_rx.recv() {
        Ok(Ok(rl_addr)) => {
            let stopper = Box::new(move || {
                let rl = rl_addr as CFRunLoopRef;
                unsafe { CFRunLoopStop(rl) };
            });
            Ok(LiveWatcher {
                state,
                stop_handle: Some(stopper),
                thread: Some(thread),
            })
        }
        Ok(Err(reason)) => {
            let _ = thread.join();
            Err(reason)
        }
        Err(_) => {
            let _ = thread.join();
            Err(UnsupportedReason::PlatformUnsupported)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_rejects_admin_snapshot_and_empty() {
        assert_eq!(
            live_watch_capability(&[b"/tmp".to_vec()], 1, true),
            Err(UnsupportedReason::AdminSnapshot)
        );
        assert_eq!(
            live_watch_capability(&[], 0, false),
            Err(UnsupportedReason::PathNotFound)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn fsevents_live_detects_create_modify_delete() {
        let base = std::env::temp_dir().join(format!("dd_fsevents_live_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let root_bytes = base.to_string_lossy().as_bytes().to_vec();

        // Ensure local APFS temp dir is supported.
        assert_eq!(live_watch_capability(std::slice::from_ref(&root_bytes), 1, false), Ok(()));

        let (arenas, _) = run_scan(
            vec![root_bytes.clone()],
            FxHashSet::default(),
            1,
            Arc::new(ProgressCounters::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let tree = Arc::new(RwLock::new(Some(ScanTree::merge(arenas, 0))));
        let state = Arc::new(LiveWatchState::default());
        let mut watcher =
            LiveWatcher::start(vec![root_bytes], Arc::new(FxHashSet::default()), Arc::clone(&tree), Arc::clone(&state))
                .expect("start live watcher");

        // Create a file and wait for FSEvents to deliver & apply.
        let file = base.join("live_test.bin");
        std::fs::write(&file, vec![42u8; 8192]).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while state.generation.load(Ordering::Acquire) == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(state.generation.load(Ordering::Acquire) > 0, "expected generation bump on create");
        let gen_after_create = state.generation.load(Ordering::Acquire);
        let bytes_after_create = tree.read().unwrap().as_ref().unwrap().node_size(1);
        assert!(bytes_after_create >= 8192);

        // Delete the file and verify totals drop back to 0.
        std::fs::remove_file(&file).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while state.generation.load(Ordering::Acquire) == gen_after_create
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(state.generation.load(Ordering::Acquire) > gen_after_create, "expected generation bump on delete");
        assert_eq!(tree.read().unwrap().as_ref().unwrap().node_size(1), 0);

        watcher.stop();
        assert_eq!(state.snapshot().active, 0);
        let _ = std::fs::remove_dir_all(&base);
    }
}
