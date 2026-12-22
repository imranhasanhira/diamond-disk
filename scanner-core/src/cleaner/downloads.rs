//! Recursive 90-day Old Downloads detector with early abort and truncation safety.

use std::path::{Path, PathBuf};

use crate::env::{atime_ms, birthtime_ms, data_drive_mounts, home_dir, known_folders, mtime_ms, now_ms, OLD_DOWNLOAD_MS};
use crate::platform::is_safe_user_path;

const DOWNLOAD_IGNORE: &[&str] = &["desktop.ini", "thumbs.db", ".ds_store", ".localized"];
const MAX_DIR_ENTRIES: usize = 200_000;

#[derive(Clone, Debug, Default)]
pub struct OldDownloadsResult {
    pub folder: PathBuf,
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
    pub permission_denied: bool,
}

fn last_touched_ms(meta: &std::fs::Metadata) -> u64 {
    mtime_ms(meta).max(birthtime_ms(meta)).max(atime_ms(meta))
}

pub fn find_old_downloads() -> OldDownloadsResult {
    let folder = known_folders().downloads;
    find_old_downloads_in(&folder, now_ms().saturating_sub(OLD_DOWNLOAD_MS))
}

pub fn find_old_downloads_in(folder: &Path, cutoff_ms: u64) -> OldDownloadsResult {
    let mut out = OldDownloadsResult {
        folder: folder.to_path_buf(),
        ..Default::default()
    };
    let rd = match std::fs::read_dir(folder) {
        Ok(r) => r,
        Err(e) => {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                out.permission_denied = true;
            }
            return out;
        }
    };

    let home = home_dir();
    let drives = data_drive_mounts();

    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if DOWNLOAD_IGNORE.contains(&name.as_str()) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            if last_touched_ms(&meta) < cutoff_ms && is_safe_user_path(&path, &home, &drives) {
                out.bytes = out.bytes.saturating_add(meta.len());
                out.paths.push(path);
            }
        } else if meta.is_dir() {
            if last_touched_ms(&meta) >= cutoff_ms {
                continue;
            }
            if let Some(dir_bytes) = dir_old_size(&path, cutoff_ms) {
                if is_safe_user_path(&path, &home, &drives) {
                    out.bytes = out.bytes.saturating_add(dir_bytes);
                    out.paths.push(path);
                }
            }
        }
    }
    out
}

/// Returns `Some(total_bytes)` only if every entry inside `root` was untouched before `cutoff_ms`
/// and the walk completed without truncating or hitting unreadable subtrees.
fn dir_old_size(root: &Path, cutoff_ms: u64) -> Option<u64> {
    let mut stack = vec![root.to_path_buf()];
    let mut seen = 0usize;
    let mut total = 0u64;

    while let Some(dir) = stack.pop() {
        let rd = std::fs::read_dir(&dir).ok()?;
        for entry in rd {
            let entry = entry.ok()?;
            seen += 1;
            if seen > MAX_DIR_ENTRIES {
                return None; // Truncated = treat as in use.
            }
            let p = entry.path();
            let meta = std::fs::symlink_metadata(&p).ok()?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if last_touched_ms(&meta) >= cutoff_ms {
                return None; // Early abort: fresh item inside!
            }
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_aborts_on_fresh_nested_file() {
        let base = std::env::temp_dir().join(format!("dd_olddl_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let sub = base.join("fresh_dir");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("now.txt"), b"hello").unwrap();
        // Cutoff in the past => file is fresh => dir_old_size must return None.
        assert!(dir_old_size(&sub, 1000).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }
}
