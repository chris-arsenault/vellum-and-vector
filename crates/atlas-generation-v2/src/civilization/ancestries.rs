//! The ancestries: the peoples every reader of fantasy expects to meet beside humans.
//! Each item fixes what makes the ancestry itself: the ground its folk first settled,
//! how they lean in getting a living, which crafts come readily to them, how they build
//! and how fast their peoples spread. An ancestry is not a culture: a world decides
//! which ancestries its language families belong to, and each family's peoples then
//! take their own ways from their ground and their past. Items are folklore's own
//! peoples, never a publisher's.
use super::catalogues::{folk::Medium, Living};
use super::peoples::Governance;
use crate::crafts::Craft;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ancestry {
    Human,
    Dwarf,
    Elf,
    Halfling,
    Orc,
    Gnome,
    Goblin,
}
/// One ancestry of [`ANCESTRIES`]: what its folk bring to the peoples they become.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AncestryFacts {
    #[serde(flatten)]
    pub entry: Entry<Ancestry>,
    pub singular: &'static str,
    pub plural: &'static str,
    /// The share of worlds at the familiar end of the control that hold them.
    pub presence: f64,
    /// How each way of living suits them, beside humans at one, at each [`Living`]'s ordinal.
    pub living: [f64; 5],
    /// How readily they take up each craft their ground offers, beside humans at one, at
    /// each [`Craft`]'s ordinal.
    pub crafts: [f64; 7],
    /// How fast their peoples spread over open ground, beside humans at one.
    pub pace: f64,
    pub medium: Medium,
    /// Preferred mean annual temperature range (°C).
    pub warmth_c: [f64; 2],
    /// Preferred moisture index range (`0..=1.5`).
    pub moisture: [f64; 2],
    /// Preferred elevation band (m).
    pub height_m: [f64; 2],
    pub tolerates_polar: bool,
    pub tolerates_arid: bool,
    pub tolerates_alpine: bool,
    /// `-1.0` = open steppe/barrens, `0.0` = neutral, `+1.0` = deep canopy woodland.
    pub woodland_bias: f64,
    /// How readily their peoples gather into towns, nought to one.
    pub urbanism: f64,
    /// Openness to mixing and outside trade (`0` = isolationist, `1` = cosmopolitan).
    pub openness: f64,
    /// The governance their peoples lean to.
    pub governance: Governance,
}
impl AncestryFacts {
    pub fn living(&self, l: Living) -> f64 {
        self.living[l.ordinal()]
    }
    pub fn craft(&self, c: Craft) -> f64 {
        self.crafts[c.ordinal()]
    }
}
impl CatalogueItem for AncestryFacts {
    type Key = Ancestry;
    fn entry(&self) -> &Entry<Ancestry> {
        &self.entry
    }
}
impl CatalogueKey for Ancestry {
    type Item = AncestryFacts;
    fn catalogue() -> &'static Catalogue<AncestryFacts> {
        &ANCESTRIES
    }
}
impl Closed for Ancestry {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl Ancestry {
    pub const ALL: [Self; 7] = [
        Self::Human,
        Self::Dwarf,
        Self::Elf,
        Self::Halfling,
        Self::Orc,
        Self::Gnome,
        Self::Goblin,
    ];
    /// The ancestry an authored control names by its id.
    pub fn from_id(id: &str) -> Option<Self> {
        ANCESTRIES
            .iter()
            .find(|a| a.id() == id)
            .map(CatalogueItem::key)
    }
}

/// Humans, against whom every other ancestry's leanings are told.
const HUMAN: AncestryFacts = AncestryFacts {
    entry: Entry::new(Ancestry::Human, "Human"),
    singular: "human",
    plural: "humans",
    presence: 1.,
    living: [1.; 5],
    crafts: [1.; 7],
    pace: 1.,
    medium: Medium::Land,
    warmth_c: [4., 26.],
    moisture: [0.30, 1.20],
    height_m: [0., 900.],
    tolerates_polar: false,
    tolerates_arid: false,
    tolerates_alpine: false,
    woodland_bias: 0.0,
    urbanism: 0.58,
    openness: 0.65,
    governance: Governance::Kingship,
};

// Ways of living: cultivation, herding, fishing, foraging, fungal beds.
// Crafts: Fire, Aurora, Pressure, Salt, Greenwood, Veil, Hallowed.
pub static ANCESTRIES: Catalogue<AncestryFacts> = Catalogue {
    id: "ancestry",
    name: "Ancestries",
    about: "The peoples every reader of fantasy expects to meet beside humans: the ground \
            their folk first settled, how they lean in getting a living, which crafts come \
            readily to them and how fast their peoples spread.",
    items: &[
        HUMAN,
        AncestryFacts {
            entry: Entry::new(Ancestry::Dwarf, "Dwarf"),
            singular: "dwarf",
            plural: "dwarves",
            presence: 0.9,
            living: [0.7, 1.1, 0.4, 0.5, 1.6],
            crafts: [2.2, 1.2, 0.3, 1.1, 0.4, 0.6, 1.],
            pace: 0.7,
            medium: Medium::Subterranean,
            warmth_c: [-4., 18.],
            moisture: [0.20, 1.00],
            height_m: [600., 3_200.],
            tolerates_alpine: true,
            woodland_bias: -0.2,
            urbanism: 0.80,
            openness: 0.15,
            governance: Governance::Kingship,
            ..HUMAN
        },
        AncestryFacts {
            entry: Entry::new(Ancestry::Elf, "Elf"),
            singular: "elf",
            plural: "elves",
            presence: 0.9,
            living: [0.6, 0.5, 0.8, 1.8, 0.7],
            crafts: [0.5, 1.4, 0.8, 0.6, 2.4, 1.3, 1.1],
            pace: 0.6,
            warmth_c: [2., 20.],
            moisture: [0.55, 1.40],
            height_m: [0., 1_200.],
            woodland_bias: 0.90,
            urbanism: 0.32,
            openness: 0.20,
            governance: Governance::Council,
            ..HUMAN
        },
        AncestryFacts {
            entry: Entry::new(Ancestry::Halfling, "Halfling"),
            singular: "halfling",
            plural: "halflings",
            presence: 0.8,
            living: [1.5, 0.9, 0.8, 0.7, 0.6],
            crafts: [0.8, 0.7, 0.5, 0.9, 1.5, 0.4, 1.3],
            pace: 0.8,
            warmth_c: [8., 22.],
            moisture: [0.45, 1.15],
            height_m: [0., 600.],
            woodland_bias: 0.15,
            urbanism: 0.28,
            openness: 0.70,
            governance: Governance::Council,
            ..HUMAN
        },
        AncestryFacts {
            entry: Entry::new(Ancestry::Orc, "Orc"),
            singular: "orc",
            plural: "orcs",
            presence: 0.8,
            living: [0.6, 1.7, 0.7, 1.1, 0.8],
            crafts: [1.5, 0.6, 0.6, 1.3, 0.5, 0.7, 0.8],
            pace: 1.3,
            warmth_c: [-2., 28.],
            moisture: [0.10, 0.70],
            height_m: [150., 2_200.],
            tolerates_arid: true,
            woodland_bias: -0.65,
            urbanism: 0.34,
            openness: 0.30,
            governance: Governance::Khanate,
            ..HUMAN
        },
        AncestryFacts {
            entry: Entry::new(Ancestry::Gnome, "Gnome"),
            singular: "gnome",
            plural: "gnomes",
            presence: 0.7,
            living: [0.9, 0.7, 0.7, 1.2, 1.2],
            crafts: [1.2, 2., 1.2, 0.8, 1., 1.6, 0.7],
            pace: 0.7,
            warmth_c: [-4., 18.],
            moisture: [0.30, 1.10],
            height_m: [300., 2_400.],
            tolerates_alpine: true,
            woodland_bias: 0.35,
            urbanism: 0.55,
            openness: 0.55,
            governance: Governance::Merchants,
            ..HUMAN
        },
        AncestryFacts {
            entry: Entry::new(Ancestry::Goblin, "Goblin"),
            singular: "goblin",
            plural: "goblins",
            presence: 0.7,
            living: [0.6, 0.7, 1., 1.3, 1.8],
            crafts: [1.1, 0.6, 0.7, 1.4, 0.7, 1.4, 0.4],
            pace: 1.2,
            medium: Medium::Subterranean,
            warmth_c: [0., 28.],
            moisture: [0.15, 1.35],
            height_m: [0., 2_000.],
            tolerates_arid: true,
            woodland_bias: -0.15,
            urbanism: 0.42,
            openness: 0.25,
            governance: Governance::Clans,
            ..HUMAN
        },
    ],
};
