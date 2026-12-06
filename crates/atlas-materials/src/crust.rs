//! The kind of crust a province is made of: its tectonic setting, the rocks it holds and
//! how they lie. What the crust does to water, outcrops and Fire comes from its rocks;
//! only the relief its setting raises is the crust's own.
use crate::rock::Rock::{self, *};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Crust {
    /// Old crystalline basement worn flat.
    Shield,
    /// A basin or platform of layered rock.
    Sedimentary,
    Volcanic,
    /// A belt of rock remade by mountain building.
    Metamorphic,
    ShelfSediment,
    OceanBasalt,
    MarineSediment,
}
/// How a crust's rocks lie across a province.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrangement {
    /// Bands along the province's strike, the sequence repeating every `repeat_m`
    /// across it, as the folded beds of a mountain belt crop out.
    Bands { repeat_m: f64 },
    /// Bodies of rock of about `scale_m`, the first rock the ground between them and
    /// the last the cores of the largest, as granite plutons rise through gneiss.
    Bodies { scale_m: f64 },
}
pub struct CrustFacts {
    pub crust: Crust,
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
const FACTS: [CrustFacts; 7] = [
    CrustFacts {
        crust: Crust::Shield,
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
        crust: Crust::Sedimentary,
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
        crust: Crust::Volcanic,
        marine: false,
        arrangement: Arrangement::Bodies { scale_m: 60_000. },
        // Ash beds between basalt flows, the flows the larger part.
        suite: &[(Tuff, 0.3), (Basalt, 0.7)],
        relief: [380., 220., 150., 0.45],
        grain: 11.,
    },
    CrustFacts {
        crust: Crust::Metamorphic,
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
        crust: Crust::ShelfSediment,
        marine: true,
        arrangement: Arrangement::Bodies { scale_m: 150_000. },
        suite: &[(Sandstone, 0.3), (Shale, 0.4), (Limestone, 0.3)],
        relief: SEA_FLOOR,
        grain: 2.,
    },
    CrustFacts {
        crust: Crust::OceanBasalt,
        marine: true,
        arrangement: Arrangement::Bodies { scale_m: 60_000. },
        suite: &[(Basalt, 1.)],
        relief: SEA_FLOOR,
        grain: 6.,
    },
    CrustFacts {
        crust: Crust::MarineSediment,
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
    pub fn facts(self) -> &'static CrustFacts {
        &FACTS[self as usize]
    }
    pub fn marine(self) -> bool {
        self.facts().marine
    }
    /// The rock at `position`, from nought to one along the crust's arrangement: the
    /// suite's rocks hold that line in order, each its share of it.
    pub fn rock(self, position: f64) -> Rock {
        let suite = self.facts().suite;
        let mut reached = 0.;
        for &(rock, share) in suite {
            reached += share;
            if position < reached {
                return rock;
            }
        }
        suite[suite.len() - 1].0
    }
    /// A fact of the crust's rocks, each weighed by the share of the province it holds.
    fn mean(self, fact: fn(Rock) -> f64) -> f64 {
        self.facts().suite.iter().map(|&(r, s)| s * fact(r)).sum()
    }
    /// The chance an outcrop of the crust stands bare, from how readily its rocks do;
    /// none under the sea.
    pub fn exposure(self) -> Option<f64> {
        (!self.marine()).then(|| self.mean(Rock::exposure))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_crust_holds_its_suite_in_full() {
        for (i, c) in Crust::ALL.into_iter().enumerate() {
            assert_eq!(FACTS[i].crust, c);
            let total: f64 = c.facts().suite.iter().map(|s| s.1).sum();
            assert!((total - 1.).abs() < 1e-9, "{c:?} {total}");
        }
        assert_eq!(Crust::Sedimentary.rock(0.), Sandstone);
        assert_eq!(Crust::Sedimentary.rock(0.99), Strata);
        assert_eq!(Crust::Shield.rock(0.9), Granite);
    }
    /// A crust shows as much bare rock as its rocks do: a shield's crystalline rock
    /// stands bare far more often than a basin's soft beds, and the sea floor not at all.
    #[test]
    fn a_crusts_outcrops_follow_its_rocks() {
        let shield = Crust::Shield.exposure().unwrap();
        let basin = Crust::Sedimentary.exposure().unwrap();
        assert!(shield > basin + 0.25, "shield {shield}, basin {basin}");
        assert_eq!(Crust::OceanBasalt.exposure(), None);
    }
}
