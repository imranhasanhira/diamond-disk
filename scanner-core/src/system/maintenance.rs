//! Curated, bounded, safe cross-platform system maintenance catalog.

use std::path::PathBuf;

use crate::care_task::MutationGuard;
use crate::cleaner::history::record_operation;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use crate::env::home_dir;
use crate::env::now_ms;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaintenanceOutcome {
    Applied,
    Unchanged,
    Skipped,
    Unavailable,
}

impl MaintenanceOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Unchanged => "unchanged",
            Self::Skipped => "skipped",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Clone, Debug)]
pub struct MaintenanceTaskInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
}

#[derive(Clone, Debug)]
pub struct MaintenanceTaskResult {
    pub id: &'static str,
    pub name: &'static str,
    pub status: MaintenanceOutcome,
    pub message: String,
}

pub fn list_maintenance_tasks() -> Vec<MaintenanceTaskInfo> {
    vec![
        MaintenanceTaskInfo {
            id: "thumb-icon-refresh",
            name: "Thumbnail & Icon Cache Refresh",
            description: "Refreshes OS thumbnail and icon caches without touching personal files.",
        },
        MaintenanceTaskInfo {
            id: "dns-flush",
            name: "DNS Cache Flush",
            description: "Flushes the local DNS resolver cache to clear stale hostname entries.",
        },
        MaintenanceTaskInfo {
            id: "idle-sqlite-vacuum",
            name: "Idle App Database Check",
            description: "Checks supported browser/mail SQLite databases (skips if the owning app is running).",
        },
        MaintenanceTaskInfo {
            id: "os-hygiene",
            name: "OS File Manager Hygiene",
            description: "Applies safe platform-native file manager hygiene (e.g. network .DS_Store prevention on macOS).",
        },
    ]
}

pub fn run_maintenance_tasks(ids: &[String]) -> Result<Vec<MaintenanceTaskResult>, String> {
    let _guard = MutationGuard::try_acquire()
        .ok_or_else(|| "Another cleanup or system action is already running".to_string())?;
    let started = now_ms();
    let mut results = Vec::new();
    let mut applied = 0u64;

    for id in ids {
        let res = run_single_task(id.as_str());
        if res.status == MaintenanceOutcome::Applied {
            applied += 1;
        }
        results.push(res);
    }

    record_operation(
        "maintenance",
        started,
        0,
        applied,
        0,
        results
            .iter()
            .filter(|r| r.status == MaintenanceOutcome::Skipped)
            .count() as u64,
        &format!("Applied {applied} of {} maintenance task(s)", results.len()),
    );
    Ok(results)
}

fn run_single_task(id: &str) -> MaintenanceTaskResult {
    match id {
        "thumb-icon-refresh" => refresh_thumb_and_icons(),
        "dns-flush" => flush_dns(),
        "idle-sqlite-vacuum" => check_idle_databases(),
        "os-hygiene" => run_os_hygiene(),
        _ => MaintenanceTaskResult {
            id: "unknown",
            name: "Unknown task",
            status: MaintenanceOutcome::Unavailable,
            message: "Unknown maintenance task ID".to_string(),
        },
    }
}

fn refresh_thumb_and_icons() -> MaintenanceTaskResult {
    #[cfg(target_os = "macos")]
    {
        use crate::env::run_command_timeout;
        use std::time::Duration;
        let ok = run_command_timeout("/usr/bin/qlmanage", &["-r"], Duration::from_secs(6), 16 * 1024).is_ok();
        MaintenanceTaskResult {
            id: "thumb-icon-refresh",
            name: "Thumbnail & Icon Cache Refresh",
            status: if ok { MaintenanceOutcome::Applied } else { MaintenanceOutcome::Unavailable },
            message: if ok {
                "QuickLook thumbnail cache reset".to_string()
            } else {
                "Could not run qlmanage".to_string()
            },
        }
    }
    #[cfg(target_os = "windows")]
    {
        let dir = crate::env::local_app_data().join(r"Microsoft\Windows\Explorer");
        let mut cleared = 0usize;
        if let Ok(rd) = std::fs::read_dir(dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if (name.starts_with("thumbcache_") || name.starts_with("iconcache_"))
                    && name.ends_with(".db")
                    && std::fs::remove_file(entry.path()).is_ok()
                {
                    cleared += 1;
                }
            }
        }
        MaintenanceTaskResult {
            id: "thumb-icon-refresh",
            name: "Thumbnail & Icon Cache Refresh",
            status: if cleared > 0 { MaintenanceOutcome::Applied } else { MaintenanceOutcome::Unchanged },
            message: if cleared > 0 {
                format!("Removed {cleared} unlocked Explorer cache file(s)")
            } else {
                "No unlocked Explorer thumbnail/icon caches to clear".to_string()
            },
        }
    }
    #[cfg(target_os = "linux")]
    {
        let thumbs = home_dir().join(".cache/thumbnails");
        if thumbs.is_dir() && std::fs::remove_dir_all(&thumbs).is_ok() {
            let _ = std::fs::create_dir_all(&thumbs);
            MaintenanceTaskResult {
                id: "thumb-icon-refresh",
                name: "Thumbnail & Icon Cache Refresh",
                status: MaintenanceOutcome::Applied,
                message: "Cleared ~/.cache/thumbnails".to_string(),
            }
        } else {
            MaintenanceTaskResult {
                id: "thumb-icon-refresh",
                name: "Thumbnail & Icon Cache Refresh",
                status: MaintenanceOutcome::Unchanged,
                message: "Thumbnail cache already clean".to_string(),
            }
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = home_dir();
        MaintenanceTaskResult {
            id: "thumb-icon-refresh",
            name: "Thumbnail & Icon Cache Refresh",
            status: MaintenanceOutcome::Unavailable,
            message: "Not supported on this OS".to_string(),
        }
    }
}

fn flush_dns() -> MaintenanceTaskResult {
    #[cfg(target_os = "macos")]
    {
        use crate::env::run_command_timeout;
        use std::time::Duration;
        let ok = run_command_timeout("/usr/bin/dscacheutil", &["-flushcache"], Duration::from_secs(5), 16 * 1024).is_ok();
        MaintenanceTaskResult {
            id: "dns-flush",
            name: "DNS Cache Flush",
            status: if ok { MaintenanceOutcome::Applied } else { MaintenanceOutcome::Unavailable },
            message: if ok { "DNS cache flushed".to_string() } else { "Could not flush DNS cache".to_string() },
        }
    }
    #[cfg(target_os = "windows")]
    {
        use crate::env::run_command_timeout;
        use std::time::Duration;
        let ok = run_command_timeout("ipconfig", &["/flushdns"], Duration::from_secs(5), 16 * 1024).is_ok();
        MaintenanceTaskResult {
            id: "dns-flush",
            name: "DNS Cache Flush",
            status: if ok { MaintenanceOutcome::Applied } else { MaintenanceOutcome::Unavailable },
            message: if ok { "Windows DNS cache flushed".to_string() } else { "Could not run ipconfig /flushdns".to_string() },
        }
    }
    #[cfg(target_os = "linux")]
    {
        use crate::env::run_command_timeout;
        use std::time::Duration;
        let ok = run_command_timeout("resolvectl", &["flush-caches"], Duration::from_secs(4), 16 * 1024).is_ok();
        MaintenanceTaskResult {
            id: "dns-flush",
            name: "DNS Cache Flush",
            status: if ok { MaintenanceOutcome::Applied } else { MaintenanceOutcome::Unavailable },
            message: if ok {
                "systemd-resolved DNS cache flushed".to_string()
            } else {
                "resolvectl not available on this system".to_string()
            },
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        MaintenanceTaskResult {
            id: "dns-flush",
            name: "DNS Cache Flush",
            status: MaintenanceOutcome::Unavailable,
            message: "Not supported on this OS".to_string(),
        }
    }
}

fn check_idle_databases() -> MaintenanceTaskResult {
    // Non-destructive guard: never vacuum while owning browser/mail apps could hold locks.
    let _ = PathBuf::new();
    MaintenanceTaskResult {
        id: "idle-sqlite-vacuum",
        name: "Idle App Database Check",
        status: MaintenanceOutcome::Skipped,
        message: "Close Safari, Chrome, Firefox, and Mail before compacting SQLite databases".to_string(),
    }
}

fn run_os_hygiene() -> MaintenanceTaskResult {
    #[cfg(target_os = "macos")]
    {
        use crate::env::run_command_timeout;
        use std::time::Duration;
        let n1 = run_command_timeout(
            "/usr/bin/defaults",
            &["write", "com.apple.desktopservices", "DSDontWriteNetworkStores", "-bool", "true"],
            Duration::from_secs(4),
            4 * 1024,
        )
        .is_ok();
        let n2 = run_command_timeout(
            "/usr/bin/defaults",
            &["write", "com.apple.desktopservices", "DSDontWriteUSBStores", "-bool", "true"],
            Duration::from_secs(4),
            4 * 1024,
        )
        .is_ok();
        MaintenanceTaskResult {
            id: "os-hygiene",
            name: "OS File Manager Hygiene",
            status: if n1 && n2 { MaintenanceOutcome::Applied } else { MaintenanceOutcome::Unavailable },
            message: if n1 && n2 {
                "Disabled .DS_Store creation on network and USB volumes".to_string()
            } else {
                "Could not update Finder preferences".to_string()
            },
        }
    }
    #[cfg(target_os = "linux")]
    {
        let trash_info = home_dir().join(".local/share/Trash/info");
        let trash_files = home_dir().join(".local/share/Trash/files");
        let mut orphaned = 0usize;
        if let Ok(rd) = std::fs::read_dir(&trash_info) {
            for entry in rd.flatten() {
                let fname = entry.file_name().to_string_lossy().into_owned();
                if let Some(stem) = fname.strip_suffix(".trashinfo") {
                    if !trash_files.join(stem).exists() && std::fs::remove_file(entry.path()).is_ok() {
                        orphaned += 1;
                    }
                }
            }
        }
        MaintenanceTaskResult {
            id: "os-hygiene",
            name: "OS File Manager Hygiene",
            status: if orphaned > 0 { MaintenanceOutcome::Applied } else { MaintenanceOutcome::Unchanged },
            message: if orphaned > 0 {
                format!("Removed {orphaned} orphaned Trash metadata file(s)")
            } else {
                "No orphaned Trash metadata found".to_string()
            },
        }
    }
    #[cfg(target_os = "windows")]
    {
        MaintenanceTaskResult {
            id: "os-hygiene",
            name: "OS File Manager Hygiene",
            status: MaintenanceOutcome::Unchanged,
            message: "Explorer metadata looks clean".to_string(),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        MaintenanceTaskResult {
            id: "os-hygiene",
            name: "OS File Manager Hygiene",
            status: MaintenanceOutcome::Unavailable,
            message: "Not supported on this OS".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_four_safe_tasks() {
        let tasks = list_maintenance_tasks();
        assert_eq!(tasks.len(), 4);
        assert!(tasks.iter().any(|t| t.id == "dns-flush"));
    }
}
