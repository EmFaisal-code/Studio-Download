use crate::conversion_guard::format_bytes_human;
use crate::parser::clean_filename;
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command as StdCommand;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::broadcast;
use url::Url;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_REPO: &str = "EmFaisal-code/Studio-Download";
pub const GITHUB_RELEASES_URL: &str = "https://github.com/EmFaisal-code/Studio-Download/releases";
const GITHUB_LATEST_WEB: &str = "https://github.com/EmFaisal-code/Studio-Download/releases/latest";
const GITHUB_LATEST_API: &str =
    "https://api.github.com/repos/EmFaisal-code/Studio-Download/releases/latest";
const GITHUB_RELEASES_LIST_API: &str =
    "https://api.github.com/repos/EmFaisal-code/Studio-Download/releases?per_page=1";

pub type ExitAppFn = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubReleasePayload {
    pub tag_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub assets: Vec<GitHubReleaseAsset>,
}

pub fn parse_version(v: &str) -> Vec<u32> {
    let clean = v.to_lowercase().replace('v', "");
    let base = clean.split('-').next().unwrap_or("0").trim();
    let parts: Vec<u32> = base
        .split('.')
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<u32>().unwrap_or(0))
        .collect();
    if parts.is_empty() {
        vec![0]
    } else {
        parts
    }
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let a = parse_version(latest);
    let b = parse_version(current);
    let len = a.len().max(b.len());
    for i in 0..len {
        let va = *a.get(i).unwrap_or(&0);
        let vb = *b.get(i).unwrap_or(&0);
        if va != vb {
            return va > vb;
        }
    }
    false
}

pub fn select_windows_installer_asset(
    assets: &[GitHubReleaseAsset],
) -> Option<&GitHubReleaseAsset> {
    // 1. Prefer NSIS setup .exe (e.g. Studio Download_2.1.0_x64-setup.exe)
    if let Some(a) = assets.iter().find(|a| {
        let low = a.name.to_ascii_lowercase();
        low.ends_with("-setup.exe") || (low.ends_with(".exe") && low.contains("setup"))
    }) {
        return Some(a);
    }
    // 2. Fallback to any .exe installer
    if let Some(a) = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
    {
        return Some(a);
    }
    // 3. Fallback to .msi installer
    assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))
}

fn is_trusted_github_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == "github.com"
        || h == "objects.githubusercontent.com"
        || h == "release-assets.githubusercontent.com"
        || h == "github-releases.githubusercontent.com"
        || h.ends_with(".githubusercontent.com")
}

pub fn is_trusted_github_asset_url(raw_url: &str) -> Result<String, String> {
    let clean = raw_url.trim();
    let parsed =
        Url::parse(clean).map_err(|_| "URL_BLOCKED: Format URL installer tidak valid.".to_string())?;

    if parsed.scheme() != "https" {
        return Err("URL_BLOCKED: Installer update wajib menggunakan HTTPS.".to_string());
    }

    let host = parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_default();
    if !is_trusted_github_host(&host) {
        return Err(
            "URL_BLOCKED: Hanya URL resmi GitHub Releases Studio-Download yang diizinkan."
                .to_string(),
        );
    }

    let path_low = parsed.path().to_ascii_lowercase();
    if host == "github.com" {
        let expected_prefix = format!("/{}/releases/download/", GITHUB_REPO.to_ascii_lowercase());
        if !path_low.starts_with(&expected_prefix) {
            return Err(
                "URL_BLOCKED: URL GitHub bukan berasal dari repositori resmi Studio-Download."
                    .to_string(),
            );
        }
    }

    if !path_low.ends_with(".exe") && !path_low.ends_with(".msi") {
        return Err(
            "URL_BLOCKED: Hanya installer Windows (.exe / .msi) yang dapat dipasang otomatis."
                .to_string(),
        );
    }

    Ok(clean.to_string())
}

fn build_github_client(timeout_secs: u64) -> reqwest::Client {
    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("Terlalu banyak pengalihan saat mengunduh update.");
        }
        let u = attempt.url();
        let host = u.host_str().unwrap_or("");
        if u.scheme() == "https" && is_trusted_github_host(host) {
            attempt.follow()
        } else {
            attempt.error("Pengalihan ke host non-GitHub diblokir.")
        }
    });

    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(redirect_policy)
        .user_agent(format!("Studio-Download/{CURRENT_VERSION}"))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

fn extract_tag_from_release_url(final_url: &str) -> Option<String> {
    let (_, after) = final_url.split_once("/releases/tag/")?;
    let tag = after
        .split(['?', '#', '/'])
        .next()
        .unwrap_or("")
        .trim();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

fn parse_expanded_assets_html(html: &str) -> Vec<GitHubReleaseAsset> {
    let re = Regex::new(
        r#"(?i)(/EmFaisal-code/Studio-Download/releases/download/[^"'\s<>]+)"#,
    )
    .expect("valid regex");
    let mut seen = HashSet::new();
    let mut assets = Vec::new();
    for cap in re.captures_iter(html) {
        let rel_path = &cap[1];
        if !seen.insert(rel_path.to_string()) {
            continue;
        }
        let filename = rel_path
            .rsplit('/')
            .next()
            .unwrap_or("")
            .replace("%20", " ");
        if filename.is_empty() {
            continue;
        }
        assets.push(GitHubReleaseAsset {
            name: filename,
            browser_download_url: format!("https://github.com{rel_path}"),
            size: 0,
        });
    }
    assets
}

async fn fetch_github_release_via_web(http: &reqwest::Client) -> Option<GitHubReleasePayload> {
    let resp = http.get(GITHUB_LATEST_WEB).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let final_url = resp.url().to_string();
    let tag = extract_tag_from_release_url(&final_url)?;

    let assets_url = format!(
        "https://github.com/{GITHUB_REPO}/releases/expanded_assets/{tag}"
    );
    let assets = match http.get(&assets_url).send().await {
        Ok(r) if r.status().is_success() => {
            let html = r.text().await.unwrap_or_default();
            parse_expanded_assets_html(&html)
        }
        _ => Vec::new(),
    };

    Some(GitHubReleasePayload {
        tag_name: tag.clone(),
        name: format!("Studio Download {tag}"),
        body: String::new(),
        html_url: final_url,
        published_at: String::new(),
        assets,
    })
}

pub async fn check_github_release() -> Value {
    let http = build_github_client(10);

    let mut release: Option<GitHubReleasePayload> = None;
    let mut fetch_error: Option<String> = None;

    match http
        .get(GITHUB_LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.json::<GitHubReleasePayload>().await {
            Ok(rel) => release = Some(rel),
            Err(e) => fetch_error = Some(format!("Gagal membaca respons GitHub: {e}")),
        },
        Ok(resp) if resp.status().as_u16() == 404 => {
            // Fallback to newest release entry (in case only prereleases exist)
            if let Ok(r2) = http
                .get(GITHUB_RELEASES_LIST_API)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await
            {
                if r2.status().is_success() {
                    if let Ok(mut list) = r2.json::<Vec<GitHubReleasePayload>>().await {
                        if !list.is_empty() {
                            release = Some(list.remove(0));
                        }
                    }
                }
            }
        }
        Ok(resp) => {
            fetch_error = Some(format!(
                "GitHub API mengembalikan status HTTP {}.",
                resp.status().as_u16()
            ));
        }
        Err(e) => {
            fetch_error = Some(format!("Tidak dapat terhubung ke GitHub Releases: {e}"));
        }
    }

    // Fallback to GitHub Web Releases (immune to 60 req/hr unauthenticated API rate limits)
    if release.is_none() {
        if let Some(web_rel) = fetch_github_release_via_web(&http).await {
            release = Some(web_rel);
            fetch_error = None;
        }
    }

    let Some(rel) = release else {
        return json!({
            "current_version": CURRENT_VERSION,
            "latest_version": CURRENT_VERSION,
            "release_name": format!("Studio Download v{CURRENT_VERSION}"),
            "published_at": "",
            "has_update": false,
            "force_update": false,
            "update_message": fetch_error.clone().unwrap_or_default(),
            "release_url": GITHUB_RELEASES_URL,
            "download_url": GITHUB_RELEASES_URL,
            "installer_url": "",
            "installer_name": "",
            "installer_size": 0,
            "installer_size_formatted": "",
            "source": "github",
            "error": fetch_error.unwrap_or_default()
        });
    };

    let latest_clean = rel
        .tag_name
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string();
    let has_update = is_newer_version(&latest_clean, CURRENT_VERSION);
    let release_url = if rel.html_url.trim().is_empty() {
        GITHUB_RELEASES_URL.to_string()
    } else {
        rel.html_url.clone()
    };

    let best_asset = select_windows_installer_asset(&rel.assets);
    let (installer_url, installer_name, installer_size, installer_size_formatted) =
        if let Some(a) = best_asset {
            (
                a.browser_download_url.clone(),
                a.name.clone(),
                a.size,
                format_bytes_human(a.size),
            )
        } else {
            (String::new(), String::new(), 0u64, String::new())
        };

    json!({
        "current_version": CURRENT_VERSION,
        "latest_version": latest_clean,
        "release_name": if rel.name.trim().is_empty() { format!("Studio Download {}", rel.tag_name) } else { rel.name },
        "published_at": rel.published_at,
        "has_update": has_update,
        "force_update": false,
        "update_message": rel.body.trim(),
        "release_url": release_url,
        "download_url": release_url,
        "installer_url": installer_url,
        "installer_name": installer_name,
        "installer_size": installer_size,
        "installer_size_formatted": installer_size_formatted,
        "source": "github",
        "error": ""
    })
}

#[derive(Clone)]
pub struct UpdateManager {
    state: Arc<RwLock<Value>>,
    in_progress: Arc<AtomicBool>,
}

impl Default for UpdateManager {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateManager {
    pub fn new() -> Self {
        Self {
            state: Arc::new(RwLock::new(json!({
                "status": "idle",
                "progress": 0.0,
                "downloaded": "0 MB",
                "total": "0 MB",
                "speed": "",
                "installer_name": "",
                "message": "",
                "error": ""
            }))),
            in_progress: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn get_status(&self) -> Value {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set_and_broadcast(&self, ws_tx: &broadcast::Sender<String>, val: Value) {
        {
            let mut st = self.state.write().unwrap_or_else(|e| e.into_inner());
            *st = val.clone();
        }
        let msg = json!({
            "type": "app_update",
            "data": val
        })
        .to_string();
        let _ = ws_tx.send(msg);
    }

    pub fn start_install(
        &self,
        installer_url: String,
        installer_name: Option<String>,
        ws_tx: broadcast::Sender<String>,
        on_exit_app: Option<ExitAppFn>,
    ) -> Result<Value, String> {
        let safe_url = is_trusted_github_asset_url(&installer_url)?;

        if self
            .in_progress
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("Proses unduh pembaruan sedang berjalan.".to_string());
        }

        let raw_name = installer_name
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                Url::parse(&safe_url)
                    .ok()
                    .and_then(|u| u.path_segments()?.last().map(|s| s.to_string()))
            })
            .unwrap_or_else(|| "StudioDownload-setup.exe".to_string());

        let ext = if raw_name.to_ascii_lowercase().ends_with(".msi") {
            "msi"
        } else {
            "exe"
        };
        let stem = raw_name
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or(&raw_name);
        let safe_filename = format!("{}.{ext}", clean_filename(stem, 96));

        let mgr = self.clone();
        mgr.set_and_broadcast(
            &ws_tx,
            json!({
                "status": "downloading",
                "progress": 0.0,
                "downloaded": "0 MB",
                "total": "Menghitung...",
                "speed": "0 KB/s",
                "installer_name": safe_filename,
                "message": "Menghubungkan ke GitHub Releases...",
                "error": ""
            }),
        );

        let filename_for_task = safe_filename.clone();
        tokio::spawn(async move {
            let result = mgr
                .download_and_launch(&safe_url, &filename_for_task, ext, &ws_tx, on_exit_app)
                .await;
            if let Err(err) = result {
                mgr.set_and_broadcast(
                    &ws_tx,
                    json!({
                        "status": "error",
                        "progress": 0.0,
                        "downloaded": "0 MB",
                        "total": "0 MB",
                        "speed": "",
                        "installer_name": filename_for_task,
                        "message": "Gagal memasang pembaruan.",
                        "error": err
                    }),
                );
            }
            mgr.in_progress.store(false, Ordering::SeqCst);
        });

        Ok(self.get_status())
    }

    async fn download_and_launch(
        &self,
        safe_url: &str,
        filename: &str,
        ext: &str,
        ws_tx: &broadcast::Sender<String>,
        on_exit_app: Option<ExitAppFn>,
    ) -> Result<(), String> {
        let http = build_github_client(600);
        let resp = http
            .get(safe_url)
            .send()
            .await
            .map_err(|e| format!("Gagal mengunduh installer dari GitHub: {e}"))?;

        if !resp.status().is_success() {
            return Err(format!(
                "GitHub mengembalikan HTTP {} saat mengunduh installer.",
                resp.status().as_u16()
            ));
        }

        let total = resp.content_length().unwrap_or(0);
        let update_dir: PathBuf = std::env::temp_dir().join("StudioDownloadUpdate");
        fs::create_dir_all(&update_dir)
            .map_err(|e| format!("Gagal membuat folder sementara update: {e}"))?;
        let dest_path = update_dir.join(filename);
        let part_path = update_dir.join(format!("{filename}.part"));

        let mut file = tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| format!("Gagal menulis file installer: {e}"))?;

        let mut stream = resp.bytes_stream();
        let mut downloaded: u64 = 0;
        let started = std::time::Instant::now();
        let mut last_emit = std::time::Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or_else(std::time::Instant::now);

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("Koneksi terputus saat mengunduh update: {e}"))?;
            file.write_all(&chunk)
                .await
                .map_err(|e| format!("Gagal menyimpan data update: {e}"))?;
            downloaded += chunk.len() as u64;

            if last_emit.elapsed().as_millis() >= 150 {
                last_emit = std::time::Instant::now();
                let pct = if total > 0 {
                    ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 99.5)
                } else {
                    50.0
                };
                let secs = started.elapsed().as_secs_f64().max(0.1);
                let spd = (downloaded as f64 / secs) as u64;
                self.set_and_broadcast(
                    ws_tx,
                    json!({
                        "status": "downloading",
                        "progress": (pct * 10.0).round() / 10.0,
                        "downloaded": format_bytes_human(downloaded),
                        "total": if total > 0 { format_bytes_human(total) } else { "Mengunduh...".to_string() },
                        "speed": format!("{}/s", format_bytes_human(spd)),
                        "installer_name": filename,
                        "message": "Mengunduh installer dari GitHub Releases...",
                        "error": ""
                    }),
                );
            }
        }

        file.flush()
            .await
            .map_err(|e| format!("Gagal menyelesaikan penulisan installer: {e}"))?;
        drop(file);

        if downloaded < 100_000 {
            let _ = fs::remove_file(&part_path);
            return Err("File installer tidak valid atau terlalu kecil.".to_string());
        }

        let _ = fs::remove_file(&dest_path);
        fs::rename(&part_path, &dest_path)
            .map_err(|e| format!("Gagal menyiapkan file installer: {e}"))?;

        self.set_and_broadcast(
            ws_tx,
            json!({
                "status": "launching",
                "progress": 100.0,
                "downloaded": format_bytes_human(downloaded),
                "total": format_bytes_human(downloaded),
                "speed": "Selesai",
                "installer_name": filename,
                "message": "Installer siap! Membuka jendela instalasi Studio Download...",
                "error": ""
            }),
        );

        #[cfg(windows)]
        {
            if ext == "msi" {
                StdCommand::new("msiexec")
                    .arg("/i")
                    .arg(&dest_path)
                    .spawn()
                    .map_err(|e| format!("Gagal menjalankan installer MSI: {e}"))?;
            } else {
                StdCommand::new(&dest_path)
                    .spawn()
                    .map_err(|e| format!("Gagal menjalankan installer EXE: {e}"))?;
            }
        }

        if let Some(exit_fn) = on_exit_app {
            tokio::time::sleep(Duration::from_millis(1400)).await;
            exit_fn();
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_semver_and_compares_correctly() {
        assert!(is_newer_version("2.1.0", "2.0.0"));
        assert!(is_newer_version("v2.10.0", "v2.2.0"));
        assert!(is_newer_version("2.1.1", "2.1"));
        assert!(!is_newer_version("2.1.0", "2.1"));
        assert!(!is_newer_version("2.0.0", "2.1.0"));
    }

    #[test]
    fn selects_nsis_setup_exe_over_msi() {
        let assets = vec![
            GitHubReleaseAsset {
                name: "Studio Download_2.2.0_x64_en-US.msi".to_string(),
                browser_download_url: "https://github.com/EmFaisal-code/Studio-Download/releases/download/v2.2.0/Studio.Download_2.2.0_x64_en-US.msi".to_string(),
                size: 80_000_000,
            },
            GitHubReleaseAsset {
                name: "Studio Download_2.2.0_x64-setup.exe".to_string(),
                browser_download_url: "https://github.com/EmFaisal-code/Studio-Download/releases/download/v2.2.0/Studio.Download_2.2.0_x64-setup.exe".to_string(),
                size: 72_000_000,
            },
        ];
        let picked = select_windows_installer_asset(&assets).unwrap();
        assert!(picked.name.ends_with("-setup.exe"));
    }

    #[test]
    fn rejects_untrusted_installer_urls() {
        assert!(is_trusted_github_asset_url(
            "https://github.com/EmFaisal-code/Studio-Download/releases/download/v2.1.0/Studio.Download_2.1.0_x64-setup.exe"
        )
        .is_ok());

        for bad in [
            "http://github.com/EmFaisal-code/Studio-Download/releases/download/v2.1.0/setup.exe",
            "https://evil.example/setup.exe",
            "https://github.com/attacker/repo/releases/download/v1.0/setup.exe",
            "https://github.com/EmFaisal-code/Studio-Download/releases/download/v2.1.0/payload.bat",
            "https://127.0.0.1:8080/setup.exe",
        ] {
            assert!(
                is_trusted_github_asset_url(bad).is_err(),
                "expected {bad} to be rejected"
            );
        }
    }

    #[test]
    fn parses_web_release_tag_and_expanded_assets() {
        assert_eq!(
            extract_tag_from_release_url(
                "https://github.com/EmFaisal-code/Studio-Download/releases/tag/v2.1.0"
            )
            .as_deref(),
            Some("v2.1.0")
        );

        let html = r#"
          <a href="/EmFaisal-code/Studio-Download/releases/download/v2.1.0/Studio.Download_2.1.0_x64-setup.exe">exe</a>
          <a href="/EmFaisal-code/Studio-Download/releases/download/v2.1.0/Studio.Download_2.1.0_x64_en-US.msi">msi</a>
          <a href="/EmFaisal-code/Studio-Download/releases/download/v2.1.0/Studio.Download_2.1.0_x64-setup.exe">dup</a>
        "#;
        let assets = parse_expanded_assets_html(html);
        assert_eq!(assets.len(), 2);
        let picked = select_windows_installer_asset(&assets).unwrap();
        assert_eq!(picked.name, "Studio.Download_2.1.0_x64-setup.exe");
        assert!(is_trusted_github_asset_url(&picked.browser_download_url).is_ok());
    }
}
