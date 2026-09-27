use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use parking_lot::Mutex;
use tokio::fs;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::sync::Notify;

use super::torrent_file::TorrentMetainfo;

/// A write request for the disk cache
#[derive(Debug)]
pub struct WriteRequest {
    pub piece_index: u32,
    pub data: Vec<u8>,
    pub metainfo: TorrentMetainfo,
    pub download_dir: PathBuf,
}

/// Result of a disk write operation
#[derive(Debug)]
pub enum WriteResult {
    Success { piece_index: u32 },
    Failure { piece_index: u32, error: String },
}

/// Async disk cache that buffers verified pieces in RAM and flushes to disk
/// in batches via a background task. This prevents disk I/O from stalling
/// the network download pipeline.
pub struct DiskCache {
    tx: mpsc::UnboundedSender<WriteRequest>,
    result_rx: Arc<Mutex<mpsc::UnboundedReceiver<WriteResult>>>,
    /// Current bytes buffered (approximate)
    buffered_bytes: Arc<std::sync::atomic::AtomicU64>,
    /// Maximum buffer size in bytes (default 64MB)
    max_buffer_bytes: u64,
}

impl DiskCache {
    /// Create a new disk cache with the given max buffer size.
    /// Spawns a background flusher task.
    pub fn new(max_buffer_mb: u64) -> Self {
        let max_buffer_bytes = max_buffer_mb * 1024 * 1024;
        let (tx, rx) = mpsc::unbounded_channel::<WriteRequest>();
        let (result_tx, result_rx) = mpsc::unbounded_channel::<WriteResult>();
        let buffered_bytes = Arc::new(std::sync::atomic::AtomicU64::new(0));

        let buffered_clone = buffered_bytes.clone();

        // Spawn the background flusher
        tokio::spawn(async move {
            disk_flusher(rx, result_tx, buffered_clone).await;
        });

        DiskCache {
            tx,
            result_rx: Arc::new(Mutex::new(result_rx)),
            buffered_bytes,
            max_buffer_bytes,
        }
    }

    /// Queue a verified piece for writing to disk.
    /// This returns immediately — the actual I/O happens in the background.
    pub fn queue_write(&self, request: WriteRequest) {
        let data_len = request.data.len() as u64;
        self.buffered_bytes
            .fetch_add(data_len, std::sync::atomic::Ordering::Relaxed);
        let _ = self.tx.send(request);
    }

    /// Poll for completed write results (non-blocking).
    /// Returns all available results.
    pub fn poll_results(&self) -> Vec<WriteResult> {
        let mut results = Vec::new();
        let mut rx = self.result_rx.lock();
        while let Ok(result) = rx.try_recv() {
            results.push(result);
        }
        results
    }

    /// Get current buffer utilization as a percentage
    pub fn buffer_utilization(&self) -> f64 {
        let current = self.buffered_bytes.load(std::sync::atomic::Ordering::Relaxed);
        if self.max_buffer_bytes == 0 {
            return 0.0;
        }
        (current as f64 / self.max_buffer_bytes as f64) * 100.0
    }

    /// Check if the cache is under pressure (>75% full)
    pub fn is_under_pressure(&self) -> bool {
        let current = self.buffered_bytes.load(std::sync::atomic::Ordering::Relaxed);
        current > (self.max_buffer_bytes * 3 / 4)
    }
}

/// Background task that drains the write queue and flushes pieces to disk.
/// Batches writes when possible for efficiency.
async fn disk_flusher(
    mut rx: mpsc::UnboundedReceiver<WriteRequest>,
    result_tx: mpsc::UnboundedSender<WriteResult>,
    buffered_bytes: Arc<std::sync::atomic::AtomicU64>,
) {
    // Collect up to 16 pieces before writing, or flush every 2 seconds
    let mut batch: VecDeque<WriteRequest> = VecDeque::new();

    loop {
        // Try to fill the batch
        let req = if batch.is_empty() {
            // Block until we get at least one request
            match rx.recv().await {
                Some(r) => Some(r),
                None => break, // Channel closed
            }
        } else {
            // Non-blocking drain of additional requests
            match rx.try_recv() {
                Ok(r) => Some(r),
                Err(_) => None,
            }
        };

        if let Some(r) = req {
            batch.push_back(r);
            // Try to drain more without blocking (up to batch size)
            while batch.len() < 16 {
                match rx.try_recv() {
                    Ok(r) => batch.push_back(r),
                    Err(_) => break,
                }
            }
        }

        // Flush the batch
        while let Some(request) = batch.pop_front() {
            let data_len = request.data.len() as u64;
            let piece_index = request.piece_index;

            let result = write_piece_to_disk_inner(
                piece_index,
                &request.data,
                &request.metainfo,
                &request.download_dir,
            )
            .await;

            // Decrement buffered bytes
            buffered_bytes.fetch_sub(data_len, std::sync::atomic::Ordering::Relaxed);

            let write_result = match result {
                Ok(()) => WriteResult::Success { piece_index },
                Err(e) => WriteResult::Failure {
                    piece_index,
                    error: e,
                },
            };

            let _ = result_tx.send(write_result);
        }
    }
}

/// Actually write a piece to the correct file(s) on disk
async fn write_piece_to_disk_inner(
    index: u32,
    piece_data: &[u8],
    metainfo: &TorrentMetainfo,
    download_dir: &PathBuf,
) -> Result<(), String> {
    let piece_offset = index as u64 * metainfo.piece_length;
    let piece_len = piece_data.len() as u64;

    let base_dir = download_dir.join(&metainfo.name);
    let mut current_offset = 0u64;

    for file_entry in &metainfo.files {
        let file_start = current_offset;
        let file_end = current_offset + file_entry.length;

        if piece_offset < file_end && piece_offset + piece_len > file_start {
            let file_path = if metainfo.files.len() == 1 {
                base_dir.clone()
            } else {
                base_dir.join(&file_entry.path)
            };

            if let Some(parent) = file_path.parent() {
                fs::create_dir_all(parent)
                    .await
                    .map_err(|e| format!("Failed to create dir: {}", e))?;
            }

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
            let data_slice =
                &piece_data[write_start_in_piece as usize..write_end_in_piece as usize];

            let mut file = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .open(&file_path)
                .await
                .map_err(|e| format!("Failed to open file: {}", e))?;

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

    Ok(())
}
