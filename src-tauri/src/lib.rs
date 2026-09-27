mod commands;
mod network;
pub mod torrent;

use std::sync::Arc;
use commands::AppState;
use torrent::engine::TorrentEngine;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::init();

    let engine = Arc::new(TorrentEngine::new());
    let app_state = AppState { engine };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::parse_torrent_file,
            commands::add_torrent,
            commands::add_magnet_link,
            commands::get_torrents,
            commands::pause_torrent,
            commands::resume_torrent,
            commands::remove_torrent,
            commands::update_torrent_files,
            commands::get_interfaces,
            commands::toggle_interface,
            commands::refresh_interfaces,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
