//! Parallel junk measurer with 24h temp freshness filtering, exclusion sets,
//! entry caps, cancellation, and per-category TCC/permission-denied tracking.

use std::collections::HashSet;
use std::path::Path;

use crate::care_task::{care_cache, CachedJunkCategory, CachedJunkRoot, CareProgressTracker};
use crate::cleaner::bin::measure_bin;
use crate::cleaner::downloads::find_old_downloads;
use crate::cleaner::rules::{platform_categories, CategoryKind, JunkDef, JunkRoot};
use crate::env::{birthtime_ms, display_path, mtime_ms, now_ms};

const SCAN_CAP: usize = 1_500_000;

#[derive(Clone, Debug)]
pub struct JunkCategory {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub size: u64,
    pub count: u64,
    pub locations: Vec<String>,
    pub safe: bool,
    pub permission_denied: bool,
}

fn is_fresh(meta: &std::fs::Metadata, cutoff_ms: Option<u64>) -> bool {
    let Some(cutoff) = cutoff_ms else {
        return false;
    };
    mtime_ms(meta).max(birthtime_ms(meta)) >= cutoff
}

pub fn scan_junk(progress: &CareProgressTracker) -> Vec<JunkCategory> {
    let defs = platform_categories();
    let total = defs.len() as u64;
    let mut found = Vec::new();
    let mut cached_roots: Vec<CachedJunkRoot> = Vec::new();
    let mut cached_cats: Vec<CachedJunkCategory> = Vec::new();

    for (idx, def) in defs.iter().enumerate() {
        if progress.is_cancelled() {
            break;
        }
        progress.update(def.name, idx as u64, total, None, true);

        let (size, count, locations, denied, roots_measured) = match def.kind {
            CategoryKind::Recycle => {
                let r = measure_bin();
                let locs = if r.bytes > 0 || r.permission_denied {
                    vec![r.location]
                } else {
                    Vec::new()
                };
                (r.bytes, r.count, locs, r.permission_denied, Vec::new())
            }
            CategoryKind::Downloads => {
                let r = find_old_downloads();
                let disp = display_path(&r.folder);
                let locs = if !r.paths.is_empty() { vec![disp.clone()] } else { Vec::new() };
                let roots = if r.bytes > 0 {
                    vec![CachedJunkRoot { path: r.folder.to_string_lossy().into_owned(), bytes: r.bytes }]
                } else {
                    Vec::new()
                };
                (r.bytes, r.paths.len() as u64, locs, r.permission_denied, roots)
            }
            CategoryKind::Cache => measure_cache_def(def, idx as u64, total, progress),
        };

        if size == 0 && !denied {
            continue;
        }
        cached_roots.extend(roots_measured);
        cached_cats.push(CachedJunkCategory {
            id: def.id.to_string(),
            name: def.name.to_string(),
            safe: def.safe,
            size,
            locations: locations.clone(),
        });
        found.push(JunkCategory {
            id: def.id.to_string(),
            name: def.name.to_string(),
            description: def.description.to_string(),
            icon: def.icon.to_string(),
            size,
            count,
            locations: locations.into_iter().take(24).collect(),
            safe: def.safe,
            permission_denied: denied,
        });
    }

    found.sort_by_key(|b| std::cmp::Reverse(b.size));

    if !progress.is_cancelled() {
        if let Ok(mut cache) = care_cache().write() {
            cache.junk_categories = cached_cats;
            cache.junk_roots = cached_roots;
        }
    }

    progress.update("Done", total, total, None, true);
    found
}

fn measure_cache_def(
    def: &JunkDef,
    idx: u64,
    total: u64,
    progress: &CareProgressTracker,
) -> (u64, u64, Vec<String>, bool, Vec<CachedJunkRoot>) {
    let cutoff = def.keep_newer_than_ms.map(|k| now_ms().saturating_sub(k));
    let roots = def.resolve_roots();
    let mut total_bytes = 0u64;
    let mut total_count = 0u64;
    let mut locations = Vec::new();
    let mut denied = false;
    let mut measured_roots = Vec::new();

    for root in roots {
        if progress.is_cancelled() {
            break;
        }
        let (bytes, count, was_denied) = measure_root(&root, cutoff, idx, total, def.name, progress);
        if was_denied {
            denied = true;
        }
        if bytes > 0 {
            total_bytes = total_bytes.saturating_add(bytes);
            total_count = total_count.saturating_add(count);
            locations.push(display_path(&root.path));
            measured_roots.push(CachedJunkRoot {
                path: root.path.to_string_lossy().into_owned(),
                bytes,
            });
        }
    }
    (total_bytes, total_count, locations, denied, measured_roots)
}

pub fn measure_root(
    root: &JunkRoot,
    cutoff_ms: Option<u64>,
    idx: u64,
    total: u64,
    phase: &str,
    progress: &CareProgressTracker,
) -> (u64, u64, bool) {
    let excluded: HashSet<String> = root.exclude.iter().map(|s| s.to_ascii_lowercase()).collect();

    // Fast zero-arena parallel kernel walk for rules without 24h freshness filtering.
    if cutoff_ms.is_none() {
        progress.update(phase, idx, total, Some(&display_path(&root.path)), false);
        let top_entries = std::sync::Mutex::new(HashSet::<String>::new());
        let root_path = root.path.as_path();
        let excluded_ref = &excluded;
        let top_ref = &top_entries;
        let total_bytes = std::sync::atomic::AtomicU64::new(0);
        let seen_hardlinks = std::sync::Mutex::new(rustc_hash::FxHashSet::<u64>::default());

        let cancel = std::sync::atomic::AtomicBool::new(progress.is_cancelled());
        let opts = crate::fast_walk::FastWalkOpts {
            max_entries: Some(SCAN_CAP),
            same_device_only: false,
            skip_virtual: true,
            ..Default::default()
        };

        let (_, denied) = crate::fast_walk::fast_walk_roots(
            &[root_path.to_path_buf()],
            opts,
            &cancel,
            |child_path, name, depth| {
                if progress.is_cancelled() {
                    cancel.store(true, std::sync::atomic::Ordering::Release);
                    return false;
                }
                if depth == 1 {
                    let s = String::from_utf8_lossy(name).to_ascii_lowercase();
                    if excluded_ref.contains(&s) {
                        return false;
                    }
                    if let Ok(mut set) = top_ref.lock() {
                        set.insert(s);
                    }
                }
                let _ = child_path;
                true
            },
            |_parent, entry, depth| {
                if progress.is_cancelled() {
                    cancel.store(true, std::sync::atomic::Ordering::Release);
                    return;
                }
                if depth == 0 {
                    let s = String::from_utf8_lossy(entry.name).to_ascii_lowercase();
                    if excluded_ref.contains(&s) {
                        return;
                    }
                    if let Ok(mut set) = top_ref.lock() {
                        set.insert(s);
                    }
                }
                if entry.link_count > 1 && entry.file_id != 0 {
                    if let Ok(mut set) = seen_hardlinks.lock() {
                        if !set.insert(entry.file_id) {
                            return;
                        }
                    }
                }
                total_bytes.fetch_add(entry.alloc_bytes, std::sync::atomic::Ordering::Relaxed);
            },
        );
        let count = top_entries.into_inner().map(|s| s.len() as u64).unwrap_or(0);
        return (
            total_bytes.load(std::sync::atomic::Ordering::Relaxed),
            count,
            denied,
        );
    }

    let mut top_entries: HashSet<String> = HashSet::new();
    let mut bytes = 0u64;
    let mut seen = 0usize;
    let mut denied = false;

    let mut stack: Vec<(std::path::PathBuf, usize, String)> = Vec::new();
    let rd = match std::fs::read_dir(&root.path) {
        Ok(r) => r,
        Err(e) => {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                denied = true;
            }
            return (0, 0, denied);
        }
    };

    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if excluded.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let top_key = name.to_ascii_lowercase();
        if meta.is_file() {
            if !is_fresh(&meta, cutoff_ms) {
                bytes = bytes.saturating_add(meta.len());
                top_entries.insert(top_key);
            }
        } else if meta.is_dir() {
            if cutoff_ms.is_none() {
                top_entries.insert(top_key.clone());
            }
            stack.push((p, 1, top_key));
        }
    }

    while let Some((dir, depth, top_key)) = stack.pop() {
        if progress.is_cancelled() || seen >= SCAN_CAP {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            seen += 1;
            if seen >= SCAN_CAP || progress.is_cancelled() {
                break;
            }
            if seen.is_multiple_of(2000) {
                progress.update(phase, idx, total, Some(&display_path(&dir)), false);
            }
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file() {
                if !is_fresh(&meta, cutoff_ms) {
                    bytes = bytes.saturating_add(meta.len());
                    top_entries.insert(top_key.clone());
                }
            } else if meta.is_dir() {
                stack.push((p, depth + 1, top_key.clone()));
            }
        }
    }

    let _ = Path::new(""); // keep import clear across targets
    (bytes, top_entries.len() as u64, denied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicBool, Arc};

    #[test]
    fn measure_root_respects_exclusions_and_symlinks() {
        let base = std::env::temp_dir().join(format!("dd_junk_scan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("caches");
        let keep = root.join("keep_me");
        let drop_dir = root.join("drop_me");
        std::fs::create_dir_all(&keep).unwrap();
        std::fs::create_dir_all(&drop_dir).unwrap();
        std::fs::write(keep.join("a.bin"), vec![0u8; 16_384]).unwrap();
        std::fs::write(drop_dir.join("b.bin"), vec![0u8; 250]).unwrap();
        #[cfg(unix)]
        {
            let ext = base.join("ext.bin");
            std::fs::write(&ext, vec![0u8; 32_768]).unwrap();
            std::os::unix::fs::symlink(&ext, root.join("link.bin")).unwrap();
        }
        let tracker = CareProgressTracker::new(Arc::new(AtomicBool::new(false)));
        let jr = JunkRoot {
            path: root,
            exclude: vec!["keep_me".to_string()],
        };
        let (bytes, count, denied) = measure_root(&jr, None, 0, 1, "Test", &tracker);
        assert!(!denied);
        assert!((250..16_384).contains(&bytes));
        assert_eq!(count, 1);
        let _ = std::fs::remove_dir_all(&base);
    }
}
