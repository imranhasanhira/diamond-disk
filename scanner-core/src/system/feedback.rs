//! Privacy-safe feedback validation, `0600` local JSON persistence, `mailto:` URL builder,
//! and strict external URL scheme allowlist.

use std::path::PathBuf;

use crate::env::{home_dir, now_ms};
use crate::json::JsonWriter;

const MAILTO_BODY_MAX: usize = 1800;

#[derive(Clone, Debug)]
pub struct FeedbackSaveResult {
    pub ok: bool,
    pub saved_path: Option<String>,
    pub mailto_url: Option<String>,
    pub message: String,
}

/// Strictly allowlists external links opened in the user's browser or mail client.
pub fn is_allowed_external_url(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() || u.len() > 4096 || u.contains('\0') {
        return false;
    }
    let low = u.to_ascii_lowercase();
    if low.starts_with("https://") {
        return !low.contains("javascript:") && !u[8..].is_empty();
    }
    if let Some(rest) = low.strip_prefix("mailto:") {
        return !rest.is_empty();
    }
    false
}

pub fn save_feedback(
    kind: &str,
    rating: Option<u8>,
    message: &str,
    email: Option<&str>,
    include_sys: bool,
) -> Result<FeedbackSaveResult, String> {
    if !matches!(kind, "idea" | "bug" | "love") {
        return Err("Please pick what kind of feedback this is.".to_string());
    }
    let msg = message.replace("\r\n", "\n").trim().to_string();
    if msg.len() < 3 {
        return Err("Please write a little more so we know what you mean.".to_string());
    }
    if msg.len() > 4000 {
        return Err("Please keep your message under 4000 characters.".to_string());
    }
    if let Some(r) = rating {
        if !(1..=5).contains(&r) {
            return Err("Rating must be between 1 and 5.".to_string());
        }
    }
    let clean_email = email
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.len() > 254 || !s.contains('@') || !s.contains('.') || s.contains(char::is_whitespace) {
                Err("That email address does not look right.".to_string())
            } else {
                Ok(s.to_string())
            }
        })
        .transpose()?;

    // Never leak home path or account name into saved feedback or mailto body.
    let home = home_dir().to_string_lossy().into_owned();
    let scrubbed_msg = if !home.is_empty() && home != "/" {
        msg.replace(&home, "~")
    } else {
        msg
    };

    let os_name = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let version = env!("CARGO_PKG_VERSION");

    let mut w = JsonWriter::new();
    w.begin_object()
        .kv_str("kind", kind)
        .kv_str("message", &scrubbed_msg)
        .kv_opt_u64("rating", rating.map(|r| r as u64))
        .kv_opt_str("email", clean_email.as_deref())
        .kv_u64("createdAt", now_ms())
        .kv_str("app", "diamonddisk")
        .kv_str("version", version);
    if include_sys {
        w.key("system")
            .begin_object()
            .kv_str("os", os_name)
            .kv_str("arch", arch)
            .kv_str("appVersion", version)
            .end_object();
    } else {
        w.key("system").null();
    }
    w.end_object();

    let dir = feedback_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create feedback folder: {e}"))?;
    let file_path = dir.join(format!("feedback-{}.json", now_ms()));
    write_private_file(&file_path, w.finish().as_bytes())
        .map_err(|e| format!("Could not save feedback: {e}"))?;

    let mut body = scrubbed_msg.clone();
    if let Some(r) = rating {
        body.push_str(&format!("\n\nRating: {r}/5"));
    }
    if include_sys {
        body.push_str(&format!("\n\nApp: DiamondDisk {version}\nOS: {os_name} ({arch})"));
    }
    if body.len() > MAILTO_BODY_MAX {
        body.truncate(MAILTO_BODY_MAX);
        body.push_str("...");
    }
    let subject = url_encode(&format!("DiamondDisk feedback: {kind}"));
    let enc_body = url_encode(&body);
    let mailto = format!("mailto:?subject={subject}&body={enc_body}");

    Ok(FeedbackSaveResult {
        ok: true,
        saved_path: Some(file_path.to_string_lossy().into_owned()),
        mailto_url: Some(mailto),
        message: "Saved locally on this computer. Thanks!".to_string(),
    })
}

fn feedback_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    return crate::env::roaming_app_data().join(r"DiamondDisk\feedback");
    #[cfg(not(target_os = "windows"))]
    {
        let home = home_dir();
        #[cfg(target_os = "macos")]
        return home.join("Library/Application Support/DiamondDisk/feedback");
        #[cfg(target_os = "linux")]
        return home.join(".local/share/diamonddisk/feedback");
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        return home.join(".diamonddisk/feedback");
    }
}

fn write_private_file(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(data)
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0xf) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_url_allowlist_strict() {
        assert!(is_allowed_external_url("https://github.com/imranhasanhira/diamond-disk"));
        assert!(is_allowed_external_url("mailto:test@example.com"));
        assert!(!is_allowed_external_url("http://example.com"));
        assert!(!is_allowed_external_url("file:///etc/passwd"));
        assert!(!is_allowed_external_url("javascript:alert(1)"));
        assert!(!is_allowed_external_url("smb://host/share"));
    }
}
