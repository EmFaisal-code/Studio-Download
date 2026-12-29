import os
import re
import sys
import json
import asyncio
import subprocess
from pathlib import Path
from typing import Optional

from fastapi import FastAPI, HTTPException, Request, WebSocket, WebSocketDisconnect
from fastapi.staticfiles import StaticFiles
from fastapi.responses import FileResponse, JSONResponse
from pydantic import BaseModel

from fastapi.middleware.cors import CORSMiddleware

import uuid
import platform
from datetime import datetime

from backend.config import get_settings, save_settings, get_app_dir, get_bundle_dir
from backend.parser import parse_url, validate_external_url
from backend.history import get_history, delete_history_entry, clear_all_history
from backend.downloader import download_manager, subscribe_progress, unsubscribe_progress, active_tasks
from backend.conversion_guard import get_path_disk_free, format_bytes_human

app = FastAPI(title="Studio Download API")

_ALLOWED_ORIGIN_RE = re.compile(
    r"^(https?://(127\.0\.0\.1|localhost)(:\d+)?|chrome-extension://[a-z]{32}|moz-extension://[0-9a-f-]+)$",
    re.IGNORECASE,
)
_EXTENSION_ORIGIN_RE = re.compile(
    r"^(chrome-extension://[a-z]{32}|moz-extension://[0-9a-f-]+)$",
    re.IGNORECASE,
)
_ALLOWED_HOST_RE = re.compile(
    r"^(127\.0\.0\.1|localhost|\[::1\]|testserver)(:\d+)?$",
    re.IGNORECASE,
)
_BLOCKED_EXEC_EXTS = {
    ".exe", ".bat", ".cmd", ".ps1", ".vbs", ".vbe", ".js", ".jse",
    ".msi", ".msp", ".scr", ".com", ".pif", ".hta", ".lnk", ".reg",
    ".dll", ".cpl", ".jar", ".py", ".pyw", ".sh", ".wsf", ".wsh",
}


def _is_origin_allowed(origin: str | None) -> bool:
    if not origin:
        return True
    return bool(_ALLOWED_ORIGIN_RE.match(origin.strip()))


def _is_unc_path(path_str: str) -> bool:
    if not path_str:
        return False
    s = path_str.strip()
    return s.startswith("\\\\") or s.startswith("//")


def _is_blocked_system_dir(path_obj: Path) -> bool:
    try:
        resolved = str(path_obj.resolve()).lower()
    except Exception:
        resolved = str(path_obj).lower()
    blocked_markers = [
        r"\start menu\programs\startup",
        r"\windows\system32",
        r"\windows\syswow64",
    ]
    if any(m in resolved for m in blocked_markers):
        return True
    for env_var in ("SystemRoot", "ProgramFiles", "ProgramFiles(x86)"):
        val = os.environ.get(env_var)
        if val and resolved.startswith(str(Path(val).resolve()).lower()):
            return True
    return False


def _is_path_within(target: Path, allowed_roots: list[Path]) -> bool:
    try:
        res_target = target.resolve()
    except Exception:
        return False
    for root in allowed_roots:
        try:
            if res_target.is_relative_to(root.resolve()):
                return True
        except Exception:
            continue
    return False


@app.middleware("http")
async def enforce_local_origin_guard(request: Request, call_next):
    # 1. Prevent DNS rebinding via Host header check
    host_hdr = (request.headers.get("host") or "").strip()
    if host_hdr and not _ALLOWED_HOST_RE.match(host_hdr):
        return JSONResponse(status_code=403, content={"detail": "Forbidden Host header."})

    # 2. Enforce strict Origin and Sec-Fetch-Site boundaries on API routes
    if request.url.path.startswith("/api/"):
        origin = (request.headers.get("origin") or "").strip()
        sec_fetch_site = (request.headers.get("sec-fetch-site") or "").strip().lower()
        is_ext_origin = bool(origin and _EXTENSION_ORIGIN_RE.match(origin))

        if origin and not _is_origin_allowed(origin):
            return JSONResponse(status_code=403, content={"detail": "Cross-origin API access denied."})

        if sec_fetch_site == "cross-site" and not is_ext_origin:
            return JSONResponse(status_code=403, content={"detail": "Cross-site API request blocked."})

    return await call_next(request)


app.add_middleware(
    CORSMiddleware,
    allow_origin_regex=r"^(https?://(127\.0\.0\.1|localhost)(:\d+)?|chrome-extension://[a-z]{32}|moz-extension://[0-9a-f-]+)$",
    allow_credentials=False,
    allow_methods=["GET", "POST", "DELETE", "OPTIONS"],
    allow_headers=["Content-Type", "X-Studio-Extension", "X-Studio-Token"],
)

BASE_DIR = get_app_dir()
BUNDLE_DIR = get_bundle_dir()
FRONTEND_DIR = BUNDLE_DIR / "frontend"

# Active WebSocket connections
ws_clients = set()
loop = None

@app.on_event("startup")
async def startup_event():
    global loop
    loop = asyncio.get_running_loop()

    # Register progress callback for DownloadManager
    def progress_listener(task_id, data):
        if not ws_clients or not loop:
            return
        payload = json.dumps({"type": "progress", "task_id": task_id, "data": data})
        for ws in list(ws_clients):
            try:
                asyncio.run_coroutine_threadsafe(ws.send_text(payload), loop)
            except Exception:
                pass

    subscribe_progress(progress_listener)

class ParseRequest(BaseModel):
    url: str
    title: Optional[str] = None
    referer: Optional[str] = None
    cookie: Optional[str] = None
    user_agent: Optional[str] = None

class DownloadRequest(BaseModel):
    url: str
    mode: str = "video"       # "video" or "audio"
    height: Optional[int] = None
    format: str = "mp4"       # "mp4", "mkv", "mp3", "m4a"
    codec_preference: str = "compatible" # "compatible" (VP9/H.264 + AAC) or "av1"
    audio_quality: str = "320"
    title: Optional[str] = None
    thumbnail: Optional[str] = None
    duration: Optional[str] = None
    duration_seconds: Optional[int] = None
    filesize_approx: Optional[str] = None
    bitrate: Optional[str] = None
    custom_dir: Optional[str] = None
    referer: Optional[str] = None
    format_id: Optional[str] = None
    cookie: Optional[str] = None
    user_agent: Optional[str] = None
    section_start: Optional[float] = None
    section_end: Optional[float] = None
    clips: Optional[list] = None

class SettingsRequest(BaseModel):
    download_dir: Optional[str] = None
    default_resolution: Optional[str] = None
    default_format: Optional[str] = None
    embed_thumbnail: Optional[bool] = None
    cookie_source: Optional[str] = None
    cookie_browser: Optional[str] = None
    cookie_file: Optional[str] = None
    theme: Optional[str] = None
    language: Optional[str] = None
    max_concurrent_downloads: Optional[int] = None
    download_speed_limit: Optional[int] = None
    min_free_disk_mb: Optional[int] = None

class CookiePasteRequest(BaseModel):
    content: str

class PathActionRequest(BaseModel):
    filepath: Optional[str] = None
    directory: Optional[str] = None

class RemoteStreamRequest(BaseModel):
    url: str
    title: Optional[str] = None
    referer: Optional[str] = None
    cookie: Optional[str] = None
    user_agent: Optional[str] = None

# --- API ROUTES ---

@app.post("/api/remote_stream")
async def api_remote_stream(req: RemoteStreamRequest):
    try:
        safe_url = validate_external_url(req.url)
    except ValueError as ve:
        raise HTTPException(status_code=400, detail=str(ve))
    req.url = safe_url
    # Bring the desktop software window to front if running on Windows
    import ctypes
    try:
        user32 = ctypes.windll.user32
        def enum_handler(hwnd, extra):
            length = user32.GetWindowTextLengthW(hwnd)
            buff = ctypes.create_unicode_buffer(length + 1)
            user32.GetWindowTextW(hwnd, buff, length + 1)
            title = buff.value
            if "Studio Download" in title:
                user32.ShowWindow(hwnd, 9)  # SW_RESTORE
                user32.SetForegroundWindow(hwnd)
                return False
            return True
        WNDENUMPROC = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_int, ctypes.c_int)
        user32.EnumWindows(WNDENUMPROC(enum_handler), 0)
    except Exception:
        pass

    # Notify native desktop Qt app if active
    try:
        from backend.ipc_bridge import extension_bridge
        extension_bridge.remote_stream_received.emit({
            "url": req.url,
            "title": req.title,
            "referer": req.referer,
            "cookie": req.cookie,
            "user_agent": req.user_agent
        })
    except Exception:
        pass

    # Broadcast to all connected Studio Download windows (including desktop software window)
    if ws_clients and loop:
        payload = json.dumps({
            "type": "remote_stream",
            "url": req.url,
            "title": req.title,
            "referer": req.referer,
            "cookie": req.cookie,
            "user_agent": req.user_agent
        })
        for ws in list(ws_clients):
            try:
                asyncio.run_coroutine_threadsafe(ws.send_text(payload), loop)
            except Exception:
                pass

    return {"status": "sent_to_software", "clients_count": len(ws_clients)}

@app.post("/api/parse")
async def api_parse(req: ParseRequest):
    if not req.url or not req.url.strip():
        raise HTTPException(status_code=400, detail="URL tidak boleh kosong.")
    try:
        custom_headers = {}
        if req.referer and req.referer.strip():
            custom_headers["Referer"] = req.referer.strip()
        if req.cookie and req.cookie.strip():
            custom_headers["Cookie"] = req.cookie.strip()
        if req.user_agent and req.user_agent.strip():
            custom_headers["User-Agent"] = req.user_agent.strip()
        # Run parsing in thread pool to not block async loop
        info = await asyncio.to_thread(parse_url, req.url.strip(), custom_headers or None, req.title)
        return info
    except Exception as e:
        err_msg = str(e)
        status_code = 403 if "BOT_CHECK_REQUIRED" in err_msg else 400
        raise HTTPException(status_code=status_code, detail=err_msg)

@app.post("/api/download")
async def api_download(req: DownloadRequest):
    if not req.url or not req.url.strip():
        raise HTTPException(status_code=400, detail="URL tidak boleh kosong.")
    try:
        clean_url = validate_external_url(req.url.strip())
    except ValueError as ve:
        raise HTTPException(status_code=400, detail=str(ve))

    # Enforce safe custom_dir boundary (no UNC, no system/Startup dirs, must reside within download_dir)
    if req.custom_dir:
        raw_cdir = req.custom_dir.strip()
        if _is_unc_path(raw_cdir):
            raise HTTPException(status_code=403, detail="Path jaringan UNC tidak diizinkan.")
        cdir_path = Path(raw_cdir)
        settings = get_settings()
        base_dl_dir = Path(settings.get("download_dir") or (Path.home() / "Downloads" / "StudioDownload"))
        if _is_blocked_system_dir(cdir_path) or not _is_path_within(cdir_path, [base_dl_dir]):
            raise HTTPException(status_code=403, detail="Direktori tujuan custom_dir harus berada di dalam Download Directory.")

    try:
        options = req.model_dump()
        if req.clips and len(req.clips) > 0:
            task_ids = []
            for c in req.clips:
                clip_opts = options.copy()
                clip_opts.pop("clips", None)
                clip_opts["full_duration_seconds"] = options.get("duration_seconds", 0)
                clip_opts["section_start"] = c.get("start")
                clip_opts["section_end"] = c.get("end")
                if c.get("title"):
                    clip_opts["title"] = c["title"]
                tid = download_manager.start_download(clean_url, clip_opts)
                task_ids.append(tid)
            return {"status": "started", "task_ids": task_ids, "task_id": task_ids[0]}
        else:
            task_id = download_manager.start_download(clean_url, options)
            return {"status": "started", "task_id": task_id}
    except Exception as e:
        raise HTTPException(status_code=500, detail=str(e))

@app.get("/api/tasks")
async def api_get_tasks():
    return active_tasks

@app.post("/api/tasks/{task_id}/cancel")
async def api_cancel_task(task_id: str):
    download_manager.cancel_download(task_id)
    return {"status": "cancelled"}

@app.post("/api/tasks/{task_id}/pause")
async def api_pause_task(task_id: str):
    success = download_manager.pause_download(task_id)
    if not success:
        raise HTTPException(status_code=400, detail="Tidak dapat menjeda tugas unduhan.")
    return {"status": "paused"}

@app.post("/api/tasks/{task_id}/resume")
async def api_resume_task(task_id: str):
    success = download_manager.resume_download(task_id)
    if not success:
        raise HTTPException(status_code=400, detail="Tidak dapat melanjutkan tugas unduhan.")
    return {"status": "resumed"}

@app.delete("/api/tasks/{task_id}")
async def api_dismiss_task(task_id: str):
    download_manager.dismiss_task(task_id)
    return {"status": "dismissed"}

@app.delete("/api/tasks")
async def api_clear_tasks():
    cleared = download_manager.clear_inactive_tasks()
    return {"status": "cleared", "count": cleared}

@app.get("/api/history")
async def api_get_history():
    return get_history()

@app.delete("/api/history/{task_id}")
async def api_delete_history(task_id: str, delete_file: bool = False):
    result = delete_history_entry(task_id, delete_file=delete_file)
    return result

@app.delete("/api/history")
async def api_clear_history(delete_files: bool = False):
    result = clear_all_history(delete_files=delete_files)
    return result

@app.get("/api/settings")
async def api_get_settings():
    s = dict(get_settings())
    free_bytes = get_path_disk_free(s.get("download_dir", ""))
    s["download_dir_free_bytes"] = free_bytes
    s["download_dir_free_formatted"] = format_bytes_human(free_bytes)
    return s

@app.post("/api/settings")
async def api_update_settings(req: SettingsRequest):
    new_data = {k: v for k, v in req.model_dump().items() if v is not None}
    if "min_free_disk_mb" in new_data:
        new_data["min_free_disk_mb"] = max(0, min(int(new_data["min_free_disk_mb"]), 1_048_576))
    if "download_dir" in new_data:
        dd = str(new_data["download_dir"]).strip()
        if _is_unc_path(dd) or _is_blocked_system_dir(Path(dd)):
            raise HTTPException(status_code=403, detail="Download Directory tidak boleh mengarah ke folder sistem atau jaringan UNC.")
    if "cookie_file" in new_data and new_data["cookie_file"]:
        cf = str(new_data["cookie_file"]).strip()
        cf_path = Path(cf)
        if _is_unc_path(cf) or cf_path.suffix.lower() != ".txt" or not _is_path_within(cf_path, [BASE_DIR, Path.home()]):
            raise HTTPException(status_code=403, detail="Path cookie_file harus berupa file .txt lokal yang valid.")
    updated = save_settings(new_data)
    return updated

@app.get("/api/cookies/status")
async def api_cookies_status():
    settings = get_settings()
    source = settings.get("cookie_source", "auto")
    cf_path = settings.get("cookie_file") or str(BASE_DIR / "cookies.txt")
    has_file = os.path.exists(cf_path) and os.path.isfile(cf_path)
    file_size = os.path.getsize(cf_path) if has_file else 0

    return {
        "cookie_source": source,
        "cookie_browser": settings.get("cookie_browser", "chrome"),
        "has_cookie_file": has_file,
        "cookie_file_path": cf_path if has_file else "",
        "cookie_file_size": file_size
    }

@app.post("/api/cookies/paste")
async def api_cookies_paste(req: CookiePasteRequest):
    content = req.content.strip()
    if not content:
        raise HTTPException(status_code=400, detail="Konten cookies kosong.")
    target_path = BASE_DIR / "cookies.txt"
    with open(target_path, "w", encoding="utf-8") as f:
        f.write(content)
    try:
        app_cookie = get_app_dir() / "cookies.txt"
        if app_cookie != target_path:
            with open(app_cookie, "w", encoding="utf-8") as f:
                f.write(content)
    except Exception:
        pass
    # Automatically update settings to use this file
    save_settings({
        "cookie_source": "file",
        "cookie_file": str(target_path)
    })
    try:
        from backend.ipc_bridge import extension_bridge
        extension_bridge.cookies_updated.emit(str(target_path))
    except Exception:
        pass
    return {
        "status": "saved",
        "path": str(target_path),
        "size": len(content)
    }

@app.delete("/api/cookies")
async def api_cookies_delete():
    target_path = BASE_DIR / "cookies.txt"
    if target_path.exists():
        try:
            os.remove(target_path)
        except Exception:
            pass
    save_settings({
        "cookie_source": "none",
        "cookie_file": ""
    })
    return {"status": "cleared"}

@app.post("/api/open-folder")
async def api_open_folder(req: PathActionRequest):
    settings = get_settings()
    d_dir = Path(settings.get("download_dir") or (Path.home() / "Downloads" / "StudioDownload"))
    allowed_roots = [d_dir, BASE_DIR, resolve_extension_dir()]
    try:
        if req.filepath:
            if _is_unc_path(req.filepath):
                raise HTTPException(status_code=403, detail="Path UNC tidak diizinkan.")
            target = Path(req.filepath)
            if not _is_path_within(target, allowed_roots):
                raise HTTPException(status_code=403, detail="Akses folder di luar direktori yang diizinkan ditolak.")
            if target.exists():
                norm_path = os.path.normpath(str(target.resolve()))
                subprocess.Popen(["explorer.exe", f"/select,{norm_path}"])
                return {"status": "ok"}
        if req.directory:
            if _is_unc_path(req.directory):
                raise HTTPException(status_code=403, detail="Path UNC tidak diizinkan.")
            target = Path(req.directory)
            if not _is_path_within(target, allowed_roots):
                raise HTTPException(status_code=403, detail="Akses folder di luar direktori yang diizinkan ditolak.")
            if target.exists() and target.is_dir():
                norm_path = os.path.normpath(str(target.resolve()))
                subprocess.Popen(["explorer.exe", norm_path])
                return {"status": "ok"}
        if d_dir.exists():
            subprocess.Popen(["explorer.exe", os.path.normpath(str(d_dir.resolve()))])
            return {"status": "ok"}
        raise HTTPException(status_code=404, detail="File atau folder tidak ditemukan.")
    except HTTPException:
        raise
    except Exception as e:
        raise HTTPException(status_code=500, detail=str(e))

@app.post("/api/open-file")
async def api_open_file(req: PathActionRequest):
    if not req.filepath:
        raise HTTPException(status_code=400, detail="Path file wajib diisi.")
    if _is_unc_path(req.filepath):
        raise HTTPException(status_code=403, detail="Path jaringan UNC tidak diizinkan.")

    target = Path(req.filepath)
    if target.suffix.lower() in _BLOCKED_EXEC_EXTS:
        raise HTTPException(status_code=403, detail="Eksekusi file program atau skrip tidak diizinkan.")

    settings = get_settings()
    d_dir = Path(settings.get("download_dir") or (Path.home() / "Downloads" / "StudioDownload"))
    history_paths = set()
    try:
        for h in get_history():
            fp = h.get("filepath")
            if fp:
                history_paths.add(str(Path(fp).resolve()).lower())
    except Exception:
        pass

    try:
        resolved_target = target.resolve()
    except Exception:
        raise HTTPException(status_code=400, detail="Path file tidak valid.")

    in_dl_dir = _is_path_within(resolved_target, [d_dir])
    in_history = str(resolved_target).lower() in history_paths
    if not (in_dl_dir or in_history):
        raise HTTPException(status_code=403, detail="Hanya file hasil unduhan di dalam Download Directory yang dapat dibuka.")

    if not resolved_target.exists() or not resolved_target.is_file():
        raise HTTPException(status_code=404, detail="File tidak ditemukan di disk.")

    try:
        os.startfile(os.path.normpath(str(resolved_target)))
        return {"status": "ok"}
    except Exception as e:
        raise HTTPException(status_code=500, detail=str(e))

def resolve_extension_dir() -> Path:
    """Finds the browser extension directory across dev and portable builds."""
    candidates = [
        BASE_DIR / "Extension",
        BASE_DIR / "extra",
        BUNDLE_DIR / "Extension",
        BUNDLE_DIR / "extra",
    ]
    if getattr(sys, 'frozen', False):
        exe_dir = Path(sys.executable).resolve().parent
        candidates.insert(0, exe_dir / "Extension")
        candidates.insert(1, exe_dir / "extra")

    for p in candidates:
        if p.exists() and (p / "manifest.json").exists():
            return p

    for p in candidates:
        if p.exists():
            return p

    return candidates[0]

@app.get("/api/extension/info")
async def api_extension_info():
    ext_dir = resolve_extension_dir()
    exists = ext_dir.exists() and (ext_dir / "manifest.json").exists()
    return {
        "path": os.path.normpath(str(ext_dir)),
        "exists": exists,
        "version": "1.0",
        "install_url": "chrome://extensions"
    }

@app.post("/api/extension/open")
async def api_extension_open():
    ext_dir = resolve_extension_dir()
    if not ext_dir.exists():
        raise HTTPException(status_code=404, detail=f"Folder ekstensi tidak ditemukan: {ext_dir}")
    norm_path = os.path.normpath(str(ext_dir.resolve()))
    try:
        subprocess.Popen(["explorer.exe", norm_path])
        return {"status": "ok", "path": norm_path}
    except Exception as e:
        raise HTTPException(status_code=500, detail=str(e))

@app.get("/api/app/check_update")
async def api_check_update():
    import urllib.request
    current_version = "2.1.0"
    releases_page = "https://github.com/EmFaisal-code/Studio-Download/releases"

    def _fetch_github():
        headers = {
            "Accept": "application/vnd.github+json",
            "User-Agent": f"Studio-Download/{current_version}",
        }
        for url in (
            "https://api.github.com/repos/EmFaisal-code/Studio-Download/releases/latest",
            "https://api.github.com/repos/EmFaisal-code/Studio-Download/releases?per_page=1",
        ):
            try:
                req = urllib.request.Request(url, headers=headers)
                with urllib.request.urlopen(req, timeout=10) as resp:
                    payload = json.loads(resp.read().decode("utf-8"))
                    if isinstance(payload, list):
                        return payload[0] if payload else None
                    return payload
            except Exception:
                continue
        # Web fallback (immune to unauthenticated GitHub API rate limits)
        try:
            req = urllib.request.Request(
                "https://github.com/EmFaisal-code/Studio-Download/releases/latest",
                headers={"User-Agent": f"Studio-Download/{current_version}"},
            )
            with urllib.request.urlopen(req, timeout=10) as resp:
                final_url = resp.geturl()
                if "/releases/tag/" in final_url:
                    tag = final_url.split("/releases/tag/", 1)[1].split("?")[0].split("#")[0].strip("/")
                    assets = []
                    try:
                        ea_req = urllib.request.Request(
                            f"https://github.com/EmFaisal-code/Studio-Download/releases/expanded_assets/{tag}",
                            headers={"User-Agent": f"Studio-Download/{current_version}"},
                        )
                        with urllib.request.urlopen(ea_req, timeout=10) as ea_resp:
                            html = ea_resp.read().decode("utf-8", errors="ignore")
                            seen = set()
                            for m in re.findall(r"/EmFaisal-code/Studio-Download/releases/download/[^\"'\s<>]+", html):
                                if m not in seen:
                                    seen.add(m)
                                    assets.append({
                                        "name": m.rsplit("/", 1)[-1].replace("%20", " "),
                                        "browser_download_url": f"https://github.com{m}",
                                        "size": 0,
                                    })
                    except Exception:
                        pass
                    return {
                        "tag_name": tag,
                        "name": f"Studio Download {tag}",
                        "body": "",
                        "html_url": final_url,
                        "published_at": "",
                        "assets": assets,
                    }
        except Exception:
            pass
        return None

    release = await asyncio.to_thread(_fetch_github)
    if not release:
        return {
            "current_version": current_version,
            "latest_version": current_version,
            "min_version": current_version,
            "has_update": False,
            "force_update": False,
            "update_message": "Gagal menghubungi GitHub Releases.",
            "release_url": releases_page,
            "download_url": releases_page,
            "installer_url": None,
            "installer_name": None,
            "installer_size": 0,
            "source": "github",
            "error": "GitHub API unreachable",
        }

    tag = str(release.get("tag_name") or current_version)
    latest_version = tag.lstrip("vV").strip() or current_version
    release_url = release.get("html_url") or releases_page
    assets = release.get("assets") or []
    installer = None
    for pred in (
        lambda n: n.endswith("-setup.exe"),
        lambda n: n.endswith(".exe"),
        lambda n: n.endswith(".msi"),
    ):
        for a in assets:
            name_l = str(a.get("name") or "").lower()
            if pred(name_l) and a.get("browser_download_url"):
                installer = a
                break
        if installer:
            break

    def parse_ver(v_str):
        clean = str(v_str).lower().lstrip("v").split("-", 1)[0].strip()
        parts = []
        for p in clean.split("."):
            try:
                parts.append(int(p))
            except ValueError:
                parts.append(0)
        return parts or [0]

    has_update = parse_ver(latest_version) > parse_ver(current_version)
    return {
        "current_version": current_version,
        "latest_version": latest_version,
        "min_version": current_version,
        "has_update": has_update,
        "force_update": False,
        "release_name": release.get("name") or f"v{latest_version}",
        "update_message": (release.get("body") or "").strip(),
        "release_url": release_url,
        "download_url": release_url,
        "installer_url": installer.get("browser_download_url") if installer else None,
        "installer_name": installer.get("name") if installer else None,
        "installer_size": installer.get("size", 0) if installer else 0,
        "published_at": release.get("published_at") or "",
        "source": "github",
    }

@app.websocket("/ws/progress")
async def websocket_endpoint(websocket: WebSocket):
    origin = (websocket.headers.get("origin") or "").strip()
    if origin and not _is_origin_allowed(origin):
        await websocket.close(code=1008)
        return
    await websocket.accept()
    ws_clients.add(websocket)
    try:
        # Send current active tasks on connection
        await websocket.send_text(json.dumps({"type": "init", "tasks": active_tasks}))
        while True:
            # Keep alive
            data = await websocket.receive_text()
    except WebSocketDisconnect:
        pass
    finally:
        if websocket in ws_clients:
            ws_clients.remove(websocket)

# Mount frontend assets
app.mount("/static", StaticFiles(directory=str(FRONTEND_DIR)), name="static")

@app.get("/")
async def serve_index():
    index_path = FRONTEND_DIR / "index.html"
    if index_path.exists():
        return FileResponse(str(index_path))
    return JSONResponse({"status": "Frontend not ready yet."})
