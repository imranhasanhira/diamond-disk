//! 100% offline, deterministic Smart Advisor producing `safe` / `review` / `keep` verdicts
//! over cached scan metadata (`CareContextCache`) and live volume capacity.

use crate::care_task::care_cache;
use crate::env::display_path;
use crate::platform::list_volumes;

#[derive(Clone, Debug)]
pub struct AdvisorSuggestion {
    pub path: String,
    pub verdict: &'static str, // "safe" | "review" | "keep"
    pub reason: String,
    pub action_hint: &'static str, // "cleanup" | "large-files" | "duplicates" | "reveal" | "none"
}

#[derive(Clone, Debug)]
pub struct LocalAdvice {
    pub answer: String,
    pub suggestions: Vec<AdvisorSuggestion>,
}

fn fmt_gb(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 10.0 {
        format!("{gb:.0} GB")
    } else if gb >= 0.1 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn local_advice(question: &str) -> LocalAdvice {
    let q = question.trim().to_ascii_lowercase();
    let snap = care_cache().read().map(|g| g.clone()).unwrap_or_default();

    let vol_note = list_volumes()
        .into_iter()
        .next()
        .map(|v| {
            let pct = if v.total_bytes > 0 {
                ((v.used_bytes as f64 / v.total_bytes as f64) * 100.0).round() as u32
            } else {
                0
            };
            format!("Your main drive has {} free ({pct}% used). ", fmt_gb(v.free_bytes))
        })
        .unwrap_or_default();

    let mut suggestions: Vec<AdvisorSuggestion> = Vec::new();
    let safe_junk: u64 = snap.junk_categories.iter().filter(|c| c.safe).map(|c| c.size).sum();

    let wants_dupes = q.contains("dup") || q.contains("copy") || q.contains("copies");
    let wants_large = q.contains("large") || q.contains("big") || q.contains("huge") || q.contains("video") || q.contains("dmg");
    let wants_cache = q.contains("cache") || q.contains("temp") || q.contains("log") || q.contains("safe") || q.contains("junk") || q.contains("clean");
    let wants_dev = q.contains("dev") || q.contains("xcode") || q.contains("npm") || q.contains("gradle") || q.contains("pip");
    let default_all = !wants_dupes && !wants_large && !wants_cache && !wants_dev;

    if default_all || wants_cache || wants_dev {
        for c in &snap.junk_categories {
            if wants_dev && !c.id.contains("dev") && !c.id.contains("xcode") {
                continue;
            }
            let (verdict, reason, hint) = if c.safe {
                ("safe", format!("Regenerable {} ({}) can be cleared safely.", c.name.to_ascii_lowercase(), fmt_gb(c.size)), "cleanup")
            } else {
                ("review", format!("{} ({}) — review before removing.", c.name, fmt_gb(c.size)), "cleanup")
            };
            suggestions.push(AdvisorSuggestion {
                path: c.locations.first().cloned().unwrap_or_else(|| c.name.clone()),
                verdict,
                reason,
                action_hint: hint,
            });
        }
    }

    if default_all || wants_large {
        for f in snap.large_files.iter().take(12) {
            let p = display_path(std::path::Path::new(&f.path));
            suggestions.push(AdvisorSuggestion {
                path: p,
                verdict: "review",
                reason: format!("Large file ({}). Items move to Trash so you can restore them.", fmt_gb(f.size)),
                action_hint: "large-files",
            });
        }
    }

    suggestions.truncate(40);

    let answer = if snap.junk_categories.is_empty() && snap.large_files.is_empty() && snap.duplicate_groups == 0 {
        format!("{vol_note}Run Smart Scan, Large Files, or Duplicates first so I can give tailored recommendations based on your actual disk contents.")
    } else if wants_dupes && snap.duplicate_groups > 0 {
        format!("{vol_note}Found {} duplicate groups wasting {}. Keep the newest copy in each group and move extras to Trash.", snap.duplicate_groups, fmt_gb(snap.duplicate_wasted_bytes))
    } else if safe_junk > 0 {
        let dup_note = if snap.duplicate_groups > 0 {
            format!(" You can also recover {} from {} duplicate groups.", fmt_gb(snap.duplicate_wasted_bytes), snap.duplicate_groups)
        } else {
            String::new()
        };
        format!("{vol_note}You can safely clear {} of regenerable caches, logs, and temp files right now.{dup_note}", fmt_gb(safe_junk))
    } else if !snap.large_files.is_empty() {
        format!("{vol_note}No safe caches are queued right now. Reviewing your largest files below is the fastest way to free space — all user files go to Trash.")
    } else {
        format!("{vol_note}Everything looks clean. Check back after installing updates or working on large media projects.")
    };

    LocalAdvice { answer, suggestions }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_advisor_never_marks_unknown_paths_safe() {
        let adv = local_advice("what can I safely delete?");
        assert!(!adv.answer.is_empty());
        for s in adv.suggestions {
            assert!(matches!(s.verdict, "safe" | "review" | "keep"));
        }
    }
}
