//! Strictly offline, read-only local Git worktree inspector.
//! Never fetches, pushes, deletes, runs hooks, or invokes network protocols.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct WorktreeReview {
    pub path: String,
    pub branch: String,
    pub local_state: String,
    pub remote_state: String,
    pub verdict: String,
    pub safe_to_review: bool,
}

impl WorktreeReview {
    fn unknown(path: &Path) -> Self {
        Self {
            path: path.to_string_lossy().into_owned(),
            branch: "Unknown branch".to_string(),
            local_state: "Local state unknown".to_string(),
            remote_state: "Remote state unknown".to_string(),
            verdict: "Keep · incomplete checks".to_string(),
            safe_to_review: false,
        }
    }
}

fn git_binary() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "/usr/bin/git"
    }
    #[cfg(target_os = "windows")]
    {
        if Path::new(r"C:\Program Files\Git\cmd\git.exe").exists() {
            r"C:\Program Files\Git\cmd\git.exe"
        } else {
            "git.exe"
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "git"
    }
}

fn run_git_offline(dir: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = Command::new(git_binary());
    cmd.env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null", "-C"])
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let out = child.wait_with_output().ok()?;
                return Some(String::from_utf8_lossy(&out.stdout).trim().to_string());
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    }
}

pub fn inspect_worktree(path: &Path) -> WorktreeReview {
    let mut r = WorktreeReview::unknown(path);
    let timeout = Duration::from_secs(6);
    let Some(git_dir_str) = run_git_offline(path, &["rev-parse", "--absolute-git-dir"], timeout) else {
        return r;
    };
    let normalized = git_dir_str.replace('\\', "/");
    let git_dir = Path::new(&git_dir_str);
    if !normalized.contains("/worktrees/") || !git_dir.join("commondir").exists() {
        return r;
    }

    let Some(head) = run_git_offline(path, &["rev-parse", "--verify", "HEAD"], timeout) else {
        return r;
    };
    let branch = run_git_offline(path, &["branch", "--show-current"], timeout).unwrap_or_default();
    r.branch = if branch.is_empty() {
        "Detached HEAD".to_string()
    } else {
        branch.clone()
    };

    let locked = git_dir.join("locked").exists();
    let in_progress = [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_LOG",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "index.lock",
    ]
    .iter()
    .any(|m| git_dir.join(m).exists());

    if let Some(status) = run_git_offline(
        path,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=normal",
            "--ignored=matching",
            "--ignore-submodules=none",
        ],
        timeout,
    ) {
        r.local_state = "Clean".to_string();
        for line in status.lines().filter(|l| !l.is_empty()) {
            if line.starts_with("!! ") {
                r.local_state = "Ignored files present".to_string();
            } else {
                r.local_state = "Local changes or untracked files".to_string();
                break;
            }
        }
    }

    let upstream = run_git_offline(path, &["rev-parse", "--symbolic-full-name", "@{upstream}"], timeout)
        .unwrap_or_default();
    if upstream.starts_with("refs/remotes/") {
        if let Some(n) = run_git_offline(path, &["rev-list", "--count", "@{upstream}..HEAD"], timeout) {
            r.remote_state = if n == "0" {
                "On upstream · cached".to_string()
            } else {
                format!("{n} ahead of upstream · cached")
            };
        }
    } else if let Some(refs) = run_git_offline(path, &["branch", "-r", "--contains", &head], timeout) {
        r.remote_state = if refs.is_empty() {
            "No cached remote contains HEAD".to_string()
        } else {
            "On a remote branch · cached".to_string()
        };
    }

    if locked {
        r.verdict = "Keep · locked worktree".to_string();
    } else if in_progress {
        r.verdict = "Keep · Git operation in progress".to_string();
    } else if branch.is_empty() {
        r.verdict = "Keep · detached HEAD".to_string();
    } else if r.local_state != "Clean" {
        r.verdict = "Keep · inspect local files".to_string();
    } else if r.remote_state.contains("ahead") {
        r.verdict = "Keep · commits ahead".to_string();
    } else {
        r.verdict = "Clean · review for removal".to_string();
        r.safe_to_review = true;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_worktree_returns_conservative_keep_verdict() {
        let r = inspect_worktree(Path::new("/tmp"));
        assert!(!r.safe_to_review);
        assert!(r.verdict.starts_with("Keep"));
    }

    #[test]
    fn detects_clean_vs_dirty_linked_worktree() {
        let base = std::env::temp_dir().join(format!("dd_wt_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let main_repo = base.join("main");
        let wt_dir = base.join("wt1");
        std::fs::create_dir_all(&main_repo).unwrap();

        let ok = Command::new(git_binary())
            .args(["init", "-b", "main"])
            .current_dir(&main_repo)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return;
        }
        std::fs::write(main_repo.join("a.txt"), b"hello").unwrap();
        let _ = Command::new(git_binary())
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "add", "a.txt"])
            .current_dir(&main_repo)
            .status();
        let _ = Command::new(git_binary())
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-m", "init"])
            .current_dir(&main_repo)
            .status();
        let added = Command::new(git_binary())
            .args(["worktree", "add", "-b", "feat"])
            .arg(&wt_dir)
            .current_dir(&main_repo)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !added {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }

        let clean = inspect_worktree(&wt_dir);
        assert_eq!(clean.branch, "feat");
        assert_eq!(clean.local_state, "Clean");
        assert!(clean.safe_to_review);

        std::fs::write(wt_dir.join("dirty.txt"), b"wip").unwrap();
        let dirty = inspect_worktree(&wt_dir);
        assert_eq!(dirty.local_state, "Local changes or untracked files");
        assert!(!dirty.safe_to_review);

        let _ = std::fs::remove_dir_all(&base);
    }
}
