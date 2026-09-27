import React, { useState, useEffect } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { api, ParsedTorrentInfo, formatBytes } from '../lib/tauri';
import './AddTorrentDialog.css';

interface AddTorrentDialogProps {
  filePath?: string;
  magnetUri?: string;
  onConfirm: (downloadDir: string | undefined, selectedFiles: string[] | undefined) => void;
  onCancel: () => void;
}

const AddTorrentDialog: React.FC<AddTorrentDialogProps> = ({ filePath, magnetUri, onConfirm, onCancel }) => {
  const [parsed, setParsed] = useState<ParsedTorrentInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [downloadDir, setDownloadDir] = useState<string>('');
  const [selectedFiles, setSelectedFiles] = useState<Set<string>>(new Set());

  useEffect(() => {
    if (magnetUri) {
      // For magnet links, we don't have metadata yet, so just allow setting dir
      return;
    }
    
    if (filePath) {
      const parse = async () => {
        try {
          const info = await api.parseTorrentFile(filePath);
          setParsed(info);
          setSelectedFiles(new Set(info.files.map((f) => f.path)));
        } catch (err: any) {
          setError(err.message || String(err));
        }
      };
      parse();
    }
  }, [filePath, magnetUri]);

  const handleBrowse = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: false,
      });
      if (selected && typeof selected === 'string') {
        setDownloadDir(selected);
      }
    } catch (err) {
      console.error('Failed to select directory', err);
    }
  };

  const toggleFile = (path: string) => {
    const next = new Set(selectedFiles);
    if (next.has(path)) {
      next.delete(path);
    } else {
      next.add(path);
    }
    setSelectedFiles(next);
  };

  const selectAll = () => {
    if (parsed) setSelectedFiles(new Set(parsed.files.map((f) => f.path)));
  };

  const deselectAll = () => {
    setSelectedFiles(new Set());
  };

  const handleConfirm = () => {
    onConfirm(downloadDir || undefined, Array.from(selectedFiles));
  };

  if (error) {
    return (
      <div className="modal-overlay">
        <div className="modal-content glass-card">
          <h2 className="modal-title text-error">Failed to Parse Torrent</h2>
          <p className="modal-desc">{error}</p>
          <div className="modal-actions">
            <button className="btn-secondary" onClick={onCancel}>Close</button>
          </div>
        </div>
      </div>
    );
  }

  if (!parsed && !magnetUri) {
    return (
      <div className="modal-overlay">
        <div className="modal-content glass-card">
          <h2 className="modal-title">Parsing Torrent...</h2>
          <div className="loading-spinner animate-spin" />
        </div>
      </div>
    );
  }

  return (
    <div className="modal-overlay">
      <div className="modal-content glass-card lg">
        <h2 className="modal-title">{magnetUri ? 'Add Magnet Link' : 'Add Torrent'}</h2>
        {!magnetUri && parsed && (
          <p className="modal-subtitle">{parsed.name} - {formatBytes(parsed.total_size)}</p>
        )}

        <div className="form-group">
          <label>Download Location</label>
          <div className="dir-picker">
            <input 
              type="text" 
              value={downloadDir} 
              onChange={(e) => setDownloadDir(e.target.value)} 
              placeholder="Default Downloads Directory"
            />
            <button className="btn-secondary" onClick={handleBrowse}>Browse</button>
          </div>
        </div>

        {!magnetUri && parsed && (
          <div className="form-group">
            <div className="files-header">
              <label>Select Files to Download</label>
              <div className="files-actions">
                <button type="button" onClick={selectAll}>Select All</button>
                <button type="button" onClick={deselectAll}>Deselect All</button>
              </div>
            </div>
            <div className="files-list-selector">
              {parsed.files.map((f) => (
                <label key={f.path} className="file-checkbox">
                  <input 
                    type="checkbox" 
                    checked={selectedFiles.has(f.path)} 
                    onChange={() => toggleFile(f.path)} 
                  />
                  <span className="file-path">{f.path}</span>
                  <span className="file-size">{formatBytes(f.length)}</span>
                </label>
              ))}
            </div>
          </div>
        )}

        <div className="modal-actions">
          <button className="btn-secondary" onClick={onCancel}>Cancel</button>
          <button 
            className="btn-primary" 
            onClick={handleConfirm} 
            disabled={!magnetUri && selectedFiles.size === 0}
          >
            Add
          </button>
        </div>
      </div>
    </div>
  );
};

export default AddTorrentDialog;
