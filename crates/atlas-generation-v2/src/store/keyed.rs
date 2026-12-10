//! Key-indexed selective tables (`KeyedTable<K, V>`) and lazy structured records (`Document<T>`).
use super::{
    pack::{
        decode_cbor, encode_cbor, read_chunks, read_header, write_pack, BinReader, BinWriter,
        ContainerKind, PreparedChunk,
    },
    ByteStore, LazyChunks, PackBacking, PersistentProduct,
};
use atlas_map::Bounds;
use serde::{de::DeserializeOwned, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};

const DEFAULT_TABLE_CHUNK: usize = 64;

/// Sorted key-value table partitioned into compressed chunks with a `(min_key, max_key)` header
/// index so point lookups and selective batch reads fault in only matching chunks.
pub struct KeyedTable<K, V>
where
    K: Ord + Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    V: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    ranges: Vec<(K, K)>,
    total_len: usize,
    meta: Vec<u8>,
    chunks: LazyChunks<(K, V)>,
    backing: Option<PackBacking>,
}

impl<K, V> Clone for KeyedTable<K, V>
where
    K: Ord + Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    V: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn clone(&self) -> Self {
        let loaded = self
            .chunks
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| vec![None; self.ranges.len()]);
        Self {
            ranges: self.ranges.clone(),
            total_len: self.total_len,
            meta: self.meta.clone(),
            chunks: RwLock::new(loaded),
            backing: self.backing.clone(),
        }
    }
}

impl<K, V> Default for KeyedTable<K, V>
where
    K: Ord + Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    V: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn default() -> Self {
        Self::empty()
    }
}

impl<K, V> std::fmt::Debug for KeyedTable<K, V>
where
    K: Ord + Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    V: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyedTable")
            .field("entries", &self.total_len)
            .field("chunks", &self.ranges.len())
            .finish()
    }
}

impl<K, V> KeyedTable<K, V>
where
    K: Ord + Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    V: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    pub fn empty() -> Self {
        Self {
            ranges: vec![],
            total_len: 0,
            meta: vec![],
            chunks: RwLock::new(vec![]),
            backing: None,
        }
    }

    pub fn from_map(map: BTreeMap<K, V>) -> Self {
        Self::from_entries_with_chunk_size(map.into_iter().collect(), DEFAULT_TABLE_CHUNK, vec![])
    }

    pub fn from_map_with_meta<M: Serialize>(map: BTreeMap<K, V>, meta: &M) -> Result<Self, String> {
        let meta_bytes = encode_cbor(meta)?;
        Ok(Self::from_entries_with_chunk_size(
            map.into_iter().collect(),
            DEFAULT_TABLE_CHUNK,
            meta_bytes,
        ))
    }

    pub fn from_entries_with_chunk_size(
        mut entries: Vec<(K, V)>,
        chunk_size: usize,
        meta: Vec<u8>,
    ) -> Self {
        if entries.is_empty() {
            return Self {
                meta,
                ..Self::empty()
            };
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let total_len = entries.len();
        let step = chunk_size.max(1);
        let mut ranges = Vec::new();
        let mut chunks = Vec::new();
        let mut iter = entries.into_iter();
        loop {
            let mut batch = Vec::with_capacity(step);
            for _ in 0..step {
                let Some(pair) = iter.next() else { break };
                batch.push(pair);
            }
            if batch.is_empty() {
                break;
            }
            let min_k = batch[0].0.clone();
            let max_k = batch[batch.len() - 1].0.clone();
            ranges.push((min_k, max_k));
            chunks.push(Some(Arc::new(batch)));
        }
        Self {
            ranges,
            total_len,
            meta,
            chunks: RwLock::new(chunks),
            backing: None,
        }
    }

    pub fn meta<M: DeserializeOwned>(&self) -> Result<M, String> {
        decode_cbor(&self.meta)
    }

    pub fn len(&self) -> usize {
        self.total_len
    }

    pub fn is_empty(&self) -> bool {
        self.total_len == 0
    }

    pub fn chunk_count(&self) -> usize {
        self.ranges.len()
    }

    pub fn loaded_chunk_count(&self) -> usize {
        self.chunks
            .read()
            .map(|g| g.iter().filter(|c| c.is_some()).count())
            .unwrap_or(0)
    }

    fn chunk_for_key(&self, key: &K) -> Option<usize> {
        let idx = self.ranges.partition_point(|(_, max_k)| max_k < key);
        (idx < self.ranges.len() && &self.ranges[idx].0 <= key).then_some(idx)
    }

    fn ensure_chunks(&self, indices: &[usize]) -> Result<(), String> {
        if indices.is_empty() {
            return Ok(());
        }
        let missing: Vec<usize> = {
            let guard = self.chunks.read().map_err(|_| "KeyedTable lock poisoned")?;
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
            .ok_or("KeyedTable missing backing store for unloaded chunk")?;
        let decoded = read_chunks(
            backing.store.as_ref(),
            &backing.key,
            &backing.spans,
            &missing,
        )?;
        let mut parsed = Vec::with_capacity(decoded.len());
        for (idx, bytes) in decoded {
            let pairs: Vec<(K, V)> = decode_cbor(&bytes)?;
            parsed.push((idx, Arc::new(pairs)));
        }
        let mut guard = self
            .chunks
            .write()
            .map_err(|_| "KeyedTable lock poisoned")?;
        for (idx, arc) in parsed {
            guard[idx] = Some(arc);
        }
        Ok(())
    }

    /// Look up one entry by key, faulting in at most one chunk.
    pub fn get(&self, key: &K) -> Result<Option<V>, String> {
        let Some(chunk) = self.chunk_for_key(key) else {
            return Ok(None);
        };
        self.ensure_chunks(&[chunk])?;
        let guard = self.chunks.read().map_err(|_| "KeyedTable lock poisoned")?;
        let Some(pairs) = &guard[chunk] else {
            return Ok(None);
        };
        Ok(pairs
            .binary_search_by(|(k, _)| k.cmp(key))
            .ok()
            .map(|i| pairs[i].1.clone()))
    }

    /// Fetch a subset of keys in one coalesced batch of range reads.
    pub fn get_many(&self, keys: &[K]) -> Result<BTreeMap<K, V>, String> {
        let mut wanted = Vec::new();
        for k in keys {
            if let Some(chunk) = self.chunk_for_key(k) {
                wanted.push(chunk);
            }
        }
        wanted.sort_unstable();
        wanted.dedup();
        self.ensure_chunks(&wanted)?;
        let guard = self.chunks.read().map_err(|_| "KeyedTable lock poisoned")?;
        let mut out = BTreeMap::new();
        for k in keys {
            if let Some(chunk) = self.chunk_for_key(k) {
                if let Some(pairs) = &guard[chunk] {
                    if let Ok(i) = pairs.binary_search_by(|(cand, _)| cand.cmp(k)) {
                        out.insert(k.clone(), pairs[i].1.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn load_all(&self) -> Result<BTreeMap<K, V>, String> {
        let all: Vec<usize> = (0..self.ranges.len()).collect();
        self.ensure_chunks(&all)?;
        let guard = self.chunks.read().map_err(|_| "KeyedTable lock poisoned")?;
        let mut out = BTreeMap::new();
        for chunk in guard.iter().flatten() {
            for (k, v) in chunk.iter() {
                out.insert(k.clone(), v.clone());
            }
        }
        Ok(out)
    }
}

impl<K, V> PersistentProduct for KeyedTable<K, V>
where
    K: Ord + Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    V: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    const KIND: ContainerKind = ContainerKind::KeyedTable;

    fn write_to(&self, store: &dyn ByteStore, key: &str) -> Result<(), String> {
        let all: Vec<usize> = (0..self.ranges.len()).collect();
        self.ensure_chunks(&all)?;
        let guard = self.chunks.read().map_err(|_| "KeyedTable lock poisoned")?;
        let mut prepared = Vec::with_capacity(guard.len());
        for slot in guard.iter() {
            let raw = encode_cbor(slot.as_deref().ok_or("Missing KeyedTable chunk")?)?;
            prepared.push(PreparedChunk::from_raw(&raw)?);
        }
        drop(guard);
        let mut w = BinWriter::with_capacity(128);
        w.write_u64(self.total_len as u64);
        let ranges_bytes = encode_cbor(&self.ranges)?;
        w.write_bytes(&ranges_bytes)?;
        w.write_bytes(&self.meta)?;
        let pack = write_pack(Self::KIND, &w.into_bytes(), &prepared)?;
        store.put(key, &pack)
    }

    fn open(store: Arc<dyn ByteStore>, key: String) -> Result<Self, String> {
        let header = read_header(store.as_ref(), &key, Self::KIND)?;
        let mut r = BinReader::new(&header.metadata);
        let total_len = r.read_u64()? as usize;
        let ranges: Vec<(K, K)> = decode_cbor(&r.read_bytes()?)?;
        if ranges.len() != header.spans.len() {
            return Err("KeyedTable chunk span mismatch".into());
        }
        let meta = r.read_bytes()?;
        Ok(Self {
            ranges,
            total_len,
            meta,
            chunks: RwLock::new(vec![None; header.spans.len()]),
            backing: Some(PackBacking {
                store,
                key,
                spans: header.spans.into(),
            }),
        })
    }

    fn slice_bounds(&self, _bounds: Bounds) -> Result<Self, String> {
        // Keyed tables are non-spatial; callers slice selectively with `get` / `get_many`.
        Ok(self.clone())
    }
}

/// Small non-spatial structured record stored as a single compressed pack and loaded lazily.
pub struct Document<T>
where
    T: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    value: RwLock<Option<Arc<T>>>,
    backing: Option<PackBacking>,
}

impl<T> Clone for Document<T>
where
    T: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn clone(&self) -> Self {
        let cached = self.value.read().ok().and_then(|g| g.clone());
        Self {
            value: RwLock::new(cached),
            backing: self.backing.clone(),
        }
    }
}

impl<T> std::fmt::Debug for Document<T>
where
    T: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("loaded", &self.is_loaded())
            .finish()
    }
}

impl<T> Document<T>
where
    T: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    pub fn new(value: T) -> Self {
        Self {
            value: RwLock::new(Some(Arc::new(value))),
            backing: None,
        }
    }

    pub fn from_arc(value: Arc<T>) -> Self {
        Self {
            value: RwLock::new(Some(value)),
            backing: None,
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.value.read().map(|g| g.is_some()).unwrap_or(false)
    }

    pub fn get(&self) -> Result<Arc<T>, String> {
        if let Some(v) = self
            .value
            .read()
            .map_err(|_| "Document lock poisoned")?
            .clone()
        {
            return Ok(v);
        }
        let backing = self
            .backing
            .as_ref()
            .ok_or("Document missing backing store")?;
        let chunks = read_chunks(backing.store.as_ref(), &backing.key, &backing.spans, &[0])?;
        let (_, raw) = chunks.into_iter().next().ok_or("Empty Document pack")?;
        let decoded: T = decode_cbor(&raw)?;
        let arc = Arc::new(decoded);
        *self.value.write().map_err(|_| "Document lock poisoned")? = Some(arc.clone());
        Ok(arc)
    }
}

impl<T> PersistentProduct for Document<T>
where
    T: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    const KIND: ContainerKind = ContainerKind::Document;

    fn write_to(&self, store: &dyn ByteStore, key: &str) -> Result<(), String> {
        let value = self.get()?;
        let raw = encode_cbor(value.as_ref())?;
        let chunk = PreparedChunk::from_raw(&raw)?;
        let pack = write_pack(Self::KIND, &[], &[chunk])?;
        store.put(key, &pack)
    }

    fn open(store: Arc<dyn ByteStore>, key: String) -> Result<Self, String> {
        let header = read_header(store.as_ref(), &key, Self::KIND)?;
        if header.spans.len() != 1 {
            return Err("Document pack must contain exactly one chunk".into());
        }
        Ok(Self {
            value: RwLock::new(None),
            backing: Some(PackBacking {
                store,
                key,
                spans: header.spans.into(),
            }),
        })
    }

    fn slice_bounds(&self, _bounds: Bounds) -> Result<Self, String> {
        Ok(self.clone())
    }
}
