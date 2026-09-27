import React, { useState } from 'react';
import { api, TorrentInfo, formatBytes, formatSpeed, formatEta, getStatusLabel, getStatusColor } from '../lib/tauri';
import './TorrentItem.css';

interface TorrentItemProps {
  torrent: TorrentInfo;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onRemove: (id: string) => void;
}

const TorrentItem: React.FC<TorrentItemProps> = ({ torrent, onPause, onResume, onRemove }) => {
  const [isExpanded, setIsExpanded] = useState(false);
  const [selectedFiles, setSelectedFiles] = useState<Set<string>>(new Set());

  React.useEffect(() => {
    if (torrent.selected_files) {
      setSelectedFiles(new Set(torrent.selected_files));
    } else if (torrent.files) {
      setSelectedFiles(new Set(torrent.files.map((f) => f.path)));
    }
  }, [torrent.selected_files, torrent.files]);

  const toggleFile = async (path: string) => {
    const next = new Set(selectedFiles);
    if (next.has(path)) {
      next.delete(path);
    } else {
      next.add(path);
    }
    setSelectedFiles(next);
    try {
      await api.updateTorrentFiles(torrent.id, Array.from(next));
    } catch (err) {
      console.error('Failed to update selected files:', err);
    }
  };

  const statusLabel = getStatusLabel(torrent.status);
  const statusColor = getStatusColor(torrent.status);
  const isDownloading = statusLabel === 'Downloading';
  const isPaused = statusLabel === 'Paused';
  const isComplete = statusLabel === 'Complete' || statusLabel === 'Seeding';
  const isError = statusLabel.startsWith('Error');

  return (
    <div className={`torrent-item glass-card animate-fade-in ${isDownloading ? 'downloading' : ''} ${isComplete ? 'complete' : ''} ${isExpanded ? 'expanded' : ''}`}>
      <div className="torrent-main" onClick={() => setIsExpanded(!isExpanded)}>
        <div className="torrent-info">
          <div className="torrent-name-row">
            <div className="torrent-icon">
              {isComplete ? (
                <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="var(--color-success)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                  <path d="M22 11.08V12a10 10 0 1 1-5.93-9.14" />
                  <polyline points="22 4 12 14.01 9 11.01" />
                </svg>
              ) : isError ? (
                <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="var(--color-error)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                  <circle cx="12" cy="12" r="10" />
                  <line x1="15" y1="9" x2="9" y2="15" />
                  <line x1="9" y1="9" x2="15" y2="15" />
                </svg>
              ) : (
                <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="var(--accent-primary)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                  <path d="M13 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z" />
                  <polyline points="13 2 13 9 20 9" />
                </svg>
              )}
            </div>
            <h3 className="torrent-name" title={torrent.name}>{torrent.name}</h3>
            <span className="torrent-status-badge" style={{
              background: `${statusColor}18`,
              color: statusColor,
            }}>
              {isDownloading && <span className="status-dot" style={{ background: statusColor }} />}
              {statusLabel}
            </span>
          </div>

          <div className="torrent-progress-section">
            <div className="progress-bar-container">
              <div
                className={`progress-bar-fill ${isDownloading ? 'active' : ''} ${isComplete ? 'complete' : ''}`}
                style={{ width: `${Math.min(torrent.progress, 100)}%` }}
              />
            </div>
            <span className="progress-text">{torrent.progress.toFixed(1)}%</span>
          </div>

          <div className="torrent-details">
            <div className="detail-group">
              <span className="detail-item">
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                  <polyline points="7 10 12 15 17 10" />
                  <line x1="12" y1="15" x2="12" y2="3" />
                </svg>
                {formatSpeed(torrent.download_speed)}
              </span>
              <span className="detail-item">
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                  <polyline points="17 14 12 9 7 14" />
                  <line x1="12" y1="9" x2="12" y2="21" />
                </svg>
                {formatSpeed(torrent.upload_speed)}
              </span>
              <span className="detail-item">
                {formatBytes(torrent.downloaded)} / {formatBytes(torrent.total_size)}
              </span>
              <span className="detail-item">
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                  <path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2" />
                  <circle cx="9" cy="7" r="4" />
                  <path d="M23 21v-2a4 4 0 0 0-3-3.87" />
                  <path d="M16 3.13a4 4 0 0 1 0 7.75" />
                </svg>
                {torrent.peers_connected}/{torrent.peers_total}
              </span>
              {isDownloading && (
                <span className="detail-item eta">
                  ETA: {formatEta(torrent.total_size, torrent.downloaded, torrent.download_speed)}
                </span>
              )}
            </div>

            <div className="torrent-actions">
              {isDownloading || statusLabel === 'Queued' ? (
                <button className="btn-icon" onClick={(e) => { e.stopPropagation(); onPause(torrent.id); }} title="Pause">
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor">
                    <rect x="6" y="4" width="4" height="16" rx="1" />
                    <rect x="14" y="4" width="4" height="16" rx="1" />
                  </svg>
                </button>
              ) : isPaused ? (
                <button className="btn-icon" onClick={(e) => { e.stopPropagation(); onResume(torrent.id); }} title="Resume">
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor">
                    <polygon points="5 3 19 12 5 21 5 3" />
                  </svg>
                </button>
              ) : null}
              <button className="btn-icon btn-remove" onClick={(e) => { e.stopPropagation(); onRemove(torrent.id); }} title="Remove">
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                  <polyline points="3 6 5 6 21 6" />
                  <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
                </svg>
              </button>
            </div>
          </div>
        </div>
      </div>
      
      {isExpanded && (
        <div className="torrent-expanded-details animate-fade-in">
          <div className="details-grid">
            <div className="details-section">
              <h4>Transfer Info</h4>
              <p><span>Downloaded:</span> {formatBytes(torrent.downloaded)}</p>
              <p><span>Uploaded:</span> {formatBytes(torrent.uploaded)}</p>
              <p><span>Download Speed:</span> {formatSpeed(torrent.download_speed)}</p>
              <p><span>Upload Speed:</span> {formatSpeed(torrent.upload_speed)}</p>
              <p><span>ETA:</span> {isDownloading ? formatEta(torrent.total_size, torrent.downloaded, torrent.download_speed) : 'N/A'}</p>
              <p><span>Peers (Conn/Total):</span> {torrent.peers_connected} / {torrent.peers_total}</p>
              <p><span>Swarm (Seed/Leech):</span> {torrent.seeders || 0} / {torrent.leechers || 0}</p>
            </div>
            
            <div className="details-section">
              <h4>Interface Speeds</h4>
              {torrent.speeds_by_iface && Object.keys(torrent.speeds_by_iface).length > 0 ? (
                Object.entries(torrent.speeds_by_iface).map(([iface, speed]) => (
                  <p key={iface}><span>{iface}:</span> {formatSpeed(speed)}</p>
                ))
              ) : (
                <p className="text-muted">No active interface traffic.</p>
              )}
            </div>
            
            <div className="details-section">
              <h4>General Info</h4>
              <p><span>Hash:</span> <span className="mono">{torrent.info_hash || 'Unknown'}</span></p>
              <p><span>Added On:</span> {torrent.added_at ? new Date(torrent.added_at).toLocaleString() : 'Unknown'}</p>
              <p><span>Save Path:</span> {torrent.download_dir || 'Unknown'}</p>
              <p><span>Pieces:</span> {torrent.completed_pieces} / {torrent.total_pieces} (Size: {formatBytes(torrent.piece_length)})</p>
            </div>

            <div className="details-section span-full">
              <h4>Trackers</h4>
              {torrent.trackers && torrent.trackers.length > 0 ? (
                <ul className="tracker-list">
                  {torrent.trackers.map((tr, idx) => (
                    <li key={idx} className="mono">{tr}</li>
                  ))}
                </ul>
              ) : (
                <p className="text-muted">No trackers available</p>
              )}
            </div>
            
            <div className="details-section span-full">
              <h4>Files</h4>
              {torrent.files && torrent.files.length > 0 ? (
                <div className="files-list">
                  {torrent.files.map((file, idx) => (
                    <label key={idx} className="file-item file-checkbox">
                      <input 
                        type="checkbox" 
                        checked={selectedFiles.has(file.path)}
                        onChange={() => toggleFile(file.path)}
                        onClick={(e) => e.stopPropagation()} // Prevent toggling row expansion
                      />
                      <span className="file-path">{file.path}</span>
                      <span className="file-size">{formatBytes(file.length)}</span>
                    </label>
                  ))}
                </div>
              ) : (
                <p className="text-muted">Metadata not available yet.</p>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};

export default TorrentItem;
