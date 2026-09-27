use network_interface::{NetworkInterface, NetworkInterfaceConfig};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicUsize, Ordering};
use parking_lot::RwLock;
use std::sync::Arc;

/// Represents a network interface on the system
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetInterface {
    pub name: String,
    pub ip: String,
    pub mac: Option<String>,
    pub interface_type: InterfaceType,
    pub enabled: bool,
    pub bytes_downloaded: u64,
    pub bytes_uploaded: u64,
    pub current_speed: f64,
    pub active_peers: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum InterfaceType {
    Ethernet,
    WiFi,
    Loopback,
    VPN,
    Other,
}

impl std::fmt::Display for InterfaceType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InterfaceType::Ethernet => write!(f, "Ethernet"),
            InterfaceType::WiFi => write!(f, "WiFi"),
            InterfaceType::Loopback => write!(f, "Loopback"),
            InterfaceType::VPN => write!(f, "VPN"),
            InterfaceType::Other => write!(f, "Other"),
        }
    }
}

/// Manages multiple network interfaces for distributing peer connections
#[derive(Debug)]
pub struct InterfaceManager {
    interfaces: Arc<RwLock<Vec<NetInterface>>>,
    round_robin_counter: AtomicUsize,
}

impl InterfaceManager {
    pub fn new() -> Self {
        let mut manager = InterfaceManager {
            interfaces: Arc::new(RwLock::new(Vec::new())),
            round_robin_counter: AtomicUsize::new(0),
        };
        manager.refresh_interfaces();
        manager
    }

    /// Discover and enumerate all network interfaces on the system
    pub fn refresh_interfaces(&mut self) {
        let system_interfaces = NetworkInterface::show().unwrap_or_default();
        let mut interfaces = Vec::new();

        for iface in system_interfaces {
            // Filter for IPv4 addresses
            for addr in &iface.addr {
                if let IpAddr::V4(ipv4) = addr.ip() {
                    // Skip loopback
                    if ipv4.is_loopback() {
                        continue;
                    }
                    // Skip link-local (169.254.x.x)
                    if ipv4.octets()[0] == 169 && ipv4.octets()[1] == 254 {
                        continue;
                    }
                    // Skip unspecified
                    if ipv4.is_unspecified() {
                        continue;
                    }

                    let iface_type = guess_interface_type(&iface.name);

                    interfaces.push(NetInterface {
                        name: iface.name.clone(),
                        ip: ipv4.to_string(),
                        mac: iface.mac_addr.clone().map(|m| m.to_string()),
                        interface_type: iface_type,
                        enabled: true,
                        bytes_downloaded: 0,
                        bytes_uploaded: 0,
                        current_speed: 0.0,
                        active_peers: 0,
                    });
                }
            }
        }

        *self.interfaces.write() = interfaces;
    }

    /// Get all discovered interfaces
    pub fn get_interfaces(&self) -> Vec<NetInterface> {
        self.interfaces.read().clone()
    }

    /// Get only enabled interfaces
    pub fn get_enabled_interfaces(&self) -> Vec<NetInterface> {
        self.interfaces
            .read()
            .iter()
            .filter(|i| i.enabled)
            .cloned()
            .collect()
    }

    /// Enable or disable a specific interface by name
    pub fn set_interface_enabled(&self, name: &str, enabled: bool) {
        let mut interfaces = self.interfaces.write();
        if let Some(iface) = interfaces.iter_mut().find(|i| i.name == name) {
            iface.enabled = enabled;
        }
    }

    /// Get the next interface to use for a new peer connection (round-robin)
    pub fn next_bind_address(&self) -> Option<SocketAddr> {
        let interfaces = self.get_enabled_interfaces();
        if interfaces.is_empty() {
            return None;
        }
        let idx = self.round_robin_counter.fetch_add(1, Ordering::Relaxed) % interfaces.len();
        let ip: Ipv4Addr = interfaces[idx].ip.parse().ok()?;
        Some(SocketAddr::V4(SocketAddrV4::new(ip, 0)))
    }

    /// Get the interface name for a given IP
    pub fn interface_for_ip(&self, ip: &str) -> Option<String> {
        let interfaces = self.interfaces.read();
        interfaces
            .iter()
            .find(|i| i.ip == ip)
            .map(|i| i.name.clone())
    }

    /// Update download stats for an interface
    pub fn add_bytes_downloaded(&self, interface_name: &str, bytes: u64) {
        let mut interfaces = self.interfaces.write();
        if let Some(iface) = interfaces.iter_mut().find(|i| i.name == interface_name) {
            iface.bytes_downloaded += bytes;
        }
    }

    /// Update upload stats for an interface
    pub fn add_bytes_uploaded(&self, interface_name: &str, bytes: u64) {
        let mut interfaces = self.interfaces.write();
        if let Some(iface) = interfaces.iter_mut().find(|i| i.name == interface_name) {
            iface.bytes_uploaded += bytes;
        }
    }

    /// Update active peer count for an interface
    pub fn set_active_peers(&self, interface_name: &str, count: u32) {
        let mut interfaces = self.interfaces.write();
        if let Some(iface) = interfaces.iter_mut().find(|i| i.name == interface_name) {
            iface.active_peers = count;
        }
    }

    /// Update speed for an interface
    pub fn set_speed(&self, interface_name: &str, speed: f64) {
        let mut interfaces = self.interfaces.write();
        if let Some(iface) = interfaces.iter_mut().find(|i| i.name == interface_name) {
            iface.current_speed = speed;
        }
    }

    /// Create a TCP socket bound to a specific interface
    pub fn create_bound_socket(
        &self,
        bind_addr: SocketAddr,
    ) -> Result<socket2::Socket, String> {
        let socket = socket2::Socket::new(
            socket2::Domain::IPV4,
            socket2::Type::STREAM,
            Some(socket2::Protocol::TCP),
        )
        .map_err(|e| format!("Failed to create socket: {}", e))?;

        socket
            .set_reuse_address(true)
            .map_err(|e| format!("Failed to set reuse addr: {}", e))?;

        socket
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to set nonblocking: {}", e))?;

        socket
            .bind(&bind_addr.into())
            .map_err(|e| format!("Failed to bind to {}: {}", bind_addr, e))?;

        Ok(socket)
    }
}

/// Guess the interface type based on its name
fn guess_interface_type(name: &str) -> InterfaceType {
    let name_lower = name.to_lowercase();
    if name_lower.starts_with("lo") {
        InterfaceType::Loopback
    } else if name_lower.starts_with("en0")
        || name_lower.contains("wi-fi")
        || name_lower.contains("wlan")
        || name_lower.contains("wifi")
        || name_lower.starts_with("wl")
    {
        InterfaceType::WiFi
    } else if name_lower.starts_with("en")
        || name_lower.starts_with("eth")
        || name_lower.contains("ethernet")
        || name_lower.starts_with("em")
    {
        InterfaceType::Ethernet
    } else if name_lower.contains("tun")
        || name_lower.contains("tap")
        || name_lower.contains("vpn")
        || name_lower.starts_with("utun")
    {
        InterfaceType::VPN
    } else {
        InterfaceType::Other
    }
}
