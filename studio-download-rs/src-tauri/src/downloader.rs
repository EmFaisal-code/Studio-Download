use crate::config::{find_ffmpeg_bin, find_ytdlp_bin, ConfigStore};
use crate::conversion_guard::{
    format_bytes_human, get_drive_name, get_path_disk_free, resume_process_tree,
    suspend_process_tree, ConversionGuard,
};
use crate::history::HistoryStore;
use crate::parser::{
    clean_filename, fetch_tiktok_tikwm, format_bytes, format_duration, format_time_label,
    get_prores_bitrate_mbps, is_tiktok_url, is_youtube_url, normalize_youtube_url,
};
use crate::security::validate_external_url;
use chrono::Local;
use futures_util::StreamExt;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::broadcast;
use uuid::Uuid;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static PROG_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\[download\]\s+([\d\.]+)%\s+of\s+~?\s*([^\s]+)(?:\s+at\s+([^\s]+))?(?:\s+ETA\s+([^\s]+))?").unwrap());
static FFMPEG_TIME_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"time=(\d+):(\d+):(\d+(?:\.\d+)?)").unwrap());
static FFMPEG_SIZE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"L?size=\s*([\d\.]+)\s*(KiB|kB|MiB|MB|GiB|GB|B)").unwrap());
static FFMPEG_SPEED_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"speed=\s*([\d\.]+)x").unwrap());
static FFMPEG_BITRATE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"bitrate=\s*([\d\.]+[kMG]?bits/s)").unwrap());

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadOptions {
    #[serde(default = "default_mode")]
    pub mode: String,
    pub height: Option<u64>,
    pub fps: Option<u64>,
    #[serde(default = "default_format")]
    pub format: String,
    #[serde(default = "default_codec_pref")]
    pub codec_preference: String,
    #[serde(default = "default_audio_quality")]
    pub audio_quality: String,
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub duration: Option<String>,
    pub duration_seconds: Option<u64>,
    pub full_duration_seconds: Option<u64>,
    pub filesize_approx: Option<String>,
    pub filesize_bytes: Option<u64>,
    pub bitrate: Option<String>,
    pub custom_dir: Option<String>,
    pub referer: Option<String>,
    pub format_id: Option<String>,
    pub cookie: Option<String>,
    pub user_agent: Option<String>,
    pub section_start: Option<f64>,
    pub section_end: Option<f64>,
    pub direct_url: Option<String>,
    pub is_photo: Option<bool>,
    pub playlist_items: Option<String>,
}

fn default_mode() -> String {
    "video".to_string()
}
fn default_format() -> String {
    "mp4".to_string()
}
fn default_codec_pref() -> String {
    "compatible".to_string()
}
fn default_audio_quality() -> String {
    "320".to_string()
}

#[derive(Clone)]
struct TaskControl {
    cancelled: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    pid: Arc<Mutex<Option<u32>>>,
}

#[derive(Clone)]
struct QueuedJob {
    task_id: String,
    url: String,
    options: DownloadOptions,
    out_dir: PathBuf,
}

#[derive(Clone)]
pub struct DownloadManager {
    pub config: ConfigStore,
    pub history: HistoryStore,
    pub guard: ConversionGuard,
    pub active_tasks: Arc<RwLock<HashMap<String, Value>>>,
    controls: Arc<Mutex<HashMap<String, TaskControl>>>,
    queue: Arc<Mutex<VecDeque<QueuedJob>>>,
    pub ws_tx: broadcast::Sender<String>,
}

impl DownloadManager {
    pub fn new(config: ConfigStore, history: HistoryStore, guard: ConversionGuard) -> Self {
        let (ws_tx, _) = broadcast::channel(256);
        Self {
            config,
            history,
            guard,
            active_tasks: Arc::new(RwLock::new(HashMap::new())),
            controls: Arc::new(Mutex::new(HashMap::new())),
            queue: Arc::new(Mutex::new(VecDeque::new())),
            ws_tx,
        }
    }

    pub fn spawn_guard_watcher(&self) {
        let mgr = self.clone();
        self.guard.spawn_watcher_with_callback(move |task_id, msg| {
            mgr.patch_task(&task_id, |obj| {
                let stage = obj.get("stage").and_then(|v| v.as_str()).unwrap_or("");
                let next_status = if stage == "transcode_prores" {
                    "muxing"
                } else {
                    "downloading"
                };
                obj.insert("disk_low".to_string(), json!(false));
                obj.remove("pause_reason");
                obj.insert("status".to_string(), json!(next_status));
                obj.insert("eta".to_string(), json!(msg));
            });
        });
    }

    pub fn broadcast_raw(&self, payload: Value) {
        let _ = self.ws_tx.send(payload.to_string());
    }

    fn broadcast_task(&self, task_id: &str) {
        let snapshot = {
            let map = self.active_tasks.read().unwrap_or_else(|e| e.into_inner());
            map.get(task_id).cloned()
        };
        if let Some(data) = snapshot {
            self.broadcast_raw(json!({
                "type": "progress",
                "task_id": task_id,
                "data": data
            }));
        }
    }

    fn patch_task(&self, task_id: &str, f: impl FnOnce(&mut Map<String, Value>)) {
        {
            let mut map = self.active_tasks.write().unwrap_or_else(|e| e.into_inner());
            if let Some(Value::Object(obj)) = map.get_mut(task_id) {
                f(obj);
            }
        }
        self.broadcast_task(task_id);
    }

    fn active_running_count(&self) -> usize {
        let map = self.active_tasks.read().unwrap_or_else(|e| e.into_inner());
        map.values()
            .filter(|v| {
                matches!(
                    v.get("status").and_then(|s| s.as_str()),
                    Some("starting" | "downloading" | "muxing")
                )
            })
            .count()
    }

    pub fn get_all_tasks(&self) -> HashMap<String, Value> {
        self.active_tasks
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn start_download(&self, raw_url: &str, mut options: DownloadOptions) -> String {
        let url = if is_youtube_url(raw_url) {
            normalize_youtube_url(raw_url)
        } else {
            raw_url.trim().to_string()
        };
        let task_id = Uuid::new_v4().simple().to_string()[..8].to_string();
        let settings = self.config.get_settings();
        let out_dir = PathBuf::from(
            options
                .custom_dir
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(settings.download_dir),
        );
        let _ = fs::create_dir_all(&out_dir);

        let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let mut dur_sec = options.duration_seconds.unwrap_or(0);
        let mut duration = options
            .duration
            .clone()
            .unwrap_or_else(|| "--".to_string());

        let mut total_label = options
            .filesize_approx
            .clone()
            .unwrap_or_else(|| "0 MB".to_string());

        if let (Some(s), Some(e)) = (options.section_start, options.section_end) {
            if e > s {
                dur_sec = (e - s) as u64;
                duration = format_duration(dur_sec);
                total_label = format!("Klip {duration}");
                let base_title = options.title.clone().unwrap_or_else(|| "Video".to_string());
                options.title = Some(append_trim_tag_if_missing(&base_title, s, e));
            }
        }

        let is_photo = options.is_photo.unwrap_or(false)
            || matches!(
                options.format.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp"
            )
            || options.format_id.as_deref() == Some("source_photo");

        let resolution = if is_photo {
            "Photo".to_string()
        } else if let Some(h) = options.height {
            format!("{h}p")
        } else {
            "Audio".to_string()
        };

        let max_concurrent = settings.max_concurrent_downloads;
        let is_queued = max_concurrent > 0 && self.active_running_count() >= max_concurrent;

        let task_val = json!({
            "id": task_id,
            "url": url,
            "title": options.title.clone().unwrap_or_else(|| "Mengambil informasi...".to_string()),
            "thumbnail": options.thumbnail.clone().unwrap_or_default(),
            "mode": options.mode,
            "format": options.format,
            "resolution": resolution,
            "status": if is_queued { "queued" } else { "starting" },
            "progress": 0.0,
            "speed": if is_queued { "Queued" } else { "0 KB/s" },
            "eta": if is_queued { "Menunggu antrean..." } else { "Menghubungkan ke server..." },
            "downloaded": "0 MB",
            "total": total_label,
            "filesize_bytes": options.filesize_bytes.unwrap_or(0),
            "duration": duration,
            "duration_seconds": dur_sec,
            "bitrate": options.bitrate.clone().unwrap_or_else(|| resolution.clone()),
            "filepath": "",
            "error": "",
            "created_at": now_str,
            "updated_at": now_str,
        });

        {
            let mut ctrls = self.controls.lock().unwrap_or_else(|e| e.into_inner());
            ctrls.insert(
                task_id.clone(),
                TaskControl {
                    cancelled: Arc::new(AtomicBool::new(false)),
                    paused: Arc::new(AtomicBool::new(false)),
                    pid: Arc::new(Mutex::new(None)),
                },
            );
        }

        {
            let mut map = self.active_tasks.write().unwrap_or_else(|e| e.into_inner());
            map.insert(task_id.clone(), task_val.clone());
        }
        self.history.add_entry(task_val);
        self.broadcast_task(&task_id);

        let job = QueuedJob {
            task_id: task_id.clone(),
            url,
            options,
            out_dir,
        };

        if is_queued {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.push_back(job);
        } else {
            self.spawn_worker(job);
        }

        task_id
    }

    fn spawn_worker(&self, job: QueuedJob) {
        let mgr = self.clone();
        tokio::spawn(async move {
            mgr.run_job(job).await;
            mgr.start_next_queued();
        });
    }

    fn start_next_queued(&self) {
        let max_concurrent = self.config.get_settings().max_concurrent_downloads;
        if max_concurrent > 0 && self.active_running_count() >= max_concurrent {
            return;
        }
        let next = {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.pop_front()
        };
        if let Some(job) = next {
            let cancelled = self
                .controls
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&job.task_id)
                .map(|c| c.cancelled.load(Ordering::Relaxed))
                .unwrap_or(true);
            if cancelled {
                self.start_next_queued();
                return;
            }
            self.patch_task(&job.task_id, |obj| {
                obj.insert("status".to_string(), json!("starting"));
                obj.insert("eta".to_string(), json!("Memulai unduhan..."));
                obj.insert("speed".to_string(), json!("0 KB/s"));
            });
            self.spawn_worker(job);
        }
    }

    pub fn cancel_download(&self, task_id: &str) {
        self.guard.unregister(task_id);
        let ctrl_opt = self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(task_id)
            .cloned();
        if let Some(ctrl) = ctrl_opt {
            ctrl.cancelled.store(true, Ordering::SeqCst);
            ctrl.paused.store(false, Ordering::SeqCst);
            if let Some(pid) = *ctrl.pid.lock().unwrap_or_else(|e| e.into_inner()) {
                let _ = resume_process_tree(pid);
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("taskkill")
                        .args(["/F", "/T", "/PID", &pid.to_string()])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn();
                }
            }
        }
        {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.retain(|j| j.task_id != task_id);
        }
        let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        self.patch_task(task_id, |obj| {
            obj.insert("status".to_string(), json!("cancelled"));
            obj.insert("eta".to_string(), json!("Dibatalkan"));
            obj.insert("speed".to_string(), json!("--"));
            obj.insert("updated_at".to_string(), json!(now_str));
        });
        let mut h = Map::new();
        h.insert("status".to_string(), json!("cancelled"));
        h.insert("updated_at".to_string(), json!(now_str));
        self.history.update_entry(task_id, h);
        self.start_next_queued();
    }

    pub fn pause_download(&self, task_id: &str) -> bool {
        let ctrl_opt = self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(task_id)
            .cloned();
        let Some(ctrl) = ctrl_opt else {
            return false;
        };
        ctrl.paused.store(true, Ordering::SeqCst);
        if let Some(pid) = *ctrl.pid.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = suspend_process_tree(pid);
        }
        let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        self.patch_task(task_id, |obj| {
            obj.insert("status".to_string(), json!("paused"));
            obj.insert("speed".to_string(), json!("0 KB/s"));
            obj.insert("eta".to_string(), json!("Dijeda (Paused)"));
            obj.insert("updated_at".to_string(), json!(now_str));
        });
        true
    }

    pub fn resume_download(&self, task_id: &str) -> bool {
        let is_disk_low = self
            .active_tasks
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(task_id)
            .and_then(|v| v.get("disk_low"))
            .and_then(|b| b.as_bool())
            .unwrap_or(false);
        if is_disk_low {
            let (ok, msg) = self.recheck_disk_and_resume(task_id);
            if !ok {
                self.patch_task(task_id, |obj| {
                    obj.insert("eta".to_string(), json!(msg));
                });
            }
            return ok;
        }
        let ctrl_opt = self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(task_id)
            .cloned();
        let Some(ctrl) = ctrl_opt else {
            return false;
        };
        ctrl.paused.store(false, Ordering::SeqCst);
        if let Some(pid) = *ctrl.pid.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = resume_process_tree(pid);
        }
        let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        self.patch_task(task_id, |obj| {
            obj.insert("status".to_string(), json!("downloading"));
            obj.insert("eta".to_string(), json!("Melanjutkan unduhan..."));
            obj.insert("updated_at".to_string(), json!(now_str));
        });
        true
    }

    pub fn recheck_disk_and_resume(&self, task_id: &str) -> (bool, String) {
        let (ok, msg) = self.guard.trigger_resume_for_task(task_id, true);
        if ok {
            self.patch_task(task_id, |obj| {
                let stage = obj.get("stage").and_then(|v| v.as_str()).unwrap_or("");
                let next_status = if stage == "transcode_prores" {
                    "muxing"
                } else {
                    "downloading"
                };
                obj.insert("disk_low".to_string(), json!(false));
                obj.remove("pause_reason");
                obj.insert("status".to_string(), json!(next_status));
                obj.insert("eta".to_string(), json!("Ruang disk mencukupi. Melanjutkan proses..."));
            });
        } else {
            self.patch_task(task_id, |obj| {
                obj.insert("eta".to_string(), json!(format!("Peringatan: {msg}")));
            });
        }
        (ok, msg)
    }

    pub fn dismiss_task(&self, task_id: &str) {
        self.active_tasks
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(task_id);
        self.controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(task_id);
    }

    pub fn clear_inactive_tasks(&self) -> usize {
        let to_del: Vec<String> = {
            let map = self.active_tasks.read().unwrap_or_else(|e| e.into_inner());
            map.iter()
                .filter(|(_, v)| {
                    matches!(
                        v.get("status").and_then(|s| s.as_str()),
                        Some("completed" | "error" | "cancelled")
                    )
                })
                .map(|(k, _)| k.clone())
                .collect()
        };
        let count = to_del.len();
        for tid in to_del {
            self.dismiss_task(&tid);
        }
        count
    }

    async fn run_job(&self, job: QueuedJob) {
        let task_id = &job.task_id;
        let ctrl = self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(task_id)
            .cloned()
            .unwrap_or(TaskControl {
                cancelled: Arc::new(AtomicBool::new(false)),
                paused: Arc::new(AtomicBool::new(false)),
                pid: Arc::new(Mutex::new(None)),
            });

        let temp_dir = job.out_dir.join(format!(".studio_temp_{task_id}"));
        let _ = fs::create_dir_all(&temp_dir);

        // Pre-download check against user-configurable minimum free disk capacity
        let min_free = self.config.min_free_disk_bytes();
        if min_free > 0 {
            let free_space = get_path_disk_free(&job.out_dir);
            if free_space > 0 && free_space < min_free {
                let drive_name = get_drive_name(&job.out_dir);
                let warn_msg = format!(
                    "Ruang disk ({drive_name}) di bawah batas minimum. Tersisa {}, batas minimum {}. Kosongkan ruang atau ubah batas minimum di Pengaturan.",
                    format_bytes_human(free_space),
                    format_bytes_human(min_free)
                );
                self.guard
                    .log_audit(task_id, "PRE_DOWNLOAD_LOW_DISK_PAUSED", &warn_msg, &[]);
                self.patch_task(task_id, |obj| {
                    obj.insert("status".to_string(), json!("paused"));
                    obj.insert("stage".to_string(), json!("pre_download"));
                    obj.insert("disk_low".to_string(), json!(true));
                    obj.insert("pause_reason".to_string(), json!("low_disk"));
                    obj.insert("eta".to_string(), json!(warn_msg));
                });
                let notify =
                    self.guard
                        .register_low_disk(task_id, job.out_dir.clone(), 0, None);
                notify.notified().await;
                if ctrl.cancelled.load(Ordering::Relaxed) {
                    let _ = fs::remove_dir_all(&temp_dir);
                    self.guard.unregister(task_id);
                    return;
                }
                self.patch_task(task_id, |obj| {
                    obj.insert("status".to_string(), json!("downloading"));
                    obj.insert("disk_low".to_string(), json!(false));
                    obj.remove("pause_reason");
                    obj.insert("eta".to_string(), json!("Memulai unduhan..."));
                });
            }
        }

        let is_photo = job.options.is_photo.unwrap_or(false)
            || matches!(
                job.options.format.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp"
            )
            || job.options.format_id.as_deref() == Some("source_photo");

        let has_trim = matches!(
            (job.options.section_start, job.options.section_end),
            (Some(s), Some(e)) if e > s
        );

        let res = if is_photo {
            self.download_direct_photo(&job, &temp_dir, &ctrl).await
        } else if is_tiktok_url(&job.url) && !has_trim {
            match self.download_tiktok_direct(&job, &temp_dir, &ctrl).await {
                Ok(r) => Ok(r),
                Err(_) => self.download_via_ytdlp(&job, &temp_dir, &ctrl).await,
            }
        } else {
            self.download_via_ytdlp(&job, &temp_dir, &ctrl).await
        };

        // Clean up temp directory
        let _ = fs::remove_dir_all(&temp_dir);
        *ctrl.pid.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.guard.unregister(task_id);

        let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        match res {
            Ok((final_path, title)) => {
                let actual_size = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);
                let size_str = format_bytes(actual_size);
                let fp_str = final_path.to_string_lossy().to_string();
                self.patch_task(task_id, |obj| {
                    obj.insert("status".to_string(), json!("completed"));
                    obj.insert("progress".to_string(), json!(100.0));
                    obj.insert("speed".to_string(), json!("Selesai"));
                    obj.insert("eta".to_string(), json!("Siap Ditonton / Diedit"));
                    obj.insert("filepath".to_string(), json!(fp_str));
                    obj.insert("title".to_string(), json!(title));
                    obj.insert("total".to_string(), json!(size_str));
                    obj.insert("downloaded".to_string(), json!(size_str));
                    obj.insert("filesize_bytes".to_string(), json!(actual_size));
                    obj.insert("updated_at".to_string(), json!(now_str));
                });
                let mut h = Map::new();
                h.insert("status".to_string(), json!("completed"));
                h.insert("filepath".to_string(), json!(fp_str));
                h.insert("title".to_string(), json!(title));
                h.insert("total".to_string(), json!(size_str));
                h.insert("filesize_bytes".to_string(), json!(actual_size));
                h.insert("updated_at".to_string(), json!(now_str));
                self.history.update_entry(task_id, h);
            }
            Err(err_msg) => {
                if ctrl.cancelled.load(Ordering::Relaxed) {
                    return;
                }
                self.patch_task(task_id, |obj| {
                    obj.insert("status".to_string(), json!("error"));
                    obj.insert("error".to_string(), json!(err_msg));
                    obj.insert("eta".to_string(), json!("Gagal"));
                    obj.insert("speed".to_string(), json!("--"));
                    obj.insert("updated_at".to_string(), json!(now_str));
                });
                let mut h = Map::new();
                h.insert("status".to_string(), json!("error"));
                h.insert("error".to_string(), json!(err_msg));
                h.insert("updated_at".to_string(), json!(now_str));
                self.history.update_entry(task_id, h);
            }
        }
    }

    async fn download_direct_photo(
        &self,
        job: &QueuedJob,
        temp_dir: &Path,
        ctrl: &TaskControl,
    ) -> Result<(PathBuf, String), String> {
        let img_url = job
            .options
            .direct_url
            .clone()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "URL gambar resolusi asli tidak ditemukan.".to_string())?;
        let title = clean_filename(
            job.options.title.as_deref().unwrap_or("Instagram_Photo"),
            120,
        );
        let ext = match job.options.format.to_ascii_lowercase().as_str() {
            "png" => "png",
            "webp" => "webp",
            _ => "jpg",
        };
        let temp_file = temp_dir.join(format!("photo.{ext}"));
        self.stream_http_to_file(&job.task_id, &img_url, &temp_file, ctrl, Some("https://www.instagram.com/"))
            .await?;
        let final_dest = unique_filepath(&job.out_dir, &title, ext);
        move_file(&temp_file, &final_dest)?;
        Ok((final_dest, title))
    }

    async fn download_tiktok_direct(
        &self,
        job: &QueuedJob,
        temp_dir: &Path,
        ctrl: &TaskControl,
    ) -> Result<(PathBuf, String), String> {
        self.patch_task(&job.task_id, |obj| {
            obj.insert("eta".to_string(), json!("Menghubungkan ke TikTok CDN (TikWM)..."));
        });
        let tt = fetch_tiktok_tikwm(&job.url)
            .await
            .ok_or_else(|| "TikWM API tidak merespons".to_string())?;

        let is_audio = job.options.mode == "audio";
        let dl_url = if is_audio {
            job.options
                .direct_url
                .as_deref()
                .or_else(|| tt.get("music").and_then(|v| v.as_str()))
                .or_else(|| tt.get("play").and_then(|v| v.as_str()))
        } else if job.options.format_id.as_deref() == Some("tiktok_standard") {
            tt.get("play").and_then(|v| v.as_str())
        } else {
            job.options
                .direct_url
                .as_deref()
                .or_else(|| tt.get("hdplay").and_then(|v| v.as_str()))
                .or_else(|| tt.get("play").and_then(|v| v.as_str()))
        }
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Stream TikTok tidak ditemukan".to_string())?;

        let raw_title = job
            .options
            .title
            .as_deref()
            .or_else(|| tt.get("title").and_then(|v| v.as_str()))
            .unwrap_or("TikTok_Video");
        let title = clean_filename(raw_title, 120);
        let raw_ext = if is_audio { "mp3" } else { "mp4" };
        let temp_file = temp_dir.join(format!("tiktok_raw.{raw_ext}"));
        self.stream_http_to_file(&job.task_id, dl_url, &temp_file, ctrl, Some("https://www.tikwm.com/"))
            .await?;

        let target_ext = if is_audio {
            if job.options.format == "m4a" { "m4a" } else { "mp3" }
        } else if job.options.format == "mkv" {
            "mkv"
        } else {
            "mp4"
        };

        let mut source_file = temp_file;
        let ffmpeg_bin = find_ffmpeg_bin(&self.config.app_dir);
        if is_audio && target_ext == "m4a" {
            let out_conv = temp_dir.join("audio.m4a");
            let status = run_ffmpeg_simple(&ffmpeg_bin, &["-y", "-i", &source_file.to_string_lossy(), "-vn", "-c:a", "aac", "-b:a", "192k", &out_conv.to_string_lossy()]).await;
            if status {
                source_file = out_conv;
            }
        } else if !is_audio && target_ext == "mkv" {
            let out_mkv = temp_dir.join("video.mkv");
            let status = run_ffmpeg_simple(&ffmpeg_bin, &["-y", "-i", &source_file.to_string_lossy(), "-c", "copy", &out_mkv.to_string_lossy()]).await;
            if status {
                source_file = out_mkv;
            }
        }

        let final_dest = unique_filepath(&job.out_dir, &title, target_ext);
        move_file(&source_file, &final_dest)?;
        Ok((final_dest, title))
    }

    async fn stream_http_to_file(
        &self,
        task_id: &str,
        url: &str,
        dest: &Path,
        ctrl: &TaskControl,
        referer: Option<&str>,
    ) -> Result<(), String> {
        let safe_url = validate_external_url(url)?;
        let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 10 {
                return attempt.error("Terlalu banyak pengalihan (redirect).");
            }
            match validate_external_url(attempt.url().as_str()) {
                Ok(_) => attempt.follow(),
                Err(msg) => attempt.error(msg),
            }
        });
        let http = reqwest::Client::builder()
            .redirect(redirect_policy)
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/128.0.0.0 Safari/537.36")
            .build()
            .map_err(|e| e.to_string())?;

        let mut req = http.get(&safe_url);
        if let Some(r) = referer {
            req = req.header("Referer", r);
        }
        let resp = req.send().await.map_err(|e| format!("Gagal mengunduh stream: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Server mengembalikan HTTP {}", resp.status()));
        }
        let total = resp.content_length().unwrap_or(0);
        let mut file = tokio::fs::File::create(dest)
            .await
            .map_err(|e| e.to_string())?;
        let mut stream = resp.bytes_stream();
        let mut downloaded = 0u64;
        let started = std::time::Instant::now();
        let mut last_emit = std::time::Instant::now();

        while let Some(chunk_res) = stream.next().await {
            if ctrl.cancelled.load(Ordering::Relaxed) {
                return Err("Unduhan dibatalkan oleh pengguna.".to_string());
            }
            while ctrl.paused.load(Ordering::Relaxed) {
                if ctrl.cancelled.load(Ordering::Relaxed) {
                    return Err("Unduhan dibatalkan oleh pengguna.".to_string());
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            let chunk = chunk_res.map_err(|e| e.to_string())?;
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
            downloaded += chunk.len() as u64;

            if last_emit.elapsed().as_millis() >= 120 {
                last_emit = std::time::Instant::now();
                let pct = if total > 0 {
                    ((downloaded as f64 / total as f64) * 98.0).min(98.0)
                } else {
                    50.0
                };
                let secs = started.elapsed().as_secs_f64().max(0.1);
                let spd = (downloaded as f64 / secs) as u64;
                self.patch_task(task_id, |obj| {
                    obj.insert("status".to_string(), json!("downloading"));
                    obj.insert("progress".to_string(), json!((pct * 10.0).round() / 10.0));
                    obj.insert("speed".to_string(), json!(format!("{}/s", format_bytes(spd))));
                    obj.insert("downloaded".to_string(), json!(format_bytes(downloaded)));
                    if total > 0 {
                        obj.insert("total".to_string(), json!(format_bytes(total)));
                    }
                    obj.insert("eta".to_string(), json!("Mengunduh..."));
                });
            }
        }
        file.flush().await.map_err(|e| e.to_string())?;
        Ok(())
    }

    async fn download_via_ytdlp(
        &self,
        job: &QueuedJob,
        temp_dir: &Path,
        ctrl: &TaskControl,
    ) -> Result<(PathBuf, String), String> {
        let ytdlp_bin = find_ytdlp_bin(&self.config.app_dir);
        let ffmpeg_bin = find_ffmpeg_bin(&self.config.app_dir);
        let out_tmpl = temp_dir.join("media.%(ext)s").to_string_lossy().to_string();

        let mut args = vec![
            "--newline".to_string(),
            "--no-warnings".to_string(),
            "--windows-filenames".to_string(),
            "--concurrent-fragments".to_string(),
            "8".to_string(),
            "--http-chunk-size".to_string(),
            "10M".to_string(),
            "--socket-timeout".to_string(),
            "30".to_string(),
            "--retries".to_string(),
            "10".to_string(),
            "--fragment-retries".to_string(),
            "10".to_string(),
            "--file-access-retries".to_string(),
            "5".to_string(),
            "--progress-template".to_string(),
            "download:STUDIO_PROG|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress._percent_str)s".to_string(),
            "-o".to_string(),
            out_tmpl,
        ];

        if let Some(ref pi) = job.options.playlist_items {
            args.push("--yes-playlist".to_string());
            args.push("--playlist-items".to_string());
            args.push(pi.clone());
        } else {
            args.push("--no-playlist".to_string());
        }

        if Path::new(&ffmpeg_bin).exists() {
            if let Some(parent) = Path::new(&ffmpeg_bin).parent() {
                args.push("--ffmpeg-location".to_string());
                args.push(parent.to_string_lossy().to_string());
            }
        }

        args.extend(self.config.ydl_cookie_args());

        if let Some(ref r) = job.options.referer {
            if !r.trim().is_empty() {
                args.push("--add-header".to_string());
                args.push(format!("Referer:{}", r.trim()));
            }
        }
        if let Some(ref c) = job.options.cookie {
            if !c.trim().is_empty() {
                args.push("--add-header".to_string());
                args.push(format!("Cookie:{}", c.trim()));
            }
        }
        if let Some(ref ua) = job.options.user_agent {
            if !ua.trim().is_empty() {
                args.push("--add-header".to_string());
                args.push(format!("User-Agent:{}", ua.trim()));
            }
        }

        let speed_limit = self.config.get_settings().download_speed_limit;
        if speed_limit > 0 {
            args.push("--limit-rate".to_string());
            args.push(format!("{speed_limit}K"));
        }

        let mut clip_target_dur: Option<f64> = None;
        if let (Some(s), Some(e)) = (job.options.section_start, job.options.section_end) {
            if e > s {
                clip_target_dur = Some((e - s).max(1.0));
                args.push("--download-sections".to_string());
                args.push(format_download_section(s, e));
                args.push("--downloader-args".to_string());
                args.push("ffmpeg_i:-reconnect 1 -reconnect_streamed 1 -reconnect_delay_max 5".to_string());
                args.push("--downloader-args".to_string());
                args.push("ffmpeg:-stats_period 0.5".to_string());
            }
        }

        let is_audio = job.options.mode == "audio";
        let is_yt_trim = clip_target_dur.is_some() && is_youtube_url(&job.url);
        if is_audio {
            args.push("-f".to_string());
            if is_yt_trim {
                args.push(build_trim_format_selector(&job.options, true));
            } else {
                args.push("bestaudio/best".to_string());
            }
            args.push("-x".to_string());
            args.push("--audio-format".to_string());
            args.push(if job.options.format == "m4a" {
                "m4a".to_string()
            } else {
                "mp3".to_string()
            });
            args.push("--audio-quality".to_string());
            args.push(format!("{}K", job.options.audio_quality));
        } else {
            let fmt_sel = if is_yt_trim {
                build_trim_format_selector(&job.options, false)
            } else {
                build_format_selector(&job.options)
            };
            args.push("-f".to_string());
            args.push(fmt_sel);
            let merge_fmt = if job.options.format == "mkv" { "mkv" } else { "mp4" };
            args.push("--merge-output-format".to_string());
            args.push(merge_fmt.to_string());
        }

        let run_res = self
            .exec_ytdlp_download(&job.task_id, &ytdlp_bin, &args, &job.url, ctrl, clip_target_dur)
            .await;
        if let Err(ref first_err) = run_res {
            let low = first_err.to_ascii_lowercase();
            if !ctrl.cancelled.load(Ordering::Relaxed)
                && is_youtube_url(&job.url)
                && (low.contains("page needs to be reloaded")
                    || low.contains("sign in to confirm")
                    || low.contains("requested format is not available"))
            {
                let mut alt_args = args.clone();
                alt_args.push("--extractor-args".to_string());
                alt_args.push("youtube:player_client=android_vr,tv_simply,web_safari,ios".to_string());
                if self
                    .exec_ytdlp_download(&job.task_id, &ytdlp_bin, &alt_args, &job.url, ctrl, clip_target_dur)
                    .await
                    .is_err()
                    && !ctrl.cancelled.load(Ordering::Relaxed)
                {
                    // Cookieless retry
                    let mut nc_args = Vec::new();
                    let mut skip = false;
                    for a in &alt_args {
                        if skip {
                            skip = false;
                            continue;
                        }
                        if a == "--cookies" || a == "--cookies-from-browser" {
                            skip = true;
                            continue;
                        }
                        nc_args.push(a.clone());
                    }
                    self.exec_ytdlp_download(&job.task_id, &ytdlp_bin, &nc_args, &job.url, ctrl, clip_target_dur)
                        .await?;
                }
            } else {
                return Err(first_err.clone());
            }
        }

        // Locate produced output file in temp_dir
        let mut produced: Vec<PathBuf> = fs::read_dir(temp_dir)
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok().map(|de| de.path()))
            .filter(|p| {
                p.is_file()
                    && !p.extension().and_then(|s| s.to_str()).map(|e| matches!(e, "part" | "ytdl")).unwrap_or(false)
            })
            .collect();
        produced.sort_by_key(|p| fs::metadata(p).map(|m| m.len()).unwrap_or(0));
        let mut source_file = produced
            .pop()
            .ok_or_else(|| "File hasil unduhan tidak ditemukan di direktori sementara.".to_string())?;
        let mut target_ext = source_file
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or(&job.options.format)
            .to_string();

        // ProRes 422 transcode with real-time Conversion Disk Guard
        if !is_audio && job.options.codec_preference == "prores" {
            let prores_out = self
                .transcode_prores_with_guard(&job, &source_file, temp_dir, &ffmpeg_bin, ctrl)
                .await?;
            let _ = fs::remove_file(&source_file);
            source_file = prores_out;
            target_ext = "mov".to_string();
        }

        let title = clean_filename(
            job.options.title.as_deref().unwrap_or("video"),
            120,
        );
        let final_dest = unique_filepath(&job.out_dir, &title, &target_ext);
        move_file(&source_file, &final_dest)?;
        Ok((final_dest, title))
    }

    async fn exec_ytdlp_download(
        &self,
        task_id: &str,
        ytdlp_bin: &str,
        args: &[String],
        url: &str,
        ctrl: &TaskControl,
        clip_target_dur: Option<f64>,
    ) -> Result<(), String> {
        let mut cmd = Command::new(ytdlp_bin);
        cmd.args(args)
            .arg(url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Gagal menjalankan yt-dlp: {e}"))?;
        let pid = child.id();
        *ctrl.pid.lock().unwrap_or_else(|e| e.into_inner()) = pid;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let err_buf = Arc::new(Mutex::new(String::new()));
        let err_buf_clone = err_buf.clone();
        let dm_stderr = self.clone();
        let tid_stderr = task_id.to_string();

        // Read stderr as raw bytes splitting on b'\r' | b'\n' so multi-byte UTF-8
        // characters spanning 4KB chunk boundaries are never corrupted and FFmpeg
        // live progress during --download-sections (trim) updates in real time.
        let stderr_handle = tokio::spawn(async move {
            if let Some(mut se) = stderr {
                let mut raw = [0u8; 4096];
                let mut pending: Vec<u8> = Vec::new();
                let mut last_emit = std::time::Instant::now()
                    .checked_sub(std::time::Duration::from_secs(1))
                    .unwrap_or_else(std::time::Instant::now);

                let process_line = |raw_line: &[u8],
                                    last_emit: &mut std::time::Instant| {
                    let line = String::from_utf8_lossy(raw_line).trim().to_string();
                    if line.is_empty() {
                        return;
                    }
                    if let Some(target_dur) = clip_target_dur {
                        if let Some(fp) = parse_ffmpeg_trim_progress(&line, target_dur) {
                            if last_emit.elapsed().as_millis() >= 200 || fp.progress >= 98.0 {
                                *last_emit = std::time::Instant::now();
                                dm_stderr.patch_task(&tid_stderr, |obj| {
                                    obj.insert("status".to_string(), json!("downloading"));
                                    obj.insert("progress".to_string(), json!(fp.progress));
                                    if let Some(ref dl) = fp.downloaded {
                                        obj.insert("downloaded".to_string(), json!(dl));
                                    }
                                    obj.insert("speed".to_string(), json!(fp.speed));
                                    obj.insert("eta".to_string(), json!(fp.eta));
                                });
                            }
                            return;
                        }
                    }
                    // Keep non-progress error/diagnostic lines (UTF-8-safe tail cap)
                    let mut b = err_buf_clone.lock().unwrap_or_else(|e| e.into_inner());
                    if !b.is_empty() {
                        b.push('\n');
                    }
                    b.push_str(&line);
                    truncate_utf8_tail(&mut b, 8192, 4096);
                };

                while let Ok(n) = se.read(&mut raw).await {
                    if n == 0 {
                        if !pending.is_empty() {
                            process_line(&pending, &mut last_emit);
                            pending.clear();
                        }
                        break;
                    }
                    pending.extend_from_slice(&raw[..n]);
                    while let Some(pos) = pending.iter().position(|&ch| ch == b'\r' || ch == b'\n') {
                        let line_bytes: Vec<u8> = pending.drain(..=pos).collect();
                        let trimmed = &line_bytes[..line_bytes.len().saturating_sub(1)];
                        process_line(trimmed, &mut last_emit);
                    }
                }
            }
        });

        let mut last_stdout_emit = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .unwrap_or_else(std::time::Instant::now);

        if let Some(so) = stdout {
            let mut reader = BufReader::new(so).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if ctrl.cancelled.load(Ordering::Relaxed) {
                    let _ = child.kill().await;
                    return Err("Unduhan dibatalkan oleh pengguna.".to_string());
                }
                if let Some(sp) = parse_studio_prog_line(&line) {
                    if last_stdout_emit.elapsed().as_millis() >= 120 || sp.progress >= 98.0 {
                        last_stdout_emit = std::time::Instant::now();
                        self.patch_task(task_id, |obj| {
                            obj.insert("status".to_string(), json!("downloading"));
                            obj.insert("progress".to_string(), json!(sp.progress));
                            obj.insert("downloaded".to_string(), json!(sp.downloaded));
                            if let Some(ref tot) = sp.total {
                                obj.insert("total".to_string(), json!(tot));
                            }
                            obj.insert("speed".to_string(), json!(sp.speed));
                            obj.insert("eta".to_string(), json!(sp.eta));
                        });
                    }
                } else if let Some(caps) = PROG_RE.captures(&line) {
                    let pct: f64 = caps
                        .get(1)
                        .and_then(|m| m.as_str().parse::<f64>().ok())
                        .unwrap_or(0.0)
                        .min(98.5);
                    let total_s = caps.get(2).map(|m| m.as_str()).unwrap_or("--");
                    let speed_s = caps.get(3).map(|m| m.as_str()).unwrap_or("--");
                    let eta_s = caps.get(4).map(|m| m.as_str()).unwrap_or("--");
                    self.patch_task(task_id, |obj| {
                        obj.insert("status".to_string(), json!("downloading"));
                        obj.insert("progress".to_string(), json!((pct * 10.0).round() / 10.0));
                        obj.insert("total".to_string(), json!(total_s));
                        obj.insert("speed".to_string(), json!(speed_s));
                        obj.insert("eta".to_string(), json!(eta_s));
                    });
                } else if line.contains("[download] Destination:") && clip_target_dur.is_some() {
                    self.patch_task(task_id, |obj| {
                        obj.insert("status".to_string(), json!("downloading"));
                        obj.insert("eta".to_string(), json!("Memotong & mengunduh klip (FFmpeg)..."));
                    });
                } else if line.contains("[Merger]") || line.contains("[ExtractAudio]") {
                    self.patch_task(task_id, |obj| {
                        obj.insert("status".to_string(), json!("muxing"));
                        obj.insert("progress".to_string(), json!(99.0));
                        obj.insert("eta".to_string(), json!("Menggabungkan video & audio (FFmpeg)..."));
                    });
                }
            }
        }

        let status = child.wait().await.map_err(|e| e.to_string())?;
        let _ = stderr_handle.await;
        if status.success() {
            Ok(())
        } else {
            let err_text = err_buf.lock().unwrap_or_else(|e| e.into_inner()).clone();
            Err(if err_text.trim().is_empty() {
                format!("yt-dlp gagal dengan kode {:?}", status.code())
            } else {
                err_text.trim().to_string()
            })
        }
    }

    async fn transcode_prores_with_guard(
        &self,
        job: &QueuedJob,
        source_file: &Path,
        temp_dir: &Path,
        ffmpeg_bin: &str,
        ctrl: &TaskControl,
    ) -> Result<PathBuf, String> {
        let task_id = &job.task_id;
        let dur_sec = job.options.duration_seconds.unwrap_or(60) as f64;
        let height = job.options.height.unwrap_or(1080);
        let fps = job.options.fps.unwrap_or(30).max(1);
        let mbps = get_prores_bitrate_mbps(height, fps);
        let est_bytes = (dur_sec * (mbps as f64 * 125_000.0) * 1.1) as u64;
        let headroom = self.config.min_free_disk_bytes();
        let needed_free = est_bytes.saturating_add(headroom);
        let drive_name = get_drive_name(temp_dir);

        // Pre-conversion disk check
        let free_space = get_path_disk_free(temp_dir);
        if free_space > 0 && free_space < needed_free {
            let warn_msg = format!(
                "Ruang disk ({drive_name}) tidak cukup untuk ProRes 422. Tersisa {}, dibutuhkan ~{} (termasuk batas minimum {}). Konversi dijeda otomatis.",
                format_bytes_human(free_space),
                format_bytes_human(needed_free),
                format_bytes_human(headroom)
            );
            self.guard.log_audit(task_id, "PRE_CONVERSION_LOW_DISK_PAUSED", &warn_msg, &[]);
            self.patch_task(task_id, |obj| {
                obj.insert("status".to_string(), json!("paused"));
                obj.insert("stage".to_string(), json!("transcode_prores"));
                obj.insert("disk_low".to_string(), json!(true));
                obj.insert("pause_reason".to_string(), json!("low_disk"));
                obj.insert("eta".to_string(), json!(warn_msg));
            });
            let notify = self
                .guard
                .register_low_disk(task_id, temp_dir.to_path_buf(), est_bytes, None);
            notify.notified().await;
            if ctrl.cancelled.load(Ordering::Relaxed) {
                return Err("Dibatalkan saat menunggu ruang disk.".to_string());
            }
        }

        let prores_file = temp_dir.join("prores_master.mov");
        let mut cmd = Command::new(ffmpeg_bin);
        cmd.args([
            "-y",
            "-nostats",
            "-progress",
            "pipe:1",
            "-i",
            &source_file.to_string_lossy(),
            "-c:v",
            "prores_ks",
            "-profile:v",
            "2",
            "-vendor",
            "apl0",
            "-c:a",
            "pcm_s16le",
            &prores_file.to_string_lossy(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Gagal menjalankan FFmpeg ProRes: {e}"))?;
        let pid = child.id();
        *ctrl.pid.lock().unwrap_or_else(|e| e.into_inner()) = pid;

        let stdout = child.stdout.take();
        let mut cur_sec = 0.0f64;
        let mut last_disk_check = std::time::Instant::now();

        if let Some(so) = stdout {
            let mut lines = BufReader::new(so).lines();
            loop {
                if ctrl.cancelled.load(Ordering::Relaxed) {
                    let _ = child.kill().await;
                    return Err("Dibatalkan saat transcoding ProRes.".to_string());
                }
                if ctrl.paused.load(Ordering::Relaxed) {
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    continue;
                }
                if last_disk_check.elapsed().as_millis() >= 800 {
                    last_disk_check = std::time::Instant::now();
                    let cur_free = get_path_disk_free(temp_dir);
                    let ratio = if dur_sec > 0.0 { (cur_sec / dur_sec).min(0.95) } else { 0.5 };
                    let rem_est = ((est_bytes as f64) * (1.0 - ratio).max(0.05)) as u64;
                    let cur_headroom = self.config.min_free_disk_bytes();
                    let rem_needed = rem_est.saturating_add(cur_headroom);
                    if cur_free > 0 && cur_free < rem_needed {
                        if let Some(p) = pid {
                            let _ = suspend_process_tree(p);
                        }
                        let msg = format!(
                            "Ruang disk ({drive_name}) menipis saat transcode ProRes! Tersisa {}, dibutuhkan ~{}. Proses dijeda otomatis.",
                            format_bytes_human(cur_free),
                            format_bytes_human(rem_needed)
                        );
                        self.guard.log_audit(task_id, "PROCESS_SUSPENDED_LOW_DISK", &msg, &[]);
                        self.patch_task(task_id, |obj| {
                            obj.insert("status".to_string(), json!("paused"));
                            obj.insert("stage".to_string(), json!("transcode_prores"));
                            obj.insert("disk_low".to_string(), json!(true));
                            obj.insert("pause_reason".to_string(), json!("low_disk"));
                            obj.insert("eta".to_string(), json!(msg));
                        });
                        let notify = self
                            .guard
                            .register_low_disk(task_id, temp_dir.to_path_buf(), rem_est, pid);
                        notify.notified().await;
                        if ctrl.cancelled.load(Ordering::Relaxed) {
                            let _ = child.kill().await;
                            return Err("Dibatalkan saat jeda ruang disk.".to_string());
                        }
                    }
                }

                match tokio::time::timeout(std::time::Duration::from_millis(250), lines.next_line()).await {
                    Ok(Ok(Some(line))) => {
                        if let Some((k, v)) = line.split_once('=') {
                            if k.trim() == "out_time_ms" {
                                if let Ok(us) = v.trim().parse::<f64>() {
                                    cur_sec = us / 1_000_000.0;
                                    let pct = if dur_sec > 0.0 {
                                        ((cur_sec / dur_sec) * 100.0).clamp(0.5, 99.0)
                                    } else {
                                        50.0
                                    };
                                    self.patch_task(task_id, |obj| {
                                        obj.insert("status".to_string(), json!("muxing"));
                                        obj.insert("stage".to_string(), json!("transcode_prores"));
                                        obj.insert("progress".to_string(), json!((pct * 10.0).round() / 10.0));
                                        obj.insert("eta".to_string(), json!(format!("Transcode ProRes 422: {pct:.1}%")));
                                    });
                                }
                            } else if k.trim() == "progress" && v.trim() == "end" {
                                break;
                            }
                        }
                    }
                    Ok(Ok(None)) => break,
                    Ok(Err(_)) => break,
                    Err(_) => continue,
                }
            }
        }

        let status = child.wait().await.map_err(|e| e.to_string())?;
        if status.success() && prores_file.exists() && fs::metadata(&prores_file).map(|m| m.len()).unwrap_or(0) > 0 {
            self.guard
                .log_audit(task_id, "CONVERSION_COMPLETED", "ProRes 422 completed", &[]);
            Ok(prores_file)
        } else {
            Err(format!("Transcode ProRes 422 gagal (FFmpeg exit code {:?}).", status.code()))
        }
    }
}

/// For YouTube `--download-sections` trimming, prefer segmented HLS (`m3u8`)
/// streams so FFmpeg jumps directly to the exact target timestamp segment
/// (`ratebypass=yes`) instead of stalling while seeking monolithic 10GB+ WebM/MP4 files.
fn build_trim_format_selector(opts: &DownloadOptions, is_audio: bool) -> String {
    if is_audio {
        return "bestaudio[protocol^=m3u8]/bestaudio/best".to_string();
    }
    if let Some(h) = opts.height {
        return format!(
            "bestvideo[height<={h}][protocol^=m3u8]+bestaudio[protocol^=m3u8]/best[height<={h}][protocol^=m3u8]/bestvideo[height<={h}]+bestaudio/best"
        );
    }
    "bestvideo[protocol^=m3u8]+bestaudio[protocol^=m3u8]/best[protocol^=m3u8]/bestvideo+bestaudio/best".to_string()
}

fn build_format_selector(opts: &DownloadOptions) -> String {
    let pref = opts.codec_preference.to_ascii_lowercase();
    if pref == "av1" {
        if let Some(h) = opts.height {
            return format!(
                "bestvideo[height<={h}][vcodec^=av01]+bestaudio/bestvideo[height<={h}]+bestaudio/best"
            );
        }
        return "bestvideo[vcodec^=av01]+bestaudio/bestvideo+bestaudio/best".to_string();
    }
    if let Some(ref fid) = opts.format_id {
        if fid != "best" && fid != "source" && !fid.starts_with("tiktok_") {
            if let Some(h) = opts.height {
                return format!("{fid}+bestaudio[ext=m4a]/{fid}+bestaudio/bestvideo[height<={h}]+bestaudio/best");
            }
            return format!("{fid}+bestaudio[ext=m4a]/{fid}+bestaudio/{fid}/best");
        }
    }
    if let Some(h) = opts.height {
        if pref == "compatible" {
            return format!("bestvideo[height<={h}][vcodec^=avc1]+bestaudio[ext=m4a]/bestvideo[height<={h}]+bestaudio/best");
        }
        return format!("bestvideo[height<={h}]+bestaudio/best");
    }
    "bestvideo+bestaudio/best".to_string()
}

fn append_trim_tag_if_missing(base_title: &str, start_sec: f64, end_sec: f64) -> String {
    let range = format!("{}-{}", format_time_label(start_sec), format_time_label(end_sec));
    if base_title.contains(&range) {
        base_title.to_string()
    } else {
        format!("{base_title} [{range}]")
    }
}

fn truncate_utf8_tail(buf: &mut String, max_bytes: usize, keep_bytes: usize) {
    if buf.len() <= max_bytes {
        return;
    }
    let mut drain_to = buf.len().saturating_sub(keep_bytes);
    while drain_to < buf.len() && !buf.is_char_boundary(drain_to) {
        drain_to += 1;
    }
    buf.drain(..drain_to);
}

async fn run_ffmpeg_simple(ffmpeg_bin: &str, args: &[&str]) -> bool {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args(args).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.status().await.map(|s| s.success()).unwrap_or(false)
}

fn unique_filepath(dir: &Path, title: &str, ext: &str) -> PathBuf {
    let base = clean_filename(title, 120);
    let mut cand = dir.join(format!("{base}.{ext}"));
    let mut n = 1u32;
    while cand.exists() {
        cand = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    cand
}

fn move_file(src: &Path, dst: &Path) -> Result<(), String> {
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    fs::copy(src, dst).map_err(|e| format!("Gagal menyalin file hasil: {e}"))?;
    let _ = fs::remove_file(src);
    Ok(())
}

pub fn format_section_ts(seconds: f64) -> String {
    let clamped = seconds.max(0.0);
    let total_secs = clamped.floor() as u64;
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    let frac = clamped - (total_secs as f64);
    if frac >= 0.01 {
        let cs = (frac * 100.0).round() as u64;
        format!("{h:02}:{m:02}:{s:02}.{cs:02}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

pub fn format_download_section(start_sec: f64, end_sec: f64) -> String {
    format!(
        "*{}-{}",
        format_section_ts(start_sec),
        format_section_ts(end_sec)
    )
}

#[derive(Debug, Clone)]
struct StudioProg {
    progress: f64,
    downloaded: String,
    total: Option<String>,
    speed: String,
    eta: String,
}

fn parse_studio_prog_line(line: &str) -> Option<StudioProg> {
    let payload = line.trim().strip_prefix("STUDIO_PROG|")?;
    let parts: Vec<&str> = payload.split('|').collect();
    if parts.len() < 6 {
        return None;
    }
    let dl_bytes = parts[0].trim().parse::<f64>().ok().map(|v| v.max(0.0) as u64).unwrap_or(0);
    let tot_bytes = parts[1]
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|&v| v > 0.0)
        .or_else(|| parts[2].trim().parse::<f64>().ok().filter(|&v| v > 0.0))
        .map(|v| v as u64);
    let spd_bps = parts[3].trim().parse::<f64>().ok().filter(|&v| v > 0.0).map(|v| v as u64);
    let eta_secs = parts[4].trim().parse::<f64>().ok().filter(|&v| v >= 0.0).map(|v| v as u64);
    let pct_str = parts[5].trim().trim_end_matches('%').trim();

    let raw_pct = if let Some(tot) = tot_bytes {
        if tot > 0 {
            (dl_bytes as f64 / tot as f64) * 100.0
        } else {
            pct_str.parse::<f64>().unwrap_or(0.0)
        }
    } else {
        pct_str.parse::<f64>().unwrap_or(0.0)
    };
    let progress = ((raw_pct.clamp(0.0, 98.5)) * 10.0).round() / 10.0;

    let downloaded = if dl_bytes > 0 {
        format_bytes(dl_bytes)
    } else {
        "0 MB".to_string()
    };
    let total = tot_bytes.map(format_bytes);
    let speed = spd_bps
        .map(|s| format!("{}/s", format_bytes(s)))
        .unwrap_or_else(|| "0 KB/s".to_string());
    let eta = eta_secs
        .map(format_duration)
        .unwrap_or_else(|| "Mengunduh...".to_string());

    Some(StudioProg {
        progress,
        downloaded,
        total,
        speed,
        eta,
    })
}

#[derive(Debug, Clone)]
struct FfmpegTrimProg {
    progress: f64,
    downloaded: Option<String>,
    speed: String,
    eta: String,
}

fn parse_ffmpeg_trim_progress(line: &str, target_dur_sec: f64) -> Option<FfmpegTrimProg> {
    let caps = FFMPEG_TIME_RE.captures(line)?;
    let h: f64 = caps.get(1)?.as_str().parse().ok()?;
    let m: f64 = caps.get(2)?.as_str().parse().ok()?;
    let s: f64 = caps.get(3)?.as_str().parse().ok()?;
    let cur_sec = h * 3600.0 + m * 60.0 + s;
    let dur = target_dur_sec.max(1.0);
    let pct = ((cur_sec / dur) * 100.0).clamp(0.0, 98.5);
    let progress = (pct * 10.0).round() / 10.0;

    let downloaded = FFMPEG_SIZE_RE.captures(line).and_then(|sc| {
        let val: f64 = sc.get(1)?.as_str().parse().ok()?;
        let unit = sc.get(2)?.as_str();
        let mult: f64 = match unit {
            "KiB" | "kB" => 1024.0,
            "MiB" | "MB" => 1024.0 * 1024.0,
            "GiB" | "GB" => 1024.0 * 1024.0 * 1024.0,
            _ => 1.0,
        };
        Some(format_bytes((val * mult) as u64))
    });

    let speed_mult = FFMPEG_SPEED_RE
        .captures(line)
        .and_then(|c| c.get(1)?.as_str().parse::<f64>().ok())
        .filter(|&v| v > 0.01);

    let bitrate = FFMPEG_BITRATE_RE
        .captures(line)
        .and_then(|c| c.get(1).map(|m| m.as_str().to_string()));

    let speed = match (speed_mult, bitrate) {
        (Some(sm), Some(br)) => format!("{sm:.1}x ({br})"),
        (Some(sm), None) => format!("{sm:.1}x"),
        (None, Some(br)) => br,
        (None, None) => "Trimming...".to_string(),
    };

    let eta = if let Some(sm) = speed_mult {
        let rem = ((dur - cur_sec).max(0.0) / sm) as u64;
        format_duration(rem)
    } else {
        "Memotong klip (FFmpeg)...".to_string()
    };

    Some(FfmpegTrimProg {
        progress,
        downloaded,
        speed,
        eta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_download_sections_over_one_hour() {
        assert_eq!(
            format_download_section(0.0, 120.0),
            "*00:00:00-00:02:00"
        );
        assert_eq!(
            format_download_section(3930.0, 7220.0),
            "*01:05:30-02:00:20"
        );
        assert_eq!(
            format_download_section(3661.5, 10800.0),
            "*01:01:01.50-03:00:00"
        );
    }

    #[test]
    fn parses_studio_progress_with_downloaded_bytes() {
        let line = "STUDIO_PROG|52428800|1048576000|NA|12582912|79|  5.0%";
        let p = parse_studio_prog_line(line).expect("should parse STUDIO_PROG");
        assert_eq!(p.progress, 5.0);
        assert_eq!(p.downloaded, "50.0 MB");
        assert_eq!(p.total.as_deref(), Some("1000.0 MB"));
        assert_eq!(p.speed, "12.0 MB/s");
        assert_eq!(p.eta, "01:19");
    }

    #[test]
    fn parses_ffmpeg_stderr_trim_progress() {
        let line = "frame= 2840 fps=120 q=-1.0 size=  131072KiB time=00:03:52.50 bitrate=4620.0kbits/s speed=4.0x";
        let p = parse_ffmpeg_trim_progress(line, 465.0).expect("should parse ffmpeg trim progress");
        assert!((p.progress - 50.0).abs() < 0.2);
        assert_eq!(p.downloaded.as_deref(), Some("128.0 MB"));
        assert!(p.speed.starts_with("4.0x"));
        assert_eq!(p.eta, "00:58");
    }

    #[test]
    fn selects_hls_m3u8_first_for_youtube_trim() {
        let opts: DownloadOptions = serde_json::from_value(json!({
            "mode": "video",
            "height": 1440,
            "format_id": "308"
        }))
        .unwrap();
        let sel = build_trim_format_selector(&opts, false);
        assert!(sel.starts_with("bestvideo[height<=1440][protocol^=m3u8]+bestaudio[protocol^=m3u8]"));
        assert!(!sel.contains("308+"));
        let audio_sel = build_trim_format_selector(&opts, true);
        assert_eq!(audio_sel, "bestaudio[protocol^=m3u8]/bestaudio/best");
    }

    #[test]
    fn av1_preference_overrides_h264_format_id() {
        let opts: DownloadOptions = serde_json::from_value(json!({
            "mode": "video",
            "height": 1080,
            "format_id": "137",
            "codec_preference": "av1"
        }))
        .unwrap();
        let sel = build_format_selector(&opts);
        assert!(sel.starts_with("bestvideo[height<=1080][vcodec^=av01]+bestaudio"));
        assert!(!sel.contains("137+"));
    }

    #[test]
    fn deduplicates_labeled_trim_tags() {
        assert_eq!(
            append_trim_tag_if_missing("My Video [Intro 01.16.17-01.24.02]", 4577.0, 5042.0),
            "My Video [Intro 01.16.17-01.24.02]"
        );
        assert_eq!(
            append_trim_tag_if_missing("My Video", 4577.0, 5042.0),
            "My Video [01.16.17-01.24.02]"
        );
    }

    #[test]
    fn truncates_utf8_stderr_without_panicking() {
        let mut s = "日本語エラー🔥".repeat(800);
        assert!(s.len() > 8192);
        truncate_utf8_tail(&mut s, 8192, 4096);
        assert!(s.len() <= 4096);
        assert!(s.ends_with("日本語エラー🔥"));
    }
}
