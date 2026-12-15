//! Spatial consequences of a vector edit. The caller provides indexed feature queries.
pub mod caves;
pub mod change;
pub mod clearance;
pub mod links;
pub mod marks;
pub mod town;
use atlas_map::{Bounds, Geometry, Id, MapDescriptor, MapFeature};
use serde::{Deserialize, Serialize};
use std::io;
pub trait FeatureSource {
    fn all(&self, map: &MapDescriptor, query: FeatureQuery) -> io::Result<Vec<MapFeature>>;
}
fn other(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureQuery {
    pub space_id: Id,
    pub bounds: Option<Bounds>,
    pub geometry: Option<Geometry>,
    pub feature_ids: Option<Vec<Id>>,
    pub layer_ids: Option<Vec<String>>,
    pub type_ids: Option<Vec<String>>,
    pub text: Option<String>,
    pub cursor: Option<Id>,
    /// Bounds meet a feature's footprint as well as its geometry, as hex marks do.
    #[serde(default)]
    pub footprints: bool,
}
/// Published layers whose features a creator edits.
pub fn authorable(map: &MapDescriptor) -> Vec<String> {
    map.layers
        .iter()
        .filter(|layer| atlas_map::authoring::shape_of(&layer.id).is_some())
        .map(|layer| layer.id.clone())
        .collect()
}

/// The map's hex grids: the surface's and, under it, the caves'.
fn hex_layers(map: &MapDescriptor) -> impl Iterator<Item = String> + '_ {
    map.layers
        .iter()
        .filter(|layer| atlas_map::authoring::is_hex_layer(&layer.id))
        .map(|layer| layer.id.clone())
}

pub fn targets(
    source: &dyn FeatureSource,
    map: &MapDescriptor,
    command: &atlas_map::authoring::EditCommand,
) -> io::Result<Vec<MapFeature>> {
    use atlas_map::authoring::EditTargets;
    let query = match command.targets() {
        EditTargets::Nothing => return Ok(Vec::new()),
        // Generated places outside the drawable layers are not edited. Hexes are read so
        // that planning can take their ground or cover class and refuse every other edit.
        EditTargets::Ids(ids) => FeatureQuery {
            feature_ids: Some(ids),
            layer_ids: Some(authorable(map).into_iter().chain(hex_layers(map)).collect()),
            ..Default::default()
        },
        EditTargets::Authorable => FeatureQuery {
            layer_ids: Some(authorable(map)),
            ..Default::default()
        },
        EditTargets::Around(bounds) => return town::around(source, map, bounds),
        EditTargets::Space(space_id) => FeatureQuery {
            space_id,
            ..Default::default()
        },
        EditTargets::Family(family) => FeatureQuery {
            layer_ids: Some(
                map.layers
                    .iter()
                    .filter(|layer| atlas_map::authoring::family(&layer.id) == family)
                    .map(|layer| layer.id.clone())
                    .collect(),
            ),
            ..Default::default()
        },
    };
    source.all(map, query)
}
