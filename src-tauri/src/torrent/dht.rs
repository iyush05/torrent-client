use std::borrow::Cow;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use bendy::decoding::FromBencode;
use parking_lot::RwLock;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::{timeout, Duration};

use super::protocol::PeerInfo;

/// BEP 5 - Kademlia-based Distributed Hash Table
/// Enables trackerless peer discovery by querying a decentralized network.

const K: usize = 8;            // Bucket size
const ALPHA: usize = 3;        // Parallelism for lookups
const NODE_ID_BYTES: usize = 20;
const BOOTSTRAP_NODES: &[&str] = &[
    "router.bittorrent.com:6881",
    "dht.transmissionbt.com:6881",
    "router.utorrent.com:6881",
];

type NodeId = [u8; 20];

#[derive(Debug, Clone)]
struct DhtNode {
    id: NodeId,
    addr: SocketAddr,
    last_seen: std::time::Instant,
}

/// The DHT routing table using 160 k-buckets
struct RoutingTable {
    own_id: NodeId,
    buckets: Vec<Vec<DhtNode>>,
}

impl RoutingTable {
    fn new(own_id: NodeId) -> Self {
        let mut buckets = Vec::with_capacity(160);
        for _ in 0..160 {
            buckets.push(Vec::with_capacity(K));
        }
        RoutingTable { own_id, buckets }
    }

    /// Determine which bucket a node belongs in based on XOR distance
    fn bucket_index(&self, node_id: &NodeId) -> usize {
        let distance = xor_distance(&self.own_id, node_id);
        // Find the index of the highest set bit
        for i in 0..160 {
            let byte_idx = i / 8;
            let bit_idx = 7 - (i % 8);
            if (distance[byte_idx] >> bit_idx) & 1 == 1 {
                return 159 - i;
            }
        }
        0
    }

    /// Insert or update a node in the routing table
    fn insert(&mut self, node: DhtNode) {
        if node.id == self.own_id {
            return;
        }
        let idx = self.bucket_index(&node.id);
        let bucket = &mut self.buckets[idx];

        // Check if already in bucket
        if let Some(pos) = bucket.iter().position(|n| n.id == node.id) {
            bucket[pos].last_seen = std::time::Instant::now();
            // Move to end (most recently seen)
            let n = bucket.remove(pos);
            bucket.push(n);
            return;
        }

        if bucket.len() < K {
            bucket.push(node);
        }
        // If bucket is full, we could ping the oldest node and replace if it's dead
        // For simplicity, we just ignore new nodes when the bucket is full
    }

    /// Find the closest nodes to a target ID in our routing table
    fn closest_nodes(&self, target: &NodeId, count: usize) -> Vec<DhtNode> {
        let mut all_nodes: Vec<&DhtNode> = self.buckets.iter().flatten().collect();
        all_nodes.sort_by(|a, b| {
            let da = xor_distance(&a.id, target);
            let db = xor_distance(&b.id, target);
            da.cmp(&db)
        });
        all_nodes.into_iter().take(count).cloned().collect()
    }

    /// Total number of nodes in the routing table
    fn node_count(&self) -> usize {
        self.buckets.iter().map(|b| b.len()).sum()
    }
}

/// XOR distance between two node IDs
fn xor_distance(a: &NodeId, b: &NodeId) -> NodeId {
    let mut result = [0u8; 20];
    for i in 0..20 {
        result[i] = a[i] ^ b[i];
    }
    result
}

/// Generate a random node ID
fn random_node_id() -> NodeId {
    let mut id = [0u8; 20];
    for byte in &mut id {
        *byte = rand::random();
    }
    id
}

/// Generate a random transaction ID for KRPC messages
fn random_tid() -> Vec<u8> {
    let v: u16 = rand::random();
    v.to_be_bytes().to_vec()
}

/// Build a KRPC ping query
fn build_ping(tid: &[u8], own_id: &NodeId) -> Vec<u8> {
    let mut msg = String::new();
    msg.push_str("d");
    msg.push_str(&format!("1:ad2:id20:"));
    let mut result = msg.into_bytes();
    result.extend_from_slice(own_id);
    result.extend_from_slice(b"e");
    result.extend_from_slice(b"1:q4:ping");
    result.extend_from_slice(b"1:t");
    result.extend_from_slice(format!("{}:", tid.len()).as_bytes());
    result.extend_from_slice(tid);
    result.extend_from_slice(b"1:y1:q");
    result.extend_from_slice(b"e");
    result
}

/// Build a KRPC find_node query
fn build_find_node(tid: &[u8], own_id: &NodeId, target: &NodeId) -> Vec<u8> {
    let mut result = Vec::with_capacity(100);
    result.extend_from_slice(b"d1:ad2:id20:");
    result.extend_from_slice(own_id);
    result.extend_from_slice(b"6:target20:");
    result.extend_from_slice(target);
    result.extend_from_slice(b"e1:q9:find_node1:t");
    result.extend_from_slice(format!("{}:", tid.len()).as_bytes());
    result.extend_from_slice(tid);
    result.extend_from_slice(b"1:y1:qe");
    result
}

/// Build a KRPC get_peers query
fn build_get_peers(tid: &[u8], own_id: &NodeId, info_hash: &[u8; 20]) -> Vec<u8> {
    let mut result = Vec::with_capacity(120);
    result.extend_from_slice(b"d1:ad2:id20:");
    result.extend_from_slice(own_id);
    result.extend_from_slice(b"9:info_hash20:");
    result.extend_from_slice(info_hash);
    result.extend_from_slice(b"e1:q9:get_peers1:t");
    result.extend_from_slice(format!("{}:", tid.len()).as_bytes());
    result.extend_from_slice(tid);
    result.extend_from_slice(b"1:y1:qe");
    result
}

/// Build a KRPC announce_peer query
fn build_announce_peer(
    tid: &[u8],
    own_id: &NodeId,
    info_hash: &[u8; 20],
    port: u16,
    token: &[u8],
) -> Vec<u8> {
    let mut result = Vec::with_capacity(150);
    result.extend_from_slice(b"d1:ad2:id20:");
    result.extend_from_slice(own_id);
    result.extend_from_slice(b"12:implied_porti1e");
    result.extend_from_slice(b"9:info_hash20:");
    result.extend_from_slice(info_hash);
    result.extend_from_slice(b"4:porti");
    result.extend_from_slice(port.to_string().as_bytes());
    result.extend_from_slice(b"e5:token");
    result.extend_from_slice(format!("{}:", token.len()).as_bytes());
    result.extend_from_slice(token);
    result.extend_from_slice(b"e1:q13:announce_peer1:t");
    result.extend_from_slice(format!("{}:", tid.len()).as_bytes());
    result.extend_from_slice(tid);
    result.extend_from_slice(b"1:y1:qe");
    result
}

/// Parse compact node info (26 bytes: 20 node ID + 4 IP + 2 port)
fn parse_compact_nodes(data: &[u8]) -> Vec<DhtNode> {
    let mut nodes = Vec::new();
    for chunk in data.chunks(26) {
        if chunk.len() == 26 {
            let mut id = [0u8; 20];
            id.copy_from_slice(&chunk[..20]);
            let ip = Ipv4Addr::new(chunk[20], chunk[21], chunk[22], chunk[23]);
            let port = u16::from_be_bytes([chunk[24], chunk[25]]);
            if port > 0 && !ip.is_loopback() && !ip.is_unspecified() {
                nodes.push(DhtNode {
                    id,
                    addr: SocketAddr::V4(SocketAddrV4::new(ip, port)),
                    last_seen: std::time::Instant::now(),
                });
            }
        }
    }
    nodes
}

/// Parse compact peers from a get_peers response (6 bytes: 4 IP + 2 port)
fn parse_values_peers(data: &[u8]) -> Vec<PeerInfo> {
    // The "values" field is a list of compact peer strings
    // Each string is 6 bytes
    let mut peers = Vec::new();
    for chunk in data.chunks(6) {
        if chunk.len() == 6 {
            let ip = Ipv4Addr::new(chunk[0], chunk[1], chunk[2], chunk[3]);
            let port = u16::from_be_bytes([chunk[4], chunk[5]]);
            if port > 0 {
                peers.push(PeerInfo {
                    addr: SocketAddr::V4(SocketAddrV4::new(ip, port)),
                });
            }
        }
    }
    peers
}

/// The main DHT node
pub struct DhtService {
    own_id: NodeId,
    routing_table: Arc<RwLock<RoutingTable>>,
}

impl DhtService {
    pub fn new() -> Self {
        let own_id = random_node_id();
        DhtService {
            own_id,
            routing_table: Arc::new(RwLock::new(RoutingTable::new(own_id))),
        }
    }

    /// Start the DHT service. Bootstraps from well-known nodes and listens
    /// for incoming queries. Returns a handle for performing lookups.
    pub async fn start(
        &self,
        peer_tx: mpsc::UnboundedSender<(String, PeerInfo)>,
    ) -> Option<DhtHandle> {
        let socket = match UdpSocket::bind("0.0.0.0:0").await {
            Ok(s) => s,
            Err(e) => {
                log::warn!("DHT: Failed to bind UDP socket: {}", e);
                return None;
            }
        };

        let local_port = socket.local_addr().ok().map(|a| a.port()).unwrap_or(0);
        log::info!("DHT: Listening on port {}", local_port);

        let socket = Arc::new(socket);
        let routing_table = self.routing_table.clone();
        let own_id = self.own_id;

        // Bootstrap
        for bootstrap in BOOTSTRAP_NODES {
            if let Ok(addrs) = tokio::net::lookup_host(bootstrap).await {
                for addr in addrs {
                    let tid = random_tid();
                    let msg = build_find_node(&tid, &own_id, &own_id);
                    let _ = socket.send_to(&msg, addr).await;
                    log::info!("DHT: Bootstrapping from {}", addr);
                }
            }
        }

        // Spawn the listener
        let socket_clone = socket.clone();
        let rt_clone = routing_table.clone();
        let peer_tx_clone = peer_tx.clone();

        tokio::spawn(async move {
            dht_listener(socket_clone, rt_clone, own_id, peer_tx_clone).await;
        });

        // Create lookup channel
        let (lookup_tx, mut lookup_rx) =
            mpsc::unbounded_channel::<([u8; 20], mpsc::UnboundedSender<PeerInfo>)>();

        // Spawn lookup handler
        let socket_clone2 = socket.clone();
        let rt_clone2 = routing_table.clone();

        tokio::spawn(async move {
            while let Some((info_hash, result_tx)) = lookup_rx.recv().await {
                let peers = dht_get_peers(
                    &socket_clone2,
                    &rt_clone2,
                    own_id,
                    &info_hash,
                )
                .await;
                for peer in peers {
                    let _ = result_tx.send(peer);
                }
            }
        });

        Some(DhtHandle {
            lookup_tx,
            port: local_port,
        })
    }
}

/// Handle for interacting with the DHT service
pub struct DhtHandle {
    lookup_tx: mpsc::UnboundedSender<([u8; 20], mpsc::UnboundedSender<PeerInfo>)>,
    pub port: u16,
}

impl DhtHandle {
    /// Lookup peers for a given info_hash via DHT
    pub async fn get_peers(&self, info_hash: &[u8; 20]) -> Vec<PeerInfo> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let _ = self.lookup_tx.send((*info_hash, tx));

        // Collect peers for up to 10 seconds
        let mut peers = Vec::new();
        let deadline = tokio::time::sleep(Duration::from_secs(10));
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = &mut deadline => break,
                peer = rx.recv() => {
                    match peer {
                        Some(p) => peers.push(p),
                        None => break,
                    }
                }
            }
        }

        log::info!("DHT: Found {} peers for info_hash", peers.len());
        peers
    }
}

/// Background listener for incoming DHT messages
async fn dht_listener(
    socket: Arc<UdpSocket>,
    routing_table: Arc<RwLock<RoutingTable>>,
    own_id: NodeId,
    peer_tx: mpsc::UnboundedSender<(String, PeerInfo)>,
) {
    let mut buf = [0u8; 4096];
    loop {
        match socket.recv_from(&mut buf).await {
            Ok((len, src)) => {
                let data = &buf[..len];

                // Try to parse as bencode and extract response data
                let decoded_res: Result<bendy::value::Value, _> = bendy::decoding::FromBencode::from_bencode(data);
                if let Ok(decoded) = decoded_res {
                    if let bendy::value::Value::Dict(dict) = &decoded {
                        // Check if this is a response
                        if let Some(bendy::value::Value::Bytes(y)) =
                            dict.get(&Cow::Borrowed(b"y" as &[u8]))
                        {
                            if y.as_ref() == b"r" {
                                // It's a response
                                if let Some(bendy::value::Value::Dict(r)) =
                                    dict.get(&Cow::Borrowed(b"r" as &[u8]))
                                {
                                    // Extract and add nodes to routing table
                                    if let Some(bendy::value::Value::Bytes(nodes_data)) =
                                        r.get(&Cow::Borrowed(b"nodes" as &[u8]))
                                    {
                                        let nodes = parse_compact_nodes(nodes_data);
                                        let mut rt = routing_table.write();
                                        for node in nodes {
                                            rt.insert(node);
                                        }
                                        log::debug!(
                                            "DHT: Routing table now has {} nodes",
                                            rt.node_count()
                                        );
                                    }

                                    // Extract sender's node ID
                                    if let Some(bendy::value::Value::Bytes(id_data)) =
                                        r.get(&Cow::Borrowed(b"id" as &[u8]))
                                    {
                                        if id_data.len() == 20 {
                                            let mut id = [0u8; 20];
                                            id.copy_from_slice(id_data);
                                            routing_table.write().insert(DhtNode {
                                                id,
                                                addr: src,
                                                last_seen: std::time::Instant::now(),
                                            });
                                        }
                                    }

                                    // Extract peers from "values" field (get_peers response)
                                    if let Some(bendy::value::Value::List(values)) =
                                        r.get(&Cow::Borrowed(b"values" as &[u8]))
                                    {
                                        for val in values {
                                            if let bendy::value::Value::Bytes(peer_data) = val {
                                                let peers = parse_values_peers(peer_data);
                                                for peer in peers {
                                                    let _ = peer_tx.send((
                                                        String::new(), // Will be matched by engine
                                                        peer,
                                                    ));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => {
                log::debug!("DHT: recv error: {}", e);
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

/// Perform a get_peers lookup for an info_hash
async fn dht_get_peers(
    socket: &Arc<UdpSocket>,
    routing_table: &Arc<RwLock<RoutingTable>>,
    own_id: NodeId,
    info_hash: &[u8; 20],
) -> Vec<PeerInfo> {
    // Get the closest nodes we know about
    let closest = routing_table.read().closest_nodes(info_hash, ALPHA * 4);

    if closest.is_empty() {
        log::debug!("DHT: No nodes in routing table for lookup");
        return Vec::new();
    }

    let mut all_peers = Vec::new();
    let mut queried = std::collections::HashSet::new();

    // Iterative lookup: query closest nodes, then query the nodes they return
    for round in 0..3 {
        let nodes_to_query: Vec<DhtNode> = {
            let rt = routing_table.read();
            rt.closest_nodes(info_hash, ALPHA * 2)
                .into_iter()
                .filter(|n| !queried.contains(&n.addr))
                .take(ALPHA)
                .collect()
        };

        if nodes_to_query.is_empty() {
            break;
        }

        for node in &nodes_to_query {
            queried.insert(node.addr);
            let tid = random_tid();
            let msg = build_get_peers(&tid, &own_id, info_hash);
            let _ = socket.send_to(&msg, node.addr).await;
        }

        // Wait a bit for responses to arrive (they're handled by the listener)
        tokio::time::sleep(Duration::from_millis(500 * (round + 1) as u64)).await;
    }

    all_peers
}
