//! Soils: the properties of a rooting ground, the kinds those properties make and how
//! each kind is told from them.
use crate::{
    deposit::Deposit,
    rock::{Family, Rock},
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where ground lies on its hillslope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SlopePosition {
    Crest,
    Slope,
    Footslope,
    Floor,
    Terrace,
    Floodplain,
    Basin,
}
/// The water that keeps wet ground wet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WaterSource {
    None,
    Rain,
    Ground,
    River,
}
/// What a soil formed from: the rock beneath, or what was laid over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Parent {
    Rock(Rock),
    Deposit(Deposit),
}
impl Parent {
    /// The texture of what the soil forms from, nought clay to one sand.
    pub fn texture(self, above_m: f64, flood_stage_m: f64) -> f64 {
        match self {
            Self::Rock(r) => r.item().weathered_texture(),
            Self::Deposit(d) => d.item().texture_above(above_m, flood_stage_m),
        }
    }
    /// The nutrients it brings, nought to one.
    pub fn bases(self) -> f64 {
        match self {
            Self::Rock(r) => r.item().bases,
            Self::Deposit(d) => d.item().bases,
        }
    }
}
/// One rooting ground's properties, each nought to one unless its unit says otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Soil {
    pub kind: SoilKind,
    pub position: SlopePosition,
    pub water: WaterSource,
    /// Nutrients plants can draw on.
    pub fertility: f64,
    pub depth_m: f64,
    /// Nought waterlogged, one excessively drained.
    pub drainage: f64,
    pub salinity: f64,
    /// Nought clay, one sand and gravel.
    pub texture: f64,
    /// Water the soil holds between rains.
    pub retention: f64,
    /// How often and deep floods reach it.
    pub flooding: f64,
    pub organic: f64,
    /// How fast fungi and microbes break down what falls.
    pub decomposition: f64,
    /// How much of the year the ground lies airless and waterlogged.
    pub anaerobic: f64,
    /// How much rain has washed the nutrients down and out of it.
    pub leached: f64,
}
/// Below this depth bare rock shows.
const BARE_M: f64 = 0.2;
/// Salt past which only salt-tolerant plants grow.
const SALINE: f64 = 0.45;
/// Waterlogging past which the ground is a mire.
const MIRE: f64 = 0.5;
/// Organic matter past which the soil is mostly undecayed litter.
const LITTER: f64 = 0.6;
/// A soluble rock's soil thinner than this is a dark, stony rendzina.
const RENDZINA_M: f64 = 0.6;
/// Leaching past which rain has stripped a soil to its quartz: a podzol on sand, a
/// laterite where deep warm weathering has gone on for ages.
const STRIPPED: f64 = 0.5;
/// Depth past which leached ground is the deep red earth of long warm weathering.
const LATERITE_M: f64 = 2.5;
/// Bases past which an igneous rock is mafic — basalt, tuff — and weathers to the dark,
/// rich soil of volcanic country; granite falls well below.
const MAFIC: f64 = 0.7;
/// Solubility past which a rock is limestone or marble, whose thin soil is a rendzina.
const CALCAREOUS: f64 = 0.5;
/// Texture past which a leached soil is sand enough to wash grey (a podzol), and past
/// which any soil is sand.
const PODZOL_SAND: f64 = 0.6;
const SAND: f64 = 0.8;
/// Metres of creep that make a footslope's soil colluvium.
const COLLUVIUM_M: f64 = 1.;
impl Soil {
    /// What a soil yields to a plant rooted in it: nutrients the roots can reach, less
    /// what salt and floods take.
    pub fn productivity(&self) -> f64 {
        let rooting = self.depth_m / (HALF_ROOTING_M + self.depth_m);
        (self.fertility
            * rooting
            * (DROUGHT_KEEPS + (1. - DROUGHT_KEEPS) * self.retention)
            * (1. - self.salinity)
            * (1. - FLOOD_TAKES * self.flooding)
            * (1. - AIRLESS_TAKES * self.anaerobic))
            .clamp(0., 1.)
    }
}
/// Metres of soil at which roots reach half of what a deep soil gives them.
const HALF_ROOTING_M: f64 = 0.5;
/// What a soil that holds no water between rains still yields: plants live on the rain
/// as it falls.
const DROUGHT_KEEPS: f64 = 0.55;
/// What floods take of a yield at their worst, and what airless ground takes.
const FLOOD_TAKES: f64 = 0.45;
const AIRLESS_TAKES: f64 = 0.5;
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum SoilKind {
    Bare,
    Saline,
    Peat,
    Fen,
    Gley,
    Organic,
    Volcanic,
    Alluvial,
    Clay,
    Till,
    Sand,
    Loess,
    Colluvial,
    Rendzina,
    Podzol,
    Laterite,
    Residual,
}
/// One soil kind of [`SOIL_KINDS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SoilKindFacts {
    #[serde(flatten)]
    pub entry: Entry<SoilKind>,
    /// Whether it lies wet through the year.
    pub wet: bool,
    /// For the kinds a map names where they cover much ground: what a broad land of the
    /// soil is called, and why it matters to the people of a world.
    pub notable: Option<Notable>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Notable {
    /// The term a land of the soil is called by, as a kind slug: "black-earth" names
    /// the Sarn Black Earth.
    pub land: &'static str,
    pub why: &'static str,
}
const fn kind(kind: SoilKind, name: &'static str) -> SoilKindFacts {
    SoilKindFacts {
        entry: Entry::new(kind, name),
        wet: false,
        notable: None,
    }
}
impl SoilKindFacts {
    const fn about(self, about: &'static str) -> Self {
        Self {
            entry: self.entry.about(about),
            ..self
        }
    }
    const fn wet(self) -> Self {
        Self { wet: true, ..self }
    }
    const fn notable(self, land: &'static str, why: &'static str) -> Self {
        Self {
            notable: Some(Notable { land, why }),
            ..self
        }
    }
}
use SoilKind::*;
pub static SOIL_KINDS: Catalogue<SoilKindFacts> = Catalogue {
    id: "soil-kind",
    name: "Soil kinds",
    about: "The kinds of rooting ground, told from a soil's properties and its parent.",
    items: &FACTS,
};
const FACTS: [SoilKindFacts; 17] = [
    kind(Bare, "Bare rock").about("Rock with too little soil to root in."),
    kind(Saline, "Salt flat").notable("salt-flat", "salt to dig, and a waste no crop grows on"),
    kind(Peat, "Peat bog").about("Rain-fed bog.").wet().notable(
        "moor",
        "a broad moor: fuel to cut and ground no road crosses",
    ),
    kind(Fen, "Fen").about("Groundwater-fed mire.").wet(),
    kind(Gley, "River gley")
        .about("River-flooded waterlogged ground.")
        .wet(),
    kind(Organic, "Litter soil"),
    kind(Volcanic, "Volcanic soil").notable(
        "ashlands",
        "rich slopes that feed more people than their size",
    ),
    kind(Alluvial, "Alluvial soil").notable(
        "bottomlands",
        "a great river's silt: the breadbasket of its realms",
    ),
    kind(Clay, "Lake clay"),
    kind(Till, "Till soil"),
    kind(Sand, "Sandy soil"),
    kind(Loess, "Loess black earth")
        .about("Deep silt soil on loess, the black earth of dry grassland.")
        .notable(
            "black-earth",
            "deep black earth: the richest grain land there is",
        ),
    kind(Colluvial, "Colluvium").about("Creep gathered at the foot of slopes."),
    kind(Rendzina, "Rendzina").about("Thin dark soil on limestone and marble."),
    kind(Podzol, "Podzol")
        .about("Acid sand washed grey by cold rain.")
        .notable("heath", "hungry heath that no plough repays"),
    kind(Laterite, "Laterite")
        .about("Deep red earth of long warm weathering.")
        .notable(
            "red-earth",
            "red earth that hardens to brick and starves its crops",
        ),
    kind(Residual, "Residual soil").about("Soil weathered in place from the rock beneath."),
];
impl CatalogueKey for SoilKind {
    type Item = SoilKindFacts;
    fn catalogue() -> &'static Catalogue<SoilKindFacts> {
        &SOIL_KINDS
    }
}
impl Closed for SoilKind {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for SoilKindFacts {
    type Key = SoilKind;
    fn entry(&self) -> &Entry<SoilKind> {
        &self.entry
    }
}
impl SoilKind {
    pub const ALL: [Self; 17] = [
        Bare, Saline, Peat, Fen, Gley, Organic, Volcanic, Alluvial, Clay, Till, Sand, Loess,
        Colluvial, Rendzina, Podzol, Laterite, Residual,
    ];
    /// The kind a soil's properties make on its parent. Depth, salt, waterlogging and
    /// litter decide first, whatever the ground formed from; then what was laid on the
    /// ground; then the rock's own character and how far rain has stripped it.
    pub fn of(s: &Soil, parent: Parent) -> Self {
        Self::by_condition(s).unwrap_or(match parent {
            Parent::Deposit(d) => d.item().soil,
            Parent::Rock(r) => Self::on_rock(s, r),
        })
    }
    /// The kinds depth, salt, waterlogging and litter make on any parent.
    fn by_condition(s: &Soil) -> Option<Self> {
        if s.depth_m < BARE_M {
            Some(Bare)
        } else if s.salinity > SALINE {
            Some(Saline)
        } else if s.anaerobic > MIRE {
            Some(match s.water {
                WaterSource::Rain => Peat,
                WaterSource::River => Gley,
                _ => Fen,
            })
        } else if s.organic > LITTER {
            Some(Organic)
        } else {
            None
        }
    }
    /// The kind a rock's own character and its leaching make.
    fn on_rock(s: &Soil, rock: Rock) -> Self {
        let rock = rock.item();
        if rock.family == Family::Igneous && rock.bases >= MAFIC {
            Volcanic
        } else if rock.solubility > CALCAREOUS && s.depth_m < RENDZINA_M {
            Rendzina
        } else if s.leached > STRIPPED && s.depth_m > LATERITE_M {
            Laterite
        } else if s.leached > STRIPPED && s.texture > PODZOL_SAND {
            Podzol
        } else if s.position == SlopePosition::Footslope && s.depth_m > COLLUVIUM_M {
            Colluvial
        } else if s.texture > SAND {
            Sand
        } else {
            Residual
        }
    }
    /// A soil an author asked for: this kind's defining properties set and the rest kept.
    /// Each is set to a value typical of the kind, well past the threshold that tells
    /// it, so the authored kind holds whatever else the ground does.
    pub fn impose(self, mut s: Soil) -> Soil {
        s.kind = self;
        match self {
            Bare => s.depth_m = s.depth_m.min(0.12),
            Saline => s.salinity = s.salinity.max(0.8),
            Peat | Fen | Gley => {
                s.anaerobic = s.anaerobic.max(0.85);
                s.drainage = s.drainage.min(0.1);
                s.organic = s.organic.max(0.8);
                s.water = match self {
                    Peat => WaterSource::Rain,
                    Fen => WaterSource::Ground,
                    _ => WaterSource::River,
                };
            }
            Sand | Podzol => s.texture = s.texture.max(0.85),
            Clay => s.texture = s.texture.min(0.12),
            Alluvial | Volcanic | Loess => {
                s.fertility = s.fertility.max(0.75);
                s.depth_m = s.depth_m.max(1.2);
            }
            Organic => s.organic = s.organic.max(0.7),
            Laterite => {
                s.depth_m = s.depth_m.max(LATERITE_M + 0.5);
                s.leached = s.leached.max(0.8);
            }
            Rendzina => s.depth_m = s.depth_m.min(RENDZINA_M - 0.1),
            Till | Colluvial | Residual => {}
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soil() -> Soil {
        Soil {
            kind: Residual,
            position: SlopePosition::Slope,
            water: WaterSource::None,
            fertility: 0.5,
            depth_m: 1.,
            drainage: 0.5,
            salinity: 0.,
            texture: 0.4,
            retention: 0.5,
            flooding: 0.,
            organic: 0.2,
            decomposition: 0.5,
            anaerobic: 0.,
            leached: 0.,
        }
    }
    #[test]
    fn the_catalogue_keeps_the_contract() {
        assert_eq!(atlas_catalogue::check_closed::<SoilKind>(), Ok(()));
    }
    /// The same properties make different soils on different parents, and the
    /// properties that decide first decide whatever the parent.
    #[test]
    fn a_soil_is_told_by_its_properties_then_its_parent() {
        let s = soil();
        assert_eq!(SoilKind::of(&s, Parent::Rock(Rock::Basalt)), Volcanic);
        assert_eq!(SoilKind::of(&s, Parent::Rock(Rock::Shale)), Residual);
        assert_eq!(SoilKind::of(&s, Parent::Deposit(Deposit::Loess)), Loess);
        let thin = Soil { depth_m: 0.4, ..s };
        assert_eq!(SoilKind::of(&thin, Parent::Rock(Rock::Limestone)), Rendzina);
        let washed = Soil {
            leached: 0.7,
            texture: 0.85,
            ..s
        };
        assert_eq!(SoilKind::of(&washed, Parent::Rock(Rock::Granite)), Podzol);
        let deep = Soil {
            leached: 0.7,
            depth_m: 4.,
            ..s
        };
        assert_eq!(SoilKind::of(&deep, Parent::Rock(Rock::Granite)), Laterite);
        let salt = Soil { salinity: 0.6, ..s };
        assert_eq!(SoilKind::of(&salt, Parent::Deposit(Deposit::Loess)), Saline);
    }
    #[test]
    fn an_authored_kind_sets_what_defines_it() {
        let s = Peat.impose(soil());
        assert!(s.anaerobic > MIRE && s.water == WaterSource::Rain);
        assert!(Saline.impose(soil()).salinity > SALINE);
    }
}
