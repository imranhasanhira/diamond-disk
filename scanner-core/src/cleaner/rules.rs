//! Declarative cross-platform junk category registry and Space Map reclaimable byte roll-up.

use std::path::{Path, PathBuf};

use crate::care_task::CachedJunkRoot;
use crate::env::{home_dir, is_inside, is_real_dir, same_path};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use crate::env::DAY_MS;
#[cfg(target_os = "windows")]
use crate::env::{local_app_data, roaming_app_data, user_temp_dir};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CategoryKind {
    Cache,
    Downloads,
    Recycle,
}

#[derive(Clone, Debug)]
pub struct JunkRoot {
    pub path: PathBuf,
    /// Direct child names inside `path` owned by another category or protected from deletion.
    pub exclude: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct JunkDef {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub safe: bool,
    pub kind: CategoryKind,
    pub keep_newer_than_ms: Option<u64>,
    pub admin_note: Option<&'static str>,
}

impl JunkDef {
    pub fn resolve_roots(&self) -> Vec<JunkRoot> {
        let mut out: Vec<JunkRoot> = Vec::new();
        for (p, exc) in resolve_raw_roots(self.id) {
            if out.iter().any(|r| same_path(&r.path, &p)) {
                continue;
            }
            if is_real_dir(&p) {
                out.push(JunkRoot { path: p, exclude: exc });
            }
        }
        out
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
const PROFILE_CACHES: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "Service Worker/CacheStorage",
    "Service Worker/ScriptCache",
];
#[cfg(any(target_os = "macos", target_os = "windows"))]
const USER_DATA_CACHES: &[&str] = &["GrShaderCache", "ShaderCache", "GraphiteDawnCache"];

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
fn is_chromium_profile(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    if low == "default" || low == "guest profile" || low == "system profile" {
        return true;
    }
    if let Some(rest) = low.strip_prefix("profile ") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() && !ft.is_symlink() {
                out.push(entry.path());
            }
        }
    }
    out
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn chromium_caches(user_data: &Path) -> Vec<PathBuf> {
    if !is_real_dir(user_data) {
        return Vec::new();
    }
    let mut out: Vec<PathBuf> = USER_DATA_CACHES.iter().map(|c| user_data.join(c)).collect();
    for profile in subdirs(user_data) {
        let name = profile.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if is_chromium_profile(&name) {
            for rel in PROFILE_CACHES {
                out.push(profile.join(rel));
            }
        }
    }
    out
}

fn firefox_caches(profiles_dir: &Path) -> Vec<PathBuf> {
    subdirs(profiles_dir).into_iter().map(|p| p.join("cache2")).collect()
}

pub fn platform_categories() -> Vec<JunkDef> {
    #[cfg(target_os = "macos")]
    {
        vec![
            JunkDef {
                id: "mac-caches",
                name: "User caches",
                description: "Apps keep these to load faster and rebuild them when needed.",
                icon: "layers",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "mac-logs",
                name: "Logs",
                description: "Diagnostic logs apps write over time. Nothing needs them to run.",
                icon: "doc",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "browser-cache",
                name: "Browser caches",
                description: "Chrome, Safari, Firefox and others rebuild these as you browse. Logins and history stay.",
                icon: "globe",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "xcode",
                name: "Xcode leftovers",
                description: "DerivedData, old device support files and simulator caches. Xcode rebuilds them when needed.",
                icon: "chip",
                safe: false,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "dev-cache",
                name: "Developer caches",
                description: "npm, Yarn, pnpm, Cargo, Go, Maven, Bun, Pub, NuGet, uv, Playwright, Homebrew and Gradle caches.",
                icon: "code",
                safe: false,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "ai-models",
                name: "Local AI models",
                description: "Downloaded Ollama, LM Studio, Hugging Face and Whisper models. Review before removing.",
                icon: "chip",
                safe: false,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "trash",
                name: "Trash",
                description: "Files you already deleted. Emptying it removes them permanently.",
                icon: "trash",
                safe: false,
                kind: CategoryKind::Recycle,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "old-downloads",
                name: "Old downloads",
                description: "Files in Downloads untouched for 90+ days. They go to the Trash so you can restore them.",
                icon: "down",
                safe: false,
                kind: CategoryKind::Downloads,
                keep_newer_than_ms: None,
                admin_note: None,
            },
        ]
    }
    #[cfg(target_os = "windows")]
    {
        vec![
            JunkDef {
                id: "win-temp",
                name: "Temporary files",
                description: "Leftovers from installers and apps. Anything touched in the last day is kept.",
                icon: "file",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: Some(DAY_MS),
                admin_note: None,
            },
            JunkDef {
                id: "win-system-temp",
                name: "Windows temp",
                description: "System-wide temporary files. Files Windows still uses are skipped.",
                icon: "gear",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: Some(DAY_MS),
                admin_note: None,
            },
            JunkDef {
                id: "browser-cache",
                name: "Browser caches",
                description: "Chrome, Edge, Firefox and others rebuild these as you browse. Logins and history stay.",
                icon: "globe",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "app-cache",
                name: "App caches",
                description: "Discord, Slack, Teams, Spotify, VS Code and Zoom rebuild these on their own.",
                icon: "apps",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "crash-reports",
                name: "Crash dumps & error reports",
                description: "Memory dumps and error reports apps left behind after a crash.",
                icon: "warning",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "win-update",
                name: "Windows Update downloads",
                description: "Update installers Windows already used. Removing them needs admin rights.",
                icon: "history",
                safe: false,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: Some("Windows Update files need admin rights, so they were skipped"),
            },
            JunkDef {
                id: "dev-cache",
                name: "Developer caches",
                description: "npm, pip, Yarn, pnpm, Cargo, Go, Maven, Bun, Pub, NuGet, uv, Playwright, JetBrains and Gradle caches.",
                icon: "code",
                safe: false,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "ai-models",
                name: "Local AI models",
                description: "Downloaded Ollama, LM Studio, Hugging Face and Whisper models. Review before removing.",
                icon: "chip",
                safe: false,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "recycle-bin",
                name: "Recycle Bin",
                description: "Files you already deleted. Emptying it removes them permanently.",
                icon: "trash",
                safe: false,
                kind: CategoryKind::Recycle,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "old-downloads",
                name: "Old downloads",
                description: "Files in Downloads untouched for 90+ days. They go to the Recycle Bin so you can restore them.",
                icon: "down",
                safe: false,
                kind: CategoryKind::Downloads,
                keep_newer_than_ms: None,
                admin_note: None,
            },
        ]
    }
    #[cfg(target_os = "linux")]
    {
        vec![
            JunkDef {
                id: "linux-cache",
                name: "User caches",
                description: "Apps keep these to load faster and rebuild them when needed.",
                icon: "layers",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "browser-cache",
                name: "Browser caches",
                description: "Chrome, Chromium, Brave, Firefox and Vivaldi rebuild these as you browse.",
                icon: "globe",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "linux-logs",
                name: "User logs",
                description: "Application logs stored in your local state folder.",
                icon: "doc",
                safe: true,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: Some(DAY_MS),
                admin_note: None,
            },
            JunkDef {
                id: "dev-cache",
                name: "Developer caches",
                description: "npm, pip, Yarn, pnpm, Cargo, Go, Maven, Bun, Pub, NuGet, uv, Playwright, JetBrains and Gradle caches.",
                icon: "code",
                safe: false,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "ai-models",
                name: "Local AI models",
                description: "Downloaded Ollama, LM Studio, Hugging Face and Whisper models. Review before removing.",
                icon: "chip",
                safe: false,
                kind: CategoryKind::Cache,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "trash",
                name: "Trash",
                description: "Files you already deleted. Emptying it removes them permanently.",
                icon: "trash",
                safe: false,
                kind: CategoryKind::Recycle,
                keep_newer_than_ms: None,
                admin_note: None,
            },
            JunkDef {
                id: "old-downloads",
                name: "Old downloads",
                description: "Files in Downloads untouched for 90+ days. They go to the Trash so you can restore them.",
                icon: "down",
                safe: false,
                kind: CategoryKind::Downloads,
                keep_newer_than_ms: None,
                admin_note: None,
            },
        ]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "macos")]
const MAC_CACHE_EXCLUDES: &[&str] = &[
    // Owned by browser-cache
    "Google",
    "BraveSoftware",
    "Microsoft Edge",
    "Arc",
    "company.thebrowser.Browser",
    "com.apple.Safari",
    "Firefox",
    "Vivaldi",
    "com.operasoftware.Opera",
    // Owned by dev-cache
    "Yarn",
    "pip",
    "pnpm",
    "go-build",
    "ms-playwright",
    "node-gyp",
    "Homebrew",
    "JetBrains",
    "CocoaPods",
    // Protected sync & transfer state (never delete!)
    "com.apple.bird",
    "CloudKit",
    "com.apple.cloudd",
    "com.apple.nsurlsessiond",
    "com.apple.akd",
    "FamilyCircle",
];

fn resolve_raw_roots(id: &str) -> Vec<(PathBuf, Vec<String>)> {
    let home = home_dir();
    #[cfg(target_os = "macos")]
    {
        let lib = home.join("Library");
        let support = lib.join("Application Support");
        let caches = lib.join("Caches");
        match id {
            "mac-caches" => vec![(
                caches,
                MAC_CACHE_EXCLUDES.iter().map(|s| s.to_string()).collect(),
            )],
            "mac-logs" => vec![(lib.join("Logs"), Vec::new())],
            "browser-cache" => {
                let mut paths = vec![
                    caches.join("Google/Chrome"),
                    caches.join("BraveSoftware/Brave-Browser"),
                    caches.join("Microsoft Edge"),
                    caches.join("Arc"),
                    caches.join("company.thebrowser.Browser"),
                    caches.join("com.apple.Safari"),
                    caches.join("Vivaldi"),
                    caches.join("com.operasoftware.Opera"),
                ];
                for u in [
                    support.join("Google/Chrome"),
                    support.join("BraveSoftware/Brave-Browser"),
                    support.join("Microsoft Edge"),
                    support.join("Arc/User Data"),
                    support.join("Vivaldi"),
                ] {
                    paths.extend(chromium_caches(&u));
                }
                paths.extend(firefox_caches(&caches.join("Firefox/Profiles")));
                paths.into_iter().map(|p| (p, Vec::new())).collect()
            }
            "xcode" => vec![
                (lib.join("Developer/Xcode/DerivedData"), Vec::new()),
                (lib.join("Developer/Xcode/iOS DeviceSupport"), Vec::new()),
                (lib.join("Developer/CoreSimulator/Caches"), Vec::new()),
            ],
            "dev-cache" => vec![
                (home.join(".npm/_cacache"), Vec::new()),
                (caches.join("Yarn"), Vec::new()),
                (lib.join("pnpm/store"), Vec::new()),
                (caches.join("pnpm"), Vec::new()),
                (caches.join("pip"), Vec::new()),
                (home.join(".gradle/caches"), Vec::new()),
                (home.join(".cargo/registry/cache"), Vec::new()),
                (home.join(".cargo/git/checkouts"), Vec::new()),
                (home.join("go/pkg/mod"), Vec::new()),
                (caches.join("go-build"), Vec::new()),
                (home.join(".m2/repository"), Vec::new()),
                (home.join(".bun/install/cache"), Vec::new()),
                (home.join(".pub-cache"), Vec::new()),
                (home.join(".nuget/packages"), Vec::new()),
                (home.join(".cache/uv"), Vec::new()),
                (caches.join("ms-playwright"), Vec::new()),
                (caches.join("node-gyp"), Vec::new()),
                (caches.join("Homebrew"), Vec::new()),
                (caches.join("JetBrains"), Vec::new()),
                (caches.join("CocoaPods"), Vec::new()),
            ],
            "ai-models" => vec![
                (home.join(".ollama/models"), Vec::new()),
                (home.join(".lmstudio/models"), Vec::new()),
                (home.join(".cache/huggingface/hub"), Vec::new()),
                (home.join(".cache/whisper"), Vec::new()),
            ],
            _ => Vec::new(),
        }
    }
    #[cfg(target_os = "windows")]
    {
        let l = local_app_data();
        let r = roaming_app_data();
        let win_dir = PathBuf::from(
            std::env::var_os("SystemRoot")
                .or_else(|| std::env::var_os("windir"))
                .unwrap_or_else(|| r"C:\Windows".into()),
        );
        let program_data = PathBuf::from(
            std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into()),
        );
        let app_cache = |base: PathBuf| -> Vec<PathBuf> {
            ["Cache", "Code Cache", "GPUCache", r"Service Worker\CacheStorage"]
                .iter()
                .map(|c| base.join(c))
                .collect()
        };
        match id {
            "win-temp" => vec![(user_temp_dir(), Vec::new())],
            "win-system-temp" => vec![(win_dir.join("Temp"), Vec::new())],
            "browser-cache" => {
                let mut paths = Vec::new();
                for u in [
                    l.join(r"Google\Chrome\User Data"),
                    l.join(r"Microsoft\Edge\User Data"),
                    l.join(r"BraveSoftware\Brave-Browser\User Data"),
                    l.join(r"Vivaldi\User Data"),
                ] {
                    paths.extend(chromium_caches(&u));
                }
                for opera in ["Opera Stable", "Opera GX Stable"] {
                    for base in [l.join("Opera Software").join(opera), r.join("Opera Software").join(opera)] {
                        for rel in PROFILE_CACHES {
                            paths.push(base.join(rel));
                        }
                    }
                }
                paths.extend(firefox_caches(&l.join(r"Mozilla\Firefox\Profiles")));
                paths.into_iter().map(|p| (p, Vec::new())).collect()
            }
            "app-cache" => {
                let mut paths = Vec::new();
                paths.extend(app_cache(r.join("discord")));
                paths.extend(app_cache(r.join("Slack")));
                paths.extend(app_cache(r.join(r"Microsoft\Teams")));
                paths.push(r.join(r"Microsoft\Teams\tmp"));
                paths.extend(app_cache(l.join(r"Packages\MSTeams_8wekyb3d8bbwe\LocalCache\Microsoft\MSTeams\EBWebView\Default")));
                paths.push(l.join(r"Spotify\Data"));
                paths.push(l.join(r"Packages\SpotifyAB.SpotifyMusic_zpdnekdrzrea0\LocalCache\Spotify\Data"));
                paths.extend(app_cache(r.join("Code")));
                paths.push(r.join(r"Code\CachedData"));
                paths.push(r.join(r"Code\CachedExtensionVSIXs"));
                paths.push(r.join(r"Zoom\logs"));
                paths.into_iter().map(|p| (p, Vec::new())).collect()
            }
            "crash-reports" => vec![
                (l.join("CrashDumps"), Vec::new()),
                (l.join(r"Microsoft\Windows\WER\ReportArchive"), Vec::new()),
                (l.join(r"Microsoft\Windows\WER\ReportQueue"), Vec::new()),
                (program_data.join(r"Microsoft\Windows\WER\ReportArchive"), Vec::new()),
                (program_data.join(r"Microsoft\Windows\WER\ReportQueue"), Vec::new()),
            ],
            "win-update" => vec![(win_dir.join(r"SoftwareDistribution\Download"), Vec::new())],
            "dev-cache" => vec![
                (l.join("npm-cache"), Vec::new()),
                (r.join("npm-cache"), Vec::new()),
                (l.join(r"pip\cache"), Vec::new()),
                (l.join(r"Yarn\Cache"), Vec::new()),
                (l.join(r"pnpm\store"), Vec::new()),
                (l.join("pnpm-store"), Vec::new()),
                (home.join(r".gradle\caches"), Vec::new()),
                (home.join(r".cargo\registry\cache"), Vec::new()),
                (home.join(r".cargo\git\checkouts"), Vec::new()),
                (home.join(r"go\pkg\mod"), Vec::new()),
                (l.join("go-build"), Vec::new()),
                (home.join(r".m2\repository"), Vec::new()),
                (home.join(r".bun\install\cache"), Vec::new()),
                (l.join(r"Pub\Cache"), Vec::new()),
                (home.join(r".nuget\packages"), Vec::new()),
                (l.join(r"uv\cache"), Vec::new()),
                (l.join("ms-playwright"), Vec::new()),
                (l.join("node-gyp"), Vec::new()),
                (l.join("JetBrains"), Vec::new()),
            ],
            "ai-models" => vec![
                (home.join(r".ollama\models"), Vec::new()),
                (home.join(r".lmstudio\models"), Vec::new()),
                (home.join(r".cache\huggingface\hub"), Vec::new()),
                (home.join(r".cache\whisper"), Vec::new()),
            ],
            _ => Vec::new(),
        }
    }
    #[cfg(target_os = "linux")]
    {
        let cache = home.join(".cache");
        match id {
            "linux-cache" => vec![(
                cache,
                vec![
                    "google-chrome",
                    "chromium",
                    "BraveSoftware",
                    "mozilla",
                    "vivaldi",
                    "pip",
                    "yarn",
                    "go-build",
                    "uv",
                    "ms-playwright",
                    "node-gyp",
                    "JetBrains",
                    "huggingface",
                    "whisper",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
            )],
            "browser-cache" => {
                let mut paths = vec![
                    cache.join("google-chrome"),
                    cache.join("chromium"),
                    cache.join("BraveSoftware"),
                    cache.join("vivaldi"),
                ];
                paths.extend(firefox_caches(&cache.join("mozilla/firefox")));
                paths.into_iter().map(|p| (p, Vec::new())).collect()
            }
            "linux-logs" => vec![(home.join(".local/state"), Vec::new())],
            "dev-cache" => vec![
                (home.join(".npm/_cacache"), Vec::new()),
                (cache.join("pip"), Vec::new()),
                (cache.join("yarn"), Vec::new()),
                (home.join(".local/share/pnpm/store"), Vec::new()),
                (home.join(".gradle/caches"), Vec::new()),
                (home.join(".cargo/registry/cache"), Vec::new()),
                (home.join(".cargo/git/checkouts"), Vec::new()),
                (home.join("go/pkg/mod"), Vec::new()),
                (cache.join("go-build"), Vec::new()),
                (home.join(".m2/repository"), Vec::new()),
                (home.join(".bun/install/cache"), Vec::new()),
                (home.join(".pub-cache"), Vec::new()),
                (home.join(".nuget/packages"), Vec::new()),
                (cache.join("uv"), Vec::new()),
                (cache.join("ms-playwright"), Vec::new()),
                (cache.join("node-gyp"), Vec::new()),
                (cache.join("JetBrains"), Vec::new()),
            ],
            "ai-models" => vec![
                (home.join(".ollama/models"), Vec::new()),
                (home.join(".lmstudio/models"), Vec::new()),
                (cache.join("huggingface/hub"), Vec::new()),
                (cache.join("whisper"), Vec::new()),
            ],
            _ => Vec::new(),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (home, id, DAY_MS, local_app_data(), roaming_app_data(), user_temp_dir());
        Vec::new()
    }
}

/// Fast O(K_junk_roots) roll-up returning cached reclaimable bytes inside or equal to `path`.
pub fn reclaimable_bytes_for_path(path: &Path, roots: &[CachedJunkRoot]) -> u64 {
    let mut total = 0u64;
    for r in roots {
        let rp = Path::new(&r.path);
        if same_path(path, rp) || is_inside(path, rp) {
            total = total.saturating_add(r.bytes);
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_profile_matching() {
        assert!(is_chromium_profile("Default"));
        assert!(is_chromium_profile("Profile 1"));
        assert!(is_chromium_profile("Profile 42"));
        assert!(is_chromium_profile("Guest Profile"));
        assert!(!is_chromium_profile("Snapshots"));
        assert!(!is_chromium_profile("Profile abc"));
    }

    #[test]
    fn reclaimable_rollup_sums_descendants() {
        let roots = vec![
            CachedJunkRoot { path: "/Users/a/Library/Caches/Foo".into(), bytes: 100 },
            CachedJunkRoot { path: "/Users/a/Library/Logs".into(), bytes: 50 },
            CachedJunkRoot { path: "/Users/a/Downloads".into(), bytes: 25 },
        ];
        assert_eq!(reclaimable_bytes_for_path(Path::new("/Users/a/Library"), &roots), 150);
        assert_eq!(reclaimable_bytes_for_path(Path::new("/Users/a"), &roots), 175);
        assert_eq!(reclaimable_bytes_for_path(Path::new("/Users/a/Library/Caches/Foo"), &roots), 100);
        assert_eq!(reclaimable_bytes_for_path(Path::new("/Users/b"), &roots), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_caches_excludes_sync_state_dirs() {
        for kept in ["com.apple.bird", "CloudKit", "com.apple.cloudd", "com.apple.nsurlsessiond", "com.apple.akd", "FamilyCircle"] {
            assert!(MAC_CACHE_EXCLUDES.contains(&kept), "missing exclude: {kept}");
        }
    }
}
