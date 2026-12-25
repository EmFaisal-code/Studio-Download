use crate::config::{resolve_extension_dir, ConfigStore, SettingsPatch};
use crate::downloader::{DownloadManager, DownloadOptions};
use crate::history::HistoryStore;
use crate::parser::{parse_url, update_ytdlp_sidecar};
use crate::security::{
    is_blocked_executable_ext, is_blocked_system_dir, is_extension_origin, is_host_allowed,
    is_origin_allowed, is_path_within, is_unc_path, validate_external_url,
};
use crate::telemetry::{fetch_cloud_config, parse_version, sync_user_to_cloud};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use std::sync::Arc;

// Embedded frontend assets so the compiled .exe is 100% standalone from any working directory
const EMBED_INDEX_HTML: &str = include_str!("../../../frontend/index.html");
const EMBED_STYLE_CSS: &str = include_str!("../../../frontend/style.css");
const EMBED_APP_JS: &str = include_str!("../../../frontend/app.js");
const EMBED_I18N_JS: &str = include_str!("../../../frontend/i18n.js");
const EMBED_THUMB_SVG: &str = include_str!("../../../frontend/thumb-placeholder.svg");
const EMBED_ICON_PNG: &[u8] = include_bytes!("../../../frontend/icon.png");
const EMBED_FAVICON_ICO: &[u8] = include_bytes!("../../../frontend/favicon.ico");

pub type FocusWindowFn = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct AppState {
    pub config: ConfigStore,
    pub history: HistoryStore,
    pub downloader: DownloadManager,
    pub frontend_dir: PathBuf,
    pub on_focus_window: Option<FocusWindowFn>,
}

#[derive(Deserialize)]
pub struct RemoteStreamReq {
    pub url: String,
    pub title: Option<String>,
    pub referer: Option<String>,
    pub cookie: Option<String>,
    pub user_agent: Option<String>,
}

#[derive(Deserialize)]
pub struct ParseReq {
    pub url: String,
    pub title: Option<String>,
    pub referer: Option<String>,
    pub cookie: Option<String>,
    pub user_agent: Option<String>,
}

#[derive(Deserialize)]
pub struct ClipSpec {
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub title: Option<String>,
}

#[derive(Deserialize)]
pub struct DownloadReq {
    pub url: String,
    #[serde(flatten)]
    pub options: DownloadOptions,
    pub clips: Option<Vec<ClipSpec>>,
}

#[derive(Deserialize)]
pub struct CookiePasteReq {
    pub content: String,
}

#[derive(Deserialize)]
pub struct PathActionReq {
    pub filepath: Option<String>,
    pub directory: Option<String>,
}

#[derive(Deserialize)]
pub struct UserRegisterReq {
    pub username: String,
    pub role: Option<String>,
    pub contact: Option<String>,
}

#[derive(Deserialize)]
pub struct DeleteHistoryQuery {
    #[serde(default)]
    pub delete_file: bool,
}

#[derive(Deserialize)]
pub struct ClearHistoryQuery {
    #[serde(default)]
    pub delete_files: bool,
}

fn api_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "detail": msg.into() }))).into_response()
}

async fn security_origin_middleware(req: Request, next: Next) -> Response {
    let headers = req.headers();
    if let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        if !is_host_allowed(host) {
            return api_error(StatusCode::FORBIDDEN, "Forbidden Host header.");
        }
    }

    let path = req.uri().path().to_string();
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string());
    let sec_fetch_site = headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_ascii_lowercase());

    if path.starts_with("/api/") {
        let is_ext = is_extension_origin(origin.as_deref());
        if let Some(ref o) = origin {
            if !is_origin_allowed(Some(o)) {
                return api_error(StatusCode::FORBIDDEN, "Cross-origin API access denied.");
            }
        }
        if sec_fetch_site.as_deref() == Some("cross-site") && !is_ext {
            return api_error(StatusCode::FORBIDDEN, "Cross-site API request blocked.");
        }

        // Handle CORS preflight cleanly for allowed origins
        if req.method() == Method::OPTIONS {
            let mut resp = StatusCode::NO_CONTENT.into_response();
            if let Some(ref o) = origin {
                if let Ok(hv) = HeaderValue::from_str(o) {
                    resp.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, hv);
                    resp.headers_mut().insert(
                        header::ACCESS_CONTROL_ALLOW_METHODS,
                        HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
                    );
                    resp.headers_mut().insert(
                        header::ACCESS_CONTROL_ALLOW_HEADERS,
                        HeaderValue::from_static("Content-Type, X-Studio-Extension, X-Studio-Token"),
                    );
                }
            }
            return resp;
        }
    }

    let mut resp = next.run(req).await;
    if let Some(ref o) = origin {
        if is_origin_allowed(Some(o)) {
            if let Ok(hv) = HeaderValue::from_str(o) {
                resp.headers_mut()
                    .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, hv);
            }
        }
    }
    resp
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(serve_index))
        .route("/static/{*path}", get(serve_static))
        .route("/ws/progress", get(ws_progress))
        .route("/api/remote_stream", post(api_remote_stream))
        .route("/api/parse", post(api_parse))
        .route("/api/download", post(api_download))
        .route("/api/tasks", get(api_get_tasks).delete(api_clear_tasks))
        .route("/api/tasks/{task_id}", delete(api_dismiss_task))
        .route("/api/tasks/{task_id}/cancel", post(api_cancel_task))
        .route("/api/tasks/{task_id}/pause", post(api_pause_task))
        .route("/api/tasks/{task_id}/resume", post(api_resume_task))
        .route("/api/tasks/{task_id}/recheck-disk", post(api_recheck_disk))
        .route("/api/history", get(api_get_history).delete(api_clear_history))
        .route("/api/history/{task_id}", delete(api_delete_history))
        .route("/api/settings", get(api_get_settings).post(api_update_settings))
        .route("/api/cookies/status", get(api_cookies_status))
        .route("/api/cookies/paste", post(api_cookies_paste))
        .route("/api/cookies", delete(api_cookies_delete))
        .route("/api/open-folder", post(api_open_folder))
        .route("/api/open-file", post(api_open_file))
        .route("/api/extension/info", get(api_extension_info))
        .route("/api/extension/open", post(api_extension_open))
        .route("/api/user/current", get(api_get_current_user))
        .route("/api/user/register", post(api_register_user))
        .route("/api/admin/users", get(api_admin_users))
        .route("/api/app/check_update", get(api_check_update))
        .route("/api/engine/update_ytdlp", post(api_update_ytdlp))
        .layer(middleware::from_fn(security_origin_middleware))
        .with_state(state)
}

async fn serve_index(State(state): State<AppState>) -> Response {
    let idx = state.frontend_dir.join("index.html");
    let html = fs::read_to_string(&idx).unwrap_or_else(|_| EMBED_INDEX_HTML.to_string());
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        html,
    )
        .into_response()
}

async fn serve_static(
    State(state): State<AppState>,
    AxumPath(rel_path): AxumPath<String>,
) -> Response {
    let clean = rel_path.trim_start_matches('/');
    if clean.contains("..") || clean.contains('\\') {
        return api_error(StatusCode::FORBIDDEN, "Invalid static asset path.");
    }

    let content_type = if clean.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if clean.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if clean.ends_with(".svg") {
        "image/svg+xml"
    } else if clean.ends_with(".png") {
        "image/png"
    } else if clean.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    };

    // 1. Live disk file first (when running in dev workspace)
    let disk_path = state.frontend_dir.join(clean);
    if disk_path.exists() && disk_path.is_file() {
        if let Ok(bytes) = fs::read(&disk_path) {
            return ([(header::CONTENT_TYPE, content_type)], bytes).into_response();
        }
    }

    // 2. Standalone embedded asset fallback
    match clean {
        "style.css" => ([(header::CONTENT_TYPE, content_type)], EMBED_STYLE_CSS).into_response(),
        "app.js" => ([(header::CONTENT_TYPE, content_type)], EMBED_APP_JS).into_response(),
        "i18n.js" => ([(header::CONTENT_TYPE, content_type)], EMBED_I18N_JS).into_response(),
        "thumb-placeholder.svg" => {
            ([(header::CONTENT_TYPE, content_type)], EMBED_THUMB_SVG).into_response()
        }
        "icon.png" => ([(header::CONTENT_TYPE, content_type)], EMBED_ICON_PNG).into_response(),
        "favicon.ico" => {
            ([(header::CONTENT_TYPE, content_type)], EMBED_FAVICON_ICO).into_response()
        }
        _ => api_error(StatusCode::NOT_FOUND, "Static asset not found."),
    }
}

async fn ws_progress(
    State(state): State<AppState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if !is_origin_allowed(origin) {
        return api_error(StatusCode::FORBIDDEN, "WebSocket origin denied.");
    }
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(mut socket: WebSocket, state: AppState) {
    let init_msg = json!({
        "type": "init",
        "tasks": state.downloader.get_all_tasks()
    })
    .to_string();
    if socket.send(Message::Text(init_msg.into())).await.is_err() {
        return;
    }

    let mut rx = state.downloader.ws_tx.subscribe();
    loop {
        tokio::select! {
            msg = rx.recv() => {
                match msg {
                    Ok(txt) => {
                        if socket.send(Message::Text(txt.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Ping(p))) => {
                        let _ = socket.send(Message::Pong(p)).await;
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn api_remote_stream(
    State(state): State<AppState>,
    Json(req): Json<RemoteStreamReq>,
) -> Response {
    let safe_url = match validate_external_url(&req.url) {
        Ok(u) => u,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
    };

    if let Some(ref focus) = state.on_focus_window {
        focus();
    }

    state.downloader.broadcast_raw(json!({
        "type": "remote_stream",
        "url": safe_url,
        "title": req.title,
        "referer": req.referer,
        "cookie": req.cookie,
        "user_agent": req.user_agent
    }));

    Json(json!({
        "status": "sent_to_software",
        "clients_count": state.downloader.ws_tx.receiver_count()
    }))
    .into_response()
}

async fn api_parse(State(state): State<AppState>, Json(req): Json<ParseReq>) -> Response {
    if req.url.trim().is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "URL tidak boleh kosong.");
    }
    let mut custom_headers = HashMap::new();
    if let Some(r) = req.referer.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        custom_headers.insert("Referer".to_string(), r.to_string());
    }
    if let Some(c) = req.cookie.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        custom_headers.insert("Cookie".to_string(), c.to_string());
    }
    if let Some(ua) = req.user_agent.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        custom_headers.insert("User-Agent".to_string(), ua.to_string());
    }
    let hdr_ref = if custom_headers.is_empty() {
        None
    } else {
        Some(&custom_headers)
    };

    match parse_url(&req.url, hdr_ref, req.title.as_deref(), &state.config).await {
        Ok(info) => Json(info).into_response(),
        Err(e) => {
            let status = if e.contains("BOT_CHECK_REQUIRED") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            };
            api_error(status, e)
        }
    }
}

async fn api_download(State(state): State<AppState>, Json(mut req): Json<DownloadReq>) -> Response {
    let clean_url = match validate_external_url(&req.url) {
        Ok(u) => u,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
    };

    if let Some(ref durl) = req.options.direct_url {
        let trimmed = durl.trim();
        if !trimmed.is_empty() {
            match validate_external_url(trimmed) {
                Ok(safe_direct) => req.options.direct_url = Some(safe_direct),
                Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
            }
        }
    }

    if let Some(ref cdir) = req.options.custom_dir {
        let raw_cdir = cdir.trim();
        if !raw_cdir.is_empty() {
            if is_unc_path(raw_cdir) {
                return api_error(StatusCode::FORBIDDEN, "Path jaringan UNC tidak diizinkan.");
            }
            let cdir_path = PathBuf::from(raw_cdir);
            let dl_dir = PathBuf::from(state.config.get_settings().download_dir);
            if is_blocked_system_dir(&cdir_path) || !is_path_within(&cdir_path, &[dl_dir]) {
                return api_error(
                    StatusCode::FORBIDDEN,
                    "Direktori tujuan custom_dir harus berada di dalam Download Directory.",
                );
            }
        }
    }

    if let Some(clips) = req.clips.filter(|c| !c.is_empty()) {
        let mut task_ids = Vec::with_capacity(clips.len());
        for c in clips {
            let mut opts = req.options.clone();
            opts.full_duration_seconds = opts.duration_seconds;
            opts.section_start = c.start;
            opts.section_end = c.end;
            if let Some(t) = c.title {
                opts.title = Some(t);
            }
            let tid = state.downloader.start_download(&clean_url, opts);
            task_ids.push(tid);
        }
        return Json(json!({
            "status": "started",
            "task_ids": task_ids,
            "task_id": task_ids[0]
        }))
        .into_response();
    }

    let task_id = state.downloader.start_download(&clean_url, req.options);
    Json(json!({ "status": "started", "task_id": task_id })).into_response()
}

async fn api_get_tasks(State(state): State<AppState>) -> Json<HashMap<String, Value>> {
    Json(state.downloader.get_all_tasks())
}

async fn api_cancel_task(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
) -> Json<Value> {
    state.downloader.cancel_download(&task_id);
    Json(json!({ "status": "cancelled" }))
}

async fn api_pause_task(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
) -> Response {
    if state.downloader.pause_download(&task_id) {
        Json(json!({ "status": "paused" })).into_response()
    } else {
        api_error(StatusCode::BAD_REQUEST, "Tidak dapat menjeda tugas unduhan.")
    }
}

async fn api_resume_task(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
) -> Response {
    if state.downloader.resume_download(&task_id) {
        Json(json!({ "status": "resumed" })).into_response()
    } else {
        api_error(StatusCode::BAD_REQUEST, "Tidak dapat melanjutkan tugas unduhan.")
    }
}

async fn api_recheck_disk(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
) -> Response {
    let (ok, msg) = state.downloader.recheck_disk_and_resume(&task_id);
    Json(json!({ "ok": ok, "message": msg })).into_response()
}

async fn api_dismiss_task(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
) -> Json<Value> {
    state.downloader.dismiss_task(&task_id);
    Json(json!({ "status": "dismissed" }))
}

async fn api_clear_tasks(State(state): State<AppState>) -> Json<Value> {
    let count = state.downloader.clear_inactive_tasks();
    Json(json!({ "status": "cleared", "count": count }))
}

async fn api_get_history(State(state): State<AppState>) -> Json<Vec<Value>> {
    Json(state.history.get_history())
}

async fn api_delete_history(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
    Query(q): Query<DeleteHistoryQuery>,
) -> Json<Value> {
    let (_, file_deleted) = state.history.delete_entry(&task_id, q.delete_file);
    Json(json!({ "status": "deleted", "file_deleted": file_deleted }))
}

async fn api_clear_history(
    State(state): State<AppState>,
    Query(q): Query<ClearHistoryQuery>,
) -> Json<Value> {
    let deleted_count = state.history.clear_all(q.delete_files);
    Json(json!({ "status": "cleared", "deleted_files_count": deleted_count }))
}

async fn api_get_settings(State(state): State<AppState>) -> Json<Value> {
    Json(json!(state.config.get_settings()))
}

async fn api_update_settings(
    State(state): State<AppState>,
    Json(patch): Json<SettingsPatch>,
) -> Response {
    if let Some(ref dd) = patch.download_dir {
        let trimmed = dd.trim();
        if is_unc_path(trimmed) || is_blocked_system_dir(Path::new(trimmed)) {
            return api_error(
                StatusCode::FORBIDDEN,
                "Download Directory tidak boleh mengarah ke folder sistem atau jaringan UNC.",
            );
        }
    }
    if let Some(ref cf) = patch.cookie_file {
        let trimmed = cf.trim();
        if !trimmed.is_empty() {
            let cf_path = Path::new(trimmed);
            let home_dir = dirs::home_dir().unwrap_or_else(|| state.config.app_dir.clone());
            let is_txt = cf_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("txt"))
                .unwrap_or(false);
            if is_unc_path(trimmed)
                || !is_txt
                || !is_path_within(cf_path, &[state.config.app_dir.clone(), home_dir])
            {
                return api_error(
                    StatusCode::FORBIDDEN,
                    "Path cookie_file harus berupa file .txt lokal yang valid.",
                );
            }
        }
    }
    let updated = state.config.update_settings(patch);
    Json(json!(updated)).into_response()
}

async fn api_cookies_status(State(state): State<AppState>) -> Json<Value> {
    let settings = state.config.get_settings();
    let cf_path = state.config.cookie_file_path();
    let has_file = cf_path.exists() && cf_path.is_file();
    let file_size = if has_file {
        fs::metadata(&cf_path).map(|m| m.len()).unwrap_or(0)
    } else {
        0
    };
    Json(json!({
        "cookie_source": settings.cookie_source,
        "cookie_browser": settings.cookie_browser,
        "has_cookie_file": has_file,
        "cookie_file_path": if has_file { cf_path.to_string_lossy().to_string() } else { String::new() },
        "cookie_file_size": file_size
    }))
}

async fn api_cookies_paste(
    State(state): State<AppState>,
    Json(req): Json<CookiePasteReq>,
) -> Response {
    let content = req.content.trim();
    if content.is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "Konten cookies kosong.");
    }
    let target_path = state.config.app_dir.join("cookies.txt");
    if let Err(e) = fs::write(&target_path, content) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal menyimpan cookies: {e}"));
    }
    state.config.update_settings(SettingsPatch {
        cookie_source: Some("file".to_string()),
        cookie_file: Some(target_path.to_string_lossy().to_string()),
        ..Default::default()
    });
    Json(json!({
        "status": "saved",
        "path": target_path.to_string_lossy(),
        "size": content.len()
    }))
    .into_response()
}

async fn api_cookies_delete(State(state): State<AppState>) -> Json<Value> {
    let target = state.config.app_dir.join("cookies.txt");
    let _ = fs::remove_file(target);
    state.config.update_settings(SettingsPatch {
        cookie_source: Some("none".to_string()),
        cookie_file: Some(String::new()),
        ..Default::default()
    });
    Json(json!({ "status": "cleared" }))
}

async fn api_open_folder(
    State(state): State<AppState>,
    Json(req): Json<PathActionReq>,
) -> Response {
    let dl_dir = PathBuf::from(state.config.get_settings().download_dir);
    let ext_dir = resolve_extension_dir(&state.config.app_dir);
    let allowed_roots = vec![dl_dir.clone(), state.config.app_dir.clone(), ext_dir];

    if let Some(ref fp) = req.filepath {
        if is_unc_path(fp) {
            return api_error(StatusCode::FORBIDDEN, "Path UNC tidak diizinkan.");
        }
        let target = PathBuf::from(fp);
        let in_allowed = is_path_within(&target, &allowed_roots);
        let in_hist = state.history.get_history().iter().any(|h| {
            h.get("filepath")
                .and_then(|v| v.as_str())
                .map(|p| p.eq_ignore_ascii_case(fp))
                .unwrap_or(false)
        });
        if !in_allowed && !in_hist {
            return api_error(
                StatusCode::FORBIDDEN,
                "Akses folder di luar direktori yang diizinkan ditolak.",
            );
        }
        if target.exists() {
            open_in_explorer_select(&target);
            return Json(json!({ "status": "ok" })).into_response();
        }
    }

    if let Some(ref dir) = req.directory {
        if is_unc_path(dir) {
            return api_error(StatusCode::FORBIDDEN, "Path UNC tidak diizinkan.");
        }
        let target = PathBuf::from(dir);
        if !is_path_within(&target, &allowed_roots) {
            return api_error(
                StatusCode::FORBIDDEN,
                "Akses folder di luar direktori yang diizinkan ditolak.",
            );
        }
        if target.exists() && target.is_dir() {
            open_dir_in_explorer(&target);
            return Json(json!({ "status": "ok" })).into_response();
        }
    }

    if dl_dir.exists() {
        open_dir_in_explorer(&dl_dir);
        return Json(json!({ "status": "ok" })).into_response();
    }
    api_error(StatusCode::NOT_FOUND, "File atau folder tidak ditemukan.")
}

fn clean_windows_path(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    resolved
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
}

fn open_in_explorer_select(target: &Path) {
    let norm = clean_windows_path(target);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // explorer.exe rejects "/select,C:\path with spaces" when the whole token is quoted.
        // raw_arg emits the exact required syntax: explorer.exe /select,"C:\path with spaces"
        let _ = StdCommand::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", norm.replace('"', "")))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = norm;
    }
}

fn open_dir_in_explorer(dir: &Path) {
    let norm = clean_windows_path(dir);
    #[cfg(windows)]
    {
        let _ = StdCommand::new("explorer.exe").arg(norm).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = norm;
    }
}

async fn api_open_file(
    State(state): State<AppState>,
    Json(req): Json<PathActionReq>,
) -> Response {
    let Some(fp) = req.filepath.filter(|s| !s.trim().is_empty()) else {
        return api_error(StatusCode::BAD_REQUEST, "Path file wajib diisi.");
    };
    if is_unc_path(&fp) {
        return api_error(StatusCode::FORBIDDEN, "Path jaringan UNC tidak diizinkan.");
    }
    let target = PathBuf::from(&fp);
    if is_blocked_executable_ext(&target) {
        return api_error(
            StatusCode::FORBIDDEN,
            "Eksekusi file program atau skrip tidak diizinkan.",
        );
    }

    let dl_dir = PathBuf::from(state.config.get_settings().download_dir);
    let in_dl = is_path_within(&target, &[dl_dir]);
    let in_hist = state.history.get_history().iter().any(|h| {
        h.get("filepath")
            .and_then(|v| v.as_str())
            .map(|p| p.eq_ignore_ascii_case(&fp))
            .unwrap_or(false)
    });
    if !in_dl && !in_hist {
        return api_error(
            StatusCode::FORBIDDEN,
            "Hanya file hasil unduhan di dalam Download Directory yang dapat dibuka.",
        );
    }
    if !target.exists() || !target.is_file() {
        return api_error(StatusCode::NOT_FOUND, "File tidak ditemukan di disk.");
    }

    #[cfg(windows)]
    {
        let _ = StdCommand::new("explorer.exe").arg(&target).spawn();
    }
    Json(json!({ "status": "ok" })).into_response()
}

async fn api_extension_info(State(state): State<AppState>) -> Json<Value> {
    let ext_dir = resolve_extension_dir(&state.config.app_dir);
    let exists = ext_dir.exists() && ext_dir.join("manifest.json").exists();
    Json(json!({
        "path": ext_dir.to_string_lossy(),
        "exists": exists,
        "version": "1.0",
        "install_url": "chrome://extensions"
    }))
}

async fn api_extension_open(State(state): State<AppState>) -> Response {
    let ext_dir = resolve_extension_dir(&state.config.app_dir);
    if !ext_dir.exists() {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("Folder ekstensi tidak ditemukan: {}", ext_dir.display()),
        );
    }
    let _ = StdCommand::new("explorer.exe").arg(&ext_dir).spawn();
    Json(json!({ "status": "ok", "path": ext_dir.to_string_lossy() })).into_response()
}

async fn api_get_current_user(State(state): State<AppState>) -> Json<Value> {
    let settings = state.config.get_settings();
    let users = state.config.get_users_registry();
    let registered = settings
        .user_profile
        .as_ref()
        .map(|p| !p.username.is_empty() && !p.is_guest)
        .unwrap_or(false);
    Json(json!({
        "registered": registered,
        "profile": settings.user_profile,
        "total_users_count": users.len()
    }))
}

async fn api_register_user(
    State(state): State<AppState>,
    Json(req): Json<UserRegisterReq>,
) -> Response {
    if req.username.trim().is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "Username / nama wajib diisi.");
    }
    let profile = state
        .config
        .register_user(&req.username, req.role, req.contact);
    let sync_prof = profile.clone();
    tokio::spawn(async move {
        sync_user_to_cloud(sync_prof).await;
    });
    let total = state.config.get_users_registry().len();
    Json(json!({
        "status": "ok",
        "profile": profile,
        "total_users": total
    }))
    .into_response()
}

async fn api_admin_users(State(state): State<AppState>) -> Json<Value> {
    let users = state.config.get_users_registry();
    let history = state.history.get_history();
    let settings = state.config.get_settings();
    Json(json!({
        "total_users": users.len(),
        "users": users,
        "current_user": settings.user_profile,
        "total_downloads": history.len(),
        "app_version": "v2.0-rust"
    }))
}

async fn api_check_update() -> Json<Value> {
    let cfg = fetch_cloud_config().await;
    let current_version = "2.0";
    let latest_version = cfg
        .get("latest_version")
        .and_then(|e| e.value.clone())
        .unwrap_or_else(|| current_version.to_string());
    let min_version = cfg
        .get("min_version")
        .and_then(|e| e.value.clone())
        .unwrap_or_else(|| "1.0".to_string());
    let download_url = cfg
        .get("download_url")
        .and_then(|e| e.value.clone())
        .unwrap_or_else(|| "https://github.com/EmFaisal-code/Studio-Download/releases".to_string());
    let update_message = cfg
        .get("update_message")
        .and_then(|e| e.value.clone())
        .unwrap_or_default();
    let announcement = cfg
        .get("announcement")
        .filter(|e| e.enabled)
        .and_then(|e| e.value.clone())
        .unwrap_or_default();
    let maintenance_mode = cfg
        .get("maintenance_mode")
        .map(|e| e.enabled)
        .unwrap_or(false);

    let has_update = parse_version(&latest_version) > parse_version(current_version);
    let force_update = parse_version(&min_version) > parse_version(current_version);

    Json(json!({
        "current_version": current_version,
        "latest_version": latest_version,
        "min_version": min_version,
        "has_update": has_update,
        "force_update": force_update,
        "update_message": update_message,
        "download_url": download_url,
        "announcement": announcement,
        "maintenance_mode": maintenance_mode
    }))
}

async fn api_update_ytdlp(State(state): State<AppState>) -> Response {
    match update_ytdlp_sidecar(&state.config).await {
        Ok(output) => Json(json!({ "status": "updated", "output": output })).into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversion_guard::ConversionGuard;
    use axum::body::Body;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn make_test_router() -> (Router, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = ConfigStore::new(tmp.path().to_path_buf());
        let hist = HistoryStore::new(tmp.path().to_path_buf(), cfg.clone());
        let guard = ConversionGuard::new(tmp.path().to_path_buf());
        let dl = DownloadManager::new(cfg.clone(), hist.clone(), guard);
        let state = AppState {
            config: cfg,
            history: hist,
            downloader: dl,
            frontend_dir: tmp.path().to_path_buf(),
            on_focus_window: None,
        };
        (build_router(state), tmp)
    }

    #[tokio::test]
    async fn blocks_malicious_origin_and_dns_rebinding() {
        let (app, _tmp) = make_test_router();

        // Cross-origin attacker rejected
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .header("origin", "https://evil.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        assert!(resp.headers().get("access-control-allow-origin").is_none());

        // DNS rebinding rejected
        let resp2 = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .header("host", "evil.rebind.example:8080")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp2.status(), StatusCode::FORBIDDEN);

        // Localhost and Chrome extension allowed
        let ext_origin = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let resp3 = app
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .header("origin", ext_origin)
                    .header("sec-fetch-site", "cross-site")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp3.status(), StatusCode::OK);
        assert_eq!(
            resp3.headers().get("access-control-allow-origin").unwrap(),
            ext_origin
        );
    }

    #[tokio::test]
    async fn blocks_open_file_rce_and_ssrf_and_startup_custom_dir() {
        let (app, _tmp) = make_test_router();

        // Block calc.exe
        let r_exe = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/open-file")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"filepath":"C:\\Windows\\System32\\calc.exe"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r_exe.status(), StatusCode::FORBIDDEN);

        // Block SSRF metadata URL
        let r_ssrf = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/parse")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"url":"http://169.254.169.254/latest/meta-data/"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r_ssrf.status(), StatusCode::BAD_REQUEST);
        let body = r_ssrf.into_body().collect().await.unwrap().to_bytes();
        assert!(String::from_utf8_lossy(&body).contains("URL_BLOCKED"));

        // Block Startup custom_dir
        let r_dl = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/download")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"url":"https://www.youtube.com/watch?v=ezHy4WDS4Iw","custom_dir":"C:\\Users\\victim\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r_dl.status(), StatusCode::FORBIDDEN);

        // Block SSRF via options.direct_url even when main url is public
        let r_direct_ssrf = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/download")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"url":"https://www.tiktok.com/@user/video/123","is_photo":true,"direct_url":"http://169.254.169.254/latest/meta-data/"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r_direct_ssrf.status(), StatusCode::BAD_REQUEST);
        let dbody = r_direct_ssrf.into_body().collect().await.unwrap().to_bytes();
        assert!(String::from_utf8_lossy(&dbody).contains("URL_BLOCKED"));
    }
}
