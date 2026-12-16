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

/// Look up published styles, feature classifications and placement sizes in one call.
#[pyfunction]
pub fn vector_catalog(profile: &str, magic: &str, kinds: &str) -> PyResult<String> {
    use atlas_catalogue::Closed;
    use atlas_map::authoring::choices::{cover_classes, ground_classes};
    use atlas_publication::HexSize;
    use atlas_publication::{
        catalogue::{presets, style, FeatureTypes, MagicSystem},
        layers::{self, LayerId},
    };
    use serde_json::{json, Map, Value};
    let profile: Profile = serde_json::from_value(json!(profile)).map_err(invalid)?;
    let systems: Vec<MagicSystem> = parse(magic)?;
    let requests: Vec<(String, String, Map<String, Value>)> = parse(kinds)?;
    let mut all = layers::builtin();
    all.retain(|_, l| l.profiles.contains(&profile) && l.vector());
    let types = FeatureTypes {
        layers: &all,
        magic: &systems,
    };
    let layers: Vec<_> = all
        .values()
        .map(|layer| {
            json!({
                "id": layer.id, "name": layer.name,
                "underground": LayerId::of(&layer.id).is_some_and(|id| id.item().underground),
                "style": style(layer), "presets": presets(layer),
                "types": types.available(&layer.id).into_values().collect::<Vec<_>>(),
            })
        })
        .collect();
    let described: Vec<_> = requests
        .iter()
        .map(|(layer, kind, attrs)| types.describe(layer, kind, attrs))
        .collect();
    let sizes: Vec<_> = HexSize::KEYS
        .iter()
        .map(|key| {
            let size = key.item();
            json!({"id": key, "acrossFlats": size.across_flats, "feet": size.feet})
        })
        .collect();
    Ok(json!({
        "layers": layers,
        "described": described,
        "base": CreatorLayer::base(),
        "hexSizes": sizes,
        "authoring": {
            "groundClasses": ground_classes(&[]),
            "coverClasses": cover_classes(),
            "latentLayers": []
        }
    })
    .to_string())
}
