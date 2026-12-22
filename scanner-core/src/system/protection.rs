//! Cross-platform built-in OS security posture check (0–100 score).

use crate::care_task::care_cache;
use crate::env::{now_ms, DAY_MS};

#[derive(Clone, Debug)]
pub struct ProtectionStatus {
    pub provider: String,
    pub enabled: bool,
    pub realtime: Option<bool>,
    pub firewall: Option<bool>,
    pub definitions_updated_ms: Option<u64>,
    pub last_scan_ms: Option<u64>,
    pub score: u8,
    pub notes: Vec<String>,
}

pub fn age_label(ms: u64) -> String {
    let now = now_ms();
    if ms >= now {
        return "today".to_string();
    }
    let days = (now - ms) / DAY_MS;
    if days == 0 {
        "today".to_string()
    } else if days == 1 {
        "yesterday".to_string()
    } else {
        format!("{days} days ago")
    }
}

pub fn freshness_points(ms: Option<u64>, fresh_days: u64, stale_days: u64, max_points: u32) -> u32 {
    let Some(t) = ms else {
        return 0;
    };
    let now = now_ms();
    let days = now.saturating_sub(t) / DAY_MS;
    if days <= fresh_days {
        max_points
    } else if days <= stale_days {
        max_points / 2
    } else {
        0
    }
}

pub fn get_protection_status() -> ProtectionStatus {
    let status = probe_platform();
    if let Ok(mut cache) = care_cache().write() {
        cache.protection_score = Some(status.score);
    }
    status
}

#[cfg(target_os = "macos")]
fn probe_platform() -> ProtectionStatus {
    use std::path::Path;
    use std::time::Duration;
    use crate::env::{mtime_ms, run_command_timeout};
    use crate::system::plist::{get_str, read_plist_keys};

    let mut notes = Vec::new();
    let gk_out = run_command_timeout("/usr/sbin/spctl", &["--status"], Duration::from_secs(8), 64 * 1024).unwrap_or_default();
    let gk_low = gk_out.to_ascii_lowercase();
    let gatekeeper = if gk_low.contains("assessments enabled") {
        Some(true)
    } else if gk_low.contains("assessments disabled") {
        Some(false)
    } else {
        None
    };
    notes.push(match gatekeeper {
        Some(true) => "Gatekeeper is on".to_string(),
        Some(false) => "Gatekeeper is off".to_string(),
        None => "Could not read Gatekeeper status".to_string(),
    });

    let fw_out = run_command_timeout(
        "/usr/libexec/ApplicationFirewall/socketfilterfw",
        &["--getglobalstate"],
        Duration::from_secs(8),
        64 * 1024,
    )
    .unwrap_or_default();
    let fw_low = fw_out.to_ascii_lowercase();
    let firewall = if fw_low.contains("enabled") || fw_low.contains("state = 1") || fw_low.contains("state = 2") {
        Some(true)
    } else if fw_low.contains("disabled") || fw_low.contains("state = 0") {
        Some(false)
    } else {
        None
    };
    notes.push(match firewall {
        Some(true) => "Firewall is on".to_string(),
        Some(false) => "Firewall is off".to_string(),
        None => "Could not read firewall status".to_string(),
    });

    let sip_out = run_command_timeout("/usr/bin/csrutil", &["status"], Duration::from_secs(8), 64 * 1024).unwrap_or_default();
    let sip_low = sip_out.to_ascii_lowercase();
    let sip = if sip_low.contains("status: enabled") {
        Some(true)
    } else if sip_low.contains("status: disabled") {
        Some(false)
    } else {
        None
    };
    if let Some(on) = sip {
        notes.push(if on {
            "System Integrity Protection is on".to_string()
        } else {
            "System Integrity Protection is off".to_string()
        });
    }

    let xp_paths = [
        "/Library/Apple/System/Library/CoreServices/XProtect.bundle/Contents/Info.plist",
        "/private/var/protected/xprotect/XProtect.bundle/Contents/Info.plist",
        "/System/Library/CoreServices/XProtect.bundle/Contents/Info.plist",
    ];
    let mut best_xp: Option<(String, u64)> = None;
    for p in xp_paths {
        let path = Path::new(p);
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            continue;
        };
        let upd = mtime_ms(&meta);
        let ver = read_plist_keys(path, &["CFBundleShortVersionString"])
            .and_then(|d| get_str(&d, "CFBundleShortVersionString"))
            .unwrap_or_default();
        if best_xp.as_ref().map(|(_, t)| upd > *t).unwrap_or(true) {
            best_xp = Some((ver, upd));
        }
    }

    let (xp_present, xp_updated) = match &best_xp {
        Some((ver, upd)) => {
            if ver.is_empty() {
                notes.push(format!("XProtect updated {}", age_label(*upd)));
            } else {
                notes.push(format!("XProtect {ver} updated {}", age_label(*upd)));
            }
            (true, Some(*upd))
        }
        None => {
            notes.push("Could not find XProtect".to_string());
            (false, None)
        }
    };

    let score = (if gatekeeper == Some(true) { 30 } else { 0 })
        + (if xp_present { 20 } else { 0 })
        + match sip {
            Some(true) => 25,
            None => 12,
            Some(false) => 0,
        }
        + (if firewall == Some(true) { 15 } else { 0 })
        + freshness_points(xp_updated, 30, 90, 10);

    ProtectionStatus {
        provider: "XProtect + Gatekeeper".to_string(),
        enabled: xp_present && gatekeeper != Some(false),
        realtime: if xp_present { Some(true) } else { None },
        firewall,
        definitions_updated_ms: xp_updated,
        last_scan_ms: None,
        score: score.min(100) as u8,
        notes,
    }
}

#[cfg(target_os = "windows")]
fn probe_platform() -> ProtectionStatus {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD};
    fn wide(s: &str) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }
    fn read_dword(sub: &str, name: &str) -> Option<u32> {
        let mut hkey: HKEY = std::ptr::null_mut();
        let wsub = wide(sub);
        if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE as HKEY, wsub.as_ptr(), 0, KEY_READ, &mut hkey) } != 0 {
            return None;
        }
        let wname = wide(name);
        let mut typ = 0u32;
        let mut val = 0u32;
        let mut len = 4u32;
        let rc = unsafe { RegQueryValueExW(hkey, wname.as_ptr(), std::ptr::null(), &mut typ, &mut val as *mut u32 as *mut u8, &mut len) };
        unsafe { RegCloseKey(hkey) };
        if rc == 0 && typ == REG_DWORD { Some(val) } else { None }
    }

    let mut notes = Vec::new();
    let profiles = [
        ("Domain", r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\DomainProfile"),
        ("Private", r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\StandardProfile"),
        ("Public", r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\PublicProfile"),
    ];
    let mut on_count = 0u32;
    let mut total_count = 0u32;
    for (label, key) in profiles {
        if let Some(val) = read_dword(key, "EnableFirewall") {
            total_count += 1;
            if val != 0 {
                on_count += 1;
            } else {
                notes.push(format!("Firewall is off for {label} networks"));
            }
        }
    }
    let firewall = if total_count > 0 { Some(on_count == total_count) } else { None };
    if firewall == Some(true) {
        notes.push("Firewall is on".to_string());
    }

    let rt_disabled = read_dword(r"SOFTWARE\Microsoft\Windows Defender\Real-Time Protection", "DisableRealtimeMonitoring");
    let realtime = rt_disabled.map(|v| v == 0);
    let enabled = realtime.unwrap_or(true);
    notes.push(if enabled { "Microsoft Defender appears active".to_string() } else { "Real-time protection is off".to_string() });

    let fw_share = if total_count > 0 { (20 * on_count) / total_count } else { 0 };
    let score = (if enabled { 35 } else { 0 }) + (if realtime == Some(true) { 25 } else { 0 }) + fw_share + 20;

    ProtectionStatus {
        provider: "Microsoft Defender".to_string(),
        enabled,
        realtime,
        firewall,
        definitions_updated_ms: None,
        last_scan_ms: None,
        score: score.min(100) as u8,
        notes,
    }
}

#[cfg(target_os = "linux")]
fn probe_platform() -> ProtectionStatus {
    use std::path::Path;
    use std::time::Duration;
    use crate::env::run_command_timeout;

    let mut notes = Vec::new();
    let mut firewall: Option<bool> = None;
    if let Ok(out) = run_command_timeout("ufw", &["status"], Duration::from_secs(4), 32 * 1024) {
        let low = out.to_ascii_lowercase();
        if low.contains("status: active") {
            firewall = Some(true);
            notes.push("UFW firewall is active".to_string());
        } else if low.contains("status: inactive") {
            firewall = Some(false);
            notes.push("UFW firewall is inactive".to_string());
        }
    } else if let Ok(out) = run_command_timeout("firewall-cmd", &["--state"], Duration::from_secs(4), 16 * 1024) {
        if out.trim().eq_ignore_ascii_case("running") {
            firewall = Some(true);
            notes.push("firewalld is running".to_string());
        }
    }

    let apparmor = std::fs::read_to_string("/sys/module/apparmor/parameters/enabled")
        .ok()
        .map(|s| s.trim().eq_ignore_ascii_case("y"));
    let selinux = std::fs::read_to_string("/sys/fs/selinux/enforce")
        .ok()
        .map(|s| s.trim() == "1");
    let mac_on = apparmor == Some(true) || selinux == Some(true);
    let provider = if apparmor == Some(true) {
        notes.push("AppArmor is enabled".to_string());
        "AppArmor + Firewall"
    } else if selinux == Some(true) {
        notes.push("SELinux is enforcing".to_string());
        "SELinux + Firewall"
    } else if Path::new("/sys/module/apparmor").exists() {
        notes.push("AppArmor is present".to_string());
        "Linux Security"
    } else {
        notes.push("No mandatory access control status reported".to_string());
        "Linux Security"
    };
    if firewall.is_none() {
        notes.push("Could not detect an active firewall (ufw/firewalld)".to_string());
    }

    let score = (if mac_on { 55 } else { 20 }) + match firewall {
        Some(true) => 45,
        Some(false) => 0,
        None => 20,
    };
    ProtectionStatus {
        provider: provider.to_string(),
        enabled: mac_on || firewall == Some(true),
        realtime: Some(mac_on),
        firewall,
        definitions_updated_ms: None,
        last_scan_ms: None,
        score: score.min(100) as u8,
        notes,
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn probe_platform() -> ProtectionStatus {
    ProtectionStatus {
        provider: "Unknown".to_string(),
        enabled: false,
        realtime: None,
        firewall: None,
        definitions_updated_ms: None,
        last_scan_ms: None,
        score: 0,
        notes: vec!["Protection status is not available on this OS".to_string()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freshness_decays_as_expected() {
        let now = now_ms();
        assert_eq!(freshness_points(Some(now), 3, 14, 10), 10);
        assert_eq!(freshness_points(Some(now - 7 * DAY_MS), 3, 14, 10), 5);
        assert_eq!(freshness_points(Some(now - 30 * DAY_MS), 3, 14, 10), 0);
        assert_eq!(freshness_points(None, 3, 14, 10), 0);
    }
}
