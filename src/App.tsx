import React, { useState, useEffect, useCallback, useRef } from 'react';
import { api, TorrentInfo, NetInterface } from './lib/tauri';
import Sidebar from './components/Sidebar';
import TorrentList from './components/TorrentList';
import AddTorrent from './components/AddTorrent';
import AddTorrentDialog from './components/AddTorrentDialog';
import NetworkInterfaces from './components/NetworkInterfaces';
import SpeedGraphs from './components/SpeedGraphs';
import StatsBar from './components/StatsBar';
import './App.css';

const App: React.FC = () => {
  const [torrents, setTorrents] = useState<TorrentInfo[]>([]);
  const [interfaces, setInterfaces] = useState<NetInterface[]>([]);
  const [activeView, setActiveView] = useState('all');
  const [pendingTorrent, setPendingTorrent] = useState<string | null>(null);
  const [pendingMagnet, setPendingMagnet] = useState<string | null>(null);
  const pollRef = useRef<ReturnType<typeof setInterval> | null>(null);

  // Poll torrents and interfaces periodically
  const fetchData = useCallback(async () => {
    try {
      const [torrentData, interfaceData] = await Promise.all([
        api.getTorrents(),
        api.getInterfaces(),
      ]);
      setTorrents(torrentData);
      setInterfaces(interfaceData);
    } catch (err) {
      console.error('Failed to fetch data:', err);
    }
  }, []);

  useEffect(() => {
    fetchData();
    pollRef.current = setInterval(fetchData, 1000);
    return () => {
      if (pollRef.current) clearInterval(pollRef.current);
    };
  }, [fetchData]);

  const handleAddTorrent = useCallback((filePath: string) => {
    setPendingTorrent(filePath);
  }, []);

  const handleConfirmAddTorrent = useCallback(async (downloadDir: string | undefined, selectedFiles: string[] | undefined) => {
    if (!pendingTorrent) return;
    try {
      await api.addTorrent(pendingTorrent, downloadDir, selectedFiles);
      setPendingTorrent(null);
      fetchData();
    } catch (err) {
      console.error('Failed to add torrent:', err);
    }
  }, [pendingTorrent, fetchData]);

  const handleCancelAddTorrent = useCallback(() => {
    setPendingTorrent(null);
    setPendingMagnet(null);
  }, []);

  const handleAddMagnet = useCallback((magnetUri: string) => {
    setPendingMagnet(magnetUri);
  }, []);

  const handleConfirmAddMagnet = useCallback(async (downloadDir: string | undefined) => {
    if (!pendingMagnet) return;
    try {
      await api.addMagnetLink(pendingMagnet, downloadDir);
      setPendingMagnet(null);
      fetchData();
    } catch (err) {
      console.error('Failed to add magnet link:', err);
    }
  }, [pendingMagnet, fetchData]);

  const handlePause = useCallback(async (id: string) => {
    try {
      await api.pauseTorrent(id);
      fetchData();
    } catch (err) {
      console.error('Failed to pause:', err);
    }
  }, [fetchData]);

  const handleResume = useCallback(async (id: string) => {
    try {
      await api.resumeTorrent(id);
      fetchData();
    } catch (err) {
      console.error('Failed to resume:', err);
    }
  }, [fetchData]);

  const handleRemove = useCallback(async (id: string) => {
    try {
      await api.removeTorrent(id, false);
      fetchData();
    } catch (err) {
      console.error('Failed to remove:', err);
    }
  }, [fetchData]);

  const handleToggleInterface = useCallback(async (name: string, enabled: boolean) => {
    try {
      await api.toggleInterface(name, enabled);
      fetchData();
    } catch (err) {
      console.error('Failed to toggle interface:', err);
    }
  }, [fetchData]);

  const handleRefreshInterfaces = useCallback(async () => {
    try {
      const data = await api.refreshInterfaces();
      setInterfaces(data);
    } catch (err) {
      console.error('Failed to refresh interfaces:', err);
    }
  }, []);

  const downloadingCount = torrents.filter(
    (t) => typeof t.status === 'string' && (t.status === 'Downloading' || t.status === 'Queued')
  ).length;

  const completedCount = torrents.filter(
    (t) => typeof t.status === 'string' && (t.status === 'Complete' || t.status === 'Seeding')
  ).length;

  const viewTitles: Record<string, string> = {
    all: 'All Torrents',
    downloading: 'Downloading',
    completed: 'Completed',
    interfaces: 'Network Interfaces',
    graphs: 'Speed Graphs',
  };

  return (
    <div className="app-container">
      <Sidebar
        activeView={activeView}
        onViewChange={setActiveView}
        torrentCount={torrents.length}
        downloadingCount={downloadingCount}
        completedCount={completedCount}
      />

      <main className="main-content">
        <header className="content-header">
          <div className="header-left">
            <h1 className="page-title">{viewTitles[activeView] || 'HydraTorrent'}</h1>
            {activeView !== 'interfaces' && activeView !== 'graphs' && (
              <span className="header-count">{torrents.length} torrents</span>
            )}
          </div>
          {activeView !== 'interfaces' && activeView !== 'graphs' && (
            <AddTorrent onAddTorrent={handleAddTorrent} onAddMagnet={handleAddMagnet} />
          )}
        </header>

        <div className="content-body">
          {activeView === 'interfaces' ? (
            <NetworkInterfaces
              interfaces={interfaces}
              onToggle={handleToggleInterface}
              onRefresh={handleRefreshInterfaces}
            />
          ) : activeView === 'graphs' ? (
            <SpeedGraphs interfaces={interfaces} />
          ) : (
            <TorrentList
              torrents={torrents}
              filter={activeView}
              onPause={handlePause}
              onResume={handleResume}
              onRemove={handleRemove}
            />
          )}
        </div>
      </main>

      <StatsBar torrents={torrents} />
      {pendingTorrent && (
        <AddTorrentDialog
          filePath={pendingTorrent}
          onConfirm={handleConfirmAddTorrent}
          onCancel={handleCancelAddTorrent}
        />
      )}
      {pendingMagnet && (
        <AddTorrentDialog
          magnetUri={pendingMagnet}
          onConfirm={handleConfirmAddMagnet}
          onCancel={handleCancelAddTorrent}
        />
      )}
    </div>
  );
};

export default App;
