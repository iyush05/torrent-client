import React from 'react';
import { formatSpeed } from '../lib/tauri';
import './SpeedGraphs.css';

interface SpeedGraphsProps {
  history: {
    total: number[];
    ethernet: number[];
    wifi: number[];
    other: number[];
  };
}

const SpeedGraphs: React.FC<SpeedGraphsProps> = ({ history }) => {

  const renderBigGraph = (title: string, data: number[], color: string, height: number = 150) => {
    const current = data[data.length - 1] || 0;
    const max = Math.max(...data, 1024);
    const width = 800;
    const points = data.length > 0 ? data.map((val, i) => {
      const maxPts = 60; // Must match the history limit
      const x = width - (data.length - 1 - i) * (width / (maxPts - 1));
      const y = height - (val / max) * height;
      return `${x},${y}`;
    }).join(' ') : `0,${height} ${width},${height}`;

    const firstX = data.length > 0 ? width - (data.length - 1) * (width / 59) : 0;

    return (
      <div className="big-graph-card glass-card">
        <div className="big-graph-header">
          <h3>{title}</h3>
          <span className="big-graph-speed" style={{ color }}>{formatSpeed(current)}</span>
        </div>
        <div className="big-graph-svg-container" style={{ height: `${height}px` }}>
          <svg width="100%" height="100%" viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none">
            <polyline points={points} fill="none" stroke={color} strokeWidth="3" vectorEffect="non-scaling-stroke" />
            <polygon points={`${firstX},${height} ${points} ${width},${height}`} fill={`${color}22`} />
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
