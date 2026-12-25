use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub user_id: String,
    pub username: String,
    pub role: String,
    #[serde(default)]
    pub contact: String,
    #[serde(default)]
    pub registered_at: String,
    #[serde(default = "default_version")]
    pub app_version: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub last_active: String,
    #[serde(default)]
    pub is_guest: bool,
}

fn default_version() -> String {
    "v2.0-rust".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub download_dir: String,
    pub default_resolution: String,
    pub default_format: String,
    #[serde(default)]
    pub download_subtitles: bool,
    #[serde(default = "default_true")]
    pub embed_thumbnail: bool,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_cookie_source")]
    pub cookie_source: String,
    #[serde(default = "default_cookie_browser")]
    pub cookie_browser: String,
    #[serde(default)]
    pub cookie_file: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_lang")]
    pub language: String,
    #[serde(default = "default_concurrent")]
    pub max_concurrent_downloads: usize,
    #[serde(default)]
    pub download_speed_limit: u64,
    #[serde(default)]
    pub user_profile: Option<UserProfile>,
    #[serde(default)]
    pub onboarding_completed: bool,
}

fn default_true() -> bool {
    true
}
fn default_port() -> u16 {
    8080
}
fn default_cookie_source() -> String {
    "auto".to_string()
}
fn default_cookie_browser() -> String {
    "chrome".to_string()
}
fn default_theme() -> String {
    "developer-zinc".to_string()
}
fn default_lang() -> String {
    "id".to_string()
}
fn default_concurrent() -> usize {
    2
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SettingsPatch {
    pub download_dir: Option<String>,
    pub default_resolution: Option<String>,
    pub default_format: Option<String>,
    pub download_subtitles: Option<bool>,
    pub embed_thumbnail: Option<bool>,
    pub cookie_source: Option<String>,
    pub cookie_browser: Option<String>,
    pub cookie_file: Option<String>,
    pub theme: Option<String>,
    pub language: Option<String>,
    pub max_concurrent_downloads: Option<usize>,
    pub download_speed_limit: Option<u64>,
    pub user_profile: Option<UserProfile>,
    pub onboarding_completed: Option<bool>,
}

pub fn atomic_write_json<T: Serialize>(target: &Path, data: &T) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating dir: {e}"))?;
    }
    let tmp_name = format!(
        ".{}.{}.{}.tmp",
        target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("data"),
        std::process::id(),
        Uuid::new_v4().simple()
    );
    let tmp_path = target.with_file_name(tmp_name);
    let json = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    {
        let mut f = fs::File::create(&tmp_path).map_err(|e| e.to_string())?;
        f.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp_path, target).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        e.to_string()
    })
}

fn is_dir_writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let test = dir.join(format!(".perm_check_{}", std::process::id()));
    let ok = fs::write(&test, b"ok").is_ok();
    let _ = fs::remove_file(&test);
    ok
}

pub fn resolve_app_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("STUDIO_APP_DIR") {
        let p = PathBuf::from(override_dir);
        if is_dir_writable(&p) {
            return p;
        }
    }

    // In workspace dev layout, prefer the parent project root if frontend/ exists there
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("frontend").join("index.html").exists() && is_dir_writable(&cwd) {
            return cwd;
        }
        if let Some(parent) = cwd.parent() {
            if parent.join("frontend").join("index.html").exists() && is_dir_writable(parent) {
                return parent.to_path_buf();
            }
        }
        if let Some(gp) = cwd.parent().and_then(|p| p.parent()) {
            if gp.join("frontend").join("index.html").exists() && is_dir_writable(gp) {
                return gp.to_path_buf();
            }
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            if (exe_dir.join("portable.flag").exists() || exe_dir.join("portable.dat").exists())
                && is_dir_writable(exe_dir)
            {
                return exe_dir.to_path_buf();
            }
        }
    }

    let appdata = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("StudioDownload");
    let _ = fs::create_dir_all(&appdata);
    appdata
}

pub fn resolve_frontend_dir(app_dir: &Path) -> PathBuf {
    let mut candidates = vec![app_dir.join("frontend")];
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors().skip(1) {
            candidates.push(anc.join("frontend"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors() {
            candidates.push(anc.join("frontend"));
        }
    }
    for c in &candidates {
        if c.join("index.html").exists() {
            return c.clone();
        }
    }
    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("frontend"))
}

pub fn resolve_extension_dir(app_dir: &Path) -> PathBuf {
    let mut candidates = vec![app_dir.join("Extension"), app_dir.join("extra")];
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors().skip(1) {
            candidates.push(anc.join("Extension"));
            candidates.push(anc.join("extra"));
        }
    }
    for c in &candidates {
        if c.join("manifest.json").exists() {
            return c.clone();
        }
    }
    for c in &candidates {
        if c.exists() {
            return c.clone();
        }
    }
    candidates[0].clone()
}

pub fn find_ytdlp_bin(app_dir: &Path) -> String {
    let mut local_candidates = vec![app_dir.join("yt-dlp.exe"), app_dir.join("yt-dlp")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            local_candidates.insert(0, dir.join("yt-dlp.exe"));
            local_candidates.insert(1, dir.join("bin").join("yt-dlp.exe"));
        }
    }
    for c in local_candidates {
        if c.exists() {
            return c.to_string_lossy().to_string();
        }
    }
    if let Ok(p) = which::which("yt-dlp") {
        return p.to_string_lossy().to_string();
    }
    for fallback in [
        r"C:\Users\faisa\Python313\Scripts\yt-dlp.exe",
        r"C:\Program Files\yt-dlp\yt-dlp.exe",
    ] {
        if Path::new(fallback).exists() {
            return fallback.to_string();
        }
    }
    "yt-dlp".to_string()
}

pub fn find_ffmpeg_bin(app_dir: &Path) -> String {
    let mut local_candidates = vec![app_dir.join("ffmpeg.exe"), app_dir.join("ffmpeg")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            local_candidates.insert(0, dir.join("ffmpeg.exe"));
            local_candidates.insert(1, dir.join("bin").join("ffmpeg.exe"));
        }
    }
    for c in local_candidates {
        if c.exists() {
            return c.to_string_lossy().to_string();
        }
    }
    if let Ok(p) = which::which("ffmpeg") {
        return p.to_string_lossy().to_string();
    }
    for fallback in [
        r"C:\ffmpeg-master-latest-win64-gpl-shared\bin\ffmpeg.exe",
        r"C:\Program Files\ffmpeg-2025-06-04-git-a4c1a5b084-full_build\bin\ffmpeg.exe",
    ] {
        if Path::new(fallback).exists() {
            return fallback.to_string();
        }
    }
    "ffmpeg".to_string()
}

pub fn find_node_bin() -> Option<String> {
    if let Ok(p) = which::which("node") {
        return Some(p.to_string_lossy().to_string());
    }
    for fallback in [
        r"C:\Program Files\nodejs\node.exe",
        r"C:\Program Files (x86)\nodejs\node.exe",
    ] {
        if Path::new(fallback).exists() {
            return Some(fallback.to_string());
        }
    }
    None
}

#[derive(Clone)]
pub struct ConfigStore {
    pub app_dir: PathBuf,
    settings_path: PathBuf,
    users_path: PathBuf,
    lock: Arc<RwLock<()>>,
}

impl ConfigStore {
    pub fn new(app_dir: PathBuf) -> Self {
        let settings_path = app_dir.join("settings.json");
        let users_path = app_dir.join("users.json");
        Self {
            app_dir,
            settings_path,
            users_path,
            lock: Arc::new(RwLock::new(())),
        }
    }

    pub fn default_settings(&self) -> AppSettings {
        let dl_dir = dirs::download_dir()
            .unwrap_or_else(|| self.app_dir.join("Downloads"))
            .join("StudioDownload");
        let cookie_file = self.app_dir.join("cookies.txt");
        AppSettings {
            download_dir: dl_dir.to_string_lossy().to_string(),
            default_resolution: "best".to_string(),
            default_format: "mkv".to_string(),
            download_subtitles: false,
            embed_thumbnail: true,
            port: 8080,
            cookie_source: "auto".to_string(),
            cookie_browser: "chrome".to_string(),
            cookie_file: if cookie_file.exists() {
                cookie_file.to_string_lossy().to_string()
            } else {
                String::new()
            },
            theme: "developer-zinc".to_string(),
            language: "id".to_string(),
            max_concurrent_downloads: 2,
            download_speed_limit: 0,
            user_profile: None,
            onboarding_completed: false,
        }
    }

    pub fn get_settings(&self) -> AppSettings {
        let _guard = self.lock.read().unwrap_or_else(|e| e.into_inner());
        if !self.settings_path.exists() {
            return self.default_settings();
        }
        match fs::read_to_string(&self.settings_path) {
            Ok(raw) => serde_json::from_str::<AppSettings>(&raw)
                .unwrap_or_else(|_| self.default_settings()),
            Err(_) => self.default_settings(),
        }
    }

    pub fn update_settings(&self, patch: SettingsPatch) -> AppSettings {
        let _guard = self.lock.write().unwrap_or_else(|e| e.into_inner());
        let mut current = if self.settings_path.exists() {
            fs::read_to_string(&self.settings_path)
                .ok()
                .and_then(|s| serde_json::from_str::<AppSettings>(&s).ok())
                .unwrap_or_else(|| self.default_settings())
        } else {
            self.default_settings()
        };

        if let Some(v) = patch.download_dir {
            current.download_dir = v;
        }
        if let Some(v) = patch.default_resolution {
            current.default_resolution = v;
        }
        if let Some(v) = patch.default_format {
            current.default_format = v;
        }
        if let Some(v) = patch.download_subtitles {
            current.download_subtitles = v;
        }
        if let Some(v) = patch.embed_thumbnail {
            current.embed_thumbnail = v;
        }
        if let Some(v) = patch.cookie_source {
            current.cookie_source = v;
        }
        if let Some(v) = patch.cookie_browser {
            current.cookie_browser = v;
        }
        if let Some(v) = patch.cookie_file {
            current.cookie_file = v;
        }
        if let Some(v) = patch.theme {
            current.theme = v;
        }
        if let Some(v) = patch.language {
            current.language = v;
        }
        if let Some(v) = patch.max_concurrent_downloads {
            current.max_concurrent_downloads = v;
        }
        if let Some(v) = patch.download_speed_limit {
            current.download_speed_limit = v;
        }
        if let Some(v) = patch.user_profile {
            current.user_profile = Some(v);
        }
        if let Some(v) = patch.onboarding_completed {
            current.onboarding_completed = v;
        }

        let _ = fs::create_dir_all(&current.download_dir);
        let _ = atomic_write_json(&self.settings_path, &current);
        current
    }

    pub fn get_users_registry(&self) -> Vec<UserProfile> {
        let _guard = self.lock.read().unwrap_or_else(|e| e.into_inner());
        if !self.users_path.exists() {
            return vec![];
        }
        fs::read_to_string(&self.users_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<UserProfile>>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_user_to_registry(&self, profile: UserProfile) -> Vec<UserProfile> {
        let _guard = self.lock.write().unwrap_or_else(|e| e.into_inner());
        let mut users = if self.users_path.exists() {
            fs::read_to_string(&self.users_path)
                .ok()
                .and_then(|s| serde_json::from_str::<Vec<UserProfile>>(&s).ok())
                .unwrap_or_default()
        } else {
            vec![]
        };

        if let Some(existing) = users
            .iter_mut()
            .find(|u| u.user_id == profile.user_id || u.username == profile.username)
        {
            *existing = profile;
        } else {
            users.push(profile);
        }
        let _ = atomic_write_json(&self.users_path, &users);
        users
    }

    pub fn register_user(&self, username: &str, role: Option<String>, contact: Option<String>) -> UserProfile {
        let settings = self.get_settings();
        let existing = settings.user_profile;
        let now_iso = Local::now().to_rfc3339();
        let user_id = existing
            .as_ref()
            .map(|p| p.user_id.clone())
            .filter(|id| !id.is_empty() && id != "guest_session")
            .unwrap_or_else(|| format!("usr_{}", &Uuid::new_v4().simple().to_string()[..8]));
        let registered_at = existing
            .as_ref()
            .map(|p| p.registered_at.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| now_iso.clone());

        let profile = UserProfile {
            user_id,
            username: username.trim().to_string(),
            role: role.unwrap_or_else(|| "Editor / Creator".to_string()),
            contact: contact.unwrap_or_default().trim().to_string(),
            registered_at,
            app_version: "v2.0-rust".to_string(),
            platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            last_active: now_iso,
            is_guest: false,
        };

        self.update_settings(SettingsPatch {
            user_profile: Some(profile.clone()),
            onboarding_completed: Some(true),
            ..Default::default()
        });
        self.save_user_to_registry(profile.clone());
        profile
    }

    pub fn cookie_file_path(&self) -> PathBuf {
        let settings = self.get_settings();
        if !settings.cookie_file.trim().is_empty() {
            PathBuf::from(settings.cookie_file)
        } else {
            self.app_dir.join("cookies.txt")
        }
    }

    /// Returns yt-dlp CLI arguments for cookies & Node.js runtime.
    pub fn ydl_cookie_args(&self) -> Vec<String> {
        let mut args = vec!["--remote-components".to_string(), "ejs:github".to_string()];
        if let Some(node_exe) = find_node_bin() {
            args.push("--js-runtimes".to_string());
            args.push(format!("node:{node_exe}"));
        }

        let settings = self.get_settings();
        match settings.cookie_source.as_str() {
            "none" => args,
            "browser" => {
                args.push("--cookies-from-browser".to_string());
                args.push(settings.cookie_browser);
                args
            }
            "file" | "auto" | _ => {
                let cf = self.cookie_file_path();
                if cf.exists() && cf.is_file() {
                    if let Ok(meta) = fs::metadata(&cf) {
                        if meta.len() > 20 {
                            args.push("--cookies".to_string());
                            args.push(cf.to_string_lossy().to_string());
                        }
                    }
                }
                args
            }
        }
    }
}
