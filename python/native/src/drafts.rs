//! Native draft handles never hold a database connection. Python supplies the store
//! for the current call. Lazy products retain only their pack reader.
use crate::planning::HOST;
use atlas_generation_v2::store::ByteStore;
use atlas_host::{
    catalogues::{catalogues, odds},
    geology::{AssetWriter, GenerationFrame, GenerationMaps, Workspace},
};
use atlas_map::{
    Bounds, Geometry, Id, MapDescriptor, MapLayer, MapRef, PublicationBatch, PublishedAsset,
    Publisher,
};
use atlas_spatial::native_map_geometry::NativeMapGeometry;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};
use pythonize::pythonize;
use serde::Serialize;
use std::{
    io,
    sync::{Arc, Mutex},
};

struct Port(Py<PyAny>);
struct Packs(Py<PyAny>);

impl Port {
    fn send(&self, name: &str, request: impl Serialize) -> io::Result<()> {
        Python::attach(|py| -> PyResult<()> {
            self.0.call_method1(py, name, (pythonize(py, &request)?,))?;
            Ok(())
        })
        .map_err(io::Error::other)
    }
}
impl AssetWriter for Port {
    fn write(&self, location: &str, bytes: &[u8]) -> io::Result<()> {
        Python::attach(|py| {
            self.0
                .call_method1(py, "asset", (location, PyBytes::new(py, bytes)))
                .map(|_| ())
        })
        .map_err(io::Error::other)
    }
}
impl GenerationMaps for Port {
    fn frame(&self, reference: &MapRef) -> io::Result<GenerationFrame> {
        type Frame = (
            [u8; 16],
            f64,
            Option<f64>,
            [f64; 4],
            [f64; 4],
            Vec<u8>,
            u32,
            String,
            bool,
            u32,
        );
        let (
            space,
            precision,
            periodic_width,
            [w, s, e, n],
            [sw, ss, se, sn],
            shape,
            level,
            profile,
            authored,
            edits,
        ) = Python::attach(|py| -> PyResult<Frame> {
            self.0
                .call_method1(py, "frame", (pythonize(py, reference)?,))?
                .extract(py)
        })
        .map_err(io::Error::other)?;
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
            authored,
            edits,
        })
    }
    fn coasts(&self, reference: &MapRef, after: Option<Id>) -> io::Result<Vec<(Id, Geometry)>> {
        let rows = Python::attach(|py| -> PyResult<Vec<([u8; 16], Vec<u8>)>> {
            self.0
                .call_method1(
                    py,
                    "coasts",
                    (pythonize(py, reference)?, pythonize(py, &after)?),
                )?
                .extract(py)
        })
        .map_err(io::Error::other)?;
        rows.into_iter()
            .map(|(id, shape)| Ok((Id::from_bytes(id), NativeMapGeometry.decode_wkb(&shape)?)))
            .collect()
    }
}
impl Publisher for Port {
    fn begin(
        &mut self,
        map: &MapDescriptor,
        expected: Option<&MapRef>,
        progressive: bool,
    ) -> io::Result<()> {
        self.send(
            "begin",
            (crate::publication::header(map)?, expected, progressive),
        )
    }
    fn append(&mut self, r: &MapRef, batch: PublicationBatch) -> io::Result<()> {
        self.send("append", (r, crate::publication::rows(&batch)?))
    }
    fn add_layers(
        &mut self,
        r: &MapRef,
        layers: &[MapLayer],
        asset: PublishedAsset,
    ) -> io::Result<()> {
        self.send("layers", (r, layers, asset))
    }
    fn finish(&mut self, r: &MapRef) -> io::Result<()> {
        self.send("finish", r)
    }
    fn discard(&mut self, r: &MapRef) -> io::Result<()> {
        self.send("discard", r)
    }
}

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

#[pyclass(frozen)]
pub struct Drafts(Mutex<Workspace>);
#[pymethods]
impl Drafts {
    #[new]
    fn new() -> Self {
        Self(Mutex::new(Workspace::new(HOST)))
    }

    fn heights<'py>(
        &self,
        py: Python<'py>,
        candidate: &str,
        points: pyo3::buffer::PyBuffer<f64>,
        fidelity: f64,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let id = candidate.parse::<Id>().map_err(invalid)?;
        let points = crate::vector(py, points)?;
        let points = crate::science::records::<2>(&points)?;
        let values = py.detach(|| {
            let workspace = self.0.lock().map_err(|_| invalid("Draft unavailable"))?;
            workspace.heights(id, points, fidelity).map_err(invalid)
        })?;
        crate::science::samples(py, &values)
    }

    fn river_paths<'py>(
        &self,
        py: Python<'py>,
        candidate: &str,
    ) -> PyResult<Option<(Bound<'py, PyBytes>, Bound<'py, PyBytes>)>> {
        let id = candidate.parse::<Id>().map_err(invalid)?;
        let paths = py.detach(|| {
            let workspace = self.0.lock().map_err(|_| invalid("Draft unavailable"))?;
            workspace.river_paths(id).map_err(invalid)
        })?;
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
        candidate: &str,
        points: pyo3::buffer::PyBuffer<f64>,
    ) -> PyResult<Option<Bound<'py, PyBytes>>> {
        let id = candidate.parse::<Id>().map_err(invalid)?;
        let points = crate::vector(py, points)?;
        let points = crate::science::records::<2>(&points)?;
        let values = py.detach(|| {
            let workspace = self.0.lock().map_err(|_| invalid("Draft unavailable"))?;
            workspace.climate_at(id, points).map_err(invalid)
        })?;
        values
            .map(|v| crate::science::samples(py, v.as_flattened()))
            .transpose()
    }

    fn execute<'py>(
        &self,
        py: Python<'py>,
        request: &Bound<'py, PyAny>,
        maps: Py<PyAny>,
        packs: Py<PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let action = pythonize::depythonize(request).map_err(invalid)?;
        let files = Port(maps.clone_ref(py));
        let result = py.detach(move || {
            let mut workspace = self.0.lock().map_err(|_| invalid("Draft unavailable"))?;
            workspace
                .execute(action, &mut Port(maps), &files, Arc::new(Packs(packs)))
                .map_err(invalid)
        })?;
        pythonize(py, &result).map_err(invalid)
    }
}
fn invalid(err: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(err.to_string())
}

#[pyfunction]
pub fn catalogue_items(py: Python<'_>) -> PyResult<String> {
    py.detach(|| serde_json::to_string(&catalogues()).map_err(invalid))
}

#[pyfunction]
pub fn catalogue_odds(py: Python<'_>, request: &str) -> PyResult<String> {
    let value = serde_json::from_str(request).map_err(invalid)?;
    py.detach(move || serde_json::to_string(&odds(value).map_err(invalid)?).map_err(invalid))
}
