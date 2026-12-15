//! Batch the topology checks and snapping against a single precision model.
use atlas_map::{
    regions, MapDescriptor, MapNavigationState, MapRegion, NavigationChange, RegionDrawing,
    RegionQuery,
};
use atlas_spatial::geometry::NativeGeos;
use pyo3::{exceptions::PyValueError, prelude::*};
use serde::{de::DeserializeOwned, Serialize};

fn parse<T: DeserializeOwned>(raw: &str) -> PyResult<T> {
    serde_json::from_str(raw).map_err(|e| PyValueError::new_err(e.to_string()))
}
fn dump<T: Serialize>(data: Result<T, String>) -> PyResult<String> {
    serde_json::to_string(&data.map_err(PyValueError::new_err)?)
        .map_err(|e| PyValueError::new_err(e.to_string()))
}

fn kernel(map: &MapDescriptor) -> PyResult<NativeGeos> {
    let space = map
        .spaces
        .iter()
        .find(|s| s.id == map.primary_space_id)
        .ok_or_else(|| PyValueError::new_err("Missing primary space"))?;
    NativeGeos::new(space.precision).map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn check_regions(py: Python<'_>, descriptor: &str, state: &str) -> PyResult<()> {
    py.detach(|| {
        let map: MapDescriptor = parse(descriptor)?;
        regions::validate_navigation(&map, &parse(state)?, &kernel(&map)?)
            .map_err(PyValueError::new_err)
    })
}

#[pyfunction]
pub fn put_region(py: Python<'_>, descriptor: &str, state: &str, region: &str) -> PyResult<String> {
    py.detach(|| {
        let map: MapDescriptor = parse(descriptor)?;
        let state: MapNavigationState = parse(state)?;
        let region: MapRegion = parse(region)?;
        dump(regions::change_navigation(
            &map,
            &state,
            NavigationChange::PutRegion(region),
            &kernel(&map)?,
        ))
    })
}

#[pyfunction]
pub fn region_choices(py: Python<'_>, context: &str, query: &str) -> PyResult<String> {
    py.detach(|| {
        let input: regions::RegionInput = parse(context)?;
        dump(regions::region_choices(
            &input,
            &parse::<RegionQuery>(query)?,
            &kernel(&input.map)?,
        ))
    })
}

#[pyfunction]
pub fn draw_region(py: Python<'_>, context: &str, drawing: &str) -> PyResult<String> {
    py.detach(|| {
        let input: regions::RegionInput = parse(context)?;
        dump(regions::draw_region(
            &input,
            &parse::<RegionDrawing>(drawing)?,
            &kernel(&input.map)?,
        ))
    })
}
