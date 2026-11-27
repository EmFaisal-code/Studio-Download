import json
import os
import threading
import time
from pathlib import Path
from backend.config import get_app_dir, get_settings

BASE_DIR = get_app_dir()
HISTORY_FILE = BASE_DIR / "history.json"
_history_lock = threading.RLock()


def _is_safe_deletable_file(filepath: str) -> bool:
    """Only allow deleting regular files inside download_dir (no symlinks, dirs, or UNC paths)."""
    if not filepath or not isinstance(filepath, str):
        return False
    s = filepath.strip()
    if s.startswith("\\\\") or s.startswith("//"):
        return False
    try:
        p = Path(s)
        if not p.exists() or not p.is_file() or p.is_symlink():
            return False
        settings = get_settings()
        dl_dir = Path(settings.get("download_dir") or (Path.home() / "Downloads" / "StudioDownload")).resolve()
        return p.resolve().is_relative_to(dl_dir)
    except Exception:
        return False


def get_history():
    with _history_lock:
        if not HISTORY_FILE.exists():
            return []
        try:
            with open(HISTORY_FILE, "r", encoding="utf-8") as f:
                data = json.load(f)
                if not isinstance(data, list):
                    return []
                for item in data:
                    fp = item.get("filepath")
                    item["file_exists"] = bool(fp and os.path.exists(fp))
                return data
        except Exception:
            return []


def save_history(history_list):
    with _history_lock:
        tmp_path = None
        try:
            # Don't persist transient file_exists key
            cleaned_list = []
            for item in history_list:
                c = item.copy()
                c.pop("file_exists", None)
                cleaned_list.append(c)
            HISTORY_FILE.parent.mkdir(parents=True, exist_ok=True)
            tmp_path = HISTORY_FILE.parent / f".history.{os.getpid()}.{threading.get_ident()}.tmp"
            with open(tmp_path, "w", encoding="utf-8") as f:
                json.dump(cleaned_list, f, indent=2)
                f.flush()
                os.fsync(f.fileno())
            os.replace(tmp_path, HISTORY_FILE)
        except Exception as e:
            print(f"Error saving history: {e}")
            if tmp_path and tmp_path.exists():
                try:
                    tmp_path.unlink(missing_ok=True)
                except Exception:
                    pass


def add_history_entry(entry):
    with _history_lock:
        history = get_history()
        # Prepend newest
        history.insert(0, entry)
        # Keep last 100 entries
        history = history[:100]
        save_history(history)


def update_history_entry(task_id, updates):
    with _history_lock:
        history = get_history()
        updated = False
        for item in history:
            if item.get("id") == task_id:
                item.update(updates)
                updated = True
                break
        if updated:
            save_history(history)


def delete_history_entry(task_id: str, delete_file: bool = False):
    with _history_lock:
        history = get_history()
        deleted_item = None
        new_history = []
        file_deleted = False

        for item in history:
            if item.get("id") == task_id:
                deleted_item = item
            else:
                new_history.append(item)

        if deleted_item and delete_file:
            fp = deleted_item.get("filepath")
            if fp and _is_safe_deletable_file(fp):
                try:
                    os.remove(fp)
                    file_deleted = True
                except Exception as e:
                    print(f"Error removing physical file {fp}: {e}")

        save_history(new_history)
        return {"status": "deleted", "file_deleted": file_deleted}


def clear_all_history(delete_files: bool = False):
    with _history_lock:
        history = get_history()
        deleted_count = 0
        if delete_files:
            for item in history:
                fp = item.get("filepath")
                if fp and _is_safe_deletable_file(fp):
                    try:
                        os.remove(fp)
                        deleted_count += 1
                    except Exception as e:
                        print(f"Error removing physical file {fp}: {e}")
        save_history([])
        return {"status": "cleared", "deleted_files_count": deleted_count}

# Aliases for convenience
clear_history = clear_all_history
delete_history_item = delete_history_entry
