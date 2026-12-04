//! Resolve feature labels and discovery groups while private configuration is available.
mod styles;
use crate::features::records::Attributes;
use atlas_map::{MagicDepiction, MapFeatureType};
use serde::Deserialize;
// hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
use std::{collections::BTreeMap, sync::OnceLock};
pub use styles::{presets, style, Layer};

/// The kinds of feature maps hold: `[kind, layer, label, group]`. A reader finds each
/// under its layer, then its group.
#[derive(Deserialize)]
struct Vocabulary {
    /// The delivered system's kinds: what generated, authored and real-scale maps hold.
    features: Vec<[String; 4]>,
    /// Kinds only the historical generator makes (ADR 0021); never offered to authors.
    historical: Vec<[String; 4]>,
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
fn entry(layer: &str, kind: &str) -> Option<&'static [String; 4]> {
    let v = vocabulary();
    v.features
        .iter()
        .chain(&v.historical)
        .find(|d| d[0] == kind && d[1] == layer)
}
/// Where a kind stands among its layer's kinds: its place in the catalogue.
pub fn rank(layer: &str, kind: &str) -> usize {
    let v = vocabulary();
    v.features
        .iter()
        .chain(&v.historical)
        .filter(|d| d[1] == layer)
        .position(|d| d[0] == kind)
        .unwrap_or(usize::MAX)
}
/// Whether the delivered system holds a kind in a layer: the kinds generated, authored
/// and real-scale maps may hold.
pub fn delivers(layer: &str, kind: &str) -> bool {
    vocabulary()
        .features
        .iter()
        .any(|d| d[0] == kind && d[1] == layer)
}
impl Catalogue<'_> {
    fn layer_name(&self, layer: &str) -> String {
        self.layers.get(layer).map_or(layer, |l| &l.name).into()
    }
    pub fn describe(&self, layer: &str, kind: &str, attributes: &Attributes) -> MapFeatureType {
        // A map that configures its own magic systems names its magic from them; every
        // other map's magic is in the catalogue.
        let configured = !self.magic.is_empty();
        let (id, path, magic_depiction) = if configured && layer == "magic" && kind != "landmark" {
            self.magic(kind, attributes)
        } else {
            let mut path = entry(layer, kind).map_or_else(
                || vec![self.layer_name(layer), "Other".into(), kind.into()],
                |d| vec![self.layer_name(layer), d[3].clone(), d[2].clone()],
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
            vec![self.layer_name("magic"), family.into(), label.into()],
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
        // A layer offers the delivered kinds; the historical generator's own maps list
        // what they hold.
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
    // Settlements are typed by their standing: capitals, cities, towns, camps.
    if kind == "settlement" && layer == "settlements" {
        let Some(role) = text(attributes, "settlementRole") else {
            return String::new();
        };
        return match role.as_str() {
            "capital" => "Capitals",
            "regionalCapital" => "Regional capitals",
            "city" => "Cities",
            "town" => "Towns",
            "marketTown" => "Market towns",
            "village" => "Villages",
            "camp" => "Camps",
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Every delivered kind lives in a delivered layer and a reader finds it under that
    /// layer's name, then its group; no kind of a delivered layer falls to Custom or
    /// Other, and each kind has one home in its layer.
    #[test]
    fn delivered_kinds_sit_under_their_layer() {
        let layers = crate::layers::builtin();
        let catalogue = Catalogue {
            layers: &layers,
            magic: &[],
        };
        let mut seen = std::collections::BTreeSet::new();
        for [kind, layer, label, group] in &vocabulary().features {
            let home = layers
                .get(layer)
                .unwrap_or_else(|| panic!("{layer}/{kind} is in no delivered layer"));
            assert!(seen.insert((layer, kind)), "{layer}/{kind} is listed twice");
            let ty = catalogue.describe(layer, kind, &Attributes::new());
            assert_eq!(ty.path, [home.name.clone(), group.clone(), label.clone()]);
        }
        let other = catalogue.describe("geology", "nothing-of-the-kind", &Attributes::new());
        assert_eq!(
            other.path[..2],
            ["Landforms".to_string(), "Other".to_string()]
        );
    }
    /// A river's plains, mouths and falls are found with its rivers.
    #[test]
    fn rivers_hold_their_own_landforms() {
        for kind in [
            "river",
            "spring",
            "waterfall",
            "floodplain",
            "alluvial-plain",
            "delta",
            "estuary",
        ] {
            assert!(delivers("rivers", kind), "{kind}");
            assert!(!delivers("geology", kind), "{kind}");
        }
    }
    /// Kinds only the historical generator makes are never offered on a new map.
    #[test]
    fn historical_kinds_are_not_offered() {
        let layers = crate::layers::builtin();
        let catalogue = Catalogue {
            layers: &layers,
            magic: &[],
        };
        let offered = catalogue.available("settlements");
        assert!(offered
            .values()
            .all(|t| t.kind != "majorWork" && t.kind != "ward"));
        assert!(!layers.contains_key("sovereignty"));
        assert!(crate::layers::historical_layers().contains_key("sovereignty"));
    }
}
