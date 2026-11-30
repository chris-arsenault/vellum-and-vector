//! Resolve feature labels and discovery groups while private configuration is available.
mod styles;
use crate::features::records::Attributes;
use atlas_map::{MagicDepiction, MapFeatureType};
use serde::Deserialize;
// hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
use std::{collections::BTreeMap, sync::OnceLock};
pub use styles::{presets, style, Layer};

#[derive(Deserialize)]
struct Vocabulary {
    features: Vec<[String; 5]>,
    // hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
    landmarks: BTreeMap<String, String>,
    /// True sizes of kinds a creator places or draws at their size, keyed `layer:kind`; the
    /// one definition authoring reads from the published feature types.
    #[serde(default)]
    // hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
    sizes: BTreeMap<String, atlas_map::KindSize>,
}
/// The catalogue's true size of a kind in a layer, when it has one.
pub fn true_size(layer: &str, kind: &str) -> Option<atlas_map::KindSize> {
    vocabulary().sizes.get(&format!("{layer}:{kind}")).copied()
}
fn vocabulary() -> &'static Vocabulary {
    static VALUE: OnceLock<Vocabulary> = OnceLock::new();
    VALUE.get_or_init(|| {
        serde_json::from_str(include_str!("catalogue.json")).expect("Static feature vocabulary")
    })
}
/// A system of magic a generator publishes, with the kinds of feature it makes. The fixed
/// vocabulary names every other kind; these are the ones a map's own configuration adds.
#[derive(Clone, Debug)]
pub struct MagicSystem {
    pub id: String,
    pub name: String,
    pub kinds: Vec<MagicKind>,
}
#[derive(Clone, Debug)]
pub struct MagicKind {
    pub id: String,
    pub name: String,
    /// Made where systems meet: listed under Interactions, not under its system.
    pub interaction: bool,
    pub depiction: Option<MagicDepiction>,
}
pub struct Catalogue<'a> {
    // hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
    pub layers: &'a BTreeMap<String, Layer>,
    pub magic: &'a [MagicSystem],
}
fn text(attributes: &Attributes, key: &str) -> Option<String> {
    attributes
        .get(key)
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .map_or_else(|| value.to_string(), String::from)
        })
}
impl Catalogue<'_> {
    pub fn describe(&self, layer: &str, kind: &str, attributes: &Attributes) -> MapFeatureType {
        let (id, path, magic_depiction) = if layer == "magic" && kind != "landmark" {
            self.magic(kind, attributes)
        } else {
            let definition = vocabulary()
                .features
                .iter()
                .find(|d| d[0] == kind && d[1] == layer);
            let mut path = definition.map_or_else(
                || {
                    vec![
                        "Custom".into(),
                        self.layers.get(layer).map_or(layer, |l| &l.name).into(),
                        kind.into(),
                    ]
                },
                |d| vec![d[3].clone(), d[4].clone(), d[2].clone()],
            );
            let subtype = subtype(layer, kind, attributes);
            if !subtype.is_empty() {
                path.push(subtype.clone());
            }
            (
                serde_json::json!([layer, kind, subtype]).to_string(),
                path,
                None,
            )
        };
        MapFeatureType {
            id,
            kind: kind.into(),
            label: path.last().cloned().unwrap_or_default(),
            path,
            magic_depiction,
            count: 0,
            geometries: Vec::new(),
            footprints: false,
            true_size: true_size(layer, kind),
        }
    }
    fn magic(
        &self,
        kind: &str,
        attributes: &Attributes,
    ) -> (String, Vec<String>, Option<MagicDepiction>) {
        let mut parts = kind.split(':');
        let system_id =
            text(attributes, "system").unwrap_or_else(|| parts.next().unwrap_or(kind).into());
        let rule_id = text(attributes, "rule")
            .unwrap_or_else(|| kind.split(':').nth(1).unwrap_or("source").into());
        let system = self.magic.iter().find(|s| s.id == system_id);
        let rule = system.and_then(|s| s.kinds.iter().find(|r| r.id == rule_id));
        let label = if kind == "magicSource" {
            "Authored sources"
        } else {
            rule.map_or(rule_id.as_str(), |r| r.name.as_str())
        };
        let family = if rule.is_some_and(|r| r.interaction) {
            "Interactions"
        } else {
            system.map_or(system_id.as_str(), |s| s.name.as_str())
        };
        (
            serde_json::json!(["magic", system_id, rule_id]).to_string(),
            vec!["Magic".into(), family.into(), label.into()],
            rule.and_then(|r| r.depiction),
        )
    }
    // hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
    pub fn available(&self, layer: &str) -> BTreeMap<String, MapFeatureType> {
        // hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
        let mut types = BTreeMap::new();
        let mut add = |kind: &str, attributes: Attributes| {
            let value = self.describe(layer, kind, &attributes);
            types.insert(value.id.clone(), value);
        };
        for definition in &vocabulary().features {
            if definition[1] == layer && self.layers.contains_key(layer) {
                add(&definition[0], Attributes::new());
            }
        }
        if layer == "magic" {
            for system in self.magic {
                for rule in &system.kinds {
                    add(&format!("{}:{}", system.id, rule.id), Attributes::new());
                }
            }
        }
        types
    }
}
fn subtype(layer: &str, kind: &str, attributes: &Attributes) -> String {
    if kind == "settlement" && layer == "settlements" {
        let role = text(attributes, "settlementRole").unwrap_or_else(|| "settlement".into());
        return match role.as_str() {
            "capital" => "Capitals",
            "regionalCapital" => "Regional capitals",
            "marketTown" => "Market towns",
            "settlement" => "Other settlements",
            _ => &role,
        }
        .into();
    }
    let key = if layer == "ecology" {
        "biome"
    } else if kind == "societyEvent" {
        "eventKind"
    } else if kind == "landmark" {
        "landmarkKind"
    } else {
        return String::new();
    };
    let value = attributes
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if kind == "landmark" {
        vocabulary()
            .landmarks
            .get(value)
            .map_or(value, String::as_str)
            .into()
    } else {
        value.into()
    }
}
