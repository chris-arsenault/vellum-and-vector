//! The seven magics, as the lore names them ([docs/lore/magic.md](../../../docs/lore/magic.md)):
//! each acts through its own medium, and none serves as fuel for another.
use atlas_catalogue::{
    level, Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Level, Weighed,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The seven magical crafts, in the order the causal chain realizes them.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Craft {
    Fire,
    Aurora,
    Pressure,
    Salt,
    Greenwood,
    Veil,
    Hallowed,
}
impl Craft {
    pub const ALL: [Self; 7] = [
        Self::Fire,
        Self::Aurora,
        Self::Pressure,
        Self::Salt,
        Self::Greenwood,
        Self::Veil,
        Self::Hallowed,
    ];
}

/// One craft of [`CRAFTS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CraftFacts {
    #[serde(flatten)]
    pub entry: Entry<Craft>,
    /// What the craft acts through.
    pub medium: &'static str,
    /// The line the lore opens the craft with.
    pub epigraph: &'static str,
}
impl CatalogueItem for CraftFacts {
    type Key = Craft;
    fn entry(&self) -> &Entry<Craft> {
        &self.entry
    }
}
impl CatalogueKey for Craft {
    type Item = CraftFacts;
    fn catalogue() -> &'static Catalogue<CraftFacts> {
        &CRAFTS
    }
}
impl Closed for Craft {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

pub static CRAFTS: Catalogue<CraftFacts> = Catalogue {
    id: "craft",
    name: "Magical crafts",
    about: "The seven magic systems. Each acts through its own medium; where two meet, their \
            interference changes the landscape.",
    items: &[
        CraftFacts {
            entry: Entry::new(Craft::Fire, "Fire").about("Fire stores heat in stone."),
            medium: "stone, including fallen cores",
            epigraph: "The hearth that can be carried.",
        },
        CraftFacts {
            entry: Entry::new(Craft::Aurora, "Aurora").about(
                "Aurora shapes crystal and lets ice remember what happens on and within it.",
            ),
            medium: "ice and crystal",
            epigraph: "The light withdrew. Its sparks remain in the ice.",
        },
        CraftFacts {
            entry: Entry::new(Craft::Pressure, "Pressure")
                .about("Pressure travels through deep water and drives weather above it."),
            medium: "deep water",
            epigraph: "The river that had to be caught before it could reach the ground.",
        },
        CraftFacts {
            entry: Entry::new(Craft::Salt, "Salt").about("Salt moves through brine."),
            medium: "brine",
            epigraph: "A garden in the bed of a vanished lake.",
        },
        CraftFacts {
            entry: Entry::new(Craft::Greenwood, "Greenwood")
                .about("Greenwood moves through sap and groundwater."),
            medium: "sap and groundwater",
            epigraph: "The seed is the same everywhere. The ground decides.",
        },
        CraftFacts {
            entry: Entry::new(Craft::Veil, "Veil")
                .about("Veil occupies tears formed where other systems clash."),
            medium: "tears where other systems meet",
            epigraph: "A door needs a house, and a house needs a keeper.",
        },
        CraftFacts {
            entry: Entry::new(Craft::Hallowed, "Hallowed")
                .about("Hallowed follows the routes and boundaries that people maintain."),
            medium: "maintained routes and boundaries",
            epigraph: "The ground on which nothing is harmed.",
        },
    ],
};

/// The crafts open to a city, each weighed by its economy, tradition and local media.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpenCrafts {
    /// The weight each open craft is drawn by. A craft that is not open to the city is
    /// left out.
    pub crafts: Vec<Level<Craft>>,
}
impl OpenCrafts {
    pub fn new(open: impl IntoIterator<Item = (Craft, f64)>) -> Self {
        Self {
            crafts: open
                .into_iter()
                .map(|(craft, weight)| Level::new(craft, weight))
                .collect(),
        }
    }
    pub fn total(&self) -> f64 {
        self.crafts.iter().map(|c| c.level).sum()
    }
}
impl Inputs for OpenCrafts {
    fn typical() -> Self {
        Self::new([(Craft::Fire, 1.8), (Craft::Salt, 0.6)])
    }
}
impl Weighed<OpenCrafts> for CraftFacts {
    fn weight(&self, open: &OpenCrafts) -> f64 {
        level(&open.crafts, &self.entry.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crafts_are_closed() {
        assert_eq!(atlas_catalogue::check_closed::<Craft>(), Ok(()));
    }
}
