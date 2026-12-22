//! Direct Rust bridge between `linux-app` and `scanner-core` Care Suite APIs (zero FFI/JSON overhead).

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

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

pub fn new_tracker() -> CareProgressTracker {
    CareProgressTracker::new(Arc::new(AtomicBool::new(false)))
}

pub fn run_junk_scan(tracker: &CareProgressTracker) -> Vec<JunkCategory> {
    scan_junk(tracker)
}

pub fn run_junk_clean(ids: &[String], tracker: &CareProgressTracker) -> Result<CleanResult, String> {
    clean_junk(ids, None, tracker)
}

pub fn run_space_summary(root: Option<&std::path::Path>, tracker: &CareProgressTracker) -> SpaceSummary {
    build_space_summary(None, root, tracker)
}

pub fn run_large_files(min_bytes: u64, tracker: &CareProgressTracker) -> Vec<LargeFileEntry> {
    find_large_files(None, min_bytes, 300, tracker)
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
    trash_leftovers(paths, None, tracker)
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
