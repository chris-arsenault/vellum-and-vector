//! Coast forms: the kinds of coast a reach can be, each with the character continents
//! shapes it by (ADR 0027).
//!
//! A form's figures are read at physical lengths, so one form gives a world its
//! world-scale organisation and a refined region its regional organisation. A form also
//! names the forms its finer sub-reaches take, and the causes that favour it. Choosing
//! another form for a reach, or changing a figure here, is how a coast is given a
//! different character; the coast process does not change.
use crate::figures::{facet, k, ramp, Figured, NONE, ONE};
pub use crate::figures::{Facet, IslandFigures, Knot, MotifFigures, RoughnessFigures};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_chance::profile::Variation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A kind of coast.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum CoastForm {
    Fjord,
    SkerryStrandflat,
    Ria,
    Dalmatian,
    HeadlandAndBay,
    Cliffed,
    BarrierAndLagoon,
    ReefFringed,
    SteamFractured,
    Breached,
    Crystalline,
}
impl CoastForm {
    pub const ALL: [Self; 11] = [
        Self::Fjord,
        Self::SkerryStrandflat,
        Self::Ria,
        Self::Dalmatian,
        Self::HeadlandAndBay,
        Self::Cliffed,
        Self::BarrierAndLagoon,
        Self::ReefFringed,
        Self::SteamFractured,
        Self::Breached,
        Self::Crystalline,
    ];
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
    /// Weight by how far the rock's grain runs along the shore, from nought (across it)
    /// to one (along it). Where no grain is known a form that asks for one is not drawn.
    pub concordance: &'static [Knot],
    pub margin: MarginFavour,
    /// The wonder that makes this form; none for a form the earth makes alone.
    pub wonder: Option<Wonder>,
}

/// A meeting of crafts that remakes a coast whatever it was (docs/lore/magic.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Wonder {
    /// Fire meeting Pressure on a shore.
    Steam,
    /// Aurora meeting Pressure on a shore.
    Breach,
    /// Aurora's charged ice and rime resting on a shore.
    Crystal,
}

/// How strongly each wonder works on a reach, each from nought to one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Wonders {
    pub steam: f64,
    pub breach: f64,
    pub crystal: f64,
}
impl Wonders {
    pub fn of(&self, wonder: Wonder) -> f64 {
        match wonder {
            Wonder::Steam => self.steam,
            Wonder::Breach => self.breach,
            Wonder::Crystal => self.crystal,
        }
    }
    pub fn strongest(&self) -> f64 {
        self.steam.max(self.breach).max(self.crystal)
    }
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
    /// How far the rock's grain runs along the shore, from nought to one, where the
    /// rock is known.
    pub concordance: Option<f64>,
    pub margin: Margin,
    /// The form of the coarser reach this one refines, if there is one.
    pub parent: Option<CoastForm>,
    /// The wonders working on the shore, where the crafts are known.
    #[serde(default)]
    pub wonders: Wonders,
}
impl Inputs for CoastGround {
    fn typical() -> Self {
        Self {
            cold_c: Some(-23.),
            relief_m: Some(300.),
            concordance: Some(0.5),
            margin: Margin::Continental,
            parent: None,
            wonders: Wonders::default(),
        }
    }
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
}

impl Figured for CoastFormFacts {
    fn roughness(&self) -> &RoughnessFigures {
        &self.roughness
    }
    fn inlets(&self) -> &MotifFigures {
        &self.inlets
    }
    fn capes(&self) -> &MotifFigures {
        &self.capes
    }
    fn bodies(&self) -> &IslandFigures {
        &self.islands
    }
    fn variation(&self) -> Variation {
        Variation {
            spread: self.spread,
            coupling: self.coupling,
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
        let concordance = match g.concordance {
            Some(c) => ramp(f.concordance, c),
            None if f.concordance.is_empty() => 1.,
            None => 0.,
        };
        let ground = cold * relief * concordance * margin;
        match f.wonder {
            // A wonder remakes the coast whatever form it had before, so the parent
            // reach's form does not limit it.
            Some(w) => ground * g.wonders.of(w),
            // The earth's forms give way where a wonder works.
            None => ground * parent * (1. - g.wonders.strongest()),
        }
    }
}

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
                amplitude: &[
                    k(500., 0.2147),
                    k(2_000., 0.4780),
                    k(8_000., 1.2144),
                    k(16_000., 2.2562),
                    k(32_000., 0.1960),
                    k(128_000., 0.1387),
                    k(256_000., 0.1080),
                ],
                cusp: &[k(1., 0.3)],
                skew: NONE,
                patchiness: &[k(1., 0.5)],
                grain: &[k(1., 1.5)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.1133),
                    k(2_000., 0.2286),
                    k(8_000., 0.3769),
                    k(16_000., 0.4522),
                    k(32_000., 0.0670),
                    k(128_000., 0.0600),
                    k(256_000., 0.0600),
                ],
                aspect: &[k(300., 1.5), k(2_000., 3.), k(20_000., 5.)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.55)],
                wander: &[k(1., 0.15)],
                lean: &[k(1., 0.4)],
                grain: &[k(1., 0.5)],
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.1198),
                    k(2_000., 0.1130),
                    k(8_000., 0.0942),
                    k(16_000., 0.1210),
                    k(32_000., 0.0156),
                    k(128_000., 0.0257),
                    k(256_000., 0.0330),
                ],
                aspect: &[k(1., 1.5)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.4)],
                wander: &[k(1., 0.2)],
                lean: &[k(1., 0.2)],
                grain: &[k(1., 0.3)],
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 0.5592),
                    k(2_000., 0.0287),
                    k(8_000., 0.0012),
                    k(16_000., 0.0002),
                    k(32_000., 0.0055),
                    k(128_000., 0.0148),
                    k(256_000., 0.0244),
                ],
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
                    weight: 0.6,
                },
                Share {
                    form: CoastForm::SkerryStrandflat,
                    weight: 0.25,
                },
                Share {
                    form: CoastForm::HeadlandAndBay,
                    weight: 0.15,
                },
            ],
            favour: Favour {
                cold: &[k(-25., 1.), k(-19., 0.4), k(-13., 0.)],
                relief: &[k(100., 0.05), k(400., 0.5), k(900., 1.)],
                concordance: &[],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 1.,
                    shelf_chain: 0.5,
                    oceanic_island: 0.3,
                },
                wonder: None,
            },
            teachers: "Western Norway at Sognefjord (OSM coastline, 50 km); Norwegian coast \
                (Natural Earth 10 m land); see docs/shape-profiles.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::SkerryStrandflat, "Skerry coast").about(
                "A low platform scoured by ice and risen from the sea, its edge broken \
                 into a belt of thousands of rocky islets and crossing channels.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 0.1002),
                    k(2_000., 0.1430),
                    k(8_000., 0.1984),
                    k(16_000., 0.2296),
                    k(32_000., 0.0445),
                    k(128_000., 0.0456),
                    k(256_000., 0.0516),
                ],
                cusp: &[k(1., 0.5)],
                skew: NONE,
                patchiness: &[k(1., 0.6)],
                grain: &[k(1., 1.2)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.1931),
                    k(2_000., 0.0983),
                    k(8_000., 0.0300),
                    k(16_000., 0.0300),
                    k(32_000., 0.0405),
                    k(128_000., 0.1101),
                    k(256_000., 0.1815),
                ],
                aspect: &[k(1., 1.4)],
                spread: &[k(1., 0.5)],
                taper: &[k(1., 0.5)],
                wander: &[k(1., 0.5)],
                lean: &[k(1., 0.3)],
                grain: &[k(1., 0.2)],
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.0766),
                    k(2_000., 0.0501),
                    k(8_000., 0.0196),
                    k(16_000., 0.0222),
                    k(32_000., 0.0971),
                    k(128_000., 0.0459),
                    k(256_000., 0.0315),
                ],
                aspect: &[k(1., 1.2)],
                spread: &[k(1., 0.5)],
                taper: &[k(1., 0.4)],
                wander: &[k(1., 0.5)],
                lean: &[k(1., 0.3)],
                grain: &[k(1., 0.2)],
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 0.8858),
                    k(2_000., 0.0668),
                    k(8_000., 0.0028),
                    k(16_000., 0.0007),
                    k(32_000., 0.0479),
                    k(128_000., 0.0734),
                    k(256_000., 0.1210),
                ],
                members: &[k(1., 6.)],
                offset: &[k(200., 2.), k(5_000., 1.)],
                spread: &[k(1., 2.5)],
                elongation: &[k(1., 1.7)],
                parallel: &[k(1., 0.2)],
                grain: &[k(1., 0.3)],
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 2.,
            children: &[
                Share {
                    form: CoastForm::SkerryStrandflat,
                    weight: 0.75,
                },
                Share {
                    form: CoastForm::Fjord,
                    weight: 0.25,
                },
            ],
            favour: Favour {
                cold: &[k(-25., 1.), k(-19., 0.4), k(-13., 0.)],
                relief: &[k(60., 1.), k(300., 0.4), k(800., 0.05)],
                concordance: &[],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 0.6,
                    shelf_chain: 1.5,
                    oceanic_island: 0.2,
                },
                wonder: None,
            },
            teachers: "Stockholm outer archipelago (OSM coastline, 50 km); Bohuslän to \
                Stockholm (Natural Earth 10 m land); see docs/shape-profiles.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::Ria, "Ria coast").about(
                "River valleys drowned by a rising sea, never glaciated: funnel-shaped \
                 inlets that branch like the drainage they were, between ridges whose \
                 drowned hilltops stand as islands.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 0.0943),
                    k(2_000., 0.0857),
                    k(8_000., 0.0769),
                    k(16_000., 0.0722),
                    k(32_000., 0.0676),
                    k(128_000., 0.0600),
                    k(256_000., 0.0600),
                ],
                cusp: &[k(1., 0.4)],
                skew: NONE,
                patchiness: &[k(1., 0.4)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.0221),
                    k(2_000., 0.0157),
                    k(8_000., 0.0079),
                    k(16_000., 0.0047),
                    k(32_000., 0.0659),
                    k(128_000., 0.0857),
                    k(256_000., 0.1101),
                ],
                aspect: &[k(300., 1.2), k(5_000., 2.5), k(20_000., 3.)],
                spread: &[k(1., 0.5)],
                taper: &[k(1., 0.85)],
                wander: &[k(1., 0.35)],
                lean: &[k(1., 0.1)],
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.1632),
                    k(2_000., 0.1230),
                    k(8_000., 0.1113),
                    k(16_000., 0.1113),
                    k(32_000., 0.0642),
                    k(128_000., 0.0389),
                    k(256_000., 0.0303),
                ],
                aspect: &[k(1., 1.)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.4)],
                wander: &[k(1., 0.3)],
                lean: NONE,
                grain: NONE,
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 0.0761),
                    k(2_000., 0.0027),
                    k(8_000., 0.0000),
                    k(16_000., 0.0000),
                    k(32_000., 0.0045),
                    k(128_000., 0.0045),
                    k(256_000., 0.0045),
                ],
                members: &[k(1., 2.)],
                offset: &[k(1., 1.2)],
                spread: &[k(1., 1.)],
                elongation: &[k(1., 1.6)],
                parallel: &[k(1., 0.3)],
                grain: NONE,
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 0.6,
            children: &[
                Share {
                    form: CoastForm::Ria,
                    weight: 0.7,
                },
                Share {
                    form: CoastForm::HeadlandAndBay,
                    weight: 0.3,
                },
            ],
            favour: Favour {
                cold: &[
                    k(-25., 0.),
                    k(-19., 0.5),
                    k(-10., 1.),
                    k(0., 0.6),
                    k(7., 0.3),
                ],
                relief: &[k(40., 0.2), k(200., 1.), k(800., 0.5)],
                concordance: &[k(0.4, 1.), k(0.8, 0.3)],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 1.2,
                    shelf_chain: 0.5,
                    oceanic_island: 0.3,
                },
                wonder: None,
            },
            teachers: "Rías de Arousa and Pontevedra, Galicia (OSM coastline, 50 km); \
                Galicia (Natural Earth 10 m land); see docs/shape-profiles.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::Dalmatian, "Dalmatian coast").about(
                "Folded ridges running along the coast, drowned: long narrow islands and \
                 inlets parallel to the shore, separated by straight sounds.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 0.5024),
                    k(2_000., 0.7968),
                    k(8_000., 1.2616),
                    k(16_000., 1.5866),
                    k(32_000., 0.0134),
                    k(128_000., 0.0079),
                    k(256_000., 0.0061),
                ],
                cusp: &[k(1., 0.2)],
                skew: NONE,
                patchiness: &[k(1., 0.3)],
                grain: &[k(1., 6.)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.0867),
                    k(2_000., 0.1601),
                    k(8_000., 0.2456),
                    k(16_000., 0.2452),
                    k(32_000., 0.0300),
                    k(128_000., 0.0300),
                    k(256_000., 0.0300),
                ],
                aspect: &[k(1., 3.)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.6)],
                wander: &[k(1., 0.05)],
                lean: NONE,
                grain: &[k(1., 0.95)],
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 1.1668),
                    k(2_000., 0.2917),
                    k(8_000., 0.0606),
                    k(16_000., 0.0222),
                    k(32_000., 0.3307),
                    k(128_000., 0.3307),
                    k(256_000., 0.3307),
                ],
                aspect: &[k(1., 3.5)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.4)],
                wander: &[k(1., 0.05)],
                lean: NONE,
                grain: &[k(1., 0.95)],
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 0.0236),
                    k(2_000., 0.0389),
                    k(8_000., 0.0554),
                    k(16_000., 0.0546),
                    k(32_000., 0.0421),
                    k(128_000., 0.0824),
                    k(256_000., 0.1359),
                ],
                members: &[k(1., 3.)],
                offset: &[k(1., 1.)],
                spread: &[k(1., 1.)],
                elongation: &[k(1., 4.5)],
                parallel: NONE,
                grain: &[k(1., 0.95)],
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 0.5,
            children: &[
                Share {
                    form: CoastForm::Dalmatian,
                    weight: 0.7,
                },
                Share {
                    form: CoastForm::HeadlandAndBay,
                    weight: 0.3,
                },
            ],
            favour: Favour {
                cold: &[k(-25., 0.1), k(-15., 1.)],
                relief: &[k(100., 0.3), k(400., 1.)],
                concordance: &[k(0.6, 0.), k(0.85, 1.)],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 0.5,
                    shelf_chain: 0.3,
                    oceanic_island: 0.,
                },
                wonder: None,
            },
            teachers: "Zadar and Dugi Otok, Croatia (OSM coastline, 50 km); Croatian coast \
                (Natural Earth 10 m land); see docs/shape-profiles.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::HeadlandAndBay, "Headland and bay coast").about(
                "Rock coast worn by waves: sharp headlands of hard rock between rounded \
                 bays in softer ground, with stacks and coves.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 0.0146),
                    k(2_000., 0.0095),
                    k(8_000., 0.0057),
                    k(16_000., 0.0042),
                    k(32_000., 0.0897),
                    k(128_000., 0.1284),
                    k(256_000., 0.1649),
                ],
                cusp: &[k(1., 0.85)],
                skew: &[k(1., 0.2)],
                patchiness: &[k(1., 0.4)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.0935),
                    k(2_000., 0.1669),
                    k(8_000., 0.3176),
                    k(16_000., 0.4077),
                    k(32_000., 0.0709),
                    k(128_000., 0.3176),
                    k(256_000., 0.6723),
                ],
                aspect: &[k(1., 0.6)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.9)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.0603),
                    k(2_000., 0.0408),
                    k(8_000., 0.0255),
                    k(16_000., 0.0198),
                    k(32_000., 0.1200),
                    k(128_000., 0.1200),
                    k(256_000., 0.1200),
                ],
                aspect: &[k(1., 0.9)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.3)],
                wander: &[k(1., 0.2)],
                lean: NONE,
                grain: NONE,
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 0.2515),
                    k(2_000., 0.0045),
                    k(8_000., 0.0002),
                    k(16_000., 0.0000),
                    k(32_000., 0.0601),
                    k(128_000., 0.1633),
                    k(256_000., 0.2693),
                ],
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
                    weight: 0.5,
                },
                Share {
                    form: CoastForm::Ria,
                    weight: 0.15,
                },
                Share {
                    form: CoastForm::Dalmatian,
                    weight: 0.15,
                },
                Share {
                    form: CoastForm::Cliffed,
                    weight: 0.1,
                },
                Share {
                    form: CoastForm::BarrierAndLagoon,
                    weight: 0.1,
                },
            ],
            favour: Favour {
                cold: &[k(-32., 0.4), k(-19., 1.)],
                relief: &[k(30., 0.2), k(150., 1.)],
                concordance: &[],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 1.,
                    shelf_chain: 1.,
                    oceanic_island: 1.,
                },
                wonder: None,
            },
            teachers: "West Cornwall and Brittany (OSM coastline, 50 km; Natural Earth 10 m \
                land); see docs/shape-profiles.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::Cliffed, "Cliffed coast").about(
                "A rising coast meeting deep water: a long, nearly straight line of cliffs \
                 with few bays, small pocket coves, stacks and raised terraces.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 0.0289),
                    k(2_000., 0.0422),
                    k(8_000., 0.0668),
                    k(16_000., 0.0921),
                    k(32_000., 0.0033),
                    k(128_000., 0.0036),
                    k(256_000., 0.0036),
                ],
                cusp: &[k(1., 0.7)],
                skew: &[k(1., 0.3)],
                patchiness: &[k(1., 0.3)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.0150),
                    k(2_000., 0.0069),
                    k(8_000., 0.0045),
                    k(16_000., 0.0045),
                    k(32_000., 0.0100),
                    k(128_000., 0.0100),
                    k(256_000., 0.0100),
                ],
                aspect: &[k(1., 0.5)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.9)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.0428),
                    k(2_000., 0.0119),
                    k(8_000., 0.0047),
                    k(16_000., 0.0037),
                    k(32_000., 0.0165),
                    k(128_000., 0.0061),
                    k(256_000., 0.0037),
                ],
                aspect: &[k(1., 0.6)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.3)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 0.0561),
                    k(2_000., 0.0011),
                    k(8_000., 0.0003),
                    k(16_000., 0.0002),
                    k(32_000., 0.0396),
                    k(128_000., 0.1380),
                    k(256_000., 0.2579),
                ],
                members: &[k(1., 2.)],
                offset: &[k(1., 1.5)],
                spread: &[k(1., 1.)],
                elongation: &[k(1., 1.8)],
                parallel: &[k(1., 0.4)],
                grain: NONE,
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 0.15,
            children: &[
                Share {
                    form: CoastForm::Cliffed,
                    weight: 0.7,
                },
                Share {
                    form: CoastForm::HeadlandAndBay,
                    weight: 0.3,
                },
            ],
            favour: Favour {
                cold: &[k(-25., 0.1), k(-15., 1.)],
                relief: &[k(200., 0.), k(600., 0.6), k(1_200., 1.)],
                concordance: &[],
                margin: MarginFavour {
                    continental: 0.8,
                    rifted: 1.5,
                    shelf_chain: 0.2,
                    oceanic_island: 0.8,
                },
                wonder: None,
            },
            teachers: "Big Sur, central California (OSM coastline, 50 km); central \
                California (Natural Earth 10 m land); see docs/shape-profiles.md",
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
                facet: NONE,
                facets: &[],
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
                concordance: &[],
                margin: MarginFavour {
                    continental: 0.6,
                    rifted: 1.2,
                    shelf_chain: 0.6,
                    oceanic_island: 0.2,
                },
                wonder: None,
            },
            teachers: "Outer Banks at Cape Hatteras (OSM coastline, 50 km); Carolinas \
                (Natural Earth 10 m land); see docs/shape-profiles.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::ReefFringed, "Reef-fringed coast").about(
                "A warm coast ringed by reef: a rim of reef and islets offshore with a \
                 lagoon between it and the beach, broken by passes.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.05), k(5_000., 0.04), k(100_000., 0.03)],
                cusp: &[k(1., 0.3)],
                skew: NONE,
                patchiness: &[k(1., 0.4)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.0044),
                    k(2_000., 0.0056),
                    k(8_000., 0.0085),
                    k(16_000., 0.0110),
                    k(32_000., 0.0200),
                    k(128_000., 0.0200),
                    k(256_000., 0.0200),
                ],
                aspect: &[k(1., 0.8)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.7)],
                wander: &[k(1., 0.2)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.0042),
                    k(2_000., 0.0012),
                    k(8_000., 0.0004),
                    k(16_000., 0.0002),
                    k(32_000., 0.0090),
                    k(128_000., 0.0090),
                    k(256_000., 0.0090),
                ],
                aspect: &[k(1., 0.8)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.4)],
                wander: &[k(1., 0.2)],
                lean: NONE,
                grain: NONE,
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 0.0362),
                    k(2_000., 0.0060),
                    k(8_000., 0.0003),
                    k(16_000., 0.0001),
                    k(32_000., 0.0951),
                    k(128_000., 0.0212),
                    k(256_000., 0.0100),
                ],
                members: &[k(1., 8.)],
                offset: &[k(300., 3.), k(3_000., 0.8)],
                spread: &[k(1., 1.5)],
                elongation: &[k(300., 2.), k(3_000., 6.)],
                parallel: ONE,
                grain: NONE,
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 1.5,
            children: &[
                Share {
                    form: CoastForm::ReefFringed,
                    weight: 0.8,
                },
                Share {
                    form: CoastForm::BarrierAndLagoon,
                    weight: 0.2,
                },
            ],
            favour: Favour {
                cold: &[k(-8., 0.), k(-2., 1.)],
                relief: &[],
                concordance: &[],
                margin: MarginFavour {
                    continental: 0.3,
                    rifted: 0.3,
                    shelf_chain: 0.6,
                    oceanic_island: 3.,
                },
                wonder: None,
            },
            teachers: "Bora Bora, Society Islands (OSM coastline, 50 km); Society Islands \
                (Natural Earth 10 m land); see docs/shape-profiles.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::SteamFractured, "Steam-fractured coast").about(
                "Where Fire's heat meets Pressure's sea the rock steams apart along two or \
                 three families of fractures: an angular coast of straight-walled channels \
                 and bays, shattered into archipelagos of blocks.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 1.3737),
                    k(2_000., 0.7949),
                    k(8_000., 0.4589),
                    k(16_000., 0.3483),
                    k(32_000., 0.6339),
                    k(128_000., 1.2831),
                    k(256_000., 1.8669),
                ],
                cusp: &[k(1., 0.5)],
                skew: NONE,
                patchiness: &[k(1., 0.5)],
                grain: ONE,
                facet: &[k(1., 0.85)],
                facets: &[facet(0.), facet(1.1), facet(2.2)],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.4489),
                    k(2_000., 0.6774),
                    k(8_000., 0.9415),
                    k(16_000., 1.0063),
                    k(32_000., 0.0597),
                    k(128_000., 0.0500),
                    k(256_000., 0.0500),
                ],
                aspect: &[k(1., 3.)],
                spread: &[k(1., 0.5)],
                taper: &[k(1., 0.9)],
                wander: NONE,
                lean: NONE,
                grain: &[k(1., 0.9)],
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.0337),
                    k(2_000., 0.0499),
                    k(8_000., 0.0683),
                    k(16_000., 0.0730),
                    k(32_000., 0.0215),
                    k(128_000., 0.0180),
                    k(256_000., 0.0180),
                ],
                aspect: &[k(1., 1.2)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.9)],
                wander: NONE,
                lean: NONE,
                grain: &[k(1., 0.9)],
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 1.3279),
                    k(2_000., 0.2445),
                    k(8_000., 0.0397),
                    k(16_000., 0.0138),
                    k(32_000., 0.2901),
                    k(128_000., 0.0675),
                    k(256_000., 0.0409),
                ],
                members: &[k(1., 6.)],
                offset: &[k(1., 0.6)],
                spread: &[k(1., 1.5)],
                elongation: &[k(1., 1.4)],
                parallel: NONE,
                grain: &[k(1., 0.9)],
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 0.5,
            children: &[
                Share {
                    form: CoastForm::SteamFractured,
                    weight: 0.8,
                },
                Share {
                    form: CoastForm::Cliffed,
                    weight: 0.2,
                },
            ],
            favour: Favour {
                cold: &[],
                relief: &[],
                concordance: &[],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 1.,
                    shelf_chain: 1.,
                    oceanic_island: 1.,
                },
                wonder: Some(Wonder::Steam),
            },
            teachers: "Synthetic: a margin cut along three fracture families at every \
                length into channels, angular bays and blocks (shape_forms teach); see \
                docs/shape-profiles.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::Breached, "Breached coast").about(
                "Where Aurora's ice meets Pressure's sea, bowls are punched through the \
                 margin: rounded enclosed seas joined to the ocean and to each other by \
                 narrow throats, their seaward rims left as arcs of islets.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 0.1468),
                    k(2_000., 0.0540),
                    k(8_000., 0.0199),
                    k(16_000., 0.0120),
                    k(32_000., 0.0312),
                    k(128_000., 0.0514),
                    k(256_000., 0.0659),
                ],
                cusp: NONE,
                skew: NONE,
                patchiness: &[k(1., 0.3)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.0467),
                    k(2_000., 0.1234),
                    k(8_000., 0.2368),
                    k(16_000., 0.2713),
                    k(32_000., 0.0177),
                    k(128_000., 0.0162),
                    k(256_000., 0.0162),
                ],
                aspect: &[k(1., 1.3)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 3.)],
                wander: &[k(1., 0.2)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.0734),
                    k(2_000., 0.0270),
                    k(8_000., 0.0099),
                    k(16_000., 0.0060),
                    k(32_000., 0.0330),
                    k(128_000., 0.0121),
                    k(256_000., 0.0074),
                ],
                aspect: &[k(1., 0.8)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.5)],
                wander: &[k(1., 0.2)],
                lean: NONE,
                grain: NONE,
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 0.0367),
                    k(2_000., 0.0268),
                    k(8_000., 0.0173),
                    k(16_000., 0.0131),
                    k(32_000., 0.0113),
                    k(128_000., 0.0047),
                    k(256_000., 0.0037),
                ],
                members: &[k(1., 5.)],
                offset: &[k(1., 0.8)],
                spread: &[k(1., 2.)],
                elongation: &[k(1., 3.)],
                parallel: ONE,
                grain: NONE,
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 0.4,
            children: &[
                Share {
                    form: CoastForm::Breached,
                    weight: 0.8,
                },
                Share {
                    form: CoastForm::HeadlandAndBay,
                    weight: 0.2,
                },
            ],
            favour: Favour {
                cold: &[],
                relief: &[],
                concordance: &[],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 1.,
                    shelf_chain: 1.,
                    oceanic_island: 1.,
                },
                wonder: Some(Wonder::Breach),
            },
            teachers: "Synthetic: a margin punched by chains of round bowls at every length, \
                joined by throats, their seaward rims left as islets (shape_forms teach); \
                see docs/shape-profiles.md",
        },
        CoastFormFacts {
            entry: Entry::new(CoastForm::Crystalline, "Crystalline coast").about(
                "Where Aurora's charged ice rests on the shore the rock grows and splits as \
                 crystal: a faceted coast whose bays and capes repeat two cleavage angles \
                 at every length, with prismatic headlands and needle islets along the \
                 cleavage.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 0.5798),
                    k(2_000., 0.5577),
                    k(8_000., 0.5356),
                    k(16_000., 0.5245),
                    k(32_000., 0.5135),
                    k(128_000., 0.4953),
                    k(256_000., 0.4953),
                ],
                cusp: &[k(1., 0.3)],
                skew: NONE,
                patchiness: &[k(1., 0.3)],
                grain: ONE,
                facet: ONE,
                facets: &[facet(0.), facet(1.309)],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.5151),
                    k(2_000., 0.8492),
                    k(8_000., 1.2573),
                    k(16_000., 1.3438),
                    k(32_000., 0.0797),
                    k(128_000., 0.0668),
                    k(256_000., 0.0668),
                ],
                aspect: &[k(1., 0.9)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.6)],
                wander: NONE,
                lean: NONE,
                grain: ONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.0623),
                    k(2_000., 0.1027),
                    k(8_000., 0.1521),
                    k(16_000., 0.1625),
                    k(32_000., 0.3037),
                    k(128_000., 0.1543),
                    k(256_000., 0.1202),
                ],
                aspect: &[k(1., 2.5)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.3)],
                wander: NONE,
                lean: NONE,
                grain: ONE,
            },
            islands: IslandFigures {
                rate: &[
                    k(500., 0.0792),
                    k(2_000., 0.0360),
                    k(8_000., 0.0144),
                    k(16_000., 0.0082),
                    k(32_000., 0.0704),
                    k(128_000., 0.0445),
                    k(256_000., 0.0445),
                ],
                members: &[k(1., 3.)],
                offset: &[k(1., 0.8)],
                spread: &[k(1., 1.5)],
                elongation: &[k(1., 6.)],
                parallel: NONE,
                grain: ONE,
            },
            spread: 0.3,
            coupling: 0.6,
            lowland: 0.3,
            children: &[
                Share {
                    form: CoastForm::Crystalline,
                    weight: 0.8,
                },
                Share {
                    form: CoastForm::Cliffed,
                    weight: 0.2,
                },
            ],
            favour: Favour {
                cold: &[],
                relief: &[],
                concordance: &[],
                margin: MarginFavour {
                    continental: 1.,
                    rifted: 1.,
                    shelf_chain: 1.,
                    oceanic_island: 1.,
                },
                wonder: Some(Wonder::Crystal),
            },
            teachers: "Synthetic: a margin built and cut by prisms along two cleavage \
                bearings at every length (shape_forms teach); see \
                docs/shape-profiles.md",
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
                concordance: None,
                margin: Margin::Continental,
                parent: None,
                wonders: Wonders::default(),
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
                concordance: None,
                margin: Margin::Rifted,
                parent: None,
                wonders: Wonders::default(),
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
    fn ridges_along_the_shore_drown_into_a_dalmatian_coast_and_across_it_into_rias() {
        let share = |concordance: f64, form| {
            let ground = CoastGround {
                cold_c: Some(GreatCold::default().air_c(40.)),
                relief_m: Some(500.),
                concordance: Some(concordance),
                margin: Margin::Continental,
                parent: None,
                wonders: Wonders::default(),
            };
            COAST_FORMS
                .odds(&ground)
                .iter()
                .filter(|(i, _)| i.entry.key == form)
                .map(|(_, s)| *s)
                .sum::<f64>()
        };
        let (along, across) = (0.95, 0.1);
        assert!(share(along, CoastForm::Dalmatian) > 0.2);
        assert_eq!(share(across, CoastForm::Dalmatian), 0.);
        assert!(
            share(across, CoastForm::Ria) > share(along, CoastForm::Ria) + 0.1,
            "{} {}",
            share(across, CoastForm::Ria),
            share(along, CoastForm::Ria)
        );
    }

    #[test]
    fn a_wonder_remakes_a_coast_whatever_form_it_had() {
        let share = |steam: f64, form| {
            let ground = CoastGround {
                cold_c: Some(GreatCold::default().air_c(65.)),
                relief_m: Some(1_000.),
                concordance: None,
                margin: Margin::Continental,
                parent: Some(CoastForm::Fjord),
                wonders: Wonders {
                    steam,
                    ..Wonders::default()
                },
            };
            COAST_FORMS
                .odds(&ground)
                .iter()
                .filter(|(i, _)| i.entry.key == form)
                .map(|(_, s)| *s)
                .sum::<f64>()
        };
        assert_eq!(share(0., CoastForm::SteamFractured), 0.);
        assert!(share(0.5, CoastForm::SteamFractured) > 0.3);
        assert_eq!(share(1., CoastForm::SteamFractured), 1.);
        assert_eq!(share(0., CoastForm::Breached), 0.);
    }

    #[test]
    fn a_parent_reach_limits_its_sub_reaches_to_its_children() {
        let ground = CoastGround {
            cold_c: Some(GreatCold::default().air_c(65.)),
            relief_m: Some(1_000.),
            concordance: None,
            margin: Margin::Continental,
            parent: Some(CoastForm::BarrierAndLagoon),
            wonders: Wonders::default(),
        };
        assert_eq!(CoastForm::Fjord.item().weight(&ground), 0.);
        assert!(CoastForm::HeadlandAndBay.item().weight(&ground) > 0.);
    }
}
