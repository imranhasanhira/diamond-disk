//! Cross-platform read-only local snapshot and system-reserved space reporter.
//!
//! - macOS: Guards `tmutil listlocalsnapshots` against mounted network volumes (preventing
//!   TCC prompts), lists Time Machine and third-party APFS backup snapshots, and filters out
//!   transient non-Time-Machine `com.apple.*` update snapshots.
//! - Windows: Reports read-only system-reserved files (`hiberfil.sys`, `pagefile.sys`,
//!   `swapfile.sys`, `C:\Windows.old`) and VSS note.
//! - Linux: Reports read-only Timeshift / Btrfs / ZFS snapshots when accessible without root.

#[derive(Clone, Debug)]
pub struct SnapshotEntry {
    pub name: String,
    pub owner: String,
    pub kind: &'static str, // "timemachine" | "apfs-backup" | "vss" | "btrfs" | "zfs" | "timeshift"
}

#[derive(Clone, Debug, Default)]
pub struct LocalSnapshotsReport {
    pub snapshots: Vec<SnapshotEntry>,
    pub skipped_reason: Option<String>,
    pub system_reserved_notes: Vec<String>,
}

/// Parses `/sbin/mount` output and returns true when any non-`autofs` volume lacks the `local` flag.
pub fn has_network_mount_in_table(table: &str) -> bool {
    for line in table.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(open) = trimmed.rfind(" (") else {
            return true;
        };
        let Some(close) = trimmed.rfind(')') else {
            return true;
        };
        if close <= open + 2 {
            return true;
        }
        let opts = &trimmed[open + 2..close];
        if opts.starts_with("autofs") {
            continue;
        }
        let padded = format!(", {opts},");
        if !padded.contains(", local,") {
            return true;
        }
    }
    false
}

/// Parses `tmutil listlocalsnapshots` stdout into Time Machine and third-party APFS snapshots.
pub fn parse_tmutil_snapshots(output: &str) -> Vec<SnapshotEntry> {
    let mut out = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() || !line.contains('.') || line.contains(' ') {
            continue;
        }
        let valid_chars = line
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
        if !valid_chars {
            continue;
        }
        if line.starts_with("com.apple.TimeMachine.") {
            out.push(SnapshotEntry {
                name: line.to_string(),
                owner: "Time Machine".to_string(),
                kind: "timemachine",
            });
            continue;
        }
        if line.starts_with("com.apple.") {
            continue;
        }
        let owner = line
            .rsplit_once('.')
            .map(|(prefix, _)| prefix)
            .unwrap_or(line)
            .split('.')
            .take(3)
            .collect::<Vec<_>>()
            .join(".");
        out.push(SnapshotEntry {
            name: line.to_string(),
            owner,
            kind: "apfs-backup",
        });
    }
    out
}

pub fn list_local_snapshots(mount_path: &str) -> LocalSnapshotsReport {
    probe_platform(mount_path)
}

#[cfg(target_os = "macos")]
fn probe_platform(mount_path: &str) -> LocalSnapshotsReport {
    use crate::env::run_command_timeout;
    use std::time::Duration;

    let table = match run_command_timeout("/sbin/mount", &[], Duration::from_secs(2), 128 * 1024) {
        Ok(t) => t,
        Err(_) => {
            return LocalSnapshotsReport {
                snapshots: Vec::new(),
                skipped_reason: Some(
                    "Snapshot check skipped because mounted volumes could not be verified locally."
                        .to_string(),
                ),
                system_reserved_notes: Vec::new(),
            };
        }
    };
    if has_network_mount_in_table(&table) {
        return LocalSnapshotsReport {
            snapshots: Vec::new(),
            skipped_reason: Some(
                "Snapshot check paused while a network volume is mounted to avoid macOS network-access prompts."
                    .to_string(),
            ),
            system_reserved_notes: Vec::new(),
        };
    }

    let out = run_command_timeout(
        "/usr/bin/tmutil",
        &["listlocalsnapshots", mount_path],
        Duration::from_secs(5),
        256 * 1024,
    )
    .unwrap_or_default();

    LocalSnapshotsReport {
        snapshots: parse_tmutil_snapshots(&out),
        skipped_reason: None,
        system_reserved_notes: vec![
            "APFS snapshots share blocks; exclusive per-snapshot sizes are not exposed by macOS."
                .to_string(),
        ],
    }
}

#[cfg(target_os = "windows")]
fn probe_platform(mount_path: &str) -> LocalSnapshotsReport {
    use std::path::PathBuf;
    let drive = if mount_path.len() >= 2 && mount_path.as_bytes()[1] == b':' {
        &mount_path[..2]
    } else {
        "C:"
    };
    let mut notes = Vec::new();
    for rel in ["hiberfil.sys", "pagefile.sys", "swapfile.sys", "Windows.old"] {
        let p = PathBuf::from(format!(r"{drive}\{rel}"));
        if let Ok(meta) = std::fs::symlink_metadata(&p) {
            if meta.is_file() {
                let gb = meta.len() as f64 / (1024.0 * 1024.0 * 1024.0);
                notes.push(format!("{rel}: {gb:.1} GB reserved by Windows"));
            } else if meta.is_dir() {
                notes.push(format!("{rel} is present (use Disk Cleanup / Storage Sense to manage)"));
            }
        }
    }
    LocalSnapshotsReport {
        snapshots: Vec::new(),
        skipped_reason: Some(
            "Volume Shadow Copy (VSS) restore point sizes require Administrator access."
                .to_string(),
        ),
        system_reserved_notes: notes,
    }
}

#[cfg(target_os = "linux")]
fn probe_platform(mount_path: &str) -> LocalSnapshotsReport {
    use crate::env::run_command_timeout;
    use std::path::Path;
    use std::time::Duration;

    let mut snapshots = Vec::new();
    let ts_dir = Path::new("/timeshift/snapshots");
    if ts_dir.is_dir() {
        if let Ok(rd) = std::fs::read_dir(ts_dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                snapshots.push(SnapshotEntry {
                    name,
                    owner: "Timeshift".to_string(),
                    kind: "timeshift",
                });
            }
        }
    }
    if let Ok(out) = run_command_timeout(
        "zfs",
        &["list", "-H", "-t", "snapshot", "-o", "name"],
        Duration::from_secs(3),
        128 * 1024,
    ) {
        for line in out.lines().map(str::trim).filter(|s| !s.is_empty()) {
            snapshots.push(SnapshotEntry {
                name: line.to_string(),
                owner: "ZFS".to_string(),
                kind: "zfs",
            });
        }
    }
    let skipped_reason = if snapshots.is_empty() {
        if let Ok(out) = run_command_timeout(
            "btrfs",
            &["subvolume", "list", "-s", mount_path],
            Duration::from_secs(3),
            128 * 1024,
        ) {
            for line in out.lines().map(str::trim).filter(|s| !s.is_empty()) {
                snapshots.push(SnapshotEntry {
                    name: line.to_string(),
                    owner: "Btrfs".to_string(),
                    kind: "btrfs",
                });
            }
            None
        } else {
            Some("No accessible local snapshots detected (Btrfs/ZFS queries may require root).".to_string())
        }
    } else {
        None
    };
    LocalSnapshotsReport {
        snapshots,
        skipped_reason,
        system_reserved_notes: Vec::new(),
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn probe_platform(_mount_path: &str) -> LocalSnapshotsReport {
    LocalSnapshotsReport::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_network_mounts_and_ignores_autofs() {
        let local_only = "/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)\n\
                          map auto_home on /System/Volumes/Data/home (autofs, automounted, nobrowse)\n";
        assert!(!has_network_mount_in_table(local_only));

        let with_smb = "/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)\n\
                        //user@nas/share on /Volumes/share (smbfs, nodev, nosuid, mounted by user)\n";
        assert!(has_network_mount_in_table(with_smb));
    }

    #[test]
    fn parses_timemachine_and_third_party_apfs_snapshots() {
        let raw = "\
Snapshots for disk /:
com.apple.TimeMachine.2026-12-24-120000.local
com.apple.os.update-ABCDEF123456
com.bombich.ccc.2026-12-23-090000
";
        let snaps = parse_tmutil_snapshots(raw);
        assert_eq!(snaps.len(), 2);
        assert_eq!(snaps[0].kind, "timemachine");
        assert_eq!(snaps[0].owner, "Time Machine");
        assert_eq!(snaps[1].kind, "apfs-backup");
        assert_eq!(snaps[1].owner, "com.bombich.ccc");
    }
}
