//! Coast forms: the kinds of coast a reach can be, each with the character continents
//! shapes it by (ADR 0027).
//!
//! A form's figures are read at physical lengths, so one form gives a world its
//! world-scale organisation and a refined region its regional organisation. A form also
//! names the forms its finer sub-reaches take, and the causes that favour it. Choosing
//! another form for a reach, or changing a figure here, is how a coast is given a
//! different character; the coast process does not change.
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_chance::profile::{Character, Detached, Motif, Roughness, ScaleCurve, Variation};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A kind of coast.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum CoastForm {
    Fjord,
    HeadlandAndBay,
    BarrierAndLagoon,
}
impl CoastForm {
    pub const ALL: [Self; 3] = [Self::Fjord, Self::HeadlandAndBay, Self::BarrierAndLagoon];
}

/// A figure at one point of a curve: a length in metres, a temperature in degrees or a
/// height in metres, as the curve says.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub struct Knot {
    pub at: f64,
    pub value: f64,
}
const fn k(at: f64, value: f64) -> Knot {
    Knot { at, value }
}

/// The figures of a form's roughness, each by wavelength in metres. See
/// [`atlas_chance::profile::Roughness`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoughnessFigures {
    pub amplitude: &'static [Knot],
    pub cusp: &'static [Knot],
    pub skew: &'static [Knot],
    pub patchiness: &'static [Knot],
    pub grain: &'static [Knot],
}

/// The figures of a form's inlets or capes, each by mouth width in metres. See
/// [`atlas_chance::profile::Motif`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct MotifFigures {
    pub rate: &'static [Knot],
    pub aspect: &'static [Knot],
    pub spread: &'static [Knot],
    pub taper: &'static [Knot],
    pub wander: &'static [Knot],
    pub lean: &'static [Knot],
    pub grain: &'static [Knot],
}

/// The figures of a form's islands, each by island length in metres. See
/// [`atlas_chance::profile::Detached`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct IslandFigures {
    pub rate: &'static [Knot],
    pub members: &'static [Knot],
    pub offset: &'static [Knot],
    pub spread: &'static [Knot],
    pub elongation: &'static [Knot],
    pub parallel: &'static [Knot],
    pub grain: &'static [Knot],
}

/// A form a finer sub-reach may take, and its weight among them.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Share {
    pub form: CoastForm,
    pub weight: f64,
}

/// How a margin's origin weighs a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MarginFavour {
    pub continental: f64,
    pub rifted: f64,
    pub shelf_chain: f64,
    pub oceanic_island: f64,
}

/// The causes that favour a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Favour {
    /// Weight by the sea-level air of the world's last great cold at the shore, in
    /// degrees: the cold that carved fjords is the cold that left ice's relict troughs.
    pub cold: &'static [Knot],
    /// Weight by the height the ground reaches close behind the shore, in metres.
    pub relief: &'static [Knot],
    pub margin: MarginFavour,
}

/// One [`CoastForm`] of [`COAST_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct CoastFormFacts {
    #[serde(flatten)]
    pub entry: Entry<CoastForm>,
    pub roughness: RoughnessFigures,
    pub inlets: MotifFigures,
    pub capes: MotifFigures,
    pub islands: IslandFigures,
    /// Spread of the log of one reach's traits about the form's figures.
    pub spread: f64,
    /// From nought to one: how far a reach's traits rise and fall together.
    pub coupling: f64,
    /// How far the shore's lowland ramp reaches inland, as a multiple of a plain
    /// shore's: steep-walled coasts rise close behind the water, barrier coasts lie
    /// before a broad coastal plain.
    pub lowland: f64,
    /// The forms a finer sub-reach of this form takes.
    pub children: &'static [Share],
    pub favour: Favour,
    /// Where the figures were read from.
    pub teachers: &'static str,
}

impl CatalogueItem for CoastFormFacts {
    type Key = CoastForm;
    fn entry(&self) -> &Entry<CoastForm> {
        &self.entry
    }
}
impl CatalogueKey for CoastForm {
    type Item = CoastFormFacts;
    fn catalogue() -> &'static Catalogue<CoastFormFacts> {
        &COAST_FORMS
    }
}
impl Closed for CoastForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// A margin's origin, as the landmass records it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Margin {
    Continental,
    Rifted,
    ShelfChain,
    OceanicIsland,
}

/// What is known where a reach is drawn: the causes its form is weighed by.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CoastGround {
    /// Sea-level air of the world's last great cold here, in degrees, where the map lies
    /// on a globe.
    pub cold_c: Option<f64>,
    /// The height the ground reaches close behind the shore, in metres, where the
    /// ground is known: a world's coasts are drawn before its relief.
    pub relief_m: Option<f64>,
    pub margin: Margin,
    /// The form of the coarser reach this one refines, if there is one.
    pub parent: Option<CoastForm>,
}
impl Inputs for CoastGround {
    fn typical() -> Self {
        Self {
            cold_c: Some(-23.),
            relief_m: Some(300.),
            margin: Margin::Continental,
            parent: None,
        }
    }
}

/// A curve read linearly between its knots and held beyond them; one with no knots
/// weighs everything alike.
fn ramp(knots: &[Knot], x: f64) -> f64 {
    let Some(first) = knots.first() else {
        return 1.;
    };
    if x <= first.at {
        return first.value;
    }
    for pair in knots.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if x <= b.at {
            return a.value + (b.value - a.value) * (x - a.at) / (b.at - a.at);
        }
    }
    knots[knots.len() - 1].value
}

impl CoastFormFacts {
    /// This form's weight among the sub-reaches of a reach of this form.
    pub fn child_weight(&self, form: CoastForm) -> f64 {
        let mut weight = 0.;
        for share in self.children {
            if share.form == form {
                weight += share.weight;
            }
        }
        weight
    }
    /// The character a reach of this form is shaped by. `strength` scales its
    /// roughness and how often inlets, capes and islands occur; one is the form as
    /// written.
    pub fn character(&self, strength: f64) -> Character {
        let curve = |knots: &[Knot]| {
            ScaleCurve::new(&knots.iter().map(|k| (k.at, k.value)).collect::<Vec<_>>())
        };
        let scaled = |knots: &[Knot]| curve(knots).scaled(strength);
        let motif = |m: &MotifFigures| Motif {
            rate: scaled(m.rate),
            aspect: curve(m.aspect),
            spread: curve(m.spread),
            taper: curve(m.taper),
            wander: curve(m.wander),
            lean: curve(m.lean),
            grain: curve(m.grain),
        };
        let r = &self.roughness;
        let i = &self.islands;
        Character {
            roughness: Roughness {
                amplitude: scaled(r.amplitude),
                cusp: curve(r.cusp),
                skew: curve(r.skew),
                patchiness: curve(r.patchiness),
                grain: curve(r.grain),
            },
            inlets: motif(&self.inlets),
            capes: motif(&self.capes),
            detached: Detached {
                rate: scaled(i.rate),
                members: curve(i.members),
                offset: curve(i.offset),
                spread: curve(i.spread),
                elongation: curve(i.elongation),
                parallel: curve(i.parallel),
                grain: curve(i.grain),
            },
            variation: Variation {
                spread: self.spread,
                coupling: self.coupling,
            },
        }
    }
}

impl Weighed<CoastGround> for CoastFormFacts {
    fn weight(&self, g: &CoastGround) -> f64 {
        let f = &self.favour;
        let cold = g.cold_c.map_or(1., |c| ramp(f.cold, c));
        let margin = match g.margin {
            Margin::Continental => f.margin.continental,
            Margin::Rifted => f.margin.rifted,
            Margin::ShelfChain => f.margin.shelf_chain,
            Margin::OceanicIsland => f.margin.oceanic_island,
        };
        let parent = g
            .parent
            .map_or(1., |p| p.item().child_weight(self.entry.key));
        let relief = g.relief_m.map_or(1., |r| ramp(f.relief, r.max(0.)));
        cold * relief * margin * parent
    }
}

const NONE: &[Knot] = &[k(1., 0.)];
const ONE: &[Knot] = &[k(1., 1.)];

pub static COAST_FORMS: Catalogue<CoastFormFacts> = Catalogue {
    id: "coast-form",
    name: "Coast forms",
    about: "The kinds of coast a reach can be: how each is organised at every length, \
        the finer forms it refines into, and what favours it.",
    items: &[
        CoastFormFacts {
            entry: Entry::new(CoastForm::Fjord, "Fjord coast").about(
                "Ice-carved troughs drowned by the sea: long, narrow, steep-sided inlets \
                 with side branches, skerries off their mouths, and few beaches.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.08), k(5_000., 0.05), k(100_000., 0.08)],
                cusp: &[k(1., 0.3)],
                skew: NONE,
                patchiness: &[k(1., 0.5)],
                grain: &[k(1., 1.5)],
            },
            inlets: MotifFigures {
                rate: &[
                    k(300., 0.06),
                    k(2_000., 0.08),
                    k(10_000., 0.08),
                    k(60_000., 0.06),
                ],
                aspect: &[k(300., 1.5), k(2_000., 3.), k(20_000., 5.)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.55)],
                wander: &[k(1., 0.15)],
                lean: &[k(1., 0.4)],
                grain: &[k(1., 0.5)],
            },
            capes: MotifFigures {
                rate: &[k(300., 0.08), k(5_000., 0.02)],
                aspect: &[k(1., 1.5)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.4)],
                wander: &[k(1., 0.2)],
                lean: &[k(1., 0.2)],
                grain: &[k(1., 0.3)],
            },
            islands: IslandFigures {
                rate: &[k(200., 0.2), k(2_000., 0.1), k(20_000., 0.02)],
                members: &[k(1., 3.)],
                offset: &[k(1., 0.6)],
                spread: &[k(1., 1.2)],
                elongation: &[k(1., 1.8)],
                parallel: &[k(1., 0.3)],
                grain: &[k(1., 0.3)],
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 0.25,
            children: &[
                Share {
                    form: CoastForm::Fjord,
                    weight: 0.75,
                },
                Share {
                    form: CoastForm::HeadlandAndBay,
                    weight: 0.25,
                },
            ],
            favour: Favour {
                cold: &[k(-25., 1.), k(-19., 0.4), k(-13., 0.)],
                relief: &[k(100., 0.05), k(400., 0.5), k(900., 1.)],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 1.,
                    shelf_chain: 0.5,
                    oceanic_island: 0.3,
                },
            },
            teachers: "Western Norway at Sognefjord (OSM coastline, 50 km); Norwegian coast \
                (Natural Earth 10 m land); see docs/COAST-PROFILES-PLAN.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::HeadlandAndBay, "Headland and bay coast").about(
                "Rock coast worn by waves: sharp headlands of hard rock between rounded \
                 bays in softer ground, with stacks and coves.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.12), k(5_000., 0.14), k(100_000., 0.1)],
                cusp: &[k(1., 0.85)],
                skew: &[k(1., 0.2)],
                patchiness: &[k(1., 0.4)],
                grain: ONE,
            },
            inlets: MotifFigures {
                rate: &[k(1_000., 0.12), k(8_000., 0.15)],
                aspect: &[k(1., 0.6)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.9)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[k(300., 0.1), k(3_000., 0.12)],
                aspect: &[k(1., 0.9)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.3)],
                wander: &[k(1., 0.2)],
                lean: NONE,
                grain: NONE,
            },
            islands: IslandFigures {
                rate: &[k(200., 0.08), k(2_000., 0.02)],
                members: &[k(1., 2.)],
                offset: &[k(1., 0.5)],
                spread: &[k(1., 0.6)],
                elongation: &[k(1., 1.5)],
                parallel: &[k(1., 0.2)],
                grain: NONE,
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 0.5,
            children: &[
                Share {
                    form: CoastForm::HeadlandAndBay,
                    weight: 0.75,
                },
                Share {
                    form: CoastForm::BarrierAndLagoon,
                    weight: 0.25,
                },
            ],
            favour: Favour {
                cold: &[k(-32., 0.4), k(-19., 1.)],
                relief: &[k(30., 0.2), k(150., 1.)],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 1.,
                    shelf_chain: 1.,
                    oceanic_island: 1.,
                },
            },
            teachers: "West Cornwall and Brittany (OSM coastline, 50 km; Natural Earth 10 m \
                land); see docs/COAST-PROFILES-PLAN.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::BarrierAndLagoon, "Barrier and lagoon coast").about(
                "Low sandy coast fronted by long thin barrier islands parallel to the \
                     shore, with tidal inlets between them and lagoons behind.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.02), k(20_000., 0.03), k(200_000., 0.05)],
                cusp: NONE,
                skew: NONE,
                patchiness: &[k(1., 0.3)],
                grain: ONE,
            },
            inlets: MotifFigures {
                rate: &[k(500., 0.03), k(5_000., 0.02)],
                aspect: &[k(1., 0.8)],
                spread: &[k(1., 0.5)],
                taper: &[k(1., 0.6)],
                wander: &[k(1., 0.3)],
                lean: &[k(1., 0.2)],
                grain: NONE,
            },
            capes: MotifFigures {
                rate: NONE,
                aspect: ONE,
                spread: NONE,
                taper: &[k(1., 0.5)],
                wander: NONE,
                lean: NONE,
                grain: NONE,
            },
            islands: IslandFigures {
                rate: &[k(1_000., 0.05), k(8_000., 0.4), k(40_000., 0.1)],
                members: &[k(1., 4.)],
                offset: &[k(1_000., 1.), k(10_000., 0.2)],
                spread: &[k(1., 1.3)],
                elongation: &[k(1_000., 3.), k(10_000., 10.)],
                parallel: ONE,
                grain: NONE,
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 3.,
            children: &[
                Share {
                    form: CoastForm::HeadlandAndBay,
                    weight: 0.2,
                },
                Share {
                    form: CoastForm::BarrierAndLagoon,
                    weight: 0.8,
                },
            ],
            favour: Favour {
                cold: &[
                    k(-39., 0.05),
                    k(-30., 0.2),
                    k(-19., 0.9),
                    k(1., 1.),
                    k(7., 0.5),
                ],
                relief: &[k(10., 1.), k(80., 0.6), k(250., 0.1), k(600., 0.02)],
                margin: MarginFavour {
                    continental: 0.6,
                    rifted: 1.2,
                    shelf_chain: 0.6,
                    oceanic_island: 0.2,
                },
            },
            teachers: "Outer Banks at Cape Hatteras (OSM coastline, 50 km); Carolinas \
                (Natural Earth 10 m land); see docs/COAST-PROFILES-PLAN.md",
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::past::{GreatCold, PastControls};

    #[test]
    fn a_severer_great_cold_carves_fjords_nearer_the_equator() {
        let fjord = |glaciation: f64, latitude: f64| {
            let cold = GreatCold {
                past: PastControls {
                    glaciation,
                    ..Default::default()
                },
                ..Default::default()
            };
            CoastForm::Fjord.item().weight(&CoastGround {
                cold_c: Some(cold.air_c(latitude)),
                relief_m: Some(900.),
                margin: Margin::Continental,
                parent: None,
            })
        };
        assert!(fjord(0.8, 35.) > 0.5, "{}", fjord(0.8, 35.));
        assert_eq!(fjord(0.35, 35.), 0.);
        assert_eq!(fjord(0., 55.), 0.);
        assert!(
            fjord(0., 75.) > 0.5,
            "polar ice carves fjords without a great cold"
        );
    }

    #[test]
    fn coast_forms_keep_the_catalogue_contract() {
        assert_eq!(atlas_catalogue::check_closed::<CoastForm>(), Ok(()));
    }

    #[test]
    fn cold_high_ground_favours_fjords_and_warm_low_ground_barriers() {
        let odds = |latitude: f64, relief_m: f64| {
            let ground = CoastGround {
                cold_c: Some(GreatCold::default().air_c(latitude)),
                relief_m: Some(relief_m),
                margin: Margin::Rifted,
                parent: None,
            };
            let odds = COAST_FORMS.odds(&ground);
            let share = |form| {
                odds.iter()
                    .filter(|(i, _)| i.entry.key == form)
                    .map(|(_, s)| *s)
                    .sum::<f64>()
            };
            (share(CoastForm::Fjord), share(CoastForm::BarrierAndLagoon))
        };
        let (fjord, barrier) = odds(62., 900.);
        assert!(fjord > 0.5 && barrier < 0.05, "{fjord} {barrier}");
        let (fjord, barrier) = odds(30., 20.);
        assert!(fjord == 0. && barrier > 0.5, "{fjord} {barrier}");
    }

    #[test]
    fn a_parent_reach_limits_its_sub_reaches_to_its_children() {
        let ground = CoastGround {
            cold_c: Some(GreatCold::default().air_c(65.)),
            relief_m: Some(1_000.),
            margin: Margin::Continental,
            parent: Some(CoastForm::BarrierAndLagoon),
        };
        assert_eq!(CoastForm::Fjord.item().weight(&ground), 0.);
        assert!(CoastForm::HeadlandAndBay.item().weight(&ground) > 0.);
    }
}
