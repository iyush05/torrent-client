import { invoke } from '@tauri-apps/api/core';

export interface TorrentInfo {
  id: string;
  name: string;
  status: TorrentStatus;
  total_size: number;
  downloaded: number;
  uploaded: number;
  progress: number;
  download_speed: number;
  upload_speed: number;
  peers_connected: number;
  peers_total: number;
  total_pieces: number;
  completed_pieces: number;
  download_dir: string;
  added_at: string;
  info_hash: string;
  piece_length: number;
  files: TorrentFileEntry[];
  trackers: string[];
  seeders: number;
  leechers: number;
  speeds_by_iface: Record<string, number>;
  selected_files?: string[];
}

export interface TorrentFileEntry {
  path: string;
  length: number;
}

export interface ParsedTorrentInfo {
  name: string;
  total_size: number;
  files: TorrentFileEntry[];
}

export type TorrentStatus =
  | 'Queued'
  | 'Checking'
  | 'Downloading'
  | 'Seeding'
  | 'Paused'
  | 'Complete'
  | { Error: string };

export interface NetInterface {
  name: string;
  ip: string;
  mac: string | null;
  interface_type: 'Ethernet' | 'WiFi' | 'Loopback' | 'VPN' | 'Other';
  enabled: boolean;
  bytes_downloaded: number;
  bytes_uploaded: number;
  current_speed: number;
  active_peers: number;
}

interface ApiResponse<T> {
  success: boolean;
  data: T | null;
  error: string | null;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const response = await invoke<ApiResponse<T>>(cmd, args);
  if (!response.success) {
    throw new Error(response.error || 'Unknown error');
  }
  return response.data as T;
}

export const api = {
  addTorrent: (filePath: string, downloadDir?: string, selectedFiles?: string[]) =>
    call<string>('add_torrent', { filePath, downloadDir, selectedFiles }),

  parseTorrentFile: (filePath: string) =>
    call<ParsedTorrentInfo>('parse_torrent_file', { filePath }),

  addMagnetLink: (magnetUri: string, downloadDir?: string) =>
    call<string>('add_magnet_link', { magnetUri, downloadDir }),

  getTorrents: () => call<TorrentInfo[]>('get_torrents'),

  pauseTorrent: (id: string) => call<void>('pause_torrent', { id }),

  resumeTorrent: (id: string) => call<void>('resume_torrent', { id }),

  removeTorrent: (id: string, deleteFiles: boolean) =>
    call<void>('remove_torrent', { id, deleteFiles }),

  updateTorrentFiles: (id: string, selectedFiles: string[]) =>
    call<void>('update_torrent_files', { id, selectedFiles }),

  getInterfaces: () => call<NetInterface[]>('get_interfaces'),

  toggleInterface: (name: string, enabled: boolean) =>
    call<void>('toggle_interface', { name, enabled }),

  refreshInterfaces: () => call<NetInterface[]>('refresh_interfaces'),
};

// Utility functions
export function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B';
  const k = 1024;
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB'];
  const i = Math.floor(Math.log(bytes) / Math.log(k));
  return `${(bytes / Math.pow(k, i)).toFixed(i > 0 ? 1 : 0)} ${sizes[i]}`;
}

export function formatSpeed(bytesPerSec: number): string {
  if (bytesPerSec === 0) return '0 B/s';
  return `${formatBytes(bytesPerSec)}/s`;
}

export function formatEta(totalBytes: number, downloadedBytes: number, speed: number): string {
  if (speed <= 0) return '∞';
  const remaining = totalBytes - downloadedBytes;
  const seconds = remaining / speed;
  if (seconds < 60) return `${Math.round(seconds)}s`;
  if (seconds < 3600) return `${Math.round(seconds / 60)}m`;
  if (seconds < 86400) {
    const h = Math.floor(seconds / 3600);
    const m = Math.round((seconds % 3600) / 60);
    return `${h}h ${m}m`;
  }
  return `${Math.round(seconds / 86400)}d`;
}

export function getStatusLabel(status: TorrentStatus): string {
  if (typeof status === 'string') return status;
  if (typeof status === 'object' && 'Error' in status) return `Error: ${status.Error}`;
  return 'Unknown';
}

export function getStatusColor(status: TorrentStatus): string {
  const label = typeof status === 'string' ? status : 'Error';
  switch (label) {
    case 'Downloading': return 'var(--accent-primary)';
    case 'Seeding': return 'var(--color-success)';
    case 'Complete': return 'var(--color-success)';
    case 'Paused': return 'var(--color-warning)';
    case 'Queued': return 'var(--text-tertiary)';
    case 'Checking': return 'var(--color-info)';
    default: return 'var(--color-error)';
  }
}
