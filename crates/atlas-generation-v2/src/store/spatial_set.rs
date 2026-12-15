//! Spatially partitioned, range-readable feature collection (`SpatialSet<T>`).
use super::{
    pack::{
        decode_cbor, encode_cbor, morton_key, read_chunks, read_header, read_raw_chunks,
        union_bounds, write_pack, BinReader, BinWriter, ContainerKind, PreparedChunk,
    },
    ByteStore, LazyChunks, PackBacking, PersistentProduct,
};
use crate::spatial::intersects;
use atlas_map::{Bounds, Id};
use serde::{de::DeserializeOwned, Serialize};
use std::sync::{Arc, RwLock};

/// Default target item count per spatially coherent Morton-sorted chunk.
const DEFAULT_CHUNK_ITEMS: usize = 64;

/// A spatial item held in a [`SpatialSet`].
pub trait SpatialItem: Clone + Serialize + DeserializeOwned + Send + Sync + 'static {
    fn item_id(&self) -> Id;
    fn item_bounds(&self) -> Bounds;
}

/// Spatially indexed feature collection with lazy byte-range loading, `Bounds` slicing,
/// $O(\log n)$ ID lookup, and copy-on-write local amendment.
pub struct SpatialSet<T: SpatialItem> {
    world_bounds: Bounds,
    chunk_bounds: Vec<Bounds>,
    chunk_counts: Vec<u32>,
    /// Sorted `(item_id, chunk_index)` pairs for logarithmic ID lookup without loading chunks.
    id_index: Vec<(Id, u32)>,
    /// Optional small set-level metadata encoded beside the spatial index.
    meta: Vec<u8>,
    /// Loaded chunks; `None` entries fault in lazily from `backing`.
    chunks: LazyChunks<T>,
    /// Raw compressed chunk bytes carried forward on copy-on-write writes.
    backing: Option<PackBacking>,
}

impl<T: SpatialItem> Clone for SpatialSet<T> {
    fn clone(&self) -> Self {
        let loaded = self
            .chunks
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| vec![None; self.chunk_bounds.len()]);
        Self {
            world_bounds: self.world_bounds,
            chunk_bounds: self.chunk_bounds.clone(),
            chunk_counts: self.chunk_counts.clone(),
            id_index: self.id_index.clone(),
            meta: self.meta.clone(),
            chunks: RwLock::new(loaded),
            backing: self.backing.clone(),
        }
    }
}

impl<T: SpatialItem + std::fmt::Debug> std::fmt::Debug for SpatialSet<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpatialSet")
            .field("world_bounds", &self.world_bounds)
            .field("chunks", &self.chunk_bounds.len())
            .field("items", &self.len())
            .finish()
    }
}

impl<T: SpatialItem> Default for SpatialSet<T> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<T: SpatialItem> SpatialSet<T> {
    pub fn empty() -> Self {
        Self {
            world_bounds: Bounds(0., 0., 0., 0.),
            chunk_bounds: vec![],
            chunk_counts: vec![],
            id_index: vec![],
            meta: vec![],
            chunks: RwLock::new(vec![]),
            backing: None,
        }
    }

    pub fn from_items(items: Vec<T>) -> Self {
        Self::from_items_with_chunk_size(items, DEFAULT_CHUNK_ITEMS, vec![])
    }

    pub fn from_items_with_meta<M: Serialize>(items: Vec<T>, meta: &M) -> Result<Self, String> {
        let meta_bytes = encode_cbor(meta)?;
        Ok(Self::from_items_with_chunk_size(
            items,
            DEFAULT_CHUNK_ITEMS,
            meta_bytes,
        ))
    }

    pub fn from_items_with_chunk_size(items: Vec<T>, chunk_size: usize, meta: Vec<u8>) -> Self {
        if items.is_empty() {
            return Self {
                meta,
                ..Self::empty()
            };
        }
        let chunk_size = chunk_size.max(1);
        let mut keyed: Vec<(Bounds, T)> = items
            .into_iter()
            .map(|item| (item.item_bounds(), item))
            .collect();
        let mut world = keyed[0].0;
        for (b, _) in &keyed[1..] {
            world = union_bounds(world, *b);
        }
        if keyed.len() > chunk_size {
            keyed.sort_by_key(|(b, _)| {
                let cx = 0.5 * (b.0 + b.2);
                let cy = 0.5 * (b.1 + b.3);
                morton_key([cx, cy], world)
            });
        }

        let mut chunk_bounds = Vec::new();
        let mut chunk_counts = Vec::new();
        let mut id_index = Vec::with_capacity(keyed.len());
        let mut chunks = Vec::new();

        let mut iter = keyed.into_iter();
        let mut chunk_idx = 0u32;
        loop {
            let mut batch_items = Vec::with_capacity(chunk_size);
            let mut batch_bounds: Option<Bounds> = None;
            for _ in 0..chunk_size {
                let Some((b, item)) = iter.next() else {
                    break;
                };
                batch_bounds = Some(match batch_bounds {
                    Some(prev) => union_bounds(prev, b),
                    None => b,
                });
                id_index.push((item.item_id(), chunk_idx));
                batch_items.push(item);
            }
            let Some(bounds) = batch_bounds else {
                break;
            };
            chunk_bounds.push(bounds);
            chunk_counts.push(batch_items.len() as u32);
            chunks.push(Some(Arc::new(batch_items)));
            chunk_idx += 1;
        }
        id_index.sort_unstable_by_key(|&(id, _)| id);

        Self {
            world_bounds: world,
            chunk_bounds,
            chunk_counts,
            id_index,
            meta,
            chunks: RwLock::new(chunks),
            backing: None,
        }
    }

    pub fn meta<M: DeserializeOwned>(&self) -> Result<M, String> {
        decode_cbor(&self.meta)
    }

    pub fn raw_meta(&self) -> &[u8] {
        &self.meta
    }

    pub fn len(&self) -> usize {
        self.chunk_counts.iter().map(|&c| c as usize).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn chunk_count(&self) -> usize {
        self.chunk_bounds.len()
    }

    pub fn world_bounds(&self) -> Bounds {
        self.world_bounds
    }

    pub fn chunk_bounds(&self) -> &[Bounds] {
        &self.chunk_bounds
    }

    pub fn loaded_chunk_count(&self) -> usize {
        self.chunks
            .read()
            .map(|g| g.iter().filter(|c| c.is_some()).count())
            .unwrap_or(0)
    }

    /// Ensure the listed chunk indices are resident, reading missing ones in coalesced ranges.
    fn ensure_chunks(&self, indices: &[usize]) -> Result<(), String> {
        if indices.is_empty() {
            return Ok(());
        }
        let missing: Vec<usize> = {
            let guard = self.chunks.read().map_err(|_| "SpatialSet lock poisoned")?;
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
            .ok_or("SpatialSet missing backing store for unloaded chunk")?;
        let decoded = read_chunks(
            backing.store.as_ref(),
            &backing.key,
            &backing.spans,
            &missing,
        )?;
        let mut parsed = Vec::with_capacity(decoded.len());
        for (idx, bytes) in decoded {
            let items: Vec<T> = decode_cbor(&bytes)?;
            parsed.push((idx, Arc::new(items)));
        }
        let mut guard = self
            .chunks
            .write()
            .map_err(|_| "SpatialSet lock poisoned")?;
        for (idx, arc) in parsed {
            guard[idx] = Some(arc);
        }
        Ok(())
    }

    /// Return all items whose bounding box intersects `bounds`, reading only intersecting chunks.
    pub fn query(&self, bounds: Bounds) -> Result<Vec<T>, String> {
        if self.chunk_bounds.is_empty() || !intersects(self.world_bounds, bounds) {
            return Ok(vec![]);
        }
        let wanted: Vec<usize> = self
            .chunk_bounds
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| intersects(b, bounds).then_some(i))
            .collect();
        self.ensure_chunks(&wanted)?;
        let guard = self.chunks.read().map_err(|_| "SpatialSet lock poisoned")?;
        let mut out = Vec::new();
        for idx in wanted {
            if let Some(chunk) = &guard[idx] {
                for item in chunk.iter() {
                    if intersects(item.item_bounds(), bounds) {
                        out.push(item.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    /// Check whether `id` exists in the resident pack header index (`O(log n)`, zero chunk reads).
    pub fn contains_id(&self, id: Id) -> bool {
        self.id_index.binary_search_by_key(&id, |&(k, _)| k).is_ok()
    }

    /// Return all sorted item `Id`s from the resident pack header index (zero chunk reads).
    pub fn sorted_ids(&self) -> Vec<Id> {
        self.id_index.iter().map(|&(id, _)| id).collect()
    }

    /// Look up one item by `Id`, faulting in at most the single chunk that owns it.
    pub fn get(&self, id: Id) -> Result<Option<T>, String> {
        let Ok(pos) = self.id_index.binary_search_by_key(&id, |&(k, _)| k) else {
            return Ok(None);
        };
        let chunk_idx = self.id_index[pos].1 as usize;
        self.ensure_chunks(&[chunk_idx])?;
        let guard = self.chunks.read().map_err(|_| "SpatialSet lock poisoned")?;
        Ok(guard[chunk_idx]
            .as_ref()
            .and_then(|chunk| chunk.iter().find(|item| item.item_id() == id).cloned()))
    }

    /// Load every item in the set (used by full-map consumers such as whole-world publication).
    pub fn load_all(&self) -> Result<Vec<T>, String> {
        let all: Vec<usize> = (0..self.chunk_bounds.len()).collect();
        self.ensure_chunks(&all)?;
        let guard = self.chunks.read().map_err(|_| "SpatialSet lock poisoned")?;
        let mut out = Vec::with_capacity(self.len());
        for chunk in guard.iter().flatten() {
            out.extend(chunk.iter().cloned());
        }
        Ok(out)
    }

    /// Copy-on-write local amendment: only chunks intersecting `bounds` are loaded and rewritten;
    /// untouched chunks keep their compressed backing bytes intact for subsequent `write_to`.
    pub fn amend(&self, bounds: Bounds, mut edit: impl FnMut(&mut Vec<T>)) -> Result<Self, String> {
        let touched: Vec<usize> = self
            .chunk_bounds
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| intersects(b, bounds).then_some(i))
            .collect();
        self.ensure_chunks(&touched)?;

        let mut next = self.clone();
        let mut new_id_index = Vec::with_capacity(self.len());
        {
            let mut guard = next
                .chunks
                .write()
                .map_err(|_| "SpatialSet lock poisoned")?;
            let mut touched_set = vec![false; guard.len()];
            for &i in &touched {
                touched_set[i] = true;
            }
            for (idx, slot) in guard.iter_mut().enumerate() {
                if touched_set[idx] {
                    let mut items = slot.as_deref().cloned().unwrap_or_default();
                    edit(&mut items);
                    next.chunk_counts[idx] = items.len() as u32;
                    next.chunk_bounds[idx] = items
                        .iter()
                        .map(SpatialItem::item_bounds)
                        .reduce(union_bounds)
                        .unwrap_or(Bounds(0., 0., 0., 0.));
                    for item in &items {
                        new_id_index.push((item.item_id(), idx as u32));
                    }
                    *slot = Some(Arc::new(items));
                }
            }
            // Carry forward ID index entries for untouched chunks without decoding them.
            for &(id, c) in &self.id_index {
                if !touched_set[c as usize] {
                    new_id_index.push((id, c));
                }
            }
        }
        new_id_index.sort_unstable_by_key(|&(id, _)| id);
        next.id_index = new_id_index;
        next.world_bounds = next
            .chunk_bounds
            .iter()
            .zip(&next.chunk_counts)
            .filter(|&(_, &c)| c > 0)
            .map(|(&b, _)| b)
            .reduce(union_bounds)
            .unwrap_or(Bounds(0., 0., 0., 0.));
        Ok(next)
    }

    fn encode_metadata(&self) -> Result<Vec<u8>, String> {
        let mut w = BinWriter::with_capacity(
            32 + self.chunk_bounds.len() * 36 + self.id_index.len() * 20 + self.meta.len(),
        );
        w.write_bounds(self.world_bounds);
        w.write_u32(self.chunk_bounds.len() as u32);
        for (&b, &count) in self.chunk_bounds.iter().zip(&self.chunk_counts) {
            w.write_bounds(b);
            w.write_u32(count);
        }
        w.write_u32(self.id_index.len() as u32);
        for &(id, chunk_idx) in &self.id_index {
            w.write_id(id);
            w.write_u32(chunk_idx);
        }
        w.write_bytes(&self.meta)?;
        Ok(w.into_bytes())
    }
}

impl<T: SpatialItem> PersistentProduct for SpatialSet<T> {
    const KIND: ContainerKind = ContainerKind::SpatialSet;

    fn write_to(&self, store: &dyn ByteStore, key: &str) -> Result<(), String> {
        let guard = self.chunks.read().map_err(|_| "SpatialSet lock poisoned")?;
        // Collect indices of unloaded chunks so we can copy their compressed bytes directly
        // without decompressing or re-encoding them (copy-on-write chunk reuse).
        let unloaded: Vec<usize> = guard
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.is_none().then_some(i))
            .collect();
        let mut passthrough = std::collections::BTreeMap::new();
        if !unloaded.is_empty() {
            let backing = self
                .backing
                .as_ref()
                .ok_or("SpatialSet missing backing store during write")?;
            for (idx, bytes) in read_raw_chunks(
                backing.store.as_ref(),
                &backing.key,
                &backing.spans,
                &unloaded,
            )? {
                let span = backing.spans[idx];
                passthrough.insert(
                    idx,
                    PreparedChunk {
                        compressed: bytes,
                        raw_len: span.raw_len,
                        hash: span.hash,
                    },
                );
            }
        }
        let mut prepared = Vec::with_capacity(guard.len());
        for (idx, slot) in guard.iter().enumerate() {
            if let Some(chunk) = slot {
                let raw = encode_cbor(chunk.as_ref())?;
                prepared.push(PreparedChunk::from_raw(&raw)?);
            } else {
                prepared.push(
                    passthrough
                        .remove(&idx)
                        .ok_or("Missing passthrough chunk during SpatialSet write")?,
                );
            }
        }
        drop(guard);
        let metadata = self.encode_metadata()?;
        let pack = write_pack(Self::KIND, &metadata, &prepared)?;
        store.put(key, &pack)
    }

    fn open(store: Arc<dyn ByteStore>, key: String) -> Result<Self, String> {
        let header = read_header(store.as_ref(), &key, Self::KIND)?;
        let mut r = BinReader::new(&header.metadata);
        let world_bounds = r.read_bounds()?;
        let chunk_count = r.read_u32()? as usize;
        if chunk_count != header.spans.len() {
            return Err("SpatialSet header chunk count mismatch".into());
        }
        let mut chunk_bounds = Vec::with_capacity(chunk_count);
        let mut chunk_counts = Vec::with_capacity(chunk_count);
        for _ in 0..chunk_count {
            chunk_bounds.push(r.read_bounds()?);
            chunk_counts.push(r.read_u32()?);
        }
        let id_count = r.read_u32()? as usize;
        let mut id_index = Vec::with_capacity(id_count);
        for _ in 0..id_count {
            id_index.push((r.read_id()?, r.read_u32()?));
        }
        let meta = r.read_bytes()?;
        Ok(Self {
            world_bounds,
            chunk_bounds,
            chunk_counts,
            id_index,
            meta,
            chunks: RwLock::new(vec![None; chunk_count]),
            backing: Some(PackBacking {
                store,
                key,
                spans: header.spans.into(),
            }),
        })
    }

    fn slice_bounds(&self, bounds: Bounds) -> Result<Self, String> {
        let items = self.query(bounds)?;
        Ok(Self::from_items_with_chunk_size(
            items,
            DEFAULT_CHUNK_ITEMS,
            self.meta.clone(),
        ))
    }
}
