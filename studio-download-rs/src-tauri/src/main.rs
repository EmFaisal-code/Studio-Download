#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--server-only" || a == "--headless") {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(studio_download_rs_lib::run_headless_server());
    } else {
        studio_download_rs_lib::run_tauri_app();
    }
}
