//! Native draft handles never hold a database connection. Python supplies the store
//! for the current call. Lazy products retain only their pack reader.
use crate::planning::HOST;
use atlas_generation_v2::store::ByteStore;
use atlas_gis::map_store::{FeatureQuery, Page};
use atlas_host::{
    catalogues::{catalogues, odds},
    geology::{AssetWriter, GenerationMaps, Workspace},
};
use atlas_map::{
    MapDescriptor, MapFeature, MapLayer, MapRef, PublicationBatch, PublishedAsset, Publisher,
};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    io,
    sync::{Arc, Mutex},
};

struct Port(Py<PyAny>);
struct Packs(Py<PyAny>);

impl Port {
    fn call<T: DeserializeOwned>(&self, name: &str, request: impl Serialize) -> io::Result<T> {
        let input = serde_json::to_string(&request)?;
        let result = Python::attach(|py| -> PyResult<String> {
            self.0.call_method1(py, name, (input,))?.extract(py)
        })
        .map_err(io::Error::other)?;
        Ok(serde_json::from_str(&result)?)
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
    fn open(&self, reference: &MapRef) -> io::Result<MapDescriptor> {
        self.call("open", reference)
    }
    fn features(&self, reference: &MapRef, query: &FeatureQuery) -> io::Result<Page<MapFeature>> {
        self.call("features", (reference, query))
    }
}
impl Publisher for Port {
    fn begin(
        &mut self,
        map: &MapDescriptor,
        expected: Option<&MapRef>,
        progressive: bool,
    ) -> io::Result<()> {
        self.call("begin", (map, expected, progressive))
    }
    fn append(&mut self, r: &MapRef, batch: PublicationBatch) -> io::Result<()> {
        self.call("append", (r, batch))
    }
    fn add_layers(
        &mut self,
        r: &MapRef,
        layers: &[MapLayer],
        asset: PublishedAsset,
    ) -> io::Result<()> {
        self.call("layers", (r, layers, asset))
    }
    fn finish(&mut self, r: &MapRef) -> io::Result<()> {
        self.call("finish", r)
    }
    fn discard(&mut self, r: &MapRef) -> io::Result<()> {
        self.call("discard", r)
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
    fn get(&self, key: &str) -> Result<Vec<u8>, String> {
        Python::attach(|py| self.0.call_method1(py, "get", (key,))?.extract(py))
            .map_err(|e: PyErr| e.to_string())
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
    fn delete_prefix(&self, _: &str) -> Result<(), String> {
        Err("Drafts cannot delete whole maps".into())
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

    fn execute(
        &self,
        py: Python<'_>,
        request: &str,
        maps: Py<PyAny>,
        packs: Py<PyAny>,
    ) -> PyResult<String> {
        let action = serde_json::from_str(request).map_err(invalid)?;
        let files = Port(maps.clone_ref(py));
        py.detach(move || {
            let mut workspace = self.0.lock().map_err(|_| invalid("Draft unavailable"))?;
            let result = workspace
                .execute(action, &mut Port(maps), &files, Arc::new(Packs(packs)))
                .map_err(invalid)?;
            serde_json::to_string(&result).map_err(invalid)
        })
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
