import React from 'react';
import { TorrentInfo, formatSpeed, formatBytes } from '../lib/tauri';
import './StatsBar.css';

interface StatsBarProps {
  torrents: TorrentInfo[];
}

const StatsBar: React.FC<StatsBarProps> = ({ torrents }) => {
  const totalDown = torrents.reduce((sum, t) => sum + t.download_speed, 0);
  const totalUp = torrents.reduce((sum, t) => sum + t.upload_speed, 0);
  const totalPeers = torrents.reduce((sum, t) => sum + t.peers_connected, 0);
  const totalDownloaded = torrents.reduce((sum, t) => sum + t.downloaded, 0);

  return (
    <div className="stats-bar glass">
      <div className="stat-item">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="var(--color-success)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <polyline points="7 10 12 15 17 10" />
          <line x1="12" y1="15" x2="12" y2="3" />
        </svg>
        <span className="stat-label">Down:</span>
        <span className="stat-value down">{formatSpeed(totalDown)}</span>
      </div>
      <div className="stat-divider" />
      <div className="stat-item">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="var(--accent-primary)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <polyline points="17 14 12 9 7 14" />
          <line x1="12" y1="9" x2="12" y2="21" />
        </svg>
        <span className="stat-label">Up:</span>
        <span className="stat-value up">{formatSpeed(totalUp)}</span>
      </div>
      <div className="stat-divider" />
      <div className="stat-item">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="var(--text-tertiary)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2" />
          <circle cx="9" cy="7" r="4" />
          <path d="M23 21v-2a4 4 0 0 0-3-3.87" />
          <path d="M16 3.13a4 4 0 0 1 0 7.75" />
        </svg>
        <span className="stat-label">Peers:</span>
        <span className="stat-value">{totalPeers}</span>
      </div>
      <div className="stat-divider" />
      <div className="stat-item">
        <span className="stat-label">Total:</span>
        <span className="stat-value">{formatBytes(totalDownloaded)}</span>
      </div>
    </div>
  );
};

export default StatsBar;
