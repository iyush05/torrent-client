import React from 'react';
import './Sidebar.css';

interface SidebarProps {
  activeView: string;
  onViewChange: (view: string) => void;
  torrentCount: number;
  downloadingCount: number;
  completedCount: number;
}

const Sidebar: React.FC<SidebarProps> = ({
  activeView,
  onViewChange,
  torrentCount,
  downloadingCount,
  completedCount,
}) => {
  const navItems = [
    {
      id: 'all',
      label: 'All Torrents',
      icon: (
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <rect x="3" y="3" width="7" height="7" rx="1" />
          <rect x="14" y="3" width="7" height="7" rx="1" />
          <rect x="3" y="14" width="7" height="7" rx="1" />
          <rect x="14" y="14" width="7" height="7" rx="1" />
        </svg>
      ),
      count: torrentCount,
    },
    {
      id: 'downloading',
      label: 'Downloading',
      icon: (
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
          <polyline points="7 10 12 15 17 10" />
          <line x1="12" y1="15" x2="12" y2="3" />
        </svg>
      ),
      count: downloadingCount,
    },
    {
      id: 'completed',
      label: 'Completed',
      icon: (
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <path d="M22 11.08V12a10 10 0 1 1-5.93-9.14" />
          <polyline points="22 4 12 14.01 9 11.01" />
        </svg>
      ),
      count: completedCount,
    },
  ];

  return (
    <aside className="sidebar glass">
      <div className="sidebar-logo">
        <div className="logo-icon">
          <svg width="28" height="28" viewBox="0 0 32 32" fill="none">
            <defs>
              <linearGradient id="logoGrad" x1="0" y1="0" x2="32" y2="32">
                <stop offset="0%" stopColor="#6366f1" />
                <stop offset="100%" stopColor="#06b6d4" />
              </linearGradient>
            </defs>
            <circle cx="16" cy="16" r="14" stroke="url(#logoGrad)" strokeWidth="2.5" fill="none" />
            <path d="M10 20 L16 8 L22 20 L16 16 Z" fill="url(#logoGrad)" />
          </svg>
        </div>
        <div className="logo-text">
          <span className="logo-name">HydraTorrent</span>
          <span className="logo-version">v0.1.0</span>
        </div>
      </div>

      <nav className="sidebar-nav">
        <div className="nav-section-title">Library</div>
        {navItems.map((item) => (
          <button
            key={item.id}
            className={`nav-item ${activeView === item.id ? 'active' : ''}`}
            onClick={() => onViewChange(item.id)}
          >
            <span className="nav-icon">{item.icon}</span>
            <span className="nav-label">{item.label}</span>
            {item.count > 0 && <span className="nav-badge">{item.count}</span>}
          </button>
        ))}

        <div className="nav-section-title" style={{ marginTop: '24px' }}>
          Settings
        </div>
        <button
          className={`nav-item ${activeView === 'interfaces' ? 'active' : ''}`}
          onClick={() => onViewChange('interfaces')}
        >
          <span className="nav-icon">
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <rect x="2" y="2" width="20" height="8" rx="2" ry="2" />
              <rect x="2" y="14" width="20" height="8" rx="2" ry="2" />
              <line x1="6" y1="6" x2="6.01" y2="6" />
              <line x1="6" y1="18" x2="6.01" y2="18" />
            </svg>
          </span>
          <span className="nav-label">Network Interfaces</span>
        </button>

        <button
          className={`nav-item ${activeView === 'graphs' ? 'active' : ''}`}
          onClick={() => onViewChange('graphs')}
        >
          <span className="nav-icon">
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <polyline points="22 12 18 12 15 21 9 3 6 12 2 12" />
            </svg>
          </span>
          <span className="nav-label">Speed Graphs</span>
        </button>
      </nav>

      <div className="sidebar-footer">
        <div className="footer-stats">
          <span className="footer-stat">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="var(--color-success)" strokeWidth="2">
              <polyline points="7 10 12 15 17 10" />
              <line x1="12" y1="15" x2="12" y2="3" />
            </svg>
            Active
          </span>
        </div>
      </div>
    </aside>
  );
};

export default Sidebar;
