//! Share the atlas vocabulary, exact terrain encoding and CBOR patch layout.
use atlas_map::CreatorLayer;
use atlas_publication::{
    authored::{Rect, Terrain},
    authoring_catalog::{catalogue_of, vocabulary},
    Profile,
};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

fn invalid(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
}
fn parse<T: DeserializeOwned>(raw: &str) -> PyResult<T> {
    serde_json::from_str(raw).map_err(invalid)
}

#[pyfunction]
pub fn authoring_catalog(profile: &str) -> PyResult<String> {
    let profile = match profile {
        "world" => Profile::World,
        "region" => Profile::Region,
        "local" => Profile::Local,
        _ => return Err(invalid("Unknown authored map profile")),
    };
    let all = vocabulary(profile);
    let layers: Vec<_> = all
        .values()
        .map(|layer| {
            serde_json::json!({
                "id":layer.id,"name":layer.name,"catalog":catalogue_of(layer,&all)
            })
        })
        .collect();
    Ok(
        serde_json::json!({"layers":layers,"base":CreatorLayer::base(),
        "authoring":atlas_map::authoring::AuthoringChoices::default(),
        "oceanDepth":atlas_publication::authored::OCEAN_FLOOR_DEPTH_M})
        .to_string(),
    )
}

#[derive(Serialize, Deserialize)]
struct Step {
    rect: Rect,
    before: Vec<f32>,
    after: Vec<f32>,
}

type PatchResult<'py> = (String, Bound<'py, PyBytes>, Bound<'py, PyBytes>);

#[pyfunction]
pub fn paint_terrain<'py>(
    py: Python<'py>,
    grid: &str,
    image: &[u8],
    edit: &str,
    land: &str,
) -> PyResult<PatchResult<'py>> {
    let (step, bytes, rect) = py.detach(|| -> PyResult<_> {
        let mut terrain = Terrain::decode(parse(grid)?, image).map_err(invalid)?;
        let old = terrain.clone();
        let coasts: Vec<Vec<Vec<[f64; 2]>>> = parse(land)?;
        let rect = terrain
            .apply_edit(&parse(edit)?, &coasts)
            .map_err(invalid)?;
        let mut patch = Vec::new();
        ciborium::into_writer(
            &Step {
                rect,
                before: old.patch(rect),
                after: terrain.patch(rect),
            },
            &mut patch,
        )
        .map_err(invalid)?;
        Ok((patch, terrain.encode().map_err(invalid)?.bytes, rect))
    })?;
    Ok((
        serde_json::to_string(&rect).map_err(invalid)?,
        PyBytes::new(py, &bytes),
        PyBytes::new(py, &step),
    ))
}

#[pyfunction]
pub fn restore_terrain<'py>(
    py: Python<'py>,
    grid: &str,
    image: &[u8],
    patch: &[u8],
    redo: bool,
) -> PyResult<(String, Bound<'py, PyBytes>)> {
    let (rect, bytes) = py.detach(|| -> PyResult<_> {
        let mut terrain = Terrain::decode(parse(grid)?, image).map_err(invalid)?;
        let step: Step = ciborium::from_reader(patch).map_err(invalid)?;
        terrain
            .restore(step.rect, if redo { &step.after } else { &step.before })
            .map_err(invalid)?;
        Ok((step.rect, terrain.encode().map_err(invalid)?.bytes))
    })?;
    Ok((
        serde_json::to_string(&rect).map_err(invalid)?,
        PyBytes::new(py, &bytes),
    ))
}
