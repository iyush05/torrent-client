import React from 'react';
import { NetInterface, formatBytes } from '../lib/tauri';
import './NetworkInterfaces.css';

interface NetworkInterfacesProps {
  interfaces: NetInterface[];
  onToggle: (name: string, enabled: boolean) => void;
  onRefresh: () => void;
}

const interfaceIcons: Record<string, React.ReactNode> = {
  Ethernet: (
    <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <rect x="2" y="2" width="20" height="8" rx="2" ry="2" />
      <rect x="2" y="14" width="20" height="8" rx="2" ry="2" />
      <line x1="6" y1="6" x2="6.01" y2="6" />
      <line x1="6" y1="18" x2="6.01" y2="18" />
    </svg>
  ),
  WiFi: (
    <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <path d="M5 12.55a11 11 0 0 1 14.08 0" />
      <path d="M1.42 9a16 16 0 0 1 21.16 0" />
      <path d="M8.53 16.11a6 6 0 0 1 6.95 0" />
      <line x1="12" y1="20" x2="12.01" y2="20" />
    </svg>
  ),
  VPN: (
    <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <rect x="3" y="11" width="18" height="11" rx="2" ry="2" />
      <path d="M7 11V7a5 5 0 0 1 10 0v4" />
    </svg>
  ),
  Other: (
    <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      <circle cx="12" cy="12" r="10" />
      <line x1="2" y1="12" x2="22" y2="12" />
      <path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z" />
    </svg>
  ),
};

const interfaceColors: Record<string, string> = {
  Ethernet: 'var(--iface-ethernet)',
  WiFi: 'var(--iface-wifi)',
  VPN: 'var(--iface-vpn)',
  Other: 'var(--iface-other)',
};

const NetworkInterfaces: React.FC<NetworkInterfacesProps> = ({
  interfaces,
  onToggle,
  onRefresh,
}) => {
  return (
    <div className="interfaces-panel animate-fade-in">
      <div className="interfaces-header">
        <div>
          <h2 className="interfaces-title">Network Interfaces</h2>
          <p className="interfaces-subtitle">
            Enable multiple interfaces to download using all connections simultaneously
          </p>
        </div>
        <button className="btn-secondary" onClick={onRefresh}>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
            <polyline points="23 4 23 10 17 10" />
            <polyline points="1 20 1 14 7 14" />
            <path d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15" />
          </svg>
          Refresh
        </button>
      </div>

      {interfaces.length === 0 ? (
        <div className="no-interfaces">
          <p>No network interfaces detected. Click refresh to scan.</p>
        </div>
      ) : (
        <div className="interfaces-grid">
          {interfaces.map((iface) => {
            const color = interfaceColors[iface.interface_type] || interfaceColors.Other;
            const icon = interfaceIcons[iface.interface_type] || interfaceIcons.Other;

            return (
              <div
                key={iface.name}
                className={`interface-card glass-card ${iface.enabled ? 'enabled' : 'disabled'}`}
                style={{ '--iface-color': color } as React.CSSProperties}
              >
                <div className="iface-header">
                  <div className="iface-icon-wrap" style={{ color, background: `${color}15` }}>
                    {icon}
                  </div>
                  <div className="iface-info">
                    <h3 className="iface-name">{iface.name}</h3>
                    <span className="iface-type">{iface.interface_type}</span>
                  </div>
                  <label className="toggle-switch">
                    <input
                      type="checkbox"
                      checked={iface.enabled}
                      onChange={(e) => onToggle(iface.name, e.target.checked)}
                    />
                    <span className="toggle-slider" />
                  </label>
                </div>

                <div className="iface-details">
                  <div className="iface-detail-row">
                    <span className="iface-label">IP Address</span>
                    <span className="iface-value">{iface.ip}</span>
                  </div>
                  {iface.mac && (
                    <div className="iface-detail-row">
                      <span className="iface-label">MAC</span>
                      <span className="iface-value mono">{iface.mac}</span>
                    </div>
                  )}
                  <div className="iface-detail-row">
                    <span className="iface-label">Downloaded</span>
                    <span className="iface-value">{formatBytes(iface.bytes_downloaded)}</span>
                  </div>
                  <div className="iface-detail-row">
                    <span className="iface-label">Active Peers</span>
                    <span className="iface-value">{iface.active_peers}</span>
                  </div>
                </div>

                <div className="iface-status-bar">
                  <div
                    className="iface-status-fill"
                    style={{
                      width: iface.enabled ? '100%' : '0%',
                      background: color,
                    }}
                  />
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};

export default NetworkInterfaces;
