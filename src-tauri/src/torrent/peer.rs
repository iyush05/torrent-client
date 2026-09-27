use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{timeout, Duration};

use super::protocol::*;
use super::utp::TransportStream;

/// Represents an active peer connection
#[derive(Debug)]
pub struct PeerConnection {
    pub addr: SocketAddr,
    pub stream: TcpStream,
    pub am_choking: bool,
    pub am_interested: bool,
    pub peer_choking: bool,
    pub peer_interested: bool,
    pub peer_bitfield: Vec<u8>,
    pub interface_name: String,
    pub bytes_downloaded: u64,
    pub bytes_uploaded: u64,
}

/// Messages from peer tasks to the engine
#[derive(Debug)]
pub enum PeerEvent {
    Connected {
        addr: SocketAddr,
        interface_name: String,
    },
    Disconnected {
        addr: SocketAddr,
        interface_name: String,
    },
    Bitfield {
        addr: SocketAddr,
        bitfield: Vec<u8>,
    },
    Have {
        addr: SocketAddr,
        piece_index: u32,
    },
    Choked {
        addr: SocketAddr,
    },
    Unchoked {
        addr: SocketAddr,
    },
    PieceReceived {
        addr: SocketAddr,
        index: u32,
        begin: u32,
        data: Vec<u8>,
        interface_name: String,
    },
    BytesDownloaded {
        interface_name: String,
        bytes: u64,
    },
    PeersDiscovered(Vec<PeerInfo>),
    ExtendedMessage {
        addr: SocketAddr,
        id: u8,
        payload: Vec<u8>,
    },
}

/// Commands from engine to peer tasks
#[derive(Debug, Clone)]
pub enum PeerCommand {
    RequestBlock {
        index: u32,
        begin: u32,
        length: u32,
    },
    CancelBlock {
        index: u32,
        begin: u32,
        length: u32,
    },
    SendInterested,
    Disconnect,
    SendExtendedMessage {
        id: u8,
        payload: Vec<u8>,
    },
}

/// Connect to a peer, perform handshake, and run the message loop
pub async fn run_peer(
    addr: SocketAddr,
    info_hash: [u8; 20],
    peer_id: [u8; 20],
    bind_addr: Option<SocketAddr>,
    interface_name: String,
    event_tx: mpsc::UnboundedSender<PeerEvent>,
    mut cmd_rx: mpsc::UnboundedReceiver<PeerCommand>,
) {
    let result = run_peer_inner(
        addr,
        info_hash,
        peer_id,
        bind_addr,
        interface_name.clone(),
        event_tx.clone(),
        &mut cmd_rx,
    )
    .await;

    if let Err(e) = result {
        log::debug!("Peer {} error: {}", addr, e);
    }

    let _ = event_tx.send(PeerEvent::Disconnected {
        addr,
        interface_name,
    });
}

async fn run_peer_inner(
    addr: SocketAddr,
    info_hash: [u8; 20],
    peer_id: [u8; 20],
    bind_addr: Option<SocketAddr>,
    interface_name: String,
    event_tx: mpsc::UnboundedSender<PeerEvent>,
    cmd_rx: &mut mpsc::UnboundedReceiver<PeerCommand>,
) -> Result<(), String> {
    // Connect with optional interface binding
    let tcp_stream = timeout(Duration::from_secs(10), TcpStream::connect(addr))
        .await
        .map_err(|_| "Connection timeout".to_string())?
        .map_err(|e| format!("Connect error: {}", e))?;
        
    let stream = TransportStream::from_tcp(tcp_stream);

    let _ = event_tx.send(PeerEvent::Connected {
        addr,
        interface_name: interface_name.clone(),
    });

    let (mut reader, mut writer) = tokio::io::split(stream);

    // Send handshake
    let handshake = build_handshake(&info_hash, &peer_id);
    writer
        .write_all(&handshake)
        .await
        .map_err(|e| format!("Handshake send error: {}", e))?;

    // Read handshake response
    let mut handshake_buf = [0u8; 68];
    timeout(
        Duration::from_secs(10),
        reader.read_exact(&mut handshake_buf),
    )
    .await
    .map_err(|_| "Handshake read timeout".to_string())?
    .map_err(|e| format!("Handshake read error: {}", e))?;

    let (recv_info_hash, _recv_peer_id) = parse_handshake(&handshake_buf)?;
    if recv_info_hash != info_hash {
        return Err("Info hash mismatch".into());
    }

    let supports_extended = (handshake_buf[25] & 0x10) != 0;
    if supports_extended {
        // Send Extended Handshake (ID 0)
        // bencoded: d1:md11:ut_metadatai1eee
        let ext_payload = b"d1:md11:ut_metadatai1eee".to_vec();
        let ext_msg = encode_message(&Message::Extended(0, ext_payload));
        writer.write_all(&ext_msg).await.unwrap_or_default();
    }

    // Send interested
    let interested_msg = encode_message(&Message::Interested);
    writer
        .write_all(&interested_msg)
        .await
        .map_err(|e| format!("Send interested error: {}", e))?;

    // Message loop
    let mut length_buf = [0u8; 4];
    loop {
        tokio::select! {
            // Read messages from peer
            read_result = timeout(Duration::from_secs(120), reader.read_exact(&mut length_buf)) => {
                match read_result {
                    Ok(Ok(_)) => {
                        let msg_len = u32::from_be_bytes(length_buf) as usize;
                        if msg_len == 0 {
                            // Keep-alive
                            continue;
                        }
                        if msg_len > 1 << 20 {
                            return Err("Message too large".into());
                        }
                        let mut msg_buf = vec![0u8; msg_len];
                        timeout(Duration::from_secs(30), reader.read_exact(&mut msg_buf))
                            .await
                            .map_err(|_| "Message read timeout".to_string())?
                            .map_err(|e| format!("Message read error: {}", e))?;

                        match decode_message(&msg_buf)? {
                            Message::Choke => {
                                log::debug!("Peer {} choked us", addr);
                                let _ = event_tx.send(PeerEvent::Choked { addr });
                            }
                            Message::Unchoke => {
                                let _ = event_tx.send(PeerEvent::Unchoked { addr });
                            }
                            Message::Bitfield(bf) => {
                                let _ = event_tx.send(PeerEvent::Bitfield {
                                    addr,
                                    bitfield: bf,
                                });
                            }
                            Message::Have(index) => {
                                let _ = event_tx.send(PeerEvent::Have {
                                    addr,
                                    piece_index: index,
                                });
                            }
                            Message::Piece(piece) => {
                                let data_len = piece.data.len() as u64;
                                let _ = event_tx.send(PeerEvent::PieceReceived {
                                    addr,
                                    index: piece.index,
                                    begin: piece.begin,
                                    data: piece.data,
                                    interface_name: interface_name.clone(),
                                });
                                let _ = event_tx.send(PeerEvent::BytesDownloaded {
                                    interface_name: interface_name.clone(),
                                    bytes: data_len,
                                });
                            }
                            Message::Extended(id, payload) => {
                                let _ = event_tx.send(PeerEvent::ExtendedMessage {
                                    addr,
                                    id,
                                    payload,
                                });
                            }
                            _ => {}
                        }
                    }
                    Ok(Err(_)) | Err(_) => {
                        return Ok(());
                    }
                }
            }
            // Handle commands from engine
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(PeerCommand::RequestBlock { index, begin, length }) => {
                        let msg = encode_message(&Message::Request(BlockRequest {
                            index,
                            begin,
                            length,
                        }));
                        if writer.write_all(&msg).await.is_err() {
                            return Ok(());
                        }
                    }
                    Some(PeerCommand::CancelBlock { index, begin, length }) => {
                        let msg = encode_message(&Message::Cancel(BlockRequest {
                            index,
                            begin,
                            length,
                        }));
                        let _ = writer.write_all(&msg).await;
                    }
                    Some(PeerCommand::SendInterested) => {
                        let msg = encode_message(&Message::Interested);
                        let _ = writer.write_all(&msg).await;
                    }
                    Some(PeerCommand::SendExtendedMessage { id, payload }) => {
                        let msg = encode_message(&Message::Extended(id, payload));
                        let _ = writer.write_all(&msg).await;
                    }
                    Some(PeerCommand::Disconnect) | None => {
                        return Ok(());
                    }
                }
            }
        }
    }
}
