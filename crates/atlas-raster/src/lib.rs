//! Shared tiled GeoTIFF decoder for the GIS host and Python bindings.
use std::collections::BTreeMap;
use std::io::{self, Read, Seek};
use tiff::decoder::{Decoder, DecodingResult};

fn other(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}
/// One planar tiled GeoTIFF: chunks run band by band, tiles north-first within a band.
pub struct Raster<R: Read + Seek> {
    decoder: Decoder<R>,
    size: (u32, u32),
    tile: (u32, u32),
    across: u32,
    per_band: u32,
    chunks: u32,
    tiles: BTreeMap<u32, Vec<f32>>,
}
impl<R: Read + Seek> Raster<R> {
    pub fn new(reader: R) -> io::Result<Self> {
        let mut decoder = Decoder::new(reader).map_err(other)?;
        let (width, height) = decoder.dimensions().map_err(other)?;
        let tile = decoder.chunk_dimensions();
        let chunks = match decoder.get_chunk_type() {
            tiff::decoder::ChunkType::Strip => decoder.strip_count(),
            tiff::decoder::ChunkType::Tile => decoder.tile_count(),
        }
        .map_err(other)?;
        if tile.0 == 0 || tile.1 == 0 {
            return Err(other("Empty raster tile"));
        }
        let across = width.div_ceil(tile.0);
        Ok(Self {
            decoder,
            size: (width, height),
            tile,
            across,
            chunks,
            per_band: across
                .checked_mul(height.div_ceil(tile.1))
                .ok_or_else(|| other("Raster tile overflow"))?,
            tiles: BTreeMap::new(),
        })
    }
    /// The sample of one-based TIFF band `band` at a pixel.
    pub fn sample(&mut self, band: u16, (column, row): (u32, u32)) -> io::Result<f32> {
        if column >= self.size.0 || row >= self.size.1 {
            return Err(other("Pixel outside its decoded tile"));
        }
        let band = u32::from(band)
            .checked_sub(1)
            .ok_or_else(|| other("TIFF bands are one-based"))?;
        let index = (row / self.tile.1) * self.across + column / self.tile.0;
        let chunk = band
            .checked_mul(self.per_band)
            .and_then(|start| start.checked_add(index))
            .filter(|&chunk| chunk < self.chunks)
            .ok_or_else(|| other("No tile for this band"))?;
        let width = self.decoder.chunk_data_dimensions(chunk).0;
        if !self.tiles.contains_key(&chunk) {
            let DecodingResult::F32(values) = self.decoder.read_chunk(chunk).map_err(other)? else {
                return Err(other("Published map rasters hold 32-bit floats"));
            };
            self.tiles.insert(chunk, values);
        }
        let (x, y) = (column % self.tile.0, row % self.tile.1);
        self.tiles[&chunk]
            .get((y * width + x) as usize)
            .copied()
            .ok_or_else(|| other("Pixel outside its decoded tile"))
    }
}
