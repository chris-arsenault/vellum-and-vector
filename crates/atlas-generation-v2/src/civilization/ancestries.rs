//! The ancestries: the peoples every reader of fantasy expects to meet beside humans.
//! Each entry fixes what makes the ancestry itself: the ground its folk first settled,
//! how they lean in getting a living, which crafts come readily to them, how they build
//! and how fast their peoples spread. An ancestry is not a culture: a world decides
//! which ancestries its language families belong to, and each family's peoples then
//! take their own ways from their ground and their past. Entries are folklore's own
//! peoples, never a publisher's.
use super::country::{Country, Living, CRAFTS};
use crate::{crafts::Craft, ecology::Habitat};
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
/// What an ancestry's folk bring to the peoples they become.
pub struct Leaning {
    pub singular: &'static str,
    pub plural: &'static str,
    /// The share of worlds at the familiar end of the control that hold them.
    pub presence: f64,
    /// How each way of living suits them, beside humans at one.
    pub living: [f64; 5],
    /// How readily they take up each craft their ground offers, beside humans at one.
    pub crafts: [f64; 7],
    /// How much more or less than humans their peoples gather into towns.
    pub urbanism: f64,
    /// How fast their peoples spread over open ground, beside humans at one.
    pub pace: f64,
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
    pub fn key(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Dwarf => "dwarf",
            Self::Elf => "elf",
            Self::Halfling => "halfling",
            Self::Orc => "orc",
            Self::Gnome => "gnome",
            Self::Goblin => "goblin",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == key)
    }
    pub fn leaning(self) -> Leaning {
        // Ways of living: cultivation, herding, fishing, foraging, fungal beds.
        // Crafts: Fire, Aurora, Pressure, Salt, Greenwood, Veil, Hallowed.
        match self {
            Self::Human => Leaning {
                singular: "human",
                plural: "humans",
                presence: 1.,
                living: [1.; 5],
                crafts: [1.; 7],
                urbanism: 1.,
                pace: 1.,
            },
            Self::Dwarf => Leaning {
                singular: "dwarf",
                plural: "dwarves",
                presence: 0.9,
                living: [0.7, 1.1, 0.4, 0.5, 1.6],
                crafts: [2.2, 1.2, 0.3, 1.1, 0.4, 0.6, 1.],
                urbanism: 1.6,
                pace: 0.7,
            },
            Self::Elf => Leaning {
                singular: "elf",
                plural: "elves",
                presence: 0.9,
                living: [0.6, 0.5, 0.8, 1.8, 0.7],
                crafts: [0.5, 1.4, 0.8, 0.6, 2.4, 1.3, 1.1],
                urbanism: 0.6,
                pace: 0.6,
            },
            Self::Halfling => Leaning {
                singular: "halfling",
                plural: "halflings",
                presence: 0.8,
                living: [1.5, 0.9, 0.8, 0.7, 0.6],
                crafts: [0.8, 0.7, 0.5, 0.9, 1.5, 0.4, 1.3],
                urbanism: 0.45,
                pace: 0.8,
            },
            Self::Orc => Leaning {
                singular: "orc",
                plural: "orcs",
                presence: 0.8,
                living: [0.6, 1.7, 0.7, 1.1, 0.8],
                crafts: [1.5, 0.6, 0.6, 1.3, 0.5, 0.7, 0.8],
                urbanism: 0.7,
                pace: 1.3,
            },
            Self::Gnome => Leaning {
                singular: "gnome",
                plural: "gnomes",
                presence: 0.7,
                living: [0.9, 0.7, 0.7, 1.2, 1.2],
                crafts: [1.2, 2., 1.2, 0.8, 1., 1.6, 0.7],
                urbanism: 0.9,
                pace: 0.7,
            },
            Self::Goblin => Leaning {
                singular: "goblin",
                plural: "goblins",
                presence: 0.7,
                living: [0.6, 0.7, 1., 1.3, 1.8],
                crafts: [1.1, 0.6, 0.7, 1.4, 0.7, 1.4, 0.4],
                urbanism: 0.8,
                pace: 1.2,
            },
        }
    }
    pub fn living(self, l: Living) -> f64 {
        self.leaning().living[l as usize]
    }
    pub fn craft(self, c: Craft) -> f64 {
        self.leaning().crafts[CRAFTS.iter().position(|&k| k == c).unwrap_or(0)]
    }
    /// How well a station suits this ancestry's folk to settle first: the ground their
    /// folklore gives them, beside humans at one everywhere people can live.
    pub fn affinity(self, c: &Country<'_>, i: usize) -> f64 {
        let h = c.habitat[i];
        let height = c.height(i);
        let wood = f64::from(c.woodland[i]);
        match self {
            Self::Human => 1.,
            Self::Dwarf => {
                0.2 + 1.6 * ((height - 600.) / 1500.).clamp(0., 1.)
                    + 1.2 * c.strength(i, Craft::Fire)
            }
            Self::Elf => {
                0.15 + 1.4 * wood
                    + 1.4 * c.strength(i, Craft::Greenwood)
                    + 0.6 * f64::from(matches!(h, Some(Habitat::Deepwood | Habitat::MossForest)))
            }
            Self::Halfling => {
                let fields = c.supports_living(i, Living::Cultivation);
                0.2 + 1.5 * fields * (1. - ((height - 900.) / 900.).clamp(0., 1.))
            }
            Self::Orc => {
                0.2 + 1.6 * c.supports_living(i, Living::Herding) * (1. - 0.7 * wood)
                    + 0.5
                        * f64::from(matches!(
                            h,
                            Some(Habitat::Scrub | Habitat::Tundra | Habitat::Desert)
                        ))
            }
            Self::Gnome => {
                0.2 + 0.8 * ((height - 300.) / 1200.).clamp(0., 1.) * wood.max(0.3)
                    + 1.2 * c.strength(i, Craft::Aurora)
                    + 0.6 * c.strength(i, Craft::Veil)
            }
            Self::Goblin => {
                0.15 + 1.5 * c.supports_living(i, Living::Fungal)
                    + 0.7
                        * f64::from(matches!(
                            h,
                            Some(
                                Habitat::Bog | Habitat::Fen | Habitat::Swamp | Habitat::FungalMire
                            )
                        ))
            }
        }
    }
}
