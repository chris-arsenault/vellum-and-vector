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
use atlas_catalogue::{
    scaled, Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Scaled, Span,
};
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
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
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AncestryFacts {
    #[serde(flatten)]
    pub entry: Entry<Ancestry>,
    pub singular: &'static str,
    pub plural: &'static str,
    /// The share of worlds at the familiar end of the control that hold them.
    pub presence: f64,
    /// How each way of living suits them, beside humans at one.
    pub living: &'static [Scaled<Living>],
    /// How readily they take up each craft their ground offers, beside humans at one.
    pub crafts: &'static [Scaled<Craft>],
    /// How fast their peoples spread over open ground, beside humans at one.
    pub pace: f64,
    pub medium: Medium,
    /// Preferred mean annual temperature range (°C).
    pub warmth_c: Span,
    /// Preferred moisture index range (`0..=1.5`).
    pub moisture: Span,
    /// Preferred elevation band (m).
    pub height_m: Span,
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
        scaled(self.living, &l)
    }
    pub fn craft(&self, c: Craft) -> f64 {
        scaled(self.crafts, &c)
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
    living: &[
        Scaled::new(Living::Cultivation, 1.),
        Scaled::new(Living::Herding, 1.),
        Scaled::new(Living::Fishing, 1.),
        Scaled::new(Living::Foraging, 1.),
        Scaled::new(Living::Fungal, 1.),
    ],
    crafts: &[
        Scaled::new(Craft::Fire, 1.),
        Scaled::new(Craft::Aurora, 1.),
        Scaled::new(Craft::Pressure, 1.),
        Scaled::new(Craft::Salt, 1.),
        Scaled::new(Craft::Greenwood, 1.),
        Scaled::new(Craft::Veil, 1.),
        Scaled::new(Craft::Hallowed, 1.),
    ],
    pace: 1.,
    medium: Medium::Land,
    warmth_c: Span::new(4., 26.),
    moisture: Span::new(0.30, 1.20),
    height_m: Span::new(0., 900.),
    tolerates_polar: false,
    tolerates_arid: false,
    tolerates_alpine: false,
    woodland_bias: 0.0,
    urbanism: 0.58,
    openness: 0.65,
    governance: Governance::Kingship,
};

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
            living: &[
                Scaled::new(Living::Cultivation, 0.7),
                Scaled::new(Living::Herding, 1.1),
                Scaled::new(Living::Fishing, 0.4),
                Scaled::new(Living::Foraging, 0.5),
                Scaled::new(Living::Fungal, 1.6),
            ],
            crafts: &[
                Scaled::new(Craft::Fire, 2.2),
                Scaled::new(Craft::Aurora, 1.2),
                Scaled::new(Craft::Pressure, 0.3),
                Scaled::new(Craft::Salt, 1.1),
                Scaled::new(Craft::Greenwood, 0.4),
                Scaled::new(Craft::Veil, 0.6),
                Scaled::new(Craft::Hallowed, 1.),
            ],
            pace: 0.7,
            medium: Medium::Subterranean,
            warmth_c: Span::new(-4., 18.),
            moisture: Span::new(0.20, 1.00),
            height_m: Span::new(600., 3_200.),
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
            living: &[
                Scaled::new(Living::Cultivation, 0.6),
                Scaled::new(Living::Herding, 0.5),
                Scaled::new(Living::Fishing, 0.8),
                Scaled::new(Living::Foraging, 1.8),
                Scaled::new(Living::Fungal, 0.7),
            ],
            crafts: &[
                Scaled::new(Craft::Fire, 0.5),
                Scaled::new(Craft::Aurora, 1.4),
                Scaled::new(Craft::Pressure, 0.8),
                Scaled::new(Craft::Salt, 0.6),
                Scaled::new(Craft::Greenwood, 2.4),
                Scaled::new(Craft::Veil, 1.3),
                Scaled::new(Craft::Hallowed, 1.1),
            ],
            pace: 0.6,
            warmth_c: Span::new(2., 20.),
            moisture: Span::new(0.55, 1.40),
            height_m: Span::new(0., 1_200.),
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
            living: &[
                Scaled::new(Living::Cultivation, 1.5),
                Scaled::new(Living::Herding, 0.9),
                Scaled::new(Living::Fishing, 0.8),
                Scaled::new(Living::Foraging, 0.7),
                Scaled::new(Living::Fungal, 0.6),
            ],
            crafts: &[
                Scaled::new(Craft::Fire, 0.8),
                Scaled::new(Craft::Aurora, 0.7),
                Scaled::new(Craft::Pressure, 0.5),
                Scaled::new(Craft::Salt, 0.9),
                Scaled::new(Craft::Greenwood, 1.5),
                Scaled::new(Craft::Veil, 0.4),
                Scaled::new(Craft::Hallowed, 1.3),
            ],
            pace: 0.8,
            warmth_c: Span::new(8., 22.),
            moisture: Span::new(0.45, 1.15),
            height_m: Span::new(0., 600.),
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
            living: &[
                Scaled::new(Living::Cultivation, 0.6),
                Scaled::new(Living::Herding, 1.7),
                Scaled::new(Living::Fishing, 0.7),
                Scaled::new(Living::Foraging, 1.1),
                Scaled::new(Living::Fungal, 0.8),
            ],
            crafts: &[
                Scaled::new(Craft::Fire, 1.5),
                Scaled::new(Craft::Aurora, 0.6),
                Scaled::new(Craft::Pressure, 0.6),
                Scaled::new(Craft::Salt, 1.3),
                Scaled::new(Craft::Greenwood, 0.5),
                Scaled::new(Craft::Veil, 0.7),
                Scaled::new(Craft::Hallowed, 0.8),
            ],
            pace: 1.3,
            warmth_c: Span::new(-2., 28.),
            moisture: Span::new(0.10, 0.70),
            height_m: Span::new(150., 2_200.),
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
            living: &[
                Scaled::new(Living::Cultivation, 0.9),
                Scaled::new(Living::Herding, 0.7),
                Scaled::new(Living::Fishing, 0.7),
                Scaled::new(Living::Foraging, 1.2),
                Scaled::new(Living::Fungal, 1.2),
            ],
            crafts: &[
                Scaled::new(Craft::Fire, 1.2),
                Scaled::new(Craft::Aurora, 2.),
                Scaled::new(Craft::Pressure, 1.2),
                Scaled::new(Craft::Salt, 0.8),
                Scaled::new(Craft::Greenwood, 1.),
                Scaled::new(Craft::Veil, 1.6),
                Scaled::new(Craft::Hallowed, 0.7),
            ],
            pace: 0.7,
            warmth_c: Span::new(-4., 18.),
            moisture: Span::new(0.30, 1.10),
            height_m: Span::new(300., 2_400.),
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
            living: &[
                Scaled::new(Living::Cultivation, 0.6),
                Scaled::new(Living::Herding, 0.7),
                Scaled::new(Living::Fishing, 1.),
                Scaled::new(Living::Foraging, 1.3),
                Scaled::new(Living::Fungal, 1.8),
            ],
            crafts: &[
                Scaled::new(Craft::Fire, 1.1),
                Scaled::new(Craft::Aurora, 0.6),
                Scaled::new(Craft::Pressure, 0.7),
                Scaled::new(Craft::Salt, 1.4),
                Scaled::new(Craft::Greenwood, 0.7),
                Scaled::new(Craft::Veil, 1.4),
                Scaled::new(Craft::Hallowed, 0.4),
            ],
            pace: 1.2,
            medium: Medium::Subterranean,
            warmth_c: Span::new(0., 28.),
            moisture: Span::new(0.15, 1.35),
            height_m: Span::new(0., 2_000.),
            tolerates_arid: true,
            woodland_bias: -0.15,
            urbanism: 0.42,
            openness: 0.25,
            governance: Governance::Clans,
            ..HUMAN
        },
    ],
};
