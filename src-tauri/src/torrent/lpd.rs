use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use tokio::net::UdpSocket;
use tokio::time::{interval, Duration};

use super::protocol::PeerInfo;

/// BEP 14 - Local Peer Discovery
/// Uses UDP multicast to discover peers on the local network.
/// This enables Gigabit-speed transfers between machines on the same LAN.

const LPD_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 192, 152, 143);
const LPD_PORT: u16 = 6771;
const LPD_ANNOUNCE_INTERVAL_SECS: u64 = 300; // 5 minutes

/// Build an LPD announce message for a given info_hash and listening port
fn build_announce(info_hash: &[u8; 20], port: u16) -> String {
    let info_hash_hex = hex::encode(info_hash);
    format!(
        "BT-SEARCH * HTTP/1.1\r\n\
         Host: {}:{}\r\n\
         Port: {}\r\n\
         Infohash: {}\r\n\
         \r\n",
        LPD_MULTICAST_ADDR, LPD_PORT, port, info_hash_hex
    )
}

/// Parse an LPD announce message, returning (info_hash_hex, peer_port)
fn parse_announce(data: &[u8]) -> Option<(String, u16)> {
    let text = std::str::from_utf8(data).ok()?;
    if !text.starts_with("BT-SEARCH") {
        return None;
    }

    let mut infohash: Option<String> = None;
    let mut port: Option<u16> = None;

    for line in text.lines() {
        let line = line.trim();
        if let Some(hash) = line.strip_prefix("Infohash:") {
            infohash = Some(hash.trim().to_lowercase());
        } else if let Some(p) = line.strip_prefix("Port:") {
            port = p.trim().parse().ok();
        }
    }

    match (infohash, port) {
        (Some(h), Some(p)) if h.len() == 40 && p > 0 => Some((h, p)),
        _ => None,
    }
}

/// Run the LPD service for a set of info_hashes.
/// Periodically announces our torrents and listens for peers on the LAN.
///
/// Discovered peers are sent to `peer_tx`.
/// `info_hashes` is a list of (info_hash, our_listening_port) tuples.
pub async fn run_lpd(
    info_hashes: Vec<([u8; 20], u16)>,
    peer_tx: tokio::sync::mpsc::UnboundedSender<(String, PeerInfo)>,
) {
    // Bind to the multicast address
    let socket = match UdpSocket::bind(format!("0.0.0.0:{}", LPD_PORT)).await {
        Ok(s) => s,
        Err(e) => {
            log::warn!("LPD: Failed to bind UDP socket: {}", e);
            return;
        }
    };

    // Join multicast group
    if let Err(e) = socket.join_multicast_v4(LPD_MULTICAST_ADDR, Ipv4Addr::UNSPECIFIED) {
        log::warn!("LPD: Failed to join multicast group: {}", e);
        // Continue anyway — we can still send announces
    }

    let mut announce_timer = interval(Duration::from_secs(LPD_ANNOUNCE_INTERVAL_SECS));
    let multicast_dest = SocketAddr::V4(SocketAddrV4::new(LPD_MULTICAST_ADDR, LPD_PORT));

    let mut buf = [0u8; 2048];

    // Send initial announce immediately
    for (info_hash, port) in &info_hashes {
        let msg = build_announce(info_hash, *port);
        let _ = socket.send_to(msg.as_bytes(), multicast_dest).await;
    }
    log::info!("LPD: Announced {} torrents on local network", info_hashes.len());

    loop {
        tokio::select! {
            // Periodic re-announce
            _ = announce_timer.tick() => {
                for (info_hash, port) in &info_hashes {
                    let msg = build_announce(info_hash, *port);
                    let _ = socket.send_to(msg.as_bytes(), multicast_dest).await;
                }
                log::debug!("LPD: Re-announced {} torrents", info_hashes.len());
            }
            // Listen for announces from other clients
            result = socket.recv_from(&mut buf) => {
                match result {
                    Ok((len, src_addr)) => {
                        if let Some((info_hash_hex, peer_port)) = parse_announce(&buf[..len]) {
                            // Check if this is one of our torrents
                            for (our_hash, _) in &info_hashes {
                                let our_hex = hex::encode(our_hash);
                                if our_hex == info_hash_hex {
                                    // Create a peer using the sender's IP and the advertised port
                                    let peer_ip = match src_addr {
                                        SocketAddr::V4(v4) => *v4.ip(),
                                        _ => continue,
                                    };
                                    let peer_addr = SocketAddr::V4(SocketAddrV4::new(peer_ip, peer_port));
                                    let peer_info = PeerInfo { addr: peer_addr };

                                    log::info!("LPD: Discovered local peer {} for {}", peer_addr, &info_hash_hex[..8]);
                                    let _ = peer_tx.send((info_hash_hex.clone(), peer_info));
                                    break;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        log::debug!("LPD: recv error: {}", e);
                    }
                }
            }
        }
    }
}
