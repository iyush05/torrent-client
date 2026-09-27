import React, { useState, useEffect } from 'react';
import { NetInterface, formatSpeed } from '../lib/tauri';
import './SpeedGraphs.css';

interface SpeedGraphsProps {
  interfaces: NetInterface[];
}

const SpeedGraphs: React.FC<SpeedGraphsProps> = ({ interfaces }) => {
  const [history, setHistory] = useState<{
    total: number[];
    ethernet: number[];
    wifi: number[];
    other: number[];
  }>({ total: [], ethernet: [], wifi: [], other: [] });

  useEffect(() => {
    setHistory((prev) => {
      const maxPts = 60; // 60 seconds history
      let total = 0, eth = 0, wifi = 0, other = 0;
      
      interfaces.forEach((iface) => {
        total += iface.current_speed;
        if (iface.interface_type === 'Ethernet') eth += iface.current_speed;
        else if (iface.interface_type === 'WiFi') wifi += iface.current_speed;
        else other += iface.current_speed;
      });

      return {
        total: [...prev.total.slice(-maxPts + 1), total],
        ethernet: [...prev.ethernet.slice(-maxPts + 1), eth],
        wifi: [...prev.wifi.slice(-maxPts + 1), wifi],
        other: [...prev.other.slice(-maxPts + 1), other],
      };
    });
  }, [interfaces]);

  const renderBigGraph = (title: string, data: number[], color: string, height: number = 150) => {
    const current = data[data.length - 1] || 0;
    const max = Math.max(...data, 1024);
    const width = 800;
    const points = data.length > 1 ? data.map((val, i) => {
      const x = (i / (data.length - 1)) * width;
      const y = height - (val / max) * height;
      return `${x},${y}`;
    }).join(' ') : `0,${height} ${width},${height}`;

    return (
      <div className="big-graph-card glass-card">
        <div className="big-graph-header">
          <h3>{title}</h3>
          <span className="big-graph-speed" style={{ color }}>{formatSpeed(current)}</span>
        </div>
        <div className="big-graph-svg-container" style={{ height: `${height}px` }}>
          <svg width="100%" height="100%" viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none">
            <polyline points={points} fill="none" stroke={color} strokeWidth="3" vectorEffect="non-scaling-stroke" />
            <polygon points={`0,${height} ${points} ${width},${height}`} fill={`${color}22`} />
          </svg>
        </div>
      </div>
    );
  };

  return (
    <div className="speed-graphs-view animate-fade-in">
      {renderBigGraph('Total Download Speed', history.total, 'var(--accent-primary)', 250)}
      <div className="graphs-grid">
        {renderBigGraph('WiFi Interfaces', history.wifi, '#10b981')}
        {renderBigGraph('Ethernet Interfaces', history.ethernet, '#f59e0b')}
        {renderBigGraph('LAN / VPN / Other', history.other, '#6366f1')}
      </div>
    </div>
  );
};

export default SpeedGraphs;
