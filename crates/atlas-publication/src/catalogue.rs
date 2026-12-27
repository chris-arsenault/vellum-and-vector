//! The kinds of feature maps hold and the kinds of landmark, read from the embedded
//! vocabulary, and the feature types a map's layers describe with them.
mod styles;
use crate::{features::records::Attributes, layers::LayerId};
use atlas_catalogue::{Catalogue, CatalogueItem, Entry};
use atlas_map::{KindSize, MagicDepiction, MapFeatureType};
use serde::{Deserialize, Serialize};
// hpc-exempt: named feature classifications and layer presentation metadata, not numerical field storage.
use std::{collections::BTreeMap, sync::LazyLock};
pub use styles::{presets, style, Layer};

/// A kind of feature as the layer it lies in and its kind there.
pub type KindKey = (LayerId, &'static str);

/// How publication composes a feature kind into the map's gazetteer and vector layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PublicationMode {
    /// Kept in its product for downstream processes; not drawn on the map.
    Reference,
    /// Drawn as cartographic geometry without creating a named place.
    Mapped,
    /// Named as a place (or joined into a multi-patch place of `place_class`).
    Named,
    /// Both drawn as its own geometry and joined into a named place of `place_class`.
    MappedAndNamed,
    /// Describes another record rather than standing as its own feature.
    Describes,
}

/// A kind of feature a map holds. A reader finds it under its layer, then its group.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct FeatureKindFacts {
    #[serde(flatten)]
    pub entry: Entry<KindKey>,
    /// The group a reader finds it under within its layer.
    #[serde(deserialize_with = "atlas_catalogue::text")]
    pub group: &'static str,
    /// Only the historical generator makes it (ADR 0021); never offered to authors.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub historical: bool,
    /// Its true size, for a kind a creator places or draws at its size: the one
    /// definition authoring reads from the published feature types.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<KindSize>,
    /// Single-point gazetteer treatment when declared directly on the vocabulary entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication: Option<PublicationMode>,
    /// Place class identifier when `publication` names a place (e.g. `"waterfall"`, `"gorge"`).
    #[serde(
        default,
        rename = "placeClass",
        skip_serializing_if = "str::is_empty",
        deserialize_with = "atlas_catalogue::text"
    )]
    pub place_class: &'static str,
    /// Place naming template containing `{word}` (e.g. `"{word} Falls"`, `"Mount {word}"`).
    #[serde(
        default,
        rename = "namingPattern",
        skip_serializing_if = "str::is_empty",
        deserialize_with = "atlas_catalogue::text"
    )]
    pub naming_pattern: &'static str,
    /// Where it stands among its layer's kinds: its place in the vocabulary.
    #[serde(skip_deserializing)]
    pub rank: usize,
}
impl FeatureKindFacts {
    /// The kind `kind` of the layer `layer`, as a record names them.
    pub fn of(layer: &str, kind: &str) -> Option<&'static Self> {
        let layer = LayerId::of(layer)?;
        FEATURE_KINDS.find(|&(l, k)| (l, k).cmp(&(layer, kind)))
    }
    /// Formats a drawn word using this kind's single-point `naming_pattern`, if declared.
    pub fn format_place_name(&self, word: &str) -> Option<String> {
        (!self.naming_pattern.is_empty()).then(|| self.naming_pattern.replace("{word}", word))
    }
}
impl CatalogueItem for FeatureKindFacts {
    type Key = KindKey;
    fn entry(&self) -> &Entry<KindKey> {
        &self.entry
    }
}
/// A kind of landmark, as a landmark's `landmarkKind` names it.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(bound(deserialize = "'de: 'static"))]
pub struct LandmarkFacts {
    #[serde(flatten)]
    pub entry: Entry<&'static str>,
}
impl CatalogueItem for LandmarkFacts {
    type Key = &'static str;
    fn entry(&self) -> &Entry<&'static str> {
        &self.entry
    }
}
#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'static"))]
struct Vocabulary {
    features: Vec<FeatureKindFacts>,
    landmarks: Vec<LandmarkFacts>,
}
static VOCABULARY: LazyLock<Vocabulary> = LazyLock::new(|| {
    let mut vocabulary: Vocabulary =
        serde_json::from_str(include_str!("catalogue.json")).expect("Static feature vocabulary");
    // hpc-exempt: a count of kinds per named layer while the vocabulary is read.
    let mut placed: BTreeMap<LayerId, usize> = BTreeMap::new();
    for kind in &mut vocabulary.features {
        let next = placed.entry(kind.entry.key.0).or_default();
        kind.rank = *next;
        *next += 1;
    }
    vocabulary.features.sort_by_key(|k| k.entry.key);
    vocabulary.landmarks.sort_by_key(|l| l.entry.key);
    vocabulary
});
pub static FEATURE_KINDS: LazyLock<Catalogue<FeatureKindFacts>> = LazyLock::new(|| Catalogue {
    id: "feature-kind",
    name: "Feature kinds",
    about: "The kinds of feature maps hold, each under its layer and a group within it.",
    items: &LazyLock::force(&VOCABULARY).features,
});
pub static LANDMARKS: LazyLock<Catalogue<LandmarkFacts>> = LazyLock::new(|| Catalogue {
    id: "landmark",
    name: "Landmarks",
    about: "The kinds of great landmark a map names on its own.",
    items: &LazyLock::force(&VOCABULARY).landmarks,
});
/// A system of magic a generator publishes, with the kinds of feature it makes. The fixed
/// vocabulary names every other kind; these are the ones a map's own configuration adds.
#[derive(Clone, Debug, Deserialize)]
pub struct MagicSystem {
    pub id: String,
    pub name: String,
    pub kinds: Vec<MagicKind>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct MagicKind {
    pub id: String,
    pub name: String,
    /// Made where systems meet: listed under Interactions, not under its system.
    pub interaction: bool,
    pub depiction: Option<MagicDepiction>,
}
/// The feature types a map's layers and magic systems describe.
pub struct FeatureTypes<'a> {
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
impl FeatureTypes<'_> {
    fn layer_name(&self, layer: &str) -> String {
        self.layers.get(layer).map_or(layer, |l| &l.name).into()
    }
    pub fn describe(&self, layer: &str, kind: &str, attributes: &Attributes) -> MapFeatureType {
        // A map that configures its own magic systems names its magic from them; every
        // other map's magic is in the catalogue.
        let configured = !self.magic.is_empty();
        let known = FeatureKindFacts::of(layer, kind);
        let (id, path, magic_depiction) = if configured && layer == "magic" && kind != "landmark" {
            self.magic(kind, attributes)
        } else {
            let mut path = known.map_or_else(
                || vec![self.layer_name(layer), "Other".into(), kind.into()],
                |k| vec![self.layer_name(layer), k.group.into(), k.entry.name.into()],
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
            true_size: known.and_then(|k| k.size),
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
        if let Some(id) = LayerId::of(layer).filter(|_| self.layers.contains_key(layer)) {
            for kind in FEATURE_KINDS.iter() {
                if kind.entry.key.0 == id && !kind.historical {
                    add(kind.entry.key.1, Attributes::new());
                }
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
    // Settlements are typed by their standing: capitals, metropolises, cities, towns, outposts, camps.
    if kind == "settlement" && layer == "settlements" {
        let Some(role) = text(attributes, "settlementRole").or_else(|| text(attributes, "tier"))
        else {
            return String::new();
        };
        return match role.as_str() {
            "capital" => "Capitals",
            "regionalCapital" => "Regional capitals",
            "metropolis" => "Metropolises",
            "city" => "Cities",
            "town" => "Towns",
            "marketTown" => "Market towns",
            "village" => "Villages",
            "outpost" => "Outposts",
            "camp" => "Camps",
            "settlement" => "Other settlements",
            _ => &role,
        }
        .into();
    }
    if kind == "realm" && layer == "realms" {
        let Some(form) = text(attributes, "form") else {
            return String::new();
        };
        return match form.as_str() {
            "imperial-bureaucracy" => "Imperial bureaucracies",
            "feudal-kingdom" => "Feudal kingdoms",
            "merchant-league" => "Merchant leagues",
            "theocratic-domain" => "Theocratic domains",
            "city-state" => "City-states",
            "steppe-confederacy" => "Steppe confederacies",
            "frontier-march" => "Frontier marches",
            _ => &form,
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
        LANDMARKS
            .find(|key| key.cmp(&value))
            .map_or(value, |landmark| landmark.name())
            .into()
    } else {
        value.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_catalogue::Closed;

    /// Every delivered kind lives in a delivered layer and a reader finds it under that
    /// layer's name, then its group; no kind of a delivered layer falls to Custom or
    /// Other, and each kind has one home in its layer.
    #[test]
    fn delivered_kinds_sit_under_their_layer() {
        assert_eq!(FEATURE_KINDS.check(), Ok(()));
        assert_eq!(LANDMARKS.check(), Ok(()));
        let layers = crate::layers::builtin();
        let types = FeatureTypes {
            layers: &layers,
            magic: &[],
        };
        for kind in FEATURE_KINDS.iter().filter(|k| !k.historical) {
            let (layer, name) = (kind.entry.key.0.item().id(), kind.entry.key.1);
            let home = layers
                .get(&layer)
                .unwrap_or_else(|| panic!("{layer}/{name} is in no delivered layer"));
            let ty = types.describe(&layer, name, &Attributes::new());
            assert_eq!(
                ty.path,
                [home.name.clone(), kind.group.into(), kind.entry.name.into()]
            );
        }
        let other = types.describe("geology", "nothing-of-the-kind", &Attributes::new());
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
            "channel-surface",
            "spring",
            "waterfall",
            "cataract",
            "rapids",
            "delta",
            "estuary",
        ] {
            let delivered =
                |layer| FeatureKindFacts::of(layer, kind).is_some_and(|k| !k.historical);
            assert!(delivered("rivers"), "{kind}");
            assert!(!delivered("geology"), "{kind}");
        }
        for (layer, retired) in [
            ("landmasses", "shore-bar"),
            ("landmasses", "raised-shore"),
            ("geology", "glacial-trough"),
            ("geology", "till-plain"),
            ("geology", "outwash-plain"),
            ("geology", "scoured-lowland"),
            ("rivers", "stream"),
            ("rivers", "distributary"),
            ("rivers", "floodplain"),
            ("rivers", "alluvial-plain"),
            ("rivers", "alluvial-fan"),
            ("rivers", "riverMouth"),
            ("rivers", "drowned-valley"),
            ("lakes", "pool"),
            ("lakes", "lake-flat"),
            ("lakes", "pluvial-lake-bed"),
            ("lakes", "old-shoreline"),
            ("ice", "snowfield"),
            ("ice", "relict-icefield"),
            ("ice", "preserved-ice"),
            ("ice", "thawed-ground"),
            ("ice", "sea-ice"),
            ("geology", "baked-rock"),
            ("geology", "weakened-rock"),
            ("geology", "root-binding"),
            ("geology", "brine-crust"),
            ("magic", "warm-river"),
            ("magic", "ember-spring"),
            ("magic", "frost-hollow"),
            ("magic", "brine-seep-spring"),
            ("magic", "ward-interior"),
            ("magic", "ward-rim"),
            ("magic", "ward-edge"),
            ("magic", "cracked-rim"),
            ("magic", "steam-shore"),
            ("natural-regions", "plain"),
            ("soils", "soil-landscape"),
            ("soils", "black-earth"),
            ("hazards", "volcanic"),
            ("hazards", "flood"),
            ("biomes", "swamp"),
            ("biomes", "marsh"),
            ("biomes", "ember-grove"),
            ("biomes", "deepwood"),
            ("biomes", "forest-region"),
            ("wildlife", "territory"),
            ("wildlife", "grove"),
            ("wildlife", "danger"),
            ("resources", "quarry"),
            ("resources", "clay"),
            ("resources", "gravel"),
            ("resources", "geothermal"),
            ("roads", "footpath"),
            ("roads", "track"),
            ("roads", "door-passage"),
            ("roads", "ferry-crossing"),
            ("landmarks", "ferry-landing"),
            ("landmarks", "market-hall"),
            ("landmarks", "forge-hall"),
            ("landmarks", "ice-archive"),
            ("landmarks", "sounding-station"),
            ("landmarks", "oath-court"),
            ("landmarks", "healing-spring"),
            ("landmarks", "door-house"),
            ("landmarks", "palace"),
            ("landmarks", "observatory"),
            ("landmarks", "sanctuary"),
            ("landmarks", "burial-ground"),
            ("plots", "fields"),
            ("plots", "irrigated-fields"),
            ("plots", "terraced-fields"),
            ("plots", "orchards"),
            ("plots", "grazing"),
            ("plots", "foraging-grounds"),
            ("cultures", "cultural-heartland"),
            ("cultures", "cultural-range"),
            ("cultures", "regional-tradition"),
            ("cultures", "language-branch"),
            ("cultures", "common-tongue"),
        ] {
            assert!(
                FeatureKindFacts::of(layer, retired).is_none(),
                "{layer}/{retired} must not be in active vocabulary"
            );
        }
        assert!(FeatureKindFacts::of("roads", "causeway").is_some_and(|k| !k.historical));
        assert!(FeatureKindFacts::of("rivers", "steep-reach").is_none());
        assert!(FeatureKindFacts::of("rivers", "cataract-step").is_none());
        for retired in [
            "fault-block-range",
            "fold-belt",
            "ridge",
            "inselberg",
            "ledge",
            "cuesta",
            "cliff",
            "structural-dome",
            "basin",
            "valley",
            "lava-plateau",
            "dome",
            "transform",
            "rift-floor",
        ] {
            assert!(
                FeatureKindFacts::of("geology", retired).is_none(),
                "geology/{retired} must not be in active vocabulary"
            );
        }
        let falls = FeatureKindFacts::of("rivers", "waterfall").unwrap();
        assert_eq!(falls.publication, Some(PublicationMode::Named));
        assert_eq!(falls.place_class, "waterfall");
        assert_eq!(
            falls.format_place_name("Southmere").as_deref(),
            Some("Southmere Falls")
        );
        let rapids = FeatureKindFacts::of("rivers", "rapids").unwrap();
        assert_eq!(rapids.publication, Some(PublicationMode::Mapped));
    }
    /// Kinds only the historical generator makes are never offered on a new map.
    #[test]
    fn historical_kinds_are_not_offered() {
        let layers = crate::layers::builtin();
        let types = FeatureTypes {
            layers: &layers,
            magic: &[],
        };
        let offered = types.available("settlements");
        assert!(offered
            .values()
            .all(|t| t.kind != "majorWork" && t.kind != "ward"));
        assert!(!layers.contains_key("sovereignty"));
        assert!(LayerId::Sovereignty.item().historical);
    }
    /// A layer's kinds keep the order the vocabulary lists them in, its sizes are on the
    /// kinds they measure, and a landmark is shown by its name.
    #[test]
    fn kinds_keep_their_listed_order_and_their_sizes() {
        let rank = |layer, kind| FeatureKindFacts::of(layer, kind).map(|k| k.rank);
        assert_eq!(rank("landmasses", "landmass"), Some(0));
        assert_eq!(rank("landmasses", "coastline"), Some(1));
        assert!(rank("geology", "peak") > rank("geology", "seamount"));
        assert!(FeatureKindFacts::of("objects", "tree").is_some_and(|k| k.size.is_some()));
        assert_eq!(
            FEATURE_KINDS.iter().filter(|k| k.size.is_some()).count(),
            21
        );
        let mut attributes = Attributes::new();
        attributes.insert("landmarkKind".into(), "falls".into());
        assert_eq!(subtype("magic", "landmark", &attributes), "Great falls");
    }
    /// Copperhead M1-M3 kinds sit in the active vocabulary and settlements/realms subtype cleanly.
    #[test]
    fn copperhead_social_kinds_and_subtypes_are_registered() {
        for (layer, kind) in [
            ("roads", "veil-crossing"),
            ("cultures", "cultural-origin"),
            ("cultures", "faith-seat"),
            ("realms", "realm"),
        ] {
            assert!(
                FeatureKindFacts::of(layer, kind).is_some_and(|k| !k.historical),
                "{layer}/{kind} must be active"
            );
        }
        for (role, label) in [
            ("metropolis", "Metropolises"),
            ("outpost", "Outposts"),
            ("capital", "Capitals"),
        ] {
            let mut attrs = Attributes::new();
            attrs.insert("settlementRole".into(), role.into());
            assert_eq!(subtype("settlements", "settlement", &attrs), label);
        }
        let mut tier_only = Attributes::new();
        tier_only.insert("tier".into(), "metropolis".into());
        assert_eq!(
            subtype("settlements", "settlement", &tier_only),
            "Metropolises"
        );
        let mut realm_attrs = Attributes::new();
        realm_attrs.insert("form".into(), "merchant-league".into());
        assert_eq!(subtype("realms", "realm", &realm_attrs), "Merchant leagues");
        assert_eq!(subtype("realms", "realm", &Attributes::new()), "");
    }
}
