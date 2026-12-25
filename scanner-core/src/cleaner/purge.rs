//! Cross-platform Project Artifact Purge engine with strict safety guards:
//! - 7-day project recency guard (`selected_by_default = false` for active projects)
//! - Nested `.git` repository refusal
//! - Deployment keypair file refusal (`*.pem`, `*.key`, `id_rsa`, `id_ed25519`, `*.p12`, `*.jks`)
//! - Cloud-synced root exclusion (`CloudStorage`, `Mobile Documents`, `OneDrive`, `GVFS`, etc.)
//! - Surgical SwiftPM `.build` scoping (preserves `checkouts/`, `repositories/`, `workspace-state.json`)
//! - Fail-closed whitelist & Operation History integration

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::care_task::{CareProgressTracker, MutationGuard};
use crate::cleaner::history::record_operation;
use crate::cleaner::whitelist::load_whitelist;
use crate::env::{home_dir, mtime_ms, now_ms, DAY_MS};
use crate::fast_walk::fast_dir_stats;

const RECENCY_GUARD_MS: u64 = 7 * DAY_MS;
const MAX_DEPTH: usize = 6;
const DIR_SIZE_CAP: usize = 300_000;

const SWIFTPM_SAFE_SUBDIRS: &[&str] = &[
    "out",
    "index-build",
    "arm64-apple-macosx",
    "x86_64-apple-macosx",
    "aarch64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
];

#[derive(Clone, Debug)]
pub struct PurgeArtifact {
    pub project_path: String,
    pub path: String,
    pub kind: &'static str,
    pub size: u64,
    pub last_modified_ms: u64,
    pub recent: bool,
    pub selected_by_default: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PurgeScanResult {
    pub items: Vec<PurgeArtifact>,
    pub total_bytes: u64,
    pub skipped_reasons: Vec<String>,
}

pub fn default_project_roots() -> Vec<PathBuf> {
    let home = home_dir();
    #[cfg(target_os = "macos")]
    {
        vec![
            home.join("Projects"),
            home.join("Developer"),
            home.join("Code"),
            home.join("GitHub"),
            home.join("dev"),
            home.join("workspace"),
            home.join("Repos"),
            home.join("www"),
            home.join(".codex/worktrees"),
            home.join(".claude/worktrees"),
            home.join(".t3/worktrees"),
        ]
    }
    #[cfg(target_os = "windows")]
    {
        vec![
            home.join("Projects"),
            home.join(r"source\repos"),
            home.join("Code"),
            home.join("dev"),
            home.join("GitHub"),
            home.join("workspace"),
            home.join("Repos"),
            home.join(r".codex\worktrees"),
            home.join(r".claude\worktrees"),
            home.join(r".t3\worktrees"),
        ]
    }
    #[cfg(target_os = "linux")]
    {
        vec![
            home.join("Projects"),
            home.join("dev"),
            home.join("Code"),
            home.join("GitHub"),
            home.join("workspace"),
            home.join("Repos"),
            home.join("src"),
            home.join("www"),
            home.join(".codex/worktrees"),
            home.join(".claude/worktrees"),
            home.join(".t3/worktrees"),
        ]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        vec![home.join("Projects")]
    }
}

pub fn is_cloud_synced_root(path: &Path) -> bool {
    let s = path.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
    s.contains("/library/cloudstorage")
        || s.contains("/library/mobile documents")
        || s.contains("/onedrive")
        || s.contains("/dropbox")
        || s.contains("/google drive")
        || s.contains("/iclouddrive")
        || s.contains("/gvfs")
        || s.contains("/nextcloud")
}

fn is_keypair_filename(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    matches!(low.as_str(), "id_rsa" | "id_ed25519" | "id_ecdsa" | "id_dsa")
        || low.ends_with(".pem")
        || low.ends_with(".key")
        || low.ends_with(".p12")
        || low.ends_with(".jks")
}

/// Checks shallowly (bounded depth) whether `dir` contains a nested `.git` or deployment keypair.
pub fn has_protected_content(dir: &Path) -> Option<&'static str> {
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    let mut visited = 0usize;
    while let Some((cur, depth)) = stack.pop() {
        if depth > 4 || visited > 15_000 {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            visited += 1;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case(".git") {
                return Some("nested git repository");
            }
            if is_keypair_filename(&name) {
                return Some("contains keypair or credential file");
            }
            if depth < 4 {
                if let Ok(ft) = entry.file_type() {
                    if ft.is_dir() && !ft.is_symlink() {
                        stack.push((entry.path(), depth + 1));
                    }
                }
            }
        }
    }
    None
}

fn artifact_kind_for_dir(parent: &Path, name: &str) -> Option<&'static str> {
    match name {
        "node_modules" if parent.join("package.json").exists() => Some("node_modules"),
        "target" if parent.join("Cargo.toml").exists() => Some("rust-target"),
        "target" if parent.join("pom.xml").exists() => Some("maven-target"),
        "build" if parent.join("pubspec.yaml").exists() => Some("flutter-build"),
        ".dart_tool" => Some("dart-tool"),
        "build" if parent.join("build.gradle").exists() || parent.join("build.gradle.kts").exists() => {
            Some("gradle-build")
        }
        "Pods" if parent.join("Podfile").exists() => Some("cocoapods"),
        ".next" | ".nuxt" | ".output" | ".turbo" | ".svelte-kit" | ".angular" | ".parcel-cache"
        | ".astro" | ".expo" => Some("web-build"),
        ".venv" | "venv" if parent.join("pyproject.toml").exists() || parent.join("requirements.txt").exists() => {
            Some("python-venv")
        }
        "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache" | ".tox" | ".nox" => {
            Some("python-cache")
        }
        ".terraform" | ".terragrunt-cache" => Some("terraform"),
        ".zig-cache" | "zig-out" => Some("zig-build"),
        ".cxx" => Some("ndk-build"),
        "bin" | "obj" => {
            let has_dotnet = std::fs::read_dir(parent)
                .ok()
                .map(|rd| {
                    rd.flatten().any(|e| {
                        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                        n.ends_with(".csproj") || n.ends_with(".fsproj") || n.ends_with(".sln")
                    })
                })
                .unwrap_or(false);
            if has_dotnet {
                Some("dotnet-build")
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn scan_purge_artifacts(
    custom_roots: Option<&[PathBuf]>,
    progress: &CareProgressTracker,
) -> PurgeScanResult {
    let wl = load_whitelist().unwrap_or_default();
    let roots = match custom_roots {
        Some(r) if !r.is_empty() => r.to_vec(),
        _ => default_project_roots(),
    };
    scan_purge_in(&roots, &wl, now_ms(), progress)
}

pub fn scan_purge_in(
    roots: &[PathBuf],
    whitelist: &crate::cleaner::whitelist::Whitelist,
    now_ms_val: u64,
    progress: &CareProgressTracker,
) -> PurgeScanResult {
    let cutoff = now_ms_val.saturating_sub(RECENCY_GUARD_MS);
    let cancel = AtomicBool::new(progress.is_cancelled());
    let mut out = PurgeScanResult::default();
    let mut stack: Vec<(PathBuf, usize)> = Vec::new();

    for r in roots {
        if r.is_dir() && !is_cloud_synced_root(r) {
            stack.push((r.clone(), 0));
        }
    }

    while let Some((dir, depth)) = stack.pop() {
        if progress.is_cancelled() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
            break;
        }
        if depth > MAX_DEPTH || is_cloud_synced_root(&dir) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || is_cloud_synced_root(&p) {
                continue;
            }

            // Surgical SwiftPM `.build` handling: only offer rebuildable output subdirs.
            if name == ".build" && dir.join("Package.swift").exists() {
                for sub in SWIFTPM_SAFE_SUBDIRS {
                    let sp = p.join(sub);
                    if sp.is_dir() && !whitelist.is_path_protected(&sp) {
                        if let Some(reason) = has_protected_content(&sp) {
                            out.skipped_reasons.push(format!("{}: {reason}", sp.display()));
                            continue;
                        }
                        let stats = fast_dir_stats(&sp, &cancel, DIR_SIZE_CAP);
                        if stats.alloc_bytes == 0 {
                            continue;
                        }
                        let mod_ms = std::fs::symlink_metadata(&sp).ok().map(|m| mtime_ms(&m)).unwrap_or(0);
                        let recent = mod_ms == 0 || mod_ms >= cutoff;
                        out.total_bytes = out.total_bytes.saturating_add(stats.alloc_bytes);
                        out.items.push(PurgeArtifact {
                            project_path: dir.to_string_lossy().into_owned(),
                            path: sp.to_string_lossy().into_owned(),
                            kind: "swiftpm-build",
                            size: stats.alloc_bytes,
                            last_modified_ms: mod_ms,
                            recent,
                            selected_by_default: !recent,
                        });
                    }
                }
                continue;
            }

            if let Some(kind) = artifact_kind_for_dir(&dir, &name) {
                if whitelist.is_path_protected(&p) {
                    out.skipped_reasons
                        .push(format!("{}: Protected by whitelist", p.display()));
                    continue;
                }
                if let Some(reason) = has_protected_content(&p) {
                    out.skipped_reasons.push(format!("{}: {reason}", p.display()));
                    continue;
                }
                let stats = fast_dir_stats(&p, &cancel, DIR_SIZE_CAP);
                if stats.alloc_bytes == 0 {
                    continue;
                }
                let mod_ms = mtime_ms(&meta);
                let recent = mod_ms == 0 || mod_ms >= cutoff;
                out.total_bytes = out.total_bytes.saturating_add(stats.alloc_bytes);
                out.items.push(PurgeArtifact {
                    project_path: dir.to_string_lossy().into_owned(),
                    path: p.to_string_lossy().into_owned(),
                    kind,
                    size: stats.alloc_bytes,
                    last_modified_ms: mod_ms,
                    recent,
                    selected_by_default: !recent,
                });
                continue;
            }

            if depth < MAX_DEPTH {
                stack.push((p, depth + 1));
            }
        }
    }

    out.items.sort_by_key(|a| std::cmp::Reverse(a.size));
    progress.update("Done", out.items.len() as u64, out.items.len() as u64, None, true);
    out
}

/// Safely removes user-confirmed project artifact directories, failing closed if the whitelist
/// cannot be loaded, and logging the result to Operation History.
pub fn remove_purge_artifacts(paths: &[String], progress: &CareProgressTracker) -> Result<(u64, u64, u64), String> {
    let _guard = MutationGuard::try_acquire()
        .ok_or_else(|| "Another cleanup or system action is already running".to_string())?;
    let started = now_ms();
    let wl = load_whitelist()?;
    let total = paths.len() as u64;
    let mut freed = 0u64;
    let mut removed = 0u64;
    let mut failed = 0u64;

    for (idx, p_str) in paths.iter().enumerate() {
        if progress.is_cancelled() {
            break;
        }
        progress.update("Removing project artifacts", idx as u64, total, Some(p_str), false);
        let p = Path::new(p_str);
        if wl.is_path_protected(p) || is_cloud_synced_root(p) {
            failed += 1;
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(p) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            failed += 1;
            continue;
        }
        if has_protected_content(p).is_some() {
            failed += 1;
            continue;
        }
        let cancel = AtomicBool::new(false);
        let sz = fast_dir_stats(p, &cancel, DIR_SIZE_CAP).alloc_bytes;
        match std::fs::remove_dir_all(p) {
            Ok(()) => {
                freed = freed.saturating_add(sz);
                removed += 1;
            }
            Err(_) => failed += 1,
        }
    }

    record_operation(
        "purge",
        started,
        freed,
        removed,
        failed,
        0,
        &format!("Purged {removed} project artifact(s)"),
    );
    progress.update("Done", total, total, None, true);
    Ok((freed, removed, failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_nested_git_and_keypairs_and_swiftpm_checkouts() {
        let base = std::env::temp_dir().join(format!("dd_purge_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let proj = base.join("proj");
        let build_git = proj.join("build_with_git");
        let build_key = proj.join("build_with_key");
        std::fs::create_dir_all(build_git.join(".git")).unwrap();
        std::fs::create_dir_all(&build_key).unwrap();
        std::fs::write(build_key.join("deploy.pem"), b"secret").unwrap();

        assert_eq!(has_protected_content(&build_git), Some("nested git repository"));
        assert_eq!(has_protected_content(&build_key), Some("contains keypair or credential file"));

        let swift_proj = base.join("swift_pkg");
        std::fs::create_dir_all(swift_proj.join(".build/checkouts")).unwrap();
        std::fs::create_dir_all(swift_proj.join(".build/arm64-apple-macosx")).unwrap();
        std::fs::write(swift_proj.join("Package.swift"), b"// swift-tools-version:5.9").unwrap();
        std::fs::write(swift_proj.join(".build/arm64-apple-macosx/out.o"), vec![0u8; 4096]).unwrap();
        std::fs::write(swift_proj.join(".build/checkouts/dep.swift"), b"keep").unwrap();

        let prog = CareProgressTracker::new(std::sync::Arc::new(AtomicBool::new(false)));
        let res = scan_purge_in(std::slice::from_ref(&base), &Default::default(), now_ms(), &prog);
        assert!(res.items.iter().any(|i| i.path.ends_with("arm64-apple-macosx")));
        assert!(!res.items.iter().any(|i| i.path.contains("checkouts")));
        assert!(res.items.iter().all(|i| i.recent && !i.selected_by_default));

        let _ = std::fs::remove_dir_all(&base);
    }
}
