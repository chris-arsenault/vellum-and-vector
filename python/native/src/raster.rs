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
#[pyfunction]
pub fn terrain_raster<'py>(
    py: Python<'py>,
    grid: &str,
    heights: pyo3::buffer::PyBuffer<f32>,
    wraps: bool,
    coverage: Option<&[u8]>,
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
    let seam = if wraps { Seam::Wraps } else { Seam::Open };
    let encoded = py
        .detach(|| {
            let mask = coverage.map(|v| v.iter().map(|n| *n != 0).collect::<Vec<_>>());
            heightmap::encode_with(grid, &values, mask.as_deref(), seam)
        })
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let source =
        serde_json::to_string(&encoded.source).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((source, PyBytes::new(py, &encoded.bytes)))
}

/// Encode a contiguous scalar field with the viewer's logarithm and coverage bands.
#[pyfunction]
pub fn field_raster<'py>(
    py: Python<'py>,
    grid: &str,
    band: &str,
    values: pyo3::buffer::PyBuffer<f64>,
) -> PyResult<(String, Bound<'py, PyBytes>)> {
    use atlas_publication::{geotiff::Seam, heightmap, raster::RasterGrid};
    use pyo3::exceptions::PyValueError;
    let grid: RasterGrid =
        serde_json::from_str(grid).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let band = serde_json::from_str(band).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let values = crate::vector(py, values)?;
    if values.len() != grid.count()? {
        return Err(PyValueError::new_err("Expected one value per grid cell"));
    }
    let encoded =
        py.detach(|| heightmap::encode_field(grid, Seam::Open, band, |i| Some(values[i])))?;
    let metadata =
        serde_json::to_string(&encoded.source).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((metadata, PyBytes::new(py, &encoded.bytes)))
}
