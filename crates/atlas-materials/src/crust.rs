//! The kind of crust a province is made of: its tectonic setting, the rocks it holds and
//! how they lie. What the crust does to water, outcrops and Fire comes from its rocks;
//! only the relief its setting raises is the crust's own.
use crate::rock::Rock::{self, *};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Share};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum Crust {
    Shield,
    Sedimentary,
    Volcanic,
    Metamorphic,
    ShelfSediment,
    OceanBasalt,
    MarineSediment,
}
/// How a crust's rocks lie across a province.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Arrangement {
    /// Bands along the province's strike, the sequence repeating every `repeat_m`
    /// across it, as the folded beds of a mountain belt crop out.
    #[serde(rename_all = "camelCase")]
    Bands { repeat_m: f64 },
    /// Bodies of rock of about `scale_m`, the first rock the ground between them and
    /// the last the cores of the largest, as granite plutons rise through gneiss.
    #[serde(rename_all = "camelCase")]
    Bodies { scale_m: f64 },
}
/// The relief a crust's setting raises. Mountain building raises the rugged ridged
/// country of a metamorphic belt; eruption the cones of a lava field; long wear leaves a
/// shield's worn knobs, and a subsiding basin only gentle swells on its beds. This is the
/// setting's, not its rocks': the hardest quartzite in a basin stands no higher than the
/// beds around it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettingRelief {
    /// Base height above the shore datum (m).
    pub base_m: f64,
    /// Height of the broad swells (m).
    pub swells_m: f64,
    /// Height of the hills (m).
    pub hills_m: f64,
    /// Share of the swells that is ridged rather than rolling, nought to one.
    pub ridged: f64,
}
impl SettingRelief {
    /// No relief at all: the start of a blend.
    pub const NONE: Self = Self {
        base_m: 0.,
        swells_m: 0.,
        hills_m: 0.,
        ridged: 0.,
    };
    /// This relief with `other` added at `weight`.
    pub fn plus(self, other: Self, weight: f64) -> Self {
        Self {
            base_m: self.base_m + weight * other.base_m,
            swells_m: self.swells_m + weight * other.swells_m,
            hills_m: self.hills_m + weight * other.hills_m,
            ridged: self.ridged + weight * other.ridged,
        }
    }
}
/// One crust of [`CRUSTS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrustFacts {
    #[serde(flatten)]
    pub entry: Entry<Crust>,
    pub marine: bool,
    pub arrangement: Arrangement,
    /// The crust's rocks in the order the arrangement lays them, with the share of the
    /// province each holds; the shares add to one.
    pub suite: &'static [Share<Rock>],
    pub relief: SettingRelief,
    /// The grain of the ground along the province's strike: how strongly and how
    /// broadly the setting ribs it — lava flows in long ridges, folds in parallel
    /// ribs, flat-lying beds barely at all.
    pub grain: f64,
}
const SEA_FLOOR: SettingRelief = SettingRelief {
    base_m: 90.,
    swells_m: 40.,
    hills_m: 20.,
    ridged: 0.1,
};
pub static CRUSTS: Catalogue<CrustFacts> = Catalogue {
    id: "crust",
    name: "Crusts",
    about: "The kinds of crust a province is made of: the rocks each holds, how they lie, \
            and the relief its setting raises.",
    items: &FACTS,
};
const FACTS: [CrustFacts; 7] = [
    CrustFacts {
        entry: Entry::new(Crust::Shield, "Shield").about("Old crystalline basement worn flat."),
        marine: false,
        arrangement: Arrangement::Bodies { scale_m: 120_000. },
        // Gneiss basement with belts of schist and quartzite, a thin sandstone cover in
        // its hollows, and granite plutons the largest bodies.
        suite: &[
            Share::new(Gneiss, 0.42),
            Share::new(Schist, 0.14),
            Share::new(Sandstone, 0.08),
            Share::new(Quartzite, 0.08),
            Share::new(Granite, 0.28),
        ],
        relief: SettingRelief {
            base_m: 290.,
            swells_m: 180.,
            hills_m: 110.,
            ridged: 0.35,
        },
        grain: 8.,
    },
    CrustFacts {
        entry: Entry::new(Crust::Sedimentary, "Sedimentary platform")
            .about("A basin or platform of layered rock."),
        marine: false,
        arrangement: Arrangement::Bodies { scale_m: 150_000. },
        // Broad outcrops of sandstone, limestone, shale and mixed beds.
        suite: &[
            Share::new(Sandstone, 0.25),
            Share::new(Limestone, 0.25),
            Share::new(Shale, 0.3),
            Share::new(Strata, 0.2),
        ],
        relief: SettingRelief {
            base_m: 130.,
            swells_m: 90.,
            hills_m: 55.,
            ridged: 0.15,
        },
        grain: 3.,
    },
    CrustFacts {
        entry: Entry::new(Crust::Volcanic, "Volcanic field")
            .about("Ash beds between basalt flows, the flows the larger part."),
        marine: false,
        arrangement: Arrangement::Bodies { scale_m: 60_000. },
        suite: &[Share::new(Tuff, 0.3), Share::new(Basalt, 0.7)],
        relief: SettingRelief {
            base_m: 380.,
            swells_m: 220.,
            hills_m: 150.,
            ridged: 0.45,
        },
        grain: 11.,
    },
    CrustFacts {
        entry: Entry::new(Crust::Metamorphic, "Metamorphic belt")
            .about("A belt of rock remade by mountain building."),
        marine: false,
        arrangement: Arrangement::Bands { repeat_m: 90_000. },
        // Slate from the old muds, schist and gneiss as the heat rose, marble from the
        // limestones and quartzite from the sands, repeating across the folds.
        suite: &[
            Share::new(Slate, 0.24),
            Share::new(Schist, 0.28),
            Share::new(Marble, 0.12),
            Share::new(Quartzite, 0.14),
            Share::new(Gneiss, 0.22),
        ],
        relief: SettingRelief {
            base_m: 340.,
            swells_m: 300.,
            hills_m: 230.,
            ridged: 0.75,
        },
        grain: 6.,
    },
    CrustFacts {
        entry: Entry::new(Crust::ShelfSediment, "Shelf sediment")
            .about("The layered floor of a continental shelf under shallow sea."),
        marine: true,
        arrangement: Arrangement::Bodies { scale_m: 150_000. },
        suite: &[
            Share::new(Sandstone, 0.3),
            Share::new(Shale, 0.4),
            Share::new(Limestone, 0.3),
        ],
        relief: SEA_FLOOR,
        grain: 2.,
    },
    CrustFacts {
        entry: Entry::new(Crust::OceanBasalt, "Ocean basalt")
            .about("The basalt floor of the deep ocean."),
        marine: true,
        arrangement: Arrangement::Bodies { scale_m: 60_000. },
        suite: &[Share::new(Basalt, 1.)],
        relief: SEA_FLOOR,
        grain: 6.,
    },
    CrustFacts {
        entry: Entry::new(Crust::MarineSediment, "Marine sediment")
            .about("Muds and limes settled on the sea floor."),
        marine: true,
        arrangement: Arrangement::Bodies { scale_m: 150_000. },
        suite: &[Share::new(Shale, 0.5), Share::new(Limestone, 0.5)],
        relief: SEA_FLOOR,
        grain: 2.,
    },
];
impl Crust {
    pub const ALL: [Self; 7] = [
        Self::Shield,
        Self::Sedimentary,
        Self::Volcanic,
        Self::Metamorphic,
        Self::ShelfSediment,
        Self::OceanBasalt,
        Self::MarineSediment,
    ];
}
impl CatalogueKey for Crust {
    type Item = CrustFacts;
    fn catalogue() -> &'static Catalogue<CrustFacts> {
        &CRUSTS
    }
}
impl Closed for Crust {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for CrustFacts {
    type Key = Crust;
    fn entry(&self) -> &Entry<Crust> {
        &self.entry
    }
}
impl CrustFacts {
    /// The rock at `position`, from nought to one along the crust's arrangement: the
    /// suite's rocks hold that line in order, each its share of it.
    pub fn rock(&self, position: f64) -> Rock {
        let mut reached = 0.;
        for part in self.suite {
            reached += part.share;
            if position < reached {
                return part.key;
            }
        }
        self.suite[self.suite.len() - 1].key
    }
    /// The chance an outcrop of the crust stands bare, from how readily its rocks do,
    /// each weighed by the share of the province it holds; none under the sea.
    pub fn exposure(&self) -> Option<f64> {
        (!self.marine).then(|| {
            self.suite
                .iter()
                .map(|part| part.share * part.key.item().exposure())
                .sum()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_crust_holds_its_suite_in_full() {
        assert_eq!(atlas_catalogue::check_closed::<Crust>(), Ok(()));
        for c in CRUSTS.iter() {
            let total: f64 = c.suite.iter().map(|s| s.share).sum();
            assert!((total - 1.).abs() < 1e-9, "{:?} {total}", c.key());
        }
        assert_eq!(Crust::Sedimentary.item().rock(0.), Sandstone);
        assert_eq!(Crust::Sedimentary.item().rock(0.99), Strata);
        assert_eq!(Crust::Shield.item().rock(0.9), Granite);
    }
    /// A crust shows as much bare rock as its rocks do: a shield's crystalline rock
    /// stands bare far more often than a basin's soft beds, and the sea floor not at all.
    #[test]
    fn a_crusts_outcrops_follow_its_rocks() {
        let shield = Crust::Shield.item().exposure().unwrap();
        let basin = Crust::Sedimentary.item().exposure().unwrap();
        assert!(shield > basin + 0.25, "shield {shield}, basin {basin}");
        assert_eq!(Crust::OceanBasalt.item().exposure(), None);
    }
}
