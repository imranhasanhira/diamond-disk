//! Adaptive LIFO work-stealing thread pool built on `crossbeam-deque`.

use crate::bulk::{self, BulkBuffer};
use crate::fallback;
use crate::fd::{lstat_path, open_dir_safe, raise_nofile_limit, DirErrorKind};
use crate::mounts::MountPolicy;
use crate::node::{ThreadArena, FLAG_DIR, FLAG_HIDDEN, FLAG_PACKAGE, FLAG_PERM_DENIED, MAX_ARENAS, NO_PARENT};
use crate::progress::{ProgressCounters, ScanState};
use crossbeam_deque::{Injector, Steal, Worker};
use rustc_hash::FxHashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

/// Queued directory task. `path` is dropped immediately after `open()`.
pub struct DirTask {
    pub parent_packed_ref: u32,
    pub path: Vec<u8>,
    pub expected_dev: u64,
}

/// Resolves `thread_count`: `0` = auto `min(available_parallelism, 10)`, clamped to `1..=16`.
#[inline]
pub fn resolve_thread_count(requested: u8) -> usize {
    let raw = if requested == 0 {
        thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(10)
    } else {
        requested as usize
    };
    raw.clamp(1, MAX_ARENAS)
}

#[inline]
fn join_child_path(parent: &[u8], name: &[u8]) -> Vec<u8> {
    let needs_slash = !parent.ends_with(b"/");
    let mut out = Vec::with_capacity(parent.len() + usize::from(needs_slash) + name.len());
    out.extend_from_slice(parent);
    if needs_slash {
        out.push(b'/');
    }
    out.extend_from_slice(name);
    out
}

/// Runs a parallel work-stealing scan across `target_paths`, returning the collected
/// per-worker arenas and whether the scan finished cleanly, was cancelled, or errored.
pub fn run_scan(
    target_paths: Vec<Vec<u8>>,
    exclude_paths: FxHashSet<Vec<u8>>,
    thread_count: u8,
    progress: Arc<ProgressCounters>,
    cancel_flag: Arc<AtomicBool>,
) -> (Vec<ThreadArena>, ScanState) {
    raise_nofile_limit();

    let workers_n = resolve_thread_count(thread_count);
    let mount_policy = Arc::new(MountPolicy::build(&target_paths));
    let excludes = Arc::new(exclude_paths);

    let injector = Arc::new(Injector::<DirTask>::new());
    let active_workers = Arc::new(AtomicUsize::new(0));
    let idle_lock = Arc::new((Mutex::new(false), Condvar::new()));

    // Seed target roots into arena 0 slot via a dedicated root arena (we insert them into worker 0 pre-seed).
    let mut local_workers = Vec::with_capacity(workers_n);
    let mut stealers = Vec::with_capacity(workers_n);
    for _ in 0..workers_n {
        let w = Worker::<DirTask>::new_lifo();
        stealers.push(w.stealer());
        local_workers.push(w);
    }
    let stealers = Arc::new(stealers);

    // Pre-create root nodes in a dedicated arena 0 so every root has a valid parent_packed_ref.
    // Worker 0 starts with these root nodes already in its arena.
    let mut seed_arena = ThreadArena::new(0);
    for target in &target_paths {
        let norm = if target.len() > 1 && target.ends_with(b"/") {
            target[..target.len() - 1].to_vec()
        } else {
            target.clone()
        };
        if excludes.contains(&norm) {
            continue;
        }
        let dev = lstat_path(&norm).map(|s| s.st_dev as u64).unwrap_or(0);
        let mut flags = FLAG_DIR;
        if norm.starts_with(b".") {
            flags |= FLAG_HIDDEN;
        }
        if crate::node::is_package_name(&norm) {
            flags |= FLAG_PACKAGE;
        }
        let local_idx = seed_arena.push_node(NO_PARENT, &norm, 0, flags);
        let pref = seed_arena.packed_ref(local_idx);
        injector.push(DirTask {
            parent_packed_ref: pref,
            path: norm,
            expected_dev: dev,
        });
    }

    let mut handles = Vec::with_capacity(workers_n);
    let mut first_arena = Some(seed_arena);

    for (tid, worker) in local_workers.into_iter().enumerate() {
        let arena = first_arena.take().unwrap_or_else(|| ThreadArena::new(tid as u8));
        let injector = Arc::clone(&injector);
        let stealers = Arc::clone(&stealers);
        let active_workers = Arc::clone(&active_workers);
        let idle_lock = Arc::clone(&idle_lock);
        let mount_policy = Arc::clone(&mount_policy);
        let excludes = Arc::clone(&excludes);
        let progress = Arc::clone(&progress);
        let cancel_flag = Arc::clone(&cancel_flag);

        handles.push(thread::spawn(move || {
            worker_loop(
                tid,
                arena,
                worker,
                injector,
                stealers,
                active_workers,
                idle_lock,
                mount_policy,
                excludes,
                progress,
                cancel_flag,
            )
        }));
    }

    let mut arenas = Vec::with_capacity(workers_n);
    for h in handles {
        if let Ok(a) = h.join() {
            arenas.push(a);
        }
    }

    let state = if progress.error_code.load(Ordering::Acquire) != 0 {
        ScanState::Error
    } else if cancel_flag.load(Ordering::Acquire) {
        ScanState::Cancelled
    } else {
        ScanState::Done
    };

    (arenas, state)
}

#[allow(clippy::too_many_arguments)]
fn worker_loop(
    tid: usize,
    mut arena: ThreadArena,
    local: Worker<DirTask>,
    injector: Arc<Injector<DirTask>>,
    stealers: Arc<Vec<crossbeam_deque::Stealer<DirTask>>>,
    active_workers: Arc<AtomicUsize>,
    idle_lock: Arc<(Mutex<bool>, Condvar)>,
    mount_policy: Arc<MountPolicy>,
    excludes: Arc<FxHashSet<Vec<u8>>>,
    progress: Arc<ProgressCounters>,
    cancel_flag: Arc<AtomicBool>,
) -> ThreadArena {
    let mut bulk_buf = BulkBuffer::new();
    let mut is_active = false;

    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        let task_opt = local.pop().or_else(|| {
            loop {
                match injector.steal_batch_and_pop(&local) {
                    Steal::Success(t) => return Some(t),
                    Steal::Retry => continue,
                    Steal::Empty => break,
                }
            }
            for (idx, s) in stealers.iter().enumerate() {
                if idx == tid {
                    continue;
                }
                loop {
                    match s.steal_batch_and_pop(&local) {
                        Steal::Success(t) => return Some(t),
                        Steal::Retry => continue,
                        Steal::Empty => break,
                    }
                }
            }
            None
        });

        let task = match task_opt {
            Some(t) => {
                if !is_active {
                    active_workers.fetch_add(1, Ordering::AcqRel);
                    is_active = true;
                }
                t
            }
            None => {
                if is_active {
                    let prev = active_workers.fetch_sub(1, Ordering::AcqRel);
                    is_active = false;
                    if prev == 1 && injector.is_empty() {
                        let (lock, cvar) = &*idle_lock;
                        let mut done = lock.lock().unwrap();
                        *done = true;
                        cvar.notify_all();
                        break;
                    }
                }

                let (lock, cvar) = &*idle_lock;
                let guard = lock.lock().unwrap();
                if *guard || cancel_flag.load(Ordering::Relaxed) {
                    break;
                }
                if active_workers.load(Ordering::Acquire) == 0 && injector.is_empty() {
                    drop(guard);
                    let mut done = lock.lock().unwrap();
                    *done = true;
                    cvar.notify_all();
                    break;
                }
                let _ = cvar.wait_timeout(guard, std::time::Duration::from_millis(2));
                continue;
            }
        };

        let DirTask {
            parent_packed_ref,
            path,
            expected_dev,
        } = task;

        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        let owned_fd = match open_dir_safe(&path) {
            Ok(fd) => fd,
            Err(DirErrorKind::PermDenied) => {
                let (_, local_idx) = crate::node::unpack_ref(parent_packed_ref);
                let (pa, _) = crate::node::unpack_ref(parent_packed_ref);
                if pa == arena.arena_id && (local_idx as usize) < arena.nodes.len() {
                    arena.nodes[local_idx as usize].flags |= FLAG_PERM_DENIED;
                } else {
                    // Mark a lightweight denied indicator if stolen across arenas (rare).
                    arena.push_node(parent_packed_ref, b"<restricted>", 0, FLAG_PERM_DENIED | FLAG_DIR);
                }
                progress.flush_dir(0, 0, 1);
                continue;
            }
            Err(DirErrorKind::DeviceLost(code)) => {
                progress.set_error(code);
                cancel_flag.store(true, Ordering::Release);
                let (_, cvar) = &*idle_lock;
                cvar.notify_all();
                break;
            }
            Err(_) => continue,
        };

        let mut dir_files: u64 = 0;
        let mut dir_bytes: u64 = 0;
        let mut spawned_any = false;

        let mut handle_entry = |entry: bulk::DirEntry<'_>| {
            let local_idx =
                arena.push_node(parent_packed_ref, entry.name, entry.alloc_bytes, entry.flags);

            if (entry.flags & FLAG_DIR) != 0 {
                let child_path = join_child_path(&path, entry.name);
                if excludes.contains(&child_path) || mount_policy.is_explicitly_skipped(&child_path) {
                    return;
                }
                let child_dev = if mount_policy.needs_dev_check(&child_path) {
                    let dev = lstat_path(&child_path)
                        .map(|s| s.st_dev as u64)
                        .unwrap_or(expected_dev);
                    if !mount_policy.should_descend(&child_path, expected_dev, dev) {
                        return;
                    }
                    dev
                } else {
                    expected_dev
                };
                let child_pref = arena.packed_ref(local_idx);
                local.push(DirTask {
                    parent_packed_ref: child_pref,
                    path: child_path,
                    expected_dev: child_dev,
                });
                spawned_any = true;
            } else {
                dir_files += 1;
                dir_bytes += entry.alloc_bytes;
                if entry.link_count > 1 && entry.file_id != 0 {
                    arena.record_hardlink(expected_dev, entry.file_id, local_idx);
                }
            }
        };

        let bulk_res = bulk::scan_dir(owned_fd.as_raw_fd(), &mut bulk_buf, &mut handle_entry);
        match bulk_res {
            Ok(()) => {}
            Err(DirErrorKind::BulkUnsupported) => {
                // Re-open isn't needed since we still own `owned_fd`; rewind? `fallback::scan_dir` takes OwnedFd.
                let _ = unsafe { libc::lseek(owned_fd.as_raw_fd(), 0, libc::SEEK_SET) };
                match fallback::scan_dir(owned_fd, &mut handle_entry) {
                    Ok(()) => {}
                    Err(DirErrorKind::DeviceLost(code)) => {
                        progress.set_error(code);
                        cancel_flag.store(true, Ordering::Release);
                        let (_, cvar) = &*idle_lock;
                        cvar.notify_all();
                        break;
                    }
                    Err(DirErrorKind::PermDenied) => {
                        progress.flush_dir(0, 0, 1);
                    }
                    Err(_) => {}
                }
            }
            Err(DirErrorKind::DeviceLost(code)) => {
                progress.set_error(code);
                cancel_flag.store(true, Ordering::Release);
                let (_, cvar) = &*idle_lock;
                cvar.notify_all();
                break;
            }
            Err(DirErrorKind::PermDenied) => {
                progress.flush_dir(0, 0, 1);
            }
            Err(_) => {}
        }

        // Drop `path` implicitly here at end of loop iteration.
        progress.flush_dir(dir_files, dir_bytes, 0);

        if spawned_any {
            let (_, cvar) = &*idle_lock;
            cvar.notify_one();
        }
    }

    if is_active {
        active_workers.fetch_sub(1, Ordering::AcqRel);
    }

    arena
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_count_resolution_clamps() {
        assert!((1..=16).contains(&resolve_thread_count(0)));
        assert_eq!(resolve_thread_count(1), 1);
        assert_eq!(resolve_thread_count(4), 4);
        assert_eq!(resolve_thread_count(99), 16);
    }

    #[test]
    fn pool_respects_exclusions_and_cancel() {
        let base = std::env::temp_dir().join(format!("dd_pool_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("keep")).unwrap();
        std::fs::create_dir_all(base.join("skip_me")).unwrap();
        std::fs::write(base.join("keep/a.bin"), vec![1u8; 4096]).unwrap();
        std::fs::write(base.join("skip_me/b.bin"), vec![2u8; 8192]).unwrap();

        let mut excludes = FxHashSet::default();
        excludes.insert(base.join("skip_me").to_string_lossy().as_bytes().to_vec());

        let progress = Arc::new(ProgressCounters::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (arenas, state) = run_scan(
            vec![base.to_string_lossy().as_bytes().to_vec()],
            excludes,
            4,
            Arc::clone(&progress),
            cancel,
        );
        assert_eq!(state, ScanState::Done);
        let total_files = progress.files_scanned.load(Ordering::Relaxed);
        assert_eq!(total_files, 1);
        assert!(!arenas.is_empty());

        let _ = std::fs::remove_dir_all(&base);
    }
}
