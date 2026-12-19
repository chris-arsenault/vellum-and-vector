//! A catalogue and its typed inputs cross the Python boundary together.
//! One registration drives both discovery and weight evaluation. The tables here describe
//! maps, places and materials for every host.
use atlas_catalogue::{schema_of, Catalogue, CatalogueItem, Inputs, Weighed};
use atlas_map::town::{BUILDING_FUNCTIONS, SIZES, STREET_CLASSES, USES};
use atlas_materials::{OpenCrafts, COMMODITIES, CRAFTS, DEPOSITS, SETTINGS, SOIL_KINDS};
use atlas_publication::{
    catalogue::{FEATURE_KINDS, LANDMARKS},
    layers::{LAYERS, VIEW_PRESETS},
    HEX_SIZES, PROFILES,
};
use pyo3::{exceptions::PyValueError, prelude::*};
use schemars::JsonSchema;
use serde_json::{json, Value};

pub type Weights = Vec<(String, f64, f64)>;

pub struct Binding {
    pub id: &'static str,
    pub describe: fn() -> Result<Value, String>,
    pub weigh: fn(&str, &str) -> Result<Weights, String>,
}

pub fn describe<I: CatalogueItem>(
    table: &Catalogue<I>,
    group: &str,
    inputs: Vec<Value>,
) -> Result<Value, String> {
    table.check()?;
    Ok(json!({
        "id": table.id, "name": table.name, "about": table.about, "group": group,
        "key": I::Key::schema_name(), "keySchema": schema_of::<I::Key>(),
        "schema": schema_of::<I>(), "weighedBy": inputs,
        "items": table.iter().map(|item| json!({"id": item.id(), "facts": item})).collect::<Vec<_>>(),
    }))
}

pub fn inputs<T: Inputs>() -> Result<Value, String> {
    let schema = schema_of::<T>();
    let positional = atlas_catalogue::positional_numbers(&schema);
    if !positional.is_empty() {
        return Err(format!(
            "{} has positional inputs {positional:?}",
            T::schema_name()
        ));
    }
    Ok(json!({"id": T::schema_name(), "schema": schema, "typical": T::typical()}))
}

pub fn weigh<T: Inputs, I: Weighed<T>>(
    table: &Catalogue<I>,
    values: &str,
) -> Result<Weights, String> {
    let inputs: T = serde_json::from_str(values).map_err(|e| e.to_string())?;
    Ok(table
        .distribution(&inputs)
        .map(|(item, weight, share)| (item.id(), weight, share))
        .collect())
}

macro_rules! bind {
    ($group:literal, $table:path $(, $input:ty)*) => {
        $crate::catalogues::Binding {
            id: $table.id,
            describe: || $crate::catalogues::describe(&$table, $group, vec![$($crate::catalogues::inputs::<$input>()?),*]),
            weigh: |name, _values| {
                $(if name == <$input as schemars::JsonSchema>::schema_name() {
                    return $crate::catalogues::weigh::<$input, _>(&$table, _values);
                })*
                Err(format!("{} is not weighed by {name}", $table.id))
            },
        }
    };
}
pub(crate) use bind;

pub fn shared() -> Vec<Binding> {
    vec![
        bind!("ground", DEPOSITS),
        bind!("ground", SOIL_KINDS),
        bind!("ground", SETTINGS),
        bind!("ground", COMMODITIES),
        bind!("ground", CRAFTS, OpenCrafts),
        bind!("towns", SIZES),
        bind!("towns", STREET_CLASSES),
        bind!("towns", USES),
        bind!("towns", BUILDING_FUNCTIONS),
        bind!("maps", PROFILES),
        bind!("maps", HEX_SIZES),
        bind!("maps", LAYERS),
        bind!("maps", VIEW_PRESETS),
        bind!("maps", FEATURE_KINDS),
        bind!("maps", LANDMARKS),
        bind!("maps", atlas_names::CULTURES),
    ]
}

pub fn items(py: Python<'_>, registry: &[Binding]) -> PyResult<String> {
    py.detach(|| {
        let rows = registry
            .iter()
            .map(|entry| (entry.describe)())
            .collect::<Result<Vec<_>, _>>()
            .map_err(PyValueError::new_err)?;
        serde_json::to_string(&rows).map_err(|e| PyValueError::new_err(e.to_string()))
    })
}

pub fn weights(
    py: Python<'_>,
    registry: &[Binding],
    catalogue: &str,
    inputs: &str,
    values: &str,
) -> PyResult<Weights> {
    py.detach(|| {
        let entry = registry
            .iter()
            .find(|entry| entry.id == catalogue)
            .ok_or_else(|| {
                PyValueError::new_err(format!("{catalogue} is not weighed by {inputs}"))
            })?;
        (entry.weigh)(inputs, values).map_err(PyValueError::new_err)
    })
}
