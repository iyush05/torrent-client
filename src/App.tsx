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
  
  const [speedHistory, setSpeedHistory] = useState<{
    total: number[];
    ethernet: number[];
    wifi: number[];
    other: number[];
  }>({ total: [], ethernet: [], wifi: [], other: [] });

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

      setSpeedHistory((prev) => {
        const maxPts = 60;
        let total = 0, eth = 0, wifi = 0, other = 0;
        
        // Backend now sends speeds_by_iface keyed by interface TYPE (WiFi, Ethernet, etc.)
        const speedByType: Record<string, number> = {};
        torrentData.forEach(t => {
          if (t.speeds_by_iface && Object.keys(t.speeds_by_iface).length > 0) {
            Object.entries(t.speeds_by_iface).forEach(([typeName, speed]) => {
              speedByType[typeName] = (speedByType[typeName] || 0) + speed;
            });
          } else if (t.download_speed > 0) {
            // Fallback: speeds_by_iface not populated, use primary interface type
            const primaryIface = interfaceData.find(i => 
              i.interface_type === 'WiFi' || i.interface_type === 'Ethernet'
            );
            const fallbackType = primaryIface ? primaryIface.interface_type : 'Other';
            speedByType[fallbackType] = (speedByType[fallbackType] || 0) + t.download_speed;
          }
        });

        Object.entries(speedByType).forEach(([typeName, speed]) => {
          total += speed;
          if (typeName === 'WiFi') wifi += speed;
          else if (typeName === 'Ethernet') eth += speed;
          else other += speed;
        });

        return {
          total: [...prev.total.slice(-maxPts + 1), total],
          ethernet: [...prev.ethernet.slice(-maxPts + 1), eth],
          wifi: [...prev.wifi.slice(-maxPts + 1), wifi],
          other: [...prev.other.slice(-maxPts + 1), other],
        };
      });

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
            <SpeedGraphs history={speedHistory} />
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
