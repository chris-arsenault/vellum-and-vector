//! Chain forms: the arrangements a chain of islands can take, each after its cause
//! (ADR 0027, ADR 0032).
//!
//! A chain is a course, an arc, a line along a shore or a ring, with islands laid along
//! it. The form says how the course runs and how its islands are laid: how far apart, how
//! even, how large and how they shrink along it, how long and how turned. Its figures are
//! read at physical lengths, so a chain shows its form at whatever size a world lays it.
//! Each island's own coast is shaped afterwards by the coast forms, as every coast is.
use super::chain::Plan;
use crate::figures::{k, ramp, Figured, IslandFigures, Knot, MotifFigures, RoughnessFigures};
use crate::figures::{NONE, ONE};
use atlas_catalogue::{
    Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Span, Weighed,
};
use atlas_chance::profile::{Chain, Detached, ScaleCurve, Variation};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A kind of island chain.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum ChainForm {
    VolcanicArc,
    HotspotTrack,
    BarrierChain,
    AtollRing,
    DrownedArchipelago,
}
impl ChainForm {
    pub const ALL: [Self; 5] = [
        Self::VolcanicArc,
        Self::HotspotTrack,
        Self::BarrierChain,
        Self::AtollRing,
        Self::DrownedArchipelago,
    ];
}

/// Where a chain is raised: off a mainland whose margin never rifted, off a rifted
/// mainland, or in the open ocean over a plume.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ChainSetting {
    ContinentalShelf,
    RiftedShelf,
    OpenOcean,
}

/// How each setting weighs a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SettingFavour {
    pub continental_shelf: f64,
    pub rifted_shelf: f64,
    pub open_ocean: f64,
}

/// The causes that favour a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChainFavour {
    pub setting: SettingFavour,
    /// Weight by the sea-level air of the world's last great cold where the chain stands,
    /// in degrees: ice scoured and drowned the cold coasts, reefs grew on the warm.
    pub cold: &'static [Knot],
    /// Weight by the chain's size, in metres: the length its cause lays it out at.
    pub size: &'static [Knot],
}

/// How a form's course runs, each length in units of the chain's size.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CourseFigures {
    /// Whether the course closes on itself, a ring about where its cause stood.
    pub closed: bool,
    /// The course's length over the length its cause lays it out over, or a ring's width
    /// over the chain's size.
    pub reach: f64,
    /// Sagitta over chord of the arc the course is bowed into, away from the mainland.
    pub bow: Span,
    /// From nought to one: how far an offshore course follows its mainland's shore rather
    /// than running straight or bowed between its ends.
    pub follow: f64,
    /// How far offshore the course stands, over the chain's size.
    pub standoff: f64,
    /// The first island's length over the chain's size.
    pub head: f64,
    /// The course's wander, by wavelength.
    pub roughness: RoughnessFigures,
}

/// How a form's islands are laid along its course, beyond what [`IslandFigures`] say.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayingFigures {
    /// From nought to one: how evenly islands are spaced, by island length.
    pub regularity: &'static [Knot],
    /// Spread of the log₂ of island length, by island length.
    pub sizes: &'static [Knot],
    /// Change in the log₂ of island length from the course's start to its end.
    pub taper: f64,
}

/// One [`ChainForm`] of [`CHAIN_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChainFormFacts {
    #[serde(flatten)]
    pub entry: Entry<ChainForm>,
    pub course: CourseFigures,
    /// The islands along the course: clusters per stretch of course as long as its first
    /// island, islands per cluster, offset and spread in island lengths, length over width, and how far
    /// they lie along the course.
    pub islands: IslandFigures,
    pub laying: LayingFigures,
    /// Spread of the log of one chain's traits about the form's figures.
    pub spread: f64,
    /// From nought to one: how far a chain's traits rise and fall together.
    pub coupling: f64,
    pub favour: ChainFavour,
    /// Where the figures were read from.
    pub teachers: &'static str,
}

impl CatalogueItem for ChainFormFacts {
    type Key = ChainForm;
    fn entry(&self) -> &Entry<ChainForm> {
        &self.entry
    }
}
impl CatalogueKey for ChainForm {
    type Item = ChainFormFacts;
    fn catalogue() -> &'static Catalogue<ChainFormFacts> {
        &CHAIN_FORMS
    }
}
impl Closed for ChainForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// What is known where a chain is raised.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChainGround {
    pub setting: ChainSetting,
    /// Sea-level air of the world's last great cold there, in degrees, where the map lies
    /// on a globe.
    pub cold_c: Option<f64>,
    /// The chain's size, in metres.
    pub size_m: f64,
    /// The finest length the map shows, in metres: a form whose islands would all be
    /// finer is not drawn.
    pub finest_m: f64,
}
impl Inputs for ChainGround {
    fn typical() -> Self {
        Self {
            setting: ChainSetting::ContinentalShelf,
            cold_c: Some(-5.),
            size_m: 60_000.,
            finest_m: 1_000.,
        }
    }
}

/// No inlets or capes: a chain's course is a line islands are laid along, not a shore.
const NO_MOTIF: MotifFigures = MotifFigures {
    rate: NONE,
    aspect: ONE,
    spread: NONE,
    taper: ONE,
    wander: NONE,
    lean: NONE,
    grain: NONE,
};

impl Figured for ChainFormFacts {
    fn roughness(&self) -> &RoughnessFigures {
        &self.course.roughness
    }
    fn inlets(&self) -> &MotifFigures {
        &NO_MOTIF
    }
    fn capes(&self) -> &MotifFigures {
        &NO_MOTIF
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

impl ChainFormFacts {
    /// What a chain of this form is laid by at `strength`, which scales its course's wander
    /// and how often its islands stand; one is the form as written. The course is shaped
    /// by its wander alone: its islands are laid along it, not set apart by the shaper.
    pub fn plan(&self, strength: f64) -> Plan {
        let curve = |knots: &[Knot]| {
            ScaleCurve::new(&knots.iter().map(|k| (k.at, k.value)).collect::<Vec<_>>())
        };
        let mut character = self.character(strength);
        let bodies = std::mem::replace(&mut character.detached, Detached::none());
        let c = &self.course;
        Plan {
            closed: c.closed,
            reach: c.reach,
            bow: c.bow,
            follow: c.follow,
            standoff: c.standoff,
            head: c.head,
            character,
            chain: Chain {
                bodies,
                regularity: curve(self.laying.regularity),
                sizes: curve(self.laying.sizes),
                taper: self.laying.taper,
            },
        }
    }
}

impl Weighed<ChainGround> for ChainFormFacts {
    fn weight(&self, g: &ChainGround) -> f64 {
        let f = &self.favour;
        let setting = match g.setting {
            ChainSetting::ContinentalShelf => f.setting.continental_shelf,
            ChainSetting::RiftedShelf => f.setting.rifted_shelf,
            ChainSetting::OpenOcean => f.setting.open_ocean,
        };
        let cold = g.cold_c.map_or(1., |c| ramp(f.cold, c));
        // A form whose first island would be finer than twice the map's finest length
        // shows nothing there; it is fully drawn from four times.
        let shown = (self.course.head * g.size_m / g.finest_m.max(f64::MIN_POSITIVE) / 2. - 1.)
            .clamp(0., 1.);
        setting * cold * ramp(f.size, g.size_m) * shown
    }
}

pub static CHAIN_FORMS: Catalogue<ChainFormFacts> = Catalogue {
    id: "chain-form",
    name: "Island chains",
    about: "The arrangements a chain of islands can take: how its course runs, how its \
        islands are laid along it at every length, and what favours it.",
    items: &[
        ChainFormFacts {
            entry: Entry::new(ChainForm::VolcanicArc, "Volcanic arc").about(
                "Volcanoes risen behind a trench where one plate sinks under another: a \
                 long, evenly spaced line of islands of much one size, bowed out toward the \
                 ocean, standing off the mainland across a back-arc sea.",
            ),
            course: CourseFigures {
                closed: false,
                reach: 1.6,
                bow: Span::new(0.03, 0.15),
                follow: 0.,
                standoff: 2.5,
                head: 0.8,
                roughness: RoughnessFigures {
                    amplitude: &[k(5_000., 0.0066), k(200_000., 0.0099)],
                    cusp: NONE,
                    skew: NONE,
                    patchiness: &[k(1., 0.3)],
                    grain: ONE,
                    facet: NONE,
                    facets: &[],
                },
            },
            islands: IslandFigures {
                rate: &[k(1., 0.35)],
                members: &[k(1., 1.2)],
                offset: &[k(1., 1.2)],
                spread: &[k(1., 0.367)],
                elongation: &[k(1., 1.941)],
                parallel: &[k(1., 0.594)],
                grain: NONE,
            },
            laying: LayingFigures {
                regularity: &[k(1., 0.325)],
                sizes: &[k(1., 1.968)],
                taper: 0.,
            },
            spread: 0.25,
            coupling: 0.5,
            favour: ChainFavour {
                setting: SettingFavour {
                    continental_shelf: 1.,
                    rifted_shelf: 0.3,
                    open_ocean: 0.,
                },
                cold: &[],
                size: ONE,
            },
            teachers: "Lesser Antilles and Kuril Islands (Natural Earth 10 m land, \
                scripts/chain-teachers.py); fitted with shape_forms chains fit",
        },
        ChainFormFacts {
            entry: Entry::new(ChainForm::HotspotTrack, "Hotspot track").about(
                "Volcanoes a plume raised one after another as the plate moved over it: a \
                 nearly straight line, the youngest and largest island at its head, each \
                 behind it older, more worn and more sunk.",
            ),
            course: CourseFigures {
                closed: false,
                reach: 1.,
                bow: Span::new(0.02, 0.02),
                follow: 0.,
                standoff: 0.,
                head: 1.,
                roughness: RoughnessFigures {
                    amplitude: &[k(5_000., 0.0333), k(200_000., 0.05)],
                    cusp: NONE,
                    skew: NONE,
                    patchiness: &[k(1., 0.3)],
                    grain: ONE,
                    facet: NONE,
                    facets: &[],
                },
            },
            islands: IslandFigures {
                rate: &[k(1., 1.486)],
                members: ONE,
                offset: &[k(1., 0.794)],
                spread: &[k(1., 1.814)],
                elongation: &[k(1., 1.946)],
                parallel: NONE,
                grain: NONE,
            },
            laying: LayingFigures {
                regularity: &[k(1., 0.2)],
                sizes: &[k(1., 2.314)],
                taper: -6.5,
            },
            spread: 0.25,
            coupling: 0.5,
            favour: ChainFavour {
                setting: SettingFavour {
                    continental_shelf: 0.,
                    rifted_shelf: 0.,
                    open_ocean: 1.,
                },
                cold: &[],
                size: ONE,
            },
            teachers: "Hawaiian Islands to Kure and Society Islands (Natural Earth 10 m \
                land, scripts/chain-teachers.py); fitted with shape_forms chains fit",
        },
        ChainFormFacts {
            entry: Entry::new(ChainForm::BarrierChain, "Barrier chain").about(
                "Sand the waves heaped into bars off a low, gently shelving shore: long, \
                 thin islands end to end along the coast, a lagoon behind them and narrow \
                 tidal inlets between.",
            ),
            course: CourseFigures {
                closed: false,
                reach: 1.15,
                bow: Span::new(0.03, 0.14),
                follow: 0.78,
                standoff: 0.36,
                head: 1.,
                roughness: RoughnessFigures {
                    amplitude: &[k(5_000., 0.012), k(80_000., 0.032), k(220_000., 0.045)],
                    cusp: &[k(1., 0.65)],
                    skew: NONE,
                    patchiness: &[k(1., 0.35)],
                    grain: ONE,
                    facet: NONE,
                    facets: &[],
                },
            },
            islands: IslandFigures {
                rate: &[k(1., 0.75)],
                members: ONE,
                offset: NONE,
                spread: NONE,
                elongation: &[k(1_000., 2.4), k(20_000., 5.6)],
                parallel: &[k(1., 0.88)],
                grain: NONE,
            },
            laying: LayingFigures {
                regularity: &[k(1., 0.756)],
                sizes: &[k(1., 0.755)],
                taper: 0.,
            },
            spread: 0.22,
            coupling: 0.5,
            favour: ChainFavour {
                setting: SettingFavour {
                    continental_shelf: 0.65,
                    rifted_shelf: 1.15,
                    open_ocean: 0.,
                },
                cold: &[k(-25., 0.1), k(-12., 1.)],
                size: &[k(25_000., 1.), k(140_000., 0.75), k(280_000., 0.35)],
            },
            teachers: "West and East Frisian Islands and Outer Banks (Natural Earth 10 m \
                land, scripts/chain-teachers.py); fitted with shape_forms chains fit, the \
                bow and wander left to the shore",
        },
        ChainFormFacts {
            entry: Entry::new(ChainForm::AtollRing, "Atoll ring").about(
                "A reef grown up round a sinking volcano in a warm sea until the volcano \
                 drowned: a ring of small low islets along the reef, a lagoon within, and \
                 passes between them.",
            ),
            course: CourseFigures {
                closed: true,
                reach: 1.,
                bow: Span::new(0., 0.),
                follow: 0.,
                standoff: 0.,
                head: 0.02,
                roughness: RoughnessFigures {
                    amplitude: &[k(1_000., 0.0314), k(50_000., 0.0627)],
                    cusp: NONE,
                    skew: NONE,
                    patchiness: &[k(1., 0.4)],
                    grain: ONE,
                    facet: NONE,
                    facets: &[],
                },
            },
            islands: IslandFigures {
                rate: &[k(1., 0.402)],
                members: &[k(1., 1.851)],
                offset: &[k(1., 0.431)],
                spread: &[k(1., 0.221)],
                elongation: &[k(1., 3.851)],
                parallel: &[k(1., 0.95)],
                grain: NONE,
            },
            laying: LayingFigures {
                regularity: &[k(1., 0.3)],
                sizes: &[k(1., 1.404)],
                taper: 0.,
            },
            spread: 0.25,
            coupling: 0.5,
            favour: ChainFavour {
                setting: SettingFavour {
                    continental_shelf: 0.,
                    rifted_shelf: 0.,
                    open_ocean: 1.,
                },
                cold: &[k(5., 0.), k(13., 1.)],
                size: &[k(80_000., 1.), k(160_000., 0.)],
            },
            teachers: "Huvadhu and North Malé atolls (OpenStreetMap coastline, \
                scripts/chain-teachers.py); fitted with shape_forms chains fit",
        },
        ChainFormFacts {
            entry: Entry::new(ChainForm::DrownedArchipelago, "Drowned-coast archipelago").about(
                "A hilly or ice-scoured coast drowned by the sea: a dense crowd of many \
                 small islands of every size hugging the mainland, the hilltops of the land \
                 that was.",
            ),
            course: CourseFigures {
                closed: false,
                reach: 0.7,
                bow: Span::new(0., 0.),
                follow: 1.,
                standoff: 0.5,
                head: 0.35,
                roughness: RoughnessFigures {
                    amplitude: &[k(5_000., 0.06), k(200_000., 0.08)],
                    cusp: NONE,
                    skew: NONE,
                    patchiness: &[k(1., 0.5)],
                    grain: ONE,
                    facet: NONE,
                    facets: &[],
                },
            },
            islands: IslandFigures {
                rate: &[k(1., 1.78)],
                members: &[k(1., 1.666)],
                offset: &[k(1., 0.25)],
                spread: &[k(1., 4.98)],
                elongation: &[k(1., 1.959)],
                parallel: &[k(1., 0.066)],
                grain: NONE,
            },
            laying: LayingFigures {
                regularity: &[k(1., 0.541)],
                sizes: &[k(1., 1.113)],
                taper: 0.,
            },
            spread: 0.3,
            coupling: 0.5,
            favour: ChainFavour {
                setting: SettingFavour {
                    continental_shelf: 1.,
                    rifted_shelf: 1.,
                    open_ocean: 0.,
                },
                cold: &[k(-25., 1.5), k(-10., 0.6)],
                size: ONE,
            },
            teachers: "Archipelago Sea and Mergui Archipelago (Natural Earth 10 m land, \
                scripts/chain-teachers.py); fitted with shape_forms chains fit, the bow and \
                wander left to the shore",
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    fn ground(setting: ChainSetting, cold_c: f64, size_m: f64) -> ChainGround {
        ChainGround {
            setting,
            cold_c: Some(cold_c),
            size_m,
            finest_m: 200.,
        }
    }

    #[test]
    fn plumes_raise_tracks_and_warm_plumes_atolls_and_shelves_the_rest() {
        let w = |f: ChainForm, g: &ChainGround| f.item().weight(g);
        let warm_ocean = ground(ChainSetting::OpenOcean, 18., 40_000.);
        let cold_ocean = ground(ChainSetting::OpenOcean, -10., 40_000.);
        assert!(w(ChainForm::HotspotTrack, &warm_ocean) > 0.);
        assert!(w(ChainForm::AtollRing, &warm_ocean) > 0.);
        assert_eq!(w(ChainForm::AtollRing, &cold_ocean), 0.);
        assert_eq!(w(ChainForm::VolcanicArc, &warm_ocean), 0.);
        let shelf = ground(ChainSetting::ContinentalShelf, 0., 40_000.);
        assert_eq!(w(ChainForm::HotspotTrack, &shelf), 0.);
        for f in [
            ChainForm::VolcanicArc,
            ChainForm::BarrierChain,
            ChainForm::DrownedArchipelago,
        ] {
            assert!(w(f, &shelf) > 0., "{f:?}");
        }
        // Ice-scoured shores drown into archipelagos; barriers want a shore free of ice.
        let cold_shelf = ground(ChainSetting::RiftedShelf, -25., 40_000.);
        assert!(
            w(ChainForm::DrownedArchipelago, &cold_shelf)
                > 5. * w(ChainForm::BarrierChain, &cold_shelf)
        );
        // An atoll too fine for the map is not drawn.
        let coarse = ChainGround {
            finest_m: 2_000.,
            ..warm_ocean
        };
        assert_eq!(w(ChainForm::AtollRing, &coarse), 0.);
    }
}
