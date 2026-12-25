use crate::config::{atomic_write_json, ConfigStore};
use crate::security::{is_path_within, is_unc_path};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct HistoryStore {
    history_path: PathBuf,
    config: ConfigStore,
    lock: Arc<RwLock<()>>,
}

impl HistoryStore {
    pub fn new(app_dir: PathBuf, config: ConfigStore) -> Self {
        Self {
            history_path: app_dir.join("history.json"),
            config,
            lock: Arc::new(RwLock::new(())),
        }
    }

    fn is_safe_deletable_file(&self, filepath: &str) -> bool {
        if filepath.trim().is_empty() || is_unc_path(filepath) {
            return false;
        }
        let p = Path::new(filepath);
        let Ok(meta) = fs::symlink_metadata(p) else {
            return false;
        };
        if !meta.is_file() || meta.file_type().is_symlink() {
            return false;
        }
        let dl_dir = PathBuf::from(self.config.get_settings().download_dir);
        is_path_within(p, &[dl_dir])
    }

    fn read_raw_unlocked(&self) -> Vec<Value> {
        if !self.history_path.exists() {
            return vec![];
        }
        fs::read_to_string(&self.history_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
            .unwrap_or_default()
    }

    fn write_raw_unlocked(&self, entries: &[Value]) {
        let cleaned: Vec<Value> = entries
            .iter()
            .map(|v| {
                if let Value::Object(obj) = v {
                    let mut c = obj.clone();
                    c.remove("file_exists");
                    Value::Object(c)
                } else {
                    v.clone()
                }
            })
            .collect();
        let _ = atomic_write_json(&self.history_path, &cleaned);
    }

    pub fn get_history(&self) -> Vec<Value> {
        let _guard = self.lock.read().unwrap_or_else(|e| e.into_inner());
        let mut items = self.read_raw_unlocked();
        for item in &mut items {
            if let Value::Object(obj) = item {
                let exists = obj
                    .get("filepath")
                    .and_then(|v| v.as_str())
                    .map(|fp| !fp.is_empty() && Path::new(fp).exists())
                    .unwrap_or(false);
                obj.insert("file_exists".to_string(), Value::Bool(exists));
            }
        }
        items
    }

    pub fn add_entry(&self, entry: Value) {
        let _guard = self.lock.write().unwrap_or_else(|e| e.into_inner());
        let mut items = self.read_raw_unlocked();
        items.insert(0, entry);
        items.truncate(100);
        self.write_raw_unlocked(&items);
    }

    pub fn update_entry(&self, task_id: &str, updates: Map<String, Value>) {
        let _guard = self.lock.write().unwrap_or_else(|e| e.into_inner());
        let mut items = self.read_raw_unlocked();
        let mut changed = false;
        for item in &mut items {
            if let Value::Object(obj) = item {
                if obj.get("id").and_then(|v| v.as_str()) == Some(task_id) {
                    for (k, v) in &updates {
                        obj.insert(k.clone(), v.clone());
                    }
                    changed = true;
                    break;
                }
            }
        }
        if changed {
            self.write_raw_unlocked(&items);
        }
    }

    pub fn delete_entry(&self, task_id: &str, delete_file: bool) -> (bool, bool) {
        let _guard = self.lock.write().unwrap_or_else(|e| e.into_inner());
        let items = self.read_raw_unlocked();
        let mut deleted_item: Option<Value> = None;
        let mut remaining = Vec::with_capacity(items.len());
        for item in items {
            if item.get("id").and_then(|v| v.as_str()) == Some(task_id) {
                deleted_item = Some(item);
            } else {
                remaining.push(item);
            }
        }

        let mut file_deleted = false;
        if delete_file {
            if let Some(fp) = deleted_item
                .as_ref()
                .and_then(|v| v.get("filepath"))
                .and_then(|v| v.as_str())
            {
                if self.is_safe_deletable_file(fp) && fs::remove_file(fp).is_ok() {
                    file_deleted = true;
                }
            }
        }

        self.write_raw_unlocked(&remaining);
        (deleted_item.is_some(), file_deleted)
    }

    pub fn clear_all(&self, delete_files: bool) -> usize {
        let _guard = self.lock.write().unwrap_or_else(|e| e.into_inner());
        let items = self.read_raw_unlocked();
        let mut deleted_count = 0usize;
        if delete_files {
            for item in &items {
                if let Some(fp) = item.get("filepath").and_then(|v| v.as_str()) {
                    if self.is_safe_deletable_file(fp) && fs::remove_file(fp).is_ok() {
                        deleted_count += 1;
                    }
                }
            }
        }
        self.write_raw_unlocked(&[]);
        deleted_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::thread;

    #[test]
    fn concurrent_history_writes_never_lose_data() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = ConfigStore::new(tmp.path().to_path_buf());
        let store = HistoryStore::new(tmp.path().to_path_buf(), cfg);

        let mut handles = vec![];
        for i in 0..25 {
            let s = store.clone();
            handles.push(thread::spawn(move || {
                s.add_entry(json!({
                    "id": format!("task_{i}"),
                    "title": format!("Video {i}"),
                    "status": "starting"
                }));
                let mut upd = Map::new();
                upd.insert("status".to_string(), Value::String("completed".to_string()));
                s.update_entry(&format!("task_{i}"), upd);
            }));
        }
        for h in handles {
            h.join().unwrap();
        }

        let hist = store.get_history();
        assert_eq!(hist.len(), 25);
        let completed = hist
            .iter()
            .filter(|v| v.get("status").and_then(|s| s.as_str()) == Some("completed"))
            .count();
        assert_eq!(completed, 25);
    }
}
