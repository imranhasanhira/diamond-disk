//! Non-blocking Rust bridge between `linux-app` and `scanner-core` Care Suite APIs.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use scanner_core::care_task::CareProgressTracker;
use scanner_core::cleaner::{
    clean_junk, scan_junk, scan_leftovers, trash_leftovers, CleanResult, JunkCategory,
    LeftoversReport, TrashLeftoversResult,
};
use scanner_core::duplicates::{find_duplicates, DuplicateGroup};
use scanner_core::large_files::{find_large_files, LargeFileEntry};
use scanner_core::space_summary::{build_space_summary, SpaceSummary};
use scanner_core::system::advisor::{local_advice, LocalAdvice};
use scanner_core::system::apps::{list_installed_apps, AppsInventory};
use scanner_core::system::feedback::{is_allowed_external_url, save_feedback, FeedbackSaveResult};
use scanner_core::system::protection::{get_protection_status, ProtectionStatus};
use scanner_core::system::startup::{list_startup_items, set_startup_item, StartupItem};
use scanner_core::tree::ScanTree;

/// Non-blocking background worker for Care Suite tasks so `egui` never blocks on disk I/O.
pub struct CareWorker<T> {
    cancel: Arc<AtomicBool>,
    progress: Arc<CareProgressTracker>,
    result: Arc<Mutex<Option<T>>>,
    running: Arc<AtomicBool>,
    last_partial_gen: AtomicU64,
}

impl<T: Send + 'static> CareWorker<T> {
    pub fn spawn<F>(ctx: egui::Context, job: F) -> Self
    where
        F: FnOnce(&CareProgressTracker) -> T + Send + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(CareProgressTracker::new(Arc::clone(&cancel)));
        let result = Arc::new(Mutex::new(None));
        let running = Arc::new(AtomicBool::new(true));

        let p = Arc::clone(&progress);
        let r = Arc::clone(&result);
        let run = Arc::clone(&running);
        std::thread::spawn(move || {
            let val = job(&p);
            if let Ok(mut slot) = r.lock() {
                *slot = Some(val);
            }
            run.store(false, Ordering::Release);
            ctx.request_repaint();
        });

        Self {
            cancel,
            progress,
            result,
            running,
            last_partial_gen: AtomicU64::new(0),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn phase(&self) -> String {
        let snap = self.progress.snapshot();
        let n = snap.phase.iter().position(|&b| b == 0).unwrap_or(snap.phase.len());
        String::from_utf8_lossy(&snap.phase[..n]).into_owned()
    }

    pub fn done(&self) -> u64 {
        self.progress.snapshot().done
    }

    pub fn current(&self) -> String {
        let snap = self.progress.snapshot();
        let n = snap.current.iter().position(|&b| b == 0).unwrap_or(snap.current.len());
        String::from_utf8_lossy(&snap.current[..n]).into_owned()
    }

    pub fn take_result(&self) -> Option<T> {
        self.result.lock().ok().and_then(|mut s| s.take())
    }

    /// Returns a newly published partial JSON snapshot only when its generation advanced.
    pub fn poll_partial_json(&self) -> Option<String> {
        let last = self.last_partial_gen.load(Ordering::Acquire);
        let (next_gen, json) = self.progress.poll_partial_json(last)?;
        self.last_partial_gen.store(next_gen, Ordering::Release);
        Some(json)
    }
}

pub fn run_junk_scan(tracker: &CareProgressTracker) -> Vec<JunkCategory> {
    scan_junk(tracker)
}

pub fn run_junk_clean(ids: &[String], tracker: &CareProgressTracker) -> Result<CleanResult, String> {
    extern "C" fn xdg_trash_cb(c_path: *const std::os::raw::c_char) -> i32 {
        if c_path.is_null() {
            return 4;
        }
        let s = unsafe { std::ffi::CStr::from_ptr(c_path) }.to_string_lossy();
        match scanner_core::platform::trash::move_to_trash(std::path::Path::new(s.as_ref()), None) {
            scanner_core::platform::trash::TrashOutcome::Ok => 0,
            scanner_core::platform::trash::TrashOutcome::Locked => 1,
            scanner_core::platform::trash::TrashOutcome::Denied
            | scanner_core::platform::trash::TrashOutcome::Blocked => 2,
            scanner_core::platform::trash::TrashOutcome::Gone => 3,
            scanner_core::platform::trash::TrashOutcome::Failed => 4,
        }
    }
    clean_junk(ids, Some(xdg_trash_cb), tracker)
}

pub fn run_space_summary(
    tree: Option<Arc<RwLock<Option<ScanTree>>>>,
    root: Option<&std::path::Path>,
    tracker: &CareProgressTracker,
) -> SpaceSummary {
    build_space_summary(tree, root, tracker)
}

pub fn run_large_files(
    tree: Option<Arc<RwLock<Option<ScanTree>>>>,
    min_bytes: u64,
    tracker: &CareProgressTracker,
) -> Vec<LargeFileEntry> {
    find_large_files(tree, min_bytes, 300, tracker)
}

pub fn run_duplicates(tracker: &CareProgressTracker) -> Vec<DuplicateGroup> {
    find_duplicates(1024 * 1024, 200, tracker)
}

pub fn load_startup() -> Vec<StartupItem> {
    list_startup_items()
}

pub fn toggle_startup(id: &str, enabled: bool) -> Result<Vec<StartupItem>, String> {
    set_startup_item(id, enabled)
}

pub fn load_apps(tracker: &CareProgressTracker) -> AppsInventory {
    list_installed_apps(tracker)
}

pub fn run_leftovers_scan(tracker: &CareProgressTracker) -> LeftoversReport {
    scan_leftovers(tracker)
}

pub fn run_trash_leftovers(
    paths: &[String],
    tracker: &CareProgressTracker,
) -> Result<TrashLeftoversResult, String> {
    extern "C" fn xdg_trash_cb(c_path: *const std::os::raw::c_char) -> i32 {
        if c_path.is_null() {
            return 4;
        }
        let s = unsafe { std::ffi::CStr::from_ptr(c_path) }.to_string_lossy();
        match scanner_core::platform::trash::move_to_trash(std::path::Path::new(s.as_ref()), None) {
            scanner_core::platform::trash::TrashOutcome::Ok => 0,
            scanner_core::platform::trash::TrashOutcome::Locked => 1,
            scanner_core::platform::trash::TrashOutcome::Denied
            | scanner_core::platform::trash::TrashOutcome::Blocked => 2,
            scanner_core::platform::trash::TrashOutcome::Gone => 3,
            scanner_core::platform::trash::TrashOutcome::Failed => 4,
        }
    }
    trash_leftovers(paths, Some(xdg_trash_cb), tracker)
}

pub fn load_protection() -> ProtectionStatus {
    get_protection_status()
}

pub fn ask_advisor(question: &str) -> LocalAdvice {
    local_advice(question)
}

pub fn persist_feedback(
    kind: &str,
    rating: Option<u8>,
    message: &str,
    email: Option<&str>,
    include_sys: bool,
) -> Result<FeedbackSaveResult, String> {
    save_feedback(kind, rating, message, email, include_sys)
}

pub fn url_allowed(url: &str) -> bool {
    is_allowed_external_url(url)
}
