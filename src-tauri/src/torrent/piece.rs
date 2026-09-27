use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use tokio::fs;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use serde::{Deserialize, Serialize};

use super::protocol::BLOCK_SIZE;
use super::torrent_file::TorrentMetainfo;

/// Manages piece downloading, verification, and disk I/O
#[derive(Debug)]
pub struct PieceManager {
    pub metainfo: TorrentMetainfo,
    pub download_dir: PathBuf,
    pub completed_pieces: HashSet<u32>,
    pub in_progress: HashMap<u32, PieceProgress>,
    pub total_pieces: u32,
    pub selected_pieces: Option<HashSet<u32>>,
    pub selected_files: Option<Vec<String>>,
}

#[derive(Debug)]
pub struct PieceProgress {
    pub blocks_received: HashSet<u32>, // block offsets received
    pub blocks_requested: HashSet<u32>, // block offsets requested
    pub data: Vec<u8>,
    pub total_blocks: u32,
}

impl PieceProgress {
    pub fn remaining_blocks(&self) -> u32 {
        self.total_blocks - self.blocks_received.len() as u32
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PieceStats {
    pub total_pieces: u32,
    pub completed_pieces: u32,
    pub in_progress_pieces: u32,
}

impl PieceManager {
    pub fn new(metainfo: TorrentMetainfo, download_dir: PathBuf) -> Self {
        let total_pieces = metainfo.pieces.len() as u32;
        PieceManager {
            metainfo,
            download_dir,
            completed_pieces: HashSet::new(),
            in_progress: HashMap::new(),
            total_pieces,
            selected_pieces: None,
            selected_files: None,
        }
    }

    pub fn set_selected_files(&mut self, selected_files: &[String]) {
        self.selected_files = Some(selected_files.to_vec());
        if selected_files.is_empty() {
            self.selected_pieces = Some(HashSet::new());
            return;
        }
        
        let mut selected = HashSet::new();
        let mut current_offset = 0u64;
        let piece_len = self.metainfo.piece_length;

        for file in &self.metainfo.files {
            let file_start = current_offset;
            let file_end = current_offset + file.length;
            
            // Convert PathBuf to string for matching against selected_files (which are sent as strings from frontend)
            let file_path_str = file.path.to_string_lossy().to_string();

            if selected_files.contains(&file_path_str) {
                let start_piece = (file_start / piece_len) as u32;
                // Use saturating sub to avoid underflow if length is 0
                let end_piece = (file_end.saturating_sub(1) / piece_len) as u32;
                
                for p in start_piece..=end_piece {
                    selected.insert(p);
                }
            }
            
            current_offset = file_end;
        }

        self.selected_pieces = Some(selected);
    }

    pub fn piece_length(&self, index: u32) -> u32 {
        if self.total_pieces == 0 {
            return 0;
        }
        let total = self.metainfo.total_size;
        let pl = self.metainfo.piece_length;
        if index as u64 == (self.total_pieces - 1) as u64 {
            let remaining = total % pl;
            if remaining == 0 {
                pl as u32
            } else {
                remaining as u32
            }
        } else {
            pl as u32
        }
    }

    /// Get number of blocks in a piece
    pub fn blocks_in_piece(&self, index: u32) -> u32 {
        let pl = self.piece_length(index);
        (pl + BLOCK_SIZE - 1) / BLOCK_SIZE
    }

    /// Get the next piece index to download (not completed, not in progress)
    /// Uses rarest-first strategy if peer bitfields are available
    pub fn next_piece(&self, peer_bitfield: &[u8]) -> Option<u32> {
        for i in 0..self.total_pieces {
            if let Some(selected) = &self.selected_pieces {
                if !selected.contains(&i) {
                    continue;
                }
            }
            if self.completed_pieces.contains(&i) {
                continue;
            }
            if self.in_progress.contains_key(&i) {
                continue;
            }
            // Check if peer has this piece
            let byte_index = (i / 8) as usize;
            let bit_index = 7 - (i % 8);
            if byte_index < peer_bitfield.len() && (peer_bitfield[byte_index] >> bit_index) & 1 == 1 {
                return Some(i);
            }
        }
        // Also try in-progress pieces that this peer has
        for i in 0..self.total_pieces {
            if let Some(selected) = &self.selected_pieces {
                if !selected.contains(&i) {
                    continue;
                }
            }
            if self.completed_pieces.contains(&i) {
                continue;
            }
            if !self.in_progress.contains_key(&i) {
                continue;
            }
            let byte_index = (i / 8) as usize;
            let bit_index = 7 - (i % 8);
            if byte_index < peer_bitfield.len() && (peer_bitfield[byte_index] >> bit_index) & 1 == 1 {
                return Some(i);
            }
        }
        None
    }

    /// Start downloading a piece - initialize progress tracking
    pub fn start_piece(&mut self, index: u32) {
        if !self.in_progress.contains_key(&index) {
            let piece_len = self.piece_length(index);
            let total_blocks = self.blocks_in_piece(index);
            self.in_progress.insert(
                index,
                PieceProgress {
                    blocks_received: HashSet::new(),
                    blocks_requested: HashSet::new(),
                    data: vec![0u8; piece_len as usize],
                    total_blocks,
                },
            );
        }
    }

    /// Get next block request for a piece
    pub fn next_block(&mut self, piece_index: u32) -> Option<(u32, u32)> {
        let piece_len = self.piece_length(piece_index);
        if let Some(progress) = self.in_progress.get_mut(&piece_index) {
            for block_offset in (0..piece_len).step_by(BLOCK_SIZE as usize) {
                if !progress.blocks_received.contains(&block_offset) && !progress.blocks_requested.contains(&block_offset) {
                    progress.blocks_requested.insert(block_offset);
                    let block_len = std::cmp::min(BLOCK_SIZE, piece_len - block_offset);
                    return Some((block_offset, block_len));
                }
            }
        }
        None
    }

    /// Receive a block of data for a piece
    pub fn receive_block(&mut self, piece_index: u32, begin: u32, data: &[u8]) -> bool {
        if let Some(progress) = self.in_progress.get_mut(&piece_index) {
            let start = begin as usize;
            let end = start + data.len();
            if end <= progress.data.len() {
                progress.data[start..end].copy_from_slice(data);
                progress.blocks_received.insert(begin);
            }
            // Check if piece is complete
            progress.blocks_received.len() as u32 >= progress.total_blocks
        } else {
            false
        }
    }

    /// Verify a completed piece against its hash
    pub fn verify_piece(&self, index: u32) -> bool {
        if let Some(progress) = self.in_progress.get(&index) {
            let hash: [u8; 20] = Sha1::digest(&progress.data).into();
            if (index as usize) < self.metainfo.pieces.len() {
                hash == self.metainfo.pieces[index as usize]
            } else {
                false
            }
        } else {
            false
        }
    }

    /// Write a verified piece to disk
    pub async fn write_piece_to_disk(&mut self, index: u32) -> Result<(), String> {
        let piece_data = if let Some(progress) = self.in_progress.get(&index) {
            progress.data.clone()
        } else {
            return Err("Piece not in progress".into());
        };

        let piece_offset = index as u64 * self.metainfo.piece_length;
        let piece_len = piece_data.len() as u64;

        // For multi-file torrents, we need to figure out which file(s) this piece spans
        let base_dir = self.download_dir.join(&self.metainfo.name);
        let mut current_offset = 0u64;

        for file_entry in &self.metainfo.files {
            let file_start = current_offset;
            let file_end = current_offset + file_entry.length;

            // Check if this piece overlaps with this file
            if piece_offset < file_end && piece_offset + piece_len > file_start {
                let file_path = if self.metainfo.files.len() == 1 {
                    base_dir.clone()
                } else {
                    base_dir.join(&file_entry.path)
                };

                // Create parent directories
                if let Some(parent) = file_path.parent() {
                    fs::create_dir_all(parent)
                        .await
                        .map_err(|e| format!("Failed to create dir: {}", e))?;
                }

                // Calculate the portion of the piece that goes into this file
                let write_start_in_piece = if piece_offset >= file_start {
                    0u64
                } else {
                    file_start - piece_offset
                };

                let write_start_in_file = if piece_offset >= file_start {
                    piece_offset - file_start
                } else {
                    0
                };

                let write_end_in_piece = std::cmp::min(piece_len, file_end - piece_offset);
                let data_slice = &piece_data[write_start_in_piece as usize..write_end_in_piece as usize];

                // Open/create file and write
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .open(&file_path)
                    .await
                    .map_err(|e| format!("Failed to open file: {}", e))?;

                // Ensure file is large enough
                let metadata = file.metadata().await.ok();
                let current_size = metadata.map(|m| m.len()).unwrap_or(0);
                if current_size < file_entry.length {
                    file.set_len(file_entry.length)
                        .await
                        .map_err(|e| format!("Failed to set file length: {}", e))?;
                }

                file.seek(std::io::SeekFrom::Start(write_start_in_file))
                    .await
                    .map_err(|e| format!("Failed to seek: {}", e))?;

                file.write_all(data_slice)
                    .await
                    .map_err(|e| format!("Failed to write: {}", e))?;

                file.flush()
                    .await
                    .map_err(|e| format!("Failed to flush: {}", e))?;
            }

            current_offset = file_end;
        }

        // Mark as completed
        self.completed_pieces.insert(index);
        self.in_progress.remove(&index);
        Ok(())
    }

    /// Get current download statistics
    pub fn stats(&self) -> PieceStats {
        PieceStats {
            total_pieces: self.total_pieces,
            completed_pieces: self.completed_pieces.len() as u32,
            in_progress_pieces: self.in_progress.len() as u32,
        }
    }

    /// Check if all pieces have been downloaded
    pub fn is_complete(&self) -> bool {
        if self.total_pieces == 0 {
            return false;
        }
        if let Some(selected) = &self.selected_pieces {
            !selected.is_empty() && selected.iter().all(|i| self.completed_pieces.contains(i))
        } else {
            self.completed_pieces.len() as u32 >= self.total_pieces
        }
    }

    /// Check if we are in endgame mode (e.g., > 98% complete)
    pub fn is_endgame(&self) -> bool {
        let completed = self.completed_pieces.len() as f64;
        let total = self.total_pieces as f64;
        if total == 0.0 {
            return false;
        }
        (completed / total) >= 0.98
    }

    /// Generate bitfield for this download
    pub fn bitfield(&self) -> Vec<u8> {
        let num_bytes = (self.total_pieces as usize + 7) / 8;
        let mut bitfield = vec![0u8; num_bytes];
        for &piece_idx in &self.completed_pieces {
            let byte_index = (piece_idx / 8) as usize;
            let bit_index = 7 - (piece_idx % 8);
            if byte_index < bitfield.len() {
                bitfield[byte_index] |= 1 << bit_index;
            }
        }
        bitfield
    }
}
