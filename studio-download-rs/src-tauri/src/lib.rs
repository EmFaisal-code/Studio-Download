pub mod config;
pub mod conversion_guard;
pub mod downloader;
pub mod history;
pub mod parser;
pub mod security;
pub mod server;
pub mod updater;

use crate::config::{resolve_app_dir, resolve_frontend_dir, ConfigStore};
use crate::conversion_guard::ConversionGuard;
use crate::downloader::DownloadManager;
use crate::history::HistoryStore;
use crate::server::{build_router, AppState, FocusWindowFn};
use crate::updater::{ExitAppFn, UpdateManager};
use std::net::TcpListener;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};
use url::Url;

pub fn find_available_port(start_port: u16) -> u16 {
    for port in start_port..=start_port.saturating_add(20) {
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    start_port
}

pub fn create_backend_state(
    on_focus_window: Option<FocusWindowFn>,
    on_exit_app: Option<ExitAppFn>,
) -> AppState {
    let app_dir = resolve_app_dir();
    let frontend_dir = resolve_frontend_dir(&app_dir);
    let config = ConfigStore::new(app_dir.clone());
    let history = HistoryStore::new(app_dir.clone(), config.clone());
    let guard = ConversionGuard::new(app_dir, config.clone());
    let downloader = DownloadManager::new(config.clone(), history.clone(), guard);
    let updater = UpdateManager::new();
    AppState {
        config,
        history,
        downloader,
        updater,
        frontend_dir,
        on_focus_window,
        on_exit_app,
    }
}

pub async fn run_headless_server() {
    let state = create_backend_state(None, None);
    state.downloader.spawn_guard_watcher();
    let start_port = state.config.get_settings().port;
    let port = find_available_port(start_port);
    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("failed to bind Axum server");
    println!("[Studio Download Rust] Axum server listening on http://{addr}");
    axum::serve(listener, build_router(state))
        .await
        .expect("Axum server exited unexpectedly");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run_tauri_app() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            let focus_cb: FocusWindowFn = Arc::new(move || {
                if let Some(win) = handle.get_webview_window("main") {
                    let _ = win.unminimize();
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            });

            let exit_handle = app.handle().clone();
            let exit_cb: ExitAppFn = Arc::new(move || {
                exit_handle.exit(0);
            });

            let state = create_backend_state(Some(focus_cb), Some(exit_cb));
            let start_port = state.config.get_settings().port;
            let port = find_available_port(start_port);
            let server_url = format!("http://127.0.0.1:{port}");

            // Spawn embedded Axum HTTP + WebSocket server + Disk Conversion Guard watcher
            let server_state = state.clone();
            tauri::async_runtime::spawn(async move {
                server_state.downloader.spawn_guard_watcher();
                let addr = format!("127.0.0.1:{port}");
                if let Ok(listener) = tokio::net::TcpListener::bind(&addr).await {
                    let _ = axum::serve(listener, build_router(server_state)).await;
                }
            });

            // Navigate main Tauri v2 WebView2 window to local Axum server
            if let Some(win) = app.get_webview_window("main") {
                if let Ok(parsed) = Url::parse(&server_url) {
                    let _ = win.navigate(parsed);
                }
            }

            // Native System Tray (Show / Quit)
            let show_i = MenuItem::with_id(app, "show", "Buka Studio Download", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Keluar (Quit)", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Studio Download (Rust Engine)")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(win) = tray.app_handle().get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app);

            Ok(())
        })
        .on_window_event(|window, event| {
            // Hide to system tray on close instead of terminating active downloads
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Studio Download Tauri v2 application");
}
