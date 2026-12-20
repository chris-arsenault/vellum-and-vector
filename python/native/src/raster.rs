use atlas_raster::Raster;
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use std::io::{self, Read, Seek, SeekFrom};

/// Only cross into Python for contiguous byte ranges. Tiles remain in Rust.
struct Source {
    reader: Py<PyAny>,
    length: u64,
    offset: u64,
}
impl Seek for Source {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.offset = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.offset.checked_add_signed(n),
            SeekFrom::End(n) => self.length.checked_add_signed(n),
        }
        .ok_or_else(|| io::Error::other("Invalid raster offset"))?;
        Ok(self.offset)
    }
}
impl Read for Source {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self
            .length
            .saturating_sub(self.offset)
            .min(out.len() as u64) as usize;
        if n == 0 {
            return Ok(0);
        }
        Python::attach(|py| -> PyResult<()> {
            let data = self.reader.call1(py, (self.offset, n))?;
            let bytes = data.bind(py).cast::<PyBytes>()?.as_bytes();
            if bytes.len() != n {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "Incomplete raster range",
                ));
            }
            out[..n].copy_from_slice(bytes);
            Ok(())
        })
        .map_err(io::Error::other)?;
        self.offset += n as u64;
        Ok(n)
    }
}

#[pyfunction]
pub fn raster_samples(
    length: u64,
    read: Py<PyAny>,
    samples: Vec<(u16, u32, u32)>,
) -> PyResult<Vec<f32>> {
    let mut raster = Raster::new(io::BufReader::new(Source {
        reader: read,
        length,
        offset: 0,
    }))?;
    samples
        .into_iter()
        .map(|(band, x, y)| Ok(raster.sample(band, (x, y))?))
        .collect()
}

/// The shared terrain writer emits one GeoTIFF including all display bands and overviews.
#[pyfunction(signature=(grid,heights,wraps,coverage,surface=None))]
pub fn terrain_raster<'py>(
    py: Python<'py>,
    grid: &str,
    heights: pyo3::buffer::PyBuffer<f32>,
    wraps: bool,
    coverage: Option<&[u8]>,
    surface: Option<(pyo3::buffer::PyBuffer<f32>, &[u8])>,
) -> PyResult<(String, Bound<'py, PyBytes>)> {
    use atlas_publication::{geotiff::Seam, heightmap, raster::RasterGrid};
    use pyo3::exceptions::PyValueError;
    let grid: RasterGrid =
        serde_json::from_str(grid).map_err(|e| PyValueError::new_err(e.to_string()))?;
    if heights.dimensions() != 1 || !heights.is_c_contiguous() {
        return Err(PyValueError::new_err(
            "Expected a contiguous elevation grid",
        ));
    }
    let values = heights.to_vec(py)?;
    let ice = surface
        .map(|(t, marine)| t.to_vec(py).map(|v| (v, marine)))
        .transpose()?;
    let seam = if wraps { Seam::Wraps } else { Seam::Open };
    let encoded = py
        .detach(|| {
            let mask = coverage.map(|v| v.iter().map(|n| *n != 0).collect::<Vec<_>>());
            let cover = ice.as_ref().map(|(v, marine)| heightmap::IceSurface {
                thickness_km: v,
                marine,
            });
            heightmap::encode_surface(grid, &values, mask.as_deref(), seam, cover)
        })
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let source =
        serde_json::to_string(&encoded.source).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((source, PyBytes::new(py, &encoded.bytes)))
}

/// Encode a contiguous scalar field with the viewer's logarithm and coverage bands.
#[pyfunction(signature=(grid,band,values,wraps=false,coverage=None))]
pub fn field_raster<'py>(
    py: Python<'py>,
    grid: &str,
    band: &str,
    values: pyo3::buffer::PyBuffer<f64>,
    wraps: bool,
    coverage: Option<&[u8]>,
) -> PyResult<(String, Bound<'py, PyBytes>)> {
    use atlas_publication::{geotiff::Seam, heightmap, raster::RasterGrid};
    use pyo3::exceptions::PyValueError;
    let grid: RasterGrid =
        serde_json::from_str(grid).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let band = serde_json::from_str(band).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let values = crate::science::vector(py, values)?;
    if values.len() != grid.count()? {
        return Err(PyValueError::new_err("Expected one value per grid cell"));
    }
    if coverage.is_some_and(|mask| mask.len() != values.len()) {
        return Err(PyValueError::new_err(
            "Expected one mask value per grid cell",
        ));
    }
    let seam = if wraps { Seam::Wraps } else { Seam::Open };
    let encoded = py.detach(|| {
        heightmap::encode_field(grid, seam, band, |i| {
            coverage
                .is_none_or(|mask| mask[i] != 0)
                .then_some(values[i])
        })
    })?;
    let metadata =
        serde_json::to_string(&encoded.source).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((metadata, PyBytes::new(py, &encoded.bytes)))
}

#[pyfunction]
pub fn wrapping_grid(bounds: [f64; 4], width: u32) -> (u32, u32) {
    let grid = atlas_publication::geotiff::wrapping_grid(
        atlas_map::Bounds(bounds[0], bounds[1], bounds[2], bounds[3]),
        width,
    );
    (grid.width, grid.height)
}
