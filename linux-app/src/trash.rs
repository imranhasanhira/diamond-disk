//! FreeDesktop Trash spec 1.0 with cross-filesystem `.Trash-$UID` fallback.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn move_to_trash(path: &Path) -> io::Result<()> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let uid = unsafe { libc::getuid() };
    let home_trash = PathBuf::from(&home).join(".local/share/Trash");
    match try_trash(path, &home_trash) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            let mount = mount_top(path).unwrap_or_else(|| PathBuf::from("/"));
            let alt = mount.join(format!(".Trash-{uid}"));
            try_trash(path, &alt)
        }
        Err(e) => Err(e),
    }
}

fn try_trash(path: &Path, trash_root: &Path) -> io::Result<()> {
    fs::create_dir_all(trash_root.join("files"))?;
    fs::create_dir_all(trash_root.join("info"))?;
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "item".into());
    let mut dest = trash_root.join("files").join(&name);
    let mut n = 1;
    while dest.exists() {
        dest = trash_root.join("files").join(format!("{name}.{n}"));
        n += 1;
    }
    fs::rename(path, &dest)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let info = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        path.display(),
        iso8601(now)
    );
    let info_name = dest.file_name().unwrap().to_string_lossy();
    fs::write(trash_root.join("info").join(format!("{info_name}.trashinfo")), info)?;
    Ok(())
}

fn iso8601(secs: u64) -> String {
    // UTC YYYY-MM-DDTHH:MM:SS without extra crates.
    let days = secs / 86400;
    let tod = secs % 86400;
    let (y, m, d) = civil_from_days(days as i64);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

fn mount_top(path: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string("/proc/mounts").ok()?;
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut best = PathBuf::from("/");
    for line in text.lines() {
        let mnt = line.split_whitespace().nth(1)?;
        let mpath = PathBuf::from(mnt.replace("\\040", " "));
        if canon.starts_with(&mpath) && mpath.as_os_str().len() >= best.as_os_str().len() {
            best = mpath;
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_writes_trashinfo() {
        let dir = std::env::temp_dir().join(format!("dd_trash_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("files")).unwrap();
        fs::create_dir_all(dir.join("info")).unwrap();
        let file = dir.join("gone.txt");
        fs::write(&file, b"x").unwrap();
        try_trash(&file, &dir).unwrap();
        assert!(dir.join("info/gone.txt.trashinfo").exists());
        let info = fs::read_to_string(dir.join("info/gone.txt.trashinfo")).unwrap();
        assert!(info.contains("DeletionDate="));
        assert!(info.contains('T'));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trash_date_is_iso8601() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00");
        assert_eq!(iso8601(1_704_067_200), "2024-01-01T00:00:00");
    }
}
