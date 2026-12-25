//! Headless 100% offline CLI for DiamondDisk (`diamonddisk-cli`).
//! Dry-run by default on all cleanup operations; zero network dependencies.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use scanner_core::care_task::CareProgressTracker;
use scanner_core::cleaner::{
    clean_junk, read_history_json, remove_purge_artifacts, scan_installers, scan_junk,
    scan_purge_artifacts, trash_installers,
};
use scanner_core::json::JsonWriter;
use scanner_core::platform::list_volumes;

fn print_usage() {
    println!(
        "diamonddisk-cli — offline disk analyzer & care CLI\n\
         Usage:\n\
           diamonddisk-cli volumes [--json]\n\
           diamonddisk-cli scan <path> [--json]\n\
           diamonddisk-cli clean [--dry-run] [--yes] [--json]\n\
           diamonddisk-cli purge [path...] [--dry-run] [--yes] [--json]\n\
           diamonddisk-cli installers [--dry-run] [--yes] [--json]\n\
           diamonddisk-cli history [--limit N] [--json]"
    );
}

fn new_progress() -> CareProgressTracker {
    CareProgressTracker::new(Arc::new(AtomicBool::new(false)))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        print_usage();
        return;
    }
    let json_mode = args.iter().any(|a| a == "--json");
    let confirmed_yes = args.iter().any(|a| a == "--yes");
    let cmd = args[0].as_str();

    match cmd {
        "volumes" => {
            let vols = list_volumes();
            if json_mode {
                let mut w = JsonWriter::with_capacity(512);
                w.begin_array();
                for v in vols {
                    w.begin_object()
                        .kv_str("mountPath", &v.mount_path)
                        .kv_str("displayName", &v.display_name)
                        .kv_str("filesystem", &v.filesystem)
                        .kv_u64("totalBytes", v.total_bytes)
                        .kv_u64("usedBytes", v.used_bytes)
                        .kv_u64("freeBytes", v.free_bytes)
                        .end_object();
                }
                w.end_array();
                println!("{}", w.finish());
            } else {
                for v in vols {
                    let free_gb = v.free_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                    println!("{} ({}) — {:.1} GB free", v.display_name, v.mount_path, free_gb);
                }
            }
        }
        "scan" => {
            let target = args.get(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
            let prog = new_progress();
            if !target.exists() {
                if json_mode {
                    println!("{{\"scan_status\":\"unavailable\",\"total_bytes\":0,\"entries\":[]}}");
                } else {
                    eprintln!("Path does not exist: {}", target.display());
                }
                std::process::exit(1);
            }
            let cancel = AtomicBool::new(false);
            let stats = scanner_core::fast_walk::fast_dir_stats(&target, &cancel, 2_000_000);
            let status = if stats.permission_denied {
                "partial"
            } else {
                "complete"
            };
            let _ = prog;
            if json_mode {
                let mut w = JsonWriter::with_capacity(512);
                w.begin_object()
                    .kv_str("path", &target.to_string_lossy())
                    .kv_str("scan_status", status)
                    .kv_u64("total_bytes", stats.alloc_bytes)
                    .kv_bool("permission_denied", stats.permission_denied)
                    .key("bloat_summary")
                    .begin_array()
                    .end_array()
                    .end_object();
                println!("{}", w.finish());
            } else {
                let mb = stats.alloc_bytes as f64 / (1024.0 * 1024.0);
                println!("{} — {:.1} MB ({status})", target.display(), mb);
            }
        }
        "clean" => {
            let prog = new_progress();
            let cats = scan_junk(&prog);
            if confirmed_yes {
                let safe_ids: Vec<String> = cats.iter().filter(|c| c.safe).map(|c| c.id.clone()).collect();
                match clean_junk(&safe_ids, None, &prog) {
                    Ok(res) => {
                        if json_mode {
                            let mut w = JsonWriter::new();
                            w.begin_object()
                                .kv_bool("dryRun", false)
                                .kv_u64("freedBytes", res.freed)
                                .kv_u64("removedCount", res.removed)
                                .kv_u64("failedCount", res.failed)
                                .end_object();
                            println!("{}", w.finish());
                        } else {
                            println!("Cleaned {} item(s), freed {} bytes.", res.removed, res.freed);
                        }
                    }
                    Err(e) => {
                        eprintln!("Cleanup aborted: {e}");
                        std::process::exit(1);
                    }
                }
            } else if json_mode {
                let mut w = JsonWriter::with_capacity(512);
                w.begin_object().kv_bool("dryRun", true).key("categories").begin_array();
                for c in cats {
                    w.begin_object()
                        .kv_str("id", &c.id)
                        .kv_str("name", &c.name)
                        .kv_u64("size", c.size)
                        .kv_bool("safe", c.safe)
                        .end_object();
                }
                w.end_array().end_object();
                println!("{}", w.finish());
            } else {
                println!("Dry-run preview (pass --yes to clean safe categories):");
                for c in cats {
                    let mb = c.size as f64 / (1024.0 * 1024.0);
                    let tag = if c.safe { "safe" } else { "review" };
                    println!("  [{}] {} — {:.1} MB", tag, c.name, mb);
                }
            }
        }
        "purge" => {
            let roots: Vec<PathBuf> = args[1..]
                .iter()
                .filter(|a| !a.starts_with('-'))
                .map(PathBuf::from)
                .collect();
            let prog = new_progress();
            let res = scan_purge_artifacts(if roots.is_empty() { None } else { Some(&roots) }, &prog);
            if confirmed_yes {
                let selected: Vec<String> = res
                    .items
                    .iter()
                    .filter(|i| i.selected_by_default)
                    .map(|i| i.path.clone())
                    .collect();
                match remove_purge_artifacts(&selected, &prog) {
                    Ok((freed, removed, failed)) => {
                        println!("Purged {removed} artifact(s), freed {freed} bytes ({failed} failed).");
                    }
                    Err(e) => {
                        eprintln!("Purge aborted: {e}");
                        std::process::exit(1);
                    }
                }
            } else if json_mode {
                let mut w = JsonWriter::with_capacity(512);
                w.begin_object()
                    .kv_bool("dryRun", true)
                    .kv_u64("totalBytes", res.total_bytes)
                    .key("items")
                    .begin_array();
                for i in res.items {
                    w.begin_object()
                        .kv_str("path", &i.path)
                        .kv_str("kind", i.kind)
                        .kv_u64("size", i.size)
                        .kv_bool("recent", i.recent)
                        .end_object();
                }
                w.end_array().end_object();
                println!("{}", w.finish());
            } else {
                println!("Dry-run project artifact preview ({} item(s)):", res.items.len());
                for i in res.items {
                    let mb = i.size as f64 / (1024.0 * 1024.0);
                    let age = if i.recent { "recent" } else { "stale" };
                    println!("  [{} | {}] {} — {:.1} MB", i.kind, age, i.path, mb);
                }
            }
        }
        "installers" => {
            let prog = new_progress();
            let items = scan_installers(&prog);
            if confirmed_yes {
                let paths: Vec<String> = items
                    .iter()
                    .filter(|i| i.selected_by_default)
                    .map(|i| i.path.clone())
                    .collect();
                match trash_installers(&paths, None, &prog) {
                    Ok((freed, removed, failed)) => {
                        println!("Processed {removed} installer(s) ({freed} bytes, {failed} failed).");
                    }
                    Err(e) => {
                        eprintln!("Installers cleanup aborted: {e}");
                        std::process::exit(1);
                    }
                }
            } else if json_mode {
                let mut w = JsonWriter::with_capacity(512);
                w.begin_object().kv_bool("dryRun", true).key("items").begin_array();
                for i in items {
                    w.begin_object()
                        .kv_str("name", &i.name)
                        .kv_str("path", &i.path)
                        .kv_str("source", &i.source)
                        .kv_u64("size", i.size)
                        .end_object();
                }
                w.end_array().end_object();
                println!("{}", w.finish());
            } else {
                println!("Dry-run installers preview ({} item(s)):", items.len());
                for i in items {
                    let mb = i.size as f64 / (1024.0 * 1024.0);
                    println!("  [{}] {} — {:.1} MB", i.source, i.name, mb);
                }
            }
        }
        "history" => {
            let limit = args
                .windows(2)
                .find(|w| w[0] == "--limit")
                .and_then(|w| w[1].parse::<usize>().ok())
                .unwrap_or(50);
            println!("{}", read_history_json(limit));
        }
        _ => {
            eprintln!("Unknown command: {cmd}");
            print_usage();
            std::process::exit(2);
        }
    }
}
