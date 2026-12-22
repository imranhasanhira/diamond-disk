//! Categorized junk discovery, Old Downloads detection, Trash/Recycle Bin handling,
//! and hardened TOCTOU-safe cache cleaning.

pub mod bin;
pub mod clean;
pub mod downloads;
pub mod leftovers;
pub mod rules;
pub mod scan;

pub use clean::{clean_junk, CleanResult};
pub use leftovers::{scan_leftovers, trash_leftovers, LeftoverItem, LeftoversReport, TrashLeftoversResult};
pub use rules::{platform_categories, reclaimable_bytes_for_path, CategoryKind, JunkDef, JunkRoot};
pub use scan::{scan_junk, JunkCategory};
