import React from 'react';
import { TorrentInfo } from '../lib/tauri';
import TorrentItem from './TorrentItem';
import './TorrentList.css';

interface TorrentListProps {
  torrents: TorrentInfo[];
  filter: string;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onRemove: (id: string) => void;
}

const TorrentList: React.FC<TorrentListProps> = ({
  torrents,
  filter,
  onPause,
  onResume,
  onRemove,
}) => {
  const filtered = torrents.filter((t) => {
    const status = typeof t.status === 'string' ? t.status : 'Error';
    switch (filter) {
      case 'downloading':
        return status === 'Downloading' || status === 'Queued';
      case 'completed':
        return status === 'Complete' || status === 'Seeding';
      default:
        return true;
    }
  });

  if (filtered.length === 0) {
    return (
      <div className="empty-state animate-fade-in">
        <div className="empty-icon">
          <svg width="64" height="64" viewBox="0 0 24 24" fill="none" stroke="var(--text-muted)" strokeWidth="1" strokeLinecap="round" strokeLinejoin="round">
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
            <polyline points="7 10 12 15 17 10" />
            <line x1="12" y1="15" x2="12" y2="3" />
          </svg>
        </div>
        <h2 className="empty-title">No Torrents</h2>
        <p className="empty-description">
          Click <strong>"Add Torrent"</strong> to get started.<br />
          Drop a <code>.torrent</code> file to begin downloading.
        </p>
      </div>
    );
  }

  return (
    <div className="torrent-list">
      {filtered.map((torrent) => (
        <TorrentItem
          key={torrent.id}
          torrent={torrent}
          onPause={onPause}
          onResume={onResume}
          onRemove={onRemove}
        />
      ))}
    </div>
  );
};

export default TorrentList;
