//! Range-readable indexed binary pack format, compression, and compact binary codecs.
//!
//! Layout of an immutable pack object:
//!   [0..24]               24-byte preamble (`AVPK`, version, kind, header_len, chunk_count, total_len)
//!   [24..24+header_len]   deflate-compressed header bytes (container directory + chunk spans)
//!   [24+header_len..end]  contiguous deflate-compressed chunk payloads
use super::ByteStore;
use atlas_map::{Bounds, Geometry, Id, Position};
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use serde::{de::DeserializeOwned, Serialize};
use std::io::{Read, Write};

pub const MAGIC: [u8; 4] = *b"AVPK";
pub const VERSION: u16 = 1;
pub const PREAMBLE_LEN: usize = 24;
/// Optimistic initial prefix read so header opens complete in one ByteStore range read.
const HEADER_PREFETCH: usize = 64 * 1024;
/// Maximum byte gap merged when coalescing adjacent chunk range reads.
const COALESCE_GAP: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum ContainerKind {
    SpatialSet = 1,
    SpatialGraph = 2,
    TiledField = 3,
    AdaptiveSurface = 4,
    KeyedTable = 5,
    Document = 6,
}

impl ContainerKind {
    pub fn from_u16(value: u16) -> Result<Self, String> {
        match value {
            1 => Ok(Self::SpatialSet),
            2 => Ok(Self::SpatialGraph),
            3 => Ok(Self::TiledField),
            4 => Ok(Self::AdaptiveSurface),
            5 => Ok(Self::KeyedTable),
            6 => Ok(Self::Document),
            _ => Err(format!("Unknown pack container kind {value}")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkSpan {
    pub offset: u64,
    pub len: u32,
    pub raw_len: u32,
    pub hash: Id,
}

pub struct PackHeader {
    pub kind: ContainerKind,
    pub spans: Vec<ChunkSpan>,
    pub metadata: Vec<u8>,
}

pub fn compress(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = DeflateEncoder::new(Vec::with_capacity(raw.len() / 2), Compression::fast());
    enc.write_all(raw).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

pub fn decompress(compressed: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    let mut dec = DeflateDecoder::new(compressed);
    let mut out = Vec::with_capacity(expected_len);
    dec.read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn encode_cbor<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    ciborium::into_writer(value, &mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn decode_cbor<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    ciborium::from_reader(bytes).map_err(|e| e.to_string())
}

/// Pre-compressed chunk ready to append to a pack (supports zero-recompression copy-on-write).
#[derive(Clone)]
pub struct PreparedChunk {
    pub compressed: Vec<u8>,
    pub raw_len: u32,
    pub hash: Id,
}

impl PreparedChunk {
    pub fn from_raw(raw: &[u8]) -> Result<Self, String> {
        let hash = Id::v5(Id::from_name("atlas v2 pack chunk"), raw);
        let compressed = compress(raw)?;
        let raw_len = u32::try_from(raw.len()).map_err(|_| "Chunk exceeds 4 GiB")?;
        Ok(Self {
            compressed,
            raw_len,
            hash,
        })
    }
}

/// Assemble an immutable indexed pack into a contiguous byte buffer.
pub fn write_pack(
    kind: ContainerKind,
    metadata: &[u8],
    chunks: &[PreparedChunk],
) -> Result<Vec<u8>, String> {
    let mut header_body = BinWriter::with_capacity(metadata.len() + chunks.len() * 32 + 16);
    header_body.write_u32(u32::try_from(chunks.len()).map_err(|_| "Too many chunks in pack")?);
    header_body.write_bytes(metadata)?;
    // Placeholder offsets are fixed once compressed header length is known.
    let mut spans = Vec::with_capacity(chunks.len());
    let mut rel_offset = 0u64;
    for chunk in chunks {
        let len =
            u32::try_from(chunk.compressed.len()).map_err(|_| "Compressed chunk too large")?;
        spans.push(ChunkSpan {
            offset: rel_offset,
            len,
            raw_len: chunk.raw_len,
            hash: chunk.hash,
        });
        rel_offset = rel_offset
            .checked_add(u64::from(len))
            .ok_or("Pack offset overflow")?;
    }
    for span in &spans {
        header_body.write_u64(span.offset);
        header_body.write_u32(span.len);
        header_body.write_u32(span.raw_len);
        header_body.write_id(span.hash);
    }
    let compressed_header = compress(&header_body.into_bytes())?;
    let header_len =
        u32::try_from(compressed_header.len()).map_err(|_| "Pack header exceeds 4 GiB")?;
    let payload_start = PREAMBLE_LEN as u64 + u64::from(header_len);
    let total_len = payload_start
        .checked_add(rel_offset)
        .ok_or("Pack length overflow")?;

    let mut pack = Vec::with_capacity(usize::try_from(total_len).unwrap_or(0));
    pack.extend_from_slice(&MAGIC);
    pack.extend_from_slice(&VERSION.to_le_bytes());
    pack.extend_from_slice(&(kind as u16).to_le_bytes());
    pack.extend_from_slice(&header_len.to_le_bytes());
    pack.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    pack.extend_from_slice(&total_len.to_le_bytes());
    pack.extend_from_slice(&compressed_header);
    for chunk in chunks {
        pack.extend_from_slice(&chunk.compressed);
    }
    Ok(pack)
}

/// Read only the pack preamble and compressed header via a single optimistic range read.
pub fn read_header(
    store: &dyn ByteStore,
    key: &str,
    expected_kind: ContainerKind,
) -> Result<PackHeader, String> {
    let prefix = store.get_range(key, 0, HEADER_PREFETCH)?;
    if prefix.len() < PREAMBLE_LEN {
        return Err(format!("Pack {key} is shorter than preamble"));
    }
    if prefix[0..4] != MAGIC {
        return Err(format!("Pack {key} has invalid magic"));
    }
    let version = u16::from_le_bytes([prefix[4], prefix[5]]);
    if version != VERSION {
        return Err(format!("Unsupported pack version {version} in {key}"));
    }
    let kind = ContainerKind::from_u16(u16::from_le_bytes([prefix[6], prefix[7]]))?;
    if kind != expected_kind {
        return Err(format!(
            "Pack {key} container mismatch: expected {expected_kind:?}, found {kind:?}"
        ));
    }
    let header_len = u32::from_le_bytes([prefix[8], prefix[9], prefix[10], prefix[11]]) as usize;
    let chunk_count = u32::from_le_bytes([prefix[12], prefix[13], prefix[14], prefix[15]]) as usize;
    let header_end = PREAMBLE_LEN + header_len;
    let compressed_header = if prefix.len() >= header_end {
        prefix[PREAMBLE_LEN..header_end].to_vec()
    } else {
        let mut buf = prefix[PREAMBLE_LEN..].to_vec();
        let rest = store.get_range(key, prefix.len() as u64, header_end - prefix.len())?;
        buf.extend_from_slice(&rest);
        if buf.len() != header_len {
            return Err(format!("Truncated pack header in {key}"));
        }
        buf
    };

    let raw_header = decompress(&compressed_header, header_len * 2)?;
    let mut r = BinReader::new(&raw_header);
    let stored_count = r.read_u32()? as usize;
    if stored_count != chunk_count {
        return Err(format!("Pack {key} chunk count mismatch"));
    }
    let metadata = r.read_bytes()?;
    let payload_start = header_end as u64;
    let mut spans = Vec::with_capacity(chunk_count);
    for _ in 0..chunk_count {
        let rel_offset = r.read_u64()?;
        let len = r.read_u32()?;
        let raw_len = r.read_u32()?;
        let hash = r.read_id()?;
        spans.push(ChunkSpan {
            offset: payload_start + rel_offset,
            len,
            raw_len,
            hash,
        });
    }
    Ok(PackHeader {
        kind,
        spans,
        metadata,
    })
}

pub type IndexedBytes = Vec<(usize, Vec<u8>)>;

/// Fetch raw compressed bytes for a set of chunk indices using coalesced byte-range reads.
pub fn read_raw_chunks(
    store: &dyn ByteStore,
    key: &str,
    spans: &[ChunkSpan],
    indices: &[usize],
) -> Result<IndexedBytes, String> {
    if indices.is_empty() {
        return Ok(vec![]);
    }
    let mut ordered: Vec<usize> = indices.to_vec();
    ordered.sort_unstable_by_key(|&i| spans[i].offset);
    ordered.dedup();

    // Group adjacent or nearly-adjacent spans to minimize ByteStore range requests.
    let mut groups: Vec<(u64, u64, Vec<usize>)> = Vec::new();
    for idx in ordered {
        let span = spans[idx];
        let start = span.offset;
        let end = start + u64::from(span.len);
        if let Some(last) = groups.last_mut() {
            if start <= last.1 + COALESCE_GAP {
                last.1 = last.1.max(end);
                last.2.push(idx);
                continue;
            }
        }
        groups.push((start, end, vec![idx]));
    }

    let mut out = Vec::with_capacity(indices.len());
    for (start, end, members) in groups {
        let len =
            usize::try_from(end - start).map_err(|_| "Range read exceeds addressable memory")?;
        let block = store.get_range(key, start, len)?;
        if block.len() < len {
            return Err(format!("Truncated chunk range read in {key}"));
        }
        for idx in members {
            let span = spans[idx];
            let local_start =
                usize::try_from(span.offset - start).map_err(|_| "Range offset error")?;
            let local_end = local_start + span.len as usize;
            out.push((idx, block[local_start..local_end].to_vec()));
        }
    }
    Ok(out)
}

/// Fetch and decompress requested chunks using coalesced byte-range reads.
pub fn read_chunks(
    store: &dyn ByteStore,
    key: &str,
    spans: &[ChunkSpan],
    indices: &[usize],
) -> Result<IndexedBytes, String> {
    let raw = read_raw_chunks(store, key, spans, indices)?;
    raw.into_iter()
        .map(|(idx, bytes)| {
            let decoded = decompress(&bytes, spans[idx].raw_len as usize)?;
            Ok((idx, decoded))
        })
        .collect()
}

/// Safe little-endian binary writer for headers, indices, tiles, and compact geometry.
#[derive(Default)]
pub struct BinWriter {
    buf: Vec<u8>,
}

impl BinWriter {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    pub fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_id(&mut self, id: Id) {
        self.buf.extend_from_slice(&id.to_bytes());
    }
    pub fn write_bounds(&mut self, b: Bounds) {
        self.write_f64(b.0);
        self.write_f64(b.1);
        self.write_f64(b.2);
        self.write_f64(b.3);
    }
    pub fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let len = u32::try_from(bytes.len()).map_err(|_| "Byte slice exceeds 4 GiB")?;
        self.write_u32(len);
        self.buf.extend_from_slice(bytes);
        Ok(())
    }
    pub fn write_f64_slice(&mut self, values: &[f64]) -> Result<(), String> {
        let len = u32::try_from(values.len()).map_err(|_| "Slice exceeds u32 length")?;
        self.write_u32(len);
        self.buf.reserve(values.len() * 8);
        for &v in values {
            self.write_f64(v);
        }
        Ok(())
    }
    pub fn write_position(&mut self, p: Position) {
        match p {
            Position::XY([x, y]) => {
                self.write_u8(2);
                self.write_f64(x);
                self.write_f64(y);
            }
            Position::XYZ([x, y, z]) => {
                self.write_u8(3);
                self.write_f64(x);
                self.write_f64(y);
                self.write_f64(z);
            }
        }
    }
    pub fn write_positions(&mut self, positions: &[Position]) -> Result<(), String> {
        let len = u32::try_from(positions.len()).map_err(|_| "Coordinate ring too large")?;
        self.write_u32(len);
        let all_xy = positions.iter().all(|p| matches!(p, Position::XY(_)));
        self.write_u8(if all_xy { 2 } else { 3 });
        if all_xy {
            self.buf.reserve(positions.len() * 16);
            for p in positions {
                if let Position::XY([x, y]) = *p {
                    self.write_f64(x);
                    self.write_f64(y);
                }
            }
        } else {
            for &p in positions {
                self.write_position(p);
            }
        }
        Ok(())
    }
    pub fn write_geometry(&mut self, g: &Geometry) -> Result<(), String> {
        match g {
            Geometry::Point { coordinates } => {
                self.write_u8(1);
                self.write_position(*coordinates);
            }
            Geometry::MultiPoint { coordinates } => {
                self.write_u8(2);
                self.write_positions(coordinates)?;
            }
            Geometry::LineString { coordinates } => {
                self.write_u8(3);
                self.write_positions(coordinates)?;
            }
            Geometry::MultiLineString { coordinates } => {
                self.write_u8(4);
                self.write_u32(u32::try_from(coordinates.len()).map_err(|_| "Too many lines")?);
                for line in coordinates {
                    self.write_positions(line)?;
                }
            }
            Geometry::Polygon { coordinates } => {
                self.write_u8(5);
                self.write_u32(u32::try_from(coordinates.len()).map_err(|_| "Too many rings")?);
                for ring in coordinates {
                    self.write_positions(ring)?;
                }
            }
            Geometry::MultiPolygon { coordinates } => {
                self.write_u8(6);
                self.write_u32(u32::try_from(coordinates.len()).map_err(|_| "Too many polygons")?);
                for poly in coordinates {
                    self.write_u32(u32::try_from(poly.len()).map_err(|_| "Too many rings")?);
                    for ring in poly {
                        self.write_positions(ring)?;
                    }
                }
            }
            Geometry::GeometryCollection { geometries } => {
                self.write_u8(7);
                self.write_u32(u32::try_from(geometries.len()).map_err(|_| "Too many geometries")?);
                for child in geometries {
                    self.write_geometry(child)?;
                }
            }
        }
        Ok(())
    }
}

/// Safe little-endian binary reader matching [`BinWriter`].
pub struct BinReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> BinReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(n).ok_or("Binary reader overflow")?;
        if end > self.buf.len() {
            return Err("Unexpected end of binary pack".into());
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
    pub fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    pub fn read_u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    pub fn read_u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn read_u64(&mut self) -> Result<u64, String> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    pub fn read_i64(&mut self) -> Result<i64, String> {
        let b = self.take(8)?;
        Ok(i64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    pub fn read_f32(&mut self) -> Result<f32, String> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn read_f64(&mut self) -> Result<f64, String> {
        let b = self.take(8)?;
        Ok(f64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    pub fn read_id(&mut self) -> Result<Id, String> {
        let b = self.take(16)?;
        let bytes: [u8; 16] = b.try_into().map_err(|_| "Invalid Id bytes")?;
        Ok(Id::from_bytes(bytes))
    }
    pub fn read_bounds(&mut self) -> Result<Bounds, String> {
        Ok(Bounds(
            self.read_f64()?,
            self.read_f64()?,
            self.read_f64()?,
            self.read_f64()?,
        ))
    }
    pub fn read_bytes(&mut self) -> Result<Vec<u8>, String> {
        let len = self.read_u32()? as usize;
        Ok(self.take(len)?.to_vec())
    }
    pub fn read_f64_slice(&mut self) -> Result<Vec<f64>, String> {
        let len = self.read_u32()? as usize;
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(self.read_f64()?);
        }
        Ok(out)
    }
    pub fn read_position(&mut self) -> Result<Position, String> {
        match self.read_u8()? {
            2 => Ok(Position::XY([self.read_f64()?, self.read_f64()?])),
            3 => Ok(Position::XYZ([
                self.read_f64()?,
                self.read_f64()?,
                self.read_f64()?,
            ])),
            tag => Err(format!("Unknown Position dimension tag {tag}")),
        }
    }
    pub fn read_positions(&mut self) -> Result<Vec<Position>, String> {
        let len = self.read_u32()? as usize;
        let mode = self.read_u8()?;
        let mut out = Vec::with_capacity(len);
        match mode {
            2 => {
                for _ in 0..len {
                    out.push(Position::XY([self.read_f64()?, self.read_f64()?]));
                }
            }
            3 => {
                for _ in 0..len {
                    out.push(self.read_position()?);
                }
            }
            _ => return Err(format!("Unknown positions mode {mode}")),
        }
        Ok(out)
    }
    pub fn read_geometry(&mut self) -> Result<Geometry, String> {
        match self.read_u8()? {
            1 => Ok(Geometry::Point {
                coordinates: self.read_position()?,
            }),
            2 => Ok(Geometry::MultiPoint {
                coordinates: self.read_positions()?,
            }),
            3 => Ok(Geometry::LineString {
                coordinates: self.read_positions()?,
            }),
            4 => {
                let n = self.read_u32()? as usize;
                let mut lines = Vec::with_capacity(n);
                for _ in 0..n {
                    lines.push(self.read_positions()?);
                }
                Ok(Geometry::MultiLineString { coordinates: lines })
            }
            5 => {
                let n = self.read_u32()? as usize;
                let mut rings = Vec::with_capacity(n);
                for _ in 0..n {
                    rings.push(self.read_positions()?);
                }
                Ok(Geometry::Polygon { coordinates: rings })
            }
            6 => {
                let n = self.read_u32()? as usize;
                let mut polys = Vec::with_capacity(n);
                for _ in 0..n {
                    let r = self.read_u32()? as usize;
                    let mut rings = Vec::with_capacity(r);
                    for _ in 0..r {
                        rings.push(self.read_positions()?);
                    }
                    polys.push(rings);
                }
                Ok(Geometry::MultiPolygon { coordinates: polys })
            }
            7 => {
                let n = self.read_u32()? as usize;
                let mut children = Vec::with_capacity(n);
                for _ in 0..n {
                    children.push(self.read_geometry()?);
                }
                Ok(Geometry::GeometryCollection {
                    geometries: children,
                })
            }
            tag => Err(format!("Unknown Geometry tag {tag}")),
        }
    }
}

/// Compact 16-byte serde helper for `atlas_map::Id` inside persistent binary chunks.
pub mod compact_id {
    use atlas_map::Id;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(id: &Id, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            serde::Serialize::serialize(id, s)
        } else {
            s.serialize_bytes(&id.to_bytes())
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Id, D::Error> {
        serde::Deserialize::deserialize(d)
    }
}

/// Compact binary serde helper for `atlas_map::Geometry` inside persistent chunks.
pub mod compact_geometry {
    use super::{BinReader, BinWriter};
    use atlas_map::Geometry;
    use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(g: &Geometry, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            g.serialize(s)
        } else {
            let mut w = BinWriter::with_capacity(64);
            w.write_geometry(g).map_err(serde::ser::Error::custom)?;
            s.serialize_bytes(&w.into_bytes())
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Geometry, D::Error> {
        if d.is_human_readable() {
            Geometry::deserialize(d)
        } else {
            struct BytesVisitor;
            impl<'de> de::Visitor<'de> for BytesVisitor {
                type Value = Geometry;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("compact binary geometry bytes")
                }
                fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Geometry, E> {
                    BinReader::new(v).read_geometry().map_err(E::custom)
                }
                fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<Geometry, E> {
                    BinReader::new(&v).read_geometry().map_err(E::custom)
                }
            }
            // Use `deserialize_byte_buf` rather than `deserialize_bytes` so CBOR byte strings
            // larger than ciborium's internal 4 KiB scratch buffer decode cleanly.
            d.deserialize_byte_buf(BytesVisitor)
        }
    }
}

/// Compute tight planar bounding box of a [`Geometry`].
pub fn geometry_bounds(g: &Geometry) -> Bounds {
    let mut b = Bounds(
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    fn extend_pos(b: &mut Bounds, p: Position) {
        let [x, y, _] = p.coordinates();
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    }
    fn walk(b: &mut Bounds, g: &Geometry) {
        match g {
            Geometry::Point { coordinates } => extend_pos(b, *coordinates),
            Geometry::MultiPoint { coordinates } | Geometry::LineString { coordinates } => {
                for &p in coordinates {
                    extend_pos(b, p);
                }
            }
            Geometry::MultiLineString { coordinates } | Geometry::Polygon { coordinates } => {
                for ring in coordinates {
                    for &p in ring {
                        extend_pos(b, p);
                    }
                }
            }
            Geometry::MultiPolygon { coordinates } => {
                for poly in coordinates {
                    for ring in poly {
                        for &p in ring {
                            extend_pos(b, p);
                        }
                    }
                }
            }
            Geometry::GeometryCollection { geometries } => {
                for child in geometries {
                    walk(b, child);
                }
            }
        }
    }
    walk(&mut b, g);
    if !b.0.is_finite() {
        Bounds(0., 0., 0., 0.)
    } else {
        b
    }
}

pub fn union_bounds(a: Bounds, b: Bounds) -> Bounds {
    Bounds(a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

/// 32-bit Morton (Z-order) key for a 2D point normalized inside `world`.
pub fn morton_key(point: [f64; 2], world: Bounds) -> u32 {
    fn spread(mut v: u32) -> u32 {
        v = (v | (v << 8)) & 0x00FF_00FF;
        v = (v | (v << 4)) & 0x0F0F_0F0F;
        v = (v | (v << 2)) & 0x3333_3333;
        (v | (v << 1)) & 0x5555_5555
    }
    let dx = (world.2 - world.0).max(1e-9);
    let dy = (world.3 - world.1).max(1e-9);
    let ux = (((point[0] - world.0) / dx).clamp(0., 1.) * 65535.0) as u32;
    let uy = (((point[1] - world.1) / dy).clamp(0., 1.) * 65535.0) as u32;
    spread(ux) | (spread(uy) << 1)
}
