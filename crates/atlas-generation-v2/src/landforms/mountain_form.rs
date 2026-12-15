//! Mountain forms: the kinds of front and footprint an orogenic range, upland massif,
//! submarine spreading ridge, or subduction trench takes across scales (ADR 0027, ADR 0032).
//!
//! A mountain range is not a smooth distance bevel around a wire: its margin is scalloped by
//! glacial cirques, incised by headward dendritic canyons, faceted along range-bounding normal
//! faults, ribbed along folded strata with detached hogback outliers, or stepped by transform
//! offsets on the seafloor. The outline keeps the range (or trench trough) on its left: inlets
//! cut valleys, cirques, water gaps, and transform notches into it; capes push ridge spurs,
//! fault facets, and strike noses outward; and bodies stand apart beyond the foot as outlier
//! foothills, klippen, hogbacks, and tors.
use crate::figures::{
    facet, k, ramp, Facet, Figured, IslandFigures, Knot, MotifFigures, RoughnessFigures, NONE, ONE,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_chance::profile::Variation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::f64::consts::FRAC_PI_2;

/// A kind of mountain-front or seafloor-belt shape profile.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum MountainForm {
    AlpineGlaciated,
    CordilleranDissected,
    FaultBlockFront,
    FoldThrustBelt,
    WornMassif,
    SpreadingRidge,
    SubductionTrench,
}

impl MountainForm {
    pub const ALL: [Self; 7] = [
        Self::AlpineGlaciated,
        Self::CordilleranDissected,
        Self::FaultBlockFront,
        Self::FoldThrustBelt,
        Self::WornMassif,
        Self::SpreadingRidge,
        Self::SubductionTrench,
    ];
}

/// Broad tectonic domain of the belt whose margin is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MountainBelt {
    TerrestrialRange,
    SpreadingRidge,
    SubductionTrench,
}

/// How each tectonic belt domain weighs a form.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BeltFavour {
    pub terrestrial_range: f64,
    pub spreading_ridge: f64,
    pub subduction_trench: f64,
}

/// The causes that favour a mountain form.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MountainFavour {
    pub belt: BeltFavour,
    /// Weight by vertical relief in metres.
    pub relief: &'static [Knot],
    /// Weight by compressional margin or suture intensity in `[0, 1]`.
    pub compression: &'static [Knot],
    /// Weight by extensional normal-fault or rift intensity in `[0, 1]`.
    pub extension: &'static [Knot],
    /// Weight by sedimentary bedding expression in `[0, 1]`.
    pub bedding: &'static [Knot],
    /// Weight by sea-level air temperature of the last great cold in degrees Celsius.
    pub cold: &'static [Knot],
}

/// One [`MountainForm`] of [`MOUNTAIN_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MountainFormFacts {
    #[serde(flatten)]
    pub entry: Entry<MountainForm>,
    pub roughness: RoughnessFigures,
    pub inlets: MotifFigures,
    pub capes: MotifFigures,
    /// Detached foothills, hogback outliers, klippen, or abyssal fault blocks beyond the foot.
    pub outliers: IslandFigures,
    pub spread: f64,
    pub coupling: f64,
    pub favour: MountainFavour,
    pub teachers: &'static str,
}

impl CatalogueItem for MountainFormFacts {
    type Key = MountainForm;
    fn entry(&self) -> &Entry<MountainForm> {
        &self.entry
    }
}

impl CatalogueKey for MountainForm {
    type Item = MountainFormFacts;
    fn catalogue() -> &'static Catalogue<MountainFormFacts> {
        &MOUNTAIN_FORMS
    }
}

impl Closed for MountainForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// What is known where a mountain range or seafloor belt footprint is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MountainGround {
    pub belt: MountainBelt,
    pub relief_m: f64,
    pub compression: f64,
    pub extension: f64,
    pub bedding: f64,
    pub cold_c: Option<f64>,
}

impl Inputs for MountainGround {
    fn typical() -> Self {
        Self {
            belt: MountainBelt::TerrestrialRange,
            relief_m: 1_800.,
            compression: 0.7,
            extension: 0.2,
            bedding: 0.35,
            cold_c: Some(-8.),
        }
    }
}

impl Figured for MountainFormFacts {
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

impl Weighed<MountainGround> for MountainFormFacts {
    fn weight(&self, g: &MountainGround) -> f64 {
        let f = &self.favour;
        let belt = match g.belt {
            MountainBelt::TerrestrialRange => f.belt.terrestrial_range,
            MountainBelt::SpreadingRidge => f.belt.spreading_ridge,
            MountainBelt::SubductionTrench => f.belt.subduction_trench,
        };
        if belt <= 0. {
            return 0.;
        }
        // High peaks carry their own alpine cold at lapse rate ~6.5 C / km above sea level.
        let effective_cold = g
            .cold_c
            .map(|c| c - 0.0055 * g.relief_m.max(0.))
            .unwrap_or(-6. - 0.0055 * g.relief_m.max(0.));
        belt * ramp(f.relief, g.relief_m.abs())
            * ramp(f.compression, g.compression.clamp(0., 1.))
            * ramp(f.extension, g.extension.clamp(0., 1.))
            * ramp(f.bedding, g.bedding.clamp(0., 1.))
            * ramp(f.cold, effective_cold)
    }
}

const FAULT_FACETS: &[Facet] = &[facet(0.), facet(0.55), facet(-0.55)];
const RIDGE_TRANSFORM_FACETS: &[Facet] = &[facet(0.), facet(FRAC_PI_2)];

pub static MOUNTAIN_FORMS: Catalogue<MountainFormFacts> = Catalogue {
    id: "mountain-form",
    name: "Mountain and belt forms",
    about: "The kinds of margin and footprint an orogenic range, fold belt, fault-block \
        range, worn massif, submarine spreading ridge, or subduction trench takes across \
        scales, and the tectonic and climatic causes that favour each.",
    items: &[
        MountainFormFacts {
            entry: Entry::new(MountainForm::AlpineGlaciated, "Glaciated alpine massif").about(
                "A high or cold collision massif carved by valley and cirque glaciers: deep \
                 amphitheatre cirques and trough valleys bitten into the range between sharp \
                 cusped arête spurs, with glaciated bastion knolls beyond the mouths.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(200., 0.13),
                    k(2_000., 0.16),
                    k(20_000., 0.08),
                    k(64_000., 0.04),
                ],
                cusp: &[k(1., 0.85)],
                skew: NONE,
                patchiness: &[k(1., 0.42)],
                grain: &[k(1., 1.15)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(200., 0.14),
                    k(2_000., 0.21),
                    k(16_000., 0.08),
                    k(64_000., 0.02),
                ],
                aspect: &[k(300., 1.10), k(4_000., 1.48), k(20_000., 0.95)],
                spread: &[k(1., 0.36)],
                taper: &[k(1., 0.88)],
                wander: &[k(1., 0.12)],
                lean: &[k(1., 0.12)],
                grain: &[k(1., 0.18)],
            },
            capes: MotifFigures {
                rate: &[
                    k(200., 0.11),
                    k(2_000., 0.15),
                    k(20_000., 0.05),
                    k(64_000., 0.02),
                ],
                aspect: &[k(300., 1.25), k(5_000., 1.62), k(24_000., 0.90)],
                spread: &[k(1., 0.30)],
                taper: &[k(1., 0.14)],
                wander: &[k(1., 0.10)],
                lean: &[k(1., 0.12)],
                grain: &[k(1., 0.20)],
            },
            outliers: IslandFigures {
                rate: &[k(400., 0.045), k(4_000., 0.025), k(24_000., 0.)],
                members: &[k(1., 1.8)],
                offset: &[k(1., 0.72)],
                spread: &[k(1., 0.85)],
                elongation: &[k(1., 1.45)],
                parallel: &[k(1., 0.25)],
                grain: &[k(1., 0.30)],
            },
            spread: 0.3,
            coupling: 0.6,
            favour: MountainFavour {
                belt: BeltFavour {
                    terrestrial_range: 1.,
                    spreading_ridge: 0.,
                    subduction_trench: 0.,
                },
                relief: &[k(400., 0.05), k(1_400., 0.65), k(2_600., 1.3)],
                compression: &[k(0., 0.3), k(0.6, 1.), k(1., 1.3)],
                extension: ONE,
                bedding: &[k(0., 1.2), k(0.7, 0.5)],
                cold: &[k(-28., 1.4), k(-16., 0.8), k(-8., 0.15), k(0., 0.)],
            },
            teachers: "Synthetic: nested cirque bowls at short lengths and U-shaped glacial \
                troughs with sharp horn spurs at regional lengths (shape_forms teach); written \
                after the Mont Blanc massif, Southern Alps, and Coast Mountains; fitted with \
                shape_forms fit",
        },
        MountainFormFacts {
            entry: Entry::new(
                MountainForm::CordilleranDissected,
                "Canyon-dissected cordillera",
            )
            .about(
                "An unglaciated compressional mountain belt deeply incised by headward river \
                 canyons: long branching V-valleys separated by dendritic tapering ridge \
                 spurs and piedmont foothill outliers.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(200., 0.08),
                    k(2_000., 0.11),
                    k(20_000., 0.07),
                    k(64_000., 0.04),
                ],
                cusp: &[k(1., 0.42)],
                skew: NONE,
                patchiness: &[k(1., 0.55)],
                grain: &[k(1., 1.25)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(200., 0.10),
                    k(2_000., 0.19),
                    k(16_000., 0.08),
                    k(64_000., 0.02),
                ],
                aspect: &[k(300., 1.55), k(3_500., 2.35), k(24_000., 1.05)],
                spread: &[k(1., 0.45)],
                taper: &[k(1., 0.18)],
                wander: &[k(1., 0.36)],
                lean: &[k(1., 0.28)],
                grain: &[k(1., 0.18)],
            },
            capes: MotifFigures {
                rate: &[
                    k(200., 0.06),
                    k(2_000., 0.07),
                    k(20_000., 0.04),
                    k(64_000., 0.01),
                ],
                aspect: &[k(300., 1.05), k(5_000., 1.35), k(24_000., 0.85)],
                spread: &[k(1., 0.38)],
                taper: &[k(1., 0.35)],
                wander: &[k(1., 0.26)],
                lean: &[k(1., 0.24)],
                grain: &[k(1., 0.20)],
            },
            outliers: IslandFigures {
                rate: &[k(500., 0.025), k(4_000., 0.015), k(24_000., 0.)],
                members: &[k(1., 1.6)],
                offset: &[k(1., 0.8)],
                spread: &[k(1., 1.0)],
                elongation: &[k(1., 1.8)],
                parallel: &[k(1., 0.4)],
                grain: &[k(1., 0.3)],
            },
            spread: 0.3,
            coupling: 0.6,
            favour: MountainFavour {
                belt: BeltFavour {
                    terrestrial_range: 1.,
                    spreading_ridge: 0.,
                    subduction_trench: 0.,
                },
                relief: &[k(300., 0.3), k(1_200., 1.), k(2_800., 1.1)],
                compression: &[k(0., 0.25), k(0.5, 1.), k(1., 1.35)],
                extension: &[k(0., 1.), k(0.8, 0.45)],
                bedding: &[k(0., 1.15), k(0.65, 0.55)],
                cold: &[k(-25., 0.15), k(-12., 0.85), k(5., 1.2)],
            },
            teachers: "Synthetic: branching tapering V-canyons cutting headward between \
                dendritic ridge spurs (shape_forms teach); written after the Andes eastern \
                front, San Gabriel Mountains, and Taiwan Central Range; fitted with \
                shape_forms fit",
        },
        MountainFormFacts {
            entry: Entry::new(MountainForm::FaultBlockFront, "Faceted fault-block front").about(
                "A horst block raised along range-bounding normal faults: a straight faceted \
                 escarpment front notched at regular intervals by short steep wineglass \
                 canyons, with small fault-sliver blocks stepped along strike.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.035), k(2_000., 0.045), k(20_000., 0.035)],
                cusp: &[k(1., 0.62)],
                skew: NONE,
                patchiness: &[k(1., 0.28)],
                grain: &[k(1., 2.4)],
                facet: &[k(400., 0.78), k(16_000., 0.88)],
                facets: FAULT_FACETS,
            },
            inlets: MotifFigures {
                rate: &[k(200., 0.18), k(1_800., 0.22), k(16_000., 0.03)],
                aspect: &[k(300., 1.50), k(2_500., 1.85), k(20_000., 0.95)],
                spread: &[k(1., 0.24)],
                taper: &[k(1., 0.22)],
                wander: &[k(1., 0.04)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[k(200., 0.02), k(2_000., 0.025), k(20_000., 0.02)],
                aspect: &[k(1., 0.55)],
                spread: &[k(1., 0.22)],
                taper: &[k(1., 0.55)],
                wander: &[k(1., 0.04)],
                lean: NONE,
                grain: &[k(1., 0.80)],
            },
            outliers: IslandFigures {
                rate: &[k(500., 0.03), k(4_000., 0.025), k(32_000., 0.01)],
                members: &[k(1., 1.4)],
                offset: &[k(1., 0.65)],
                spread: &[k(1., 0.8)],
                elongation: &[k(1., 2.6)],
                parallel: &[k(1., 0.85)],
                grain: &[k(1., 0.85)],
            },
            spread: 0.25,
            coupling: 0.55,
            favour: MountainFavour {
                belt: BeltFavour {
                    terrestrial_range: 1.,
                    spreading_ridge: 0.,
                    subduction_trench: 0.,
                },
                relief: &[k(300., 0.4), k(1_200., 1.1)],
                compression: &[k(0., 1.1), k(0.7, 0.35)],
                extension: &[k(0., 0.08), k(0.35, 0.75), k(0.8, 1.5)],
                bedding: ONE,
                cold: ONE,
            },
            teachers: "Synthetic: fault-faceted segments stepped en echelon and notched by \
                short wineglass canyons (shape_forms teach); written after the Wasatch Front, \
                Tetons, and Basin-and-Range horsts; fitted with shape_forms fit",
        },
        MountainFormFacts {
            entry: Entry::new(MountainForm::FoldThrustBelt, "Fold-and-thrust belt").about(
                "Compressed sedimentary strata buckled into en-echelon anticlinal ridges and \
                 synclinal valleys: plunging fold noses, narrow cross-strike water gaps, and \
                 long parallel hogback ridges standing apart before the thrust front.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(200., 0.05),
                    k(2_000., 0.08),
                    k(20_000., 0.07),
                    k(64_000., 0.04),
                ],
                cusp: &[k(1., 0.20)],
                skew: NONE,
                patchiness: &[k(1., 0.42)],
                grain: &[k(1., 2.8)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(300., 0.05),
                    k(3_000., 0.08),
                    k(16_000., 0.05),
                    k(64_000., 0.02),
                ],
                aspect: &[k(500., 0.95), k(6_000., 1.35), k(30_000., 0.85)],
                spread: &[k(1., 0.32)],
                taper: &[k(1., 0.48)],
                wander: &[k(1., 0.08)],
                lean: &[k(1., 0.38)],
                grain: &[k(1., 0.72)],
            },
            capes: MotifFigures {
                rate: &[
                    k(300., 0.11),
                    k(3_500., 0.18),
                    k(20_000., 0.10),
                    k(64_000., 0.03),
                ],
                aspect: &[k(500., 1.35), k(6_000., 2.10), k(30_000., 1.10)],
                spread: &[k(1., 0.34)],
                taper: &[k(1., 0.36)],
                wander: &[k(1., 0.08)],
                lean: &[k(1., 0.44)],
                grain: &[k(1., 0.80)],
            },
            outliers: IslandFigures {
                rate: &[
                    k(500., 0.045),
                    k(5_000., 0.05),
                    k(24_000., 0.012),
                    k(64_000., 0.),
                ],
                members: &[k(1., 2.3)],
                offset: &[k(1., 0.90)],
                spread: &[k(1., 1.15)],
                elongation: &[k(1., 3.5)],
                parallel: &[k(1., 0.90)],
                grain: &[k(1., 0.82)],
            },
            spread: 0.28,
            coupling: 0.6,
            favour: MountainFavour {
                belt: BeltFavour {
                    terrestrial_range: 1.,
                    spreading_ridge: 0.,
                    subduction_trench: 0.,
                },
                relief: &[k(250., 0.5), k(1_100., 1.1), k(2_600., 0.8)],
                compression: &[k(0., 0.15), k(0.45, 0.95), k(1., 1.4)],
                extension: &[k(0., 1.), k(0.7, 0.3)],
                bedding: &[k(0., 0.05), k(0.35, 0.6), k(0.75, 1.5)],
                cold: ONE,
            },
            teachers: "Synthetic: plunging strike-aligned anticlinal noses, synclinal coves, \
                water-gap breaches, and detached hogback bars (shape_forms teach); written \
                after the Valley-and-Ridge Appalachians, Jura, and Zagros; fitted with \
                shape_forms fit",
        },
        MountainFormFacts {
            entry: Entry::new(MountainForm::WornMassif, "Worn upland massif").about(
                "An ancient shield or crystalline dome softened by long erosion: broad, gently \
                 curving embayments and low rounded lobes, with residual tors and monadnock \
                 hills standing off the piedmont.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.035), k(2_000., 0.055), k(20_000., 0.065)],
                cusp: &[k(1., 0.08)],
                skew: NONE,
                patchiness: &[k(1., 0.55)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[k(200., 0.035), k(2_000., 0.05), k(20_000., 0.045)],
                aspect: &[k(1., 0.72)],
                spread: &[k(1., 0.35)],
                taper: &[k(1., 0.82)],
                wander: &[k(1., 0.22)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[k(200., 0.045), k(2_000., 0.06), k(20_000., 0.055)],
                aspect: &[k(1., 0.78)],
                spread: &[k(1., 0.35)],
                taper: &[k(1., 0.85)],
                wander: &[k(1., 0.18)],
                lean: NONE,
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: &[k(500., 0.065), k(4_000., 0.038), k(32_000., 0.008)],
                members: &[k(1., 2.4)],
                offset: &[k(1., 1.05)],
                spread: &[k(1., 1.45)],
                elongation: &[k(1., 1.18)],
                parallel: &[k(1., 0.12)],
                grain: NONE,
            },
            spread: 0.25,
            coupling: 0.5,
            favour: MountainFavour {
                belt: BeltFavour {
                    terrestrial_range: 1.,
                    spreading_ridge: 0.,
                    subduction_trench: 0.,
                },
                relief: &[k(150., 1.2), k(800., 0.9), k(1_800., 0.25)],
                compression: &[k(0., 1.3), k(0.5, 0.45), k(1., 0.1)],
                extension: &[k(0., 1.2), k(0.5, 0.45), k(1., 0.1)],
                bedding: &[k(0., 1.2), k(0.7, 0.4)],
                cold: ONE,
            },
            teachers: "Synthetic: broad shallow drainage bights, rounded swells, and scattered \
                monadnock outliers (shape_forms teach); written after the Massif Central, \
                Black Forest, and Adirondacks; fitted with shape_forms fit",
        },
        MountainFormFacts {
            entry: Entry::new(MountainForm::SpreadingRidge, "Submarine spreading ridge").about(
                "A divergent mid-ocean ridge axis segmented at right angles by transform \
                 fracture zones and flanked by strike-parallel abyssal-hill fault blocks.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.05), k(2_000., 0.08), k(20_000., 0.09)],
                cusp: &[k(1., 0.35)],
                skew: NONE,
                patchiness: &[k(1., 0.4)],
                grain: &[k(1., 2.4)],
                facet: &[k(1_000., 0.7), k(32_000., 0.85)],
                facets: RIDGE_TRANSFORM_FACETS,
            },
            inlets: MotifFigures {
                rate: &[
                    k(500., 0.06),
                    k(4_000., 0.10),
                    k(20_000., 0.07),
                    k(64_000., 0.025),
                ],
                aspect: &[k(1., 1.05)],
                spread: &[k(1., 0.35)],
                taper: &[k(1., 0.7)],
                wander: &[k(1., 0.05)],
                lean: NONE,
                grain: &[k(1., 0.2)],
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.06),
                    k(4_000., 0.09),
                    k(20_000., 0.06),
                    k(64_000., 0.025),
                ],
                aspect: &[k(1., 0.95)],
                spread: &[k(1., 0.35)],
                taper: &[k(1., 0.8)],
                wander: &[k(1., 0.05)],
                lean: NONE,
                grain: &[k(1., 0.45)],
            },
            outliers: IslandFigures {
                rate: &[k(1_000., 0.025), k(8_000., 0.02), k(32_000., 0.)],
                members: &[k(1., 2.2)],
                offset: &[k(1., 0.75)],
                spread: &[k(1., 1.0)],
                elongation: &[k(1., 3.4)],
                parallel: &[k(1., 0.9)],
                grain: &[k(1., 0.9)],
            },
            spread: 0.25,
            coupling: 0.55,
            favour: MountainFavour {
                belt: BeltFavour {
                    terrestrial_range: 0.,
                    spreading_ridge: 1.5,
                    subduction_trench: 0.,
                },
                relief: ONE,
                compression: ONE,
                extension: ONE,
                bedding: ONE,
                cold: ONE,
            },
            teachers: "Synthetic: ridge-parallel blocks stepped across orthogonal transform \
                notches with abyssal fault slivers (shape_forms teach); written after the \
                Mid-Atlantic and Reykjanes Ridges; fitted with shape_forms fit",
        },
        MountainFormFacts {
            entry: Entry::new(MountainForm::SubductionTrench, "Subduction trench").about(
                "A deep arcuate oceanic trench where a bending slab sinks: a sweeping margin \
                 bitten by occasional seamount-collision scars and flanked by narrow outer-rise \
                 normal-fault slivers.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.03), k(2_000., 0.04), k(20_000., 0.03)],
                cusp: &[k(1., 0.55)],
                skew: NONE,
                patchiness: &[k(1., 0.35)],
                grain: &[k(1., 1.6)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(300., 0.10),
                    k(3_000., 0.14),
                    k(16_000., 0.08),
                    k(48_000., 0.01),
                ],
                aspect: &[k(1., 0.45)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.9)],
                wander: &[k(1., 0.06)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(500., 0.04),
                    k(4_000., 0.05),
                    k(24_000., 0.02),
                    k(48_000., 0.),
                ],
                aspect: &[k(1., 0.45)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.7)],
                wander: &[k(1., 0.05)],
                lean: NONE,
                grain: &[k(1., 0.35)],
            },
            outliers: IslandFigures {
                rate: NONE,
                members: &[k(1., 1.3)],
                offset: &[k(1., 0.6)],
                spread: &[k(1., 0.6)],
                elongation: &[k(1., 3.2)],
                parallel: &[k(1., 0.9)],
                grain: &[k(1., 0.9)],
            },
            spread: 0.2,
            coupling: 0.5,
            favour: MountainFavour {
                belt: BeltFavour {
                    terrestrial_range: 0.,
                    spreading_ridge: 0.,
                    subduction_trench: 1.5,
                },
                relief: ONE,
                compression: ONE,
                extension: ONE,
                bedding: ONE,
                cold: ONE,
            },
            teachers: "Synthetic: smooth arcuate trench wall indented by seamount-subduction \
                embayments and narrow outer-rise horst slivers (shape_forms teach); written \
                after the Mariana, Peru-Chile, and Japan Trenches; fitted with shape_forms fit",
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tectonic_setting_and_cold_choose_matching_mountain_forms() {
        let w = |f: MountainForm, g: &MountainGround| f.item().weight(g);
        let alpine = MountainGround {
            belt: MountainBelt::TerrestrialRange,
            relief_m: 3_200.,
            compression: 0.9,
            extension: 0.1,
            bedding: 0.15,
            cold_c: Some(-18.),
        };
        let fold = MountainGround {
            belt: MountainBelt::TerrestrialRange,
            relief_m: 1_100.,
            compression: 0.85,
            extension: 0.1,
            bedding: 0.9,
            cold_c: Some(4.),
        };
        let horst = MountainGround {
            belt: MountainBelt::TerrestrialRange,
            relief_m: 1_500.,
            compression: 0.1,
            extension: 0.9,
            bedding: 0.3,
            cold_c: Some(2.),
        };
        let shield = MountainGround {
            belt: MountainBelt::TerrestrialRange,
            relief_m: 500.,
            compression: 0.05,
            extension: 0.05,
            bedding: 0.1,
            cold_c: Some(2.),
        };
        let ridge = MountainGround {
            belt: MountainBelt::SpreadingRidge,
            ..MountainGround::typical()
        };
        let trench = MountainGround {
            belt: MountainBelt::SubductionTrench,
            ..MountainGround::typical()
        };
        assert!(w(MountainForm::AlpineGlaciated, &alpine) > w(MountainForm::WornMassif, &alpine));
        assert!(
            w(MountainForm::FoldThrustBelt, &fold) > w(MountainForm::CordilleranDissected, &fold)
        );
        assert!(
            w(MountainForm::FaultBlockFront, &horst)
                > w(MountainForm::CordilleranDissected, &horst)
        );
        assert!(w(MountainForm::WornMassif, &shield) > w(MountainForm::AlpineGlaciated, &shield));
        assert!(w(MountainForm::SpreadingRidge, &ridge) > 0.);
        assert_eq!(w(MountainForm::AlpineGlaciated, &ridge), 0.);
        assert!(w(MountainForm::SubductionTrench, &trench) > 0.);
        assert_eq!(w(MountainForm::SpreadingRidge, &trench), 0.);
    }
}
