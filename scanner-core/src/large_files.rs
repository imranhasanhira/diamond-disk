//! Top-N Large Files finder with `ScanTree` oversample fast path (tab-close safe via `Arc`)
//! and bounded multi-drive fallback walk.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::care_task::{care_cache, CachedLargeFile, CareProgressTracker};
use crate::env::{atime_ms, data_drive_mounts, display_path, home_dir, is_inside, local_app_data, mtime_ms, same_path};
use crate::node::{FLAG_DELETED, FLAG_DIR, FLAG_VIRTUAL};
use crate::tree::ScanTree;

const MAX_ENTRIES_PER_ROOT: usize = 2_000_000;
const TOTAL_ENTRIES_CAP: usize = 4_000_000;
const MIN_ALLOWED_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug)]
pub struct LargeFileEntry {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub modified_ms: u64,
    pub accessed_ms: u64,
    pub kind: &'static str,
}

/// Compile-time extension classifier (zero HashMap allocation).
pub fn classify_kind(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "mkv" | "mov" | "avi" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg" | "3gp" | "m2ts" | "mts" | "vob" | "prproj" => "video",
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "lz" | "lzma" | "cab" => "archive",
        "iso" | "img" | "dmg" | "vhd" | "vhdx" | "vmdk" | "vdi" | "qcow2" | "wim" | "esd" | "sparseimage" | "hdd" => "disk-image",
        "exe" | "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" | "pkg" | "mpkg" | "deb" | "rpm" | "apk" | "xapk" | "appimage" => "installer",
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "wma" | "aiff" | "aif" | "opus" | "alac" | "mid" => "audio",
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "tif" | "tiff" | "heic" | "heif" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "psd" | "psb" | "webp" | "avif" | "orf" | "rw2" | "raf" => "photo",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf" | "txt" | "csv" | "epub" | "mobi" | "pages" | "numbers" | "key" | "indd" | "ai" | "sketch" | "fig" => "document",
        _ => "other",
    }
}

fn is_cache_dir_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "cache"
            | "caches"
            | "code cache"
            | "gpucache"
            | "cache_data"
            | "cache2"
            | "cachestorage"
            | "scriptcache"
            | "shadercache"
            | "grshadercache"
    )
}

fn is_system_file_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "pagefile.sys" | "hiberfil.sys" | "swapfile.sys" | "dumpstack.log" | "dumpstack.log.tmp"
    )
}

fn is_drive_skip_top(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    if cfg!(windows) {
        if low.starts_with('$') {
            return true;
        }
        matches!(
            low.as_str(),
            "windows"
                | "windows.old"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "system volume information"
                | "recovery"
                | "boot"
                | "efi"
                | "perflogs"
                | "windowsapps"
                | "wpsystem"
                | "config.msi"
                | "msocache"
                | "onedrivetemp"
        )
    } else {
        if low.starts_with('.') {
            return true;
        }
        matches!(
            low.as_str(),
            "system"
                | "library"
                | "private"
                | "usr"
                | "bin"
                | "sbin"
                | "cores"
                | "opt"
                | "etc"
                | "var"
                | "backups.backupdb"
                | "proc"
                | "sys"
                | "dev"
        )
    }
}

/// Finds top `max_results` large files >= `min_bytes`.
/// Uses `tree_opt` fast oversample path when available (never holds pointer to `ScanHandle`).
pub fn find_large_files(
    tree_opt: Option<Arc<RwLock<Option<ScanTree>>>>,
    min_bytes: u64,
    max_results: usize,
    progress: &CareProgressTracker,
) -> Vec<LargeFileEntry> {
    let min = min_bytes.max(MIN_ALLOWED_BYTES);
    let cap = max_results.clamp(1, 1000);

    let results = if let Some(tree_arc) = tree_opt {
        if let Ok(guard) = tree_arc.read() {
            if let Some(tree) = guard.as_ref() {
                query_from_tree(tree, min, cap, progress)
            } else {
                drop(guard);
                walk_large_files(min, cap, progress)
            }
        } else {
            walk_large_files(min, cap, progress)
        }
    } else {
        walk_large_files(min, cap, progress)
    };

    if !progress.is_cancelled() {
        if let Ok(mut cache) = care_cache().write() {
            cache.large_files = results
                .iter()
                .take(60)
                .map(|f| CachedLargeFile {
                    path: f.path.clone(),
                    size: f.size,
                    modified_ms: f.modified_ms,
                })
                .collect();
        }
    }

    progress.update("Done", results.len() as u64, results.len() as u64, None, true);
    results
}

fn query_from_tree(
    tree: &ScanTree,
    min_bytes: u64,
    max_results: usize,
    progress: &CareProgressTracker,
) -> Vec<LargeFileEntry> {
    progress.update("Scanning index", 0, 0, None, true);
    let oversample_min = min_bytes / 2;
    let oversample_cap = max_results.saturating_mul(2);
    let mut heap: BinaryHeap<Reverse<(u64, u32)>> = BinaryHeap::with_capacity(oversample_cap + 1);

    let count = tree.total_node_count();
    for id in 1..count {
        if id & 0xFFFF == 0 && progress.is_cancelled() {
            return Vec::new();
        }
        let nid = id as u32;
        let flags = tree.node_flags(nid);
        if (flags & (FLAG_DIR | FLAG_DELETED | FLAG_VIRTUAL)) != 0 {
            continue;
        }
        let alloc = tree.node_size(nid);
        if alloc < oversample_min {
            continue;
        }
        let entry = Reverse((alloc, nid));
        if heap.len() < oversample_cap {
            heap.push(entry);
        } else if let Some(&Reverse((smallest, _))) = heap.peek() {
            if alloc > smallest {
                heap.pop();
                heap.push(entry);
            }
        }
    }

    let home = home_dir();
    let skip_exact = skip_exact_dirs(&home);
    let mut verified: Vec<LargeFileEntry> = Vec::with_capacity(max_results);
    let mut path_bytes = Vec::with_capacity(512);

    for Reverse((_, nid)) in heap.into_vec() {
        if progress.is_cancelled() {
            break;
        }
        path_bytes.clear();
        tree.reconstruct_path(nid, &mut path_bytes);
        if path_bytes.is_empty() {
            continue;
        }
        let path_str = String::from_utf8_lossy(&path_bytes).into_owned();
        let p = Path::new(&path_str);
        if skip_exact.iter().any(|s| same_path(s, p) || is_inside(s, p)) {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(p) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() {
            continue;
        }
        let logical = meta.len();
        if logical < min_bytes {
            continue;
        }
        let name = p
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_system_file_name(&name) {
            continue;
        }
        let kind = classify_kind(&name);
        verified.push(LargeFileEntry {
            path: path_str,
            name,
            size: logical,
            modified_ms: mtime_ms(&meta),
            accessed_ms: atime_ms(&meta),
            kind,
        });
    }

    verified.sort_by_key(|b| Reverse(b.size));
    verified.truncate(max_results);
    verified
}

fn skip_exact_dirs(home: &Path) -> Vec<PathBuf> {
    vec![
        local_app_data().join("Temp"),
        std::env::temp_dir(),
        home.join("Library/Caches"),
        home.join(".Trash"),
        home.join(".cache"),
    ]
}

fn serialize_large_files_json(list: &[LargeFileEntry]) -> String {
    let mut w = crate::json::JsonWriter::with_capacity(list.len() * 140 + 16);
    w.begin_array();
    for f in list {
        w.begin_object()
            .kv_str("path", &f.path)
            .kv_str("name", &f.name)
            .kv_u64("size", f.size)
            .kv_u64("modified", f.modified_ms)
            .kv_u64("accessed", f.accessed_ms)
            .kv_str("kind", f.kind)
            .end_object();
    }
    w.end_array();
    w.finish()
}

fn walk_large_files(
    min_bytes: u64,
    max_results: usize,
    progress: &CareProgressTracker,
) -> Vec<LargeFileEntry> {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    let home = home_dir();
    let app_data = if cfg!(target_os = "macos") {
        home.join("Library")
    } else {
        home.join("AppData")
    };
    let skip_exact = skip_exact_dirs(&home);
    let oversample_min = min_bytes / 2;

    type HeapItem = (u64, String, String, u64, u64);
    let heap: Mutex<BinaryHeap<Reverse<HeapItem>>> =
        Mutex::new(BinaryHeap::with_capacity(max_results + 1));
    let last_publish: Mutex<(Instant, bool)> =
        Mutex::new((Instant::now() - Duration::from_secs(1), false));
    let seen_counter = Arc::new(AtomicUsize::new(0));
    let cancel = AtomicBool::new(progress.is_cancelled());

    let push_candidate = |parent: &[u8], entry: &crate::platform::DirEntry<'_>, is_drive: bool, depth: u32| {
        if progress.is_cancelled() {
            cancel.store(true, Ordering::Release);
            return;
        }
        let n = seen_counter.load(Ordering::Relaxed);
        if n.is_multiple_of(4096) {
            let p_str = String::from_utf8_lossy(parent);
            progress.update(
                if is_drive { "Looking on drives" } else { "Looking for large files" },
                n as u64,
                0,
                Some(&display_path(Path::new(p_str.as_ref()))),
                false,
            );
        }
        // Skip macOS iCloud dataless placeholders (`alloc_bytes == 0`) and files well below threshold.
        if entry.alloc_bytes == 0 || entry.alloc_bytes < oversample_min {
            return;
        }
        let name = String::from_utf8_lossy(entry.name).into_owned();
        if is_drive && depth == 0 && is_system_file_name(&name) {
            return;
        }
        if is_system_file_name(&name) {
            return;
        }
        let full_bytes = crate::platform::join_child_path(parent, entry.name);
        let p = PathBuf::from(String::from_utf8_lossy(&full_bytes).into_owned());
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            return;
        };
        if !meta.is_file() || meta.file_type().is_symlink() || crate::env::is_cloud_placeholder(&meta) {
            return;
        }
        let sz = meta.len();
        if sz < min_bytes {
            return;
        }
        let ps = p.to_string_lossy().into_owned();
        let mut changed = false;
        if let Ok(mut h) = heap.lock() {
            if h.len() < max_results {
                h.push(Reverse((sz, ps, name, mtime_ms(&meta), atime_ms(&meta))));
                changed = true;
            } else if let Some(&Reverse((smallest, ..))) = h.peek() {
                if sz > smallest {
                    h.pop();
                    h.push(Reverse((sz, ps, name, mtime_ms(&meta), atime_ms(&meta))));
                    changed = true;
                }
            }
        }
        if changed {
            let should_emit = if let Ok(mut lp) = last_publish.lock() {
                lp.1 = true;
                if lp.0.elapsed() >= Duration::from_millis(250) {
                    lp.0 = Instant::now();
                    lp.1 = false;
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if should_emit {
                if let Ok(h) = heap.lock() {
                    let mut snap: Vec<LargeFileEntry> = h
                        .iter()
                        .map(|Reverse((size, path, name, modified_ms, accessed_ms))| LargeFileEntry {
                            kind: classify_kind(name),
                            path: path.clone(),
                            name: name.clone(),
                            size: *size,
                            modified_ms: *modified_ms,
                            accessed_ms: *accessed_ms,
                        })
                        .collect();
                    snap.sort_by_key(|b| Reverse(b.size));
                    progress.set_partial_json(serialize_large_files_json(&snap));
                }
            }
        }
    };

    // Home walk (parallel zero-arena kernel walker)
    progress.update("Looking for large files", 0, 0, None, true);
    let home_opts = crate::fast_walk::FastWalkOpts {
        max_entries: Some(MAX_ENTRIES_PER_ROOT),
        same_device_only: false,
        skip_virtual: true,
        seen_counter: Some(Arc::clone(&seen_counter)),
        ..Default::default()
    };
    crate::fast_walk::fast_walk_roots(
        std::slice::from_ref(&home),
        home_opts,
        &cancel,
        |child_bytes, name_bytes, _depth| {
            if progress.is_cancelled() {
                cancel.store(true, Ordering::Release);
                return false;
            }
            let p = Path::new(std::str::from_utf8(child_bytes).unwrap_or(""));
            if skip_exact.iter().any(|s| same_path(s, p)) {
                return false;
            }
            let name = String::from_utf8_lossy(name_bytes);
            if is_cache_dir_name(&name) && is_inside(&app_data, p) {
                return false;
            }
            true
        },
        |parent, entry, depth| push_candidate(parent, entry, false, depth),
    );

    // Fixed data drives (same-device guard enabled)
    let drives = data_drive_mounts();
    if !drives.is_empty() && !progress.is_cancelled() {
        let drive_opts = crate::fast_walk::FastWalkOpts {
            max_entries: Some(TOTAL_ENTRIES_CAP),
            same_device_only: true,
            skip_virtual: true,
            seen_counter: Some(Arc::clone(&seen_counter)),
            ..Default::default()
        };
        crate::fast_walk::fast_walk_roots(
            &drives,
            drive_opts,
            &cancel,
            |child_bytes, name_bytes, depth| {
                if progress.is_cancelled() {
                    cancel.store(true, Ordering::Release);
                    return false;
                }
                let p = Path::new(std::str::from_utf8(child_bytes).unwrap_or(""));
                if same_path(&home, p) || is_inside(&home, p) {
                    return false;
                }
                if depth == 1 {
                    let name = String::from_utf8_lossy(name_bytes);
                    if is_drive_skip_top(&name) {
                        return false;
                    }
                }
                true
            },
            |parent, entry, depth| push_candidate(parent, entry, true, depth),
        );
    }

    let mut out: Vec<LargeFileEntry> = heap
        .into_inner()
        .unwrap_or_default()
        .into_vec()
        .into_iter()
        .map(|Reverse((size, path, name, modified_ms, accessed_ms))| LargeFileEntry {
            kind: classify_kind(&name),
            path,
            name,
            size,
            modified_ms,
            accessed_ms,
        })
        .collect();
    out.sort_by_key(|b| Reverse(b.size));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_extensions_case_insensitively() {
        assert_eq!(classify_kind("MOVIE.MP4"), "video");
        assert_eq!(classify_kind("backup.tar.gz"), "archive");
        assert_eq!(classify_kind("Installer.DMG"), "disk-image");
        assert_eq!(classify_kind("setup.exe"), "installer");
        assert_eq!(classify_kind("track.flac"), "audio");
        assert_eq!(classify_kind("shot.HEIC"), "photo");
        assert_eq!(classify_kind("report.pdf"), "document");
        assert_eq!(classify_kind("blob.xyz"), "other");
    }
}
