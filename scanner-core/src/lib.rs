//! DiamondDisk ultra-fast, low-memory macOS disk scanner core.

pub mod bulk;
pub mod fallback;
pub mod fd;
pub mod ffi;
pub mod mounts;
pub mod node;
pub mod pool;
pub mod progress;
pub mod search;
pub mod snapshot;
pub mod tree;

pub use ffi::{
    scanner_cancel, scanner_free, scanner_get_child_count, scanner_get_children,
    scanner_get_denied_nodes, scanner_get_full_path, scanner_get_node_name,
    scanner_get_node_summary, scanner_mark_deleted, scanner_open_mmap_fd, scanner_poll_progress,
    scanner_rescan_node, scanner_search, scanner_start, scanner_version, scanner_write_snapshot_fd,
    NodeSummary, ScanConfig, ScanHandle,
};
pub use node::FileNode;
pub use progress::ScanProgress;
