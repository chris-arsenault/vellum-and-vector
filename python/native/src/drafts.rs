//! One opaque handle per Python draft. Only lazy pack readers survive a call.
use crate::planning::{child, planner};
use atlas_generation_v2::{
    draft::{Draft, GenerationFrame, Source},
    spatial::Sample,
    store::{ledger, ByteStore},
};
use atlas_map::{Bounds, Id};
use atlas_publication::{geotiff::Seam, heightmap::Encoded, raster::RasterGrid, render};
use atlas_spatial::{geometry::NativeGeos, native_map_geometry::NativeMapGeometry};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes, IntoPyObjectExt};
use pythonize::{depythonize, pythonize};
use std::{io, sync::Arc};
type Frame = (
    [u8; 16],
    f64,
    Option<f64>,
    [f64; 4],
    [f64; 4],
    Vec<u8>,
    u32,
    String,
);
fn decode_frame(frame: Frame) -> PyResult<GenerationFrame> {
    let (space, precision, periodic_width, [w, s, e, n], [sw, ss, se, sn], shape, level, profile) =
        frame;
    Ok(GenerationFrame {
        space_id: Id::from_bytes(space),
        precision,
        periodic_width,
        bounds: Bounds(w, s, e, n),
        space_bounds: Bounds(sw, ss, se, sn),
        footprint: atlas_map::regions::as_region(NativeMapGeometry.decode_wkb(&shape)?)
            .map_err(io::Error::other)?,
        level,
        profile,
    })
}
struct Packs(Py<PyAny>);
impl ByteStore for Packs {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
        Python::attach(|py| {
            self.0
                .call_method1(py, "put", (key, PyBytes::new(py, bytes)))
                .map(|_| ())
        })
        .map_err(|e| e.to_string())
    }
    fn get_range(&self, key: &str, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        if len == 0 {
            return Ok(vec![]);
        }
        Python::attach(|py| {
            self.0
                .call_method1(py, "read", (key, offset, len))?
                .extract(py)
        })
        .map_err(|e: PyErr| e.to_string())
    }
    fn exists(&self, key: &str) -> Result<bool, String> {
        Python::attach(|py| self.0.call_method1(py, "exists", (key,))?.extract(py))
            .map_err(|e: PyErr| e.to_string())
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        Python::attach(|py| self.0.call_method1(py, "delete", (key,)).map(|_| ()))
            .map_err(|e| e.to_string())
    }
    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, String> {
        Python::attach(|py| {
            self.0
                .call_method1(py, "list_prefix", (prefix,))?
                .extract(py)
        })
        .map_err(|e: PyErr| e.to_string())
    }
}

#[pyclass]
pub struct NativeDraft {
    draft: Draft,
    kernel: NativeGeos,
    packs: Arc<dyn ByteStore>,
}
impl NativeDraft {
    fn seam(&self) -> Seam {
        if self.draft.wraps() {
            Seam::Wraps
        } else {
            Seam::Open
        }
    }
    fn grid(&self, full: bool) -> RasterGrid {
        let bounds = self.draft.frame();
        let settings = self.draft.settings();
        if !full || settings.geography.is_none() {
            return render::grid(bounds, if full { 512 } else { 144 });
        }
        let measures = settings.scale.measures(bounds, settings.local);
        render::output_grid(
            bounds,
            measures.raster_dimensions(),
            measures.adaptive,
            self.seam(),
        )
    }
    fn prepare(&mut self, full: bool) -> io::Result<()> {
        let fidelity = self
            .grid(full)
            .pixel_span()
            .into_iter()
            .fold(f64::INFINITY, f64::min);
        self.draft
            .prepare(self.packs.clone(), &self.kernel, full, fidelity)
    }
    fn heights_for(&self, grid: RasterGrid, full: bool) -> io::Result<Vec<f32>> {
        let fidelity = grid.pixel_span().into_iter().fold(f64::INFINITY, f64::min);
        let surface = self.draft.surface(full)?;
        (0..grid.count()?)
            .map(|i| {
                surface
                    .sample(render::pixel(grid, i), fidelity)
                    .map_err(io::Error::other)?
                    .map(|v| v as f32)
                    .ok_or_else(|| io::Error::other("Terrain window is missing"))
            })
            .collect()
    }
    fn encode(
        &self,
        mut emit: impl FnMut(&str, &str, &str, Encoded) -> io::Result<()>,
    ) -> io::Result<()> {
        let grid = self.grid(true);
        let coverage = render::coverage(self.draft.footprint(), grid, &self.kernel)?;
        let coverage = coverage.as_deref();
        let heights = self.heights_for(grid, true)?;
        emit(
            "terrain",
            "Elevation",
            "Terrain",
            atlas_publication::heightmap::encode_with(grid, &heights, coverage, self.seam())?,
        )?;
        let g = self.draft.geology();
        use atlas_generation_v2::{
            climate::{Moisture, Ocean, Thermal, Wind, CLIMATE_BANDS},
            geography::Owned,
        };
        // Climate rasters exist once the climate stage has run.
        if let (Some(t), Some(o), Some(w), Some(m)) = (
            Thermal::get(g),
            Ocean::get(g),
            Wind::get(g),
            Moisture::get(g),
        ) {
            for facts in CLIMATE_BANDS.iter() {
                let band = facts.entry.key;
                let mut definition = facts.definition();
                // Publish each map's actual sampled climate range so Province/City/Ground overlays
                // automatically stretch across their real local microclimate spread instead of
                // compressing a 15°C mountain city into a global -45..40°C color band.
                definition.range = None;
                let name = definition.name.clone();
                let id = format!("climate:{}", definition.id);
                let encoded = atlas_publication::heightmap::encode_field(
                    grid,
                    self.seam(),
                    definition,
                    |i| {
                        if coverage.is_some_and(|mask| !mask[i]) {
                            return None;
                        }

                        band.sample_products(t, o, w, m, render::pixel(grid, i))
                    },
                )?;
                emit(&id, &name, "Climate", encoded)?;
            }
        }
        render::magic(
            grid,
            self.seam(),
            &self.kernel,
            self.draft.footprint(),
            self.draft.magic_marks(),
            emit,
        )
    }
}
#[pymethods]
impl NativeDraft {
    #[new]
    fn new(
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
        frame: Option<Frame>,
        packs: Py<PyAny>,
    ) -> PyResult<Self> {
        let source: Source = depythonize(source).map_err(invalid)?;
        let frame = frame.map(decode_frame).transpose()?;
        let packs: Arc<dyn ByteStore> = Arc::new(Packs(packs));
        py.detach(move || {
            let draft = source
                .open(frame, packs.clone(), NativeGeos::new, child)
                .map_err(invalid)?;
            let kernel = NativeGeos::new(draft.precision()).map_err(invalid)?;
            Ok(Self {
                draft,
                kernel,
                packs,
            })
        })
    }
    #[staticmethod]
    fn estimate<'py>(
        py: Python<'py>,
        source: &Bound<'py, PyAny>,
        frame: Option<Frame>,
        packs: Py<PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let source: Source = depythonize(source).map_err(invalid)?;
        let frame = frame.map(decode_frame).transpose()?;
        let value = py
            .detach(move || source.estimate(frame, Arc::new(Packs(packs)), NativeGeos::new))
            .map_err(invalid)?;
        pythonize(py, &value).map_err(invalid)
    }
    fn adopt(&mut self, py: Python<'_>, rows: Vec<([u8; 16], Vec<u8>)>) -> PyResult<()> {
        py.detach(|| {
            let coasts = rows
                .into_iter()
                .map(|(id, shape)| Ok((Id::from_bytes(id), NativeMapGeometry.decode_wkb(&shape)?)))
                .collect::<io::Result<_>>()?;
            self.draft.adopt(coasts).map_err(invalid)
        })
    }
    fn fork(&self) -> PyResult<Self> {
        Ok(Self {
            draft: self.draft.clone(),
            kernel: NativeGeos::new(self.draft.precision()).map_err(invalid)?,
            packs: self.packs.clone(),
        })
    }
    fn info<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        pythonize(py, &self.draft.info().map_err(invalid)?).map_err(invalid)
    }
    fn compute(&mut self, py: Python<'_>, through: usize) -> PyResult<()> {
        py.detach(|| self.draft.compute(through, planner(&self.kernel)))
            .map_err(invalid)
    }
    fn instruction_owners(&self, edit: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
        Ok(self
            .draft
            .instruction_owners(depythonize(edit).map_err(invalid)?)
            .iter()
            .map(|p| p.owner().to_owned())
            .collect())
    }
    fn rebase(&mut self, py: Python<'_>, parent: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
        let r = depythonize(parent).map_err(invalid)?;
        py.detach(|| self.draft.rebase(self.packs.clone(), r))
            .map(|owner| owner.map(|p| p.owner().to_owned()))
            .map_err(invalid)
    }
    fn change(&mut self, py: Python<'_>, plan: &Bound<'_, PyAny>) -> PyResult<()> {
        let plan = depythonize(plan).map_err(invalid)?;
        py.detach(|| self.draft.change(plan, planner(&self.kernel)))
            .map_err(invalid)
    }
    fn restore(&mut self, py: Python<'_>, checkpoint: &str) -> PyResult<()> {
        let id = checkpoint.parse::<Id>().map_err(invalid)?;
        py.detach(|| {
            self.draft
                .restore_prior(id, self.packs.clone(), planner(&self.kernel))
        })
        .map_err(invalid)
    }
    fn preview<'py>(&mut self, py: Python<'py>, full: bool) -> PyResult<Bound<'py, PyAny>> {
        let (value, heights, mask, grid) = py
            .detach(|| -> io::Result<_> {
                self.prepare(full)?;
                let grid = self.grid(full);
                Ok((
                    self.draft.preview(&self.kernel, full)?,
                    self.heights_for(grid, full)?,
                    render::coverage(self.draft.footprint(), grid, &self.kernel)?,
                    grid,
                ))
            })
            .map_err(invalid)?;
        let result = pythonize(py, &value).map_err(invalid)?;
        result.set_item("heights", heights)?;
        result.set_item("width", grid.width)?;
        result.set_item("height", grid.height)?;
        result.set_item("coverage", mask)?;
        Ok(result)
    }
    fn vectors<'py>(
        &mut self,
        py: Python<'py>,
        reference: &Bound<'py, PyAny>,
        name: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        let r = depythonize(reference).map_err(invalid)?;
        let vectors = py
            .detach(|| -> io::Result<_> {
                self.prepare(true)?;
                self.draft.vectors(&self.kernel, &r, name)
            })
            .map_err(invalid)?;
        let header = crate::publication::header(&vectors.map)?;
        let rows = crate::publication::rows(&vectors.batch)?;
        (
            pythonize(py, &header)?,
            pythonize(py, &rows)?,
            PyBytes::new(py, &vectors.illustration),
        )
            .into_bound_py_any(py)
    }
    fn rasters(&self, py: Python<'_>, emit: Py<PyAny>) -> PyResult<()> {
        py.detach(|| {
            self.encode(|id, name, group, encoded| {
                Python::attach(|py| -> PyResult<()> {
                    emit.call1(
                        py,
                        (
                            id,
                            name,
                            group,
                            pythonize(py, &encoded.source)?,
                            PyBytes::new(py, &encoded.bytes),
                        ),
                    )?;
                    Ok(())
                })
                .map_err(io::Error::other)
            })
        })
        .map_err(invalid)
    }
    fn pack(&self, py: Python<'_>, reference: &Bound<'_, PyAny>) -> PyResult<()> {
        let r = depythonize(reference).map_err(invalid)?;
        py.detach(|| self.draft.pack(self.packs.as_ref(), &r))
            .map_err(invalid)
    }
    fn commit(&mut self, py: Python<'_>, reference: &Bound<'_, PyAny>) -> PyResult<()> {
        let r = depythonize(reference).map_err(invalid)?;
        py.detach(|| {
            ledger::write_head(self.packs.as_ref(), &r).map_err(invalid)?;
            self.draft.published(r.clone());
            ledger::gc_map_packs(self.packs.clone(), &r).map_err(invalid)?;
            Ok(())
        })
    }
    fn heights<'py>(
        &self,
        py: Python<'py>,
        points: pyo3::buffer::PyBuffer<f64>,
        fidelity: f64,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let points = crate::science::vector(py, points)?;
        let points = crate::science::records::<2>(&points)?;
        let values = py.detach(|| {
            self.draft
                .heights(&self.kernel, points, fidelity)
                .map_err(invalid)
        })?;
        crate::science::samples(py, &values)
    }

    fn river_paths<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Option<(Bound<'py, PyBytes>, Bound<'py, PyBytes>)>> {
        let paths = py.detach(|| self.draft.river_paths().map_err(invalid))?;
        paths
            .map(|p| {
                Ok((
                    PyBytes::new(py, bytemuck::cast_slice(&p.parts)),
                    crate::science::samples(py, p.points.as_flattened())?,
                ))
            })
            .transpose()
    }

    fn climate_at<'py>(
        &self,
        py: Python<'py>,
        points: pyo3::buffer::PyBuffer<f64>,
    ) -> PyResult<Option<Bound<'py, PyBytes>>> {
        let points = crate::science::vector(py, points)?;
        let points = crate::science::records::<2>(&points)?;
        let values = py.detach(|| self.draft.climate_at(points).map_err(invalid))?;
        values
            .map(|v| crate::science::samples(py, v.as_flattened()))
            .transpose()
    }
}
fn invalid(err: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(err.to_string())
}
