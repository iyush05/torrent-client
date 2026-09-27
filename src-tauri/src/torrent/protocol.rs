use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

/// BitTorrent wire protocol messages
#[derive(Debug, Clone)]
pub enum Message {
    KeepAlive,
    Choke,
    Unchoke,
    Interested,
    NotInterested,
    Have(u32),
    Bitfield(Vec<u8>),
    Request(BlockRequest),
    Piece(PieceData),
    Cancel(BlockRequest),
    Extended(u8, Vec<u8>), // Message ID, Payload
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockRequest {
    pub index: u32,
    pub begin: u32,
    pub length: u32,
}

#[derive(Debug, Clone)]
pub struct PieceData {
    pub index: u32,
    pub begin: u32,
    pub data: Vec<u8>,
}

/// The 20-byte protocol identifier for BitTorrent
pub const PROTOCOL_ID: &[u8] = b"BitTorrent protocol";
pub const BLOCK_SIZE: u32 = 16384; // 16 KiB standard block size

/// Peer info returned from trackers
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerInfo {
    pub addr: SocketAddr,
}

/// Build a handshake message
pub fn build_handshake(info_hash: &[u8; 20], peer_id: &[u8; 20]) -> Vec<u8> {
    let mut handshake = Vec::with_capacity(68);
    handshake.push(19); // pstrlen
    handshake.extend_from_slice(PROTOCOL_ID);
    let mut reserved = [0u8; 8];
    // Set Extension Protocol bit (byte 5, bit 4)
    reserved[5] |= 0x10;
    handshake.extend_from_slice(&reserved);
    handshake.extend_from_slice(info_hash);
    handshake.extend_from_slice(peer_id);
    handshake
}

/// Parse a handshake response, returns (info_hash, peer_id)
pub fn parse_handshake(data: &[u8]) -> Result<([u8; 20], [u8; 20]), String> {
    if data.len() < 68 {
        return Err("Handshake too short".into());
    }
    if data[0] != 19 {
        return Err("Invalid pstrlen".into());
    }
    if &data[1..20] != PROTOCOL_ID {
        return Err("Invalid protocol identifier".into());
    }
    let mut info_hash = [0u8; 20];
    info_hash.copy_from_slice(&data[28..48]);
    let mut peer_id = [0u8; 20];
    peer_id.copy_from_slice(&data[48..68]);
    Ok((info_hash, peer_id))
}

/// Encode a protocol message into bytes for the wire
pub fn encode_message(msg: &Message) -> Vec<u8> {
    match msg {
        Message::KeepAlive => {
            vec![0, 0, 0, 0]
        }
        Message::Choke => {
            let mut buf = Vec::with_capacity(5);
            buf.extend_from_slice(&1u32.to_be_bytes());
            buf.push(0);
            buf
        }
        Message::Unchoke => {
            let mut buf = Vec::with_capacity(5);
            buf.extend_from_slice(&1u32.to_be_bytes());
            buf.push(1);
            buf
        }
        Message::Interested => {
            let mut buf = Vec::with_capacity(5);
            buf.extend_from_slice(&1u32.to_be_bytes());
            buf.push(2);
            buf
        }
        Message::NotInterested => {
            let mut buf = Vec::with_capacity(5);
            buf.extend_from_slice(&1u32.to_be_bytes());
            buf.push(3);
            buf
        }
        Message::Have(index) => {
            let mut buf = Vec::with_capacity(9);
            buf.extend_from_slice(&5u32.to_be_bytes());
            buf.push(4);
            buf.extend_from_slice(&index.to_be_bytes());
            buf
        }
        Message::Bitfield(bitfield) => {
            let len = 1 + bitfield.len() as u32;
            let mut buf = Vec::with_capacity(4 + len as usize);
            buf.extend_from_slice(&len.to_be_bytes());
            buf.push(5);
            buf.extend_from_slice(bitfield);
            buf
        }
        Message::Request(req) => {
            let mut buf = Vec::with_capacity(17);
            buf.extend_from_slice(&13u32.to_be_bytes());
            buf.push(6);
            buf.extend_from_slice(&req.index.to_be_bytes());
            buf.extend_from_slice(&req.begin.to_be_bytes());
            buf.extend_from_slice(&req.length.to_be_bytes());
            buf
        }
        Message::Piece(piece) => {
            let len = 9 + piece.data.len() as u32;
            let mut buf = Vec::with_capacity(4 + len as usize);
            buf.extend_from_slice(&len.to_be_bytes());
            buf.push(7);
            buf.extend_from_slice(&piece.index.to_be_bytes());
            buf.extend_from_slice(&piece.begin.to_be_bytes());
            buf.extend_from_slice(&piece.data);
            buf
        }
        Message::Cancel(req) => {
            let mut buf = Vec::with_capacity(17);
            buf.extend_from_slice(&13u32.to_be_bytes());
            buf.push(8);
            buf.extend_from_slice(&req.index.to_be_bytes());
            buf.extend_from_slice(&req.begin.to_be_bytes());
            buf.extend_from_slice(&req.length.to_be_bytes());
            buf
        }
        Message::Extended(id, payload) => {
            let mut buf = Vec::with_capacity(6 + payload.len());
            buf.extend_from_slice(&((2 + payload.len()) as u32).to_be_bytes());
            buf.push(20);
            buf.push(*id);
            buf.extend_from_slice(payload);
            buf
        }
    }
}

/// Decode a protocol message from raw bytes (excluding length prefix)
pub fn decode_message(data: &[u8]) -> Result<Message, String> {
    if data.is_empty() {
        return Ok(Message::KeepAlive);
    }
    let msg_id = data[0];
    let payload = &data[1..];
    match msg_id {
        0 => Ok(Message::Choke),
        1 => Ok(Message::Unchoke),
        2 => Ok(Message::Interested),
        3 => Ok(Message::NotInterested),
        4 => {
            if payload.len() < 4 {
                return Err("Have payload too short".into());
            }
            let index = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
            Ok(Message::Have(index))
        }
        5 => Ok(Message::Bitfield(payload.to_vec())),
        6 => {
            if payload.len() < 12 {
                return Err("Request payload too short".into());
            }
            Ok(Message::Request(BlockRequest {
                index: u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]),
                begin: u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]),
                length: u32::from_be_bytes([payload[8], payload[9], payload[10], payload[11]]),
            }))
        }
        7 => {
            if payload.len() < 8 {
                return Err("Piece payload too short".into());
            }
            Ok(Message::Piece(PieceData {
                index: u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]),
                begin: u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]),
                data: payload[8..].to_vec(),
            }))
        }
        8 => {
            if payload.len() < 12 {
                return Err("Cancel payload too short".into());
            }
            Ok(Message::Cancel(BlockRequest {
                index: u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]),
                begin: u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]),
                length: u32::from_be_bytes([payload[8], payload[9], payload[10], payload[11]]),
            }))
        }
        20 => {
            if payload.is_empty() {
                return Err("Extended message too short".into());
            }
            let id = payload[0];
            let ext_payload = payload[1..].to_vec();
            Ok(Message::Extended(id, ext_payload))
        }
        _ => Err(format!("Unknown message id: {}", msg_id)),
    }
}
