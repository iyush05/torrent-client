use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;

use crate::network::interfaces::NetInterface;
use crate::torrent::engine::{TorrentEngine, TorrentInfo};
use crate::torrent::torrent_file::{TorrentMetainfo, TorrentFileEntry};

/// App state holding the torrent engine
pub struct AppState {
    pub engine: Arc<TorrentEngine>,
}

#[derive(Debug, Serialize)]
pub struct ParsedTorrentInfo {
    pub name: String,
    pub total_size: u64,
    pub files: Vec<TorrentFileEntry>,
}

/// Response wrapper for consistent API responses
#[derive(Debug, Serialize, Deserialize)]
pub struct ApiResponse<T: Serialize> {
    pub success: bool,
    pub data: Option<T>,
    pub error: Option<String>,
}

impl<T: Serialize> ApiResponse<T> {
    pub fn ok(data: T) -> Self {
        ApiResponse {
            success: true,
            data: Some(data),
            error: None,
        }
    }

    pub fn err(msg: String) -> Self {
        ApiResponse {
            success: false,
            data: None,
            error: Some(msg),
        }
    }
}

/// Parse a torrent file without adding it
#[tauri::command]
pub async fn parse_torrent_file(
    file_path: String,
) -> Result<ApiResponse<ParsedTorrentInfo>, String> {
    let data = std::fs::read(&file_path).map_err(|e| e.to_string())?;
    match crate::torrent::torrent_file::parse_torrent(&data) {
        Ok(metainfo) => {
            let total_size = metainfo.files.iter().map(|f| f.length).sum();
            Ok(ApiResponse::ok(ParsedTorrentInfo {
                name: metainfo.name,
                total_size,
                files: metainfo.files.clone(),
            }))
        }
        Err(e) => Ok(ApiResponse::err(e.to_string())),
    }
}

/// Add a torrent from a file path
#[tauri::command]
pub async fn add_torrent(
    file_path: String,
    download_dir: Option<String>,
    selected_files: Option<Vec<String>>,
    state: State<'_, AppState>,
) -> Result<ApiResponse<String>, String> {
    match state.engine.add_torrent_file(&file_path, download_dir, selected_files).await {
        Ok(id) => Ok(ApiResponse::ok(id)),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

/// Add a torrent from a magnet URI
#[tauri::command]
pub async fn add_magnet_link(
    magnet_uri: String,
    download_dir: Option<String>,
    state: State<'_, AppState>,
) -> Result<ApiResponse<String>, String> {
    match state.engine.add_magnet_link(&magnet_uri, download_dir).await {
        Ok(id) => Ok(ApiResponse::ok(id)),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

/// Get list of all torrents
#[tauri::command]
pub fn get_torrents(state: State<'_, AppState>) -> ApiResponse<Vec<TorrentInfo>> {
    let torrents = state.engine.get_all_torrents();
    ApiResponse::ok(torrents)
}

/// Pause a torrent
#[tauri::command]
pub async fn pause_torrent(id: String, state: State<'_, AppState>) -> Result<ApiResponse<()>, String> {
    match state.engine.pause_torrent(&id) {
        Ok(_) => Ok(ApiResponse::ok(())),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

/// Resume a torrent
#[tauri::command]
pub async fn resume_torrent(id: String, state: State<'_, AppState>) -> Result<ApiResponse<()>, String> {
    match state.engine.resume_torrent(&id) {
        Ok(_) => Ok(ApiResponse::ok(())),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

/// Remove a torrent
#[tauri::command]
pub async fn remove_torrent(
    id: String,
    delete_files: bool,
    state: State<'_, AppState>,
) -> Result<ApiResponse<()>, String> {
    match state.engine.remove_torrent(&id, delete_files) {
        Ok(_) => Ok(ApiResponse::ok(())),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

/// Update selected files for a torrent
#[tauri::command]
pub async fn update_torrent_files(
    id: String,
    selected_files: Vec<String>,
    state: State<'_, AppState>,
) -> Result<ApiResponse<()>, String> {
    match state.engine.update_torrent_files(&id, selected_files) {
        Ok(_) => Ok(ApiResponse::ok(())),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

/// Get network interfaces
#[tauri::command]
pub fn get_interfaces(state: State<'_, AppState>) -> ApiResponse<Vec<NetInterface>> {
    let interfaces = state.engine.get_interfaces();
    ApiResponse::ok(interfaces)
}

/// Toggle a network interface
#[tauri::command]
pub fn toggle_interface(
    name: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> ApiResponse<()> {
    state.engine.set_interface_enabled(&name, enabled);
    ApiResponse::ok(())
}

/// Refresh network interfaces
#[tauri::command]
pub fn refresh_interfaces(state: State<'_, AppState>) -> ApiResponse<Vec<NetInterface>> {
    state.engine.refresh_interfaces();
    let interfaces = state.engine.get_interfaces();
    ApiResponse::ok(interfaces)
}
