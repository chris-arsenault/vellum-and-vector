//! Crater forms: the kinds of rim and ejecta footprint an impact structure takes from
//! fresh hypervelocity excavation through complex slump-terrace collapse to ancient eroded
//! astrobleme rings (ADR 0027, ADR 0032).
//!
//! An impact structure starts from a round oval about its target point, keeping the crater
//! structure on its left. Below its radius, [`CRATER_FORMS`] shapes the rim and continuous
//! ejecta margin: radial ejecta lobes and secondary-crater outliers on fresh bowls, arcuate
//! slump scallops and rim gullies on terraced complex craters, and deep river breaches with
//! broken shock-hardened ring remnants on ancient astroblemes.
use crate::figures::{
    k, ramp, Figured, IslandFigures, Knot, MotifFigures, RoughnessFigures, NONE, ONE,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_chance::profile::Variation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Morphological habit of an impact crater's rim and ejecta footprint.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum CraterForm {
    FreshEjecta,
    TerracedComplex,
    PeakRingBasin,
    ErodedAstrobleme,
}

impl CraterForm {
    pub const ALL: [Self; 4] = [
        Self::FreshEjecta,
        Self::TerracedComplex,
        Self::PeakRingBasin,
        Self::ErodedAstrobleme,
    ];
}

/// The causes that favour a crater form.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CraterFavour {
    /// Weight by crater diameter in metres: gravity collapses cavities above several km into
    /// terraced complex craters with central uplifts.
    pub diameter: &'static [Knot],
    /// Weight by preservation in `[0, 1]`, from deeply eroded ancient astrobleme (`0`) to
    /// freshly excavated ejecta blanket (`1`).
    pub preservation: &'static [Knot],
    pub dry_weight: f64,
    pub marine_weight: f64,
}

/// One [`CraterForm`] of [`CRATER_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CraterFormFacts {
    #[serde(flatten)]
    pub entry: Entry<CraterForm>,
    pub roughness: RoughnessFigures,
    pub inlets: MotifFigures,
    pub capes: MotifFigures,
    /// Secondary craters, ejecta blocks, or detached astrobleme ring remnants beyond the rim.
    pub outliers: IslandFigures,
    pub spread: f64,
    pub coupling: f64,
    pub favour: CraterFavour,
    pub teachers: &'static str,
}

impl CatalogueItem for CraterFormFacts {
    type Key = CraterForm;
    fn entry(&self) -> &Entry<CraterForm> {
        &self.entry
    }
}

impl CatalogueKey for CraterForm {
    type Item = CraterFormFacts;
    fn catalogue() -> &'static Catalogue<CraterFormFacts> {
        &CRATER_FORMS
    }
}

impl Closed for CraterForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// What is known where an impact crater's footprint is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CraterGround {
    pub diameter_m: f64,
    pub preservation: f64,
    pub marine: bool,
}

impl Inputs for CraterGround {
    fn typical() -> Self {
        Self {
            diameter_m: 14_000.,
            preservation: 0.6,
            marine: false,
        }
    }
}

impl Figured for CraterFormFacts {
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

impl Weighed<CraterGround> for CraterFormFacts {
    fn weight(&self, g: &CraterGround) -> f64 {
        let f = &self.favour;
        let medium = if g.marine {
            f.marine_weight
        } else {
            f.dry_weight
        };
        medium
            * ramp(f.diameter, g.diameter_m.max(0.))
            * ramp(f.preservation, g.preservation.clamp(0., 1.))
    }
}

pub static CRATER_FORMS: Catalogue<CraterFormFacts> = Catalogue {
    id: "crater-form",
    name: "Impact crater forms",
    about: "The kinds of rim and ejecta footprint an impact crater takes across its diameter \
        and erosional age: fresh lobate ejecta bowls, slump-terraced complex craters, and \
        deeply worn astrobleme rings.",
    items: &[
        CraterFormFacts {
            entry: Entry::new(CraterForm::FreshEjecta, "Fresh ejecta-blanket crater").about(
                "A young impact structure whose raised rim and continuous ejecta apron remain \
                 intact: radial fluidized ejecta lobes reaching out over the plain and small \
                 secondary-impact and boulder clusters beyond the blanket edge.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(125., 0.07), k(2_000., 0.08), k(24_000., 0.04)],
                cusp: &[k(1., 0.35)],
                skew: NONE,
                patchiness: &[k(1., 0.35)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(125., 0.03),
                    k(1_500., 0.04),
                    k(12_000., 0.02),
                    k(32_000., 0.),
                ],
                aspect: &[k(1., 0.55)],
                spread: &[k(1., 0.28)],
                taper: &[k(1., 0.50)],
                wander: &[k(1., 0.12)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(125., 0.16),
                    k(1_500., 0.22),
                    k(12_000., 0.08),
                    k(32_000., 0.02),
                ],
                aspect: &[k(200., 1.15), k(3_000., 1.45), k(20_000., 0.75)],
                spread: &[k(1., 0.44)],
                taper: &[k(1., 0.90)],
                wander: &[k(1., 0.26)],
                lean: &[k(1., 0.16)],
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: &[
                    k(200., 0.07),
                    k(2_000., 0.045),
                    k(16_000., 0.008),
                    k(32_000., 0.),
                ],
                members: &[k(1., 2.8)],
                offset: &[k(1., 1.05)],
                spread: &[k(1., 1.55)],
                elongation: &[k(1., 1.12)],
                parallel: NONE,
                grain: NONE,
            },
            spread: 0.25,
            coupling: 0.55,
            favour: CraterFavour {
                diameter: &[k(500., 1.3), k(8_000., 1.0), k(40_000., 0.65)],
                preservation: &[k(0., 0.), k(0.45, 0.15), k(0.75, 1.1), k(1., 1.6)],
                dry_weight: 1.,
                marine_weight: 0.7,
            },
            teachers: "Synthetic: radial ejecta-flow tongueslobed at their fronts and small \
                secondary-impact discs beyond the apron (shape_forms teach); written after \
                Barringer (Meteor Crater), Lonar, and fresh simple-to-transitional craters; \
                fitted with shape_forms fit",
        },
        CraterFormFacts {
            entry: Entry::new(CraterForm::TerracedComplex, "Terraced complex crater").about(
                "A large impact cavity whose steep rim collapsed inward along arcuate listric \
                 faults and radial gullies: scalloped rim cusps, stepped terrace blocks, and \
                 worn ejecta remnants.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(125., 0.04), k(2_000., 0.05), k(24_000., 0.03)],
                cusp: &[k(1., 0.78)],
                skew: NONE,
                patchiness: &[k(1., 0.35)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(150., 0.22),
                    k(2_000., 0.24),
                    k(8_000., 0.06),
                    k(14_000., 0.),
                ],
                aspect: &[k(1., 0.36)],
                spread: &[k(1., 0.26)],
                taper: &[k(1., 0.92)],
                wander: &[k(1., 0.05)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(200., 0.025),
                    k(2_500., 0.03),
                    k(20_000., 0.01),
                    k(32_000., 0.),
                ],
                aspect: &[k(1., 0.40)],
                spread: &[k(1., 0.25)],
                taper: &[k(1., 0.75)],
                wander: &[k(1., 0.06)],
                lean: NONE,
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: &[k(250., 0.03), k(3_000., 0.02), k(20_000., 0.)],
                members: &[k(1., 1.6)],
                offset: &[k(1., 0.65)],
                spread: &[k(1., 0.8)],
                elongation: &[k(1., 2.2)],
                parallel: &[k(1., 0.85)],
                grain: NONE,
            },
            spread: 0.25,
            coupling: 0.5,
            favour: CraterFavour {
                diameter: &[
                    k(2_500., 0.),
                    k(6_500., 0.55),
                    k(18_000., 1.3),
                    k(80_000., 1.5),
                ],
                preservation: &[
                    k(0., 0.02),
                    k(0.25, 0.20),
                    k(0.55, 1.05),
                    k(0.80, 1.30),
                    k(1., 0.85),
                ],
                dry_weight: 1.,
                marine_weight: 1.,
            },
            teachers: "Synthetic: arcuate listric slump scallops, radial rim gullies, and \
                concentric terrace blocks (shape_forms teach); written after Bosumtwi, Ries, \
                and Clearwater Lakes; fitted with shape_forms fit",
        },
        CraterFormFacts {
            entry: Entry::new(CraterForm::PeakRingBasin, "Peak-ring impact basin").about(
                "A great multi-ring or peak-ring impact basin whose central uplift collapsed \
                 outward into a ragged inner ring of craggy massifs within a slump-terraced \
                 outer wall.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(125., 0.05), k(2_000., 0.06), k(24_000., 0.04)],
                cusp: &[k(1., 0.72)],
                skew: NONE,
                patchiness: &[k(1., 0.42)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(200., 0.18),
                    k(2_500., 0.22),
                    k(12_000., 0.08),
                    k(32_000., 0.01),
                ],
                aspect: &[k(1., 0.42)],
                spread: &[k(1., 0.30)],
                taper: &[k(1., 0.88)],
                wander: &[k(1., 0.08)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(200., 0.03),
                    k(2_500., 0.04),
                    k(20_000., 0.015),
                    k(36_000., 0.),
                ],
                aspect: &[k(1., 0.48)],
                spread: &[k(1., 0.28)],
                taper: &[k(1., 0.72)],
                wander: &[k(1., 0.08)],
                lean: NONE,
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: &[
                    k(300., 0.04),
                    k(4_000., 0.025),
                    k(28_000., 0.006),
                    k(48_000., 0.),
                ],
                members: &[k(1., 2.0)],
                offset: &[k(1., 0.75)],
                spread: &[k(1., 1.05)],
                elongation: &[k(1., 2.3)],
                parallel: &[k(1., 0.88)],
                grain: NONE,
            },
            spread: 0.28,
            coupling: 0.52,
            favour: CraterFavour {
                diameter: &[
                    k(16_000., 0.),
                    k(26_000., 0.75),
                    k(48_000., 1.65),
                    k(120_000., 1.9),
                ],
                preservation: &[
                    k(0., 0.08),
                    k(0.28, 0.45),
                    k(0.60, 1.25),
                    k(0.88, 1.20),
                    k(1., 0.90),
                ],
                dry_weight: 1.,
                marine_weight: 1.,
            },
            teachers: "Synthetic: terraced outer basin rim enclosing an inner broken peak-ring \
                collar (Chicxulub, Schrödinger, Manicouagan)",
        },
        CraterFormFacts {
            entry: Entry::new(CraterForm::ErodedAstrobleme, "Eroded astrobleme ring").about(
                "An ancient impact scar stripped of its ejecta and breached by drainage, \
                 surviving as a broken ring of shock-hardened ridges and arcuate outlier hills.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(125., 0.09), k(2_000., 0.11), k(24_000., 0.07)],
                cusp: &[k(1., 0.42)],
                skew: NONE,
                patchiness: &[k(1., 0.65)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(200., 0.08),
                    k(2_500., 0.14),
                    k(12_000., 0.10),
                    k(32_000., 0.03),
                ],
                aspect: &[k(300., 1.1), k(4_000., 1.45), k(24_000., 0.85)],
                spread: &[k(1., 0.45)],
                taper: &[k(1., 0.65)],
                wander: &[k(1., 0.28)],
                lean: &[k(1., 0.2)],
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[k(200., 0.06), k(2_500., 0.08), k(20_000., 0.03)],
                aspect: &[k(1., 0.85)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.5)],
                wander: &[k(1., 0.2)],
                lean: NONE,
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: &[
                    k(300., 0.07),
                    k(4_000., 0.045),
                    k(24_000., 0.015),
                    k(48_000., 0.),
                ],
                members: &[k(1., 2.4)],
                offset: &[k(1., 0.85)],
                spread: &[k(1., 1.3)],
                elongation: &[k(1., 2.4)],
                parallel: &[k(1., 0.75)],
                grain: NONE,
            },
            spread: 0.35,
            coupling: 0.55,
            favour: CraterFavour {
                diameter: &[k(1_000., 0.4), k(8_000., 1.0), k(60_000., 1.4)],
                preservation: &[k(0., 1.6), k(0.35, 1.15), k(0.65, 0.15), k(0.85, 0.)],
                dry_weight: 1.,
                marine_weight: 0.85,
            },
            teachers: "Synthetic: drainage breaches cutting deep across the margin and leaving \
                arcuate ring-remnant hills standing apart (shape_forms teach); written after \
                Manicouagan, Vredefort, and Gosses Bluff; fitted with shape_forms fit",
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diameter_and_preservation_separate_fresh_complex_and_astrobleme_craters() {
        let w = |f: CraterForm, g: &CraterGround| f.item().weight(g);
        let fresh_small = CraterGround {
            diameter_m: 2_500.,
            preservation: 0.92,
            marine: false,
        };
        let complex = CraterGround {
            diameter_m: 28_000.,
            preservation: 0.62,
            marine: false,
        };
        let ancient = CraterGround {
            diameter_m: 35_000.,
            preservation: 0.15,
            marine: false,
        };
        assert!(w(CraterForm::FreshEjecta, &fresh_small) > 0.);
        assert_eq!(w(CraterForm::TerracedComplex, &fresh_small), 0.);
        assert!(w(CraterForm::TerracedComplex, &complex) > w(CraterForm::FreshEjecta, &complex));
        assert!(
            w(CraterForm::ErodedAstrobleme, &ancient)
                > 3. * w(CraterForm::TerracedComplex, &ancient)
        );
    }
}
