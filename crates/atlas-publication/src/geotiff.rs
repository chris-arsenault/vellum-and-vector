//! Standard tiled BigTIFF with Deflate, planar bands, geographic tags and reduced images.
use super::raster::{MapRaster, RasterGrid};
use crate::{
    control::GenerationControl,
    storage::{Coverage, ReadValues},
};
use std::fmt::Write as FmtWrite;
use std::io::{self, Seek, Write};
use tiff::{
    encoder::{
        compression::{CompressionAlgorithm, Deflate, DeflateLevel},
        DirectoryEncoder, TiffEncoder, TiffKindBig,
    },
    tags::Tag,
};

pub const TILE_SIZE: u32 = 256;
pub const MEDIA_TYPE: &str = "image/tiff; application=geotiff";
const LOCAL_CRS: &str = "Vellum & Vector fictional planar metre coordinates|";
fn error(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

/// Whether a raster's east and west edges meet. A viewer repeats a wrapping raster tile by
/// tile, so each of its stored levels must span the world in whole tiles: a tile that
/// overhangs the seam pushes the next copy of the world out by the overhang.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seam {
    Open,
    Wraps,
}
/// The wrapping grid over `bounds` nearest a sampling `width` pixels across: whole tiles
/// across, in a count with enough factors of two that the reduced images keep whole tiles
/// until they are under sixteen tiles across, and square pixels.
pub fn wrapping_grid(bounds: atlas_map::Bounds, width: u32) -> RasterGrid {
    let tiles = f64::from(width.max(1)) / f64::from(TILE_SIZE);
    // A unit of at most an eighth of the width keeps the rounding within a sixteenth.
    let unit = (tiles / 8.).log2().floor().max(0.).exp2();
    let across = ((tiles / unit).round().max(1.) * unit) as u32 * TILE_SIZE;
    let pixel = (bounds.2 - bounds.0) / f64::from(across);
    RasterGrid {
        bounds,
        width: across,
        height: ((bounds.3 - bounds.1) / pixel).round().max(1.) as u32,
    }
}
/// Encode independent native tiles concurrently, then write their ordered TIFF directory entries.
pub async fn write<W: Write + Seek>(
    writer: W,
    source: &MapRaster,
    storage: &mut Coverage,
    control: &impl GenerationControl,
) -> io::Result<()> {
    write_with(writer, source, storage, control, Seam::Open).await
}
/// [`write`] for a raster with the given seam. A wrapping raster must hold whole tiles
/// across, and is reduced only while its reduction still does.
pub async fn write_with<W: Write + Seek>(
    writer: W,
    source: &MapRaster,
    storage: &mut Coverage,
    control: &impl GenerationControl,
    seam: Seam,
) -> io::Result<()> {
    source.validate()?;
    if seam == Seam::Wraps && !source.grid.width.is_multiple_of(TILE_SIZE) {
        return Err(error(
            "A wrapping map raster must span its world in whole tiles",
        ));
    }
    let mut encoder = TiffEncoder::new_big(writer).map_err(error)?;
    write_level(&mut encoder, source, false, control).await?;
    let mut overview = None;
    while {
        let current = overview.as_ref().unwrap_or(source).grid;
        (current.width > TILE_SIZE || current.height > TILE_SIZE)
            && (seam == Seam::Open || (current.width / TILE_SIZE).is_multiple_of(2))
    } {
        let next = overview
            .as_ref()
            .unwrap_or(source)
            .overview(storage, control)
            .await?;
        write_level(&mut encoder, &next, true, control).await?;
        overview = Some(next);
    }
    Ok(())
}
async fn write_level<W: Write + Seek>(
    encoder: &mut TiffEncoder<W, TiffKindBig>,
    raster: &MapRaster,
    reduced: bool,
    control: &impl GenerationControl,
) -> io::Result<()> {
    let mut directory = encoder.image_directory().map_err(error)?;
    metadata(&mut directory, raster, reduced)?;
    let mut offsets = Vec::new();
    let mut lengths = Vec::new();
    let covered = raster.coverage.read_only();
    let covered = covered.read_values()?;
    let tiles = raster.grid.width.div_ceil(TILE_SIZE) as usize
        * raster.grid.height.div_ceil(TILE_SIZE) as usize;
    #[cfg(not(target_arch = "wasm32"))]
    let batch = rayon::current_num_threads();
    #[cfg(target_arch = "wasm32")]
    let batch = 1;
    for plane in 0..=raster.planes.len() {
        let values = raster
            .planes
            .get(plane)
            .map_or(&raster.coverage, |plane| &plane.values)
            .read_only();
        let values = values.read_values()?;
        for start in (0..tiles).step_by(batch) {
            control
                .cooperate()
                .await
                .map_err(|e| error(format!("{e:?}")))?;
            for bytes in compress_tiles(
                raster.grid,
                &covered,
                &values,
                start..tiles.min(start + batch),
            )? {
                offsets.push(directory.write_data(bytes.as_slice()).map_err(error)?);
                lengths.push(bytes.len() as u64);
            }
        }
    }
    directory
        .write_tag(Tag::TileOffsets, offsets.as_slice())
        .map_err(error)?;
    directory
        .write_tag(Tag::TileByteCounts, lengths.as_slice())
        .map_err(error)?;
    directory.finish().map_err(error)
}
fn metadata<W: Write + Seek>(
    directory: &mut DirectoryEncoder<'_, W, TiffKindBig>,
    raster: &MapRaster,
    reduced: bool,
) -> io::Result<()> {
    let samples = u16::try_from(raster.planes.len() + 1).map_err(error)?;
    for (tag, value) in [
        (Tag::ImageWidth, raster.grid.width),
        (Tag::ImageLength, raster.grid.height),
        (Tag::TileWidth, TILE_SIZE),
        (Tag::TileLength, TILE_SIZE),
        (Tag::NewSubfileType, u32::from(reduced)),
    ] {
        directory.write_tag(tag, value).map_err(error)?;
    }
    for (tag, value) in [
        (Tag::Compression, 8u16),
        (Tag::PhotometricInterpretation, 1),
        (Tag::PlanarConfiguration, 2),
        (Tag::SamplesPerPixel, samples),
    ] {
        directory.write_tag(tag, value).map_err(error)?;
    }
    directory
        .write_tag(Tag::BitsPerSample, vec![32u16; samples as usize].as_slice())
        .map_err(error)?;
    directory
        .write_tag(Tag::SampleFormat, vec![3u16; samples as usize].as_slice())
        .map_err(error)?;
    let mut extra = vec![0u16; samples as usize - 1];
    *extra
        .last_mut()
        .expect("Coverage follows at least one display band") = 2;
    directory
        .write_tag(Tag::ExtraSamples, extra.as_slice())
        .map_err(error)?;
    let [dx, dy] = raster.grid.pixel_span();
    directory
        .write_tag(Tag::ModelPixelScaleTag, &[dx, dy, 0.0][..])
        .map_err(error)?;
    directory
        .write_tag(
            Tag::ModelTiepointTag,
            &[
                0.0,
                0.0,
                0.0,
                raster.grid.bounds.0,
                raster.grid.bounds.3,
                0.0,
            ][..],
        )
        .map_err(error)?;
    directory
        .write_tag(Tag::GeoAsciiParamsTag, LOCAL_CRS)
        .map_err(error)?;
    directory
        .write_tag(
            Tag::GeoKeyDirectoryTag,
            &[
                1u16,
                1,
                0,
                3,
                1024,
                0,
                1,
                32767,
                1025,
                0,
                1,
                1,
                1026,
                34737,
                LOCAL_CRS.len() as u16,
                0,
            ][..],
        )
        .map_err(error)?;
    let definitions: Vec<_> = raster
        .planes
        .iter()
        .map(|plane| &plane.definition)
        .collect();
    let description = ascii_json(&definitions)?;
    directory
        .write_tag(Tag::ImageDescription, description.as_str())
        .map_err(error)
}
/// TIFF ASCII tags carry Unicode labels through JSON's standard UTF-16 escape syntax.
fn ascii_json(value: &impl serde::Serialize) -> io::Result<String> {
    let json = serde_json::to_string(value).map_err(error)?;
    let mut ascii = String::with_capacity(json.len());
    for character in json.chars() {
        if character.is_ascii() {
            ascii.push(character);
        } else {
            for unit in character.encode_utf16(&mut [0; 2]) {
                write!(&mut ascii, "\\u{unit:04x}").expect("Writing to a string cannot fail");
            }
        }
    }
    Ok(ascii)
}
fn compress_tiles(
    grid: RasterGrid,
    coverage: &ReadValues<'_, f32>,
    values: &ReadValues<'_, f32>,
    tiles: std::ops::Range<usize>,
) -> io::Result<Vec<Vec<u8>>> {
    #[cfg(not(target_arch = "wasm32"))]
    if let (Some(coverage), Some(values)) = (coverage.as_slice(), values.as_slice()) {
        use rayon::prelude::*;
        return tiles
            .into_par_iter()
            .map(|tile| compress_tile(grid, tile, |cell| Ok((coverage[cell], values[cell]))))
            .collect();
    }
    tiles
        .map(|tile| {
            compress_tile(grid, tile, |cell| {
                Ok((coverage.get(cell)?, values.get(cell)?))
            })
        })
        .collect()
}
fn compress_tile(
    grid: RasterGrid,
    index: usize,
    read: impl Fn(usize) -> io::Result<(f32, f32)>,
) -> io::Result<Vec<u8>> {
    let columns = grid.width.div_ceil(TILE_SIZE) as usize;
    let mut pixels = vec![0.0; (TILE_SIZE * TILE_SIZE) as usize];
    tile(
        grid,
        (index % columns) as u32,
        (index / columns) as u32,
        read,
        &mut pixels,
    )?;
    let mut bytes = Vec::new();
    // Every published band is compressed on each map; the fastest level reads the same.
    Deflate::with_level(DeflateLevel::Fast).write_to(&mut bytes, bytemuck::cast_slice(&pixels))?;
    Ok(bytes)
}
fn tile(
    grid: RasterGrid,
    col: u32,
    row: u32,
    read: impl Fn(usize) -> io::Result<(f32, f32)>,
    pixels: &mut [f32],
) -> io::Result<()> {
    pixels.fill(0.0);
    for y in 0..TILE_SIZE.min(grid.height - row * TILE_SIZE) {
        for x in 0..TILE_SIZE.min(grid.width - col * TILE_SIZE) {
            let cell = ((row * TILE_SIZE + y) as usize) * grid.width as usize
                + (col * TILE_SIZE + x) as usize;
            let (coverage, sample) = read(cell)?;
            if !coverage.is_finite() || !(0.0..=1.0).contains(&coverage) {
                return Err(io::Error::other(
                    "Map pixel coverage must be a finite fraction",
                ));
            }
            let value = if coverage > 0.0 { sample } else { 0.0 };
            if !value.is_finite() {
                return Err(io::Error::other("Non-finite covered map pixel"));
            }
            pixels[(y * TILE_SIZE + x) as usize] = value;
        }
    }
    Ok(())
}

#[cfg(test)]
mod seams {
    use super::*;
    use crate::heightmap::encode_with;
    use atlas_map::Bounds;
    use tiff::decoder::Decoder;

    fn level_widths(bytes: Vec<u8>) -> Vec<u32> {
        let mut decoder = Decoder::new(io::Cursor::new(bytes)).unwrap();
        let mut widths = vec![decoder.dimensions().unwrap().0];
        while decoder.more_images() {
            decoder.next_image().unwrap();
            widths.push(decoder.dimensions().unwrap().0);
        }
        widths
    }

    /// Every stored level of a wrapping raster spans the world in whole tiles, whatever
    /// the world's shape and sampling, near the sampling asked for and with square pixels.
    #[test]
    fn wrapping_rasters_hold_whole_tiles_at_every_level() {
        let cases: [(f64, f64, &[u32]); 3] = [
            (6e6, 0.5, &[40, 300, 425, 700, 1300]),
            (1e6, 4., &[40, 425, 700]),
            (40e6, 0.1, &[4600]),
        ];
        for (span, tall, widths) in cases {
            for &width in widths {
                let bounds = Bounds(0., 0., span, span * tall);
                let grid = wrapping_grid(bounds, width);
                // Within half a tile, or a sixteenth of a wide raster; never under one tile.
                assert!(
                    grid.width == TILE_SIZE
                        || grid.width.abs_diff(width) <= (TILE_SIZE / 2).max(width / 16),
                    "{width} px sampled as {}",
                    grid.width
                );
                let [x, y] = grid.pixel_span();
                assert!((x / y - 1.).abs() < 0.02, "pixels {x} × {y}");
                let heights = vec![1.; grid.count().unwrap()];
                let encoded = encode_with(grid, &heights, None, Seam::Wraps).unwrap();
                let widths = level_widths(encoded.bytes);
                assert!(
                    widths.iter().all(|w| w.is_multiple_of(TILE_SIZE)),
                    "{span} m × {tall}, {width} px: levels {widths:?}"
                );
                assert!(
                    widths.last().unwrap() / TILE_SIZE <= 16,
                    "levels {widths:?}"
                );
            }
        }
    }

    #[test]
    fn a_wrapping_raster_with_an_overhanging_tile_is_refused() {
        let grid = RasterGrid {
            bounds: Bounds(0., 0., 6e6, 3e6),
            width: 425,
            height: 213,
        };
        let heights = vec![1.; grid.count().unwrap()];
        assert!(encode_with(grid, &heights, None, Seam::Wraps).is_err());
        assert!(encode_with(grid, &heights, None, Seam::Open).is_ok());
    }
}
