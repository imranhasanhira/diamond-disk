//! Categorized junk discovery, Old Downloads detection, Trash/Recycle Bin handling,
//! and hardened TOCTOU-safe cache cleaning.

pub mod bin;
pub mod clean;
pub mod downloads;
pub mod history;
pub mod installers;
pub mod leftovers;
pub mod purge;
pub mod rules;
pub mod scan;
pub mod whitelist;

pub use clean::{clean_junk, CleanResult};
pub use history::{clear_history, read_history_json, record_operation, HistoryEntry};
pub use installers::{scan_installers, trash_installers, InstallerEntry};
pub use leftovers::{scan_leftovers, trash_leftovers, LeftoverItem, LeftoversReport, TrashLeftoversResult};
pub use purge::{remove_purge_artifacts, scan_purge_artifacts, PurgeArtifact, PurgeScanResult};
pub use rules::{platform_categories, reclaimable_bytes_for_path, CategoryKind, JunkDef, JunkRoot};
pub use scan::{scan_junk, JunkCategory};
pub use whitelist::{add_whitelist_entry, load_whitelist, remove_whitelist_entry, Whitelist};
