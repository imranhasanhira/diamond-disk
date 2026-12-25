//! Local JSONL operation history audit log with 5 MB rotation.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "windows"))]
use crate::env::home_dir;
use crate::env::now_ms;
use crate::json::JsonWriter;

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub run_id: String,
    pub started_at_ms: u64,
    pub ended_at_ms: u64,
    pub operation: String,
    pub freed_bytes: u64,
    pub removed_count: u64,
    pub failed_count: u64,
    pub skipped_count: u64,
    pub summary: String,
}

pub fn history_file_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Application Support/DiamondDisk/history.jsonl")
    }
    #[cfg(target_os = "windows")]
    {
        crate::env::local_app_data().join(r"DiamondDisk\history.jsonl")
    }
    #[cfg(target_os = "linux")]
    {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home_dir().join(".local/share"));
        base.join("diamonddisk/history.jsonl")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        home_dir().join(".local/share/diamonddisk/history.jsonl")
    }
}

fn rotate_if_needed(path: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.len() >= MAX_LOG_BYTES {
        let rotated = path.with_extension("jsonl.1");
        let _ = std::fs::rename(path, rotated);
    }
}

pub fn record_history_to(path: &Path, entry: &HistoryEntry) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create history directory: {e}"))?;
    }
    rotate_if_needed(path);
    let mut w = JsonWriter::with_capacity(256);
    w.begin_object()
        .kv_str("runId", &entry.run_id)
        .kv_u64("startedAtMs", entry.started_at_ms)
        .kv_u64("endedAtMs", entry.ended_at_ms)
        .kv_str("operation", &entry.operation)
        .kv_u64("freedBytes", entry.freed_bytes)
        .kv_u64("removedCount", entry.removed_count)
        .kv_u64("failedCount", entry.failed_count)
        .kv_u64("skippedCount", entry.skipped_count)
        .kv_str("summary", &entry.summary)
        .end_object();
    let line = w.finish();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("Could not open history log: {e}"))?;
    writeln!(file, "{line}").map_err(|e| format!("Could not write history entry: {e}"))
}

pub fn record_operation(
    operation: &str,
    started_at_ms: u64,
    freed_bytes: u64,
    removed_count: u64,
    failed_count: u64,
    skipped_count: u64,
    summary: &str,
) {
    let ended = now_ms();
    let entry = HistoryEntry {
        run_id: format!("{operation}-{started_at_ms}"),
        started_at_ms,
        ended_at_ms: ended.max(started_at_ms),
        operation: operation.to_string(),
        freed_bytes,
        removed_count,
        failed_count,
        skipped_count,
        summary: summary.to_string(),
    };
    let _ = record_history_to(&history_file_path(), &entry);
}

/// Reads the newest `limit` valid JSONL lines from `path` (newest first), skipping truncated lines.
pub fn read_history_json_lines(path: &Path, limit: usize) -> Vec<String> {
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let reader = std::io::BufReader::new(file);
    let mut valid = Vec::new();
    for line in reader.lines().map_while(Result::ok) {
        let t = line.trim();
        if t.starts_with('{') && t.ends_with('}') {
            valid.push(t.to_string());
        }
    }
    valid.reverse();
    valid.truncate(limit.max(1));
    valid
}

pub fn read_history_json(limit: usize) -> String {
    let lines = read_history_json_lines(&history_file_path(), limit);
    format!("[{}]", lines.join(","))
}

pub fn clear_history() -> Result<(), String> {
    let path = history_file_path();
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("Could not clear history: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_reads_newest_first_and_ignores_truncated_tail() {
        let base = std::env::temp_dir().join(format!("dd_hist_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let log = base.join("history.jsonl");
        let e1 = HistoryEntry {
            run_id: "r1".into(),
            started_at_ms: 1000,
            ended_at_ms: 1050,
            operation: "cleanup".into(),
            freed_bytes: 1024,
            removed_count: 2,
            failed_count: 0,
            skipped_count: 0,
            summary: "Caches".into(),
        };
        let e2 = HistoryEntry {
            run_id: "r2".into(),
            started_at_ms: 2000,
            ended_at_ms: 2020,
            operation: "purge".into(),
            freed_bytes: 4096,
            removed_count: 1,
            failed_count: 0,
            skipped_count: 0,
            summary: "node_modules".into(),
        };
        record_history_to(&log, &e1).unwrap();
        record_history_to(&log, &e2).unwrap();
        let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
        write!(f, "{{\"runId\":\"broken\"").unwrap();

        let lines = read_history_json_lines(&log, 10);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\"r2\""));
        assert!(lines[1].contains("\"r1\""));
        let _ = std::fs::remove_dir_all(&base);
    }
}
