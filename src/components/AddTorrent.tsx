import React, { useCallback, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import './AddTorrent.css';

interface AddTorrentProps {
  onAddTorrent: (filePath: string) => void;
  onAddMagnet?: (magnetUri: string) => void;
}

const AddTorrent: React.FC<AddTorrentProps> = ({ onAddTorrent, onAddMagnet }) => {
  const [showMagnetInput, setShowMagnetInput] = useState(false);
  const [magnetUri, setMagnetUri] = useState('');

  const handleClick = useCallback(async () => {
    try {
      const selected = await open({
        multiple: false,
        filters: [
          {
            name: 'Torrent Files',
            extensions: ['torrent'],
          },
        ],
      });

      if (selected && typeof selected === 'string') {
        onAddTorrent(selected);
      } else if (selected && typeof selected === 'object' && 'path' in selected) {
        onAddTorrent((selected as any).path);
      }
    } catch (err) {
      console.error('Failed to open file dialog:', err);
    }
  }, [onAddTorrent]);



  const handleMagnetSubmit = useCallback((e: React.FormEvent) => {
    e.preventDefault();
    if (magnetUri.trim() && magnetUri.startsWith('magnet:?') && onAddMagnet) {
      onAddMagnet(magnetUri.trim());
      setMagnetUri('');
      setShowMagnetInput(false);
    }
  }, [magnetUri, onAddMagnet]);

  return (
    <div className="add-torrent-area">
      {showMagnetInput ? (
        <form className="magnet-input-form" onSubmit={handleMagnetSubmit}>
          <input
            type="text"
            className="magnet-input"
            placeholder="Paste magnet link here..."
            value={magnetUri}
            onChange={(e) => setMagnetUri(e.target.value)}
            autoFocus
          />
          <button type="submit" className="btn-primary" disabled={!magnetUri.trim()}>Add</button>
          <button type="button" className="btn-secondary" onClick={() => setShowMagnetInput(false)}>Cancel</button>
        </form>
      ) : (
        <>
          <button className="btn-secondary add-btn" onClick={() => setShowMagnetInput(true)} title="Add Magnet Link">
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
              <path d="M12 2v20M17 5H9.5a3.5 3.5 0 0 0 0 7h5a3.5 3.5 0 0 1 0 7H6" />
            </svg>
            Magnet
          </button>
          <button className="btn-primary add-btn" onClick={handleClick} title="Add Torrent File">
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
              <line x1="12" y1="5" x2="12" y2="19" />
              <line x1="5" y1="12" x2="19" y2="12" />
            </svg>
            File
          </button>
        </>
      )}
    </div>
  );
};

export default AddTorrent;
