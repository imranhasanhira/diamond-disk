//! Reusable async task handle, destructive-mutation serialization guard,
//! and lightweight process-level `CareContextCache` shared across Advisor and Space Map.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const CARE_STATE_RUNNING: u8 = 0;
pub const CARE_STATE_DONE: u8 = 1;
pub const CARE_STATE_CANCELLED: u8 = 2;
pub const CARE_STATE_ERROR: u8 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CareProgress {
    pub state: u8,
    pub done: u64,
    pub total: u64,
    pub phase: [u8; 64],
    pub current: [u8; 256],
}

impl Default for CareProgress {
    fn default() -> Self {
        Self {
            state: CARE_STATE_RUNNING,
            done: 0,
            total: 0,
            phase: [0u8; 64],
            current: [0u8; 256],
        }
    }
}

fn copy_c_str(dst: &mut [u8], src: &str) {
    dst.fill(0);
    let bytes = src.as_bytes();
    let max = dst.len().saturating_sub(1);
    let mut n = bytes.len().min(max);
    // Avoid splitting a multi-byte UTF-8 character.
    while n > 0 && !src.is_char_boundary(n) {
        n -= 1;
    }
    dst[..n].copy_from_slice(&bytes[..n]);
}

pub struct CareProgressTracker {
    inner: Mutex<(CareProgress, Instant)>,
    partial: Mutex<Option<String>>,
    partial_gen: AtomicU64,
    cancel: Arc<AtomicBool>,
}

impl CareProgressTracker {
    pub fn new(cancel: Arc<AtomicBool>) -> Self {
        Self {
            inner: Mutex::new((
                CareProgress::default(),
                Instant::now() - Duration::from_secs(1),
            )),
            partial: Mutex::new(None),
            partial_gen: AtomicU64::new(0),
            cancel,
        }
    }

    /// Publishes an updated partial JSON snapshot and bumps the generation counter.
    pub fn set_partial_json(&self, json: String) {
        if let Ok(mut slot) = self.partial.lock() {
            *slot = Some(json);
            self.partial_gen.fetch_add(1, Ordering::Release);
        }
    }

    /// Returns `Some((new_gen, json))` only when `partial_gen > last_seen_gen`.
    pub fn poll_partial_json(&self, last_seen_gen: u64) -> Option<(u64, String)> {
        let cur = self.partial_gen.load(Ordering::Acquire);
        if cur == 0 || cur <= last_seen_gen {
            return None;
        }
        let guard = self.partial.lock().ok()?;
        guard.clone().map(|s| (cur, s))
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    pub fn update(&self, phase: &str, done: u64, total: u64, current: Option<&str>, force: bool) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        let now = Instant::now();
        if !force && now.duration_since(guard.1) < Duration::from_millis(120) {
            guard.0.done = done;
            guard.0.total = total;
            return;
        }
        guard.1 = now;
        guard.0.done = done;
        guard.0.total = total;
        copy_c_str(&mut guard.0.phase, phase);
        if let Some(cur) = current {
            copy_c_str(&mut guard.0.current, cur);
        }
    }

    pub fn set_state(&self, state: u8, phase: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.0.state = state;
            copy_c_str(&mut guard.0.phase, phase);
        }
    }

    pub fn snapshot(&self) -> CareProgress {
        self.inner.lock().map(|g| g.0).unwrap_or_default()
    }
}

pub struct CareTaskHandle {
    cancel: Arc<AtomicBool>,
    progress: Arc<CareProgressTracker>,
    result_json: Arc<Mutex<Option<String>>>,
    worker: Option<JoinHandle<()>>,
}

impl CareTaskHandle {
    pub fn spawn<F>(job: F) -> Self
    where
        F: FnOnce(&CareProgressTracker) -> Result<String, String> + Send + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(CareProgressTracker::new(Arc::clone(&cancel)));
        let result_json = Arc::new(Mutex::new(None));

        let p_clone = Arc::clone(&progress);
        let r_clone = Arc::clone(&result_json);
        let worker = thread::spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&p_clone)));
            match outcome {
                Ok(Ok(json)) => {
                    if let Ok(mut slot) = r_clone.lock() {
                        *slot = Some(json);
                    }
                    if p_clone.is_cancelled() {
                        p_clone.set_state(CARE_STATE_CANCELLED, "Cancelled");
                    } else {
                        p_clone.set_state(CARE_STATE_DONE, "Done");
                    }
                }
                Ok(Err(msg)) => {
                    let err_json = format!(r#"{{"error":{}}}"#, quote_json(&msg));
                    if let Ok(mut slot) = r_clone.lock() {
                        *slot = Some(err_json);
                    }
                    p_clone.set_state(
                        if p_clone.is_cancelled() {
                            CARE_STATE_CANCELLED
                        } else {
                            CARE_STATE_ERROR
                        },
                        "Error",
                    );
                }
                Err(_) => {
                    if let Ok(mut slot) = r_clone.lock() {
                        *slot = Some(r#"{"error":"Internal task panic"}"#.to_string());
                    }
                    p_clone.set_state(CARE_STATE_ERROR, "Error");
                }
            }
        });

        Self {
            cancel,
            progress,
            result_json,
            worker: Some(worker),
        }
    }

    pub fn poll(&self) -> CareProgress {
        self.progress.snapshot()
    }

    pub fn poll_partial_json(&self, last_seen_gen: u64) -> Option<(u64, String)> {
        self.progress.poll_partial_json(last_seen_gen)
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn take_result_json(&self) -> Option<String> {
        self.result_json.lock().ok().and_then(|mut s| s.take())
    }
}

impl Drop for CareTaskHandle {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

fn quote_json(s: &str) -> String {
    let mut w = crate::json::JsonWriter::new();
    w.str(s);
    w.finish()
}

/// Global mutation guard serializing destructive operations (`junk_clean`, `uninstall_app`, `set_startup_item`).
pub struct MutationGuard;

static MUTATION_BUSY: AtomicBool = AtomicBool::new(false);

impl MutationGuard {
    pub fn try_acquire() -> Option<Self> {
        if MUTATION_BUSY
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Some(Self)
        } else {
            None
        }
    }
}

impl Drop for MutationGuard {
    fn drop(&mut self) {
        MUTATION_BUSY.store(false, Ordering::Release);
    }
}

/// Lightweight cached metadata slice for Offline Smart Advisor and Bubble reclaimable badges.
#[derive(Clone, Debug, Default)]
pub struct CachedJunkRoot {
    pub path: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct CachedJunkCategory {
    pub id: String,
    pub name: String,
    pub safe: bool,
    pub size: u64,
    pub locations: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CachedLargeFile {
    pub path: String,
    pub size: u64,
    pub modified_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct CachedSpaceEntry {
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Debug, Default)]
pub struct CareSnapshot {
    pub junk_categories: Vec<CachedJunkCategory>,
    pub junk_roots: Vec<CachedJunkRoot>,
    pub large_files: Vec<CachedLargeFile>,
    pub space_entries: Vec<CachedSpaceEntry>,
    pub duplicate_groups: usize,
    pub duplicate_wasted_bytes: u64,
    pub app_count: usize,
    pub protection_score: Option<u8>,
}

static CARE_CACHE: OnceLock<RwLock<CareSnapshot>> = OnceLock::new();

pub fn care_cache() -> &'static RwLock<CareSnapshot> {
    CARE_CACHE.get_or_init(|| RwLock::new(CareSnapshot::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn care_task_runs_and_returns_result_once() {
        let task = CareTaskHandle::spawn(|p| {
            p.update("Working", 5, 10, Some("~/tmp"), true);
            Ok(r#"{"ok":true}"#.to_string())
        });
        loop {
            let st = task.poll();
            if st.state != CARE_STATE_RUNNING {
                assert_eq!(st.state, CARE_STATE_DONE);
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(task.take_result_json().as_deref(), Some(r#"{"ok":true}"#));
        assert!(task.take_result_json().is_none());
    }

    #[test]
    fn partial_json_is_generation_gated() {
        let tracker = CareProgressTracker::new(Arc::new(AtomicBool::new(false)));
        assert!(tracker.poll_partial_json(0).is_none());
        tracker.set_partial_json("[1]".to_string());
        let (g1, s1) = tracker.poll_partial_json(0).unwrap();
        assert_eq!(g1, 1);
        assert_eq!(s1, "[1]");
        assert!(tracker.poll_partial_json(g1).is_none());
        tracker.set_partial_json("[1,2]".to_string());
        let (g2, s2) = tracker.poll_partial_json(g1).unwrap();
        assert_eq!(g2, 2);
        assert_eq!(s2, "[1,2]");
    }

    #[test]
    fn mutation_guard_serializes() {
        let g1 = MutationGuard::try_acquire();
        assert!(g1.is_some());
        assert!(MutationGuard::try_acquire().is_none());
        drop(g1);
        assert!(MutationGuard::try_acquire().is_some());
    }
}
