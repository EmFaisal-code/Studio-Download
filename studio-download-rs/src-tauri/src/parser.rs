use crate::config::{find_ytdlp_bin, ConfigStore};
use crate::security::validate_external_url;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use url::Url;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static YT_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(youtube\.com|youtu\.be)").unwrap());
static TT_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(tiktok\.com|vt\.tiktok\.com|vm\.tiktok\.com)").unwrap());
static IG_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(instagram\.com|instagr\.am)").unwrap());
static ANSI_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\x1b\[[0-9;]*[a-zA-Z]").unwrap());
static INVALID_FILENAME_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"[\\/*?:"<>|]"#).unwrap());
static MULTI_SPACE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());

pub fn is_youtube_url(url: &str) -> bool {
    YT_RE.is_match(url)
}

pub fn is_tiktok_url(url: &str) -> bool {
    TT_RE.is_match(url)
}

pub fn is_instagram_url(url: &str) -> bool {
    IG_RE.is_match(url)
}

pub fn is_stream_url(url: &str) -> bool {
    let base = url.split('?').next().unwrap_or("").to_ascii_lowercase();
    let low = url.to_ascii_lowercase();
    base.ends_with(".m3u8")
        || base.ends_with(".mpd")
        || base.ends_with(".ts")
        || base.ends_with(".mp4")
        || low.contains("/hls/")
        || low.contains(".m3u8")
        || low.contains("/manifest/")
}

pub fn format_duration(seconds: u64) -> String {
    if seconds == 0 {
        return "00:00".to_string();
    }
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn format_time_label(seconds: f64) -> String {
    let secs = seconds.max(0.0) as u64;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h:02}.{m:02}.{s:02}")
    } else {
        format!("{m:02}.{s:02}")
    }
}

pub fn format_bytes(size_bytes: u64) -> String {
    if size_bytes == 0 {
        return "Estimasi N/A".to_string();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut idx = 0usize;
    let mut val = size_bytes as f64;
    while val >= 1024.0 && idx < units.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx >= 3 {
        format!("{val:.2} {}", units[idx])
    } else if idx >= 1 {
        format!("{val:.1} {}", units[idx])
    } else {
        format!("{} B", size_bytes)
    }
}

pub fn get_prores_bitrate_mbps(height: u64, fps: u64) -> u64 {
    let mult = if fps > 0 { fps as f64 / 30.0 } else { 1.0 };
    let base = if height >= 4320 {
        1884.0
    } else if height >= 2160 {
        471.0
    } else if height >= 1440 {
        208.0
    } else if height >= 1080 {
        117.0
    } else if height >= 720 {
        59.0
    } else if height >= 480 {
        27.0
    } else if height >= 360 {
        15.0
    } else if height >= 240 {
        8.0
    } else {
        4.0
    };
    (base * mult) as u64
}

pub fn clean_filename(raw: &str, max_len: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "video".to_string();
    }
    let no_colon = trimmed.replace(':', " - ");
    let collapsed = MULTI_SPACE_RE.replace_all(&no_colon, " ");
    let no_bad = INVALID_FILENAME_RE.replace_all(&collapsed, "");
    let printable: String = no_bad
        .chars()
        .filter(|c| !c.is_control() && (*c as u32) >= 32)
        .collect();
    let mut cleaned = printable.trim().to_string();

    let win_reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
        "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let first_seg = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    if win_reserved.contains(&first_seg.as_str()) {
        cleaned = format!("_{cleaned}");
    }

    if cleaned.chars().count() > max_len {
        cleaned = cleaned.chars().take(max_len).collect();
    }
    cleaned = cleaned
        .trim_end_matches(|c: char| c.is_whitespace() || c == '.' || c == '-')
        .trim()
        .to_string();
    if cleaned.is_empty() {
        "video".to_string()
    } else {
        cleaned
    }
}

pub fn normalize_youtube_url(url: &str) -> String {
    let clean = url.trim();
    let Ok(parsed) = Url::parse(clean) else {
        return clean.to_string();
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host.contains("youtu.be") {
        if let Some(vid) = parsed.path().trim_start_matches('/').split('/').next() {
            if vid.len() == 11 {
                return format!("https://www.youtube.com/watch?v={vid}");
            }
        }
    }
    if host.contains("youtube.com") || host.contains("youtube-nocookie.com") {
        let segs: Vec<&str> = parsed.path().split('/').filter(|s| !s.is_empty()).collect();
        if segs.len() >= 2
            && matches!(segs[0], "shorts" | "live" | "embed" | "v")
            && segs[1].len() == 11
        {
            return format!("https://www.youtube.com/watch?v={}", segs[1]);
        }
        for (k, v) in parsed.query_pairs() {
            if k == "v" && v.len() == 11 {
                return format!("https://www.youtube.com/watch?v={v}");
            }
        }
    }
    clean.to_string()
}

pub fn normalize_instagram_url(url: &str) -> String {
    let clean = url.trim();
    let Ok(mut parsed) = Url::parse(clean) else {
        return clean.to_string();
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host.contains("instagram.com") || host.contains("instagr.am") {
        let img_idx = parsed
            .query_pairs()
            .find(|(k, _)| k == "img_index")
            .map(|(_, v)| v.to_string());
        parsed.set_query(None);
        if let Some(idx) = img_idx {
            parsed.query_pairs_mut().append_pair("img_index", &idx);
        }
        return parsed.to_string();
    }
    clean.to_string()
}

pub async fn fetch_tiktok_tikwm(url: &str) -> Option<Value> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/128.0.0.0 Safari/537.36")
        .build()
        .ok()?;
    let resp = http
        .post("https://www.tikwm.com/api/")
        .header("Referer", "https://www.tikwm.com/")
        .form(&[("url", url), ("hd", "1")])
        .send()
        .await
        .ok()?;
    let json = resp.json::<Value>().await.ok()?;
    if json.get("code").and_then(|c| c.as_i64()) == Some(0) {
        return json.get("data").cloned();
    }
    None
}

async fn run_ytdlp_json(
    ytdlp_bin: &str,
    url: &str,
    extra_args: &[String],
) -> Result<Value, String> {
    let mut cmd = Command::new(ytdlp_bin);
    cmd.arg("--dump-single-json")
        .arg("--skip-download")
        .arg("--no-warnings")
        .arg("--quiet")
        .args(extra_args)
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = tokio::time::timeout(Duration::from_secs(45), cmd.output())
        .await
        .map_err(|_| "Waktu tunggu analisis link habis (timeout 45 detik).".to_string())?
        .map_err(|e| format!("Gagal menjalankan yt-dlp ({ytdlp_bin}): {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let cleaned = ANSI_RE.replace_all(&stderr, "").trim().to_string();
        return Err(if cleaned.is_empty() {
            format!("yt-dlp keluar dengan kode {:?}", output.status.code())
        } else {
            cleaned
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str::<Value>(stdout.trim())
        .map_err(|e| format!("Gagal membaca JSON metadata dari yt-dlp: {e}"))
}

fn translate_ytdlp_error(raw_err: &str, is_ig: bool) -> String {
    let clean = ANSI_RE.replace_all(raw_err, "").trim().to_string();
    let low = clean.to_ascii_lowercase();
    if low.contains("dpapi") {
        return "CHROME_DPAPI_BLOCKED: Google Chrome versi terbaru memblokir pembacaan cookies langsung. Gunakan opsi 'AUTO // File cookies.txt' di menu CONFIG dengan ekstensi Studio Download.".to_string();
    }
    if low.contains("could not copy") && low.contains("cookie database") {
        return "BROWSER_LOCKED: Database cookie browser terkunci karena browser sedang dibuka. Tutup browser atau gunakan ekstensi Studio Download untuk menyinkronkan cookies.txt.".to_string();
    }
    if low.contains("page needs to be reloaded") {
        return "YOUTUBE_RELOAD_REQUIRED: YouTube menolak sesi halaman saat ini ('The page needs to be reloaded'). Silakan sinkronkan ulang cookies YouTube terbaru lewat ekstensi Chrome Studio Download atau perbarui yt-dlp.".to_string();
    }
    if low.contains("sign in to confirm") || low.contains("not a bot") {
        return "BOT_CHECK_REQUIRED: YouTube mewajibkan verifikasi autentikasi. Silakan sinkronkan cookies.txt terbaru melalui menu CONFIG.".to_string();
    }
    if low.contains("private video") {
        return "Video ini bersifat privat (Private Video). Diperlukan login akun yang memiliki izin akses.".to_string();
    }
    if low.contains("video unavailable") || low.contains("is unavailable") {
        return "Video tidak tersedia atau telah dihapus oleh pemiliknya.".to_string();
    }
    if low.contains("no video formats found") || low.contains("there is no video in this post") {
        return "Postingan Instagram ini hanya berisi foto/gambar atau format media yang belum didukung yt-dlp.".to_string();
    }
    if is_ig
        && (low.contains("login required")
            || low.contains("empty media response")
            || low.contains("rate-limit")
            || low.contains("redirected to login"))
    {
        return "INSTAGRAM_LOGIN_REQUIRED: Instagram membatasi akses postingan ini tanpa login. Buka Instagram di Chrome lalu klik ikon ekstensi Studio Download untuk sinkronisasi cookies.".to_string();
    }
    format!("Gagal menganalisis link: {clean}")
}

pub async fn parse_url(
    raw_url: &str,
    custom_headers: Option<&HashMap<String, String>>,
    stream_title: Option<&str>,
    config: &ConfigStore,
) -> Result<Value, String> {
    let validated = validate_external_url(raw_url)?;
    let is_yt = is_youtube_url(&validated);
    let is_tt = is_tiktok_url(&validated);
    let is_ig = is_instagram_url(&validated);
    let url = if is_yt {
        normalize_youtube_url(&validated)
    } else if is_ig {
        normalize_instagram_url(&validated)
    } else {
        validated
    };
    let is_stream = is_stream_url(&url);

    // 1. Fast TikTok extraction via TikWM (no watermark)
    if is_tt {
        if let Some(tt) = fetch_tiktok_tikwm(&url).await {
            let author = tt
                .get("author")
                .and_then(|a| a.get("unique_id").or_else(|| a.get("nickname")))
                .and_then(|v| v.as_str())
                .unwrap_or("tiktok_creator");
            let author_display = format!("@{author}");
            let raw_title = tt
                .get("title")
                .and_then(|v| v.as_str())
                .or(stream_title)
                .unwrap_or("");
            let display_title = if raw_title.is_empty() {
                format!("TikTok VT by {author_display}")
            } else {
                clean_filename(raw_title, 120)
            };
            let dur_sec = tt.get("duration").and_then(|v| v.as_u64()).unwrap_or(0);
            let cover = tt
                .get("cover")
                .or_else(|| tt.get("origin_cover"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let views = tt
                .get("play_count")
                .and_then(|v| v.as_u64())
                .map(|n| n.to_string())
                .unwrap_or_else(|| "N/A".to_string());

            let std_sz = tt.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            let hd_sz = tt.get("hd_size").and_then(|v| v.as_u64()).unwrap_or(0);
            let best_sz = std_sz.max(hd_sz);
            let play_url = tt.get("play").and_then(|v| v.as_str()).unwrap_or("");
            let hdplay_url = tt.get("hdplay").and_then(|v| v.as_str()).unwrap_or(play_url);
            let music_url = tt.get("music").and_then(|v| v.as_str()).unwrap_or("");

            let mut resolutions = vec![json!({
                "height": 1080,
                "label": "Kualitas Asli (Source)",
                "badge": "Original Size",
                "codec": "H.264 / AAC",
                "fps": 30,
                "tbr": 0,
                "filesize": best_sz,
                "filesize_formatted": if best_sz > 0 { format_bytes(best_sz) } else { "File Size Asli".to_string() },
                "format_id": "tiktok_original",
                "container": "mp4",
                "direct_url": hdplay_url,
                "codecs": {
                    "compatible": {"codec": "H.264 (Source)", "format_id": "tiktok_original", "filesize": best_sz, "filesize_formatted": format_bytes(best_sz), "fps": 30},
                    "original": {"codec": "Original Source", "format_id": "tiktok_original", "filesize": best_sz, "filesize_formatted": format_bytes(best_sz), "fps": 30},
                    "prores": {"codec": "ProRes 422", "format_id": "tiktok_original", "filesize": best_sz, "filesize_formatted": format_bytes(best_sz), "fps": 30, "is_transcode": true}
                }
            })];

            if !play_url.is_empty() {
                resolutions.push(json!({
                    "height": 720,
                    "label": "720p Standar (No Watermark)",
                    "badge": "No Watermark",
                    "codec": "H.264 / AAC",
                    "fps": 30,
                    "tbr": 0,
                    "filesize": std_sz,
                    "filesize_formatted": if std_sz > 0 { format_bytes(std_sz) } else { "Standar (No WM)".to_string() },
                    "format_id": "tiktok_standard",
                    "container": "mp4",
                    "direct_url": play_url,
                    "codecs": {
                        "compatible": {"codec": "H.264", "format_id": "tiktok_standard", "filesize": std_sz, "filesize_formatted": format_bytes(std_sz), "fps": 30},
                        "original": {"codec": "Standard Stream", "format_id": "tiktok_standard", "filesize": std_sz, "filesize_formatted": format_bytes(std_sz), "fps": 30},
                        "prores": {"codec": "ProRes 422", "format_id": "tiktok_standard", "filesize": std_sz, "filesize_formatted": format_bytes(std_sz), "fps": 30, "is_transcode": true}
                    }
                }));
            }

            return Ok(json!({
                "type": "video",
                "id": tt.get("id").and_then(|v| v.as_str()).unwrap_or("tiktok_video"),
                "title": display_title,
                "uploader": author_display,
                "duration": format_duration(dur_sec),
                "duration_seconds": dur_sec,
                "views": views,
                "thumbnail": cover,
                "webpage_url": url,
                "source_type": "tiktok",
                "is_stream": false,
                "preview_url": if !play_url.is_empty() { play_url } else { hdplay_url },
                "preview_options": [
                    {"height": 1080, "label": "1080p HD (Original Source)", "url": hdplay_url, "format_id": "tiktok_orig"},
                    {"height": 720, "label": "720p Standar", "url": play_url, "format_id": "tiktok_std"}
                ],
                "resolutions": resolutions,
                "audio_presets": [
                    {"format": "mp3", "quality": "320", "label": "MP3 Audio VT (320 kbps)", "badge": "TikWM Audio", "filesize_formatted": "Audio MP3", "direct_url": music_url},
                    {"format": "m4a", "quality": "original", "label": "M4A (Original Sound)", "badge": "Original AAC", "filesize_formatted": "Audio M4A", "direct_url": music_url}
                ]
            }));
        }
    }

    // 2. yt-dlp sidecar extraction
    let ytdlp_bin = find_ytdlp_bin(&config.app_dir);
    let mut base_args: Vec<String> = vec![];
    if !is_ig {
        base_args.push("--no-playlist".to_string());
    }
    base_args.extend(config.ydl_cookie_args());
    if let Some(hdrs) = custom_headers {
        for (k, v) in hdrs {
            base_args.push("--add-header".to_string());
            base_args.push(format!("{k}:{v}"));
        }
    }

    let info = match run_ytdlp_json(&ytdlp_bin, &url, &base_args).await {
        Ok(v) => v,
        Err(first_err) => {
            let low = first_err.to_ascii_lowercase();
            let mut recovered: Option<Value> = None;
            let mut last_err = first_err;

            if is_yt
                && (low.contains("page needs to be reloaded")
                    || low.contains("requested format is not available")
                    || low.contains("sign in to confirm")
                    || low.contains("not a bot"))
            {
                // Attempt A: alternate YouTube player clients with existing cookies
                let mut alt_args = base_args.clone();
                alt_args.push("--extractor-args".to_string());
                alt_args.push("youtube:player_client=android_vr,tv_simply,web_safari,ios".to_string());
                match run_ytdlp_json(&ytdlp_bin, &url, &alt_args).await {
                    Ok(v) => recovered = Some(v),
                    Err(e2) => {
                        last_err = e2;
                        // Attempt B: cookieless alternate clients
                        let mut nocookie_args = Vec::new();
                        let mut skip_next = false;
                        for a in &alt_args {
                            if skip_next {
                                skip_next = false;
                                continue;
                            }
                            if a == "--cookies" || a == "--cookies-from-browser" {
                                skip_next = true;
                                continue;
                            }
                            nocookie_args.push(a.clone());
                        }
                        if nocookie_args.len() != alt_args.len() {
                            match run_ytdlp_json(&ytdlp_bin, &url, &nocookie_args).await {
                                Ok(v) => recovered = Some(v),
                                Err(e3) => last_err = e3,
                            }
                        }
                    }
                }
            }

            if let Some(v) = recovered {
                v
            } else if is_stream {
                return Ok(build_hls_fallback_metadata(&url, stream_title));
            } else {
                return Err(translate_ytdlp_error(&last_err, is_ig));
            }
        }
    };

    // Handle playlist / carousel
    if let Some(entries_arr) = info.get("entries").and_then(|v| v.as_array()) {
        let mut clean_entries = Vec::new();
        for (idx, item) in entries_arr.iter().enumerate() {
            if item.is_null() {
                continue;
            }
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("item_{}", idx + 1));
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Untitled Media");
            let item_url = item
                .get("webpage_url")
                .or_else(|| item.get("url"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("https://www.youtube.com/watch?v={id}"));
            let dur = item.get("duration").and_then(|v| v.as_u64()).unwrap_or(0);
            let thumb = item
                .get("thumbnail")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let uploader = item
                .get("uploader")
                .or_else(|| item.get("channel"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            clean_entries.push(json!({
                "id": id,
                "title": title,
                "url": item_url,
                "duration": if dur > 0 { format_duration(dur) } else { "--:--".to_string() },
                "duration_seconds": dur,
                "thumbnail": thumb,
                "uploader": uploader
            }));
        }
        return Ok(json!({
            "type": "playlist",
            "id": info.get("id").and_then(|v| v.as_str()).unwrap_or("playlist"),
            "title": info.get("title").and_then(|v| v.as_str()).unwrap_or("Playlist"),
            "uploader": info.get("uploader").and_then(|v| v.as_str()).unwrap_or("Various"),
            "video_count": clean_entries.len(),
            "count": clean_entries.len(),
            "entries": clean_entries,
            "videos": clean_entries
        }));
    }

    Ok(build_video_metadata(&info, &url, is_yt, is_ig, is_stream, stream_title))
}

fn build_hls_fallback_metadata(url: &str, stream_title: Option<&str>) -> Value {
    let host = Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "HLS Stream".to_string());
    let title = stream_title
        .filter(|s| !s.trim().is_empty())
        .map(|s| clean_filename(s, 120))
        .unwrap_or_else(|| "Stream Video".to_string());
    json!({
        "type": "video",
        "id": format!("stream_{}", chrono::Utc::now().timestamp()),
        "title": title,
        "uploader": host,
        "duration": "Live / Stream",
        "duration_seconds": 0,
        "views": "N/A",
        "thumbnail": "",
        "webpage_url": url,
        "source_type": "hls",
        "is_stream": true,
        "preview_url": url,
        "preview_options": [{"height": 1080, "label": "Stream Asli (Direct)", "url": url, "format_id": "hls"}],
        "resolutions": [
            {"height": 1080, "label": "1080p Full HD (Direct Stream)", "badge": "1080p HD", "codec": "H.264 / AAC", "fps": 30, "filesize": 0, "filesize_formatted": "Stream HLS", "format_id": "best", "container": "mp4"},
            {"height": 720, "label": "720p HD", "badge": "720p", "codec": "H.264 / AAC", "fps": 30, "filesize": 0, "filesize_formatted": "Stream HLS", "format_id": "best", "container": "mp4"}
        ],
        "audio_presets": [
            {"format": "mp3", "quality": "320", "label": "MP3 (320 kbps High Quality)", "badge": "Studio Audio", "filesize_formatted": "Audio Stream"},
            {"format": "m4a", "quality": "original", "label": "M4A (Original Container)", "badge": "Lossless Container", "filesize_formatted": "Audio Stream"}
        ]
    })
}

fn build_video_metadata(
    info: &Value,
    url: &str,
    is_yt: bool,
    is_ig: bool,
    is_stream: bool,
    stream_title: Option<&str>,
) -> Value {
    let duration_sec = info.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) as u64;
    let formats = info
        .get("formats")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    // Best audio size
    let mut best_audio_size = 0u64;
    for f in &formats {
        let vc = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("");
        let ac = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("");
        if vc == "none" && ac != "none" && !ac.is_empty() {
            let sz = f
                .get("filesize")
                .or_else(|| f.get("filesize_approx"))
                .and_then(|v| v.as_u64())
                .unwrap_or_else(|| {
                    let abr = f.get("abr").or_else(|| f.get("tbr")).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    if abr > 0.0 && duration_sec > 0 {
                        ((abr * 1000.0 / 8.0) * duration_sec as f64) as u64
                    } else {
                        0
                    }
                });
            if sz > best_audio_size {
                best_audio_size = sz;
            }
        }
    }

    // Group video streams by height -> best stream per codec family
    let mut by_height: BTreeMap<u64, HashMap<&'static str, (String, u64, u64, f64)>> =
        BTreeMap::new();
    for f in &formats {
        let ext = f.get("ext").and_then(|v| v.as_str()).unwrap_or("");
        let vc = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("");
        let ac = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("");
        let proto = f.get("protocol").and_then(|v| v.as_str()).unwrap_or("");
        let fid = f.get("format_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let h_opt = f.get("height").and_then(|v| v.as_u64());

        if ext == "mhtml" {
            continue;
        }
        if is_yt && (h_opt.is_none() || vc == "none" || h_opt.unwrap_or(0) < 144) {
            continue;
        }
        if !is_yt && vc == "none" && ac != "none" {
            continue;
        }
        if is_yt && (proto.starts_with("m3u8") || fid.starts_with('6')) {
            continue;
        }

        let h = h_opt.unwrap_or(720);
        let fps = f.get("fps").and_then(|v| v.as_f64()).unwrap_or(30.0) as u64;
        let tbr = f.get("tbr").or_else(|| f.get("vbr")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let mut fs = f
            .get("filesize")
            .or_else(|| f.get("filesize_approx"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if fs == 0 && tbr > 0.0 && duration_sec > 0 {
            fs = ((tbr * 1000.0 / 8.0) * duration_sec as f64) as u64;
        }
        if ac == "none" && best_audio_size > 0 {
            fs = fs.saturating_add(best_audio_size);
        }

        let cfam: &'static str = if vc.contains("av01") || vc.contains("av1") {
            "av1"
        } else if vc.contains("vp09") || vc.contains("vp9") {
            "vp9"
        } else {
            "h264"
        };

        let entry = by_height.entry(h).or_default();
        let replace = match entry.get(cfam) {
            None => true,
            Some((_, cur_fps, cur_fs, cur_tbr)) => {
                (fs > 0 && *cur_fs == 0) || fps > *cur_fps || (fps == *cur_fps && tbr > *cur_tbr)
            }
        };
        if replace {
            entry.insert(cfam, (fid, fps, fs, tbr));
        }
    }

    let mut resolutions: Vec<Value> = Vec::new();
    for (&h, fmap) in by_height.iter().rev() {
        let h264 = fmap.get("h264");
        let vp9 = fmap.get("vp9");
        let av1 = fmap.get("av1");
        let fallback = h264.or(vp9).or(av1).unwrap();

        let (comp_codec, comp_fid, comp_fps, comp_fs) = if let Some(s) = h264 {
            ("H.264", s.0.clone(), s.1, s.2)
        } else if let Some(s) = vp9 {
            ("H.264 (Transcode)", s.0.clone(), s.1, (s.2 as f64 * 1.05) as u64)
        } else {
            ("H.264", fallback.0.clone(), fallback.1, fallback.2)
        };

        let (orig_codec, orig_fid, orig_fps, orig_fs) = if let Some(s) = av1 {
            ("AV1", s.0.clone(), s.1, s.2)
        } else if let Some(s) = vp9 {
            ("VP9", s.0.clone(), s.1, s.2)
        } else {
            (comp_codec, comp_fid.clone(), comp_fps, comp_fs)
        };

        let prores_src = vp9.or(h264).or(av1).unwrap_or(fallback);
        let badge = if h >= 4320 {
            "8K Ultra HD".to_string()
        } else if h >= 2160 {
            "4K Ultra HD".to_string()
        } else if h >= 1440 {
            "2K QHD".to_string()
        } else if h >= 1080 {
            "1080p Full HD".to_string()
        } else if h >= 720 {
            "720p HD".to_string()
        } else {
            format!("{h}p SD")
        };

        resolutions.push(json!({
            "height": h,
            "label": format!("{h}p"),
            "badge": badge,
            "codec": comp_codec,
            "fps": comp_fps,
            "filesize": comp_fs,
            "filesize_formatted": format_bytes(comp_fs),
            "format_id": comp_fid,
            "container": "mp4",
            "codecs": {
                "compatible": {"codec": comp_codec, "format_id": comp_fid, "filesize": comp_fs, "filesize_formatted": format_bytes(comp_fs), "fps": comp_fps},
                "original": {"codec": orig_codec, "format_id": orig_fid, "filesize": orig_fs, "filesize_formatted": format_bytes(orig_fs), "fps": orig_fps},
                "prores": {"codec": "ProRes 422", "format_id": prores_src.0, "filesize": prores_src.2, "filesize_formatted": format_bytes(prores_src.2), "fps": prores_src.1, "is_transcode": true}
            }
        }));
    }

    if resolutions.is_empty() {
        resolutions.push(json!({
            "height": 720,
            "label": "Original Stream",
            "badge": "Web Stream",
            "codec": "H.264 / AAC",
            "fps": 30,
            "filesize": 0,
            "filesize_formatted": "Stream Direct",
            "format_id": "best",
            "container": "mp4"
        }));
    }

    let est_mp3_320 = if duration_sec > 0 {
        (320_000 / 8) * duration_sec
    } else {
        best_audio_size * 2
    };
    let est_mp3_192 = if duration_sec > 0 {
        (192_000 / 8) * duration_sec
    } else {
        best_audio_size
    };

    let raw_title = info.get("title").and_then(|v| v.as_str()).unwrap_or("");
    let display_title = if !raw_title.is_empty() {
        clean_filename(raw_title, 120)
    } else if let Some(st) = stream_title {
        clean_filename(st, 120)
    } else {
        "Video".to_string()
    };

    let vid_id = info.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let thumb = info
        .get("thumbnail")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if is_yt && !vid_id.is_empty() {
                format!("https://i.ytimg.com/vi/{vid_id}/maxresdefault.jpg")
            } else {
                String::new()
            }
        });

    let views = info
        .get("view_count")
        .and_then(|v| v.as_u64())
        .map(|n| n.to_string())
        .unwrap_or_else(|| "N/A".to_string());

    let uploader = info
        .get("uploader")
        .or_else(|| info.get("channel"))
        .and_then(|v| v.as_str())
        .unwrap_or(if is_yt { "YouTube" } else { "Web Media" });

    // Pick a fast progressive MP4 preview URL (vcodec + acodec) if present for Visual Video Trimmer
    let mut preview_url = String::new();
    let mut best_preview_score: i64 = -1;
    if let Some(formats) = info.get("formats").and_then(|v| v.as_array()) {
        for f in formats {
            let furl = f.get("url").and_then(|v| v.as_str()).unwrap_or("");
            if !furl.starts_with("http://") && !furl.starts_with("https://") {
                continue;
            }
            let vcodec = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("none");
            let acodec = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("none");
            let ext = f.get("ext").and_then(|v| v.as_str()).unwrap_or("");
            let proto = f.get("protocol").and_then(|v| v.as_str()).unwrap_or("");
            if vcodec == "none" || acodec == "none" || proto.contains("m3u8") || proto.contains("dash") {
                continue;
            }
            let h = f.get("height").and_then(|v| v.as_i64()).unwrap_or(0);
            let mut score: i64 = if ext == "mp4" { 1000 } else { 200 };
            if (360..=720).contains(&h) {
                score += 500 - (h - 480).abs();
            } else if h > 0 {
                score += 100;
            }
            if score > best_preview_score {
                best_preview_score = score;
                preview_url = furl.to_string();
            }
        }
    }
    if preview_url.is_empty() {
        if let Some(direct) = info.get("url").and_then(|v| v.as_str()) {
            if direct.starts_with("http://") || direct.starts_with("https://") {
                preview_url = direct.to_string();
            }
        }
    }

    json!({
        "type": "video",
        "id": vid_id,
        "title": display_title,
        "uploader": uploader,
        "duration": if duration_sec > 0 { format_duration(duration_sec) } else { "Live / Stream".to_string() },
        "duration_seconds": duration_sec,
        "views": views,
        "thumbnail": thumb,
        "preview_url": preview_url,
        "webpage_url": info.get("webpage_url").and_then(|v| v.as_str()).unwrap_or(url),
        "source_type": if is_yt { "youtube" } else if is_ig { "instagram" } else if is_stream { "hls" } else { "web" },
        "is_stream": !is_yt && !is_ig,
        "resolutions": resolutions,
        "audio_presets": [
            {"format": "mp3", "quality": "320", "label": "MP3 (320 kbps High Quality)", "badge": "Studio Audio", "filesize": est_mp3_320, "filesize_formatted": format_bytes(est_mp3_320)},
            {"format": "mp3", "quality": "192", "label": "MP3 (192 kbps Standard)", "badge": "Standard Audio", "filesize": est_mp3_192, "filesize_formatted": format_bytes(est_mp3_192)},
            {"format": "m4a", "quality": "original", "label": "M4A (Original AAC 44.1kHz)", "badge": "Lossless Container", "filesize": best_audio_size, "filesize_formatted": format_bytes(best_audio_size)}
        ]
    })
}

pub async fn update_ytdlp_sidecar(config: &ConfigStore) -> Result<String, String> {
    let bin = find_ytdlp_bin(&config.app_dir);
    let mut cmd = Command::new(&bin);
    cmd.arg("-U").stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = tokio::time::timeout(Duration::from_secs(60), cmd.output())
        .await
        .map_err(|_| "Timeout saat memperbarui yt-dlp.".to_string())?
        .map_err(|e| format!("Gagal menjalankan yt-dlp -U: {e}"))?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();
    if out.status.success() {
        Ok(combined)
    } else {
        Err(combined)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_youtube_and_instagram_urls() {
        assert_eq!(
            normalize_youtube_url("https://youtu.be/ezHy4WDS4Iw?si=abc"),
            "https://www.youtube.com/watch?v=ezHy4WDS4Iw"
        );
        assert_eq!(
            normalize_youtube_url("https://www.youtube.com/shorts/ezHy4WDS4Iw?feature=share"),
            "https://www.youtube.com/watch?v=ezHy4WDS4Iw"
        );
        assert_eq!(
            normalize_instagram_url("https://www.instagram.com/p/DOWP1pskz6Y/?img_index=2&igsh=xyz"),
            "https://www.instagram.com/p/DOWP1pskz6Y/?img_index=2"
        );
    }

    #[test]
    fn sanitizes_windows_filenames() {
        assert_eq!(clean_filename("CON.mp4", 120), "_CON.mp4");
        assert_eq!(clean_filename("Video: Part 1 / 2?*", 120), "Video - Part 1  2");
    }
}
