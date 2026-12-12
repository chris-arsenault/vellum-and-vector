use crate::{
    layers::{LayerFacts, LayerId, Shown, VIEW_PRESETS},
    Profile,
};
use atlas_catalogue::{CatalogueItem, Closed};
use atlas_map::MapVectorStyle;
use serde::{Deserialize, Serialize};
use serde_json::Value;
// hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub family: String,
    pub color: String,
    pub representation: String,
    pub representations: Option<Vec<String>>,
    pub profiles: Vec<Profile>,
    pub generator: Option<String>,
    pub facts: Option<Vec<String>>,
    // hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
    pub schema: BTreeMap<String, Value>,
}
impl Layer {
    pub fn vector(&self) -> bool {
        self.representations.as_ref().map_or_else(
            || matches!(self.representation.as_str(), "vector" | "network"),
            |values| {
                values
                    .iter()
                    .any(|value| matches!(value.as_str(), "vector" | "network"))
            },
        )
    }
}
/// A map layer's vocabulary item, where the vocabulary declares it.
fn declared(layer: &Layer) -> Option<&'static LayerFacts> {
    LayerId::of(&layer.id).map(Closed::item)
}
pub fn style(layer: &Layer) -> MapVectorStyle {
    let declared = declared(layer);
    MapVectorStyle {
        visible: false,
        opacity: if layer.family == "political" {
            0.4
        } else {
            0.85
        },
        color: declared
            .and_then(|l| l.stroke)
            .unwrap_or(&layer.color)
            .into(),
        labels: declared.is_some_and(|l| l.labels),
        min_scale: 0.0,
        // hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
        types: BTreeMap::new(),
        // hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
        groups: BTreeMap::new(),
        symbols: None,
        filter: None,
    }
}
/// The views a map layer is shown in.
pub fn presets(layer: &Layer) -> Vec<String> {
    let shown = declared(layer).map_or(Shown::ByFamily, |l| l.shown);
    VIEW_PRESETS
        .iter()
        .filter(|view| match shown {
            Shown::ByFamily => view.families.contains(&layer.family.as_str()),
            Shown::Only(only) => view.entry.key == only,
            Shown::Never => false,
        })
        .map(CatalogueItem::id)
        .collect()
}
