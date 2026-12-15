//! The authored layer vocabulary shared by atlas hosts.
use crate::{
    catalogue::{presets, style, FeatureKindFacts, FeatureTypes, Layer},
    layers::{self, LayerId},
    Profile,
};
use atlas_catalogue::Closed;
use atlas_map::{
    authoring::{shape_of, Shape},
    GeometryType, LayerCatalog, MapProperty, PropertyType,
};
use std::collections::BTreeMap;

/// The layers a new map offers: the delivered system's vector layers for its profile.
pub fn vocabulary(profile: Profile) -> BTreeMap<String, Layer> {
    let mut all = layers::builtin();
    all.retain(|id, layer| {
        layer.profiles.contains(&profile)
            && layer.vector()
            && !LayerId::of(id).is_some_and(|l| l.item().underground)
            && id != "hexes"
    });
    all
}
/// The shape a new feature of a kind is drawn as, which the editor offers first.
fn suggested(layer: &str, kind: &str) -> Vec<GeometryType> {
    match shape_of(layer) {
        Some(Shape::Line) => return vec![GeometryType::LineString],
        Some(Shape::Area) => return vec![GeometryType::Polygon],
        None => {}
    }
    match (layer, kind) {
        ("geology", "range" | "gorge" | "escarpment" | "strait" | "fjord" | "pass") => {
            vec![GeometryType::LineString]
        }
        ("geology", "plateau" | "hill" | "mesa" | "bay" | "moraine" | "caldera" | "crater") => {
            vec![GeometryType::Polygon]
        }
        _ => vec![GeometryType::Point],
    }
}
pub fn catalogue_of(layer: &Layer, all: &BTreeMap<String, Layer>) -> LayerCatalog {
    let types = FeatureTypes {
        layers: all,
        magic: &[],
    };
    let mut feature_types: Vec<_> = types.available(&layer.id).into_values().collect();
    for kind in &mut feature_types {
        kind.geometries = suggested(&layer.id, &kind.kind);
    }
    feature_types.sort_by_key(|kind| {
        FeatureKindFacts::of(&layer.id, &kind.kind).map_or(usize::MAX, |k| k.rank)
    });
    let mut properties = BTreeMap::new();
    for key in ["name", "kind"] {
        properties.insert(
            key.into(),
            MapProperty {
                kind: PropertyType::String,
            },
        );
    }
    let mut default_style = style(layer);
    default_style.visible = true;
    LayerCatalog {
        path: vec![layer.name.clone()],
        common: true,
        feature_types,
        default_style: Some(default_style),
        presets: presets(layer),
        properties,
        examples: Vec::new(),
        geometries: Vec::new(),
    }
}
