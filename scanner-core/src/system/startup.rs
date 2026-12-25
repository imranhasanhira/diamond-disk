//! Cross-platform Startup Items manager ("Speed"):
//! - macOS: LaunchAgents via native CoreFoundation plist + `launchctl` (safe label allowlist)
//! - Windows: native `windows-sys` Registry (`Run`/`Run32` + `StartupApproved`) & Startup folder
//! - Linux: XDG `~/.config/autostart/*.desktop` & `/etc/xdg/autostart/*.desktop`

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::care_task::MutationGuard;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupImpact {
    High,
    Medium,
    Low,
}

impl StartupImpact {
    pub fn as_str(self) -> &'static str {
        match self {
            StartupImpact::High => "high",
            StartupImpact::Medium => "medium",
            StartupImpact::Low => "low",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            StartupImpact::High => 0,
            StartupImpact::Medium => 1,
            StartupImpact::Low => 2,
        }
    }
}

#[derive(Clone, Debug)]
pub struct StartupItem {
    pub id: String,
    pub name: String,
    pub command: String,
    pub location: String,
    pub enabled: bool,
    pub impact: StartupImpact,
    pub can_toggle: bool,
    pub needs_admin: bool,
    pub target_missing: bool,
}

/// Checks whether the primary executable path referenced by `command` exists locally.
pub fn is_command_target_missing(command: &str) -> bool {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return false;
    }
    let exe = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    };
    if exe.is_empty() {
        return false;
    }
    // Only flag absolute paths so bare PATH commands aren't falsely marked missing.
    if exe.starts_with('/') || (exe.len() >= 3 && exe.as_bytes()[1] == b':') {
        return !std::path::Path::new(exe).exists();
    }
    false
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
enum StartupTarget {
    #[cfg(target_os = "macos")]
    Mac { label: String, plist: String, elevated: bool },
    #[cfg(target_os = "windows")]
    Win { approved_key: String, value_name: String, hklm: bool, elevated: bool },
    #[cfg(target_os = "linux")]
    Linux { file_name: String, src_path: std::path::PathBuf },
}

static TARGETS: OnceLock<Mutex<HashMap<String, StartupTarget>>> = OnceLock::new();

fn targets() -> &'static Mutex<HashMap<String, StartupTarget>> {
    TARGETS.get_or_init(|| Mutex::new(HashMap::new()))
}

const HEAVY_TOKENS: &[&str] = &[
    "teams", "msteams", "discord", "spotify", "steam", "epic games", "epicgames",
    "origin", "battle.net", "onedrive", "dropbox", "google drive", "googledrivefs",
    "adobe", "creative cloud", "creativecloud", "zoom", "slack", "skype", "opera",
    "edgeautolaunch", "msedge", "docker", "ubisoft", "riot", "telegram", "whatsapp",
    "icloud", "nvidia broadcast", "razer", "logi options", "logioptions",
];

const LIGHT_TOKENS: &[&str] = &[
    "update", "updater", "helper", "crashpad", "notifier", "securityhealth", "ctfmon",
    "agent", "tray", "launchhelper", "launchdhelper", "keystone", "bluetooth", "audio",
    "realtek", "synaptics",
];

pub fn classify_impact(name: &str, command: &str) -> StartupImpact {
    let hay = format!("{name} {command}").to_ascii_lowercase();
    if HEAVY_TOKENS.iter().any(|t| hay.contains(t)) {
        StartupImpact::High
    } else if LIGHT_TOKENS.iter().any(|t| hay.contains(t)) {
        StartupImpact::Low
    } else {
        StartupImpact::Medium
    }
}

pub fn pretty_name(raw_name: &str, command: &str) -> String {
    let mut name = raw_name.to_string();
    if let Some(pos) = name.rfind('_') {
        let tail = &name[pos + 1..];
        if tail.len() >= 16 && tail.bytes().all(|b| b.is_ascii_hexdigit()) {
            name.truncate(pos);
        }
    }
    if let Some(rest) = name.strip_prefix("electron.app.") {
        name = rest.to_string();
    }
    let low = name.to_ascii_lowercase();
    if low == "microsoftedgeautolaunch" {
        return "Microsoft Edge".to_string();
    }
    if low == "googlechromeautolaunch" {
        return "Google Chrome".to_string();
    }
    if name.trim().is_empty() {
        return command
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(raw_name)
            .trim_matches('"')
            .to_string();
    }
    name
}

pub fn is_safe_label(label: &str) -> bool {
    if label.is_empty() || label.len() > 200 {
        return false;
    }
    let first = label.as_bytes()[0];
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    label
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn is_safe_plist_name(name: &str) -> bool {
    if !name.ends_with(".plist") || name.len() > 206 {
        return false;
    }
    let first = name.as_bytes()[0];
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    name.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'.' | b'_' | b'-'))
}

pub fn list_startup_items() -> Vec<StartupItem> {
    if let Ok(mut map) = targets().lock() {
        map.clear();
    }
    let mut items = list_platform_startup();
    items.sort_by(|a, b| {
        a.impact
            .rank()
            .cmp(&b.impact.rank())
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    items
}

pub fn set_startup_item(id: &str, enabled: bool) -> Result<Vec<StartupItem>, String> {
    let _guard = MutationGuard::try_acquire()
        .ok_or_else(|| "Another system action is already running".to_string())?;
    let target = targets()
        .lock()
        .ok()
        .and_then(|m| m.get(id).cloned())
        .ok_or_else(|| "This startup item cannot be changed".to_string())?;

    apply_target(target, enabled)?;
    Ok(list_startup_items())
}

#[cfg(target_os = "macos")]
fn list_platform_startup() -> Vec<StartupItem> {
    use std::collections::HashSet;
    use std::time::Duration;
    use crate::env::{home_dir, run_command_timeout};
    use crate::system::plist::{get_bool, get_str, get_str_array, read_plist_keys};

    let uid = unsafe { libc::getuid() };
    let mut loaded = HashSet::new();
    if let Ok(out) = run_command_timeout("/bin/launchctl", &["list"], Duration::from_secs(8), 1024 * 1024) {
        for line in out.lines().skip(1) {
            if let Some(label) = line.split('\t').nth(2) {
                let l = label.trim();
                if !l.is_empty() {
                    loaded.insert(l.to_string());
                }
            }
        }
    }

    let mut disabled = HashMap::new();
    let domain = format!("gui/{uid}");
    if let Ok(out) = run_command_timeout(
        "/bin/launchctl",
        &["print-disabled", &domain],
        Duration::from_secs(8),
        1024 * 1024,
    ) {
        for line in out.lines() {
            if let Some((k, v)) = line.split_once("=>") {
                let label = k.trim().trim_matches('"');
                let val = v.trim();
                if !label.is_empty() {
                    disabled.insert(label.to_string(), val == "disabled" || val == "true");
                }
            }
        }
    }

    let dirs = [
        (home_dir().join("Library/LaunchAgents"), "user", "LaunchAgents", false),
        (std::path::PathBuf::from("/Library/LaunchAgents"), "system", "LaunchAgents (all users)", true),
    ];

    let mut items = Vec::new();
    for (dir, prefix, location, elevated) in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if !fname.ends_with(".plist") {
                continue;
            }
            let full = entry.path();
            if let Ok(meta) = std::fs::symlink_metadata(&full) {
                if meta.file_type().is_symlink() {
                    continue;
                }
            }
            let Some(dict) = read_plist_keys(&full, &["Label", "Program", "ProgramArguments", "Disabled"]) else {
                continue;
            };
            let label = get_str(&dict, "Label").unwrap_or_else(|| fname.trim_end_matches(".plist").to_string());
            let argv = get_str_array(&dict, "ProgramArguments").unwrap_or_default();
            let program = get_str(&dict, "Program").or_else(|| argv.first().cloned()).unwrap_or_default();
            let command = if argv.is_empty() { program.clone() } else { argv.join(" ") };
            let enabled = loaded.contains(&label)
                || disabled
                    .get(&label)
                    .map(|d| !*d)
                    .unwrap_or_else(|| get_bool(&dict, "Disabled") != Some(true));
            let id = format!("mac:{prefix}:{label}");
            let can_toggle = !elevated || (is_safe_label(&label) && is_safe_plist_name(&fname));
            if can_toggle {
                if let Ok(mut map) = targets().lock() {
                    map.insert(
                        id.clone(),
                        StartupTarget::Mac {
                            label: label.clone(),
                            plist: full.to_string_lossy().into_owned(),
                            elevated,
                        },
                    );
                }
            }
            let name = mac_app_name(&label, &program);
            items.push(StartupItem {
                id,
                impact: classify_impact(&label, &command),
                target_missing: is_command_target_missing(&command),
                name,
                command,
                location: location.to_string(),
                enabled,
                can_toggle,
                needs_admin: elevated,
            });
        }
    }
    items
}

#[cfg(target_os = "macos")]
fn mac_app_name(label: &str, program: &str) -> String {
    if let Some(pos) = program.find(".app/") {
        let before = &program[..pos];
        if let Some(name) = before.rsplit('/').next() {
            if !name.is_empty() {
                return name.to_string();
            }
        }
    }
    let parts: Vec<&str> = label.split('.').collect();
    if parts.len() > 2 {
        parts[2..].join(" ")
    } else {
        label.to_string()
    }
}

#[cfg(target_os = "macos")]
fn apply_target(target: StartupTarget, enabled: bool) -> Result<(), String> {
    use std::time::Duration;
    use crate::env::run_command_timeout;

    let StartupTarget::Mac { label, plist, elevated } = target;
    if !is_safe_label(&label) {
        return Err("Unsafe LaunchAgent label".to_string());
    }
    let uid = unsafe { libc::getuid() };
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/{label}");
    let verb = if enabled { "enable" } else { "disable" };
    if run_command_timeout("/bin/launchctl", &[verb, &service], Duration::from_secs(10), 64 * 1024).is_ok() {
        let sub = if enabled { "bootstrap" } else { "bootout" };
        let _ = run_command_timeout("/bin/launchctl", &[sub, &domain, &plist], Duration::from_secs(10), 64 * 1024);
        return Ok(());
    }
    if !elevated {
        return Err("macOS did not allow this change".to_string());
    }
    let pname = std::path::Path::new(&plist)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !is_safe_plist_name(&pname) {
        return Err("This LaunchAgent cannot be modified".to_string());
    }
    let sq = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let cmd = if enabled {
        format!("/bin/launchctl enable {} && (/bin/launchctl bootstrap {} {} || true)", sq(&service), sq(&domain), sq(&plist))
    } else {
        format!("/bin/launchctl disable {} && (/bin/launchctl bootout {} {} || true)", sq(&service), sq(&domain), sq(&plist))
    };
    let escaped = cmd.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("do shell script \"{escaped}\" with administrator privileges");
    run_command_timeout("/usr/bin/osascript", &["-e", &script], Duration::from_secs(180), 64 * 1024)
        .map(|_| ())
        .map_err(|_| "Administrator permission was not granted".to_string())
}

#[cfg(target_os = "windows")]
fn list_platform_startup() -> Vec<StartupItem> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let sources = [
        ("hkcu-run", HKEY_CURRENT_USER, false, r"Software\Microsoft\Windows\CurrentVersion\Run", r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run", "Registry (current user)", false),
        ("hklm-run", HKEY_LOCAL_MACHINE, true, r"Software\Microsoft\Windows\CurrentVersion\Run", r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run", "Registry (all users)", true),
        ("hklm-run32", HKEY_LOCAL_MACHINE, true, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32", "Registry (all users)", true),
    ];

    let mut items = Vec::new();
    for (prefix, hive, is_hklm, run_key, approved_key, location, elevated) in sources {
        let approved = read_approved_map(hive, approved_key);
        for (name, command) in read_reg_strings(hive, run_key) {
            if command.is_empty() {
                continue;
            }
            let enabled = approved.get(&name.to_ascii_lowercase()).copied().unwrap_or(true);
            let id = format!("win:{prefix}:{name}");
            if let Ok(mut map) = targets().lock() {
                map.insert(
                    id.clone(),
                    StartupTarget::Win {
                        approved_key: approved_key.to_string(),
                        value_name: name.clone(),
                        hklm: is_hklm,
                        elevated,
                    },
                );
            }
            items.push(StartupItem {
                id,
                impact: classify_impact(&name, &command),
                target_missing: is_command_target_missing(&command),
                name: pretty_name(&name, &command),
                command,
                location: location.to_string(),
                enabled,
                can_toggle: true,
                needs_admin: elevated,
            });
        }
    }
    items
}

#[cfg(target_os = "windows")]
fn to_wide_nul(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
fn read_reg_strings(hive: windows_sys::Win32::System::Registry::HKEY, subkey: &str) -> Vec<(String, String)> {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, KEY_READ, REG_EXPAND_SZ, REG_SZ};
    let mut hkey: HKEY = std::ptr::null_mut();
    let sub = to_wide_nul(subkey);
    if unsafe { RegOpenKeyExW(hive, sub.as_ptr(), 0, KEY_READ, &mut hkey) } != 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut name_buf = vec![0u16; 512];
        let mut name_len = name_buf.len() as u32;
        let mut typ = 0u32;
        let mut data_buf = vec![0u8; 4096];
        let mut data_len = data_buf.len() as u32;
        let rc = unsafe {
            RegEnumValueW(hkey, idx, name_buf.as_mut_ptr(), &mut name_len, std::ptr::null(), &mut typ, data_buf.as_mut_ptr(), &mut data_len)
        };
        if rc != 0 {
            break;
        }
        idx += 1;
        if typ == REG_SZ || typ == REG_EXPAND_SZ {
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let u16s: Vec<u16> = data_buf[..data_len as usize]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&c| c != 0)
                .collect();
            let val = String::from_utf16_lossy(&u16s);
            out.push((name, val));
        }
    }
    unsafe { RegCloseKey(hkey) };
    out
}

#[cfg(target_os = "windows")]
fn read_approved_map(hive: windows_sys::Win32::System::Registry::HKEY, subkey: &str) -> HashMap<String, bool> {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, KEY_READ, REG_BINARY};
    let mut hkey: HKEY = std::ptr::null_mut();
    let sub = to_wide_nul(subkey);
    let mut map = HashMap::new();
    if unsafe { RegOpenKeyExW(hive, sub.as_ptr(), 0, KEY_READ, &mut hkey) } != 0 {
        return map;
    }
    let mut idx = 0u32;
    loop {
        let mut name_buf = vec![0u16; 512];
        let mut name_len = name_buf.len() as u32;
        let mut typ = 0u32;
        let mut data_buf = vec![0u8; 64];
        let mut data_len = data_buf.len() as u32;
        let rc = unsafe {
            RegEnumValueW(hkey, idx, name_buf.as_mut_ptr(), &mut name_len, std::ptr::null(), &mut typ, data_buf.as_mut_ptr(), &mut data_len)
        };
        if rc != 0 {
            break;
        }
        idx += 1;
        if typ == REG_BINARY && data_len >= 1 {
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]).to_ascii_lowercase();
            // Low bit 0 = enabled (0x02/0x06), low bit 1 = disabled (0x03/0x07).
            map.insert(name, (data_buf[0] & 1) == 0);
        }
    }
    unsafe { RegCloseKey(hkey) };
    map
}

#[cfg(target_os = "windows")]
fn apply_target(target: StartupTarget, enabled: bool) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_SET_VALUE, REG_BINARY, REG_OPTION_NON_VOLATILE,
    };
    let StartupTarget::Win { approved_key, value_name, hklm, elevated } = target;
    let hive = if hklm { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
    let mut hkey: HKEY = std::ptr::null_mut();
    let sub = to_wide_nul(&approved_key);
    let rc = unsafe {
        RegCreateKeyExW(hive as HKEY, sub.as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, std::ptr::null(), &mut hkey, std::ptr::null_mut())
    };
    if rc != 0 {
        return Err(if elevated {
            "Administrator permission is required to change this all-users startup item".to_string()
        } else {
            "Windows did not allow updating this startup item".to_string()
        });
    }
    let mut data = [0u8; 12];
    data[0] = if enabled { 0x02 } else { 0x03 };
    let vname = to_wide_nul(&value_name);
    let set_rc = unsafe { RegSetValueExW(hkey, vname.as_ptr(), 0, REG_BINARY, data.as_ptr(), data.len() as u32) };
    unsafe { RegCloseKey(hkey) };
    if set_rc != 0 {
        return Err("Windows did not allow updating this startup item".to_string());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn list_platform_startup() -> Vec<StartupItem> {
    use std::path::PathBuf;
    use crate::env::home_dir;

    let user_dir = home_dir().join(".config/autostart");
    let sys_dir = PathBuf::from("/etc/xdg/autostart");
    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (dir, location) in [(user_dir.clone(), "User autostart"), (sys_dir, "System autostart")] {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if !fname.ends_with(".desktop") || !seen.insert(fname.clone()) {
                continue;
            }
            let src = entry.path();
            let Ok(text) = std::fs::read_to_string(&src) else {
                continue;
            };
            let (name, command, hidden, gnome_on) = parse_autostart_desktop(&text, &fname);
            let enabled = !hidden && gnome_on;
            let id = format!("linux:{fname}");
            if let Ok(mut map) = targets().lock() {
                map.insert(id.clone(), StartupTarget::Linux { file_name: fname, src_path: src });
            }
            items.push(StartupItem {
                id,
                impact: classify_impact(&name, &command),
                target_missing: is_command_target_missing(&command),
                name,
                command,
                location: location.to_string(),
                enabled,
                can_toggle: true,
                needs_admin: false,
            });
        }
    }
    items
}

#[cfg(target_os = "linux")]
fn parse_autostart_desktop(text: &str, fallback_name: &str) -> (String, String, bool, bool) {
    let mut name = fallback_name.trim_end_matches(".desktop").to_string();
    let mut exec = String::new();
    let mut hidden = false;
    let mut gnome_on = true;
    for line in text.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("Name=") {
            if !v.trim().is_empty() {
                name = v.trim().to_string();
            }
        } else if let Some(v) = t.strip_prefix("Exec=") {
            exec = v.trim().to_string();
        } else if let Some(v) = t.strip_prefix("Hidden=") {
            hidden = v.trim().eq_ignore_ascii_case("true");
        } else if let Some(v) = t.strip_prefix("X-GNOME-Autostart-enabled=") {
            gnome_on = !v.trim().eq_ignore_ascii_case("false");
        }
    }
    (name, exec, hidden, gnome_on)
}

#[cfg(target_os = "linux")]
fn apply_target(target: StartupTarget, enabled: bool) -> Result<(), String> {
    let StartupTarget::Linux { file_name, src_path } = target;
    let user_dir = crate::env::home_dir().join(".config/autostart");
    std::fs::create_dir_all(&user_dir).map_err(|e| format!("create autostart dir: {e}"))?;
    let dst = user_dir.join(&file_name);
    let content = std::fs::read_to_string(&dst)
        .or_else(|_| std::fs::read_to_string(&src_path))
        .unwrap_or_else(|_| "[Desktop Entry]\nType=Application\n".to_string());
    let mut out = Vec::new();
    let mut saw_hidden = false;
    let mut saw_gnome = false;
    for line in content.lines() {
        let t = line.trim();
        if t.starts_with("Hidden=") {
            out.push(format!("Hidden={}", if enabled { "false" } else { "true" }));
            saw_hidden = true;
        } else if t.starts_with("X-GNOME-Autostart-enabled=") {
            out.push(format!("X-GNOME-Autostart-enabled={}", if enabled { "true" } else { "false" }));
            saw_gnome = true;
        } else {
            out.push(line.to_string());
        }
    }
    if !saw_hidden {
        out.push(format!("Hidden={}", if enabled { "false" } else { "true" }));
    }
    if !saw_gnome {
        out.push(format!("X-GNOME-Autostart-enabled={}", if enabled { "true" } else { "false" }));
    }
    std::fs::write(&dst, out.join("\n") + "\n").map_err(|e| format!("write override: {e}"))
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn list_platform_startup() -> Vec<StartupItem> {
    Vec::new()
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn apply_target(_target: StartupTarget, _enabled: bool) -> Result<(), String> {
    Err("Startup items are not supported on this OS".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impact_and_label_validation() {
        assert_eq!(classify_impact("Discord", "/Applications/Discord.app"), StartupImpact::High);
        assert_eq!(classify_impact("GoogleUpdater", "/usr/bin/upd"), StartupImpact::Low);
        assert_eq!(classify_impact("MyTool", "/usr/local/bin/mytool"), StartupImpact::Medium);
        assert!(is_safe_label("com.example.Agent-1"));
        assert!(!is_safe_label("../evil"));
        assert!(!is_safe_label("bad;rm -rf /"));
        assert!(is_safe_plist_name("com.example.Agent.plist"));
        assert!(!is_safe_plist_name("com.example.Agent.sh"));
    }

    #[test]
    fn pretty_name_cleans_auto_launch_tokens() {
        assert_eq!(pretty_name("MicrosoftEdgeAutoLaunch_45AF0123456789ABCDEF", ""), "Microsoft Edge");
        assert_eq!(pretty_name("electron.app.Notion", ""), "Notion");
    }
}
