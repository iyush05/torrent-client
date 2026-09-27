use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::peer::{run_peer, PeerCommand, PeerEvent};
use super::piece::PieceManager;
use super::protocol::PeerInfo;
use super::torrent_file::{self, TorrentMetainfo};
use super::tracker::{self, AnnounceParams, TrackerEvent};
use super::disk_cache::{DiskCache, WriteRequest};
use super::dht::DhtService;
use super::lpd::run_lpd;
use crate::network::interfaces::InterfaceManager;

/// Status of a torrent download
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum TorrentStatus {
    Queued,
    Checking,
    Downloading,
    Seeding,
    Paused,
    Error(String),
    Complete,
}

/// High-level torrent info for the UI
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TorrentInfo {
    pub id: String,
    pub name: String,
    pub status: TorrentStatus,
    pub total_size: u64,
    pub downloaded: u64,
    pub uploaded: u64,
    pub progress: f64,
    pub download_speed: f64,
    pub upload_speed: f64,
    pub peers_connected: u32,
    pub peers_total: u32,
    pub total_pieces: u32,
    pub completed_pieces: u32,
    pub download_dir: String,
    pub added_at: String,
    pub info_hash: String,
    pub piece_length: u64,
    pub files: Vec<crate::torrent::torrent_file::TorrentFileEntry>,
    pub trackers: Vec<String>,
    pub seeders: u32,
    pub leechers: u32,
    pub speeds_by_iface: HashMap<String, f64>,
    pub selected_files: Option<Vec<String>>,
}

/// The main torrent engine managing all downloads
pub struct TorrentEngine {
    torrents: Arc<RwLock<HashMap<String, TorrentState>>>,
    interface_manager: Arc<RwLock<InterfaceManager>>,
    peer_id: [u8; 20],
    default_download_dir: PathBuf,
}

struct TorrentState {
    id: String,
    metainfo: TorrentMetainfo,
    status: TorrentStatus,
    piece_manager: Arc<RwLock<PieceManager>>,
    disk_cache: Arc<DiskCache>,
    download_dir: PathBuf,
    peer_bitfields: HashMap<SocketAddr, Vec<u8>>,
    peer_commands: HashMap<SocketAddr, mpsc::UnboundedSender<PeerCommand>>,
    connected_peers: HashSet<SocketAddr>,
    unchoked_peers: HashSet<SocketAddr>,
    known_peers: Vec<PeerInfo>,
    downloaded_bytes: u64,
    uploaded_bytes: u64,
    download_speed: f64,
    last_speed_bytes: u64,
    added_at: chrono::DateTime<chrono::Utc>,
    peer_ut_metadata: HashMap<SocketAddr, u8>,
    metadata_buffer: HashMap<u32, Vec<u8>>,
    metadata_total_size: Option<u32>,
    cancel_token: tokio_util::sync::CancellationToken,
    seeders: u32,
    leechers: u32,
    last_speed_bytes_by_iface: HashMap<String, u64>,
    speeds_by_iface: HashMap<String, f64>,
    peer_interfaces: HashMap<SocketAddr, String>,
}

impl TorrentEngine {
    pub fn new() -> Self {
        // Generate a unique peer ID: -HT0100- followed by random bytes
        let mut peer_id = [0u8; 20];
        peer_id[0..8].copy_from_slice(b"-TR2940-");
        for byte in &mut peer_id[8..20] {
            *byte = rand::random();
        }

        let download_dir = directories::UserDirs::new()
            .and_then(|dirs| dirs.download_dir().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));

        TorrentEngine {
            torrents: Arc::new(RwLock::new(HashMap::new())),
            interface_manager: Arc::new(RwLock::new(InterfaceManager::new())),
            peer_id,
            default_download_dir: download_dir,
        }
    }

    /// Add a torrent from a .torrent file
    pub async fn add_torrent_file(
        &self,
        file_path: &str,
        download_dir: Option<String>,
        selected_files: Option<Vec<String>>,
    ) -> Result<String, String> {
        log::info!("Adding torrent file: {}", file_path);
        let data = tokio::fs::read(file_path)
            .await
            .map_err(|e| format!("Failed to read torrent file: {}", e))?;

        let metainfo = torrent_file::parse_torrent(&data)?;
        self.add_torrent_from_metainfo(metainfo, download_dir, selected_files).await
    }

    /// Add a torrent from a magnet URI
    pub async fn add_magnet_link(
        &self,
        magnet_uri: &str,
        download_dir: Option<String>,
    ) -> Result<String, String> {
        if !magnet_uri.starts_with("magnet:?") {
            return Err("Invalid magnet URI".into());
        }

        let mut info_hash = None;
        let mut name = String::from("Unknown (Metadata Pending)");
        let mut trackers = Vec::new();

        let query = magnet_uri.trim_start_matches("magnet:?");
        for pair in query.split('&') {
            if let Some(stripped) = pair.strip_prefix("xt=urn:btih:") {
                // Parse hex info_hash
                if stripped.len() == 40 {
                    if let Ok(bytes) = hex::decode(stripped) {
                        let mut arr = [0u8; 20];
                        arr.copy_from_slice(&bytes);
                        info_hash = Some(arr);
                    }
                }
            } else if let Some(stripped) = pair.strip_prefix("dn=") {
                name = urlencoding::decode(stripped).unwrap_or(std::borrow::Cow::Borrowed("Unknown")).to_string();
            } else if let Some(stripped) = pair.strip_prefix("tr=") {
                let tracker = urlencoding::decode(stripped).unwrap_or(std::borrow::Cow::Borrowed("")).to_string();
                if !tracker.is_empty() {
                    trackers.push(tracker);
                }
            }
        }

        let info_hash = info_hash.ok_or("Magnet link missing info_hash")?;

        let mut announce_list = Vec::new();
        if !trackers.is_empty() {
            for tracker in &trackers {
                announce_list.push(vec![tracker.clone()]);
            }
        }

        // Create a placeholder metainfo
        let metainfo = TorrentMetainfo {
            announce: trackers.first().cloned().unwrap_or_default(),
            announce_list,
            name,
            piece_length: super::protocol::BLOCK_SIZE as u64, // Placeholder
            pieces: Vec::new(),
            files: Vec::new(),
            total_size: 0,
            info_hash,
        };

        self.add_torrent_from_metainfo(metainfo, download_dir, None).await
    }

    /// Internal: add a torrent from parsed metainfo
    async fn add_torrent_from_metainfo(
        &self,
        metainfo: TorrentMetainfo,
        download_dir: Option<String>,
        selected_files: Option<Vec<String>>,
    ) -> Result<String, String> {
        let id = Uuid::new_v4().to_string();
        let dl_dir = download_dir
            .map(PathBuf::from)
            .unwrap_or_else(|| self.default_download_dir.clone());

        let mut pm = PieceManager::new(metainfo.clone(), dl_dir.clone());
        if let Some(files) = selected_files {
            pm.set_selected_files(&files);
        }
        let piece_manager = Arc::new(RwLock::new(pm));

        let cancel_token = tokio_util::sync::CancellationToken::new();

        let disk_cache = Arc::new(DiskCache::new(64)); // 64MB cache per torrent

        let state = TorrentState {
            id: id.clone(),
            metainfo: metainfo.clone(),
            status: TorrentStatus::Queued,
            piece_manager,
            disk_cache,
            download_dir: dl_dir,
            peer_bitfields: HashMap::new(),
            peer_commands: HashMap::new(),
            connected_peers: HashSet::new(),
            unchoked_peers: HashSet::new(),
            known_peers: Vec::new(),
            downloaded_bytes: 0,
            uploaded_bytes: 0,
            download_speed: 0.0,
            last_speed_bytes: 0,
            added_at: chrono::Utc::now(),
            peer_ut_metadata: HashMap::new(),
            metadata_buffer: HashMap::new(),
            metadata_total_size: None,
            cancel_token: cancel_token.clone(),
            seeders: 0,
            leechers: 0,
            last_speed_bytes_by_iface: HashMap::new(),
            speeds_by_iface: HashMap::new(),
            peer_interfaces: HashMap::new(),
        };

        self.torrents.write().insert(id.clone(), state);

        // Start the download process in a background task
        let torrents = self.torrents.clone();
        let interface_manager = self.interface_manager.clone();
        let peer_id = self.peer_id;
        let id_clone = id.clone();

        tokio::spawn(async move {
            run_torrent_download(id_clone, torrents, interface_manager, peer_id, cancel_token).await;
        });

        Ok(id)
    }

    /// Get info about all torrents
    pub fn get_all_torrents(&self) -> Vec<TorrentInfo> {
        let torrents = self.torrents.read();
        torrents
            .values()
            .map(|state| {
                let pm = state.piece_manager.read();
                let info_hash_hex = hex::encode(&state.metainfo.info_hash[..]);

                TorrentInfo {
                    id: state.id.clone(),
                    name: state.metainfo.name.clone(),
                    status: state.status.clone(),
                    total_size: state.metainfo.total_size,
                    downloaded: state.downloaded_bytes,
                    uploaded: state.uploaded_bytes,
                    progress: if pm.total_pieces > 0 {
                        (pm.completed_pieces.len() as f64 / pm.total_pieces as f64) * 100.0
                    } else {
                        0.0
                    },
                    download_speed: state.download_speed,
                    upload_speed: 0.0,
                    peers_connected: state.connected_peers.len() as u32,
                    peers_total: state.known_peers.len() as u32,
                    total_pieces: pm.total_pieces,
                    completed_pieces: pm.completed_pieces.len() as u32,
                    download_dir: state.download_dir.to_string_lossy().to_string(),
                    added_at: state.added_at.to_rfc3339(),
                    info_hash: info_hash_hex,
                    piece_length: state.metainfo.piece_length,
                    files: state.metainfo.files.clone(),
                    selected_files: pm.selected_files.clone(),
                    trackers: if state.metainfo.announce_list.is_empty() {
                        if state.metainfo.announce.is_empty() {
                            Vec::new()
                        } else {
                            vec![state.metainfo.announce.clone()]
                        }
                    } else {
                        state.metainfo.announce_list.iter().filter_map(|l| l.first().cloned()).collect()
                    },
                    seeders: state.seeders,
                    leechers: state.leechers,
                    speeds_by_iface: {
                        let im = self.interface_manager.read();
                        let all_ifaces = im.get_interfaces();
                        let mut type_speeds: HashMap<String, f64> = HashMap::new();
                        for (iface_name, speed) in &state.speeds_by_iface {
                            let iface_type = all_ifaces.iter()
                                .find(|i| i.name == *iface_name)
                                .map(|i| i.interface_type.to_string())
                                .unwrap_or_else(|| {
                                    // For "default" or "unknown", try to resolve to the primary interface type
                                    all_ifaces.iter()
                                        .find(|i| i.interface_type.to_string() == "WiFi" || i.interface_type.to_string() == "Ethernet")
                                        .map(|i| i.interface_type.to_string())
                                        .unwrap_or_else(|| "Other".to_string())
                                });
                            *type_speeds.entry(iface_type).or_insert(0.0) += speed;
                        }
                        type_speeds
                    },
                }
            })
            .collect()
    }

    /// Pause a torrent
    pub fn pause_torrent(&self, id: &str) -> Result<(), String> {
        let mut torrents = self.torrents.write();
        let state = torrents.get_mut(id).ok_or("Torrent not found")?;
        state.status = TorrentStatus::Paused;
        state.cancel_token.cancel();
        // Disconnect all peers
        for (_, cmd_tx) in state.peer_commands.drain() {
            let _ = cmd_tx.send(PeerCommand::Disconnect);
        }
        state.connected_peers.clear();
        Ok(())
    }

    /// Resume a paused torrent
    pub fn resume_torrent(&self, id: &str) -> Result<(), String> {
        let mut torrents = self.torrents.write();
        let state = torrents.get_mut(id).ok_or("Torrent not found")?;
        if state.status != TorrentStatus::Paused {
            return Err("Torrent is not paused".into());
        }
        state.status = TorrentStatus::Queued;

        let new_cancel_token = tokio_util::sync::CancellationToken::new();
        state.cancel_token = new_cancel_token.clone();
        let id = id.to_string();
        let torrents_arc = self.torrents.clone();
        let interface_manager = self.interface_manager.clone();
        let peer_id = self.peer_id;

        tokio::spawn(async move {
            run_torrent_download(id, torrents_arc, interface_manager, peer_id, new_cancel_token)
                .await;
        });

        Ok(())
    }

    /// Remove a torrent
    pub fn remove_torrent(&self, id: &str, delete_files: bool) -> Result<(), String> {
        let mut torrents = self.torrents.write();
        if let Some(state) = torrents.remove(id) {
            state.cancel_token.cancel();
            for (_, cmd_tx) in &state.peer_commands {
                let _ = cmd_tx.send(PeerCommand::Disconnect);
            }
            if delete_files {
                let path = state.download_dir.join(&state.metainfo.name);
                let _ = std::fs::remove_dir_all(&path);
                let _ = std::fs::remove_file(&path);
            }
        }
        Ok(())
    }
    /// Update selected files for a torrent
    pub fn update_torrent_files(&self, id: &str, selected_files: Vec<String>) -> Result<(), String> {
        let torrents = self.torrents.read();
        if let Some(state) = torrents.get(id) {
            let mut pm = state.piece_manager.write();
            pm.set_selected_files(&selected_files);
            Ok(())
        } else {
            Err("Torrent not found".into())
        }
    }

    /// Get network interfaces
    pub fn get_interfaces(&self) -> Vec<crate::network::interfaces::NetInterface> {
        self.interface_manager.read().get_interfaces()
    }

    /// Toggle a network interface
    pub fn set_interface_enabled(&self, name: &str, enabled: bool) {
        self.interface_manager
            .read()
            .set_interface_enabled(name, enabled);
    }

    /// Refresh interfaces
    pub fn refresh_interfaces(&self) {
        self.interface_manager.write().refresh_interfaces();
    }
}

/// The main download loop for a single torrent
async fn run_torrent_download(
    torrent_id: String,
    torrents: Arc<RwLock<HashMap<String, TorrentState>>>,
    interface_manager: Arc<RwLock<InterfaceManager>>,
    peer_id: [u8; 20],
    cancel_token: tokio_util::sync::CancellationToken,
) {
    let (peer_event_tx, peer_event_rx) = mpsc::unbounded_channel::<PeerEvent>();

    // Start DHT and LPD services for peer discovery
    let dht = DhtService::new();
    let peer_event_tx_clone = peer_event_tx.clone();
    
    // Create a channel for DHT and LPD to send peers
    let (discovery_tx, mut discovery_rx) = mpsc::unbounded_channel();
    
    let torrents_dht = torrents.clone();
    let torrent_id_dht = torrent_id.clone();
    
    tokio::spawn(async move {
        // Run LPD
        let lpd_tx = discovery_tx.clone();
        let torrents_lpd = torrents_dht.clone();
        let id_lpd = torrent_id_dht.clone();
        
        tokio::spawn(async move {
            let info_hash = {
                let t = torrents_lpd.read();
                if let Some(state) = t.get(&id_lpd) {
                    state.metainfo.info_hash
                } else {
                    return;
                }
            };
            // 6881 is a placeholder port, we'd use the actual listening port
            run_lpd(vec![(info_hash, 6881)], lpd_tx).await;
        });

        // Start DHT
        if let Some(dht_handle) = dht.start(discovery_tx).await {
            let info_hash = {
                let t = torrents_dht.read();
                if let Some(state) = t.get(&torrent_id_dht) {
                    state.metainfo.info_hash
                } else {
                    return;
                }
            };
            
            // Periodically lookup peers via DHT
            loop {
                let peers: Vec<PeerInfo> = dht_handle.get_peers(&info_hash).await;
                if !peers.is_empty() {
                    let _ = peer_event_tx_clone.send(PeerEvent::PeersDiscovered(peers));
                }
                tokio::time::sleep(tokio::time::Duration::from_secs(60)).await;
            }
        }
    });

    let peer_event_tx_clone2 = peer_event_tx.clone();
    tokio::spawn(async move {
        while let Some((_hash, peer)) = discovery_rx.recv().await {
            let _ = peer_event_tx_clone2.send(PeerEvent::PeersDiscovered(vec![peer]));
        }
    });
    // Get torrent metainfo
    let (metainfo, info_hash) = {
        let t = torrents.read();
        let state = match t.get(&torrent_id) {
            Some(s) => s,
            None => return,
        };
        (state.metainfo.clone(), state.metainfo.info_hash)
    };

    // Update status
    {
        let mut t = torrents.write();
        if let Some(state) = t.get_mut(&torrent_id) {
            state.status = TorrentStatus::Downloading;
        }
    }

    // Announce to tracker
    let all_trackers = {
        let mut trackers = vec![metainfo.announce.clone()];
        for tier in &metainfo.announce_list {
            for url in tier {
                if !trackers.contains(url) {
                    trackers.push(url.clone());
                }
            }
        }
        trackers.into_iter().filter(|u| !u.is_empty()).collect::<Vec<_>>()
    };

    let params = AnnounceParams {
        info_hash,
        peer_id,
        port: 6881,
        uploaded: 0,
        downloaded: 0,
        left: if metainfo.total_size == 0 { 16384 } else { metainfo.total_size },
        event: TrackerEvent::Started,
    };

    // Store known peers initially
    {
        let mut t = torrents.write();
        if let Some(state) = t.get_mut(&torrent_id) {
            state.known_peers = Vec::new();
        }
    }

    let (tracker_tx, mut tracker_rx) = mpsc::unbounded_channel::<tracker::TrackerResponse>();
    
    for tracker_url in all_trackers {
        let params = params.clone();
        let tx = tracker_tx.clone();
        tokio::spawn(async move {
            let result = if tracker_url.starts_with("udp://") {
                tracker::udp_announce(&tracker_url, &params).await
            } else if tracker_url.starts_with("http") {
                tracker::http_announce(&tracker_url, &params).await
            } else {
                return;
            };

            match result {
                Ok(response) => {
                    log::info!("Tracker {} returned {} peers", tracker_url, response.peers.len());
                    let _ = tx.send(response);
                }
                Err(e) => {
                    log::warn!("Tracker {} failed: {}", tracker_url, e);
                }
            }
        });
    }

    // Create event channel
    let event_tx = peer_event_tx.clone();
    let mut event_rx = peer_event_rx;

    let torrent_id_clone = torrent_id.clone();
    let cancel_token_clone = cancel_token.clone();
    let event_tx_spawn = event_tx.clone();
    let interface_manager_spawn = interface_manager.clone();
    let torrents_spawn = torrents.clone();
    let info_hash = params.info_hash;
    let peer_id = params.peer_id;
    
    // Process incoming peers from trackers asynchronously
    tokio::spawn(async move {
        let mut all_seen = HashSet::new();
        while let Some(response) = tracker_rx.recv().await {
            if cancel_token_clone.is_cancelled() {
                break;
            }
            let mut new_peers = Vec::new();
            for p in response.peers {
                if all_seen.insert(p.addr) {
                    new_peers.push(p);
                }
            }
            
            if new_peers.is_empty() {
                continue;
            }
            
            {
                let mut t = torrents_spawn.write();
                if let Some(state) = t.get_mut(&torrent_id_clone) {
                    state.known_peers.extend(new_peers.clone());
                    if let Some(s) = response.seeders {
                        state.seeders = s;
                    }
                    if let Some(l) = response.leechers {
                        state.leechers = l;
                    }
                }
            }
            
            for peer in new_peers {
                let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<PeerCommand>();
                let bind_addr = interface_manager_spawn.read().next_bind_address();
                let iface_name = bind_addr
                    .map(|a| {
                        interface_manager_spawn
                            .read()
                            .interface_for_ip(&a.ip().to_string())
                            .unwrap_or_else(|| "unknown".to_string())
                    })
                    .unwrap_or_else(|| "default".to_string());
                
                {
                    let mut t = torrents_spawn.write();
                    if let Some(state) = t.get_mut(&torrent_id_clone) {
                        state.peer_commands.insert(peer.addr, cmd_tx);
                        state.peer_interfaces.insert(peer.addr, iface_name.clone());
                    }
                }
                
                let evt_tx = event_tx_spawn.clone();
                let addr = peer.addr;
                let iface_name_clone = iface_name.clone();
                
                tokio::spawn(async move {
                    run_peer(
                        addr,
                        info_hash,
                        peer_id,
                        bind_addr,
                        iface_name_clone,
                        evt_tx,
                        cmd_rx,
                    )
                    .await;
                });
            }
        }
    });

    // Speed tracking
    let mut speed_timer = tokio::time::interval(std::time::Duration::from_secs(1));
    let mut bytes_this_second: u64 = 0;

    // Main event loop
    loop {
        if cancel_token.is_cancelled() {
            return;
        }

        tokio::select! {
            _ = cancel_token.cancelled() => {
                return;
            }
            _ = speed_timer.tick() => {
                let mut t = torrents.write();
                if let Some(state) = t.get_mut(&torrent_id) {
                    state.download_speed = bytes_this_second as f64;
                    bytes_this_second = 0;
                    
                    state.speeds_by_iface.clear();
                    for (iface, bytes) in &state.last_speed_bytes_by_iface {
                        state.speeds_by_iface.insert(iface.clone(), *bytes as f64);
                    }
                    state.last_speed_bytes_by_iface.clear();

                    // Check completion
                    let pm = state.piece_manager.read();
                    if pm.is_complete() {
                        drop(pm);
                        state.status = TorrentStatus::Complete;
                        log::info!("Torrent {} complete!", state.metainfo.name);
                        return;
                    }
                }
            }
            event = event_rx.recv() => {
                match event {
                    Some(PeerEvent::Connected { addr, interface_name }) => {
                        let mut t = torrents.write();
                        if let Some(state) = t.get_mut(&torrent_id) {
                            state.connected_peers.insert(addr);
                            log::info!("Connected to peer {} via {}", addr, interface_name);
                        }
                    }
                    Some(PeerEvent::Disconnected { addr, interface_name: _ }) => {
                        let mut t = torrents.write();
                        if let Some(state) = t.get_mut(&torrent_id) {
                            state.connected_peers.remove(&addr);
                            state.unchoked_peers.remove(&addr);
                            state.peer_commands.remove(&addr);
                            state.peer_bitfields.remove(&addr);
                        }
                    }
                    Some(PeerEvent::Bitfield { addr, bitfield }) => {
                        let mut t = torrents.write();
                        if let Some(state) = t.get_mut(&torrent_id) {
                            state.peer_bitfields.insert(addr, bitfield.clone());

                            // Find a piece to request from this peer
                            let piece_idx = {
                                let pm = state.piece_manager.read();
                                pm.next_piece(&bitfield)
                            };

                            if let Some(idx) = piece_idx {
                                {
                                    let mut pm = state.piece_manager.write();
                                    pm.start_piece(idx);
                                }

                                if state.unchoked_peers.contains(&addr) {
                                    request_blocks_for_piece(state, addr, idx);
                                }
                            }
                        }
                    }
                    Some(PeerEvent::Choked { addr }) => {
                        log::debug!("Peer {} choked us", addr);
                        let mut t = torrents.write();
                        if let Some(state) = t.get_mut(&torrent_id) {
                            state.unchoked_peers.remove(&addr);
                            // We could also re-queue requested blocks here, but relying on timeout/other peers is simpler for now.
                        }
                    }
                    Some(PeerEvent::Unchoked { addr }) => {
                        log::debug!("Peer {} UNCHOKED us! Requesting pieces...", addr);
                        let mut t = torrents.write();
                        if let Some(state) = t.get_mut(&torrent_id) {
                            state.unchoked_peers.insert(addr);
                            
                            let bitfield = state
                                .peer_bitfields
                                .get(&addr)
                                .cloned()
                                .unwrap_or_default();

                            let piece_idx = {
                                let pm = state.piece_manager.read();
                                pm.next_piece(&bitfield)
                            };

                            if let Some(idx) = piece_idx {
                                {
                                    let mut pm = state.piece_manager.write();
                                    pm.start_piece(idx);
                                }
                                request_blocks_for_piece(state, addr, idx);
                            }
                        }
                    }
                    Some(PeerEvent::Have { addr, piece_index }) => {
                        let mut t = torrents.write();
                        if let Some(state) = t.get_mut(&torrent_id) {
                            // Update bitfield
                            let bf = state
                                .peer_bitfields
                                .entry(addr)
                                .or_insert_with(|| {
                                    vec![0u8; (state.metainfo.pieces.len() + 7) / 8]
                                });
                            let byte_idx = (piece_index / 8) as usize;
                            let bit_idx = 7 - (piece_index % 8);
                            if byte_idx < bf.len() {
                                bf[byte_idx] |= 1 << bit_idx;
                            }
                        }
                    }
                    Some(PeerEvent::PieceReceived {
                        addr,
                        index,
                        begin,
                        data,
                        interface_name,
                    }) => {
                        let data_len = data.len() as u64;
                        bytes_this_second += data_len;

                        let mut t = torrents.write();
                        if let Some(state) = t.get_mut(&torrent_id) {
                            state.downloaded_bytes += data_len;
                            *state.last_speed_bytes_by_iface.entry(interface_name.clone()).or_insert(0) += data_len;

                            let piece_complete = {
                                let mut pm = state.piece_manager.write();
                                pm.receive_block(index, begin, &data)
                            };

                            if piece_complete {
                                let verified = {
                                    let pm = state.piece_manager.read();
                                    pm.verify_piece(index)
                                };

                                if verified {
                                    let dl_dir = state.download_dir.clone();
                                    let meta = state.metainfo.clone();
                                    
                                    let piece_data = {
                                        let mut pm = state.piece_manager.write();
                                        if let Some(p) = pm.in_progress.remove(&index) {
                                            pm.completed_pieces.insert(index);
                                            Some(p.data)
                                        } else {
                                            None
                                        }
                                    };

                                    if let Some(data) = piece_data {
                                        state.disk_cache.queue_write(WriteRequest {
                                            piece_index: index,
                                            data,
                                            metainfo: meta,
                                            download_dir: dl_dir,
                                        });
                                        let pm = state.piece_manager.read();
                                        log::info!(
                                            "Piece {} verified and queued for write ({}/{})",
                                            index,
                                            pm.completed_pieces.len(),
                                            pm.total_pieces
                                        );
                                    }
                                } else {
                                    log::warn!("Piece {} failed verification, re-downloading", index);
                                    let mut pm = state.piece_manager.write();
                                    pm.in_progress.remove(&index);
                                }

                                // Request next piece from this peer
                                let bitfield = state
                                    .peer_bitfields
                                    .get(&addr)
                                    .cloned()
                                    .unwrap_or_default();
                                let next_piece = {
                                    let pm = state.piece_manager.read();
                                    pm.next_piece(&bitfield)
                                };

                                if let Some(next_idx) = next_piece {
                                    {
                                        let mut pm = state.piece_manager.write();
                                        pm.start_piece(next_idx);
                                    }
                                    request_blocks_for_piece(state, addr, next_idx);
                                }
                            } else {
                                // Request next block for this piece
                                let next_block = {
                                    let mut pm = state.piece_manager.write();
                                    pm.next_block(index)
                                };
                                if let Some((begin, length)) = next_block {
                                    if let Some(cmd_tx) = state.peer_commands.get(&addr) {
                                        let _ = cmd_tx.send(PeerCommand::RequestBlock {
                                            index,
                                            begin,
                                            length,
                                        });
                                    }
                                }
                            }
                        }

                        // Update interface stats
                        interface_manager
                            .read()
                            .add_bytes_downloaded(&interface_name, data_len);
                    }
                    Some(PeerEvent::ExtendedMessage { addr, id, payload }) => {
                        log::debug!("Peer {} sent extended message id {}", addr, id);
                        if id == 0 {
                            let payload_str = String::from_utf8_lossy(&payload);
                            if let Some(idx) = payload_str.find("11:ut_metadatai") {
                                let start = idx + 15;
                                if let Some(end) = payload_str[start..].find('e') {
                                    if let Ok(ut_meta_id) = payload_str[start..start+end].parse::<u8>() {
                                        let mut t = torrents.write();
                                        if let Some(state) = t.get_mut(&torrent_id) {
                                            state.peer_ut_metadata.insert(addr, ut_meta_id);
                                            
                                            if let Some(ms_idx) = payload_str.find("13:metadata_sizei") {
                                                let ms_start = ms_idx + 17;
                                                if let Some(ms_end) = payload_str[ms_start..].find('e') {
                                                    if let Ok(size) = payload_str[ms_start..ms_start+ms_end].parse::<u32>() {
                                                        state.metadata_total_size = Some(size);
                                                    }
                                                }
                                            }

                                            if state.metainfo.total_size == 0 {
                                                if let Some(cmd_tx) = state.peer_commands.get(&addr) {
                                                    let req_payload = b"d8:msg_typei0e5:piecei0ee".to_vec();
                                                    let _ = cmd_tx.send(PeerCommand::SendExtendedMessage {
                                                        id: ut_meta_id,
                                                        payload: req_payload,
                                                    });
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        } else if id == 1 {
                            let mut depth = 0;
                            let mut i = 0;
                            while i < payload.len() {
                                match payload[i] {
                                    b'd' | b'l' => { depth += 1; i += 1; }
                                    b'e' => { 
                                        depth -= 1; 
                                        i += 1; 
                                        if depth == 0 { break; } 
                                    }
                                    b'i' => {
                                        while i < payload.len() && payload[i] != b'e' { i += 1; }
                                        i += 1;
                                    }
                                    b'0'..=b'9' => {
                                        let mut len = 0;
                                        while i < payload.len() && payload[i] != b':' {
                                            len = len * 10 + (payload[i] - b'0') as usize;
                                            i += 1;
                                        }
                                        i += 1;
                                        i += len;
                                    }
                                    _ => break,
                                }
                            }

                            if i > 0 && i <= payload.len() {
                                let dict_bytes = &payload[..i];
                                let data_bytes = &payload[i..];
                                let dict_str = String::from_utf8_lossy(dict_bytes);
                                
                                if let Some(type_idx) = dict_str.find("8:msg_typei") {
                                    let type_start = type_idx + 11;
                                    if let Some(type_end) = dict_str[type_start..].find('e') {
                                        if let Ok(msg_type) = dict_str[type_start..type_start+type_end].parse::<u8>() {
                                            if msg_type == 1 {
                                                if let Some(piece_idx) = dict_str.find("5:piecei") {
                                                    let piece_start = piece_idx + 8;
                                                    if let Some(piece_end) = dict_str[piece_start..].find('e') {
                                                        if let Ok(piece) = dict_str[piece_start..piece_start+piece_end].parse::<u32>() {
                                                            let mut t = torrents.write();
                                                            if let Some(state) = t.get_mut(&torrent_id) {
                                                                state.metadata_buffer.insert(piece, data_bytes.to_vec());
                                                                
                                                                if let Some(ts_idx) = dict_str.find("10:total_sizei") {
                                                                    let ts_start = ts_idx + 14;
                                                                    if let Some(ts_end) = dict_str[ts_start..].find('e') {
                                                                        if let Ok(size) = dict_str[ts_start..ts_start+ts_end].parse::<u32>() {
                                                                            state.metadata_total_size = Some(size);
                                                                        }
                                                                    }
                                                                }
                                                                
                                                                let total_size = state.metadata_total_size.unwrap_or(0);
                                                                let expected_pieces = (total_size + 16383) / 16384;
                                                                
                                                                if state.metadata_buffer.len() as u32 == expected_pieces && expected_pieces > 0 {
                                                                    let mut full_metadata = Vec::new();
                                                                    for j in 0..expected_pieces {
                                                                        if let Some(chunk) = state.metadata_buffer.get(&j) {
                                                                            full_metadata.extend_from_slice(chunk);
                                                                        }
                                                                    }
                                                                    
                                                                    let mut wrapped = b"d4:info".to_vec();
                                                                    wrapped.extend(&full_metadata);
                                                                    wrapped.push(b'e');
                                                                    
                                                                    match crate::torrent::torrent_file::parse_torrent(&wrapped) {
                                                                        Ok(mut parsed) => {
                                                                            log::info!("Metadata downloaded and parsed successfully!");
                                                                            parsed.announce = state.metainfo.announce.clone();
                                                                            parsed.announce_list = state.metainfo.announce_list.clone();
                                                                            state.metainfo = parsed;
                                                                            
                                                                            state.piece_manager = std::sync::Arc::new(parking_lot::RwLock::new(
                                                                                crate::torrent::piece::PieceManager::new(
                                                                                    state.metainfo.clone(),
                                                                                    state.download_dir.clone(),
                                                                                )
                                                                            ));
                                                                            
                                                                            let bitfields = state.peer_bitfields.clone();
                                                                            for (peer_addr, bitfield) in bitfields.iter() {
                                                                                let piece_idx = {
                                                                                    let pm = state.piece_manager.read();
                                                                                    pm.next_piece(bitfield)
                                                                                };
                                                                                if let Some(idx) = piece_idx {
                                                                                    {
                                                                                        let mut pm = state.piece_manager.write();
                                                                                        pm.start_piece(idx);
                                                                                    }
                                                                                    if state.unchoked_peers.contains(peer_addr) {
                                                                                        request_blocks_for_piece(state, *peer_addr, idx);
                                                                                    }
                                                                                }
                                                                            }
                                                                        }
                                                                        Err(e) => {
                                                                            log::error!("Failed to parse downloaded metadata: {:?}", e);
                                                                        }
                                                                    }
                                                                } else if (state.metadata_buffer.len() as u32) < expected_pieces {
                                                                    let next_piece = state.metadata_buffer.len() as u32;
                                                                    if let Some(ut_meta_id) = state.peer_ut_metadata.get(&addr).copied() {
                                                                        if let Some(cmd_tx) = state.peer_commands.get(&addr) {
                                                                            let req_payload = format!("d8:msg_typei0e5:piecei{}ee", next_piece).into_bytes();
                                                                            let _ = cmd_tx.send(PeerCommand::SendExtendedMessage {
                                                                                id: ut_meta_id,
                                                                                payload: req_payload,
                                                                            });
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Some(PeerEvent::PeersDiscovered(new_peers)) => {
                        let mut to_connect = Vec::new();
                        {
                            let mut t = torrents.write();
                            if let Some(state) = t.get_mut(&torrent_id) {
                                for peer in new_peers {
                                    if !state.known_peers.iter().any(|p| p.addr == peer.addr) {
                                        state.known_peers.push(peer.clone());
                                        if state.connected_peers.len() + state.peer_commands.len() < 50 {
                                            to_connect.push(peer);
                                        }
                                    }
                                }
                            }
                        }
                        
                        // Spawn connections for new peers
                        for peer in to_connect {
                            let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
                            let bind_addr = interface_manager.read().next_bind_address();
                            let iface_name = bind_addr
                                .map(|a| interface_manager.read().interface_for_ip(&a.ip().to_string()).unwrap_or_else(|| "unknown".to_string()))
                                .unwrap_or_else(|| "default".to_string());
                                
                            {
                                let mut t = torrents.write();
                                if let Some(state) = t.get_mut(&torrent_id) {
                                    state.peer_commands.insert(peer.addr, cmd_tx);
                                }
                            }
                            
                            let event_tx_clone = event_tx.clone();
                            let addr = peer.addr;
                            let iface_name_clone = iface_name.clone();
                            
                            tokio::spawn(async move {
                                super::peer::run_peer(addr, info_hash, peer_id, bind_addr, iface_name_clone, event_tx_clone, cmd_rx).await;
                            });
                        }
                    }
                    Some(PeerEvent::BytesDownloaded { .. }) => {
                        // Already handled above
                    }
                    None => {
                        // All senders dropped
                        break;
                    }
                }
            }
        }
    }
}

/// Request blocks for a piece from a specific peer
fn request_blocks_for_piece(state: &TorrentState, addr: SocketAddr, piece_index: u32) {
    let pm = state.piece_manager.read();
    let is_endgame = pm.is_endgame();
    
    // Dynamic pipeline depth based on state
    // In a real implementation this would use RTT and bandwidth of the peer
    let max_pipeline = if is_endgame { 100 } else { 20 };
    
    let mut blocks_requested = 0;
    
    // We only need read access to compute piece_len, but we need write access to mark requested
    drop(pm);
    let mut pm = state.piece_manager.write();
    let piece_len = pm.piece_length(piece_index);

    for block_offset in (0..piece_len).step_by(super::protocol::BLOCK_SIZE as usize) {
        if blocks_requested >= max_pipeline {
            break;
        }
        if let Some(progress) = pm.in_progress.get_mut(&piece_index) {
            if progress.blocks_received.contains(&block_offset) || progress.blocks_requested.contains(&block_offset) {
                continue;
            }
            progress.blocks_requested.insert(block_offset);
        }
        let block_len = std::cmp::min(super::protocol::BLOCK_SIZE, piece_len - block_offset);
        if let Some(cmd_tx) = state.peer_commands.get(&addr) {
            let _ = cmd_tx.send(PeerCommand::RequestBlock {
                index: piece_index,
                begin: block_offset,
                length: block_len,
            });
            blocks_requested += 1;
        }
    }
}
