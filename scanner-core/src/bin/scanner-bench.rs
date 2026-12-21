//! CLI benchmark harness for `scanner_core`.

use rustc_hash::FxHashSet;
use scanner_core::pool::run_scan;
use scanner_core::progress::{volume_used_bytes_if_mount_point, ProgressCounters};
use scanner_core::tree::ScanTree;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

fn peak_rss_bytes() -> u64 {
    #[cfg(unix)]
    {
        let mut ru = unsafe { std::mem::zeroed::<libc::rusage>() };
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) } == 0 {
            // On macOS, ru_maxrss is reported in bytes.
            ru.ru_maxrss as u64
        } else {
            0
        }
    }
    #[cfg(not(unix))]
    {
        0
    }
}

fn current_rss_bytes() -> u64 {
    #[cfg(target_os = "macos")]
    {
        #[repr(C)]
        #[derive(Default)]
        struct TimeValue {
            seconds: i32,
            microseconds: i32,
        }
        #[repr(C)]
        #[derive(Default)]
        struct MachTaskBasicInfo {
            virtual_size: u64,
            resident_size: u64,
            resident_size_max: u64,
            user_time: TimeValue,
            system_time: TimeValue,
            policy: i32,
            suspend_count: i32,
        }
        extern "C" {
            fn mach_task_self() -> u32;
            fn task_info(task: u32, flavor: u32, info: *mut MachTaskBasicInfo, count: *mut u32) -> i32;
        }
        let mut info = MachTaskBasicInfo::default();
        let mut count = (std::mem::size_of::<MachTaskBasicInfo>() / 4) as u32;
        // MACH_TASK_BASIC_INFO = 20
        let rc = unsafe { task_info(mach_task_self(), 20, &mut info, &mut count) };
        if rc == 0 {
            info.resident_size
        } else {
            0
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        peak_rss_bytes()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut target_path = String::from(".");
    let mut threads: u8 = 0;
    let mut excludes = FxHashSet::default();
    let mut json = false;
    let mut print_rss = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--path" if i + 1 < args.len() => {
                target_path = args[i + 1].clone();
                i += 2;
            }
            "--threads" if i + 1 < args.len() => {
                threads = args[i + 1].parse().unwrap_or(0);
                i += 2;
            }
            "--exclude" if i + 1 < args.len() => {
                excludes.insert(args[i + 1].as_bytes().to_vec());
                i += 2;
            }
            "--print-rss" => {
                print_rss = true;
                i += 1;
            }
            "--json" => {
                json = true;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    let vol_used = volume_used_bytes_if_mount_point(target_path.as_bytes());
    let progress = Arc::new(ProgressCounters::new(vol_used));
    let cancel = Arc::new(AtomicBool::new(false));

    let t0 = Instant::now();
    let (arenas, state) = run_scan(
        vec![target_path.as_bytes().to_vec()],
        excludes,
        threads,
        Arc::clone(&progress),
        cancel,
    );
    let rss_pre_merge = current_rss_bytes();
    let tree = ScanTree::merge(arenas, vol_used);
    let rss_post_merge = current_rss_bytes();
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let files = progress.files_scanned.load(Ordering::Relaxed);
    let bytes = tree.node(0).map(|n| n.size_bytes).unwrap_or(0);
    let denied = progress.permission_denied_count.load(Ordering::Relaxed);
    let nodes = tree.total_node_count();
    let files_per_sec = if elapsed_ms > 0.0 {
        (files as f64) / (elapsed_ms / 1000.0)
    } else {
        0.0
    };
    let rss = peak_rss_bytes();
    let mem = tree.memory_breakdown();
    let per_m = if nodes > 0 {
        mem.total_bytes as f64 / (nodes as f64 / 1_000_000.0) / (1024.0 * 1024.0)
    } else {
        0.0
    };
    if print_rss {
        eprintln!(
            "columns(bytes): size_lo={} large_sizes={} parent={} name_ref={} name_len={} flags={} dirs={} names_compressed={} names_offsets={} total={} ({:.1} MB per 1M nodes)",
            mem.size_lo_bytes, mem.large_sizes_bytes, mem.parent_bytes, mem.name_ref_bytes,
            mem.name_len_bytes, mem.flags_bytes, mem.dirs_bytes, mem.names_compressed_bytes,
            mem.names_offsets_bytes, mem.total_bytes, per_m
        );
    }
    let (rss_pre, rss_post, rss_freed) = if print_rss {
        drop(tree);
        scanner_core::tree::release_unused_memory();
        (rss_pre_merge, rss_post_merge, current_rss_bytes())
    } else {
        (0, 0, 0)
    };

    if json {
        println!(
            "{{\"path\":\"{}\",\"state\":{:?},\"elapsed_ms\":{:.2},\"files\":{},\"nodes\":{},\"files_per_sec\":{:.0},\"allocated_bytes\":{},\"denied_count\":{},\"peak_rss_bytes\":{},\"rss_pre_merge\":{},\"rss_post_merge\":{},\"rss_post_free\":{},\"tree_bytes\":{}}}",
            target_path.replace('"', "\\\""),
            format!("{:?}", state),
            elapsed_ms,
            files,
            nodes,
            files_per_sec,
            bytes,
            denied,
            rss,
            rss_pre,
            rss_post,
            rss_freed,
            mem.total_bytes
        );
    } else {
        println!(
            "Scanned {} ({:?}) in {:.2} ms | {} files ({:.0}/s) | {} bytes | {} denied | peak RSS {:.2} MB",
            target_path,
            state,
            elapsed_ms,
            files,
            files_per_sec,
            bytes,
            denied,
            rss as f64 / (1024.0 * 1024.0)
        );
    }
}
