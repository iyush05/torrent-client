use std::borrow::Cow;
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use percent_encoding::{percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};

use super::protocol::PeerInfo;

/// Announce event types
#[derive(Debug, Clone)]
pub enum TrackerEvent {
    Started,
    Stopped,
    Completed,
    Empty,
}

impl TrackerEvent {
    pub fn as_str(&self) -> &str {
        match self {
            TrackerEvent::Started => "started",
            TrackerEvent::Stopped => "stopped",
            TrackerEvent::Completed => "completed",
            TrackerEvent::Empty => "",
        }
    }
}

/// Parameters for a tracker announce request
#[derive(Debug, Clone)]
pub struct AnnounceParams {
    pub info_hash: [u8; 20],
    pub peer_id: [u8; 20],
    pub port: u16,
    pub uploaded: u64,
    pub downloaded: u64,
    pub left: u64,
    pub event: TrackerEvent,
}

/// Response from a tracker
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackerResponse {
    pub interval: u64,
    pub peers: Vec<PeerInfo>,
    pub seeders: Option<u32>,
    pub leechers: Option<u32>,
}

type BDict<'a> = BTreeMap<Cow<'a, [u8]>, bendy::value::Value<'a>>;

const BITTORRENT_SET: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Perform an HTTP tracker announce
pub async fn http_announce(
    announce_url: &str,
    params: &AnnounceParams,
) -> Result<TrackerResponse, String> {
    let info_hash_encoded = percent_encode(&params.info_hash, BITTORRENT_SET).to_string();
    let peer_id_encoded = percent_encode(&params.peer_id, BITTORRENT_SET).to_string();

    let separator = if announce_url.contains('?') { "&" } else { "?" };

    let url = format!(
        "{}{}info_hash={}&peer_id={}&port={}&uploaded={}&downloaded={}&left={}&compact=1&numwant=200{}",
        announce_url,
        separator,
        info_hash_encoded,
        peer_id_encoded,
        params.port,
        params.uploaded,
        params.downloaded,
        params.left,
        if params.event.as_str().is_empty() {
            String::new()
        } else {
            format!("&event={}", params.event.as_str())
        }
    );

    log::info!("Announcing to tracker: {}", announce_url);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Tracker request failed: {}", e))?;

    let body = response
        .bytes()
        .await
        .map_err(|e| format!("Failed to read tracker response: {}", e))?;

    parse_tracker_response(&body)
}

/// Parse the bencoded tracker response
fn parse_tracker_response(data: &[u8]) -> Result<TrackerResponse, String> {
    let decoded: bendy::value::Value =
        bendy::decoding::FromBencode::from_bencode(data)
            .map_err(|e| format!("Failed to parse tracker response: {}", e))?;

    let dict = match &decoded {
        bendy::value::Value::Dict(d) => d,
        _ => return Err("Tracker response is not a dictionary".into()),
    };

    // Check for failure reason
    if let Some(reason) = extract_string(dict, b"failure reason") {
        return Err(format!("Tracker failure: {}", reason));
    }

    let interval = extract_integer(dict, b"interval").unwrap_or(1800) as u64;

    // Parse peers - either compact binary or list of dicts
    let peers = if let Some(peers_bytes) = extract_bytes(dict, b"peers") {
        // Compact format: 6 bytes per peer (4 IP + 2 port)
        parse_compact_peers(&peers_bytes)
    } else if let Some(peers_list) = extract_list(dict, b"peers") {
        parse_dict_peers(peers_list)
    } else {
        vec![]
    };

    let seeders = extract_integer(dict, b"complete").map(|v| v as u32);
    let leechers = extract_integer(dict, b"incomplete").map(|v| v as u32);

    log::info!("Tracker returned {} peers, interval: {}s", peers.len(), interval);

    Ok(TrackerResponse { interval, peers, seeders, leechers })
}

/// Parse compact peer format (6 bytes each: 4 IP + 2 port)
fn parse_compact_peers(data: &[u8]) -> Vec<PeerInfo> {
    let mut peers = Vec::new();
    for chunk in data.chunks(6) {
        if chunk.len() == 6 {
            let ip = Ipv4Addr::new(chunk[0], chunk[1], chunk[2], chunk[3]);
            let port = u16::from_be_bytes([chunk[4], chunk[5]]);
            if port > 0 {
                peers.push(PeerInfo {
                    addr: SocketAddr::V4(SocketAddrV4::new(ip, port)),
                });
            }
        }
    }
    peers
}

/// Parse dictionary peer format
fn parse_dict_peers(peers_list: &[bendy::value::Value]) -> Vec<PeerInfo> {
    let mut peers = Vec::new();
    for peer_val in peers_list {
        if let bendy::value::Value::Dict(peer_dict) = peer_val {
            let ip_str = extract_string(peer_dict, b"ip").unwrap_or_default();
            let port = extract_integer(peer_dict, b"port").unwrap_or(0) as u16;
            if let Ok(ip) = ip_str.parse::<Ipv4Addr>() {
                if port > 0 {
                    peers.push(PeerInfo {
                        addr: SocketAddr::V4(SocketAddrV4::new(ip, port)),
                    });
                }
            }
        }
    }
    peers
}

/// UDP tracker announce (basic implementation)
pub async fn udp_announce(
    announce_url: &str,
    params: &AnnounceParams,
) -> Result<TrackerResponse, String> {
    use tokio::net::UdpSocket;
    use tokio::time::{timeout, Duration};

    let url = url::Url::parse(announce_url)
        .map_err(|e| format!("Invalid UDP tracker URL: {}", e))?;

    let host = url.host_str().ok_or("No host in UDP tracker URL")?;
    let port = url.port().unwrap_or(80);
    let tracker_addr = format!("{}:{}", host, port);

    let socket = UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|e| format!("Failed to bind UDP socket: {}", e))?;

    socket
        .connect(&tracker_addr)
        .await
        .map_err(|e| format!("Failed to connect to UDP tracker: {}", e))?;

    // Connection request
    let transaction_id: u32 = rand::random();
    let mut connect_req = Vec::with_capacity(16);
    connect_req.extend_from_slice(&0x41727101980u64.to_be_bytes()); // magic
    connect_req.extend_from_slice(&0u32.to_be_bytes()); // action: connect
    connect_req.extend_from_slice(&transaction_id.to_be_bytes());

    socket
        .send(&connect_req)
        .await
        .map_err(|e| format!("Failed to send connect: {}", e))?;

    let mut buf = [0u8; 2048];
    let len = timeout(Duration::from_secs(10), socket.recv(&mut buf))
        .await
        .map_err(|_| "UDP tracker connect timeout".to_string())?
        .map_err(|e| format!("Failed to recv connect response: {}", e))?;

    if len < 16 {
        return Err("Connect response too short".into());
    }

    let action = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
    if action != 0 {
        return Err("Connect action mismatch".into());
    }

    let connection_id = u64::from_be_bytes([
        buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15],
    ]);

    // Announce request
    let transaction_id2: u32 = rand::random();
    let mut announce_req = Vec::with_capacity(98);
    announce_req.extend_from_slice(&connection_id.to_be_bytes());
    announce_req.extend_from_slice(&1u32.to_be_bytes()); // action: announce
    announce_req.extend_from_slice(&transaction_id2.to_be_bytes());
    announce_req.extend_from_slice(&params.info_hash);
    announce_req.extend_from_slice(&params.peer_id);
    announce_req.extend_from_slice(&params.downloaded.to_be_bytes());
    announce_req.extend_from_slice(&params.left.to_be_bytes());
    announce_req.extend_from_slice(&params.uploaded.to_be_bytes());
    announce_req.extend_from_slice(&{
        let event: u32 = match params.event {
            TrackerEvent::Empty => 0,
            TrackerEvent::Completed => 1,
            TrackerEvent::Started => 2,
            TrackerEvent::Stopped => 3,
        };
        event.to_be_bytes()
    });
    announce_req.extend_from_slice(&0u32.to_be_bytes()); // IP
    announce_req.extend_from_slice(&rand::random::<u32>().to_be_bytes()); // key
    announce_req.extend_from_slice(&(-1i32).to_be_bytes()); // num_want
    announce_req.extend_from_slice(&params.port.to_be_bytes());

    socket
        .send(&announce_req)
        .await
        .map_err(|e| format!("Failed to send announce: {}", e))?;

    let len = timeout(Duration::from_secs(10), socket.recv(&mut buf))
        .await
        .map_err(|_| "UDP tracker announce timeout".to_string())?
        .map_err(|e| format!("Failed to recv announce response: {}", e))?;

    if len < 20 {
        return Err("Announce response too short".into());
    }

    let interval = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]) as u64;
    let leechers = u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]);
    let seeders = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
    let peers = parse_compact_peers(&buf[20..len]);

    log::info!("UDP tracker returned {} peers (seeders: {}, leechers: {})", peers.len(), seeders, leechers);

    Ok(TrackerResponse { 
        interval, 
        peers,
        seeders: Some(seeders),
        leechers: Some(leechers),
    })
}

// Helper functions for bencode parsing
fn extract_string(dict: &BDict, key: &[u8]) -> Option<String> {
    dict.get(&Cow::Borrowed(key)).and_then(|v| match v {
        bendy::value::Value::Bytes(b) => String::from_utf8(b.to_vec()).ok(),
        _ => None,
    })
}

fn extract_integer(dict: &BDict, key: &[u8]) -> Option<i64> {
    dict.get(&Cow::Borrowed(key)).and_then(|v| match v {
        bendy::value::Value::Integer(i) => Some(*i),
        _ => None,
    })
}

fn extract_bytes(dict: &BDict, key: &[u8]) -> Option<Vec<u8>> {
    dict.get(&Cow::Borrowed(key)).and_then(|v| match v {
        bendy::value::Value::Bytes(b) => Some(b.to_vec()),
        _ => None,
    })
}

fn extract_list<'a>(dict: &'a BDict<'a>, key: &'a [u8]) -> Option<&'a Vec<bendy::value::Value<'a>>> {
    dict.get(&Cow::Borrowed(key)).and_then(|v| match v {
        bendy::value::Value::List(l) => Some(l),
        _ => None,
    })
}
