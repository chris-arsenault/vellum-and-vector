//! Curated persistent containers and host-agnostic range-readable pack storage ([ADR 0026]).
//!
//! Every V2 product persists through one of four curated containers:
//! - [`SpatialSet`] — spatially indexed feature collections with `Bounds` slicing and ID lookup
//! - [`SpatialGraph`] — spatially partitioned networks with boundary ports
//! - [`TiledField`] and [`AdaptiveSurface`] — macro-tiled dense fields and adaptive terrain tiles
//! - [`KeyedTable`] and [`Document`] — key-indexed lookup tables and small structured records
//!
//! Host crates (`atlas-host`) supply [`ByteStore`] implementations for local filesystem and S3.
// Arconis: docs/architecture/subsystems.arconis#item=numerical — curated persistent containers and range-readable packs.
pub mod keyed;
pub mod ledger;
pub mod pack;
pub mod products;
pub mod spatial_graph;
pub mod spatial_set;
#[cfg(test)]
mod tests;
pub mod tiled_field;

pub use keyed::{Document, KeyedTable};
pub use ledger::{LazyBacking, PriorRef, RevisionManifest, StoredProduct};
pub use pack::{compact_geometry, compact_id, geometry_bounds, ContainerKind};
pub use spatial_graph::{SpatialEdge, SpatialGraph, SpatialNode};
pub use spatial_set::{SpatialItem, SpatialSet};
pub use tiled_field::{AdaptiveSurface, TiledField};

use atlas_map::{Bounds, Id};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, RwLock,
    },
};

/// Shared lazy chunk cache used across all persistent containers.
pub(crate) type LazyChunks<T> = RwLock<Vec<Option<Arc<Vec<T>>>>>;

/// Host-agnostic key/byte-range store for immutable generation packs and manifests.
///
/// `get_range` clamps cleanly at EOF (matching HTTP `Range` / S3 `GetObject`) so optimistic
/// header prefetches succeed in one call on small objects.
pub trait ByteStore: Send + Sync {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), String>;
    fn get_range(&self, key: &str, offset: u64, len: usize) -> Result<Vec<u8>, String>;
    fn exists(&self, key: &str) -> Result<bool, String>;
    fn delete(&self, key: &str) -> Result<(), String>;
    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, String>;
    fn delete_prefix(&self, prefix: &str) -> Result<usize, String> {
        let keys = self.list_prefix(prefix)?;
        for key in &keys {
            self.delete(key)?;
        }
        Ok(keys.len())
    }
}

/// Reference to a persisted product pack stored in a [`ByteStore`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductRef {
    pub revision_id: Id,
    pub key: String,
    pub kind: u16,
}

/// Shared lazy backing handle attached to a container opened from a [`ByteStore`].
#[derive(Clone)]
pub struct PackBacking {
    pub store: Arc<dyn ByteStore>,
    pub key: String,
    pub spans: Arc<[pack::ChunkSpan]>,
}

/// Common persistence contract implemented by the four curated containers.
pub trait PersistentProduct: Sized {
    const KIND: ContainerKind;
    fn write_to(&self, store: &dyn ByteStore, key: &str) -> Result<(), String>;
    fn open(store: Arc<dyn ByteStore>, key: String) -> Result<Self, String>;
    fn slice_bounds(&self, bounds: Bounds) -> Result<Self, String>;
}

/// Canonical storage key for a product pack under a map directory.
pub fn product_key(map_id: Id, owner: &str, revision_id: Id) -> String {
    format!("{map_id}/products/{owner}/{revision_id}.avpk")
}

/// Canonical storage key for a published revision's manifest.
pub fn manifest_key(map_id: Id, revision: Id) -> String {
    format!("{map_id}/manifests/{revision}.avpk")
}

/// Canonical storage key for an adaptive terrain surface pack.
pub fn surface_key(map_id: Id, revision: Id) -> String {
    format!("{map_id}/surfaces/{revision}.avpk")
}

/// Canonical storage key for a map's living published head pointer (`Document<MapRef>`).
pub fn head_key(map_id: Id) -> String {
    format!("{map_id}/head.avpk")
}

/// In-memory [`ByteStore`] with read/range instrumentation for tests and benchmarks.
#[derive(Default)]
pub struct MemoryStore {
    objects: Mutex<BTreeMap<String, Vec<u8>>>,
    range_reads: AtomicUsize,
    range_bytes: AtomicUsize,
    writes: AtomicUsize,
}

impl MemoryStore {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    pub fn range_reads(&self) -> usize {
        self.range_reads.load(Ordering::Relaxed)
    }
    pub fn range_bytes(&self) -> usize {
        self.range_bytes.load(Ordering::Relaxed)
    }
    pub fn writes(&self) -> usize {
        self.writes.load(Ordering::Relaxed)
    }
    pub fn reset_stats(&self) {
        self.range_reads.store(0, Ordering::Relaxed);
        self.range_bytes.store(0, Ordering::Relaxed);
        self.writes.store(0, Ordering::Relaxed);
    }
    pub fn object_len(&self, key: &str) -> Option<usize> {
        self.objects.lock().ok()?.get(key).map(Vec::len)
    }
    pub fn keys(&self) -> Vec<String> {
        self.objects
            .lock()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }
}

impl ByteStore for MemoryStore {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
        let mut map = self.objects.lock().map_err(|_| "MemoryStore poisoned")?;
        map.insert(key.to_owned(), bytes.to_vec());
        self.writes.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn get_range(&self, key: &str, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        let map = self.objects.lock().map_err(|_| "MemoryStore poisoned")?;
        let data = map
            .get(key)
            .ok_or_else(|| format!("Missing store object {key}"))?;
        let start = usize::try_from(offset).map_err(|_| "Range offset overflow")?;
        if start >= data.len() {
            self.range_reads.fetch_add(1, Ordering::Relaxed);
            return Ok(vec![]);
        }
        let end = start.saturating_add(len).min(data.len());
        let slice = data[start..end].to_vec();
        self.range_reads.fetch_add(1, Ordering::Relaxed);
        self.range_bytes.fetch_add(slice.len(), Ordering::Relaxed);
        Ok(slice)
    }
    fn exists(&self, key: &str) -> Result<bool, String> {
        let map = self.objects.lock().map_err(|_| "MemoryStore poisoned")?;
        Ok(map.contains_key(key))
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        let mut map = self.objects.lock().map_err(|_| "MemoryStore poisoned")?;
        map.remove(key);
        Ok(())
    }
    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, String> {
        let clean = prefix.trim_matches('/');
        if clean.is_empty() {
            return Err("Empty generation store prefix".into());
        }
        let dir = format!("{clean}/");
        let map = self.objects.lock().map_err(|_| "MemoryStore poisoned")?;
        Ok(map
            .keys()
            .filter(|k| k.as_str() == clean || k.starts_with(&dir))
            .cloned()
            .collect())
    }
}
