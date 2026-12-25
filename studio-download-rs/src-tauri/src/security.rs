use once_cell::sync::Lazy;
use regex::Regex;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use url::Url;

static ALLOWED_ORIGIN_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)^(https?://(127\.0\.0\.1|localhost)(:\d+)?|https?://tauri\.localhost|tauri://localhost|chrome-extension://[a-z]{32}|moz-extension://[0-9a-f-]+)$",
    )
    .expect("valid origin regex")
});

static EXTENSION_ORIGIN_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(chrome-extension://[a-z]{32}|moz-extension://[0-9a-f-]+)$")
        .expect("valid extension origin regex")
});

static ALLOWED_HOST_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^(127\.0\.0\.1|localhost|\[::1\]|tauri\.localhost)(:\d+)?$")
        .expect("valid host regex")
});

pub const BLOCKED_EXEC_EXTS: &[&str] = &[
    "exe", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "msi", "msp", "scr", "com", "pif",
    "hta", "lnk", "reg", "dll", "cpl", "jar", "py", "pyw", "sh", "wsf", "wsh",
];

pub fn is_host_allowed(host: &str) -> bool {
    let trimmed = host.trim();
    trimmed.is_empty() || ALLOWED_HOST_RE.is_match(trimmed)
}

pub fn is_origin_allowed(origin: Option<&str>) -> bool {
    match origin {
        None => true,
        Some(o) if o.trim().is_empty() => true,
        Some(o) => ALLOWED_ORIGIN_RE.is_match(o.trim()),
    }
}

pub fn is_extension_origin(origin: Option<&str>) -> bool {
    origin
        .map(|o| EXTENSION_ORIGIN_RE.is_match(o.trim()))
        .unwrap_or(false)
}

pub fn is_unc_path(path_str: &str) -> bool {
    let s = path_str.trim();
    s.starts_with("\\\\") || s.starts_with("//")
}

pub fn is_blocked_executable_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            BLOCKED_EXEC_EXTS.iter().any(|b| *b == lower)
        })
        .unwrap_or(false)
}

fn normalize_for_compare(path: &Path) -> PathBuf {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    // Strip Windows verbatim prefix \\?\ so comparisons remain consistent
    let s = resolved.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        resolved
    }
}

pub fn is_path_within(target: &Path, allowed_roots: &[PathBuf]) -> bool {
    // Reject obvious parent traversal segments if target does not exist yet
    let norm_target = normalize_for_compare(target);
    let target_str = norm_target.to_string_lossy().to_lowercase();
    if target_str.contains("..") {
        return false;
    }

    for root in allowed_roots {
        let norm_root = normalize_for_compare(root);
        let root_str = norm_root.to_string_lossy().to_lowercase();
        if target_str == root_str {
            return true;
        }
        let sep = std::path::MAIN_SEPARATOR;
        let prefix = if root_str.ends_with(sep) {
            root_str
        } else {
            format!("{root_str}{sep}")
        };
        if target_str.starts_with(&prefix) {
            return true;
        }
    }
    false
}

pub fn is_blocked_system_dir(path: &Path) -> bool {
    let norm = normalize_for_compare(path)
        .to_string_lossy()
        .to_lowercase();
    let blocked_markers = [
        r"\start menu\programs\startup",
        r"\windows\system32",
        r"\windows\syswow64",
    ];
    if blocked_markers.iter().any(|m| norm.contains(m)) {
        return true;
    }
    for env_var in ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(val) = std::env::var(env_var) {
            let root = normalize_for_compare(Path::new(&val))
                .to_string_lossy()
                .to_lowercase();
            if !root.is_empty() && norm.starts_with(&root) {
                return true;
            }
        }
    }
    false
}

fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_unspecified()
                || v4.is_documentation()
                // CGNAT 100.64.0.0/10
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_multicast()
                || v6.is_unspecified()
                // ULA fc00::/7
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                // Link-local fe80::/10
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// Validates external URLs against SSRF (loopback, LAN, link-local, metadata, non-HTTP schemes).
pub fn validate_external_url(raw_url: &str) -> Result<String, String> {
    let clean = raw_url.trim();
    if clean.is_empty() {
        return Err("URL tidak boleh kosong.".to_string());
    }

    let parsed = Url::parse(clean)
        .map_err(|_| "URL_BLOCKED: Format URL tidak valid.".to_string())?;

    let scheme = parsed.scheme().to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err("URL_BLOCKED: Hanya protokol http:// dan https:// yang diizinkan.".to_string());
    }

    let host = parsed
        .host_str()
        .map(|h| h.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if host.is_empty() {
        return Err("URL_BLOCKED: Hostname URL tidak valid.".to_string());
    }

    if std::env::var("STUDIO_ALLOW_LOCAL_TEST_URLS").as_deref() == Ok("1") {
        return Ok(clean.to_string());
    }

    let blocked_hosts = ["localhost", "localhost.localdomain", "ip6-localhost", "ip6-loopback"];
    if blocked_hosts.contains(&host.as_str())
        || host.ends_with(".local")
        || host.ends_with(".localhost")
        || host.ends_with(".internal")
    {
        return Err("URL_BLOCKED: Akses ke alamat jaringan lokal/internal tidak diizinkan.".to_string());
    }

    // Strip IPv6 brackets if present
    let ip_candidate = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = ip_candidate.parse::<IpAddr>() {
        if is_forbidden_ip(ip) {
            return Err(
                "URL_BLOCKED: Akses ke alamat IP lokal/privat/metadata tidak diizinkan.".to_string(),
            );
        }
        return Ok(clean.to_string());
    }

    // Resolve DNS and inspect returned IPs
    let port = parsed.port().unwrap_or(if scheme == "https" { 443 } else { 80 });
    if let Ok(addrs) = (host.as_str(), port).to_socket_addrs() {
        for addr in addrs {
            if is_forbidden_ip(addr.ip()) {
                return Err(
                    "URL_BLOCKED: Hostname mengarah ke alamat IP lokal/privat/metadata yang diblokir."
                        .to_string(),
                );
            }
        }
    }

    Ok(clean.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_ssrf_targets() {
        for bad in [
            "http://127.0.0.1:8080/api/settings",
            "http://localhost:8080/api/admin/users",
            "http://169.254.169.254/latest/meta-data/",
            "http://192.168.1.1/admin",
            "http://10.0.0.1/internal",
            "file:///C:/Windows/win.ini",
            "ftp://example.com/test.mp4",
        ] {
            let res = validate_external_url(bad);
            assert!(res.is_err(), "expected {bad} to be blocked");
            assert!(res.unwrap_err().contains("URL_BLOCKED"));
        }
    }

    #[test]
    fn validates_origins_and_extensions() {
        assert!(is_origin_allowed(Some("http://127.0.0.1:8080")));
        assert!(is_origin_allowed(Some("http://localhost:8080")));
        assert!(is_origin_allowed(Some("tauri://localhost")));
        assert!(is_origin_allowed(Some("chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")));
        assert!(!is_origin_allowed(Some("https://evil.example")));
        assert!(is_blocked_executable_ext(Path::new("calc.exe")));
        assert!(!is_blocked_executable_ext(Path::new("video.mp4")));
    }
}
