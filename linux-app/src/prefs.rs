use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub size_binary: bool,
    pub show_hidden: bool,
    pub default_trash: bool,
    pub excluded_paths: Vec<String>,
    pub thread_override: u8,
    pub palette: String,
    pub theme: String,
    pub background_style: String,
    pub large_file_min_mb: u64,
    pub confirm_before_clean: bool,
    pub visualization: String,
    pub pane_layout: String,
    pub browser: String,
    pub truncation: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            size_binary: false,
            show_hidden: true,
            default_trash: true,
            excluded_paths: Vec::new(),
            thread_override: 0,
            palette: "Vibrant".into(),
            theme: "System".into(),
            background_style: "Mist".into(),
            large_file_min_mb: 500,
            confirm_before_clean: true,
            visualization: "Sunburst".into(),
            pane_layout: "Split".into(),
            browser: "Tree".into(),
            truncation: "Middle".into(),
        }
    }
}

impl Prefs {
    pub fn path() -> PathBuf {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        PathBuf::from(home).join(".config/diamonddisk/prefs.json")
    }

    pub fn load() -> Self {
        fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(dir) = Self::path().parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = fs::write(Self::path(), s);
        }
    }

    pub fn format_bytes(&self, bytes: u64) -> String {
        let (div, unit) = if self.size_binary {
            (1024.0, ["B", "KiB", "MiB", "GiB", "TiB"])
        } else {
            (1000.0, ["B", "KB", "MB", "GB", "TB"])
        };
        let mut v = bytes as f64;
        let mut i = 0;
        while v >= div && i < unit.len() - 1 {
            v /= div;
            i += 1;
        }
        if i == 0 {
            format!("{bytes} B")
        } else {
            format!("{v:.2} {}", unit[i])
        }
    }
}
