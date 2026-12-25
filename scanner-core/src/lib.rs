//! DiamondDisk ultra-fast, low-memory cross-platform disk scanner core.

#[cfg(target_os = "macos")]
pub mod bulk;
pub mod bloat;
pub mod care_ffi;
pub mod care_task;
pub mod cleaner;
pub mod duplicates;
pub mod env;
#[cfg(target_os = "macos")]
pub mod fallback;
pub mod fast_walk;
#[cfg(target_os = "macos")]
pub mod fd;
pub mod ffi;
pub mod hash;
pub mod json;
pub mod large_files;
#[cfg(target_os = "macos")]
pub mod mounts;
pub mod names;
pub mod node;
pub mod platform;
pub mod pool;
pub mod preview;
pub mod progress;
pub mod search;
pub mod snapshot;
pub mod space_summary;
pub mod system;
pub mod tree;
pub mod watcher;

pub use ffi::{
    scanner_cancel, scanner_evaluate_safety, scanner_free, scanner_get_child_count,
    scanner_get_children, scanner_get_denied_nodes, scanner_get_full_path,
    scanner_get_inspector_meta, scanner_get_node_name, scanner_get_node_summary,
    scanner_list_volumes, scanner_live_capability, scanner_live_poll, scanner_live_start,
    scanner_live_stop, scanner_mark_deleted, scanner_poll_live_preview, scanner_poll_progress,
    scanner_poll_rescan_progress, scanner_rescan_in_progress, scanner_rescan_node, scanner_search,
    scanner_start, scanner_version, LiveWatchStatus, NodeSummary, RescanProgress, ScanConfig,
    ScanHandle,
};
#[cfg(unix)]
pub use ffi::{scanner_open_mmap_fd, scanner_write_snapshot_fd};
#[cfg(windows)]
pub use ffi::{scanner_open_mmap_named, scanner_write_snapshot_named};
pub use node::FileNode;
pub use preview::LivePreviewNode;
pub use progress::ScanProgress;

/// Skip APFS helper volumes that are not user-facing scan targets.
#[cfg(target_os = "macos")]
pub fn mounts_skip_helper(mnt: &[u8]) -> bool {
    matches!(
        mnt,
        b"/System/Volumes/Data"
            | b"/System/Volumes/Preboot"
            | b"/System/Volumes/VM"
            | b"/System/Volumes/Recovery"
            | b"/System/Volumes/Update"
            | b"/System/Volumes/xarts"
            | b"/System/Volumes/Hardware"
            | b"/System/Volumes/iSCPreboot"
            | b"/System/Volumes/FieldService"
            | b"/dev"
    )
}
