//! Domain layer vocabulary shared by new maps and generation publication. A layer is a
//! subject a reader turns on and styles as one, and its order in the catalogue is the
//! order readers meet the subjects in.
use super::catalogue::Layer;
use crate::Profile;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
// hpc-exempt: GIS layer declarations keyed by identity, never numerical cell storage.
use std::collections::BTreeMap;

/// A layer of the atlas's vocabulary.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum LayerId {
    Landmasses,
    Geology,
    Rivers,
    Lakes,
    Ice,
    Oceans,
    Climate,
    #[serde(rename = "natural-regions")]
    NaturalRegions,
    Biomes,
    Soils,
    Wildlife,
    Resources,
    Hazards,
    Magic,
    Settlements,
    Roads,
    Landmarks,
    Buildings,
    Plots,
    Structures,
    Realms,
    Cultures,
    Objects,
    Hexes,
    Caves,
    CaveEntrances,
    CaveHexes,
    CaveWalls,
    Elevation,
    Ecology,
    Faults,
    Ruins,
    Waterworks,
    TransportSites,
    LandUse,
    MagicPractices,
    Institutions,
    HistoricalEvents,
    Sovereignty,
    Administration,
    Claims,
    Control,
    Languages,
    Religions,
    Pois,
}
impl LayerId {
    /// The layer a map layer id names, with or without its `vector:` source prefix.
    pub fn of(layer_id: &str) -> Option<Self> {
        Self::from_id(layer_id.strip_prefix("vector:").unwrap_or(layer_id))
    }
}

/// A view a reader picks, which turns on the layers of some subject families.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum ViewPreset {
    Physical,
    Political,
    Cultural,
    Magical,
    Infrastructure,
}
#[derive(Serialize, JsonSchema)]
pub struct ViewPresetFacts {
    #[serde(flatten)]
    pub entry: Entry<ViewPreset>,
    /// The subject families whose layers the view shows.
    pub families: &'static [&'static str],
}
/// The views a layer is shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Shown {
    /// Every view that shows its subject family.
    ByFamily,
    /// That view only.
    Only(ViewPreset),
    /// No view; a reader turns it on.
    Never,
}

#[derive(Serialize, JsonSchema)]
pub struct LayerFacts {
    #[serde(flatten)]
    pub entry: Entry<LayerId>,
    /// The subject family a view turns on: physical, water, magic, transport, built,
    /// political, cultural, custom.
    pub family: &'static str,
    pub representation: &'static str,
    pub color: &'static str,
    /// The colour its features are drawn in, where it is not its swatch colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<&'static str>,
    /// The generator subject the layer belongs to, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generator: Option<&'static str>,
    /// Only the historical generator's maps hold it (ADR 0021).
    pub historical: bool,
    /// It exists only where things are their real size (ADR 0016), or on a city and the
    /// maps within it.
    pub local_only: bool,
    /// Published in the ground map's underground space rather than on its surface.
    pub underground: bool,
    /// It holds named places and shows their names.
    pub labels: bool,
    /// The facts it shows; none listed means the fact of its own id.
    pub facts: &'static [&'static str],
    pub shown: Shown,
}
impl LayerFacts {
    /// A layer as a new map declares it.
    pub fn layer(&self) -> Layer {
        let id = self.id();
        let mut representations = vec![self.representation.into()];
        if self.representation != "vector" {
            representations.push("vector".into());
        }
        let facts = if self.facts.is_empty() {
            vec![id.clone()]
        } else {
            self.facts.iter().map(|s| (*s).into()).collect()
        };
        Layer {
            id,
            name: self.entry.name.into(),
            family: self.family.into(),
            color: self.color.into(),
            representation: self.representation.into(),
            representations: Some(representations),
            profiles: if self.local_only {
                vec![Profile::Local, Profile::Site, Profile::Interior]
            } else {
                Profile::KEYS.to_vec()
            },
            generator: self.generator.map(String::from),
            facts: Some(facts),
            // hpc-exempt: named GIS attribute declarations for this layer.
            schema: BTreeMap::new(),
        }
    }
}

/// The delivered system's layers.
// hpc-exempt: the map layer catalogue is sparse metadata keyed by layer identity.
pub fn builtin() -> BTreeMap<String, Layer> {
    LAYERS
        .iter()
        .filter(|l| !l.historical)
        .map(|l| (l.id(), l.layer()))
        .collect()
}

impl CatalogueItem for ViewPresetFacts {
    type Key = ViewPreset;
    fn entry(&self) -> &Entry<ViewPreset> {
        &self.entry
    }
}
impl CatalogueKey for ViewPreset {
    type Item = ViewPresetFacts;
    fn catalogue() -> &'static Catalogue<ViewPresetFacts> {
        &VIEW_PRESETS
    }
}
impl Closed for ViewPreset {
    const KEYS: &'static [Self] = &[
        Self::Physical,
        Self::Political,
        Self::Cultural,
        Self::Magical,
        Self::Infrastructure,
    ];
    fn ordinal(self) -> usize {
        self as usize
    }
}
const fn view(
    key: ViewPreset,
    name: &'static str,
    families: &'static [&'static str],
) -> ViewPresetFacts {
    ViewPresetFacts {
        entry: Entry::new(key, name),
        families,
    }
}
pub static VIEW_PRESETS: Catalogue<ViewPresetFacts> = Catalogue {
    id: "view-preset",
    name: "Views",
    about: "The views a reader picks, each turning on the layers of some subject families.",
    items: &[
        view(
            ViewPreset::Physical,
            "Physical",
            &["physical", "water", "magic", "transport", "built", "custom"],
        ),
        view(
            ViewPreset::Political,
            "Political",
            &["physical", "water", "political", "built"],
        ),
        view(
            ViewPreset::Cultural,
            "Cultural",
            &["physical", "water", "cultural", "built"],
        ),
        view(
            ViewPreset::Magical,
            "Magical",
            &["physical", "water", "magic"],
        ),
        view(
            ViewPreset::Infrastructure,
            "Infrastructure",
            &["physical", "water", "magic", "transport", "built", "custom"],
        ),
    ],
};

impl CatalogueItem for LayerFacts {
    type Key = LayerId;
    fn entry(&self) -> &Entry<LayerId> {
        &self.entry
    }
}
impl CatalogueKey for LayerId {
    type Item = LayerFacts;
    fn catalogue() -> &'static Catalogue<LayerFacts> {
        &LAYERS
    }
}
impl Closed for LayerId {
    const KEYS: &'static [Self] = &[
        Self::Landmasses,
        Self::Geology,
        Self::Rivers,
        Self::Lakes,
        Self::Ice,
        Self::Oceans,
        Self::Climate,
        Self::NaturalRegions,
        Self::Biomes,
        Self::Soils,
        Self::Wildlife,
        Self::Resources,
        Self::Hazards,
        Self::Magic,
        Self::Settlements,
        Self::Roads,
        Self::Landmarks,
        Self::Buildings,
        Self::Plots,
        Self::Structures,
        Self::Realms,
        Self::Cultures,
        Self::Objects,
        Self::Hexes,
        Self::Caves,
        Self::CaveEntrances,
        Self::CaveHexes,
        Self::CaveWalls,
        Self::Elevation,
        Self::Ecology,
        Self::Faults,
        Self::Ruins,
        Self::Waterworks,
        Self::TransportSites,
        Self::LandUse,
        Self::MagicPractices,
        Self::Institutions,
        Self::HistoricalEvents,
        Self::Sovereignty,
        Self::Administration,
        Self::Claims,
        Self::Control,
        Self::Languages,
        Self::Religions,
        Self::Pois,
    ];
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// A delivered layer of a subject family, shown in its family's views, without labels.
const fn layer(
    key: LayerId,
    name: &'static str,
    family: &'static str,
    representation: &'static str,
    color: &'static str,
    generator: Option<&'static str>,
) -> LayerFacts {
    LayerFacts {
        entry: Entry::new(key, name),
        family,
        representation,
        color,
        stroke: None,
        generator,
        historical: false,
        local_only: false,
        underground: false,
        labels: false,
        facts: &[],
        shown: Shown::ByFamily,
    }
}
impl LayerFacts {
    const fn historical(self) -> Self {
        Self {
            historical: true,
            ..self
        }
    }
    const fn local_only(self) -> Self {
        Self {
            local_only: true,
            ..self
        }
    }
    const fn underground(self) -> Self {
        Self {
            underground: true,
            ..self
        }
    }
    const fn labelled(self) -> Self {
        Self {
            labels: true,
            ..self
        }
    }
    const fn stroke(self, stroke: &'static str) -> Self {
        Self {
            stroke: Some(stroke),
            ..self
        }
    }
    const fn facts(self, facts: &'static [&'static str]) -> Self {
        Self { facts, ..self }
    }
    const fn shown(self, shown: Shown) -> Self {
        Self { shown, ..self }
    }
}

const PHYSICAL: Option<&str> = Some("physical");
const MAGIC: Option<&str> = Some("magic");
const BUILT: Option<&str> = Some("built");
const POLITICAL: Option<&str> = Some("political");
const CULTURAL: Option<&str> = Some("cultural");
use LayerId as L;
pub static LAYERS: Catalogue<LayerFacts> = Catalogue {
    id: "layer",
    name: "Layers",
    about: "The subjects a map's features are published under, in the order readers meet \
            them.",
    items: &[
        layer(
            L::Landmasses,
            "Land and coasts",
            "physical",
            "vector",
            "#c8b88a",
            PHYSICAL,
        )
        .labelled(),
        layer(
            L::Geology,
            "Landforms",
            "physical",
            "field",
            "#998477",
            PHYSICAL,
        )
        .labelled()
        .stroke("#9b8c70")
        .facts(&[
            "geology",
            "hardness",
            "FractureConductance",
            "lithology",
            "uplift",
        ]),
        layer(L::Rivers, "Rivers", "water", "network", "#71c4de", PHYSICAL)
            .labelled()
            .stroke("#397d99")
            .facts(&["rivers", "FlowAccumulation"]),
        layer(L::Lakes, "Lakes", "water", "vector", "#67aabe", PHYSICAL)
            .labelled()
            .stroke("#83b6c5"),
        layer(L::Ice, "Ice", "water", "vector", "#d6eaf0", PHYSICAL).labelled(),
        layer(
            L::Oceans,
            "Oceans and seas",
            "water",
            "vector",
            "#397d99",
            PHYSICAL,
        )
        .labelled(),
        layer(L::Climate, "Climate", "water", "field", "#80a89b", PHYSICAL)
            .labelled()
            .facts(&[
                "climate",
                "Temperature",
                "Precipitation",
                "Moisture",
                "WindX",
                "WindY",
                "WindSpeed",
            ]),
        layer(
            L::NaturalRegions,
            "Natural regions",
            "physical",
            "vector",
            "#9a9078",
            PHYSICAL,
        )
        .historical(),
        layer(
            L::Biomes,
            "Biomes",
            "physical",
            "vector",
            "#588860",
            PHYSICAL,
        )
        .labelled(),
        layer(L::Soils, "Soils", "physical", "vector", "#8c6d46", PHYSICAL)
            .historical()
            .labelled(),
        layer(
            L::Wildlife,
            "Wildlife",
            "physical",
            "vector",
            "#8a7a3c",
            PHYSICAL,
        )
        .labelled(),
        layer(
            L::Resources,
            "Resources",
            "physical",
            "vector",
            "#a8743a",
            PHYSICAL,
        ),
        layer(
            L::Hazards,
            "Hazards",
            "physical",
            "vector",
            "#b8483a",
            PHYSICAL,
        )
        .historical(),
        layer(L::Magic, "Magic", "magic", "field", "#c199ee", MAGIC).labelled(),
        layer(
            L::Settlements,
            "Settlements",
            "built",
            "vector",
            "#f2dab0",
            BUILT,
        )
        .labelled(),
        layer(L::Roads, "Routes", "transport", "network", "#d9b779", BUILT).stroke("#ac8553"),
        layer(
            L::Landmarks,
            "Landmarks",
            "built",
            "vector",
            "#be9562",
            BUILT,
        )
        .labelled(),
        layer(
            L::Buildings,
            "Buildings",
            "built",
            "vector",
            "#d7b98f",
            BUILT,
        )
        .local_only(),
        layer(
            L::Plots,
            "Plots and land use",
            "built",
            "vector",
            "#c8c27a",
            BUILT,
        ),
        layer(
            L::Structures,
            "Structures",
            "built",
            "vector",
            "#d7b98f",
            BUILT,
        )
        .local_only(),
        layer(
            L::Realms,
            "Realms",
            "political",
            "vector",
            "#d49f79",
            POLITICAL,
        )
        .labelled(),
        layer(
            L::Cultures,
            "Peoples",
            "cultural",
            "field",
            "#87b7a0",
            CULTURAL,
        )
        .labelled(),
        layer(
            L::Objects,
            "Objects and clutter",
            "physical",
            "vector",
            "#8f7f6a",
            None,
        )
        .local_only(),
        layer(L::Hexes, "Hex grid", "custom", "vector", "#5b5b5b", None).local_only(),
        layer(
            L::Caves,
            "Caves and passages",
            "physical",
            "vector",
            "#7a6a58",
            None,
        )
        .local_only()
        .underground(),
        layer(
            L::CaveEntrances,
            "Cave entrances",
            "physical",
            "vector",
            "#3b2f25",
            None,
        )
        .local_only(),
        layer(
            L::CaveHexes,
            "Cave hex grid",
            "custom",
            "vector",
            "#5b5b5b",
            None,
        )
        .local_only()
        .underground(),
        layer(
            L::CaveWalls,
            "Cave walls",
            "physical",
            "vector",
            "#4a3c30",
            None,
        )
        .local_only()
        .underground(),
        layer(
            L::Elevation,
            "Elevation",
            "physical",
            "field",
            "#aaa183",
            PHYSICAL,
        )
        .historical()
        .facts(&["Elevation", "relief"]),
        layer(
            L::Ecology,
            "Biomes and life",
            "physical",
            "field",
            "#588860",
            PHYSICAL,
        )
        .historical()
        .facts(&[
            "ecology",
            "BiomeCodes",
            "TreeCover",
            "GrassCover",
            "WetlandCover",
            "Productivity",
            "Herbivores",
            "Predators",
            "AquaticFauna",
        ]),
        layer(
            L::Faults,
            "Fault traces",
            "physical",
            "vector",
            "#998477",
            PHYSICAL,
        )
        .historical()
        .shown(Shown::Never),
        layer(
            L::Ruins,
            "Ruins and abandoned settlements",
            "built",
            "vector",
            "#8e806a",
            BUILT,
        )
        .historical()
        .shown(Shown::Never),
        layer(
            L::Waterworks,
            "Dams and irrigation",
            "built",
            "vector",
            "#438f9e",
            BUILT,
        )
        .historical()
        .shown(Shown::Only(ViewPreset::Infrastructure)),
        layer(
            L::TransportSites,
            "Harbors and mountain passes",
            "transport",
            "vector",
            "#ac8553",
            BUILT,
        )
        .historical()
        .shown(Shown::Only(ViewPreset::Infrastructure)),
        layer(
            L::LandUse,
            "Clearance, hunting and conservation",
            "built",
            "vector",
            "#718d51",
            BUILT,
        )
        .historical()
        .shown(Shown::Only(ViewPreset::Infrastructure)),
        layer(
            L::MagicPractices,
            "Magical practice sites",
            "built",
            "vector",
            "#9b76b5",
            BUILT,
        )
        .historical()
        .shown(Shown::Only(ViewPreset::Magical)),
        layer(
            L::Institutions,
            "Institutions",
            "cultural",
            "vector",
            "#be9562",
            CULTURAL,
        )
        .historical()
        .shown(Shown::Only(ViewPreset::Cultural)),
        layer(
            L::HistoricalEvents,
            "Societal events and disasters",
            "built",
            "vector",
            "#b56e60",
            BUILT,
        )
        .historical()
        .shown(Shown::Never),
        layer(
            L::Sovereignty,
            "Sovereignty",
            "political",
            "vector",
            "#d49f79",
            POLITICAL,
        )
        .historical(),
        layer(
            L::Administration,
            "Administration",
            "political",
            "vector",
            "#b9a46d",
            POLITICAL,
        )
        .historical(),
        layer(
            L::Claims,
            "Territorial claims",
            "political",
            "vector",
            "#d8b36c",
            POLITICAL,
        )
        .historical(),
        layer(
            L::Control,
            "Effective control",
            "political",
            "vector",
            "#ac7f97",
            POLITICAL,
        )
        .historical(),
        layer(
            L::Languages,
            "Languages",
            "cultural",
            "field",
            "#9aa7d4",
            CULTURAL,
        )
        .historical(),
        layer(
            L::Religions,
            "Religions and traditions",
            "cultural",
            "field",
            "#bc9bc7",
            CULTURAL,
        )
        .historical(),
        layer(
            L::Pois,
            "Places of interest",
            "custom",
            "vector",
            "#f0cc7c",
            None,
        )
        .historical()
        .labelled(),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_catalogue::check_closed;

    #[test]
    fn layers_keep_the_contract_and_parse_their_source_ids() {
        assert_eq!(check_closed::<LayerId>(), Ok(()));
        assert_eq!(check_closed::<ViewPreset>(), Ok(()));
        assert_eq!(
            LayerId::of("vector:natural-regions"),
            Some(LayerId::NaturalRegions)
        );
        assert_eq!(LayerId::of("caveEntrances"), Some(LayerId::CaveEntrances));
        assert_eq!(LayerId::of("population"), None);
        let builtin = builtin();
        assert_eq!(builtin.len(), 25);
        assert_eq!(builtin["buildings"].profiles.len(), 3);
        assert_eq!(
            builtin["geology"].representations.as_deref(),
            Some(&["field".into(), "vector".into()][..])
        );
        assert!(!builtin.contains_key("natural-regions"));
        assert!(!builtin.contains_key("soils"));
        assert!(!builtin.contains_key("hazards"));
        assert!(!builtin.contains_key("sovereignty"));
    }
}
