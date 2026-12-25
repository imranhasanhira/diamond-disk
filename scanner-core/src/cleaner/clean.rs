//! Hardened cache cleaner with symlink/realpath containment, fresh-dir snapshotting,
//! locked/denied accounting, and strict bin-before-downloads execution order.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::care_task::{care_cache, CareProgressTracker, MutationGuard};
use crate::cleaner::bin::empty_bin;
use crate::cleaner::downloads::find_old_downloads;
use crate::cleaner::history::record_operation;
use crate::cleaner::rules::{platform_categories, CategoryKind, JunkDef};
use crate::cleaner::whitelist::load_whitelist;
use crate::env::{birthtime_ms, mtime_ms, now_ms};
use crate::platform::is_safe_cache_target;
use crate::platform::trash::{move_to_trash, TrashCallback, TrashOutcome};

#[derive(Clone, Debug, Default)]
pub struct CleanResult {
    pub freed: u64,
    pub removed: u64,
    pub failed: u64,
    pub skipped: Vec<String>,
}

#[derive(Default)]
pub struct DeleteTally {
    pub freed: u64,
    pub removed: u64,
    pub locked: u64,
    pub denied: u64,
    pub refused: u64,
}

fn is_fresh(meta: &std::fs::Metadata, cutoff_ms: Option<u64>) -> bool {
    let Some(cutoff) = cutoff_ms else {
        return false;
    };
    mtime_ms(meta).max(birthtime_ms(meta)) >= cutoff
}

/// Cleans the requested junk category IDs. All target roots are re-derived here;
/// frontend paths are never accepted.
pub fn clean_junk(
    ids: &[String],
    trash_cb: TrashCallback,
    progress: &CareProgressTracker,
) -> Result<CleanResult, String> {
    let _guard = MutationGuard::try_acquire()
        .ok_or_else(|| "Another cleanup or system action is already running".to_string())?;
    let started_ms = now_ms();
    // Fail-closed: abort immediately if an existing whitelist cannot be read or parsed.
    let whitelist = load_whitelist()?;

    let wanted: HashSet<&str> = ids.iter().map(|s| s.as_str()).collect();
    // Critical safety ordering: empty Recycle Bin / Trash strictly BEFORE moving Old Downloads to it.
    let mut defs: Vec<JunkDef> = platform_categories()
        .into_iter()
        .filter(|d| wanted.contains(d.id))
        .collect();
    defs.sort_by_key(|d| match d.kind {
        CategoryKind::Downloads => 1u8,
        _ => 0u8,
    });

    let total = defs.len() as u64;
    let mut result = CleanResult::default();
    let mut locked = 0u64;
    let mut refused = 0u64;
    let mut denied_other = 0u64;

    for (idx, def) in defs.iter().enumerate() {
        if progress.is_cancelled() {
            break;
        }
        progress.update(def.name, idx as u64, total, None, true);
        if whitelist.is_category_protected(def.id) {
            result.skipped.push(format!("{} skipped (Protected by whitelist)", def.name));
            continue;
        }

        match def.kind {
            CategoryKind::Recycle => {
                let r = empty_bin();
                result.freed = result.freed.saturating_add(r.freed);
                result.removed = result.removed.saturating_add(r.removed);
                if !r.ok {
                    result.failed += 1;
                    result.skipped.push("Some Trash / Recycle Bin items could not be removed".to_string());
                }
            }
            CategoryKind::Downloads => {
                let dl = find_old_downloads();
                let mut moved = 0u64;
                let mut dl_locked = 0u64;
                let mut dl_failed = 0u64;
                for p in dl.paths {
                    let sz = std::fs::symlink_metadata(&p).map(|m| m.len()).unwrap_or(0);
                    match move_to_trash(&p, trash_cb) {
                        TrashOutcome::Ok => {
                            result.freed = result.freed.saturating_add(sz);
                            moved += 1;
                        }
                        TrashOutcome::Locked => dl_locked += 1,
                        TrashOutcome::Gone => {}
                        _ => dl_failed += 1,
                    }
                }
                result.removed = result.removed.saturating_add(moved);
                result.failed = result.failed.saturating_add(dl_locked + dl_failed);
                if moved > 0 {
                    let bin_name = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
                    result.skipped.push(format!("Old downloads moved to {bin_name}"));
                }
                if dl_locked > 0 {
                    result.skipped.push(format!("Old downloads: {dl_locked} in use"));
                }
            }
            CategoryKind::Cache => {
                let cutoff = def.keep_newer_than_ms.map(|k| now_ms().saturating_sub(k));
                let mut tally = DeleteTally::default();
                for root in def.resolve_roots() {
                    if progress.is_cancelled() {
                        break;
                    }
                    let excluded: HashSet<String> = root.exclude.iter().map(|s| s.to_ascii_lowercase()).collect();
                    let Ok(rd) = std::fs::read_dir(&root.path) else {
                        tally.denied += 1;
                        continue;
                    };
                    for entry in rd.flatten() {
                        if progress.is_cancelled() {
                            break;
                        }
                        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                        if excluded.contains(&name) {
                            continue;
                        }
                        let entry_path = entry.path();
                        if whitelist.is_path_protected(&entry_path) {
                            result.skipped.push(format!("{} skipped (Protected by whitelist)", entry_path.display()));
                            continue;
                        }
                        let sub = delete_cache_entry(&entry_path, &root.path, cutoff);
                        tally.freed = tally.freed.saturating_add(sub.freed);
                        tally.removed = tally.removed.saturating_add(sub.removed);
                        tally.locked = tally.locked.saturating_add(sub.locked);
                        tally.denied = tally.denied.saturating_add(sub.denied);
                        tally.refused = tally.refused.saturating_add(sub.refused);
                    }
                }
                result.freed = result.freed.saturating_add(tally.freed);
                result.removed = result.removed.saturating_add(tally.removed);
                result.failed = result.failed.saturating_add(tally.locked + tally.denied);
                locked += tally.locked;
                refused += tally.refused;
                if tally.denied > 0 {
                    if let Some(note) = def.admin_note {
                        result.skipped.push(note.to_string());
                    } else {
                        denied_other += tally.denied;
                    }
                }
            }
        }
    }

    if locked > 0 {
        result.skipped.insert(0, format!("{locked} {} in use", if locked == 1 { "file" } else { "files" }));
    }
    if denied_other > 0 {
        result.skipped.push(format!("{denied_other} protected {} left alone", if denied_other == 1 { "file" } else { "files" }));
    }
    if refused > 0 {
        result.skipped.push(format!("{refused} linked {} skipped for safety", if refused == 1 { "item" } else { "items" }));
    }

    // Invalidate cached junk summary so Advisor and Bubble badges stay accurate.
    if let Ok(mut cache) = care_cache().write() {
        cache.junk_categories.clear();
        cache.junk_roots.clear();
    }

    record_operation(
        "cleanup",
        started_ms,
        result.freed,
        result.removed,
        result.failed,
        result.skipped.len() as u64,
        &format!("Cleaned {} item(s)", result.removed),
    );

    progress.update("Done", total, total, None, true);
    Ok(result)
}

fn is_busy_error(e: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        e.raw_os_error() == Some(libc::EBUSY)
    }
    #[cfg(windows)]
    {
        matches!(e.raw_os_error(), Some(32 | 33))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = e;
        false
    }
}

fn unlink_file(path: &Path) -> Result<(), &'static str> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) => {
            #[cfg(windows)]
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                if let Ok(meta) = std::fs::symlink_metadata(path) {
                    let mut perms = meta.permissions();
                    if perms.readonly() {
                        #[allow(clippy::permissions_set_readonly_false)]
                        perms.set_readonly(false);
                        let _ = std::fs::set_permissions(path, perms);
                        if std::fs::remove_file(path).is_ok() {
                            return Ok(());
                        }
                    }
                }
                return Err("locked");
            }
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else if is_busy_error(&e) {
                Err("locked")
            } else {
                Err("denied")
            }
        }
    }
}

pub fn delete_cache_entry(target: &Path, root: &Path, cutoff_ms: Option<u64>) -> DeleteTally {
    let mut tally = DeleteTally::default();
    if !is_safe_cache_target(target, root) {
        tally.refused += 1;
        return tally;
    }
    let Ok(meta) = std::fs::symlink_metadata(target) else {
        return tally;
    };
    if meta.is_file() {
        if !is_fresh(&meta, cutoff_ms) {
            match unlink_file(target) {
                Ok(()) => {
                    tally.freed = tally.freed.saturating_add(meta.len());
                    tally.removed += 1;
                }
                Err("locked") => tally.locked += 1,
                Err(_) => tally.denied += 1,
            }
        }
        return tally;
    }
    if !meta.is_dir() {
        return tally;
    }
    delete_dir_contents_safe(target, root, cutoff_ms)
}

pub fn delete_dir_contents_safe(target: &Path, root: &Path, cutoff_ms: Option<u64>) -> DeleteTally {
    let mut tally = DeleteTally::default();
    let mut files: Vec<(PathBuf, u64)> = Vec::new();
    let mut dirs: Vec<(PathBuf, usize)> = Vec::new();
    let mut keep_dirs: HashSet<PathBuf> = HashSet::new();

    if let Ok(st) = std::fs::symlink_metadata(target) {
        if is_fresh(&st, cutoff_ms) {
            keep_dirs.insert(target.to_path_buf());
        }
    }

    // Collect entries and snapshot fresh dirs BEFORE unlinking any child (unlink bumps parent mtime).
    let mut stack = vec![(target.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            tally.denied += 1;
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                tally.refused += 1;
                continue;
            }
            if meta.is_file() {
                if !is_fresh(&meta, cutoff_ms) {
                    files.push((p, meta.len()));
                }
            } else if meta.is_dir() {
                if is_fresh(&meta, cutoff_ms) {
                    keep_dirs.insert(p.clone());
                }
                dirs.push((p.clone(), depth + 1));
                stack.push((p, depth + 1));
            }
        }
    }

    for (p, sz) in files {
        if !is_safe_cache_target(&p, root) {
            tally.refused += 1;
            continue;
        }
        match unlink_file(&p) {
            Ok(()) => {
                tally.freed = tally.freed.saturating_add(sz);
                tally.removed += 1;
            }
            Err("locked") => tally.locked += 1,
            Err(_) => tally.denied += 1,
        }
    }

    dirs.sort_by_key(|b| std::cmp::Reverse(b.1));
    for (d, _) in dirs {
        if !keep_dirs.contains(&d) {
            let _ = std::fs::remove_dir(&d);
        }
    }
    if !keep_dirs.contains(target) {
        let _ = std::fs::remove_dir(target);
    }
    tally
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::*;

    #[test]
    fn refuses_symlink_escape_outside_cache_root() {
        #[cfg(unix)]
        {
            let base = std::env::temp_dir().join(format!("dd_clean_esc_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let root = base.join("cache");
            let outside = base.join("outside");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            let keep = outside.join("keep.txt");
            std::fs::write(&keep, b"do not delete").unwrap();
            let evil = root.join("evil");
            std::os::unix::fs::symlink(&keep, &evil).unwrap();

            let tally = delete_cache_entry(&evil, &root, None);
            assert_eq!(tally.refused, 1);
            assert!(keep.exists());
            let _ = std::fs::remove_dir_all(&base);
        }
    }
}
