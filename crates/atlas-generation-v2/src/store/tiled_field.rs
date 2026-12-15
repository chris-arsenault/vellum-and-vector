//! Macro-tiled dense multi-channel fields (`TiledField<N>`) and packed adaptive terrain
//! surfaces (`AdaptiveSurface`) with byte-range `Bounds` slicing and copy-on-write invalidation.
use super::{
    pack::{
        read_chunks, read_header, read_raw_chunks, union_bounds, write_pack, BinReader, BinWriter,
        ContainerKind, PreparedChunk,
    },
    ByteStore, LazyChunks, PackBacking, PersistentProduct,
};
use crate::{
    spatial::{contains, intersects, mix, Point},
    surface::{Surface, Tile},
};
use atlas_map::Bounds;
use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};

/// Default dense grid tile edge in stations (32x32 stations per compressed tile chunk).
const DEFAULT_FIELD_TILE: usize = 32;
/// Macro-block edge in `Surface` tile coordinates (8x8 adaptive tiles per compressed chunk).
const SURFACE_MACRO_EDGE: i64 = 8;

/// Grid specification for building a [`TiledField`].
#[derive(Clone, Copy, Debug)]
pub struct FieldSpec {
    pub bounds: Bounds,
    pub cols: usize,
    pub rows: usize,
    pub wrap: Option<f64>,
    pub tile_size: usize,
}

/// Dense multi-channel float32 field partitioned into compressed spatial tile blocks.
///
/// Only tiles overlapping a queried point or `Bounds` are fetched from [`ByteStore`].
pub struct TiledField<const N: usize> {
    bounds: Bounds,
    cols: usize,
    rows: usize,
    wrap: Option<f64>,
    tile_size: usize,
    tiles_x: usize,
    tiles_y: usize,
    meta: Vec<u8>,
    /// Each loaded tile holds `(tile_cols * tile_rows)` entries of `[f32; N]` in row-major order.
    tiles: LazyChunks<[f32; N]>,
    backing: Option<PackBacking>,
}

impl<const N: usize> Clone for TiledField<N> {
    fn clone(&self) -> Self {
        let loaded = self
            .tiles
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| vec![None; self.tiles_x * self.tiles_y]);
        Self {
            bounds: self.bounds,
            cols: self.cols,
            rows: self.rows,
            wrap: self.wrap,
            tile_size: self.tile_size,
            tiles_x: self.tiles_x,
            tiles_y: self.tiles_y,
            meta: self.meta.clone(),
            tiles: RwLock::new(loaded),
            backing: self.backing.clone(),
        }
    }
}

impl<const N: usize> std::fmt::Debug for TiledField<N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TiledField")
            .field("bounds", &self.bounds)
            .field("cols", &self.cols)
            .field("rows", &self.rows)
            .field("tiles", &(self.tiles_x, self.tiles_y))
            .finish()
    }
}

impl<const N: usize> TiledField<N> {
    pub fn from_dense(
        bounds: Bounds,
        cols: usize,
        rows: usize,
        wrap: Option<f64>,
        values: &[[f32; N]],
    ) -> Result<Self, String> {
        Self::from_spec(
            FieldSpec {
                bounds,
                cols,
                rows,
                wrap,
                tile_size: DEFAULT_FIELD_TILE,
            },
            values,
            vec![],
        )
    }

    pub fn from_spec(spec: FieldSpec, values: &[[f32; N]], meta: Vec<u8>) -> Result<Self, String> {
        let FieldSpec {
            bounds,
            cols,
            rows,
            wrap,
            tile_size,
        } = spec;
        if cols < 2 || rows < 2 || values.len() != cols * rows {
            return Err("TiledField requires at least 2x2 stations matching values length".into());
        }
        let tile_size = tile_size.max(2);
        let tiles_x = cols.div_ceil(tile_size);
        let tiles_y = rows.div_ceil(tile_size);
        let mut tiles = Vec::with_capacity(tiles_x * tiles_y);
        for ty in 0..tiles_y {
            let y0 = ty * tile_size;
            let y1 = (y0 + tile_size).min(rows);
            for tx in 0..tiles_x {
                let x0 = tx * tile_size;
                let x1 = (x0 + tile_size).min(cols);
                let mut block = Vec::with_capacity((x1 - x0) * (y1 - y0));
                for y in y0..y1 {
                    let row_start = y * cols;
                    block.extend_from_slice(&values[row_start + x0..row_start + x1]);
                }
                tiles.push(Some(Arc::new(block)));
            }
        }
        Ok(Self {
            bounds,
            cols,
            rows,
            wrap,
            tile_size,
            tiles_x,
            tiles_y,
            meta,
            tiles: RwLock::new(tiles),
            backing: None,
        })
    }

    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn wrap(&self) -> Option<f64> {
        self.wrap
    }

    pub fn raw_meta(&self) -> &[u8] {
        &self.meta
    }

    pub fn tile_count(&self) -> usize {
        self.tiles_x * self.tiles_y
    }

    pub fn loaded_tile_count(&self) -> usize {
        self.tiles
            .read()
            .map(|g| g.iter().filter(|t| t.is_some()).count())
            .unwrap_or(0)
    }

    fn steps(&self) -> Point {
        [
            (self.bounds.2 - self.bounds.0) / (self.cols - 1) as f64,
            (self.bounds.3 - self.bounds.1) / (self.rows - 1) as f64,
        ]
    }

    fn tile_dims(&self, tx: usize, ty: usize) -> (usize, usize) {
        let w = (self.cols - tx * self.tile_size).min(self.tile_size);
        let h = (self.rows - ty * self.tile_size).min(self.tile_size);
        (w, h)
    }

    fn ensure_tiles(&self, indices: &[usize]) -> Result<(), String> {
        if indices.is_empty() {
            return Ok(());
        }
        let missing: Vec<usize> = {
            let guard = self.tiles.read().map_err(|_| "TiledField lock poisoned")?;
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
            .ok_or("TiledField missing backing store for unloaded tile")?;
        let decoded = read_chunks(
            backing.store.as_ref(),
            &backing.key,
            &backing.spans,
            &missing,
        )?;
        let mut parsed = Vec::with_capacity(decoded.len());
        for (idx, bytes) in decoded {
            let tx = idx % self.tiles_x;
            let ty = idx / self.tiles_x;
            let (tw, th) = self.tile_dims(tx, ty);
            let mut r = BinReader::new(&bytes);
            let mut vals = Vec::with_capacity(tw * th);
            for _ in 0..(tw * th) {
                let mut cell = [0.0f32; N];
                for lane in &mut cell {
                    *lane = r.read_f32()?;
                }
                vals.push(cell);
            }
            parsed.push((idx, Arc::new(vals)));
        }
        let mut guard = self.tiles.write().map_err(|_| "TiledField lock poisoned")?;
        for (idx, arc) in parsed {
            guard[idx] = Some(arc);
        }
        Ok(())
    }

    fn station(&self, x: usize, y: usize) -> Result<[f32; N], String> {
        let tx = x / self.tile_size;
        let ty = y / self.tile_size;
        let idx = ty * self.tiles_x + tx;
        self.ensure_tiles(&[idx])?;
        let (tw, _) = self.tile_dims(tx, ty);
        let lx = x - tx * self.tile_size;
        let ly = y - ty * self.tile_size;
        let guard = self.tiles.read().map_err(|_| "TiledField lock poisoned")?;
        Ok(guard[idx].as_ref().ok_or("Unloaded TiledField tile")?[ly * tw + lx])
    }

    /// Bilinearly sample all `N` channels at physical position `p`, faulting in only the 1–4
    /// tiles touching its bracketing stations.
    pub fn at(&self, p: Point) -> Result<Option<[f64; N]>, String> {
        let [sx, sy] = self.steps();
        let mut q = p;
        if let Some(width) = self.wrap {
            q[0] += (((self.bounds.0 + self.bounds.2) * 0.5 - q[0]) / width).round() * width;
        }
        let b = self.bounds;
        let near = Bounds(
            b.0 - sx * 0.5,
            b.1 - sy * 0.5,
            b.2 + sx * 0.5,
            b.3 + sy * 0.5,
        );
        if !contains(near, q) {
            return Ok(None);
        }
        let fx = ((q[0] - b.0) / sx).clamp(0., (self.cols - 1) as f64);
        let fy = ((q[1] - b.1) / sy).clamp(0., (self.rows - 1) as f64);
        let i = (fx as usize).min(self.cols - 2);
        let j = (fy as usize).min(self.rows - 2);
        let u = fx - i as f64;
        let v = fy - j as f64;

        let mut needed = Vec::with_capacity(4);
        for (cx, cy) in [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)] {
            let tid = (cy / self.tile_size) * self.tiles_x + (cx / self.tile_size);
            if !needed.contains(&tid) {
                needed.push(tid);
            }
        }
        self.ensure_tiles(&needed)?;
        let s00 = self.station(i, j)?;
        let s10 = self.station(i + 1, j)?;
        let s01 = self.station(i, j + 1)?;
        let s11 = self.station(i + 1, j + 1)?;
        Ok(Some(std::array::from_fn(|k| {
            mix(
                mix(f64::from(s00[k]), f64::from(s10[k]), u),
                mix(f64::from(s01[k]), f64::from(s11[k]), u),
                v,
            )
        })))
    }

    /// Reconstruct the full dense row-major station array (loads all unloaded tiles in one batch).
    pub fn to_dense(&self) -> Result<Vec<[f32; N]>, String> {
        let all: Vec<usize> = (0..self.tile_count()).collect();
        self.ensure_tiles(&all)?;
        let guard = self.tiles.read().map_err(|_| "TiledField lock poisoned")?;
        let mut out = vec![[0.0f32; N]; self.cols * self.rows];
        for ty in 0..self.tiles_y {
            let y0 = ty * self.tile_size;
            let (tw_dummy, th) = self.tile_dims(0, ty);
            let _ = tw_dummy;
            for tx in 0..self.tiles_x {
                let x0 = tx * self.tile_size;
                let (tw, _) = self.tile_dims(tx, ty);
                let tile = guard[ty * self.tiles_x + tx]
                    .as_ref()
                    .ok_or("Missing TiledField tile")?;
                for ly in 0..th {
                    let dst = (y0 + ly) * self.cols + x0;
                    let src = ly * tw;
                    out[dst..dst + tw].copy_from_slice(&tile[src..src + tw]);
                }
            }
        }
        Ok(out)
    }

    /// Extract the smallest sub-grid covering `window`, faulting in only intersecting tiles.
    pub fn slice_window(&self, window: Bounds) -> Result<Self, String> {
        self.slice_window_with_offset(window).map(|(sub, _, _)| sub)
    }

    /// Extract the smallest sub-grid covering `window` together with its `(col_offset, row_offset)`
    /// in this field, faulting in only intersecting tiles.
    pub fn slice_window_with_offset(&self, window: Bounds) -> Result<(Self, usize, usize), String> {
        let [sx, sy] = self.steps();
        let x0 = (((window.0 - self.bounds.0) / sx).floor() as isize)
            .clamp(0, (self.cols - 2) as isize) as usize;
        let y0 = (((window.1 - self.bounds.1) / sy).floor() as isize)
            .clamp(0, (self.rows - 2) as isize) as usize;
        let x1 = (((window.2 - self.bounds.0) / sx).ceil() as isize)
            .clamp((x0 + 1) as isize, (self.cols - 1) as isize) as usize;
        let y1 = (((window.3 - self.bounds.1) / sy).ceil() as isize)
            .clamp((y0 + 1) as isize, (self.rows - 1) as isize) as usize;

        let tx0 = x0 / self.tile_size;
        let ty0 = y0 / self.tile_size;
        let tx1 = x1 / self.tile_size;
        let ty1 = y1 / self.tile_size;
        let mut wanted = Vec::new();
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                wanted.push(ty * self.tiles_x + tx);
            }
        }
        self.ensure_tiles(&wanted)?;

        let sub_cols = x1 - x0 + 1;
        let sub_rows = y1 - y0 + 1;
        let mut sub_values = Vec::with_capacity(sub_cols * sub_rows);
        for y in y0..=y1 {
            for x in x0..=x1 {
                sub_values.push(self.station(x, y)?);
            }
        }
        let sub_bounds = Bounds(
            self.bounds.0 + x0 as f64 * sx,
            self.bounds.1 + y0 as f64 * sy,
            self.bounds.0 + x1 as f64 * sx,
            self.bounds.1 + y1 as f64 * sy,
        );
        let sub = Self::from_spec(
            FieldSpec {
                bounds: sub_bounds,
                cols: sub_cols,
                rows: sub_rows,
                wrap: None,
                tile_size: self.tile_size,
            },
            &sub_values,
            self.meta.clone(),
        )?;
        Ok((sub, x0, y0))
    }
}

impl<const N: usize> PersistentProduct for TiledField<N> {
    const KIND: ContainerKind = ContainerKind::TiledField;

    fn write_to(&self, store: &dyn ByteStore, key: &str) -> Result<(), String> {
        let all: Vec<usize> = (0..self.tile_count()).collect();
        self.ensure_tiles(&all)?;
        let guard = self.tiles.read().map_err(|_| "TiledField lock poisoned")?;
        let mut prepared = Vec::with_capacity(guard.len());
        for slot in guard.iter() {
            let block = slot.as_deref().ok_or("Missing TiledField tile")?;
            let mut w = BinWriter::with_capacity(block.len() * N * 4);
            for cell in block {
                for &lane in cell {
                    w.write_f32(lane);
                }
            }
            prepared.push(PreparedChunk::from_raw(&w.into_bytes())?);
        }
        drop(guard);

        let mut meta = BinWriter::with_capacity(80 + self.meta.len());
        meta.write_u32(N as u32);
        meta.write_bounds(self.bounds);
        meta.write_u32(self.cols as u32);
        meta.write_u32(self.rows as u32);
        meta.write_u32(self.tile_size as u32);
        match self.wrap {
            Some(w) => {
                meta.write_u8(1);
                meta.write_f64(w);
            }
            None => meta.write_u8(0),
        }
        meta.write_bytes(&self.meta)?;
        let pack = write_pack(Self::KIND, &meta.into_bytes(), &prepared)?;
        store.put(key, &pack)
    }

    fn open(store: Arc<dyn ByteStore>, key: String) -> Result<Self, String> {
        let header = read_header(store.as_ref(), &key, Self::KIND)?;
        let mut r = BinReader::new(&header.metadata);
        let lanes = r.read_u32()? as usize;
        if lanes != N {
            return Err(format!(
                "TiledField lane mismatch: expected {N}, got {lanes}"
            ));
        }
        let bounds = r.read_bounds()?;
        let cols = r.read_u32()? as usize;
        let rows = r.read_u32()? as usize;
        let tile_size = r.read_u32()? as usize;
        let wrap = match r.read_u8()? {
            0 => None,
            1 => Some(r.read_f64()?),
            tag => return Err(format!("Invalid TiledField wrap tag {tag}")),
        };
        let meta = r.read_bytes()?;
        let tiles_x = cols.div_ceil(tile_size);
        let tiles_y = rows.div_ceil(tile_size);
        if tiles_x * tiles_y != header.spans.len() {
            return Err("TiledField chunk count mismatch".into());
        }
        Ok(Self {
            bounds,
            cols,
            rows,
            wrap,
            tile_size,
            tiles_x,
            tiles_y,
            meta,
            tiles: RwLock::new(vec![None; header.spans.len()]),
            backing: Some(PackBacking {
                store,
                key,
                spans: header.spans.into(),
            }),
        })
    }

    fn slice_bounds(&self, bounds: Bounds) -> Result<Self, String> {
        self.slice_window(bounds)
    }
}

type SurfaceTile = ((i64, i64), Arc<Tile>);
type SurfaceMacroGroup = (Bounds, Vec<SurfaceTile>);

/// Macro-tiled, range-readable pack backing for [`crate::surface::Surface`].
///
/// Packs `Surface` quadtree tiles into compressed 8x8 macro-blocks so a full world stores
/// tens of indexed chunks in one pack instead of ~17,000 loose files, supports `Bounds`-scoped
/// tile loading, and reuses untouched macro-block bytes copy-on-write after `invalidate(bounds)`.
pub struct AdaptiveSurface {
    domain: Bounds,
    fidelity: f64,
    tolerance: f64,
    blocks: Vec<((i64, i64), Bounds)>,
    loaded: LazyChunks<SurfaceTile>,
    backing: Option<PackBacking>,
}

impl Clone for AdaptiveSurface {
    fn clone(&self) -> Self {
        let loaded = self
            .loaded
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| vec![None; self.blocks.len()]);
        Self {
            domain: self.domain,
            fidelity: self.fidelity,
            tolerance: self.tolerance,
            blocks: self.blocks.clone(),
            loaded: RwLock::new(loaded),
            backing: self.backing.clone(),
        }
    }
}

impl std::fmt::Debug for AdaptiveSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdaptiveSurface")
            .field("domain", &self.domain)
            .field("macro_blocks", &self.blocks.len())
            .finish()
    }
}

impl AdaptiveSurface {
    pub fn from_surface(surface: &Surface) -> Self {
        let mut grouped: BTreeMap<(i64, i64), SurfaceMacroGroup> = BTreeMap::new();
        for (&key, tile) in surface.tiles() {
            let macro_key = (
                key.0.div_euclid(SURFACE_MACRO_EDGE),
                key.1.div_euclid(SURFACE_MACRO_EDGE),
            );
            let tb = tile.bounds();
            grouped
                .entry(macro_key)
                .and_modify(|(b, list)| {
                    *b = union_bounds(*b, tb);
                    list.push((key, tile.clone()));
                })
                .or_insert_with(|| (tb, vec![(key, tile.clone())]));
        }
        let mut blocks = Vec::with_capacity(grouped.len());
        let mut loaded = Vec::with_capacity(grouped.len());
        for (mkey, (bounds, tiles)) in grouped {
            blocks.push((mkey, bounds));
            loaded.push(Some(Arc::new(tiles)));
        }
        Self {
            domain: surface.domain(),
            fidelity: surface.fidelity(),
            tolerance: surface.tolerance(),
            blocks,
            loaded: RwLock::new(loaded),
            backing: None,
        }
    }

    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    pub fn loaded_block_count(&self) -> usize {
        self.loaded
            .read()
            .map(|g| g.iter().filter(|b| b.is_some()).count())
            .unwrap_or(0)
    }

    fn ensure_blocks(&self, indices: &[usize]) -> Result<(), String> {
        if indices.is_empty() {
            return Ok(());
        }
        let missing: Vec<usize> = {
            let guard = self
                .loaded
                .read()
                .map_err(|_| "AdaptiveSurface lock poisoned")?;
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
            .ok_or("AdaptiveSurface missing backing store")?;
        let decoded = read_chunks(
            backing.store.as_ref(),
            &backing.key,
            &backing.spans,
            &missing,
        )?;
        let mut parsed = Vec::with_capacity(decoded.len());
        for (idx, bytes) in decoded {
            let mut r = BinReader::new(&bytes);
            let count = r.read_u32()? as usize;
            let mut tiles = Vec::with_capacity(count);
            for _ in 0..count {
                let key = (r.read_i64()?, r.read_i64()?);
                let tile = Tile::read_binary(&mut r)?;
                tiles.push((key, Arc::new(tile)));
            }
            parsed.push((idx, Arc::new(tiles)));
        }
        let mut guard = self
            .loaded
            .write()
            .map_err(|_| "AdaptiveSurface lock poisoned")?;
        for (idx, arc) in parsed {
            guard[idx] = Some(arc);
        }
        Ok(())
    }

    /// Materialize a [`Surface`] containing only the macro-blocks overlapping `bounds`.
    pub fn load_surface_bounds(&self, bounds: Bounds) -> Result<Surface, String> {
        let wanted: Vec<usize> = self
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, &(_, b))| intersects(b, bounds).then_some(i))
            .collect();
        self.ensure_blocks(&wanted)?;
        let mut surface = Surface::new(self.domain, self.fidelity, self.tolerance)?;
        let guard = self
            .loaded
            .read()
            .map_err(|_| "AdaptiveSurface lock poisoned")?;
        for idx in wanted {
            if let Some(block) = &guard[idx] {
                for (key, tile) in block.iter() {
                    if intersects(tile.bounds(), bounds) {
                        surface.restore_tile(*key, tile.clone())?;
                    }
                }
            }
        }
        Ok(surface)
    }

    /// Materialize the full [`Surface`] (loading all macro-blocks in one coalesced read).
    pub fn to_surface(&self) -> Result<Surface, String> {
        let all: Vec<usize> = (0..self.blocks.len()).collect();
        self.ensure_blocks(&all)?;
        let mut surface = Surface::new(self.domain, self.fidelity, self.tolerance)?;
        let guard = self
            .loaded
            .read()
            .map_err(|_| "AdaptiveSurface lock poisoned")?;
        for block in guard.iter().flatten() {
            for (key, tile) in block.iter() {
                surface.restore_tile(*key, tile.clone())?;
            }
        }
        Ok(surface)
    }

    /// Copy-on-write invalidation: removes tiles overlapping `affected` inside intersecting
    /// macro-blocks while leaving untouched macro-blocks unloaded for zero-recompression writes.
    pub fn invalidate(&self, affected: Bounds) -> Result<Self, String> {
        let touched: Vec<usize> = self
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, &(_, b))| intersects(b, affected).then_some(i))
            .collect();
        self.ensure_blocks(&touched)?;
        let mut next = self.clone();
        let mut guard = next
            .loaded
            .write()
            .map_err(|_| "AdaptiveSurface lock poisoned")?;
        for idx in touched {
            let remaining: Vec<_> = guard[idx]
                .as_deref()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .filter(|(_, t)| !intersects(t.bounds(), affected))
                .cloned()
                .collect();
            next.blocks[idx].1 = remaining
                .iter()
                .map(|(_, t)| t.bounds())
                .reduce(union_bounds)
                .unwrap_or(Bounds(0., 0., 0., 0.));
            guard[idx] = Some(Arc::new(remaining));
        }
        drop(guard);
        Ok(next)
    }
}

impl PersistentProduct for AdaptiveSurface {
    const KIND: ContainerKind = ContainerKind::AdaptiveSurface;

    fn write_to(&self, store: &dyn ByteStore, key: &str) -> Result<(), String> {
        let guard = self
            .loaded
            .read()
            .map_err(|_| "AdaptiveSurface lock poisoned")?;
        let unloaded: Vec<usize> = guard
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| slot.is_none().then_some(i))
            .collect();
        let mut passthrough = BTreeMap::new();
        if !unloaded.is_empty() {
            let backing = self
                .backing
                .as_ref()
                .ok_or("AdaptiveSurface missing backing store during write")?;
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
            if let Some(tiles) = slot {
                let mut w = BinWriter::with_capacity(tiles.len() * 256);
                w.write_u32(tiles.len() as u32);
                for (tkey, tile) in tiles.iter() {
                    w.write_i64(tkey.0);
                    w.write_i64(tkey.1);
                    tile.write_binary(&mut w)?;
                }
                prepared.push(PreparedChunk::from_raw(&w.into_bytes())?);
            } else {
                prepared.push(
                    passthrough
                        .remove(&idx)
                        .ok_or("Missing passthrough macro-block during AdaptiveSurface write")?,
                );
            }
        }
        drop(guard);

        let mut meta = BinWriter::with_capacity(64 + self.blocks.len() * 48);
        meta.write_bounds(self.domain);
        meta.write_f64(self.fidelity);
        meta.write_f64(self.tolerance);
        meta.write_u32(self.blocks.len() as u32);
        for &((mx, my), b) in &self.blocks {
            meta.write_i64(mx);
            meta.write_i64(my);
            meta.write_bounds(b);
        }
        let pack = write_pack(Self::KIND, &meta.into_bytes(), &prepared)?;
        store.put(key, &pack)
    }

    fn open(store: Arc<dyn ByteStore>, key: String) -> Result<Self, String> {
        let header = read_header(store.as_ref(), &key, Self::KIND)?;
        let mut r = BinReader::new(&header.metadata);
        let domain = r.read_bounds()?;
        let fidelity = r.read_f64()?;
        let tolerance = r.read_f64()?;
        let count = r.read_u32()? as usize;
        if count != header.spans.len() {
            return Err("AdaptiveSurface block count mismatch".into());
        }
        let mut blocks = Vec::with_capacity(count);
        for _ in 0..count {
            let mkey = (r.read_i64()?, r.read_i64()?);
            let b = r.read_bounds()?;
            blocks.push((mkey, b));
        }
        Ok(Self {
            domain,
            fidelity,
            tolerance,
            blocks,
            loaded: RwLock::new(vec![None; count]),
            backing: Some(PackBacking {
                store,
                key,
                spans: header.spans.into(),
            }),
        })
    }

    fn slice_bounds(&self, bounds: Bounds) -> Result<Self, String> {
        let surface = self.load_surface_bounds(bounds)?;
        Ok(Self::from_surface(&surface))
    }
}
