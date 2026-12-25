//! Cross-platform system maintenance, security posture, offline advisor, and privacy-safe feedback.

pub mod advisor;
pub mod apps;
pub mod feedback;
pub mod maintenance;
#[cfg(target_os = "macos")]
pub mod plist;
pub mod protection;
pub mod snapshots;
pub mod startup;
pub mod worktrees;
