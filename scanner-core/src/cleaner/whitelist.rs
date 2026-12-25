//! Fail-closed user protection whitelist for cleanup, purge, and leftover removal.
//!
//! Entries are UTF-8 lines:
//!   - `# comment` or blank lines are ignored
//!   - `category:<id>` protects a cleanup category (e.g. `category:trash`, `category:recycle-bin`)
//!   - absolute or `~/`-prefixed paths protect that path and everything beneath it
//!
//! If the whitelist file exists on disk but cannot be opened or contains invalid UTF-8,
//! loading returns `Err(...)` so callers fail closed instead of cleaning unprotected.

use std::path::{Path, PathBuf};

use crate::env::{home_dir, is_inside, normalize_lexical, same_path};

#[derive(Clone, Debug, Default)]
pub struct Whitelist {
    pub categories: Vec<String>,
    pub paths: Vec<PathBuf>,
}

/// Returns the OS-native whitelist file path.
pub fn whitelist_file_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Application Support/DiamondDisk/whitelist.txt")
    }
    #[cfg(target_os = "windows")]
    {
        crate::env::roaming_app_data().join(r"DiamondDisk\whitelist.txt")
    }
    #[cfg(target_os = "linux")]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home_dir().join(".config"));
        base.join("diamonddisk/whitelist.txt")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        home_dir().join(".config/diamonddisk/whitelist.txt")
    }
}

fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~" {
        return home_dir();
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return home_dir().join(rest);
    }
    PathBuf::from(raw)
}

/// Canonicalizes `path` by resolving the deepest existing parent prefix when the final
/// component does not yet exist, preventing symlink/junction escapes.
pub fn canonicalize_deepest(path: &Path) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut suffix = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            return normalize_lexical(path);
        };
        suffix.push(name.to_os_string());
        if !existing.pop() {
            return normalize_lexical(path);
        }
    }
    let mut resolved = std::fs::canonicalize(&existing).unwrap_or(existing);
    for part in suffix.into_iter().rev() {
        resolved.push(part);
    }
    resolved
}

pub fn load_whitelist_from(path: &Path) -> Result<Whitelist, String> {
    if !path.exists() {
        return Ok(Whitelist::default());
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Protection whitelist could not be read (fail-closed): {e}"))?;
    let mut wl = Whitelist::default();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(cat) = t.strip_prefix("category:") {
            let cid = cat.trim().to_ascii_lowercase();
            if !cid.is_empty() && !wl.categories.contains(&cid) {
                wl.categories.push(cid);
            }
        } else {
            let expanded = expand_tilde(t);
            wl.paths.push(expanded);
        }
    }
    Ok(wl)
}

pub fn load_whitelist() -> Result<Whitelist, String> {
    load_whitelist_from(&whitelist_file_path())
}

pub fn save_whitelist_to(path: &Path, wl: &Whitelist) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create whitelist directory: {e}"))?;
    }
    let mut lines = Vec::new();
    lines.push("# DiamondDisk protected paths and categories".to_string());
    for c in &wl.categories {
        lines.push(format!("category:{c}"));
    }
    for p in &wl.paths {
        lines.push(p.to_string_lossy().into_owned());
    }
    std::fs::write(path, lines.join("\n") + "\n")
        .map_err(|e| format!("Could not save whitelist: {e}"))
}

pub fn add_whitelist_entry(entry: &str) -> Result<Whitelist, String> {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        return Err("Whitelist entry cannot be empty".to_string());
    }
    let path = whitelist_file_path();
    let mut wl = load_whitelist_from(&path)?;
    if let Some(cat) = trimmed.strip_prefix("category:") {
        let cid = cat.trim().to_ascii_lowercase();
        if !cid.is_empty() && !wl.categories.contains(&cid) {
            wl.categories.push(cid);
        }
    } else {
        let expanded = expand_tilde(trimmed);
        if !wl.paths.iter().any(|p| same_path(p, &expanded)) {
            wl.paths.push(expanded);
        }
    }
    save_whitelist_to(&path, &wl)?;
    Ok(wl)
}

pub fn remove_whitelist_entry(entry: &str) -> Result<Whitelist, String> {
    let trimmed = entry.trim();
    let path = whitelist_file_path();
    let mut wl = load_whitelist_from(&path)?;
    if let Some(cat) = trimmed.strip_prefix("category:") {
        let cid = cat.trim().to_ascii_lowercase();
        wl.categories.retain(|c| c != &cid);
    } else {
        let expanded = expand_tilde(trimmed);
        wl.paths.retain(|p| !same_path(p, &expanded));
    }
    save_whitelist_to(&path, &wl)?;
    Ok(wl)
}

impl Whitelist {
    pub fn is_category_protected(&self, category_id: &str) -> bool {
        let low = category_id.to_ascii_lowercase();
        self.categories.iter().any(|c| c == &low)
    }

    pub fn is_path_protected(&self, target: &Path) -> bool {
        if self.paths.is_empty() {
            return false;
        }
        let target_canon = canonicalize_deepest(target);
        for protected in &self.paths {
            if same_path(target, protected) || is_inside(protected, target) {
                return true;
            }
            let prot_canon = canonicalize_deepest(protected);
            if same_path(&target_canon, &prot_canon) || is_inside(&prot_canon, &target_canon) {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelist_protects_categories_exact_and_symlinked_paths() {
        let base = std::env::temp_dir().join(format!("dd_wl_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let kept = base.join("keep_me");
        std::fs::create_dir_all(&kept).unwrap();
        let wl_file = base.join("whitelist.txt");
        std::fs::write(&wl_file, format!("# comment\ncategory:trash\n{}\n", kept.display())).unwrap();

        let wl = load_whitelist_from(&wl_file).unwrap();
        assert!(wl.is_category_protected("trash"));
        assert!(!wl.is_category_protected("mac-caches"));
        assert!(wl.is_path_protected(&kept));
        assert!(wl.is_path_protected(&kept.join("nested/file.txt")));

        #[cfg(unix)]
        {
            let link = base.join("alias");
            std::os::unix::fs::symlink(&kept, &link).unwrap();
            assert!(wl.is_path_protected(&link));
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn whitelist_fails_closed_on_invalid_utf8() {
        let base = std::env::temp_dir().join(format!("dd_wl_bad_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let wl_file = base.join("whitelist.txt");
        std::fs::write(&wl_file, [0xff, 0xfe, 0xfd]).unwrap();

        assert!(load_whitelist_from(&wl_file).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
