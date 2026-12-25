//! Cross-platform Installer & Disk Image Finder with native, zero-subprocess ZIP
//! central-directory inspection (first 50 entries) and Windows portable `.exe` protection.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::care_task::{CareProgressTracker, MutationGuard};
use crate::cleaner::history::record_operation;
use crate::env::{home_dir, mtime_ms, now_ms};
use crate::platform::trash::{move_to_trash, TrashCallback, TrashOutcome};

const MAX_ZIP_ENTRIES: usize = 50;
const MAX_ZIP_TAIL: usize = 65_557; // 65535 comment + 22 EOCD

#[derive(Clone, Debug)]
pub struct InstallerEntry {
    pub path: String,
    pub name: String,
    pub source: String,
    pub size: u64,
    pub modified_ms: u64,
    pub selected_by_default: bool,
}

fn scan_roots() -> Vec<(PathBuf, &'static str)> {
    let home = home_dir();
    #[cfg(target_os = "macos")]
    {
        vec![
            (home.join("Downloads"), "Downloads"),
            (home.join("Desktop"), "Desktop"),
            (home.join("Public"), "Public"),
            (home.join("Library/Caches/Homebrew"), "Homebrew"),
            (
                home.join("Library/Containers/com.apple.mail/Data/Library/Mail Downloads"),
                "Mail",
            ),
            (home.join("Downloads/Telegram Desktop"), "Telegram"),
        ]
    }
    #[cfg(target_os = "windows")]
    {
        vec![
            (home.join("Downloads"), "Downloads"),
            (home.join("Desktop"), "Desktop"),
            (home.join("Public"), "Public"),
            (home.join(r"Downloads\Telegram Desktop"), "Telegram"),
        ]
    }
    #[cfg(target_os = "linux")]
    {
        vec![
            (home.join("Downloads"), "Downloads"),
            (home.join("Desktop"), "Desktop"),
            (home.join("Public"), "Public"),
            (home.join("Downloads/Telegram Desktop"), "Telegram"),
        ]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        vec![(home.join("Downloads"), "Downloads")]
    }
}

fn has_installer_exe_token(low_name: &str) -> bool {
    const TOKENS: &[&str] = &["setup", "install", "installer", "redist", "vcredist", "bootstrapper"];
    TOKENS.iter().any(|t| low_name.contains(t))
}

fn classify_installer_file(path: &Path, source: &str) -> Option<bool> {
    let name = path.file_name()?.to_string_lossy();
    let low = name.to_ascii_lowercase();
    let is_desktop = source == "Desktop";

    #[cfg(target_os = "macos")]
    if low.ends_with(".dmg") || low.ends_with(".pkg") || low.ends_with(".mpkg") || low.ends_with(".iso") || low.ends_with(".xip") {
        return Some(!is_desktop);
    }
    #[cfg(target_os = "windows")]
    {
        if low.ends_with(".msi") || low.ends_with(".msix") || low.ends_with(".msixbundle") || low.ends_with(".iso") {
            return Some(!is_desktop);
        }
        if low.ends_with(".exe") && has_installer_exe_token(&low) {
            return Some(!is_desktop);
        }
    }
    #[cfg(target_os = "linux")]
    if low.ends_with(".deb") || low.ends_with(".rpm") || low.ends_with(".appimage") || low.ends_with(".iso") || low.ends_with(".flatpakref") {
        return Some(!is_desktop);
    }
    let _ = has_installer_exe_token;

    if low.ends_with(".zip") && is_installer_zip(path) {
        return Some(!is_desktop);
    }
    None
}

/// Native, zero-subprocess ZIP central-directory parser inspecting at most `MAX_ZIP_ENTRIES`.
/// Returns `false` for corrupt, unreadable, encrypted, or ordinary document archives.
pub fn is_installer_zip(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(file_len) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    if file_len < 22 {
        return false;
    }
    let read_len = (file_len as usize).min(MAX_ZIP_TAIL);
    if file.seek(SeekFrom::Start(file_len - read_len as u64)).is_err() {
        return false;
    }
    let mut tail = vec![0u8; read_len];
    if file.read_exact(&mut tail).is_err() {
        return false;
    }
    // Find EOCD signature (PK\x05\x06) scanning backward.
    let eocd_pos = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&i| tail[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]);
    let Some(pos) = eocd_pos else {
        return false;
    };
    let entry_count = u16::from_le_bytes([tail[pos + 10], tail[pos + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([tail[pos + 16], tail[pos + 17], tail[pos + 18], tail[pos + 19]]) as u64;
    if cd_offset >= file_len || entry_count == 0 {
        return false;
    }
    if file.seek(SeekFrom::Start(cd_offset)).is_err() {
        return false;
    }
    let mut hdr = [0u8; 46];
    let limit = entry_count.min(MAX_ZIP_ENTRIES);
    for _ in 0..limit {
        if file.read_exact(&mut hdr).is_err() {
            return false;
        }
        if hdr[0..4] != [0x50, 0x4b, 0x01, 0x02] {
            return false;
        }
        let name_len = u16::from_le_bytes([hdr[28], hdr[29]]) as usize;
        let extra_len = u16::from_le_bytes([hdr[30], hdr[31]]) as usize;
        let comment_len = u16::from_le_bytes([hdr[32], hdr[33]]) as usize;
        if name_len > 1024 {
            return false;
        }
        let mut name_buf = vec![0u8; name_len];
        if file.read_exact(&mut name_buf).is_err() {
            return false;
        }
        let name = String::from_utf8_lossy(&name_buf).to_ascii_lowercase();
        let trimmed = name.trim_end_matches('/');
        if trimmed.ends_with(".app")
            || trimmed.contains(".app/")
            || trimmed.ends_with(".pkg")
            || trimmed.ends_with(".dmg")
            || trimmed.ends_with(".xip")
            || trimmed.ends_with(".msi")
            || trimmed.ends_with(".deb")
            || trimmed.ends_with(".rpm")
            || trimmed.ends_with(".appimage")
            || (trimmed.ends_with(".exe") && has_installer_exe_token(trimmed))
        {
            return true;
        }
        let skip = (extra_len + comment_len) as i64;
        if skip > 0 && file.seek(SeekFrom::Current(skip)).is_err() {
            return false;
        }
    }
    false
}

pub fn scan_installers(progress: &CareProgressTracker) -> Vec<InstallerEntry> {
    let roots = scan_roots();
    let total = roots.len() as u64;
    let mut found = Vec::new();
    for (idx, (root, source)) in roots.into_iter().enumerate() {
        if progress.is_cancelled() {
            break;
        }
        progress.update(&format!("Checking {source}"), idx as u64, total, None, true);
        let Ok(rd) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in rd.flatten() {
            if progress.is_cancelled() {
                break;
            }
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            if let Some(selected_by_default) = classify_installer_file(&p, source) {
                let name = entry.file_name().to_string_lossy().into_owned();
                found.push(InstallerEntry {
                    path: p.to_string_lossy().into_owned(),
                    name,
                    source: source.to_string(),
                    size: meta.len(),
                    modified_ms: mtime_ms(&meta),
                    selected_by_default,
                });
            }
        }
    }
    found.sort_by_key(|i| std::cmp::Reverse(i.size));
    progress.update("Done", total, total, None, true);
    found
}

/// Moves confirmed installer files to the OS Trash / Recycle Bin and records history.
pub fn trash_installers(
    paths: &[String],
    trash_cb: TrashCallback,
    progress: &CareProgressTracker,
) -> Result<(u64, u64, u64), String> {
    let _guard = MutationGuard::try_acquire()
        .ok_or_else(|| "Another cleanup or system action is already running".to_string())?;
    let started = now_ms();
    let total = paths.len() as u64;
    let mut freed = 0u64;
    let mut removed = 0u64;
    let mut failed = 0u64;

    for (idx, p_str) in paths.iter().enumerate() {
        if progress.is_cancelled() {
            break;
        }
        progress.update("Moving installers to Trash", idx as u64, total, Some(p_str), false);
        let p = Path::new(p_str);
        let Ok(meta) = std::fs::symlink_metadata(p) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            failed += 1;
            continue;
        }
        match move_to_trash(p, trash_cb) {
            TrashOutcome::Ok => {
                freed = freed.saturating_add(meta.len());
                removed += 1;
            }
            TrashOutcome::Gone => {}
            _ => failed += 1,
        }
    }

    record_operation(
        "installers",
        started,
        freed,
        removed,
        failed,
        0,
        &format!("Moved {removed} installer(s) to Trash"),
    );
    progress.update("Done", total, total, None, true);
    Ok((freed, removed, failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrupt_zip_is_ignored_safely() {
        let p = std::env::temp_dir().join(format!("dd_bad_zip_{}.zip", std::process::id()));
        std::fs::write(&p, b"not a valid zip file at all").unwrap();
        assert!(!is_installer_zip(&p));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn portable_windows_exe_is_not_flagged() {
        assert!(!has_installer_exe_token("putty.exe"));
        assert!(!has_installer_exe_token("rufus-4.5.exe"));
        assert!(has_installer_exe_token("vscode-setup-x64.exe"));
        assert!(has_installer_exe_token("vc_redist.x64.exe"));
    }
}
