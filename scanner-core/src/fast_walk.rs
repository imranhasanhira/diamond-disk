//! Zero-arena parallel work-stealing kernel directory walker.
//!
//! Built directly on `platform::scan_directory` (`getattrlistbulk` on macOS,
//! `getdents64` on Linux, `FindFirstFileExW` on Windows) and `crossbeam-deque`
//! without allocating a `ThreadArena` (~150 MB saved for large volumes).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crossbeam_deque::{Injector, Steal, Stealer, Worker};
use rustc_hash::FxHashSet;

use crate::node::{FLAG_DIR, FLAG_SYMLINK, FLAG_VIRTUAL};
use crate::platform::{
    join_child_path, path_dev, scan_directory, DirEntry, DirErrorKind, MountPolicy, ScanScratch,
};

/// Options controlling a zero-arena parallel walk.
#[derive(Clone, Debug)]
pub struct FastWalkOpts {
    /// Maximum number of worker threads (clamped to `1..=8`).
    pub max_threads: usize,
    /// Optional cap on total directory entries visited across all workers.
    pub max_entries: Option<usize>,
    /// Enforce same-device / mount-policy checks so walks never cross mounts.
    pub same_device_only: bool,
    /// Skip `FLAG_VIRTUAL` (cloud-only / recall-on-access) entries.
    pub skip_virtual: bool,
    /// Optional external entry counter incremented by each worker.
    pub seen_counter: Option<Arc<AtomicUsize>>,
}

impl Default for FastWalkOpts {
    fn default() -> Self {
        Self {
            max_threads: default_threads(),
            max_entries: None,
            same_device_only: false,
            skip_virtual: true,
            seen_counter: None,
        }
    }
}

/// Aggregate stats produced by [`fast_dir_stats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirStats {
    pub alloc_bytes: u64,
    pub file_count: u64,
    pub permission_denied: bool,
}

#[derive(Clone)]
struct WorkItem {
    path: Vec<u8>,
    depth: u32,
    expected_dev: u64,
}

pub fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8)
}

#[cfg(unix)]
fn path_to_bytes(p: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn path_to_bytes(p: &Path) -> Vec<u8> {
    p.to_string_lossy().as_bytes().to_vec()
}

/// Walks `roots` in parallel using `platform::scan_directory` with zero `ThreadArena` allocation.
///
/// - `should_descend(child_path, entry_name, next_depth) -> bool` filters subdirectories.
/// - `on_file(parent_path, entry, depth)` is called for every non-symlink file entry.
///
/// Returns `(entries_seen, permission_denied)`.
pub fn fast_walk_roots<D, F>(
    roots: &[PathBuf],
    opts: FastWalkOpts,
    cancel: &AtomicBool,
    should_descend: D,
    on_file: F,
) -> (usize, bool)
where
    D: Fn(&[u8], &[u8], u32) -> bool + Sync,
    F: Fn(&[u8], &DirEntry<'_>, u32) + Sync,
{
    if roots.is_empty() || cancel.load(Ordering::Acquire) {
        return (0, false);
    }

    let root_bytes: Vec<Vec<u8>> = roots.iter().map(|p| path_to_bytes(p)).collect();
    let policy = opts.same_device_only.then(|| MountPolicy::build(&root_bytes));

    let injector = Arc::new(Injector::<WorkItem>::new());
    let pending = Arc::new(AtomicUsize::new(0));
    let perm_denied = Arc::new(AtomicBool::new(false));
    let local_seen = Arc::new(AtomicUsize::new(0));
    let seen = opts.seen_counter.as_ref().unwrap_or(&local_seen);

    for r in &root_bytes {
        let dev = if opts.same_device_only {
            path_dev(r).unwrap_or(0)
        } else {
            0
        };
        pending.fetch_add(1, Ordering::Relaxed);
        injector.push(WorkItem {
            path: r.clone(),
            depth: 0,
            expected_dev: dev,
        });
    }

    let thread_count = opts.max_threads.clamp(1, 8);
    let workers: Vec<Worker<WorkItem>> = (0..thread_count).map(|_| Worker::new_lifo()).collect();
    let stealers: Vec<Stealer<WorkItem>> = workers.iter().map(Worker::stealer).collect();

    let cap = opts.max_entries.unwrap_or(usize::MAX);
    let skip_virtual = opts.skip_virtual;

    std::thread::scope(|scope| {
        for worker in workers {
            let injector = Arc::clone(&injector);
            let stealers = stealers.clone();
            let pending = Arc::clone(&pending);
            let perm_denied = Arc::clone(&perm_denied);
            let policy = policy.as_ref();
            let should_descend = &should_descend;
            let on_file = &on_file;

            scope.spawn(move || {
                let mut scratch = ScanScratch::new();
                let mut batch_seen = 0usize;

                let pop_task = || -> Option<WorkItem> {
                    if let Some(t) = worker.pop() {
                        return Some(t);
                    }
                    loop {
                        match injector.steal_batch_and_pop(&worker) {
                            Steal::Success(t) => return Some(t),
                            Steal::Empty => break,
                            Steal::Retry => continue,
                        }
                    }
                    for s in &stealers {
                        loop {
                            match s.steal_batch_and_pop(&worker) {
                                Steal::Success(t) => return Some(t),
                                Steal::Empty => break,
                                Steal::Retry => continue,
                            }
                        }
                    }
                    None
                };

                loop {
                    if cancel.load(Ordering::Acquire) || seen.load(Ordering::Relaxed) >= cap {
                        break;
                    }
                    let Some(item) = pop_task() else {
                        if pending.load(Ordering::Acquire) == 0 {
                            break;
                        }
                        std::thread::yield_now();
                        continue;
                    };

                    let cur_path = &item.path;
                    let cur_depth = item.depth;
                    let expected_dev = item.expected_dev;
                    let mut child_dirs: Vec<WorkItem> = Vec::new();

                    let res = scan_directory(cur_path, &mut scratch, |entry| {
                        batch_seen += 1;
                        if batch_seen >= 256 {
                            seen.fetch_add(batch_seen, Ordering::Relaxed);
                            batch_seen = 0;
                        }
                        if cancel.load(Ordering::Relaxed) {
                            return;
                        }
                        if (entry.flags & FLAG_SYMLINK) != 0 {
                            return;
                        }
                        if skip_virtual && (entry.flags & FLAG_VIRTUAL) != 0 {
                            return;
                        }
                        if (entry.flags & FLAG_DIR) != 0 {
                            let child_path = join_child_path(cur_path, entry.name);
                            let next_depth = cur_depth.saturating_add(1);
                            if let Some(pol) = policy {
                                if pol.is_explicitly_skipped(&child_path) {
                                    return;
                                }
                                if pol.needs_dev_check(&child_path) {
                                    let d_dev = path_dev(&child_path).unwrap_or(0);
                                    if !pol.should_descend(&child_path, expected_dev, d_dev) {
                                        return;
                                    }
                                }
                            }
                            if should_descend(&child_path, entry.name, next_depth) {
                                child_dirs.push(WorkItem {
                                    path: child_path,
                                    depth: next_depth,
                                    expected_dev,
                                });
                            }
                        } else {
                            on_file(cur_path, &entry, cur_depth);
                        }
                    });

                    if let Err(DirErrorKind::PermDenied) = res {
                        perm_denied.store(true, Ordering::Release);
                    }

                    if !child_dirs.is_empty() && !cancel.load(Ordering::Acquire) {
                        pending.fetch_add(child_dirs.len(), Ordering::Relaxed);
                        for d in child_dirs {
                            worker.push(d);
                        }
                    }
                    pending.fetch_sub(1, Ordering::Release);
                }

                if batch_seen > 0 {
                    seen.fetch_add(batch_seen, Ordering::Relaxed);
                }
            });
        }
    });

    (
        seen.load(Ordering::Relaxed),
        perm_denied.load(Ordering::Acquire),
    )
}

/// Fast zero-arena allocated-byte and file-count calculator with hardlink deduplication.
pub fn fast_dir_stats(root: &Path, cancel: &AtomicBool, max_entries: usize) -> DirStats {
    fast_dir_stats_filtered(root, cancel, max_entries, |_, _, _| true)
}

/// Like [`fast_dir_stats`], but accepts a directory filter closure.
pub fn fast_dir_stats_filtered<D>(
    root: &Path,
    cancel: &AtomicBool,
    max_entries: usize,
    should_descend: D,
) -> DirStats
where
    D: Fn(&[u8], &[u8], u32) -> bool + Sync,
{
    let total_bytes = AtomicU64::new(0);
    let total_files = AtomicU64::new(0);
    let seen_hardlinks: Mutex<FxHashSet<u64>> = Mutex::new(FxHashSet::default());

    let opts = FastWalkOpts {
        max_threads: default_threads(),
        max_entries: Some(max_entries),
        same_device_only: false,
        skip_virtual: true,
        seen_counter: None,
    };

    let (_, denied) = fast_walk_roots(
        &[root.to_path_buf()],
        opts,
        cancel,
        should_descend,
        |_parent, entry, _depth| {
            // Zero contention for normal files (`link_count <= 1`).
            if entry.link_count > 1 && entry.file_id != 0 {
                if let Ok(mut set) = seen_hardlinks.lock() {
                    if !set.insert(entry.file_id) {
                        return;
                    }
                }
            }
            total_bytes.fetch_add(entry.alloc_bytes, Ordering::Relaxed);
            total_files.fetch_add(1, Ordering::Relaxed);
        },
    );

    DirStats {
        alloc_bytes: total_bytes.load(Ordering::Relaxed),
        file_count: total_files.load(Ordering::Relaxed),
        permission_denied: denied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_dir_stats_sums_nested_and_skips_symlinks() {
        let base = std::env::temp_dir().join(format!("dd_fast_walk_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        let sub = root.join("sub");
        let ext = base.join("outside");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&ext).unwrap();

        std::fs::write(root.join("a.bin"), vec![1u8; 4096]).unwrap();
        std::fs::write(sub.join("b.bin"), vec![2u8; 8192]).unwrap();
        std::fs::write(ext.join("external.bin"), vec![3u8; 65536]).unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(ext.join("external.bin"), root.join("sym.bin")).unwrap();
            std::os::unix::fs::symlink(&ext, root.join("symdir")).unwrap();
            let _ = std::fs::hard_link(root.join("a.bin"), sub.join("a_hard.bin"));
        }

        let cancel = AtomicBool::new(false);
        let stats = fast_dir_stats(&root, &cancel, 100_000);
        assert!(!stats.permission_denied);
        // Should count a.bin (4096) + b.bin (8192), NOT external.bin or duplicate hardlink.
        assert_eq!(stats.file_count, 2);
        assert!(stats.alloc_bytes >= 12288);
        assert!(stats.alloc_bytes < 65536);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn fast_dir_stats_respects_cancel() {
        let cancel = AtomicBool::new(true);
        let stats = fast_dir_stats(Path::new("."), &cancel, 100);
        assert_eq!(stats.file_count, 0);
        assert_eq!(stats.alloc_bytes, 0);
    }
}
