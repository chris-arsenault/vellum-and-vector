//! Spatially partitioned, range-readable network (`SpatialGraph<N, E>`).
use super::{
    pack::{
        decode_cbor, encode_cbor, morton_key, read_chunks, read_header, union_bounds, write_pack,
        BinReader, BinWriter, ContainerKind, PreparedChunk,
    },
    ByteStore, LazyChunks, PackBacking, PersistentProduct,
};
use crate::spatial::intersects;
use atlas_map::{Bounds, Id};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    collections::BTreeSet,
    sync::{Arc, RwLock},
};

const DEFAULT_NODE_CHUNK: usize = 128;
const DEFAULT_EDGE_CHUNK: usize = 64;

pub trait SpatialNode: Clone + Serialize + DeserializeOwned + Send + Sync + 'static {
    fn node_id(&self) -> Id;
    fn node_point(&self) -> [f64; 2];
}

pub trait SpatialEdge: Clone + Serialize + DeserializeOwned + Send + Sync + 'static {
    fn edge_id(&self) -> Id;
    fn start_node(&self) -> Id;
    fn end_node(&self) -> Id;
    fn edge_bounds(&self) -> Bounds;
}

/// Spatially partitioned graph whose nodes and edges are stored in Morton-ordered chunks.
///
/// Edge chunks record boundary-port node references in the header so [`SpatialGraph::slice_bounds`]
/// loads only intersecting edge chunks plus their incident endpoint nodes.
pub struct SpatialGraph<N: SpatialNode, E: SpatialEdge> {
    world_bounds: Bounds,
    node_bounds: Vec<Bounds>,
    edge_bounds: Vec<Bounds>,
    node_counts: Vec<u32>,
    edge_counts: Vec<u32>,
    /// Sorted `(node_id, node_chunk_idx)`.
    node_index: Vec<(Id, u32)>,
    /// Sorted `(edge_id, edge_chunk_idx)`.
    edge_index: Vec<(Id, u32)>,
    /// For each edge chunk, the distinct node chunk indices needed for its endpoints.
    edge_ports: Vec<Vec<u32>>,
    /// Sorted `(node_id, edge_chunk_idx)` for incident outgoing/incoming lookup.
    adjacency: Vec<(Id, u32)>,
    meta: Vec<u8>,
    node_chunks: LazyChunks<N>,
    edge_chunks: LazyChunks<E>,
    backing: Option<PackBacking>,
}

impl<N: SpatialNode, E: SpatialEdge> Clone for SpatialGraph<N, E> {
    fn clone(&self) -> Self {
        let nc = self
            .node_chunks
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| vec![None; self.node_bounds.len()]);
        let ec = self
            .edge_chunks
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| vec![None; self.edge_bounds.len()]);
        Self {
            world_bounds: self.world_bounds,
            node_bounds: self.node_bounds.clone(),
            edge_bounds: self.edge_bounds.clone(),
            node_counts: self.node_counts.clone(),
            edge_counts: self.edge_counts.clone(),
            node_index: self.node_index.clone(),
            edge_index: self.edge_index.clone(),
            edge_ports: self.edge_ports.clone(),
            adjacency: self.adjacency.clone(),
            meta: self.meta.clone(),
            node_chunks: RwLock::new(nc),
            edge_chunks: RwLock::new(ec),
            backing: self.backing.clone(),
        }
    }
}

impl<N: SpatialNode + std::fmt::Debug, E: SpatialEdge + std::fmt::Debug> std::fmt::Debug
    for SpatialGraph<N, E>
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpatialGraph")
            .field("world_bounds", &self.world_bounds)
            .field("nodes", &self.node_len())
            .field("edges", &self.edge_len())
            .finish()
    }
}

impl<N: SpatialNode, E: SpatialEdge> Default for SpatialGraph<N, E> {
    fn default() -> Self {
        Self::empty()
    }
}

struct SlicedEdges<E> {
    chunks: Vec<usize>,
    edges: Vec<E>,
    needed_nodes: BTreeSet<Id>,
}

impl<N: SpatialNode, E: SpatialEdge> SpatialGraph<N, E> {
    pub fn empty() -> Self {
        Self {
            world_bounds: Bounds(0., 0., 0., 0.),
            node_bounds: vec![],
            edge_bounds: vec![],
            node_counts: vec![],
            edge_counts: vec![],
            node_index: vec![],
            edge_index: vec![],
            edge_ports: vec![],
            adjacency: vec![],
            meta: vec![],
            node_chunks: RwLock::new(vec![]),
            edge_chunks: RwLock::new(vec![]),
            backing: None,
        }
    }

    pub fn from_parts(nodes: Vec<N>, edges: Vec<E>) -> Self {
        Self::from_parts_with_sizes(nodes, edges, DEFAULT_NODE_CHUNK, DEFAULT_EDGE_CHUNK, vec![])
    }

    pub fn from_parts_with_meta<M: Serialize>(
        nodes: Vec<N>,
        edges: Vec<E>,
        meta: &M,
    ) -> Result<Self, String> {
        let meta_bytes = encode_cbor(meta)?;
        Ok(Self::from_parts_with_sizes(
            nodes,
            edges,
            DEFAULT_NODE_CHUNK,
            DEFAULT_EDGE_CHUNK,
            meta_bytes,
        ))
    }

    pub fn from_parts_with_sizes(
        nodes: Vec<N>,
        edges: Vec<E>,
        node_chunk_size: usize,
        edge_chunk_size: usize,
        meta: Vec<u8>,
    ) -> Self {
        if nodes.is_empty() && edges.is_empty() {
            return Self {
                meta,
                ..Self::empty()
            };
        }
        let mut world: Option<Bounds> = None;
        let mut keyed_nodes: Vec<(Bounds, N)> = nodes
            .into_iter()
            .map(|n| {
                let [x, y] = n.node_point();
                let b = Bounds(x, y, x, y);
                world = Some(match world {
                    Some(w) => union_bounds(w, b),
                    None => b,
                });
                (b, n)
            })
            .collect();
        let mut keyed_edges: Vec<(Bounds, E)> = edges
            .into_iter()
            .map(|e| {
                let b = e.edge_bounds();
                world = Some(match world {
                    Some(w) => union_bounds(w, b),
                    None => b,
                });
                (b, e)
            })
            .collect();
        let world_bounds = world.unwrap_or(Bounds(0., 0., 0., 0.));

        let n_step = node_chunk_size.max(1);
        let e_step = edge_chunk_size.max(1);
        if keyed_nodes.len() > n_step {
            keyed_nodes.sort_by_key(|(b, _)| morton_key([b.0, b.1], world_bounds));
        }
        if keyed_edges.len() > e_step {
            keyed_edges.sort_by_key(|(b, _)| {
                morton_key([0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)], world_bounds)
            });
        }

        let mut node_bounds = Vec::new();
        let mut node_counts = Vec::new();
        let mut node_index = Vec::with_capacity(keyed_nodes.len());
        let mut node_chunks = Vec::new();
        let mut iter = keyed_nodes.into_iter();
        let mut nc_idx = 0u32;
        loop {
            let mut batch = Vec::with_capacity(n_step);
            let mut bounds: Option<Bounds> = None;
            for _ in 0..n_step {
                let Some((b, n)) = iter.next() else { break };
                bounds = Some(match bounds {
                    Some(prev) => union_bounds(prev, b),
                    None => b,
                });
                node_index.push((n.node_id(), nc_idx));
                batch.push(n);
            }
            let Some(b) = bounds else { break };
            node_bounds.push(b);
            node_counts.push(batch.len() as u32);
            node_chunks.push(Some(Arc::new(batch)));
            nc_idx += 1;
        }
        node_index.sort_unstable_by_key(|&(id, _)| id);

        let mut edge_bounds = Vec::new();
        let mut edge_counts = Vec::new();
        let mut edge_index = Vec::with_capacity(keyed_edges.len());
        let mut edge_ports = Vec::new();
        let mut adjacency = Vec::new();
        let mut edge_chunks = Vec::new();
        let mut e_iter = keyed_edges.into_iter();
        let mut ec_idx = 0u32;
        loop {
            let mut batch = Vec::with_capacity(e_step);
            let mut bounds: Option<Bounds> = None;
            let mut ports = BTreeSet::new();
            for _ in 0..e_step {
                let Some((b, e)) = e_iter.next() else { break };
                bounds = Some(match bounds {
                    Some(prev) => union_bounds(prev, b),
                    None => b,
                });
                edge_index.push((e.edge_id(), ec_idx));
                for endpoint in [e.start_node(), e.end_node()] {
                    adjacency.push((endpoint, ec_idx));
                    if let Ok(pos) = node_index.binary_search_by_key(&endpoint, |&(id, _)| id) {
                        ports.insert(node_index[pos].1);
                    }
                }
                batch.push(e);
            }
            let Some(b) = bounds else { break };
            edge_bounds.push(b);
            edge_counts.push(batch.len() as u32);
            edge_ports.push(ports.into_iter().collect());
            edge_chunks.push(Some(Arc::new(batch)));
            ec_idx += 1;
        }
        edge_index.sort_unstable_by_key(|&(id, _)| id);
        adjacency.sort_unstable();
        adjacency.dedup();

        Self {
            world_bounds,
            node_bounds,
            edge_bounds,
            node_counts,
            edge_counts,
            node_index,
            edge_index,
            edge_ports,
            adjacency,
            meta,
            node_chunks: RwLock::new(node_chunks),
            edge_chunks: RwLock::new(edge_chunks),
            backing: None,
        }
    }

    pub fn meta<M: DeserializeOwned>(&self) -> Result<M, String> {
        decode_cbor(&self.meta)
    }

    pub fn node_len(&self) -> usize {
        self.node_counts.iter().map(|&c| c as usize).sum()
    }

    pub fn edge_len(&self) -> usize {
        self.edge_counts.iter().map(|&c| c as usize).sum()
    }

    pub fn world_bounds(&self) -> Bounds {
        self.world_bounds
    }

    fn ensure_node_chunks(&self, indices: &[usize]) -> Result<(), String> {
        if indices.is_empty() {
            return Ok(());
        }
        let missing: Vec<usize> = {
            let guard = self
                .node_chunks
                .read()
                .map_err(|_| "SpatialGraph node lock poisoned")?;
            indices
                .iter()
                .copied()
                .filter(|&i| guard.get(i).is_some_and(Option::is_none))
                .collect()
        };
        if missing.is_empty() {
            return Ok(());
        }
        let backing = self
            .backing
            .as_ref()
            .ok_or("SpatialGraph missing backing store for unloaded node chunk")?;
        let decoded = read_chunks(
            backing.store.as_ref(),
            &backing.key,
            &backing.spans,
            &missing,
        )?;
        let mut parsed = Vec::with_capacity(decoded.len());
        for (idx, bytes) in decoded {
            let nodes: Vec<N> = decode_cbor(&bytes)?;
            parsed.push((idx, Arc::new(nodes)));
        }
        let mut guard = self
            .node_chunks
            .write()
            .map_err(|_| "SpatialGraph node lock poisoned")?;
        for (idx, arc) in parsed {
            guard[idx] = Some(arc);
        }
        Ok(())
    }

    fn ensure_edge_chunks(&self, indices: &[usize]) -> Result<(), String> {
        if indices.is_empty() {
            return Ok(());
        }
        let missing: Vec<usize> = {
            let guard = self
                .edge_chunks
                .read()
                .map_err(|_| "SpatialGraph edge lock poisoned")?;
            indices
                .iter()
                .copied()
                .filter(|&i| guard.get(i).is_some_and(Option::is_none))
                .collect()
        };
        if missing.is_empty() {
            return Ok(());
        }
        let backing = self
            .backing
            .as_ref()
            .ok_or("SpatialGraph missing backing store for unloaded edge chunk")?;
        let offset = self.node_bounds.len();
        let pack_indices: Vec<usize> = missing.iter().map(|&i| offset + i).collect();
        let decoded = read_chunks(
            backing.store.as_ref(),
            &backing.key,
            &backing.spans,
            &pack_indices,
        )?;
        let mut parsed = Vec::with_capacity(decoded.len());
        for (pack_idx, bytes) in decoded {
            let edges: Vec<E> = decode_cbor(&bytes)?;
            parsed.push((pack_idx - offset, Arc::new(edges)));
        }
        let mut guard = self
            .edge_chunks
            .write()
            .map_err(|_| "SpatialGraph edge lock poisoned")?;
        for (idx, arc) in parsed {
            guard[idx] = Some(arc);
        }
        Ok(())
    }

    pub fn node(&self, id: Id) -> Result<Option<N>, String> {
        let Ok(pos) = self.node_index.binary_search_by_key(&id, |&(k, _)| k) else {
            return Ok(None);
        };
        let chunk = self.node_index[pos].1 as usize;
        self.ensure_node_chunks(&[chunk])?;
        let guard = self
            .node_chunks
            .read()
            .map_err(|_| "SpatialGraph node lock poisoned")?;
        Ok(guard[chunk]
            .as_ref()
            .and_then(|c| c.iter().find(|n| n.node_id() == id).cloned()))
    }

    pub fn edge(&self, id: Id) -> Result<Option<E>, String> {
        let Ok(pos) = self.edge_index.binary_search_by_key(&id, |&(k, _)| k) else {
            return Ok(None);
        };
        let chunk = self.edge_index[pos].1 as usize;
        self.ensure_edge_chunks(&[chunk])?;
        let guard = self
            .edge_chunks
            .read()
            .map_err(|_| "SpatialGraph edge lock poisoned")?;
        Ok(guard[chunk]
            .as_ref()
            .and_then(|c| c.iter().find(|e| e.edge_id() == id).cloned()))
    }

    /// Return all edges incident to `node_id` (either `from_node` or `to_node`).
    pub fn incident_edges(&self, node_id: Id) -> Result<Vec<E>, String> {
        let start = self.adjacency.partition_point(|&(id, _)| id < node_id);
        let mut chunks = Vec::new();
        for &(id, c) in &self.adjacency[start..] {
            if id != node_id {
                break;
            }
            chunks.push(c as usize);
        }
        self.ensure_edge_chunks(&chunks)?;
        let guard = self
            .edge_chunks
            .read()
            .map_err(|_| "SpatialGraph edge lock poisoned")?;
        let mut out = Vec::new();
        for idx in chunks {
            if let Some(chunk) = &guard[idx] {
                for e in chunk.iter() {
                    if e.start_node() == node_id || e.end_node() == node_id {
                        out.push(e.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    /// Return all edges whose bounding box intersects `bounds`.
    pub fn query_edges(&self, bounds: Bounds) -> Result<Vec<E>, String> {
        if self.edge_bounds.is_empty() || !intersects(self.world_bounds, bounds) {
            return Ok(vec![]);
        }
        let wanted: Vec<usize> = self
            .edge_bounds
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| intersects(b, bounds).then_some(i))
            .collect();
        self.ensure_edge_chunks(&wanted)?;
        let guard = self
            .edge_chunks
            .read()
            .map_err(|_| "SpatialGraph edge lock poisoned")?;
        let mut out = Vec::new();
        for idx in wanted {
            if let Some(chunk) = &guard[idx] {
                for e in chunk.iter() {
                    if intersects(e.edge_bounds(), bounds) {
                        out.push(e.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn load_all(&self) -> Result<(Vec<N>, Vec<E>), String> {
        let all_n: Vec<usize> = (0..self.node_bounds.len()).collect();
        let all_e: Vec<usize> = (0..self.edge_bounds.len()).collect();
        self.ensure_node_chunks(&all_n)?;
        self.ensure_edge_chunks(&all_e)?;
        let ng = self
            .node_chunks
            .read()
            .map_err(|_| "SpatialGraph node lock poisoned")?;
        let eg = self
            .edge_chunks
            .read()
            .map_err(|_| "SpatialGraph edge lock poisoned")?;
        let mut nodes = Vec::with_capacity(self.node_len());
        for c in ng.iter().flatten() {
            nodes.extend(c.iter().cloned());
        }
        let mut edges = Vec::with_capacity(self.edge_len());
        for c in eg.iter().flatten() {
            edges.extend(c.iter().cloned());
        }
        Ok((nodes, edges))
    }

    fn collect_sliced_edges(&self, bounds: Bounds) -> Result<SlicedEdges<E>, String> {
        let wanted_edges: Vec<usize> = self
            .edge_bounds
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| intersects(b, bounds).then_some(i))
            .collect();
        self.ensure_edge_chunks(&wanted_edges)?;
        let mut edges = Vec::new();
        let mut needed_nodes = BTreeSet::new();
        let eg = self
            .edge_chunks
            .read()
            .map_err(|_| "SpatialGraph edge lock poisoned")?;
        for &idx in &wanted_edges {
            if let Some(chunk) = &eg[idx] {
                for e in chunk.iter() {
                    if intersects(e.edge_bounds(), bounds) {
                        needed_nodes.insert(e.start_node());
                        needed_nodes.insert(e.end_node());
                        edges.push(e.clone());
                    }
                }
            }
        }
        Ok(SlicedEdges {
            chunks: wanted_edges,
            edges,
            needed_nodes,
        })
    }

    fn collect_sliced_nodes(
        &self,
        bounds: Bounds,
        wanted_edges: &[usize],
        needed_node_ids: &BTreeSet<Id>,
    ) -> Result<Vec<N>, String> {
        let mut wanted_node_chunks = BTreeSet::new();
        for (i, &b) in self.node_bounds.iter().enumerate() {
            if intersects(b, bounds) {
                wanted_node_chunks.insert(i);
            }
        }
        for &e_idx in wanted_edges {
            for &port_chunk in &self.edge_ports[e_idx] {
                wanted_node_chunks.insert(port_chunk as usize);
            }
        }
        let wanted_nodes: Vec<usize> = wanted_node_chunks.into_iter().collect();
        self.ensure_node_chunks(&wanted_nodes)?;
        let ng = self
            .node_chunks
            .read()
            .map_err(|_| "SpatialGraph node lock poisoned")?;
        let mut nodes = Vec::new();
        for idx in wanted_nodes {
            if let Some(chunk) = &ng[idx] {
                for n in chunk.iter() {
                    let [x, y] = n.node_point();
                    if needed_node_ids.contains(&n.node_id())
                        || intersects(Bounds(x, y, x, y), bounds)
                    {
                        nodes.push(n.clone());
                    }
                }
            }
        }
        Ok(nodes)
    }

    fn encode_metadata(&self) -> Result<Vec<u8>, String> {
        let mut w = BinWriter::with_capacity(256);
        w.write_bounds(self.world_bounds);
        w.write_u32(self.node_bounds.len() as u32);
        for (&b, &c) in self.node_bounds.iter().zip(&self.node_counts) {
            w.write_bounds(b);
            w.write_u32(c);
        }
        w.write_u32(self.edge_bounds.len() as u32);
        for (&b, &c) in self.edge_bounds.iter().zip(&self.edge_counts) {
            w.write_bounds(b);
            w.write_u32(c);
        }
        w.write_u32(self.node_index.len() as u32);
        for &(id, c) in &self.node_index {
            w.write_id(id);
            w.write_u32(c);
        }
        w.write_u32(self.edge_index.len() as u32);
        for &(id, c) in &self.edge_index {
            w.write_id(id);
            w.write_u32(c);
        }
        for ports in &self.edge_ports {
            w.write_u32(ports.len() as u32);
            for &p in ports {
                w.write_u32(p);
            }
        }
        w.write_u32(self.adjacency.len() as u32);
        for &(id, c) in &self.adjacency {
            w.write_id(id);
            w.write_u32(c);
        }
        w.write_bytes(&self.meta)?;
        Ok(w.into_bytes())
    }
}

impl<N: SpatialNode, E: SpatialEdge> PersistentProduct for SpatialGraph<N, E> {
    const KIND: ContainerKind = ContainerKind::SpatialGraph;

    fn write_to(&self, store: &dyn ByteStore, key: &str) -> Result<(), String> {
        let all_n: Vec<usize> = (0..self.node_bounds.len()).collect();
        let all_e: Vec<usize> = (0..self.edge_bounds.len()).collect();
        self.ensure_node_chunks(&all_n)?;
        self.ensure_edge_chunks(&all_e)?;
        let ng = self
            .node_chunks
            .read()
            .map_err(|_| "SpatialGraph node lock poisoned")?;
        let eg = self
            .edge_chunks
            .read()
            .map_err(|_| "SpatialGraph edge lock poisoned")?;
        let mut prepared = Vec::with_capacity(ng.len() + eg.len());
        for chunk in ng.iter() {
            let raw = encode_cbor(chunk.as_deref().ok_or("Missing node chunk")?)?;
            prepared.push(PreparedChunk::from_raw(&raw)?);
        }
        for chunk in eg.iter() {
            let raw = encode_cbor(chunk.as_deref().ok_or("Missing edge chunk")?)?;
            prepared.push(PreparedChunk::from_raw(&raw)?);
        }
        drop(ng);
        drop(eg);
        let metadata = self.encode_metadata()?;
        let pack = write_pack(Self::KIND, &metadata, &prepared)?;
        store.put(key, &pack)
    }

    fn open(store: Arc<dyn ByteStore>, key: String) -> Result<Self, String> {
        let header = read_header(store.as_ref(), &key, Self::KIND)?;
        let mut r = BinReader::new(&header.metadata);
        let world_bounds = r.read_bounds()?;
        let nc = r.read_u32()? as usize;
        let mut node_bounds = Vec::with_capacity(nc);
        let mut node_counts = Vec::with_capacity(nc);
        for _ in 0..nc {
            node_bounds.push(r.read_bounds()?);
            node_counts.push(r.read_u32()?);
        }
        let ec = r.read_u32()? as usize;
        let mut edge_bounds = Vec::with_capacity(ec);
        let mut edge_counts = Vec::with_capacity(ec);
        for _ in 0..ec {
            edge_bounds.push(r.read_bounds()?);
            edge_counts.push(r.read_u32()?);
        }
        if nc + ec != header.spans.len() {
            return Err("SpatialGraph chunk span mismatch".into());
        }
        let ni = r.read_u32()? as usize;
        let mut node_index = Vec::with_capacity(ni);
        for _ in 0..ni {
            node_index.push((r.read_id()?, r.read_u32()?));
        }
        let ei = r.read_u32()? as usize;
        let mut edge_index = Vec::with_capacity(ei);
        for _ in 0..ei {
            edge_index.push((r.read_id()?, r.read_u32()?));
        }
        let mut edge_ports = Vec::with_capacity(ec);
        for _ in 0..ec {
            let plen = r.read_u32()? as usize;
            let mut ports = Vec::with_capacity(plen);
            for _ in 0..plen {
                ports.push(r.read_u32()?);
            }
            edge_ports.push(ports);
        }
        let alen = r.read_u32()? as usize;
        let mut adjacency = Vec::with_capacity(alen);
        for _ in 0..alen {
            adjacency.push((r.read_id()?, r.read_u32()?));
        }
        let meta = r.read_bytes()?;
        Ok(Self {
            world_bounds,
            node_bounds,
            edge_bounds,
            node_counts,
            edge_counts,
            node_index,
            edge_index,
            edge_ports,
            adjacency,
            meta,
            node_chunks: RwLock::new(vec![None; nc]),
            edge_chunks: RwLock::new(vec![None; ec]),
            backing: Some(PackBacking {
                store,
                key,
                spans: header.spans.into(),
            }),
        })
    }

    /// Extract the self-consistent subgraph overlapping `bounds`, fetching only intersecting edge
    /// chunks, their boundary-port endpoint node chunks, and node chunks intersecting `bounds`.
    fn slice_bounds(&self, bounds: Bounds) -> Result<Self, String> {
        if !intersects(self.world_bounds, bounds) {
            return Ok(Self {
                meta: self.meta.clone(),
                ..Self::empty()
            });
        }
        let sliced = self.collect_sliced_edges(bounds)?;
        let nodes = self.collect_sliced_nodes(bounds, &sliced.chunks, &sliced.needed_nodes)?;
        Ok(Self::from_parts_with_sizes(
            nodes,
            sliced.edges,
            DEFAULT_NODE_CHUNK,
            DEFAULT_EDGE_CHUNK,
            self.meta.clone(),
        ))
    }
}
