//! Publish a signed height surface through the standard sixteen-band terrain GeoTIFF contract.
use crate::{
    control::{ControlResult, GenerationControl, GenerationProgress},
    geotiff,
    raster::{MapRaster, RasterGrid, Resampling},
    storage::{BlockCache, BlockScratch, Coverage, RandomAccessFile},
    terrain::gradients,
};
use atlas_map::{DisplayUnit, RasterBand, RasterSource};
use std::{
    future::Future,
    io::{self, Cursor, Read, Seek, SeekFrom, Write},
    task::{Context, Poll, Waker},
};
fn display(unit: &str) -> DisplayUnit {
    let (unit, factor) = match unit {
        "ratio" => ("%", 100.),
        "metre" => ("m", 1.),
        "category" => ("Classes", 1.),
        other => (other, 1.),
    };
    DisplayUnit {
        unit: unit.into(),
        factor,
    }
}
/// Display bands in the order the viewer reads them, with their units; coverage follows.
const BANDS: [(&str, &str, Resampling); 15] = [
    ("value", "metre", Resampling::Mean),
    ("relative-height", "metre", Resampling::Mean),
    ("water", "category", Resampling::Category),
    ("ice", "ratio", Resampling::Mean),
    ("sample-span", "metre", Resampling::Mean),
    ("surface", "category", Resampling::Category),
    ("natural-surface", "category", Resampling::Category),
    ("display-height", "metre", Resampling::Mean),
    ("east-gradient", "ratio", Resampling::Mean),
    ("north-gradient", "ratio", Resampling::Mean),
    ("log-value", "log-value", Resampling::Mean),
    ("paint-red", "color", Resampling::Mean),
    ("paint-green", "color", Resampling::Mean),
    ("paint-blue", "color", Resampling::Mean),
    ("paint-alpha", "ratio", Resampling::Mean),
];
const DISPLAY_HEIGHT: usize = 7;

/// The encoded file and the raster source describing it; `asset_id` is left empty for the caller.
#[derive(Clone, Debug)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub source: RasterSource,
}

struct Memory(Cursor<Vec<u8>>);
impl RandomAccessFile for Memory {
    fn read(&mut self, into: &mut [u8], offset: u64) -> io::Result<usize> {
        self.0.seek(SeekFrom::Start(offset))?;
        self.0.read(into)
    }
    fn write(&mut self, bytes: &[u8], offset: u64) -> io::Result<usize> {
        self.0.seek(SeekFrom::Start(offset))?;
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn close(&mut self) -> io::Result<()> {
        Ok(())
    }
}
struct Immediate;
impl GenerationControl for Immediate {
    fn cancelled(&self) -> ControlResult<bool> {
        Ok(false)
    }
    fn progress(&self, _: &GenerationProgress) -> ControlResult<()> {
        Ok(())
    }
    async fn yield_control(&self) -> ControlResult<()> {
        Ok(())
    }
}
fn ready<T>(future: impl Future<Output = T>) -> io::Result<T> {
    match Box::pin(future)
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(result) => Ok(result),
        Poll::Pending => Err(io::Error::other("The terrain writer waited on its host")),
    }
}
fn band(id: &str, unit: &str, range: Option<(f64, f64)>) -> RasterBand {
    RasterBand {
        id: id.into(),
        name: if range.is_some() && id == "value" {
            "Elevation".into()
        } else {
            id.replace('-', " ")
        },
        unit: unit.into(),
        display: display(unit),
        nodata: None,
        categories: vec![],
        range,
    }
}
fn definitions(range: (f64, f64)) -> Vec<(RasterBand, Resampling)> {
    BANDS
        .iter()
        .map(|&(id, unit, how)| (band(id, unit, (id == "value").then_some(range)), how))
        .collect()
}
/// The 15 display bands at one cell; sea level is 0 and the paint is transparent.
fn pixel(height: f32, span: f32) -> [f32; 15] {
    let log = (f64::from(height).signum() * f64::from(height).abs().ln_1p()) as f32;
    let water = f32::from(u8::from(height < 0.0));
    [
        height, height, water, 0.0, span, 0.0, 0.0, height, 0.0, 0.0, log, 0.0, 0.0, 0.0, 0.0,
    ]
}
fn raster_of(
    grid: RasterGrid,
    heights: &[f32],
    coverage: Option<&[bool]>,
    surface: Option<IceSurface>,
    storage: &mut Coverage,
) -> io::Result<MapRaster> {
    let (low, high) = heights
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &h| {
            (lo.min(h), hi.max(h))
        });
    let mut raster = MapRaster::new(
        grid,
        definitions((f64::from(low), f64::from(high))),
        storage,
    )?;
    let span = grid.pixel_span()[0] as f32;
    for (cell, &height) in heights.iter().enumerate() {
        raster.coverage.set(
            cell,
            if coverage.is_none_or(|mask| mask[cell]) {
                1.
            } else {
                0.
            },
        )?;
        let mut bands = pixel(height, span);
        if let Some(ref ice) = surface {
            bands[2] = f32::from(ice.marine[cell]);
            bands[3] = ice.thickness_km[cell];
        }
        for (plane, value) in raster.planes.iter_mut().zip(bands) {
            plane.values.set(cell, value)?;
        }
    }
    let count = heights.len();
    let (mut east, mut north) = (storage.scratch(count, 0.0), storage.scratch(count, 0.0));
    gradients(&raster, DISPLAY_HEIGHT, &mut east, &mut north)?;
    raster.planes[DISPLAY_HEIGHT + 1].values = east;
    raster.planes[DISPLAY_HEIGHT + 2].values = north;
    Ok(raster)
}
fn source_of(raster: &MapRaster) -> RasterSource {
    let mut bands: Vec<_> = raster.planes.iter().map(|p| p.definition.clone()).collect();
    bands.push(RasterBand {
        id: "coverage".into(),
        name: "Coverage".into(),
        unit: "ratio".into(),
        display: DisplayUnit {
            unit: "%".into(),
            factor: 100.0,
        },
        nodata: None,
        categories: vec![],
        range: Some((0.0, 1.0)),
    });
    let [dx, dy] = raster.grid.pixel_span();
    RasterSource {
        asset_id: String::new(),
        media_type: geotiff::MEDIA_TYPE.into(),
        width: raster.grid.width,
        height: raster.grid.height,
        cell_span: dx.max(dy),
        band_indices: (1..=bands.len()).map(|i| i as u16).collect(),
        bands,
        overviews: vec![],
    }
}
/// The terrain GeoTIFF with its overviews and the source that describes it.
pub fn encode(grid: RasterGrid, heights: &[f32], coverage: Option<&[bool]>) -> io::Result<Encoded> {
    encode_with(grid, heights, coverage, geotiff::Seam::Open)
}
/// [`encode`] for a terrain raster with the given seam.
pub fn encode_with(
    grid: RasterGrid,
    heights: &[f32],
    coverage: Option<&[bool]>,
    seam: geotiff::Seam,
) -> io::Result<Encoded> {
    encode_surface(grid, heights, coverage, seam, None)
}

/// Grounded ice can open a marine inlet or leave a dry bed below sea level.
pub struct IceSurface<'a> {
    pub marine: &'a [u8],
    pub thickness_km: &'a [f32],
}

pub fn encode_surface(
    grid: RasterGrid,
    heights: &[f32],
    coverage: Option<&[bool]>,
    seam: geotiff::Seam,
    surface: Option<IceSurface>,
) -> io::Result<Encoded> {
    if surface.as_ref().is_some_and(|s| {
        s.marine.len() != heights.len()
            || s.thickness_km.len() != heights.len()
            || s.thickness_km.iter().any(|v| !v.is_finite() || *v < 0.)
    }) {
        return Err(io::Error::other("Invalid ice surface"));
    }
    let count = grid.count()?;
    if count != heights.len()
        || coverage.is_some_and(|v| v.len() != count)
        || heights.iter().any(|v| !v.is_finite())
    {
        return Err(io::Error::other("Invalid terrain raster inputs"));
    }
    let budget = count.saturating_mul(4 * 20).saturating_add(1 << 20);
    let scratch = BlockScratch::new(Memory(Cursor::new(Vec::new())));
    let mut storage = Coverage::samples(0, BlockCache::resident(budget, scratch));
    let raster = raster_of(grid, heights, coverage, surface, &mut storage)?;
    encode_raster(&raster, &mut storage, seam)
}

/// A sampled GIS overlay with the value, signed logarithm and coverage used by the viewer.
pub fn encode_field(
    grid: RasterGrid,
    seam: geotiff::Seam,
    mut definition: RasterBand,
    sample: impl Fn(usize) -> Option<f64>,
) -> io::Result<Encoded> {
    let count = grid.count()?;
    let scratch = BlockScratch::new(Memory(Cursor::new(Vec::new())));
    let mut storage = Coverage::samples(
        0,
        BlockCache::resident(count.saturating_mul(24).saturating_add(1 << 20), scratch),
    );
    definition.id = "value".into();
    let method = if definition.categories.is_empty() {
        Resampling::Mean
    } else {
        Resampling::Category
    };
    let mut raster = MapRaster::new(
        grid,
        vec![
            (definition, method),
            (band("log-value", "log-value", None), Resampling::Mean),
        ],
        &mut storage,
    )?;
    let mut min_val = f64::INFINITY;
    let mut max_val = f64::NEG_INFINITY;
    for cell in 0..count {
        if let Some(value) = sample(cell) {
            if !value.is_finite() {
                return Err(io::Error::other("Nonfinite geographic raster value"));
            }
            min_val = min_val.min(value);
            max_val = max_val.max(value);
            raster.coverage.set(cell, 1.)?;
            raster.planes[0].values.set(cell, value as f32)?;
            raster.planes[1]
                .values
                .set(cell, (value.signum() * value.abs().ln_1p()) as f32)?;
        }
    }
    if raster.planes[0].definition.range.is_none() && min_val.is_finite() && max_val.is_finite() {
        let range = if (max_val - min_val).abs() < 1e-6 {
            (min_val - 0.5, max_val + 0.5)
        } else {
            (min_val, max_val)
        };
        raster.planes[0].definition.range = Some(range);
    }
    encode_raster(&raster, &mut storage, seam)
}
fn encode_raster(
    raster: &MapRaster,
    storage: &mut Coverage,
    seam: geotiff::Seam,
) -> io::Result<Encoded> {
    let mut bytes = Cursor::new(Vec::new());
    ready(geotiff::write_with(
        &mut bytes, raster, storage, &Immediate, seam,
    ))??;
    Ok(Encoded {
        bytes: bytes.into_inner(),
        source: source_of(raster),
    })
}
