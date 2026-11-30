//! Read the editable height grid from the published map terrain.
use super::Terrain;
use atlas_publication::{heightmap, raster::RasterGrid};
pub use heightmap::Encoded;
use std::io::{self, Cursor};
use tiff::decoder::{Decoder, DecodingResult};
fn other(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}
impl Terrain {
    pub fn encode(&self) -> io::Result<Encoded> {
        heightmap::encode(self.grid, self.heights(), None)
    }
    /// Read the `value` band of the full-resolution image of a file `encode` wrote.
    pub fn decode(grid: RasterGrid, bytes: &[u8]) -> io::Result<Self> {
        let mut decoder = Decoder::new(Cursor::new(bytes)).map_err(other)?;
        if decoder.dimensions().map_err(other)? != (grid.width, grid.height) {
            return Err(io::Error::other(
                "The terrain file does not match the map's size",
            ));
        }
        let (tile_width, tile_height) = decoder.chunk_dimensions();
        let across = grid.width.div_ceil(tile_width);
        let mut heights = vec![0.0; grid.count()?];
        for chunk in 0..across * grid.height.div_ceil(tile_height) {
            let DecodingResult::F32(values) = decoder.read_chunk(chunk).map_err(other)? else {
                return Err(io::Error::other("Terrain files hold 32-bit floats"));
            };
            let (width, rows) = decoder.chunk_data_dimensions(chunk);
            let (col0, row0) = (
                (chunk % across) * tile_width,
                (chunk / across) * tile_height,
            );
            for row in 0..rows as usize {
                let at = (row0 as usize + row) * grid.width as usize + col0 as usize;
                heights[at..at + width as usize]
                    .copy_from_slice(&values[row * width as usize..(row + 1) * width as usize]);
            }
        }
        Self::from_heights(grid, heights)
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::grid;
    use super::*;
    use atlas_map::Bounds;

    fn varied(grid: RasterGrid) -> Terrain {
        let count = grid.count().unwrap();
        let heights = (0..count)
            .map(|i| (i % 97) as f32 * 31.5 - 1500.25)
            .collect();
        Terrain::from_heights(grid, heights).unwrap()
    }
    #[test]
    fn encoded_file_has_sixteen_ordered_bands() {
        let encoded = varied(grid()).encode().unwrap();
        let ids: Vec<_> = encoded.source.bands.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids.len(), 16);
        assert_eq!(&ids[..4], ["value", "relative-height", "water", "ice"]);
        assert_eq!(
            &ids[10..],
            [
                "log-value",
                "paint-red",
                "paint-green",
                "paint-blue",
                "paint-alpha",
                "coverage"
            ]
        );
        assert_eq!(encoded.source.band_indices, (1..=16).collect::<Vec<u16>>());
        assert_eq!(
            encoded.source.media_type,
            atlas_publication::geotiff::MEDIA_TYPE
        );
        assert_eq!(encoded.source.cell_span, 10.0);
        assert!(encoded.source.asset_id.is_empty() && encoded.source.overviews.is_empty());
        assert_eq!(
            encoded.source.bands[0].range,
            Some((-1500.25, 31.5 * 96.0 - 1500.25))
        );
        let mut source = encoded.source;
        source.asset_id = "terrain".into();
        source.validate().unwrap();
    }
    #[test]
    fn heights_round_trip_exactly_across_tile_edges() {
        for (width, height) in [(40, 30), (300, 20)] {
            let g = RasterGrid {
                width,
                height,
                bounds: Bounds(0.0, 0.0, f64::from(width) * 10.0, f64::from(height) * 10.0),
            };
            let terrain = varied(g);
            let back = Terrain::decode(g, &terrain.encode().unwrap().bytes).unwrap();
            assert_eq!(back.heights(), terrain.heights());
        }
    }
    #[test]
    fn decode_refuses_a_file_of_another_size() {
        let bytes = varied(grid()).encode().unwrap().bytes;
        let mut other = grid();
        other.width = 41;
        assert!(Terrain::decode(other, &bytes).is_err());
        assert!(Terrain::decode(grid(), &bytes[..40]).is_err());
    }
    #[test]
    fn derived_bands_follow_the_height() {
        let terrain = varied(grid());
        let bytes = terrain.encode().unwrap().bytes;
        let mut decoder = Decoder::new(Cursor::new(bytes)).unwrap();
        let per_band = 1; // 40 by 30 pixels fit one 256-pixel tile
        let mut band = |n: u32| match decoder.read_chunk(n * per_band).unwrap() {
            DecodingResult::F32(v) => v,
            _ => panic!("floats expected"),
        };
        let (value, water, coverage) = (band(0), band(2), band(15));
        for (i, &h) in terrain.heights().iter().enumerate() {
            assert_eq!(value[i], h);
            assert_eq!(water[i], if h < 0.0 { 1.0 } else { 0.0 });
            assert_eq!(coverage[i], 1.0);
        }
    }
}
