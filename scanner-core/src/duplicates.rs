//! Exact 3-stage duplicate file finder:
//! 1. Direct media-root walk with exact logical `st_size`, `(dev, ino)` hard-link dedup, and cloud-placeholder skip.
//! 2. Fast parallel 64 KiB head + tail partial hash (`rustc-hash`).
//! 3. Exact parallel streaming SHA-256 verification with reusable 1 MiB buffers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::care_task::{care_cache, CareProgressTracker};
use crate::env::{display_path, is_cloud_placeholder, is_inside, known_folders, mtime_ms, same_path};
use crate::hash::{full_sha256_hex, partial_hash, EDGE_BYTES, IO_BUF_BYTES};

const DEFAULT_MIN_SIZE: u64 = 1024 * 1024;
const MAX_FILES: usize = 400_000;
const DEFAULT_MAX_GROUPS: usize = 200;

#[derive(Clone, Debug)]
pub struct DuplicateFile {
    pub path: String,
    pub modified_ms: u64,
}

#[derive(Clone, Debug)]
pub struct DuplicateGroup {
    pub hash: String,
    pub size: u64,
    pub files: Vec<DuplicateFile>,
}

#[derive(Clone, Debug)]
struct WalkEntry {
    path: PathBuf,
    size: u64,
    modified_ms: u64,
}

fn is_skip_dir(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "node_modules" | "$recycle.bin" | "system volume information" | "__pycache__" | "bower_components"
    )
}

fn is_package_dir(name: &str) -> bool {
    const EXTS: &[&str] = &[
        ".app",
        ".photoslibrary",
        ".photolibrary",
        ".musiclibrary",
        ".tvlibrary",
        ".imovielibrary",
        ".fcpbundle",
        ".logicx",
        ".band",
        ".aplibrary",
        ".lrdata",
        ".lrlibrary",
        ".bundle",
        ".framework",
        ".plugin",
        ".kext",
        ".xcodeproj",
        ".xcworkspace",
        ".pkg",
        ".mpkg",
        ".sparsebundle",
        ".rtfd",
        ".pages",
        ".numbers",
        ".key",
        ".vmwarevm",
        ".pvm",
        ".utm",
    ];
    let low = name.to_ascii_lowercase();
    EXTS.iter().any(|ext| low.ends_with(ext))
}

fn dedup_roots(candidates: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut unique: Vec<PathBuf> = Vec::new();
    for c in candidates {
        if !unique.iter().any(|u| same_path(u, &c)) {
            unique.push(c);
        }
    }
    unique
        .iter()
        .filter(|p| !unique.iter().any(|o| !same_path(o, p) && is_inside(o, p)))
        .cloned()
        .collect()
}

fn file_id(meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        let _ = meta;
        None
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = meta;
        None
    }
}

pub fn find_duplicates(
    min_bytes: u64,
    max_groups: usize,
    progress: &CareProgressTracker,
) -> Vec<DuplicateGroup> {
    let kf = known_folders();
    let roots = dedup_roots(kf.all().iter().map(|p| p.to_path_buf()).collect());
    find_duplicates_in(&roots, min_bytes.max(1), max_groups.clamp(1, 500), progress)
}

pub fn find_duplicates_in(
    roots: &[PathBuf],
    min_bytes: u64,
    max_groups: usize,
    progress: &CareProgressTracker,
) -> Vec<DuplicateGroup> {
    let min_sz = if min_bytes == 0 { DEFAULT_MIN_SIZE } else { min_bytes };
    let cap_groups = if max_groups == 0 { DEFAULT_MAX_GROUPS } else { max_groups };

    // Stage 1: Parallel zero-arena kernel walk & exact logical size bucketing.
    progress.update("Looking for files", 0, 0, None, true);
    let seen_inodes: Mutex<HashSet<(u64, u64)>> = Mutex::new(HashSet::new());
    let by_size: Mutex<HashMap<u64, Vec<WalkEntry>>> = Mutex::new(HashMap::new());
    let seen_files = AtomicUsize::new(0);
    let valid_roots: Vec<PathBuf> = roots.iter().filter(|r| r.is_dir()).cloned().collect();
    let cancel = std::sync::atomic::AtomicBool::new(progress.is_cancelled());
    let oversample_min = min_sz / 2;

    let opts = crate::fast_walk::FastWalkOpts {
        max_entries: Some(MAX_FILES),
        same_device_only: false,
        skip_virtual: true,
        ..Default::default()
    };

    crate::fast_walk::fast_walk_roots(
        &valid_roots,
        opts,
        &cancel,
        |_child, name, _depth| {
            if progress.is_cancelled() {
                cancel.store(true, Ordering::Release);
                return false;
            }
            if name.starts_with(b".") {
                return false;
            }
            let s = String::from_utf8_lossy(name);
            !is_skip_dir(&s) && !is_package_dir(&s)
        },
        |parent, entry, _depth| {
            if progress.is_cancelled() {
                cancel.store(true, Ordering::Release);
                return;
            }
            if entry.name.starts_with(b".") {
                return;
            }
            let n = seen_files.fetch_add(1, Ordering::Relaxed) + 1;
            if n.is_multiple_of(1000) {
                let p_str = String::from_utf8_lossy(parent);
                progress.update(
                    "Looking for files",
                    n as u64,
                    0,
                    Some(&display_path(Path::new(p_str.as_ref()))),
                    false,
                );
            }
            // Skip dataless cloud placeholders (alloc_bytes == 0 on macOS) and files far below min_sz.
            if entry.alloc_bytes == 0 || entry.alloc_bytes < oversample_min {
                return;
            }
            let full_bytes = crate::platform::join_child_path(parent, entry.name);
            let p = PathBuf::from(String::from_utf8_lossy(&full_bytes).into_owned());
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                return;
            };
            if !meta.is_file() || meta.file_type().is_symlink() || is_cloud_placeholder(&meta) {
                return;
            }
            let size = meta.len();
            if size < min_sz {
                return;
            }
            if let Some(id) = file_id(&meta) {
                if let Ok(mut set) = seen_inodes.lock() {
                    if !set.insert(id) {
                        return; // Hard link: same underlying storage!
                    }
                }
            }
            if let Ok(mut map) = by_size.lock() {
                map.entry(size).or_default().push(WalkEntry {
                    path: p,
                    size,
                    modified_ms: mtime_ms(&meta),
                });
            }
        },
    );

    if progress.is_cancelled() {
        return Vec::new();
    }

    let by_size = by_size.into_inner().unwrap_or_default();

    let size_candidates: Vec<WalkEntry> = by_size
        .into_values()
        .filter(|g| g.len() > 1)
        .flatten()
        .collect();

    // Stage 2: Parallel 64 KiB head + tail partial hash.
    let partial_total = size_candidates.len();
    let partial_done = AtomicUsize::new(0);
    let partial_idx = AtomicUsize::new(0);
    let partial_map: Mutex<HashMap<(u64, u64), Vec<WalkEntry>>> = Mutex::new(HashMap::new());
    let workers = 6.min(partial_total.max(1));

    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                let mut edge_buf = vec![0u8; EDGE_BYTES];
                let edge_arr: &mut [u8; EDGE_BYTES] = edge_buf.as_mut_slice().try_into().unwrap();
                loop {
                    if progress.is_cancelled() {
                        break;
                    }
                    let i = partial_idx.fetch_add(1, Ordering::Relaxed);
                    if i >= partial_total {
                        break;
                    }
                    let e = &size_candidates[i];
                    let res = partial_hash(&e.path, e.size, edge_arr);
                    let d = partial_done.fetch_add(1, Ordering::Relaxed) + 1;
                    progress.update(
                        "Comparing files",
                        d as u64,
                        partial_total as u64,
                        Some(&display_path(&e.path)),
                        false,
                    );
                    if let Ok(h) = res {
                        if let Ok(mut map) = partial_map.lock() {
                            map.entry((e.size, h)).or_default().push(e.clone());
                        }
                    }
                }
            });
        }
    });

    if progress.is_cancelled() {
        return Vec::new();
    }

    let full_candidates: Vec<WalkEntry> = partial_map
        .into_inner()
        .unwrap_or_default()
        .into_values()
        .filter(|g| g.len() > 1)
        .flatten()
        .collect();

    // Stage 3: Parallel full SHA-256 verification with reusable 1 MiB buffers.
    let full_total = full_candidates.len();
    let full_done = AtomicUsize::new(0);
    let full_idx = AtomicUsize::new(0);
    let full_map: Mutex<HashMap<(u64, String), Vec<WalkEntry>>> = Mutex::new(HashMap::new());
    let full_workers = 4.min(full_total.max(1));

    std::thread::scope(|s| {
        for _ in 0..full_workers {
            s.spawn(|| {
                let mut io_buf = vec![0u8; IO_BUF_BYTES];
                loop {
                    if progress.is_cancelled() {
                        break;
                    }
                    let i = full_idx.fetch_add(1, Ordering::Relaxed);
                    if i >= full_total {
                        break;
                    }
                    let e = &full_candidates[i];
                    let res = full_sha256_hex(&e.path, &mut io_buf);
                    let d = full_done.fetch_add(1, Ordering::Relaxed) + 1;
                    progress.update(
                        "Checking contents",
                        d as u64,
                        full_total as u64,
                        Some(&display_path(&e.path)),
                        false,
                    );
                    if let Ok(hash) = res {
                        if let Ok(mut map) = full_map.lock() {
                            map.entry((e.size, hash)).or_default().push(e.clone());
                        }
                    }
                }
            });
        }
    });

    if progress.is_cancelled() {
        return Vec::new();
    }

    let mut groups: Vec<DuplicateGroup> = full_map
        .into_inner()
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, g)| g.len() > 1)
        .map(|((size, hash), mut g)| {
            g.sort_by_key(|b| std::cmp::Reverse(b.modified_ms));
            DuplicateGroup {
                hash,
                size,
                files: g
                    .into_iter()
                    .map(|f| DuplicateFile {
                        path: f.path.to_string_lossy().into_owned(),
                        modified_ms: f.modified_ms,
                    })
                    .collect(),
            }
        })
        .collect();

    groups.sort_by(|a, b| {
        let wa = a.size.saturating_mul(a.files.len().saturating_sub(1) as u64);
        let wb = b.size.saturating_mul(b.files.len().saturating_sub(1) as u64);
        wb.cmp(&wa)
    });
    groups.truncate(cap_groups);

    let wasted: u64 = groups
        .iter()
        .map(|g| g.size.saturating_mul(g.files.len().saturating_sub(1) as u64))
        .sum();
    if let Ok(mut cache) = care_cache().write() {
        cache.duplicate_groups = groups.len();
        cache.duplicate_wasted_bytes = wasted;
    }

    progress.update("Done", groups.len() as u64, groups.len() as u64, None, true);
    let _ = Path::new("");
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicBool, Arc};

    #[test]
    fn skips_hardlinks_and_detects_middle_byte_diff() {
        let dir = std::env::temp_dir().join(format!("dd_dupes_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let len = EDGE_BYTES * 2 + 4096;
        let mut data = vec![0xABu8; len];
        let a = dir.join("a.bin");
        let b = dir.join("b.bin");
        let c = dir.join("c.bin");
        std::fs::write(&a, &data).unwrap();
        std::fs::write(&b, &data).unwrap();
        data[EDGE_BYTES + 100] = 0xCD; // differs only in middle
        std::fs::write(&c, &data).unwrap();

        #[cfg(unix)]
        {
            let hlink = dir.join("a_hardlink.bin");
            let _ = std::fs::hard_link(&a, &hlink);
        }

        let tracker = CareProgressTracker::new(Arc::new(AtomicBool::new(false)));
        let groups = find_duplicates_in(std::slice::from_ref(&dir), 1024, 50, &tracker);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2); // a.bin + b.bin only (not hardlink, not c.bin)
        let _ = std::fs::remove_dir_all(&dir);
    }
}
