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
