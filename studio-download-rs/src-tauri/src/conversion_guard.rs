use crate::config::ConfigStore;
use chrono::Local;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sysinfo::Disks;
use tokio::sync::Notify;

pub const DEFAULT_MIN_SYSTEM_HEADROOM_BYTES: u64 = 300 * 1024 * 1024; // 300 MB default

#[derive(Clone)]
pub struct LowDiskRecord {
    pub task_id: String,
    pub target_dir: PathBuf,
    pub drive: String,
    /// Estimated additional bytes needed for the conversion output itself (excluding user headroom).
    pub base_required_bytes: u64,
    pub pid: Option<u32>,
    pub resume_notify: Arc<Notify>,
}

#[derive(Clone)]
pub struct ConversionGuard {
    audit_log_path: PathBuf,
    config: ConfigStore,
    records: Arc<Mutex<HashMap<String, LowDiskRecord>>>,
    audit_lock: Arc<Mutex<()>>,
}

impl ConversionGuard {
    pub fn new(app_dir: PathBuf, config: ConfigStore) -> Self {
        Self {
            audit_log_path: app_dir.join("conversion_audit.log"),
            config,
            records: Arc::new(Mutex::new(HashMap::new())),
            audit_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn min_headroom_bytes(&self) -> u64 {
        self.config.min_free_disk_bytes()
    }

    pub fn spawn_watcher(&self) {
        self.spawn_watcher_with_callback(|_, _| {});
    }

    pub fn spawn_watcher_with_callback<F>(&self, on_resume: F)
    where
        F: Fn(String, String) + Send + Sync + 'static,
    {
        let guard = self.clone();
        let cb = Arc::new(on_resume);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(2));
            loop {
                interval.tick().await;
                let ids: Vec<String> = {
                    let map = guard.records.lock().unwrap_or_else(|e| e.into_inner());
                    map.keys().cloned().collect()
                };
                for task_id in ids {
                    let (resumed, msg) = guard.trigger_resume_for_task(&task_id, false);
                    if resumed {
                        cb(task_id, msg);
                    }
                }
            }
        });
    }

    pub fn log_audit(&self, task_id: &str, event: &str, message: &str, details: &[(&str, String)]) {
        let now_str = Local::now().format("%Y-%m-%d %H:%M:%S");
        let det_str = if details.is_empty() {
            String::new()
        } else {
            let joined = details
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(" | ");
            format!(" | {joined}")
        };
        let line = format!("[{now_str}] [TASK:{task_id}] [EVENT:{event}] {message}{det_str}\n");
        let _lk = self.audit_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.audit_log_path)
        {
            let _ = f.write_all(line.as_bytes());
        }
    }

    pub fn register_low_disk(
        &self,
        task_id: &str,
        target_dir: PathBuf,
        base_required_bytes: u64,
        pid: Option<u32>,
    ) -> Arc<Notify> {
        let notify = Arc::new(Notify::new());
        let rec = LowDiskRecord {
            task_id: task_id.to_string(),
            drive: get_drive_name(&target_dir),
            target_dir,
            base_required_bytes,
            pid,
            resume_notify: notify.clone(),
        };
        let mut map = self.records.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(task_id.to_string(), rec);
        notify
    }

    pub fn unregister(&self, task_id: &str) {
        let mut map = self.records.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rec) = map.remove(task_id) {
            rec.resume_notify.notify_waiters();
        }
    }

    pub fn trigger_resume_for_task(&self, task_id: &str, is_manual: bool) -> (bool, String) {
        let rec_opt = {
            let map = self.records.lock().unwrap_or_else(|e| e.into_inner());
            map.get(task_id).cloned()
        };
        let Some(rec) = rec_opt else {
            return (
                false,
                "Tugas tidak ditemukan dalam daftar antrean disk penuh.".to_string(),
            );
        };

        let free_bytes = get_path_disk_free(&rec.target_dir);
        // Apply user-configured minimum disk headroom live (no double-headroom penalty).
        let headroom = self.min_headroom_bytes();
        let needed_threshold = rec.base_required_bytes.saturating_add(headroom);

        if needed_threshold == 0 || free_bytes >= needed_threshold {
            let removed = {
                let mut map = self.records.lock().unwrap_or_else(|e| e.into_inner());
                map.remove(task_id)
            };
            if let Some(r) = removed {
                if let Some(pid) = r.pid {
                    let _ = resume_process_tree(pid);
                }
                r.resume_notify.notify_waiters();
                let ev = if is_manual {
                    "MANUAL_RECHECK_SUCCESS"
                } else {
                    "AUTO_SPACE_RESTORED"
                };
                let msg = format!(
                    "Ruang penyimpanan mencukupi ({}). Konversi dilanjutkan!",
                    format_bytes_human(free_bytes)
                );
                self.log_audit(
                    task_id,
                    ev,
                    &msg,
                    &[
                        ("drive", r.drive),
                        ("free_bytes", format_bytes_human(free_bytes)),
                        ("required_bytes", format_bytes_human(needed_threshold)),
                    ],
                );
                return (true, msg);
            }
        }

        let shortfall = needed_threshold.saturating_sub(free_bytes);
        let msg = format!(
            "Ruang penyimpanan {} masih kurang. Tersisa {}, dibutuhkan minimal {} (kurang {}).",
            rec.drive,
            format_bytes_human(free_bytes),
            format_bytes_human(needed_threshold),
            format_bytes_human(shortfall)
        );
        if is_manual {
            self.log_audit(
                task_id,
                "MANUAL_RECHECK_STILL_LOW",
                &msg,
                &[
                    ("drive", rec.drive),
                    ("free_bytes", format_bytes_human(free_bytes)),
                    ("needed_threshold", format_bytes_human(needed_threshold)),
                ],
            );
        }
        (false, msg)
    }
}

pub fn get_path_disk_free(path: &Path) -> u64 {
    let target = std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_lowercase();

    let disks = Disks::new_with_refreshed_list();
    let mut best_len = 0usize;
    let mut best_avail = 0u64;
    for disk in disks.list() {
        let mount = disk.mount_point().to_string_lossy().to_lowercase();
        if target.starts_with(&mount) && mount.len() >= best_len {
            best_len = mount.len();
            best_avail = disk.available_space();
        }
    }
    best_avail
}

pub fn get_drive_name(path: &Path) -> String {
    let s = path.to_string_lossy();
    let trimmed = s.trim_start_matches(r"\\?\");
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        return format!("Drive {}", &trimmed[..2].to_ascii_uppercase());
    }
    "Drive Penyimpanan".to_string()
}

pub fn format_bytes_human(n: u64) -> String {
    if n == 0 {
        return "0 MB".to_string();
    }
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let f = n as f64;
    if f >= GB {
        format!("{:.2} GB", f / GB)
    } else if f >= MB {
        format!("{:.1} MB", f / MB)
    } else if f >= KB {
        format!("{:.0} KB", f / KB)
    } else {
        format!("{n} B")
    }
}

#[cfg(windows)]
pub fn suspend_process(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};

    #[link(name = "ntdll")]
    extern "system" {
        fn NtSuspendProcess(process_handle: HANDLE) -> i32;
    }

    unsafe {
        let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        if handle.is_null() {
            return false;
        }
        let status = NtSuspendProcess(handle);
        CloseHandle(handle);
        status == 0
    }
}

#[cfg(windows)]
pub fn resume_process(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};

    #[link(name = "ntdll")]
    extern "system" {
        fn NtResumeProcess(process_handle: HANDLE) -> i32;
    }

    unsafe {
        let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        if handle.is_null() {
            return false;
        }
        let status = NtResumeProcess(handle);
        CloseHandle(handle);
        status == 0
    }
}

#[cfg(windows)]
fn collect_process_tree(root_pid: u32) -> Vec<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    if root_pid == 0 {
        return Vec::new();
    }

    let mut parent_to_children: HashMap<u32, Vec<u32>> = HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap != INVALID_HANDLE_VALUE && !snap.is_null() {
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    parent_to_children
                        .entry(entry.th32ParentProcessID)
                        .or_default()
                        .push(entry.th32ProcessID);
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
    }

    let mut result = vec![root_pid];
    let mut i = 0;
    while i < result.len() {
        let cur = result[i];
        if let Some(children) = parent_to_children.get(&cur) {
            for &ch in children {
                if ch != 0 && !result.contains(&ch) {
                    result.push(ch);
                }
            }
        }
        i += 1;
    }
    result
}

#[cfg(windows)]
pub fn suspend_process_tree(root_pid: u32) -> bool {
    // Suspend parent first so it cannot spawn new child processes mid-traversal, then children.
    let pids = collect_process_tree(root_pid);
    let mut any_ok = false;
    for pid in pids {
        if suspend_process(pid) {
            any_ok = true;
        }
    }
    any_ok
}

#[cfg(windows)]
pub fn resume_process_tree(root_pid: u32) -> bool {
    // Resume children first, then parent.
    let mut pids = collect_process_tree(root_pid);
    pids.reverse();
    let mut any_ok = false;
    for pid in pids {
        if resume_process(pid) {
            any_ok = true;
        }
    }
    any_ok
}

#[cfg(not(windows))]
pub fn suspend_process(_pid: u32) -> bool {
    false
}

#[cfg(not(windows))]
pub fn resume_process(_pid: u32) -> bool {
    false
}

#[cfg(not(windows))]
pub fn suspend_process_tree(_root_pid: u32) -> bool {
    false
}

#[cfg(not(windows))]
pub fn resume_process_tree(_root_pid: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SettingsPatch;

    #[test]
    fn no_double_headroom_penalty() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = ConfigStore::new(tmp.path().to_path_buf());
        let guard = ConversionGuard::new(tmp.path().to_path_buf(), cfg.clone());
        let free = get_path_disk_free(tmp.path());
        let headroom = cfg.min_free_disk_bytes();
        if free > headroom + 10_000_000 {
            let base_needed = free.saturating_sub(headroom).saturating_sub(5_000_000);
            let _ = guard.register_low_disk("t1", tmp.path().to_path_buf(), base_needed, None);
            let (ok, _) = guard.trigger_resume_for_task("t1", true);
            assert!(ok, "should resume when free >= base_needed + user headroom");
        }
    }

    #[test]
    fn respects_user_configurable_min_free_disk_mb() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = ConfigStore::new(tmp.path().to_path_buf());
        let guard = ConversionGuard::new(tmp.path().to_path_buf(), cfg.clone());
        let free = get_path_disk_free(tmp.path());
        if free > 0 {
            // Set minimum larger than available space -> must stay paused
            let too_high_mb = (free / (1024 * 1024)) + 512;
            cfg.update_settings(SettingsPatch {
                min_free_disk_mb: Some(too_high_mb),
                ..Default::default()
            });
            let _ = guard.register_low_disk("t2", tmp.path().to_path_buf(), 0, None);
            let (ok_high, _) = guard.trigger_resume_for_task("t2", true);
            assert!(!ok_high, "should remain paused when min_free_disk_mb > available space");

            // User lowers minimum to 0 MB (disable floor) -> immediately resumes!
            cfg.update_settings(SettingsPatch {
                min_free_disk_mb: Some(0),
                ..Default::default()
            });
            let (ok_zero, _) = guard.trigger_resume_for_task("t2", true);
            assert!(ok_zero, "should resume once user lowers min_free_disk_mb");
        }
    }
}
