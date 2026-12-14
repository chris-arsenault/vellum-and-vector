//! Cascade forms: the kinds of waterfall, cataract and rapids a river can fall over, each
//! with the character of the two lines it owns (ADR 0027, ADR 0032).
//!
//! A cascade is a point on its river at most scales. Where a map resolves it, it owns two
//! lines: the brink, where the river leaves the lip, and the walls of the gorge the falls
//! cut back downstream. Above the river's width both follow the process: the brink is
//! bowed across the channel and split by its islands, the gorge follows the river's course.
//! Below it, each form shapes them with the organisation its rock and recession give.
//!
//! Each line keeps rock on its left, as a rim keeps its platform: the brink has the lip
//! upstream on its left, so inlets are notches the falls have cut back into the lip and
//! capes are ribs of rock reaching downstream; a gorge wall has the plateau on its left, so
//! inlets are alcoves and side slots, capes are spurs, and bodies are rock islets standing
//! in the gorge. The grain runs along each line.
use crate::figures::{facet, k, ramp, Figured, IslandFigures, Knot, MotifFigures};
use crate::figures::{RoughnessFigures, NONE, ONE};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_chance::profile::Variation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::f64::consts::FRAC_PI_2;

/// A kind of waterfall, cataract or rapids.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum CascadeForm {
    Horseshoe,
    Curtain,
    SteppedCataract,
    LedgeRapids,
}
impl CascadeForm {
    pub const ALL: [Self; 4] = [
        Self::Horseshoe,
        Self::Curtain,
        Self::SteppedCataract,
        Self::LedgeRapids,
    ];
}

/// What the cascade is on its river.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CascadeKind {
    /// One fall.
    Fall,
    /// One ledge of a cataract the map resolves into its steps.
    Step,
    /// A run of steps not yet resolved into them.
    Cataract,
}

/// The figures of one line a cascade owns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LineFigures {
    pub roughness: RoughnessFigures,
    pub inlets: MotifFigures,
    pub capes: MotifFigures,
    /// Rock left standing apart beyond the line.
    pub bodies: IslandFigures,
    /// Spread of the log of one cascade's traits about the form's figures.
    pub spread: f64,
    /// From nought to one: how far a cascade's traits rise and fall together.
    pub coupling: f64,
}

impl Figured for LineFigures {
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
        &self.bodies
    }
    fn variation(&self) -> Variation {
        Variation {
            spread: self.spread,
            coupling: self.coupling,
        }
    }
}

/// How each kind of cascade weighs a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct KindFavour {
    pub fall: f64,
    pub step: f64,
    pub cataract: f64,
}

/// The causes that favour a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CascadeFavour {
    pub kind: KindFavour,
    /// Weight by the height the river falls, in metres.
    pub drop: &'static [Knot],
    /// Weight by the river's width at the brink, in metres.
    pub width: &'static [Knot],
    /// Weight by the lip rock's competence, from nought to one.
    pub resistance: &'static [Knot],
}

/// One [`CascadeForm`] of [`CASCADE_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct CascadeFormFacts {
    #[serde(flatten)]
    pub entry: Entry<CascadeForm>,
    /// The line the river leaves the lip along.
    pub brink: LineFigures,
    /// The walls of the gorge the falls cut back downstream.
    pub gorge: LineFigures,
    /// How far the brink bows back upstream at its middle, as a share of the river's width
    /// at full competence: where the flow is concentrated the lip retreats fastest.
    pub bow: f64,
    pub favour: CascadeFavour,
    /// Where the figures were read from.
    pub teachers: &'static str,
}

impl CatalogueItem for CascadeFormFacts {
    type Key = CascadeForm;
    fn entry(&self) -> &Entry<CascadeForm> {
        &self.entry
    }
}
impl CatalogueKey for CascadeForm {
    type Item = CascadeFormFacts;
    fn catalogue() -> &'static Catalogue<CascadeFormFacts> {
        &CASCADE_FORMS
    }
}
impl Closed for CascadeForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// What is known where a cascade's form is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CascadeGround {
    pub kind: CascadeKind,
    pub drop_m: f64,
    pub width_m: f64,
    /// The lip rock's competence, from nought to one.
    pub resistance: f64,
}
impl Inputs for CascadeGround {
    fn typical() -> Self {
        Self {
            kind: CascadeKind::Fall,
            drop_m: 30.,
            width_m: 120.,
            resistance: 0.7,
        }
    }
}

impl Weighed<CascadeGround> for CascadeFormFacts {
    fn weight(&self, g: &CascadeGround) -> f64 {
        let f = &self.favour;
        let kind = match g.kind {
            CascadeKind::Fall => f.kind.fall,
            CascadeKind::Step => f.kind.step,
            CascadeKind::Cataract => f.kind.cataract,
        };
        kind * ramp(f.drop, g.drop_m) * ramp(f.width, g.width_m) * ramp(f.resistance, g.resistance)
    }
}

/// No rock stands apart from the line.
const NO_BODIES: IslandFigures = IslandFigures {
    rate: NONE,
    members: ONE,
    offset: ONE,
    spread: ONE,
    elongation: ONE,
    parallel: NONE,
    grain: NONE,
};

pub static CASCADE_FORMS: Catalogue<CascadeFormFacts> = Catalogue {
    id: "cascade-form",
    name: "Waterfalls, cataracts and rapids",
    about: "The kinds of fall a river can make: how the brink and the gorge below it are \
        organised at every length below the river's width, and what favours each.",
    items: &[
        CascadeFormFacts {
            entry: Entry::new(CascadeForm::Horseshoe, "Horseshoe falls").about(
                "A hard cap rock over soft beds: the plunge pool undercuts the soft rock, \
                 the cap breaks off in blocks, and the lip retreats fastest where the flow \
                 is deepest. The brink is a horseshoe with a notch at its head, and the falls \
                 leave a straight-walled recession gorge behind them.",
            ),
            brink: LineFigures {
                roughness: RoughnessFigures {
                    amplitude: &[
                        k(8., 0.0236),
                        k(32., 0.0312),
                        k(128., 0.0385),
                        k(512., 0.0423),
                        k(1024., 0.0544),
                        k(2048., 0.0698),
                    ],
                    cusp: &[k(1., 0.2)],
                    skew: NONE,
                    patchiness: &[k(1., 0.4)],
                    grain: ONE,
                    facet: &[k(8., 0.4), k(64., 0.15), k(256., 0.)],
                    facets: &[facet(0.), facet(FRAC_PI_2)],
                },
                inlets: MotifFigures {
                    rate: &[
                        k(8., 0.0847),
                        k(32., 0.0770),
                        k(128., 0.0779),
                        k(512., 0.1417),
                        k(1024., 0.1104),
                        k(2048., 0.0860),
                    ],
                    aspect: &[k(16., 0.5), k(512., 0.7)],
                    spread: &[k(1., 0.3)],
                    taper: &[k(1., 0.9)],
                    wander: &[k(1., 0.1)],
                    lean: NONE,
                    grain: NONE,
                },
                capes: MotifFigures {
                    rate: &[
                        k(8., 0.0776),
                        k(32., 0.0439),
                        k(128., 0.0228),
                        k(512., 0.0115),
                        k(1024., 0.0090),
                        k(2048., 0.0070),
                    ],
                    aspect: &[k(1., 0.5)],
                    spread: &[k(1., 0.3)],
                    taper: &[k(1., 0.6)],
                    wander: &[k(1., 0.1)],
                    lean: NONE,
                    grain: NONE,
                },
                bodies: NO_BODIES,
                spread: 0.3,
                coupling: 0.5,
            },
            gorge: LineFigures {
                roughness: RoughnessFigures {
                    amplitude: &[k(8., 0.05), k(128., 0.03), k(512., 0.02)],
                    cusp: &[k(1., 0.3)],
                    skew: NONE,
                    patchiness: &[k(1., 0.5)],
                    grain: ONE,
                    facet: &[k(8., 0.3), k(128., 0.1), k(512., 0.)],
                    facets: &[facet(0.), facet(FRAC_PI_2)],
                },
                inlets: MotifFigures {
                    rate: &[
                        k(8., 0.0138),
                        k(32., 0.0197),
                        k(128., 0.0304),
                        k(512., 0.0585),
                        k(1024., 0.0663),
                        k(2048., 0.0751),
                    ],
                    aspect: &[k(1., 0.6)],
                    spread: &[k(1., 0.3)],
                    taper: &[k(1., 0.8)],
                    wander: &[k(1., 0.1)],
                    lean: NONE,
                    grain: NONE,
                },
                capes: MotifFigures {
                    rate: &[
                        k(8., 0.0195),
                        k(32., 0.0152),
                        k(128., 0.0118),
                        k(512., 0.0092),
                        k(1024., 0.0081),
                        k(2048., 0.0072),
                    ],
                    aspect: &[k(1., 0.6)],
                    spread: &[k(1., 0.3)],
                    taper: &[k(1., 0.6)],
                    wander: &[k(1., 0.1)],
                    lean: NONE,
                    grain: NONE,
                },
                bodies: NO_BODIES,
                spread: 0.25,
                coupling: 0.5,
            },
            bow: 0.45,
            favour: CascadeFavour {
                kind: KindFavour {
                    fall: 1.,
                    step: 0.15,
                    cataract: 0.1,
                },
                drop: &[k(5., 0.1), k(20., 0.7), k(50., 1.)],
                width: &[k(10., 0.4), k(100., 1.), k(1_500., 0.6)],
                resistance: &[k(0.3, 0.05), k(0.55, 0.6), k(0.8, 1.)],
            },
            teachers: "Synthetic: amphitheatres cut back where the lip is already furthest \
                upstream, and blocks broken from a jointed cap (shape_forms teach); written \
                after Niagara's Horseshoe Falls (Lockport dolomite over Rochester shale) and \
                the straight walls of the Niagara Gorge",
        },
        CascadeFormFacts {
            entry: Entry::new(CascadeForm::Curtain, "Curtain falls").about(
                "A wide river over the edge of a jointed lava flow: a long, nearly straight \
                 lip, broken by islands into separate arms and notched by narrow chutes cut \
                 along the joints, falling into a slot gorge that zigzags as it follows one \
                 joint set and then the other.",
            ),
            brink: LineFigures {
                roughness: RoughnessFigures {
                    amplitude: &[
                        k(8., 0.2109),
                        k(32., 0.0995),
                        k(128., 0.0431),
                        k(512., 0.0157),
                        k(1024., 0.0122),
                        k(2048., 0.0095),
                    ],
                    cusp: &[k(1., 0.2)],
                    skew: NONE,
                    patchiness: &[k(1., 0.6)],
                    grain: ONE,
                    facet: &[k(8., 0.6), k(512., 0.4)],
                    facets: &[facet(0.), facet(1.05)],
                },
                inlets: MotifFigures {
                    rate: &[
                        k(8., 0.0262),
                        k(32., 0.0238),
                        k(128., 0.0238),
                        k(512., 0.0154),
                        k(1024., 0.0136),
                        k(2048., 0.0120),
                    ],
                    aspect: &[k(1., 1.8)],
                    spread: &[k(1., 0.4)],
                    taper: &[k(1., 0.8)],
                    wander: &[k(1., 0.05)],
                    lean: NONE,
                    grain: NONE,
                },
                capes: MotifFigures {
                    rate: &[
                        k(8., 0.0616),
                        k(32., 0.0262),
                        k(128., 0.0096),
                        k(512., 0.0032),
                        k(1024., 0.0022),
                        k(2048., 0.0015),
                    ],
                    aspect: &[k(1., 0.6)],
                    spread: &[k(1., 0.3)],
                    taper: &[k(1., 0.7)],
                    wander: &[k(1., 0.05)],
                    lean: NONE,
                    grain: NONE,
                },
                bodies: NO_BODIES,
                spread: 0.3,
                coupling: 0.5,
            },
            gorge: LineFigures {
                roughness: RoughnessFigures {
                    amplitude: &[
                        k(8., 0.0246),
                        k(32., 0.0246),
                        k(128., 0.0246),
                        k(512., 0.0246),
                        k(1024., 0.0246),
                        k(2048., 0.0246),
                    ],
                    cusp: &[k(1., 0.3)],
                    skew: NONE,
                    patchiness: &[k(1., 0.4)],
                    grain: ONE,
                    facet: &[k(1., 0.85)],
                    facets: &[facet(-0.6), facet(0.6)],
                },
                inlets: MotifFigures {
                    rate: &[
                        k(8., 0.2356),
                        k(32., 0.1486),
                        k(128., 0.0971),
                        k(512., 0.0631),
                        k(1024., 0.0491),
                        k(2048., 0.0383),
                    ],
                    aspect: &[k(1., 2.)],
                    spread: &[k(1., 0.4)],
                    taper: &[k(1., 0.7)],
                    wander: &[k(1., 0.05)],
                    lean: &[k(1., 0.6)],
                    grain: NONE,
                },
                capes: MotifFigures {
                    rate: &[
                        k(8., 0.0191),
                        k(32., 0.0116),
                        k(128., 0.0070),
                        k(512., 0.0043),
                        k(1024., 0.0033),
                        k(2048., 0.0026),
                    ],
                    aspect: &[k(1., 0.8)],
                    spread: &[k(1., 0.3)],
                    taper: &[k(1., 0.5)],
                    wander: &[k(1., 0.05)],
                    lean: NONE,
                    grain: NONE,
                },
                bodies: NO_BODIES,
                spread: 0.25,
                coupling: 0.6,
            },
            bow: 0.04,
            favour: CascadeFavour {
                kind: KindFavour {
                    fall: 1.,
                    step: 0.2,
                    cataract: 0.2,
                },
                drop: &[k(5., 0.1), k(30., 0.6), k(100., 1.)],
                width: &[k(20., 0.1), k(150., 0.5), k(800., 1.2)],
                resistance: &[k(0.4, 0.1), k(0.7, 0.8), k(0.9, 1.)],
            },
            teachers: "Synthetic: a straight lip notched by slots cut along a joint set and \
                stepped along two, over a gorge whose walls are cut back in notches between \
                two joint sets (shape_forms teach); written after Victoria Falls and the \
                Batoka Gorge zigzags, Iguazu, and Shoshone Falls on the Snake",
        },
        CascadeFormFacts {
            entry: Entry::new(CascadeForm::SteppedCataract, "Stepped cataract").about(
                "A river crossing bars of hard crystalline rock: the fall is spread over \
                 ragged ledges among rock ribs, chutes and islets, and the channel below is \
                 a rocky, irregular gorge strewn with islands.",
            ),
            brink: LineFigures {
                roughness: RoughnessFigures {
                    amplitude: &[
                        k(8., 0.2226),
                        k(32., 0.2003),
                        k(128., 0.1780),
                        k(512., 0.1558),
                        k(1024., 0.1558),
                        k(2048., 0.1558),
                    ],
                    cusp: &[k(1., 0.5)],
                    skew: &[k(1., 0.2)],
                    patchiness: &[k(1., 0.8)],
                    grain: ONE,
                    facet: NONE,
                    facets: &[],
                },
                inlets: MotifFigures {
                    rate: &[
                        k(8., 0.2671),
                        k(32., 0.2671),
                        k(128., 0.2671),
                        k(512., 0.2671),
                        k(1024., 0.2671),
                        k(2048., 0.2671),
                    ],
                    aspect: &[k(1., 1.2)],
                    spread: &[k(1., 0.5)],
                    taper: &[k(1., 0.5)],
                    wander: &[k(1., 0.3)],
                    lean: &[k(1., 0.2)],
                    grain: NONE,
                },
                capes: MotifFigures {
                    rate: &[
                        k(8., 0.6248),
                        k(32., 0.3664),
                        k(128., 0.2069),
                        k(512., 0.1162),
                        k(1024., 0.0905),
                        k(2048., 0.0705),
                    ],
                    aspect: &[k(1., 1.)],
                    spread: &[k(1., 0.5)],
                    taper: &[k(1., 0.5)],
                    wander: &[k(1., 0.3)],
                    lean: &[k(1., 0.2)],
                    grain: NONE,
                },
                bodies: NO_BODIES,
                spread: 0.35,
                coupling: 0.5,
            },
            gorge: LineFigures {
                roughness: RoughnessFigures {
                    amplitude: &[
                        k(8., 0.1694),
                        k(32., 0.0899),
                        k(128., 0.0467),
                        k(512., 0.0236),
                        k(1024., 0.0184),
                        k(2048., 0.0143),
                    ],
                    cusp: &[k(1., 0.4)],
                    skew: NONE,
                    patchiness: &[k(1., 0.7)],
                    grain: ONE,
                    facet: NONE,
                    facets: &[],
                },
                inlets: MotifFigures {
                    rate: &[
                        k(8., 0.3769),
                        k(32., 0.2286),
                        k(128., 0.1387),
                        k(512., 0.0841),
                        k(1024., 0.0655),
                        k(2048., 0.0510),
                    ],
                    aspect: &[k(1., 0.9)],
                    spread: &[k(1., 0.5)],
                    taper: &[k(1., 0.6)],
                    wander: &[k(1., 0.3)],
                    lean: &[k(1., 0.2)],
                    grain: NONE,
                },
                capes: MotifFigures {
                    rate: &[
                        k(8., 0.3769),
                        k(32., 0.2286),
                        k(128., 0.1387),
                        k(512., 0.0841),
                        k(1024., 0.0655),
                        k(2048., 0.0510),
                    ],
                    aspect: &[k(1., 0.9)],
                    spread: &[k(1., 0.5)],
                    taper: &[k(1., 0.6)],
                    wander: &[k(1., 0.3)],
                    lean: &[k(1., 0.2)],
                    grain: NONE,
                },
                bodies: IslandFigures {
                    rate: &[
                        k(8., 0.0342),
                        k(32., 0.0442),
                        k(128., 0.0482),
                        k(512., 0.0000),
                        k(1024., 0.0000),
                        k(2048., 0.0000),
                    ],
                    members: &[k(1., 2.5)],
                    offset: &[k(1., 0.8)],
                    spread: &[k(1., 1.5)],
                    elongation: &[k(1., 1.6)],
                    parallel: &[k(1., 0.5)],
                    grain: &[k(1., 0.5)],
                },
                spread: 0.35,
                coupling: 0.5,
            },
            bow: 0.12,
            favour: CascadeFavour {
                kind: KindFavour {
                    fall: 0.15,
                    step: 1.2,
                    cataract: 1.5,
                },
                drop: &[k(2., 0.5), k(20., 1.), k(80., 0.6)],
                width: ONE,
                resistance: &[k(0.3, 0.3), k(0.6, 1.)],
            },
            teachers: "Synthetic: rock ribs and chutes at every length on the brink, bays, \
                spurs and islets in the gorge (shape_forms teach); written after the Nile \
                cataracts over granite bars in the Nubian sandstone, and Khone Phapheng on \
                the Mekong",
        },
        CascadeFormFacts {
            entry: Entry::new(CascadeForm::LedgeRapids, "Ledge rapids").about(
                "A low step in weak or thin-bedded rock: a ragged crest of ribs and chutes, \
                 broken where the river pours through, nearly straight across the river \
                 and cutting no gorge worth the name.",
            ),
            brink: LineFigures {
                roughness: RoughnessFigures {
                    amplitude: &[k(8., 0.25), k(64., 0.08), k(512., 0.02)],
                    cusp: &[k(1., 0.4)],
                    skew: NONE,
                    patchiness: &[k(1., 0.9)],
                    grain: ONE,
                    facet: NONE,
                    facets: &[],
                },
                inlets: MotifFigures {
                    rate: &[
                        k(8., 0.5274),
                        k(32., 0.1175),
                        k(128., 0.0176),
                        k(512., 0.0014),
                        k(1024., 0.0007),
                        k(2048., 0.0004),
                    ],
                    aspect: &[k(1., 1.5)],
                    spread: &[k(1., 0.5)],
                    taper: &[k(1., 0.4)],
                    wander: &[k(1., 0.2)],
                    lean: &[k(1., 0.2)],
                    grain: NONE,
                },
                capes: MotifFigures {
                    rate: &[
                        k(8., 1.4961),
                        k(32., 0.4220),
                        k(128., 0.0810),
                        k(512., 0.0099),
                        k(1024., 0.0060),
                        k(2048., 0.0037),
                    ],
                    aspect: &[k(1., 1.3)],
                    spread: &[k(1., 0.5)],
                    taper: &[k(1., 0.4)],
                    wander: &[k(1., 0.2)],
                    lean: &[k(1., 0.2)],
                    grain: NONE,
                },
                bodies: NO_BODIES,
                spread: 0.4,
                coupling: 0.4,
            },
            gorge: LineFigures {
                roughness: RoughnessFigures {
                    amplitude: &[k(8., 0.06), k(512., 0.03)],
                    cusp: &[k(1., 0.3)],
                    skew: NONE,
                    patchiness: &[k(1., 0.7)],
                    grain: ONE,
                    facet: NONE,
                    facets: &[],
                },
                inlets: MotifFigures {
                    rate: &[k(16., 0.05), k(512., 0.03)],
                    aspect: &[k(1., 0.7)],
                    spread: &[k(1., 0.4)],
                    taper: &[k(1., 0.5)],
                    wander: &[k(1., 0.2)],
                    lean: NONE,
                    grain: NONE,
                },
                capes: MotifFigures {
                    rate: &[k(16., 0.05), k(512., 0.03)],
                    aspect: &[k(1., 0.7)],
                    spread: &[k(1., 0.4)],
                    taper: &[k(1., 0.5)],
                    wander: &[k(1., 0.2)],
                    lean: NONE,
                    grain: NONE,
                },
                bodies: NO_BODIES,
                spread: 0.3,
                coupling: 0.5,
            },
            bow: 0.,
            favour: CascadeFavour {
                kind: KindFavour {
                    fall: 0.5,
                    step: 0.6,
                    cataract: 0.3,
                },
                drop: &[k(2., 1.), k(8., 0.5), k(15., 0.05), k(30., 0.)],
                width: ONE,
                resistance: &[k(0.15, 1.), k(0.5, 0.5), k(0.9, 0.15)],
            },
            teachers: "Synthetic: a straight ledge broken at fine lengths into ribs and \
                chutes (shape_forms teach); written after the Lachine Rapids on the St \
                Lawrence and the fall-line rapids of the Potomac and James. Its gorge \
                figures are written, not fitted: rapids cut none worth teaching",
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_chance::chance::Chance;

    fn ground(kind: CascadeKind, drop_m: f64, width_m: f64, resistance: f64) -> CascadeGround {
        CascadeGround {
            kind,
            drop_m,
            width_m,
            resistance,
        }
    }

    #[test]
    fn ground_favours_the_form_its_rock_and_river_make() {
        let w = |f: CascadeForm, g: &CascadeGround| f.item().weight(g);
        // A tall fall over a hard cap on a moderate river is a horseshoe before rapids.
        let caprock = ground(CascadeKind::Fall, 50., 300., 0.85);
        assert!(w(CascadeForm::Horseshoe, &caprock) > 3. * w(CascadeForm::LedgeRapids, &caprock));
        // A wide river over hard rock favours a curtain over a horseshoe.
        let wide = ground(CascadeKind::Fall, 100., 1_500., 0.9);
        assert!(w(CascadeForm::Curtain, &wide) > w(CascadeForm::Horseshoe, &wide));
        // A cataract's steps are stepped; a low step on weak rock is rapids.
        let step = ground(CascadeKind::Step, 6., 200., 0.7);
        assert!(w(CascadeForm::SteppedCataract, &step) > w(CascadeForm::Curtain, &step));
        let low = ground(CascadeKind::Fall, 3., 80., 0.2);
        for f in [CascadeForm::Horseshoe, CascadeForm::Curtain] {
            assert!(w(CascadeForm::LedgeRapids, &low) > 4. * w(f, &low), "{f:?}");
        }
        // Rapids cut no tall falls.
        let tall = ground(CascadeKind::Fall, 40., 80., 0.2);
        assert_eq!(w(CascadeForm::LedgeRapids, &tall), 0.);
    }

    #[test]
    fn every_ground_draws_some_form() {
        for kind in [CascadeKind::Fall, CascadeKind::Step, CascadeKind::Cataract] {
            for drop_m in [1., 12., 60., 200.] {
                for resistance in [0., 0.5, 1.] {
                    let g = ground(kind, drop_m, 100., resistance);
                    let drawn =
                        Chance::for_seed(3, "cascade form test").item(&CASCADE_FORMS, [0., 0.], &g);
                    assert!(drawn.is_some(), "{g:?}");
                }
            }
        }
    }
}
