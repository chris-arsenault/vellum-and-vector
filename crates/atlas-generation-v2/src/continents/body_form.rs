//! Continent plans: the macro tectonic body habits a world's continents are assembled from
//! before their coasts are shaped by [`super::coast_form::COAST_FORMS`] (ADR 0027, ADR 0032).
//!
//! Each continent grows by flooding a skeleton of blocks, axial spines, walked peninsular
//! arms, and narrow isthmus bridges. The plan sets those macro proportions — whether a
//! landmass stands as one compact craton, a composite mass enclosing inland seas and hooked
//! peninsulas, a sweeping cordilleran ribbon, twin blocks joined across an isthmus, or a
//! rifted subcontinental cluster — while shoreline motifs at every finer length belong to
//! [`super::coast_form::COAST_FORMS`].
use crate::figures::{k, ramp, Knot};
use atlas_catalogue::{
    Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Span, Weighed,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A macro continental assembly habit.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum ContinentPlan {
    CompactCraton,
    PeninsularSea,
    CordilleranRibbon,
    IsthmusLinked,
    RiftedArchipelago,
}

impl ContinentPlan {
    pub const ALL: [Self; 5] = [
        Self::CompactCraton,
        Self::PeninsularSea,
        Self::CordilleranRibbon,
        Self::IsthmusLinked,
        Self::RiftedArchipelago,
    ];
}

/// The causes that favour a continental body plan.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContinentFavour {
    /// Weight by this continent's share of the world's free land (`0..=1`).
    pub area_share: &'static [Knot],
    /// Weight by the world's tectonic fragmentation control (`0..=1`).
    pub fragmentation: &'static [Knot],
    /// Weight by how far poleward the continent's core lies (`|latitude| / 90`).
    pub poleward_share: &'static [Knot],
}

/// One [`ContinentPlan`] of [`CONTINENT_PLANS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContinentPlanFacts {
    #[serde(flatten)]
    pub entry: Entry<ContinentPlan>,
    /// Number of crustal blocks assembled into the continent (drawn inclusively after rounding).
    pub blocks: Span,
    /// Relative area share of each secondary block compared with the primary block.
    pub secondary_share: Span,
    /// Separation between a secondary block and its parent in multiples of their combined
    /// half-widths; values above `1.05` leave open water spanned by an isthmus bridge.
    pub apart: Span,
    /// Half-length of each block's main spine in multiples of its half-width.
    pub spine: Span,
    /// Number of walked peninsular arms radiating from each block.
    pub arms: Span,
    /// Length of a peninsular arm in multiples of its block's half-width.
    pub arm_length: Span,
    /// Half-width at an arm's root as a share of its block's half-width.
    pub arm_root: Span,
    /// Half-width at an arm's tip as a share of its root half-width.
    pub arm_tip_share: Span,
    /// Half-width of a land bridge connecting non-overlapping blocks as a share of the
    /// narrower block's half-width.
    pub neck_share: Span,
    /// Amplitude of the broad tectonic warp bending axes and blocks, as a share of the
    /// primary block's half-width.
    pub bend_share: f64,
    /// Physical wavelength range in metres of regional embayments and promontories on the
    /// macro body field.
    pub form_wavelength_m: Span,
    /// Strength of regional embayment variation on the macro body field.
    pub form_amplitude: f64,
    pub favour: ContinentFavour,
}

impl CatalogueItem for ContinentPlanFacts {
    type Key = ContinentPlan;
    fn entry(&self) -> &Entry<ContinentPlan> {
        &self.entry
    }
}

impl CatalogueKey for ContinentPlan {
    type Item = ContinentPlanFacts;
    fn catalogue() -> &'static Catalogue<ContinentPlanFacts> {
        &CONTINENT_PLANS
    }
}

impl Closed for ContinentPlan {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// What is known where a continent's macro body plan is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContinentGround {
    /// Share of the world's free continental area allocated to this landmass (`0..=1`).
    pub area_share: f64,
    /// Authored world fragmentation (`0..=1`).
    pub fragmentation: f64,
    /// Poleward position of the continent's core (`|latitude| / 90`, or `0.35` on a plane).
    pub poleward_share: f64,
}

impl Inputs for ContinentGround {
    fn typical() -> Self {
        Self {
            area_share: 0.25,
            fragmentation: 0.36,
            poleward_share: 0.35,
        }
    }
}

impl Weighed<ContinentGround> for ContinentPlanFacts {
    fn weight(&self, g: &ContinentGround) -> f64 {
        let f = &self.favour;
        ramp(f.area_share, g.area_share.clamp(0., 1.))
            * ramp(f.fragmentation, g.fragmentation.clamp(0., 1.))
            * ramp(f.poleward_share, g.poleward_share.clamp(0., 1.))
    }
}

pub static CONTINENT_PLANS: Catalogue<ContinentPlanFacts> = Catalogue {
    id: "continent-plan",
    name: "Continent plans",
    about: "The macro tectonic assemblies a continent can grow from before coast forms shape \
        its shores: compact cratons, peninsular masses with inland seas, cordilleran \
        ribbons, isthmus-linked twin blocks, and rifted subcontinental clusters.",
    items: &[
        ContinentPlanFacts {
            entry: Entry::new(ContinentPlan::CompactCraton, "Compact craton").about(
                "A broad, cohesive shield mass of one or two tightly sutured blocks with \
                 broad lobes and gentle regional bights rather than long peninsulas.",
            ),
            blocks: Span::new(1., 2.),
            secondary_share: Span::new(0.35, 0.75),
            apart: Span::new(0.45, 0.85),
            spine: Span::new(0.15, 0.65),
            arms: Span::new(0., 2.),
            arm_length: Span::new(0.6, 1.3),
            arm_root: Span::new(0.28, 0.45),
            arm_tip_share: Span::new(0.45, 0.75),
            neck_share: Span::new(0.12, 0.22),
            bend_share: 0.18,
            form_wavelength_m: Span::new(220_000., 420_000.),
            form_amplitude: 0.55,
            favour: ContinentFavour {
                area_share: &[k(0.05, 0.6), k(0.25, 1.1), k(0.65, 0.9)],
                fragmentation: &[k(0., 1.6), k(0.4, 0.9), k(0.85, 0.25)],
                poleward_share: &[k(0., 0.85), k(0.55, 1.1), k(0.85, 1.35)],
            },
        },
        ContinentPlanFacts {
            entry: Entry::new(
                ContinentPlan::PeninsularSea,
                "Peninsular and inland-sea mass",
            )
            .about(
                "Several sutured blocks enclosing marginal gulfs and radiating long, tapering \
                 peninsulas that hook around coastal seas.",
            ),
            blocks: Span::new(2., 4.),
            secondary_share: Span::new(0.28, 0.85),
            apart: Span::new(0.70, 1.25),
            spine: Span::new(0.45, 1.15),
            arms: Span::new(2., 5.),
            arm_length: Span::new(1.4, 3.2),
            arm_root: Span::new(0.18, 0.34),
            arm_tip_share: Span::new(0.18, 0.48),
            neck_share: Span::new(0.07, 0.16),
            bend_share: 0.38,
            form_wavelength_m: Span::new(130_000., 260_000.),
            form_amplitude: 0.82,
            favour: ContinentFavour {
                area_share: &[k(0.08, 0.35), k(0.28, 1.15), k(0.65, 1.45)],
                fragmentation: &[k(0., 0.5), k(0.4, 1.2), k(0.85, 1.1)],
                poleward_share: &[k(0., 1.), k(0.6, 1.05), k(0.9, 0.7)],
            },
        },
        ContinentPlanFacts {
            entry: Entry::new(ContinentPlan::CordilleranRibbon, "Cordilleran ribbon").about(
                "An elongated landmass built along a sweeping axial spine, curving gently \
                 with only modest side promontories.",
            ),
            blocks: Span::new(1., 2.),
            secondary_share: Span::new(0.25, 0.65),
            apart: Span::new(0.75, 1.15),
            spine: Span::new(1.75, 3.10),
            arms: Span::new(0., 2.),
            arm_length: Span::new(0.8, 1.8),
            arm_root: Span::new(0.16, 0.30),
            arm_tip_share: Span::new(0.20, 0.50),
            neck_share: Span::new(0.08, 0.16),
            bend_share: 0.42,
            form_wavelength_m: Span::new(160_000., 320_000.),
            form_amplitude: 0.62,
            favour: ContinentFavour {
                area_share: &[k(0.04, 1.25), k(0.22, 1.05), k(0.55, 0.5)],
                fragmentation: &[k(0., 0.8), k(0.45, 1.1), k(0.9, 0.85)],
                poleward_share: &[k(0., 1.05), k(0.5, 1.), k(0.9, 0.75)],
            },
        },
        ContinentPlanFacts {
            entry: Entry::new(ContinentPlan::IsthmusLinked, "Isthmus-linked twin blocks").about(
                "Two or three substantial continental masses held apart across an ocean bight \
                 and joined by a narrow wandering land bridge.",
            ),
            blocks: Span::new(2., 3.),
            secondary_share: Span::new(0.50, 0.95),
            apart: Span::new(1.30, 2.00),
            spine: Span::new(0.35, 1.15),
            arms: Span::new(1., 3.),
            arm_length: Span::new(0.9, 2.2),
            arm_root: Span::new(0.18, 0.35),
            arm_tip_share: Span::new(0.25, 0.55),
            neck_share: Span::new(0.04, 0.11),
            bend_share: 0.28,
            form_wavelength_m: Span::new(150_000., 300_000.),
            form_amplitude: 0.68,
            favour: ContinentFavour {
                area_share: &[k(0.06, 0.2), k(0.25, 0.95), k(0.55, 1.4)],
                fragmentation: &[k(0., 0.45), k(0.38, 1.15), k(0.85, 0.8)],
                poleward_share: &[k(0., 1.1), k(0.55, 0.95), k(0.9, 0.55)],
            },
        },
        ContinentPlanFacts {
            entry: Entry::new(
                ContinentPlan::RiftedArchipelago,
                "Rifted subcontinental cluster",
            )
            .about(
                "A broken assembly of several smaller blocks, thin necks and branching \
                 ribbons predisposed to rifting and marginal-sea breakup.",
            ),
            blocks: Span::new(3., 5.),
            secondary_share: Span::new(0.22, 0.75),
            apart: Span::new(1.08, 1.85),
            spine: Span::new(0.7, 1.7),
            arms: Span::new(2., 4.),
            arm_length: Span::new(1.2, 2.9),
            arm_root: Span::new(0.14, 0.28),
            arm_tip_share: Span::new(0.18, 0.45),
            neck_share: Span::new(0.04, 0.10),
            bend_share: 0.40,
            form_wavelength_m: Span::new(110_000., 220_000.),
            form_amplitude: 0.88,
            favour: ContinentFavour {
                area_share: &[k(0.03, 1.4), k(0.22, 1.05), k(0.55, 0.45)],
                fragmentation: &[k(0., 0.1), k(0.35, 0.65), k(0.75, 1.55), k(1., 1.85)],
                poleward_share: &[k(0., 1.), k(0.6, 1.), k(0.9, 0.85)],
            },
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmentation_and_area_shift_continental_plan_odds() {
        let w = |p: ContinentPlan, g: &ContinentGround| p.item().weight(g);
        let quiet_shield = ContinentGround {
            area_share: 0.35,
            fragmentation: 0.05,
            poleward_share: 0.65,
        };
        let broken_small = ContinentGround {
            area_share: 0.08,
            fragmentation: 0.9,
            poleward_share: 0.25,
        };
        let large_composite = ContinentGround {
            area_share: 0.55,
            fragmentation: 0.45,
            poleward_share: 0.35,
        };
        assert!(
            w(ContinentPlan::CompactCraton, &quiet_shield)
                > 3. * w(ContinentPlan::RiftedArchipelago, &quiet_shield)
        );
        assert!(
            w(ContinentPlan::RiftedArchipelago, &broken_small)
                > 3. * w(ContinentPlan::CompactCraton, &broken_small)
        );
        assert!(
            w(ContinentPlan::PeninsularSea, &large_composite)
                > w(ContinentPlan::CordilleranRibbon, &large_composite)
        );
        assert!(
            w(ContinentPlan::IsthmusLinked, &large_composite)
                > w(ContinentPlan::IsthmusLinked, &broken_small)
        );
    }
}
