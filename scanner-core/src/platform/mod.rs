//! OS backends for directory traversal, volumes, safety, inspector metadata, and RAM reclamation.
//! Shared tree/FFI code talks only to this module.

pub mod ntfs;
mod safety;
pub mod trash;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "windows")]
pub use windows::*;

pub use safety::{
    evaluate_safety, has_disallowed_lexical_pattern, is_safe_cache_target, is_safe_leftover_target,
    is_safe_user_path, SafetyVerdict,
};

use crate::node::{FLAG_DIR, FLAG_HIDDEN, FLAG_PACKAGE};

/// Single parsed directory entry produced by every backend.
#[derive(Debug)]
pub struct DirEntry<'a> {
    pub name: &'a [u8],
    pub alloc_bytes: u64,
    pub flags: u16,
    pub file_id: u64,
    pub link_count: u32,
}

/// Classification of directory open / traversal errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirErrorKind {
    Ephemeral,
    PermDenied,
    DeviceLost(i32),
    BulkUnsupported,
    Other(i32),
}

/// Cross-platform volume record returned by `list_volumes`.
#[derive(Clone, Debug)]
pub struct VolumeRecord {
    pub mount_path: String,
    pub display_name: String,
    pub filesystem: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub purgeable_bytes: u64,
    pub media_class: u8,
    pub read_only: bool,
    pub recommended_threads: u8,
}

pub const MEDIA_SSD: u8 = 0;
pub const MEDIA_HDD: u8 = 1;
pub const MEDIA_REMOVABLE: u8 = 2;
pub const MEDIA_NETWORK: u8 = 3;
pub const MEDIA_OPTICAL: u8 = 4;
pub const MEDIA_VIRTUAL: u8 = 5;

/// On-demand File Inspector metadata.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct InspectorMeta {
    pub allocated_bytes: u64,
    pub logical_bytes: u64,
    pub inode: u64,
    pub link_count: u32,
    pub created_epoch: i64,
    pub modified_epoch: i64,
    pub mode_or_attrs: u32,
}

#[inline]
pub fn apply_common_flags(name: &[u8], mut flags: u16) -> u16 {
    if name.first() == Some(&b'.') {
        flags |= FLAG_HIDDEN;
    }
    if (flags & FLAG_DIR) != 0 && crate::node::is_package_name(name) {
        flags |= FLAG_PACKAGE;
    }
    flags
}

/// Joins a parent path and child name using `/`. Windows backends also accept `\`.
pub fn join_child_path(parent: &[u8], name: &[u8]) -> Vec<u8> {
    let sep = if cfg!(windows) { b'\\' } else { b'/' };
    let needs = !parent.ends_with(b"/") && !parent.ends_with(b"\\");
    let mut out = Vec::with_capacity(parent.len() + usize::from(needs) + name.len());
    out.extend_from_slice(parent);
    if needs {
        out.push(sep);
    }
    out.extend_from_slice(name);
    out
}

pub fn path_to_string(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}
