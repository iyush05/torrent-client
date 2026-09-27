use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

use super::protocol::PeerInfo;

/// BEP 11 - Peer Exchange
/// PEX allows peers to exchange lists of known peers, spreading swarm
/// membership information exponentially without relying on trackers.

/// Extension message ID for ut_pex (negotiated during handshake, usually 1)
pub const UT_PEX_ID: u8 = 1;

/// Build an extension handshake payload (BEP 10)
/// This advertises our support for ut_pex to the remote peer.
pub fn build_extension_handshake() -> Vec<u8> {
    // Bencode: d1:md6:ut_pexi1eee
    // {"m": {"ut_pex": 1}}
    let payload = b"d1:md6:ut_pexi1eee";
    payload.to_vec()
}

/// Parse an extension handshake from the remote peer.
/// Returns the message ID they assigned to ut_pex (if they support it).
pub fn parse_extension_handshake(data: &[u8]) -> Option<u8> {
    // Look for "ut_pex" followed by an integer
    // Simple parser: find "6:ut_pex" then grab the integer after "i" and before "e"
    let needle = b"6:ut_pex";
    if let Some(pos) = find_bytes(data, needle) {
        let after = &data[pos + needle.len()..];
        // Should be "i<number>e"
        if after.first() == Some(&b'i') {
            if let Some(end_pos) = after.iter().position(|&b| b == b'e') {
                if let Ok(s) = std::str::from_utf8(&after[1..end_pos]) {
                    if let Ok(id) = s.parse::<u8>() {
                        return Some(id);
                    }
                }
            }
        }
    }
    None
}

/// Build a PEX message containing added and dropped peers
pub fn build_pex_message(added: &[SocketAddr], dropped: &[SocketAddr]) -> Vec<u8> {
    let added_compact = compact_peers(added);
    let dropped_compact = compact_peers(dropped);

    // Bencode: d5:added<len>:<data>7:dropped<len>:<data>e
    let mut msg = Vec::new();
    msg.push(b'd');

    // "added" key
    msg.extend_from_slice(b"5:added");
    msg.extend_from_slice(format!("{}:", added_compact.len()).as_bytes());
    msg.extend_from_slice(&added_compact);

    // "dropped" key
    msg.extend_from_slice(b"7:dropped");
    msg.extend_from_slice(format!("{}:", dropped_compact.len()).as_bytes());
    msg.extend_from_slice(&dropped_compact);

    msg.push(b'e');
    msg
}

/// Parse a PEX message and extract the added peers
pub fn parse_pex_message(data: &[u8]) -> Vec<PeerInfo> {
    let mut peers = Vec::new();

    // Find "5:added" key and extract the compact peer data
    let needle = b"5:added";
    if let Some(pos) = find_bytes(data, needle) {
        let after = &data[pos + needle.len()..];
        // Parse the bencode string length: "<len>:<data>"
        if let Some(colon_pos) = after.iter().position(|&b| b == b':') {
            if let Ok(len_str) = std::str::from_utf8(&after[..colon_pos]) {
                if let Ok(len) = len_str.parse::<usize>() {
                    let data_start = colon_pos + 1;
                    if data_start + len <= after.len() {
                        let compact_data = &after[data_start..data_start + len];
                        peers.extend(parse_compact_peers(compact_data));
                    }
                }
            }
        }
    }

    peers
}

/// Encode peer addresses into compact format (6 bytes each: 4 IP + 2 port)
fn compact_peers(addrs: &[SocketAddr]) -> Vec<u8> {
    let mut data = Vec::with_capacity(addrs.len() * 6);
    for addr in addrs {
        if let SocketAddr::V4(v4) = addr {
            data.extend_from_slice(&v4.ip().octets());
            data.extend_from_slice(&v4.port().to_be_bytes());
        }
    }
    data
}

/// Parse compact peer format (6 bytes each)
fn parse_compact_peers(data: &[u8]) -> Vec<PeerInfo> {
    let mut peers = Vec::new();
    for chunk in data.chunks(6) {
        if chunk.len() == 6 {
            let ip = Ipv4Addr::new(chunk[0], chunk[1], chunk[2], chunk[3]);
            let port = u16::from_be_bytes([chunk[4], chunk[5]]);
            if port > 0 && !ip.is_loopback() && !ip.is_unspecified() {
                peers.push(PeerInfo {
                    addr: SocketAddr::V4(SocketAddrV4::new(ip, port)),
                });
            }
        }
    }
    peers
}

/// Find a byte sequence in a larger byte slice
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
