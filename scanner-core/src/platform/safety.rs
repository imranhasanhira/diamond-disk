//! Symlink/junction-safe hard blocks and soft warnings, shared by every frontend via FFI.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafetyVerdict {
    Safe,
    SoftWarning,
    HardBlocked,
}

const FLAG_SYMLINK: u16 = 1 << 2;
const FLAG_SIP: u16 = 1 << 5;
const FLAG_VIRTUAL: u16 = 1 << 7;

/// Evaluates whether `path` may be moved to Trash / Recycle Bin.
pub fn evaluate_safety(path: &str, flags: u16, is_read_only: bool, is_ejected: bool) -> SafetyVerdict {
    if is_ejected || is_read_only {
        return SafetyVerdict::HardBlocked;
    }
    if (flags & FLAG_VIRTUAL) != 0 || (flags & FLAG_SIP) != 0 {
        return SafetyVerdict::HardBlocked;
    }
    let is_symlink = (flags & FLAG_SYMLINK) != 0;
    let canonical = canonicalize(path, is_symlink);
    if is_hard_blocked(&canonical) {
        return SafetyVerdict::HardBlocked;
    }
    if is_soft_warning(&canonical) {
        return SafetyVerdict::SoftWarning;
    }
    SafetyVerdict::Safe
}

fn canonicalize(path: &str, is_symlink: bool) -> String {
    let p = std::path::Path::new(path);
    if is_symlink {
        let parent = p.parent().unwrap_or(p);
        let resolved = std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        let name = p.file_name().unwrap_or_default();
        resolved.join(name).to_string_lossy().into_owned()
    } else {
        std::fs::canonicalize(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .into_owned()
    }
}

fn is_hard_blocked(canonical: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        const ROOTS: &[&str] = &[
            "/",
            "/System",
            "/usr",
            "/bin",
            "/sbin",
            "/Library/Apple",
            "/private/var/vm",
            "/dev",
        ];
        blocked_unix(canonical, ROOTS)
    }
    #[cfg(target_os = "linux")]
    {
        const ROOTS: &[&str] = &[
            "/", "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/proc", "/sbin", "/sys",
            "/usr",
        ];
        blocked_unix(canonical, ROOTS)
    }
    #[cfg(target_os = "windows")]
    {
        let upper_owned = canonical.replace('/', "\\").to_ascii_uppercase();
        let upper = upper_owned.strip_prefix("\\\\?\\").unwrap_or(&upper_owned);
        if upper.len() == 3 && upper.as_bytes()[1] == b':' && upper.as_bytes()[2] == b'\\' {
            return true;
        }
        if upper.len() == 2 && upper.as_bytes()[1] == b':' {
            return true;
        }
        const ROOTS: &[&str] = &[
            "C:\\WINDOWS",
            "C:\\PROGRAM FILES",
            "C:\\PROGRAM FILES (X86)",
            "C:\\PROGRAMDATA",
        ];
        for root in ROOTS {
            if upper == *root || upper.starts_with(&format!("{root}\\")) {
                return true;
            }
        }
        false
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = canonical;
        false
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn blocked_unix(canonical: &str, roots: &[&str]) -> bool {
    if canonical == "/" {
        return true;
    }
    for root in roots {
        if *root == "/" {
            continue;
        }
        if canonical == *root || canonical.starts_with(&format!("{root}/")) {
            return true;
        }
    }
    false
}

fn is_soft_warning(canonical: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let lib = format!("{home}/Library");
            if canonical == lib || canonical.starts_with(&format!("{lib}/")) {
                return true;
            }
        }
        let lower = canonical.to_ascii_lowercase();
        lower.contains(".photoslibrary")
            || lower.contains(".imovielibrary")
            || lower.contains(".fcpbundle")
            || lower.contains(".app/")
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = canonical;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_blocks_root_and_allows_user_symlink_flag() {
        #[cfg(not(windows))]
        let root = "/";
        #[cfg(windows)]
        let root = "C:\\";
        assert_eq!(
            evaluate_safety(root, 0, false, false),
            SafetyVerdict::HardBlocked
        );
        assert_eq!(
            evaluate_safety("/tmp/dd_user_link", FLAG_SYMLINK, false, false),
            SafetyVerdict::Safe
        );
        assert_eq!(
            evaluate_safety("/tmp/x", 0, true, false),
            SafetyVerdict::HardBlocked
        );
    }
}
