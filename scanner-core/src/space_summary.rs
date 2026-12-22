//! Lightweight 2-level Space Map summary backing Smart Scan's Bubble preview
//! and cold-launch Space Map without allocating a full multi-million-node `ScanTree`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, RwLock};

use crate::care_task::{care_cache, CachedSpaceEntry, CareProgressTracker};
use crate::cleaner::rules::reclaimable_bytes_for_path;
use crate::env::{display_path, home_dir, same_path};
use crate::node::FLAG_DIR;
use crate::platform::list_volumes;
use crate::tree::ScanTree;

const MAX_CHILDREN: usize = 12;
const MAX_ENTRIES: usize = 2_000_000;
const LOOSE_FILE_MIN: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct SpaceBubble {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub kind: &'static str, // "folder" | "file" | "other"
    pub icon: &'static str,
    pub reclaimable: u64,
}

#[derive(Clone, Debug)]
pub struct SpaceSummary {
    pub name: String,
    pub path: String,
    pub total_size: u64,
    pub reclaimable: u64,
    pub children: Vec<SpaceBubble>,
}

fn icon_for(name: &str, is_dir: bool) -> &'static str {
    if !is_dir {
        return "file";
    }
    match name.to_ascii_lowercase().as_str() {
        "documents" => "doc",
        "downloads" => "down",
        "pictures" => "photo",
        "videos" | "movies" => "video",
        "music" => "music",
        "appdata" | "library" => "layers",
        "applications" => "apps",
        "code" | "dev" | "development" | "projects" | "git" | "github" | "src" | "source" | "workspace" => "code",
        "games" | "steam" | "steamlibrary" | "epic games" | "xboxgames" => "game",
        n if n.starts_with("onedrive") || n == "dropbox" || n == "google drive" || n == "icloud drive" => "cloud",
        _ => "folder",
    }
}

fn should_skip_top(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    if cfg!(windows) {
        matches!(low.as_str(), "$recycle.bin" | "system volume information" | "documents and settings")
    } else {
        matches!(
            low.as_str(),
            ".trashes" | ".spotlight-v100" | ".fseventsd" | ".documentrevisions-v100" | ".temporaryitems" | ".vol" | ".mobilebackups" | "volumes" | "dev" | "home" | "net" | "network" | "proc" | "sys"
        )
    }
}

pub fn build_space_summary(
    tree_opt: Option<Arc<RwLock<Option<ScanTree>>>>,
    root_override: Option<&Path>,
    progress: &CareProgressTracker,
) -> SpaceSummary {
    let home = home_dir();
    let root = root_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home.clone());
    let is_home = same_path(&root, &home);

    let cached_junk_roots = care_cache()
        .read()
        .map(|c| c.junk_roots.clone())
        .unwrap_or_default();

    let mut summary = if let Some(tree_arc) = tree_opt {
        if let Ok(mut guard) = tree_arc.write() {
            if let Some(tree) = guard.as_mut() {
                if let Some(s) = from_tree(tree, &root, is_home, &cached_junk_roots) {
                    s
                } else {
                    drop(guard);
                    walk_summary(&root, is_home, &cached_junk_roots, progress)
                }
            } else {
                drop(guard);
                walk_summary(&root, is_home, &cached_junk_roots, progress)
            }
        } else {
            walk_summary(&root, is_home, &cached_junk_roots, progress)
        }
    } else {
        walk_summary(&root, is_home, &cached_junk_roots, progress)
    };

    // Add remainder bubble ("System & apps" / "Hidden & reserved") when root matches a mounted volume or home.
    if let Some(vol) = list_volumes().into_iter().find(|v| {
        let mp = Path::new(&v.mount_path);
        same_path(&root, mp) || (is_home && same_path(mp, Path::new("/")))
    }) {
        let measured: u64 = summary.children.iter().map(|c| c.size).sum();
        if vol.used_bytes > measured {
            let rem = vol.used_bytes - measured;
            summary.children.push(SpaceBubble {
                name: if is_home { "System & apps" } else { "System & hidden" }.to_string(),
                path: vol.mount_path,
                size: rem,
                kind: "other",
                icon: "chip",
                reclaimable: 0,
            });
            summary.total_size = summary.total_size.saturating_add(rem);
        }
    }

    summary.children.sort_by_key(|b| std::cmp::Reverse(b.size));

    if !progress.is_cancelled() {
        if let Ok(mut cache) = care_cache().write() {
            cache.space_entries = summary
                .children
                .iter()
                .take(20)
                .map(|c| CachedSpaceEntry {
                    name: c.name.clone(),
                    size: c.size,
                })
                .collect();
        }
    }

    progress.update("Done", 1, 1, None, true);
    summary
}

fn from_tree(
    tree: &mut ScanTree,
    root: &Path,
    is_home: bool,
    junk_roots: &[crate::care_task::CachedJunkRoot],
) -> Option<SpaceSummary> {
    let root_id = if tree.get_child_count(0, true) == 1 {
        let (ids, _) = tree.get_children_page(0, 0, 1, true);
        ids.first().copied().unwrap_or(0)
    } else {
        0
    };

    // Only reuse the tree if its root actually matches the requested `root` path.
    let mut tree_root_buf = Vec::with_capacity(256);
    tree.reconstruct_path(root_id, &mut tree_root_buf);
    let tree_root_str = String::from_utf8_lossy(&tree_root_buf);
    if tree_root_str.is_empty() || !same_path(Path::new(tree_root_str.as_ref()), root) {
        return None;
    }

    let (ids, _) = tree.get_children_page(root_id, 0, 256, true);
    let mut path_buf = Vec::with_capacity(512);
    let mut buckets: Vec<SpaceBubble> = Vec::new();
    for nid in ids {
        let size = tree.node_size(nid);
        if size == 0 {
            continue;
        }
        let flags = tree.node_flags(nid);
        let name_bytes = tree.node_name(nid);
        let name = String::from_utf8_lossy(&name_bytes).into_owned();
        path_buf.clear();
        tree.reconstruct_path(nid, &mut path_buf);
        let path = String::from_utf8_lossy(&path_buf).into_owned();
        let is_dir = (flags & FLAG_DIR) != 0;
        let reclaimable = reclaimable_bytes_for_path(Path::new(&path), junk_roots);
        buckets.push(SpaceBubble {
            icon: icon_for(&name, is_dir),
            kind: if is_dir { "folder" } else { "file" },
            name,
            path,
            size,
            reclaimable,
        });
    }

    Some(finalize_buckets(root, is_home, buckets))
}

fn walk_summary(
    root: &Path,
    is_home: bool,
    junk_roots: &[crate::care_task::CachedJunkRoot],
    progress: &CareProgressTracker,
) -> SpaceSummary {
    let mut buckets: HashMap<String, (u64, bool)> = HashMap::new();
    let mut budget = MAX_ENTRIES;

    let Ok(rd) = std::fs::read_dir(root) else {
        return SpaceSummary {
            name: if is_home { "Home".into() } else { display_path(root) },
            path: root.to_string_lossy().into_owned(),
            total_size: 0,
            reclaimable: 0,
            children: Vec::new(),
        };
    };

    let entries: Vec<_> = rd.flatten().collect();
    let total = entries.len() as u64;
    for (idx, entry) in entries.into_iter().enumerate() {
        if progress.is_cancelled() || budget == 0 {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_home && should_skip_top(&name) {
            continue;
        }
        #[cfg(target_os = "macos")]
        if !is_home && name == "Volumes" {
            continue;
        }
        let p = entry.path();
        progress.update(&format!("Measuring {name}"), idx as u64, total, Some(&display_path(&p)), false);
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            buckets.insert(name, (meta.len(), false));
        } else if meta.is_dir() {
            let (sz, used) = dir_bytes(&p, budget, progress);
            budget = budget.saturating_sub(used);
            if sz > 0 {
                buckets.insert(name, (sz, true));
            }
        }
    }

    let mut loose_bytes = 0u64;
    let mut items: Vec<SpaceBubble> = Vec::new();
    for (name, (size, is_dir)) in buckets {
        if !is_dir && size < LOOSE_FILE_MIN {
            loose_bytes = loose_bytes.saturating_add(size);
            continue;
        }
        let path = root.join(&name);
        let reclaimable = reclaimable_bytes_for_path(&path, junk_roots);
        items.push(SpaceBubble {
            icon: icon_for(&name, is_dir),
            kind: if is_dir { "folder" } else { "file" },
            name,
            path: path.to_string_lossy().into_owned(),
            size,
            reclaimable,
        });
    }
    if loose_bytes > 0 {
        items.push(SpaceBubble {
            name: "Loose files".to_string(),
            path: root.to_string_lossy().into_owned(),
            size: loose_bytes,
            kind: "file",
            icon: "file",
            reclaimable: 0,
        });
    }

    finalize_buckets(root, is_home, items)
}

fn dir_bytes(root: &Path, budget: usize, progress: &CareProgressTracker) -> (u64, usize) {
    let cancel = std::sync::atomic::AtomicBool::new(progress.is_cancelled());
    let stats = crate::fast_walk::fast_dir_stats_filtered(root, &cancel, budget, |child, name, _| {
        if progress.is_cancelled() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
            return false;
        }
        #[cfg(target_os = "macos")]
        {
            if child == b"/System/Volumes" || (name == b"Volumes" && root == Path::new("/")) {
                return false;
            }
        }
        let _ = (child, name);
        true
    });
    (stats.alloc_bytes, stats.file_count as usize)
}

fn finalize_buckets(root: &Path, is_home: bool, mut items: Vec<SpaceBubble>) -> SpaceSummary {
    items.sort_by_key(|b| std::cmp::Reverse(b.size));
    let mut shown: Vec<SpaceBubble> = items.iter().take(MAX_CHILDREN).cloned().collect();
    if items.len() > MAX_CHILDREN {
        let rest = &items[MAX_CHILDREN..];
        shown.push(SpaceBubble {
            name: format!("{} more items", rest.len()),
            path: root.to_string_lossy().into_owned(),
            size: rest.iter().map(|i| i.size).sum(),
            kind: "other",
            icon: "more",
            reclaimable: rest.iter().map(|i| i.reclaimable).sum(),
        });
    }
    let total_size = shown.iter().map(|c| c.size).sum();
    let reclaimable = shown.iter().map(|c| c.reclaimable).sum();
    let label = if is_home {
        "Home".to_string()
    } else {
        root.file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| root.to_string_lossy().into_owned())
    };
    SpaceSummary {
        name: label,
        path: root.to_string_lossy().into_owned(),
        total_size,
        reclaimable,
        children: shown,
    }
}
