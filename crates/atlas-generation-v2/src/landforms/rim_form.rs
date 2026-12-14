//! Rim forms: the kinds of edge a plateau or basin can have, each with the character its
//! outline is shaped by (ADR 0027, ADR 0032).
//!
//! The figures are read at physical lengths, as a coast form's are, so one form gives a
//! world's plateau its broad organisation and a refined region the canyons and outliers
//! along the part of the rim it holds. The outline keeps the platform on its left: inlets
//! cut into the platform, capes reach out from it, and bodies stand apart beyond it.
use crate::figures::{k, ramp, Figured, IslandFigures, Knot, MotifFigures, RoughnessFigures};
use crate::figures::{NONE, ONE};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_chance::profile::Variation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A kind of plateau or basin rim.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum RimForm {
    CanyonCut,
    MesaAndButte,
    LobateFlowFront,
    SagRim,
}
impl RimForm {
    pub const ALL: [Self; 4] = [
        Self::CanyonCut,
        Self::MesaAndButte,
        Self::LobateFlowFront,
        Self::SagRim,
    ];
}

/// The platform a rim bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    Plateau,
    LavaPlateau,
    Basin,
}

/// How each platform weighs a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PlatformFavour {
    pub plateau: f64,
    pub lava_plateau: f64,
    pub basin: f64,
}

/// The causes that favour a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RimFavour {
    pub platform: PlatformFavour,
    /// Weight by how far the platform stands above or sinks below its surroundings, in
    /// metres: deeper relief gives streams more fall to cut back into it.
    pub relief: &'static [Knot],
}

/// One [`RimForm`] of [`RIM_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct RimFormFacts {
    #[serde(flatten)]
    pub entry: Entry<RimForm>,
    pub roughness: RoughnessFigures,
    pub inlets: MotifFigures,
    pub capes: MotifFigures,
    /// The outliers left standing beyond the rim.
    pub outliers: IslandFigures,
    /// Spread of the log of one rim's traits about the form's figures.
    pub spread: f64,
    /// From nought to one: how far a rim's traits rise and fall together.
    pub coupling: f64,
    pub favour: RimFavour,
    /// Where the figures were read from.
    pub teachers: &'static str,
}

impl CatalogueItem for RimFormFacts {
    type Key = RimForm;
    fn entry(&self) -> &Entry<RimForm> {
        &self.entry
    }
}
impl CatalogueKey for RimForm {
    type Item = RimFormFacts;
    fn catalogue() -> &'static Catalogue<RimFormFacts> {
        &RIM_FORMS
    }
}
impl Closed for RimForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// What is known where a rim is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RimGround {
    pub platform: Platform,
    /// How far the platform stands above or sinks below its surroundings, in metres.
    pub relief_m: f64,
}
impl Inputs for RimGround {
    fn typical() -> Self {
        Self {
            platform: Platform::Plateau,
            relief_m: 800.,
        }
    }
}

impl Figured for RimFormFacts {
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
        &self.outliers
    }
    fn variation(&self) -> Variation {
        Variation {
            spread: self.spread,
            coupling: self.coupling,
        }
    }
}

impl Weighed<RimGround> for RimFormFacts {
    fn weight(&self, g: &RimGround) -> f64 {
        let f = &self.favour;
        let platform = match g.platform {
            Platform::Plateau => f.platform.plateau,
            Platform::LavaPlateau => f.platform.lava_plateau,
            Platform::Basin => f.platform.basin,
        };
        platform * ramp(f.relief, g.relief_m.abs())
    }
}

pub static RIM_FORMS: Catalogue<RimFormFacts> = Catalogue {
    id: "rim-form",
    name: "Plateau and basin rims",
    about: "The kinds of edge a plateau or basin can have: how each is organised at every \
        length, and what favours it.",
    items: &[
        RimFormFacts {
            entry: Entry::new(RimForm::CanyonCut, "Canyon-cut escarpment").about(
                "Streams falling off a high plateau cut back into it headward: long, \
                 narrowing, branching canyons with sharp spurs between them, and here and \
                 there a butte cut off where two canyons met.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.06), k(20_000., 0.05)],
                cusp: &[k(1., 0.4)],
                skew: NONE,
                patchiness: &[k(1., 0.5)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[k(300., 0.12), k(3_000., 0.18), k(30_000., 0.1)],
                aspect: &[k(300., 2.5), k(5_000., 4.)],
                spread: &[k(1., 0.45)],
                taper: &[k(1., 0.5)],
                wander: &[k(1., 0.25)],
                lean: &[k(1., 0.2)],
                grain: &[k(1., 0.3)],
            },
            capes: MotifFigures {
                rate: &[k(300., 0.06), k(30_000., 0.03)],
                aspect: &[k(1., 1.8)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.3)],
                wander: &[k(1., 0.2)],
                lean: &[k(1., 0.2)],
                grain: &[k(1., 0.2)],
            },
            outliers: IslandFigures {
                rate: &[k(300., 0.03), k(5_000., 0.02), k(30_000., 0.)],
                members: &[k(1., 1.3)],
                offset: &[k(1., 0.6)],
                spread: &[k(1., 0.8)],
                elongation: &[k(1., 1.6)],
                parallel: &[k(1., 0.2)],
                grain: &[k(1., 0.3)],
            },
            spread: 0.3,
            coupling: 0.6,
            favour: RimFavour {
                platform: PlatformFavour {
                    plateau: 1.,
                    lava_plateau: 0.4,
                    basin: 0.2,
                },
                relief: &[k(200., 0.2), k(800., 0.7), k(1_500., 1.)],
            },
            teachers: "Synthetic: canyons cut headward from a straight scarp, branching as \
                they go (shape_forms teach); written after the Colorado Plateau's rims",
        },
        RimFormFacts {
            entry: Entry::new(RimForm::MesaAndButte, "Mesa-and-butte breakaway").about(
                "A cap-rock scarp retreating unevenly: broad amphitheatres and blunt \
                 promontories, with mesas and buttes left standing apart before it.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 0.4199),
                    k(2_000., 0.2314),
                    k(8_000., 0.1263),
                    k(16_000., 0.0929),
                    k(32_000., 0.0500),
                    k(128_000., 0.0500),
                    k(256_000., 0.0500),
                ],
                cusp: &[k(1., 0.5)],
                skew: NONE,
                patchiness: &[k(1., 0.6)],
                grain: &[k(1., 0.5)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.1227),
                    k(2_000., 0.0650),
                    k(8_000., 0.0338),
                    k(16_000., 0.0241),
                    k(32_000., 0.0270),
                    k(128_000., 0.0270),
                    k(256_000., 0.0270),
                ],
                aspect: &[k(1., 1.3)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.8)],
                wander: &[k(1., 0.15)],
                lean: &[k(1., 0.1)],
                grain: &[k(1., 0.2)],
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.0429),
                    k(2_000., 0.0375),
                    k(8_000., 0.0321),
                    k(16_000., 0.0294),
                    k(32_000., 0.0600),
                    k(128_000., 0.0600),
                    k(256_000., 0.0600),
                ],
                aspect: &[k(1., 1.4)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.7)],
                wander: &[k(1., 0.15)],
                lean: &[k(1., 0.1)],
                grain: &[k(1., 0.2)],
            },
            outliers: IslandFigures {
                rate: &[
                    k(500., 0.2429),
                    k(2_000., 0.0729),
                    k(8_000., 0.0161),
                    k(16_000., 0.0059),
                    k(32_000., 0.0066),
                    k(128_000., 0.0489),
                    k(256_000., 0.1328),
                ],
                members: &[k(1., 2.)],
                offset: &[k(1., 1.2)],
                spread: &[k(1., 1.5)],
                elongation: &[k(1., 1.3)],
                parallel: &[k(1., 0.3)],
                grain: &[k(1., 0.2)],
            },
            spread: 0.35,
            coupling: 0.5,
            favour: RimFavour {
                platform: PlatformFavour {
                    plateau: 0.8,
                    lava_plateau: 0.3,
                    basin: 0.,
                },
                relief: &[k(200., 0.5), k(800., 1.), k(2_000., 0.6)],
            },
            teachers: "Synthetic: a scarp retreated by unequal amounts, leaving the \
                remnants it passed (shape_forms teach); written after Monument Valley and \
                the Tuwaiq escarpment",
        },
        RimFormFacts {
            entry: Entry::new(RimForm::LobateFlowFront, "Lobate flow front").about(
                "A lava plateau ends where its last flows stopped: a chain of broad \
                 rounded lobes, swollen at their tips, with narrow re-entrants between \
                 them.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(500., 0.0520),
                    k(2_000., 0.0857),
                    k(8_000., 0.1413),
                    k(16_000., 0.1815),
                    k(32_000., 0.0668),
                    k(128_000., 0.0668),
                    k(256_000., 0.0668),
                ],
                cusp: NONE,
                skew: NONE,
                patchiness: &[k(1., 0.4)],
                grain: NONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.0764),
                    k(2_000., 0.0905),
                    k(8_000., 0.1064),
                    k(16_000., 0.1151),
                    k(32_000., 0.0300),
                    k(128_000., 0.0300),
                    k(256_000., 0.0300),
                ],
                aspect: &[k(1., 1.2)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.4)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.0948),
                    k(2_000., 0.1084),
                    k(8_000., 0.0932),
                    k(16_000., 0.0797),
                    k(32_000., 0.1500),
                    k(128_000., 0.1500),
                    k(256_000., 0.1500),
                ],
                aspect: &[k(1., 0.9)],
                spread: &[k(1., 0.35)],
                taper: &[k(1., 1.4)],
                wander: &[k(1., 0.3)],
                lean: &[k(1., 0.2)],
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: &[
                    k(500., 0.0030),
                    k(2_000., 0.0011),
                    k(8_000., 0.0004),
                    k(16_000., 0.0002),
                    k(32_000., 0.0200),
                    k(128_000., 0.0200),
                    k(256_000., 0.0200),
                ],
                members: ONE,
                offset: &[k(1., 0.5)],
                spread: &[k(1., 0.5)],
                elongation: &[k(1., 1.2)],
                parallel: NONE,
                grain: NONE,
            },
            spread: 0.25,
            coupling: 0.6,
            favour: RimFavour {
                platform: PlatformFavour {
                    plateau: 0.,
                    lava_plateau: 1.5,
                    basin: 0.,
                },
                relief: ONE,
            },
            teachers: "Synthetic: a front of flow lobes, each a run of overlapping discs \
                swelling to its tip (shape_forms teach); written after the edges of the \
                Columbia River and Deccan basalts",
        },
        RimFormFacts {
            entry: Entry::new(RimForm::SagRim, "Sag-basin rim").about(
                "A basin sunk under its own load: a broad, gently curving rim, crossed by \
                 the valleys of the streams that drain into it.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.04), k(20_000., 0.04)],
                cusp: &[k(1., 0.2)],
                skew: NONE,
                patchiness: &[k(1., 0.5)],
                grain: &[k(1., 0.5)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[k(300., 0.03), k(30_000., 0.04)],
                aspect: &[k(1., 0.7)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.6)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[k(300., 0.08), k(3_000., 0.1), k(30_000., 0.05)],
                aspect: &[k(1., 2.5)],
                spread: &[k(1., 0.5)],
                taper: &[k(1., 0.4)],
                wander: &[k(1., 0.35)],
                lean: &[k(1., 0.2)],
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: NONE,
                members: ONE,
                offset: ONE,
                spread: ONE,
                elongation: ONE,
                parallel: NONE,
                grain: NONE,
            },
            spread: 0.25,
            coupling: 0.5,
            favour: RimFavour {
                platform: PlatformFavour {
                    plateau: 0.3,
                    lava_plateau: 0.2,
                    basin: 1.,
                },
                relief: ONE,
            },
            teachers: "Synthetic: a smooth rim crossed by valleys reaching out from the \
                basin (shape_forms teach); written after the Paris and Michigan basins",
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lava_ends_in_lobes_and_basins_in_sag_rims() {
        let ground = |platform| RimGround {
            platform,
            relief_m: 800.,
        };
        let w = |f: RimForm, p| f.item().weight(&ground(p));
        assert!(w(RimForm::LobateFlowFront, Platform::LavaPlateau) > 0.);
        assert_eq!(w(RimForm::LobateFlowFront, Platform::Plateau), 0.);
        assert_eq!(w(RimForm::MesaAndButte, Platform::Basin), 0.);
        assert!(w(RimForm::SagRim, Platform::Basin) > w(RimForm::CanyonCut, Platform::Basin));
    }
}
