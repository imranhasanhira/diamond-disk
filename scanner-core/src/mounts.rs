//! APFS boot volume group, firmlinks, synthetic mounts, and mount boundary rules.

use rustc_hash::FxHashSet;
use std::ffi::CStr;

const SKIPPED_SYSTEM_VOLUMES: &[&[u8]] = &[
    b"/System/Volumes/Data",
    b"/System/Volumes/Preboot",
    b"/System/Volumes/VM",
    b"/System/Volumes/Recovery",
    b"/System/Volumes/Update",
    b"/System/Volumes/xarts",
    b"/System/Volumes/Hardware",
    b"/System/Volumes/iSCPreboot",
    b"/System/Volumes/FieldService",
    b"/dev",
    b"/home",
    b"/net",
];

const SKIPPED_FS_TYPES: &[&[u8]] = &[b"devfs", b"autofs", b"volfs"];

#[derive(Clone, Debug)]
pub struct MountPolicy {
    pub scanning_boot_root: bool,
    pub root_dev: u64,
    pub data_dev: Option<u64>,
    pub allowed_firmlinks: FxHashSet<Vec<u8>>,
    pub foreign_mounts: FxHashSet<Vec<u8>>,
}

impl MountPolicy {
    /// Builds mount boundary rules for a set of scan targets.
    pub fn build(target_paths: &[Vec<u8>]) -> Self {
        let scanning_boot_root = target_paths.iter().any(|p| p.as_slice() == b"/");
        let root_dev = stat_dev(b"/").unwrap_or(0);
        let data_dev = if scanning_boot_root {
            stat_dev(b"/System/Volumes/Data")
        } else {
            None
        };

        let mut allowed_firmlinks = FxHashSet::default();
        if scanning_boot_root {
            for link in parse_firmlinks_file("/usr/share/firmlinks") {
                allowed_firmlinks.insert(link);
            }
            for link in parse_synthetic_conf("/etc/synthetic.conf") {
                allowed_firmlinks.insert(link);
            }
        }

        let mut foreign_mounts = FxHashSet::default();
        let target_set: FxHashSet<&[u8]> = target_paths.iter().map(|v| v.as_slice()).collect();
        for (mnt_on, fs_type) in list_mounts() {
            if target_set.contains(mnt_on.as_slice()) {
                continue;
            }
            if mnt_on.as_slice() == b"/" {
                continue;
            }
            if SKIPPED_FS_TYPES.contains(&fs_type.as_slice())
                || mnt_on.starts_with(b"/Volumes/")
                || mnt_on.starts_with(b"/System/Volumes/")
            {
                // If an autofs/synthetic mount lives under /System/Volumes/Data/<x>, also skip /<x>
                if let Some(rest) = mnt_on.strip_prefix(b"/System/Volumes/Data/") {
                    let mut root_alias = Vec::with_capacity(rest.len() + 1);
                    root_alias.push(b'/');
                    root_alias.extend_from_slice(rest);
                    foreign_mounts.insert(root_alias);
                }
                foreign_mounts.insert(mnt_on);
            }
        }

        Self {
            scanning_boot_root,
            root_dev,
            data_dev,
            allowed_firmlinks,
            foreign_mounts,
        }
    }

    /// Pure in-memory skip check (zero syscalls) to avoid touching `autofs`, `/dev`,
    /// `/home`, `/net`, or `/System/Volumes/*` before `lstat` or `open`.
    #[inline]
    pub fn is_explicitly_skipped(&self, dir_path: &[u8]) -> bool {
        if self.scanning_boot_root {
            for skip in SKIPPED_SYSTEM_VOLUMES {
                if dir_path == *skip {
                    return true;
                }
            }
            if dir_path.starts_with(b"/System/Volumes/") {
                return true;
            }
        }
        self.foreign_mounts.contains(dir_path)
    }

    /// Returns `true` if `dir_path` might cross a firmlink or foreign mount boundary
    /// and therefore warrants an `lstat` device-ID check.
    #[inline]
    pub fn needs_dev_check(&self, dir_path: &[u8]) -> bool {
        if !self.scanning_boot_root {
            // Non-root scans only need dev check on mount-point-like paths
            return dir_path.starts_with(b"/Volumes/") || dir_path.starts_with(b"/System/Volumes/");
        }
        // Top-level directories (e.g. /Users, /Library, /Applications) and firmlinks
        let slashes = dir_path.iter().filter(|&&b| b == b'/').count();
        slashes <= 2 || self.allowed_firmlinks.contains(dir_path)
    }

    /// Returns `true` if traversal should descend into `dir_path`.
    pub fn should_descend(&self, dir_path: &[u8], expected_dev: u64, dir_dev: u64) -> bool {
        if self.is_explicitly_skipped(dir_path) {
            return false;
        }
        if self.scanning_boot_root {
            if dir_dev != self.root_dev {
                // Allow crossing from SSV root_dev into paired data_dev via firmlinks.
                if let Some(ddev) = self.data_dev {
                    if dir_dev == ddev
                        && (expected_dev == ddev || self.is_under_firmlink(dir_path))
                    {
                        return true;
                    }
                }
                return false;
            }
            return true;
        }

        // For non-root scans, stay on the target volume unless explicitly selected.
        if dir_dev != expected_dev {
            return false;
        }
        !self.foreign_mounts.contains(dir_path)
    }

    #[inline]
    fn is_under_firmlink(&self, path: &[u8]) -> bool {
        if self.allowed_firmlinks.contains(path) {
            return true;
        }
        for fl in &self.allowed_firmlinks {
            if path.len() > fl.len()
                && path.starts_with(fl.as_slice())
                && path[fl.len()] == b'/'
            {
                return true;
            }
        }
        false
    }
}

pub fn stat_dev(path: &[u8]) -> Option<u64> {
    crate::fd::lstat_path(path).map(|st| st.st_dev as u64)
}

/// Parses `/usr/share/firmlinks` where lines are `<system_path>\t<data_subpath>`.
pub fn parse_firmlinks_file(path: &str) -> Vec<Vec<u8>> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(src) = trimmed.split('\t').next() {
            let s = src.trim();
            if s.starts_with('/') {
                out.push(s.as_bytes().to_vec());
            }
        }
    }
    out
}

/// Parses `/etc/synthetic.conf` where lines are `<name>[\t<target>]`.
pub fn parse_synthetic_conf(path: &str) -> Vec<Vec<u8>> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(name) = trimmed.split('\t').next() {
            let n = name.trim();
            if !n.is_empty() {
                let mut p = Vec::with_capacity(n.len() + 1);
                p.push(b'/');
                p.extend_from_slice(n.as_bytes());
                out.push(p);
            }
        }
    }
    out
}

/// Enumerates active mounts via `libc::getfsstat`.
pub fn list_mounts() -> Vec<(Vec<u8>, Vec<u8>)> {
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count <= 0 {
        return Vec::new();
    }
    let mut buf = vec![unsafe { std::mem::zeroed::<libc::statfs>() }; count as usize + 8];
    let buf_bytes = (buf.len() * std::mem::size_of::<libc::statfs>()) as libc::c_int;
    let filled = unsafe { libc::getfsstat(buf.as_mut_ptr(), buf_bytes, libc::MNT_NOWAIT) };
    if filled <= 0 {
        return Vec::new();
    }
    let mut result = Vec::with_capacity(filled as usize);
    for fs in &buf[..filled as usize] {
        let mnt_on = unsafe { CStr::from_ptr(fs.f_mntonname.as_ptr()) }
            .to_bytes()
            .to_vec();
        let fs_type = unsafe { CStr::from_ptr(fs.f_fstypename.as_ptr()) }
            .to_bytes()
            .to_vec();
        result.push((mnt_on, fs_type));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_root_mount_policy_allows_firmlinks_and_skips_data_and_dev() {
        let policy = MountPolicy::build(&[b"/".to_vec()]);
        assert!(policy.scanning_boot_root);
        let root_dev = policy.root_dev;
        let data_dev = policy.data_dev.unwrap_or(root_dev);

        assert!(policy.should_descend(b"/Users", root_dev, data_dev));
        assert!(policy.should_descend(b"/Applications", root_dev, data_dev));
        assert!(!policy.should_descend(b"/System/Volumes/Data", root_dev, data_dev));
        assert!(!policy.should_descend(b"/System/Volumes/Preboot", root_dev, data_dev));
        assert!(!policy.should_descend(b"/dev", root_dev, root_dev));
        assert!(!policy.should_descend(b"/Volumes/OtherDrive", root_dev, 999_999));
    }
}
