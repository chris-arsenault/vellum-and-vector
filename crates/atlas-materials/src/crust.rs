//! The kind of crust a province is made of: its tectonic setting, the rocks it holds and
//! how they lie. What the crust does to water, outcrops and Fire comes from its rocks;
//! only the relief its setting raises is the crust's own.
use crate::rock::Rock::{self, *};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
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
/// One crust of [`CRUSTS`].
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrustFacts {
    #[serde(flatten)]
    pub entry: Entry<Crust>,
    pub marine: bool,
    pub arrangement: Arrangement,
    /// The crust's rocks in the order the arrangement lays them, with the share of the
    /// province each holds; the shares add to one.
    pub suite: &'static [(Rock, f64)],
    /// The relief the setting raises: base height above the shore datum, the height of
    /// broad swells and of hills in metres, and the share of the swells that is ridged
    /// rather than rolling. Mountain building raises the rugged ridged country of a
    /// metamorphic belt; eruption the cones of a lava field; long wear leaves a shield's
    /// worn knobs, and a subsiding basin only gentle swells on its beds. This is the
    /// setting's, not its rocks': the hardest quartzite in a basin stands no higher than
    /// the beds around it.
    pub relief: [f64; 4],
    /// The grain of the ground along the province's strike: how strongly and how
    /// broadly the setting ribs it — lava flows in long ridges, folds in parallel
    /// ribs, flat-lying beds barely at all.
    pub grain: f64,
}
const SEA_FLOOR: [f64; 4] = [90., 40., 20., 0.1];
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
            (Gneiss, 0.42),
            (Schist, 0.14),
            (Sandstone, 0.08),
            (Quartzite, 0.08),
            (Granite, 0.28),
        ],
        relief: [290., 180., 110., 0.35],
        grain: 8.,
    },
    CrustFacts {
        entry: Entry::new(Crust::Sedimentary, "Sedimentary platform")
            .about("A basin or platform of layered rock."),
        marine: false,
        arrangement: Arrangement::Bodies { scale_m: 150_000. },
        // Broad outcrops of sandstone, limestone, shale and mixed beds.
        suite: &[
            (Sandstone, 0.25),
            (Limestone, 0.25),
            (Shale, 0.3),
            (Strata, 0.2),
        ],
        relief: [130., 90., 55., 0.15],
        grain: 3.,
    },
    CrustFacts {
        entry: Entry::new(Crust::Volcanic, "Volcanic field")
            .about("Ash beds between basalt flows, the flows the larger part."),
        marine: false,
        arrangement: Arrangement::Bodies { scale_m: 60_000. },
        suite: &[(Tuff, 0.3), (Basalt, 0.7)],
        relief: [380., 220., 150., 0.45],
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
            (Slate, 0.24),
            (Schist, 0.28),
            (Marble, 0.12),
            (Quartzite, 0.14),
            (Gneiss, 0.22),
        ],
        relief: [340., 300., 230., 0.75],
        grain: 6.,
    },
    CrustFacts {
        entry: Entry::new(Crust::ShelfSediment, "Shelf sediment")
            .about("The layered floor of a continental shelf under shallow sea."),
        marine: true,
        arrangement: Arrangement::Bodies { scale_m: 150_000. },
        suite: &[(Sandstone, 0.3), (Shale, 0.4), (Limestone, 0.3)],
        relief: SEA_FLOOR,
        grain: 2.,
    },
    CrustFacts {
        entry: Entry::new(Crust::OceanBasalt, "Ocean basalt")
            .about("The basalt floor of the deep ocean."),
        marine: true,
        arrangement: Arrangement::Bodies { scale_m: 60_000. },
        suite: &[(Basalt, 1.)],
        relief: SEA_FLOOR,
        grain: 6.,
    },
    CrustFacts {
        entry: Entry::new(Crust::MarineSediment, "Marine sediment")
            .about("Muds and limes settled on the sea floor."),
        marine: true,
        arrangement: Arrangement::Bodies { scale_m: 150_000. },
        suite: &[(Shale, 0.5), (Limestone, 0.5)],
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
        for &(rock, share) in self.suite {
            reached += share;
            if position < reached {
                return rock;
            }
        }
        self.suite[self.suite.len() - 1].0
    }
    /// The chance an outcrop of the crust stands bare, from how readily its rocks do,
    /// each weighed by the share of the province it holds; none under the sea.
    pub fn exposure(&self) -> Option<f64> {
        (!self.marine).then(|| {
            self.suite
                .iter()
                .map(|&(r, s)| s * r.item().exposure())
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
            let total: f64 = c.suite.iter().map(|s| s.1).sum();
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
