//! Reference consumer of the [`crate::resolution`] compositional architecture for waterfalls,
//! cataracts, rapids, recession gorges, and metric river corridor regimes.
//!
//! ## Compositional Pattern for Domain Authors
//!
//! 1. **Orthogonal `Weighed<SiteContext>` catalogues:** Declare small, closed catalogues of
//!    discrete morphological parts (`BRINK_PLANFORMS × FLOW_SPLITS × INCISION_MODES × TOE_RESPONSES`
//!    = $4^4 = 256$ physical assemblies) weighed against [`SiteContext`] rather than branching on
//!    material enums or hardcoding one stereotyped feature template.
//! 2. **Persisted domain payload (`SubjectSet<CascadeDomain>`):** Store physical scalars and the
//!    composed [`CascadeAssembly`] on `CascadeDomain` so cross-scale refinement preserves both
//!    identity (`place_id`) and morphology from Region to Ground scale.
//! 3. **Manifold discovery & profile-driven decomposition:** Discover anomalies continuously from
//!    [`ScaleContext`] via [`organize_along_course`], reconcile across scales with
//!    [`refine_subjects`], and decompose stretches along real fine-profile shelves via
//!    [`decompose_course_stretch`].
//! 4. **Shared geometric realization:** Realize any composed assembly through
//!    [`corridor_locus_modulations`] and [`realize_corridor_locus`], and scan non-waterfall reaches
//!    with [`scan_corridor_regimes`] so bedrock water-gap pinches and alluvial braids share one
//!    corridor pipeline.
use super::*;
use crate::{
    detail::DetailTrigger,
    forming::{corridor, Edge},
    resolution::{
        corridor_locus_modulations, decompose_course_stretch, draw_weighed, lineage_discovery_id,
        organize_along_course, project_onto_line, realize_corridor_locus, refine_subjects,
        sample_line_fraction, scan_corridor_regimes, shape_modulated_corridor, slice_line_fraction,
        Authority, Candidate, CarrierAnchor, CarrierLookup, CorridorLocusSpec, CorridorModulation,
        CorridorRegimeSpec, CourseOrganizeSpec, CourseRegime, CourseSegment, CourseStationSample,
        CourseStretch, DeformOp, Influence, LocusAssembly, Occupied, PlanformOp, ProgressiveSpec,
        ReconciledSubject, RoleSet, Salience, SemanticRelation, SiteContext, SplitOp,
        StretchDecomposeSpec, Subject, SubjectMeta, SubjectSet, ToeOp,
    },
    scale::ScaleContext,
};
use atlas_catalogue::{id_of, Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Weighed};
use atlas_hpc::PrefixProfile;
use schemars::JsonSchema;
use serde_json::json;

// ---------------------------------------------------------------------------
// 1. Orthogonal `Weighed<SiteContext>` Morphology Catalogues (4^4 = 256 Assemblies)
// ---------------------------------------------------------------------------

/// Transverse brink planform across the river corridor.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum BrinkPlanform {
    #[default]
    StraightLedge,
    HorseshoeAmphitheatre,
    ZigzagJointNotch,
    SteppedTerraces,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BrinkPlanformFacts {
    #[serde(flatten)]
    pub entry: Entry<BrinkPlanform>,
    pub op: PlanformOp,
}

impl BrinkPlanform {
    pub const ALL: [Self; 4] = [
        Self::StraightLedge,
        Self::HorseshoeAmphitheatre,
        Self::ZigzagJointNotch,
        Self::SteppedTerraces,
    ];
}
impl CatalogueKey for BrinkPlanform {
    type Item = BrinkPlanformFacts;
    fn catalogue() -> &'static Catalogue<BrinkPlanformFacts> {
        &BRINK_PLANFORMS
    }
}
impl Closed for BrinkPlanform {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for BrinkPlanformFacts {
    type Key = BrinkPlanform;
    fn entry(&self) -> &Entry<BrinkPlanform> {
        &self.entry
    }
}
impl Weighed<SiteContext> for BrinkPlanformFacts {
    fn weight(&self, ctx: &SiteContext) -> f64 {
        match self.entry.key {
            BrinkPlanform::StraightLedge => {
                0.10 + 1.55 * ctx.massive_cliff * (0.5 + 0.5 * (1. - ctx.undercutting))
                    + 0.45 * ctx.glaciation * ctx.hardness
            }
            BrinkPlanform::HorseshoeAmphitheatre => {
                if ctx.undercutting < 0.05 && ctx.massive_cliff > 0.45 {
                    0.0
                } else {
                    0.06 * ctx.bedding
                        + 2.40
                            * ctx.undercutting.powf(1.25)
                            * (0.45 + 0.55 * ctx.flux_power)
                            * (0.5 + 0.5 * ctx.age_maturity)
                }
            }
            BrinkPlanform::ZigzagJointNotch => {
                if ctx.jointing < 0.40 || ctx.fracture_slot < 0.20 {
                    0.0
                } else {
                    0.08 * ctx.jointing
                        + 1.95 * ctx.fracture_slot.powf(1.2) * (0.45 + 0.55 * ctx.confinement)
                }
            }
            BrinkPlanform::SteppedTerraces => {
                1.85 * ctx.travertine.powf(1.15)
                    + 0.65 * ctx.bedding * (1.0 - 0.55 * ctx.massive_cliff)
                        / (1.0 + 0.8 * ctx.aspect_relief_over_width)
            }
        }
    }
}

pub static BRINK_PLANFORMS: Catalogue<BrinkPlanformFacts> = Catalogue {
    id: "brinkPlanforms",
    name: "Waterfall Brink Planforms",
    about: "How a waterfall crest articulates across its channel under rock structure and sapping.",
    items: &[
        BrinkPlanformFacts {
            entry: Entry::new(BrinkPlanform::StraightLedge, "Straight monolithic ledge").about(
                "An unbowed transverse brink held straight by massive crystalline rock or a fresh fault/glacial wall.",
            ),
            op: PlanformOp::BowedCrest {
                bow_per_width: 0.03,
            },
        },
        BrinkPlanformFacts {
            entry: Entry::new(
                BrinkPlanform::HorseshoeAmphitheatre,
                "Recessed horseshoe amphitheatre",
            )
            .about(
                "A concave upstream-bowed brink carved where concentrated thalweg sapping undercuts a bedded caprock.",
            ),
            op: PlanformOp::BowedCrest {
                bow_per_width: 0.28,
            },
        },
        BrinkPlanformFacts {
            entry: Entry::new(BrinkPlanform::ZigzagJointNotch, "Joint-guided notch")
                .about("An angular notch where flow exploits intersecting bedrock fractures."),
            op: PlanformOp::BowedCrest {
                bow_per_width: 0.14,
            },
        },
        BrinkPlanformFacts {
            entry: Entry::new(BrinkPlanform::SteppedTerraces, "Stepped terrace ribs").about(
                "Multiple closely spaced transverse shelves formed across thinly bedded ledges or travertine rimstone dams.",
            ),
            op: PlanformOp::SteppedTiers {
                min_tiers: 2,
                max_tiers: 4,
                spacing_per_width: 0.95,
                bow_per_width: 0.10,
            },
        },
    ],
};

/// Lateral flow division or upstream sill impoundment at the waterfall approach.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FlowSplit {
    #[default]
    UnbrokenCurtain,
    SlotThroat,
    CaprockIslandSplit,
    PondedRimstoneSill,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowSplitFacts {
    #[serde(flatten)]
    pub entry: Entry<FlowSplit>,
    pub op: SplitOp,
}

impl FlowSplit {
    pub const ALL: [Self; 4] = [
        Self::UnbrokenCurtain,
        Self::SlotThroat,
        Self::CaprockIslandSplit,
        Self::PondedRimstoneSill,
    ];
}
impl CatalogueKey for FlowSplit {
    type Item = FlowSplitFacts;
    fn catalogue() -> &'static Catalogue<FlowSplitFacts> {
        &FLOW_SPLITS
    }
}
impl Closed for FlowSplit {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for FlowSplitFacts {
    type Key = FlowSplit;
    fn entry(&self) -> &Entry<FlowSplit> {
        &self.entry
    }
}
impl Weighed<SiteContext> for FlowSplitFacts {
    fn weight(&self, ctx: &SiteContext) -> f64 {
        match self.entry.key {
            FlowSplit::UnbrokenCurtain => {
                0.30 + 1.30 * ctx.massive_cliff
                    + 0.55 * (ctx.aspect_relief_over_width / 2.5).min(1.0)
            }
            FlowSplit::SlotThroat => {
                if ctx.jointing < 0.40 && ctx.confinement < 0.78 {
                    0.0
                } else {
                    0.08 * ctx.confinement
                        + 2.15 * ctx.fracture_slot.powf(1.2) * (0.4 + 0.6 * ctx.confinement)
                }
            }
            FlowSplit::CaprockIslandSplit => {
                if ctx.bedding < 0.18 && ctx.undercutting < 0.10 {
                    0.0
                } else {
                    (0.25 * ctx.bedding + 1.85 * ctx.undercutting) * (0.35 + 0.65 * ctx.flux_power)
                        / (1.0 + 0.9 * ctx.aspect_relief_over_width)
                }
            }
            FlowSplit::PondedRimstoneSill => {
                if ctx.travertine < 0.15 && ctx.glaciation < 0.35 {
                    0.0
                } else {
                    2.25 * ctx.travertine.powf(1.15) + 0.85 * ctx.glaciation * ctx.massive_cliff
                }
            }
        }
    }
}

pub static FLOW_SPLITS: Catalogue<FlowSplitFacts> = Catalogue {
    id: "flowSplits",
    name: "Waterfall Flow Splits",
    about: "How approaching river flow pinches, divides around resistant islands, or ponds behind a sill at the brink.",
    items: &[
        FlowSplitFacts {
            entry: Entry::new(FlowSplit::UnbrokenCurtain, "Unbroken curtain").about(
                "A single continuous sheet spilling across the full channel lip.",
            ),
            op: SplitOp::Unbroken {
                throat_width_share: 0.88,
                throat_span_per_width: 1.5,
            },
        },
        FlowSplitFacts {
            entry: Entry::new(FlowSplit::SlotThroat, "Confined slot throat").about(
                "A narrow fracture-guided bedrock chute focusing discharge into a high-velocity jet.",
            ),
            op: SplitOp::Unbroken {
                throat_width_share: 0.48,
                throat_span_per_width: 2.2,
            },
        },
        FlowSplitFacts {
            entry: Entry::new(FlowSplit::CaprockIslandSplit, "Mid-brink caprock island").about(
                "One or two resistant caprock remnants dividing a broad waterfall brink into separate channels.",
            ),
            op: SplitOp::MidObstacle {
                min_width_m: 22.0,
                length_per_width: 0.74,
                width_share: 0.28,
                max_islands: 2,
            },
        },
        FlowSplitFacts {
            entry: Entry::new(FlowSplit::PondedRimstoneSill, "Impounded sill pool").about(
                "A quiet upstream tarn or travertine rimstone pool ponded immediately behind a positive rock sill.",
            ),
            op: SplitOp::UpstreamImpoundment {
                length_per_width: 2.4,
                width_mult: 1.48,
                sill_rise_share: 0.09,
                depression_share: 0.22,
            },
        },
    ],
};

/// Vertical scarp and longitudinal canyon-incision behavior below the brink.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum IncisionMode {
    #[default]
    SheerCliffFace,
    HeadwardGorge,
    JointedSlot,
    SteppedLedges,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IncisionModeFacts {
    #[serde(flatten)]
    pub entry: Entry<IncisionMode>,
    pub op: DeformOp,
}

impl IncisionMode {
    pub const ALL: [Self; 4] = [
        Self::SheerCliffFace,
        Self::HeadwardGorge,
        Self::JointedSlot,
        Self::SteppedLedges,
    ];
}
impl CatalogueKey for IncisionMode {
    type Item = IncisionModeFacts;
    fn catalogue() -> &'static Catalogue<IncisionModeFacts> {
        &INCISION_MODES
    }
}
impl Closed for IncisionMode {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for IncisionModeFacts {
    type Key = IncisionMode;
    fn entry(&self) -> &Entry<IncisionMode> {
        &self.entry
    }
}
impl Weighed<SiteContext> for IncisionModeFacts {
    fn weight(&self, ctx: &SiteContext) -> f64 {
        match self.entry.key {
            IncisionMode::SheerCliffFace => {
                0.12 + 1.85
                    * ctx.massive_cliff
                    * (0.5 + 0.5 * (ctx.aspect_relief_over_width / 2.0).min(1.2))
                    + 1.10 * ctx.glaciation * ctx.hardness
            }
            IncisionMode::HeadwardGorge => {
                if ctx.undercutting < 0.08 && ctx.age_maturity < 0.35 {
                    0.0
                } else {
                    0.15 * ctx.bedding * ctx.flux_power
                        + 2.50
                            * ctx.undercutting.powf(1.15)
                            * (0.35 + 0.65 * ctx.flux_power)
                            * (0.4 + 0.6 * ctx.age_maturity)
                }
            }
            IncisionMode::JointedSlot => {
                if ctx.jointing < 0.42 || ctx.fracture_slot < 0.20 {
                    0.0
                } else {
                    0.12 * ctx.jointing
                        + 2.15 * ctx.fracture_slot.powf(1.2) * (0.4 + 0.6 * ctx.flux_power)
                }
            }
            IncisionMode::SteppedLedges => {
                1.75 * ctx.travertine
                    + 0.70 * ctx.bedding * (1.0 - 0.6 * ctx.undercutting)
                        / (1.0 + 0.7 * ctx.aspect_relief_over_width)
            }
        }
    }
}

pub static INCISION_MODES: Catalogue<IncisionModeFacts> = Catalogue {
    id: "incisionModes",
    name: "Waterfall Incision Modes",
    about: "How vertical drop deforms the escarpment face and carves or suppresses a downstream recession gorge.",
    items: &[
        IncisionModeFacts {
            entry: Entry::new(IncisionMode::SheerCliffFace, "Sheer monolithic cliff face").about(
                "A hanging or monolithic escarpment drop where water plunges off an intact cliff wall without cutting a deep headward recession canyon.",
            ),
            op: DeformOp::RecessedScarp {
                recession_per_width: 0.65,
                recession_per_drop: 0.18,
                rim_bench_share: 0.95,
                emits_recession_gorge: false,
                gorge_drop_floor_m: 1_000.0,
            },
        },
        IncisionModeFacts {
            entry: Entry::new(IncisionMode::HeadwardGorge, "Headward sapping gorge").about(
                "A long recessed canyon left downstream as undercutting saps weaker beds beneath a resistant caprock.",
            ),
            op: DeformOp::RecessedScarp {
                recession_per_width: 5.8,
                recession_per_drop: 8.2,
                rim_bench_share: 0.88,
                emits_recession_gorge: true,
                gorge_drop_floor_m: 12.0,
            },
        },
        IncisionModeFacts {
            entry: Entry::new(IncisionMode::JointedSlot, "Fracture-guided slot gorge").about(
                "A narrow vertical-walled bedrock slot incised along pervasive cooling or tectonic joints.",
            ),
            op: DeformOp::RecessedScarp {
                recession_per_width: 4.2,
                recession_per_drop: 5.4,
                rim_bench_share: 0.78,
                emits_recession_gorge: true,
                gorge_drop_floor_m: 12.0,
            },
        },
        IncisionModeFacts {
            entry: Entry::new(IncisionMode::SteppedLedges, "Stepped bedrock benches").about(
                "Distributed staircase treads and risers descending across bedded or carbonate shelves.",
            ),
            op: DeformOp::SteppedBenches {
                bench_span_per_width: 3.2,
                bench_span_per_drop: 2.0,
                incision_share: 0.82,
            },
        },
    ],
};

/// Cliff-toe and plunge-zone morphological response below the drop.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum ToeResponse {
    #[default]
    OpenPlungePool,
    EnclosedPunchbowl,
    BoulderTalusApron,
    TravertineTarnPools,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ToeResponseFacts {
    #[serde(flatten)]
    pub entry: Entry<ToeResponse>,
    pub op: ToeOp,
}

impl ToeResponse {
    pub const ALL: [Self; 4] = [
        Self::OpenPlungePool,
        Self::EnclosedPunchbowl,
        Self::BoulderTalusApron,
        Self::TravertineTarnPools,
    ];
}
impl CatalogueKey for ToeResponse {
    type Item = ToeResponseFacts;
    fn catalogue() -> &'static Catalogue<ToeResponseFacts> {
        &TOE_RESPONSES
    }
}
impl Closed for ToeResponse {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for ToeResponseFacts {
    type Key = ToeResponse;
    fn entry(&self) -> &Entry<ToeResponse> {
        &self.entry
    }
}
impl Weighed<SiteContext> for ToeResponseFacts {
    fn weight(&self, ctx: &SiteContext) -> f64 {
        match self.entry.key {
            ToeResponse::OpenPlungePool => {
                0.28 + 1.15 * ctx.flux_power * (0.4 + 0.6 * (1.0 - ctx.hardness))
                    + 0.85 * ctx.undercutting
            }
            ToeResponse::EnclosedPunchbowl => {
                if ctx.hardness < 0.35 {
                    0.0
                } else {
                    0.15 * ctx.hardness * ctx.confinement
                        + 1.85 * ctx.fracture_slot * (0.45 + 0.55 * ctx.flux_power)
                }
            }
            ToeResponse::BoulderTalusApron => {
                if ctx.hardness < 0.40 && ctx.aspect_relief_over_width < 0.8 {
                    0.0
                } else {
                    1.55 * ctx.massive_cliff
                        * (0.4 + 0.6 * (ctx.aspect_relief_over_width / 2.2).min(1.2))
                        * (1.15 - 0.55 * ctx.flux_power)
                        + 0.45 * ctx.glaciation
                }
            }
            ToeResponse::TravertineTarnPools => {
                if ctx.travertine < 0.15 && ctx.glaciation < 0.45 {
                    0.0
                } else {
                    2.40 * ctx.travertine.powf(1.15)
                        + 0.70 * ctx.glaciation * (1.0 - ctx.flux_power * 0.5)
                }
            }
        }
    }
}

pub static TOE_RESPONSES: Catalogue<ToeResponseFacts> = Catalogue {
    id: "toeResponses",
    name: "Waterfall Toe Responses",
    about: "How the receiving bed at the base of a waterfall responds to falling water, rockfall, or mineral precipitation.",
    items: &[
        ToeResponseFacts {
            entry: Entry::new(ToeResponse::OpenPlungePool, "Open scoured plunge pool").about(
                "An asymmetric tear-drop plunge basin scoured into weaker receiving beds and flaring smoothly downstream.",
            ),
            op: ToeOp::ScourFlare {
                offset_per_width: 0.35,
                length_per_width: 2.5,
                length_per_drop: 1.7,
                width_mult: 1.42,
                drop_width_bonus: 0.32,
                asymmetry: 0.20,
                extra_scour_share: 0.08,
                outlet_pinch_share: 1.0,
            },
        },
        ToeResponseFacts {
            entry: Entry::new(ToeResponse::EnclosedPunchbowl, "Enclosed rock punchbowl").about(
                "A deep circular cauldron carved in hard jointed rock and pinched at its downstream exit lip.",
            ),
            op: ToeOp::ScourFlare {
                offset_per_width: 0.28,
                length_per_width: 1.9,
                length_per_drop: 1.2,
                width_mult: 1.62,
                drop_width_bonus: 0.38,
                asymmetry: 0.05,
                extra_scour_share: 0.26,
                outlet_pinch_share: 0.62,
            },
        },
        ToeResponseFacts {
            entry: Entry::new(ToeResponse::BoulderTalusApron, "Boulder talus apron").about(
                "Coarse rockfall blocks piled at the foot of a monolithic cliff that constrict and deflect the outlet channel.",
            ),
            op: ToeOp::TalusRunout {
                length_per_width: 2.0,
                length_per_drop: 1.4,
                pinch_share: 0.68,
                apron_rise_share: 0.07,
            },
        },
        ToeResponseFacts {
            entry: Entry::new(ToeResponse::TravertineTarnPools, "Dammed rimstone tarn pools")
                .about(
                    "Broad ponded lower pools impounded behind precipitated travertine dams or glacial sill ridges.",
                ),
            op: ToeOp::DammedLowerPool {
                length_per_width: 2.8,
                width_mult: 1.55,
                depression_share: 0.20,
                sill_rise_share: 0.11,
            },
        },
    ],
};

// ---------------------------------------------------------------------------
// 2. Persisted Domain Payload (`SubjectSet<CascadeDomain>`)
// ---------------------------------------------------------------------------

/// Composed 4-axis waterfall morphology persisted across refinement scales.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CascadeAssembly {
    pub planform: BrinkPlanform,
    pub split: FlowSplit,
    pub incision: IncisionMode,
    pub toe: ToeResponse,
}

impl CascadeAssembly {
    /// Draw an orthogonal 4-part waterfall assembly from [`SiteContext`].
    pub fn compose(seed: u64, place_id: Id, ctx: &SiteContext) -> Self {
        let planform = draw_weighed(&BRINK_PLANFORMS, seed, "cascade.planform", place_id, ctx)
            .map_or(BrinkPlanform::StraightLedge, |i| i.key());
        let split = draw_weighed(&FLOW_SPLITS, seed, "cascade.split", place_id, ctx)
            .map_or(FlowSplit::UnbrokenCurtain, |i| i.key());
        let incision = draw_weighed(&INCISION_MODES, seed, "cascade.incision", place_id, ctx)
            .map_or(IncisionMode::SheerCliffFace, |i| i.key());
        let toe = draw_weighed(&TOE_RESPONSES, seed, "cascade.toe", place_id, ctx)
            .map_or(ToeResponse::OpenPlungePool, |i| i.key());
        Self {
            planform,
            split,
            incision,
            toe,
        }
    }

    pub fn to_locus_assembly(self) -> LocusAssembly {
        LocusAssembly {
            planform: self.planform.item().op,
            split: self.split.item().op,
            deform: self.incision.item().op,
            toe: self.toe.item().op,
        }
    }
}

/// Domain-specific physical state persisted in `WaterNetwork::cascades`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CascadeDomain {
    pub drop_m: f64,
    pub width_m: f64,
    pub resistance: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly: Option<CascadeAssembly>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<CascadeLedge>,
}

/// One constituent ledge inside a multi-step cataract complex.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CascadeLedge {
    pub frac: f64,
    pub point: Point,
    pub tangent: Point,
    pub drop_m: f64,
}

// ---------------------------------------------------------------------------
// 3. Continuous Scale Parameters from `ScaleContext`
// ---------------------------------------------------------------------------

struct CascadeScaleParams {
    scale: ScaleContext,
    min_carrier_width_m: f64,
    discovery_floor: f64,
    landmark_magnitude: f64,
    allow_rapids_texture: bool,
    shape_metric_corridors: bool,
    organize: CourseOrganizeSpec,
}

impl CascadeScaleParams {
    fn of(scale: ScaleContext) -> Self {
        let s = scale.spacing_m;
        let f = scale.finest_m;
        let step_m = (0.45 * f).max(4.0);
        let short_w = (2.4 * step_m).max(16.0);
        let bg_w = (8.5 * short_w).max(160.0);

        let min_impulse = 4.0 + 0.15 * s.sqrt() + 0.0021 * s;
        let min_sustained_rate = 0.022 + 0.055 * (1. - (-s / 4_500.).exp());
        let impulse_contrast = 1.85 + 0.50 * (1. - (-s / 1_200.).exp());

        Self {
            scale,
            min_carrier_width_m: 4.2 + 0.0042 * s,
            discovery_floor: 5.5 + 0.18 * s.sqrt() + 0.0023 * s,
            landmark_magnitude: 12.5 + 0.30 * s.sqrt() + 0.0025 * s,
            allow_rapids_texture: f <= 1_000.,
            shape_metric_corridors: scale.is_local(),
            organize: CourseOrganizeSpec {
                station_step_m: step_m,
                short_window_m: short_w,
                background_window_m: bg_w,
                min_impulse,
                min_sustained_rate,
                impulse_contrast,
                modifier_step_weight: 0.75,
                recovery_gap_m: short_w * 2.4,
                min_separation_m: short_w * 2.4,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Discovery, Reconciliation, Catalogue Composition, and Physical Realization
// ---------------------------------------------------------------------------

impl WaterNetwork {
    /// Progressively discover, reconcile, compose from [`Weighed`] catalogues, and physically carve
    /// waterfalls, cataracts, rapids, recession gorges, and metric corridor regimes.
    pub(super) fn resolve_waterfalls_and_rapids(
        &mut self,
        d: &Domain<'_>,
        ice: &IceGeography,
        c: &WaterControls,
        seed: u64,
    ) -> Result<(), String> {
        self.landforms.retain(|f| {
            !matches!(
                f.kind.as_str(),
                "waterfall" | "cataract" | "rapids" | "gorge"
            )
        });

        let params = CascadeScaleParams::of(d.scale_context());
        let parent_set = (!self.cascades.is_empty()).then(|| self.cascades.clone());

        let mut profile = PrefixProfile::with_capacity(256);
        let empty_occupied = Occupied::new();
        let mut candidates: Vec<Candidate<CascadeDomain>> = Vec::new();

        for r in &self.reaches {
            if !r.perennial || r.width_m < params.min_carrier_width_m {
                continue;
            }
            let segments = organize_along_course(
                r.id,
                &r.geometry,
                &mut profile,
                &empty_occupied,
                &params.organize,
                &|pt, _| sample_course_station(d, params.scale.finest_m, r.width_m, pt),
            )?;
            for seg in segments {
                if let Some(cand) = segment_to_candidate(d, r, seg, &params) {
                    candidates.push(cand);
                }
            }
        }

        let authored = authored_waterfall_subjects(d, c, &self.reaches);
        let reach_map: BTreeMap<Id, Geometry> = self
            .reaches
            .iter()
            .map(|r| (r.id, r.geometry.clone()))
            .collect();
        let course_lookup = |cid: Id| reach_map.get(&cid).cloned();

        let merge_fn = |prev: &Subject<CascadeDomain>, cand: &Candidate<CascadeDomain>| {
            let kind = if prev.kind == "waterfall" || prev.kind == "cataract" {
                prev.kind.clone()
            } else {
                cand.kind.clone()
            };
            let mut merged = cand.domain.clone();
            if prev.domain.assembly.is_some() {
                merged.assembly = prev.domain.assembly;
            }
            (kind, merged)
        };
        let decompose_fn = |whole: &Subject<CascadeDomain>, ctx: ScaleContext| {
            if !ctx.is_local() || whole.kind != "cataract" {
                return Vec::new();
            }
            decompose_cataract_steps(d, seed, whole, &reach_map, ctx)
        };

        let prog_spec = ProgressiveSpec {
            lineage: d.lineage,
            scale: params.scale,
            tag: "cascade",
            carriers: CarrierLookup {
                course: Some(&course_lookup),
                body: None,
            },
            landmark_magnitude: params.landmark_magnitude,
            discovery_floor: params.discovery_floor,
            course_pad_frac: 0.025,
            merge_domain: Some(&merge_fn),
            retained_magnitude: None,
            decompose: Some(&decompose_fn),
        };

        let mut outcome = refine_subjects(
            d.kernel,
            parent_set.as_ref(),
            authored,
            candidates,
            &prog_spec,
        )?;

        // Compose and persist orthogonal 4-axis assemblies for any newly discovered or decomposed
        // waterfall subjects so morphology stays locked across subsequent zoom levels.
        self.assign_cascade_assemblies((d, ice, c), seed, &params, &mut outcome)?;
        self.cascades = outcome.persisted.clone();

        if params.shape_metric_corridors {
            self.modulate_metric_corridors(d, seed, params.scale, &outcome.records)?;
        }
        self.emit_reconciled_cascades(d, c, seed, &params, &outcome.records)
    }

    fn assign_cascade_assemblies(
        &self,
        (d, ice, c): (&Domain<'_>, &IceGeography, &WaterControls),
        seed: u64,
        params: &CascadeScaleParams,
        outcome: &mut crate::resolution::RefinementOutcome<CascadeDomain>,
    ) -> Result<(), String> {
        let reaches_by_id: BTreeMap<Id, (&Reach, f64)> = self
            .reaches
            .iter()
            .map(|r| {
                let len = d.kernel.length(&r.geometry).unwrap_or(1.).max(1.);
                (r.id, (r, len))
            })
            .collect();

        let mut assigned: BTreeMap<Id, CascadeAssembly> = BTreeMap::new();
        for rec in &mut outcome.records {
            if rec.subject.kind != "waterfall" {
                continue;
            }
            if let Some(existing) = rec.subject.domain.assembly {
                assigned.insert(rec.subject.place_id, existing);
                continue;
            }
            let CarrierAnchor::OnCourse {
                course_id,
                start_frac,
                ..
            } = rec.subject.anchor
            else {
                continue;
            };
            let Some(&(reach, reach_len_m)) = reaches_by_id.get(&course_id) else {
                continue;
            };
            let ctx = sample_cascade_context(
                (d, ice, c),
                params,
                reach,
                (reach_len_m, start_frac, rec.subject.domain.drop_m),
            )?;
            let assembly = CascadeAssembly::compose(seed, rec.subject.place_id, &ctx);
            rec.subject.domain.assembly = Some(assembly);
            assigned.insert(rec.subject.place_id, assembly);
        }

        if !assigned.is_empty() {
            let mut subjects = outcome.persisted.all()?;
            for s in &mut subjects {
                if let Some(&asm) = assigned.get(&s.place_id) {
                    s.domain.assembly = Some(asm);
                }
            }
            outcome.persisted = SubjectSet::from_subjects(subjects);
        }
        Ok(())
    }

    fn modulate_metric_corridors(
        &mut self,
        d: &Domain<'_>,
        seed: u64,
        scale: ScaleContext,
        records: &[ReconciledSubject<CascadeDomain>],
    ) -> Result<(), String> {
        let mut by_reach: BTreeMap<Id, Vec<&Subject<CascadeDomain>>> = BTreeMap::new();
        for rec in records {
            if rec.subject.kind == "waterfall" {
                if let CarrierAnchor::OnCourse { course_id, .. } = rec.subject.anchor {
                    by_reach.entry(course_id).or_default().push(&rec.subject);
                }
            }
        }

        let mesh_m = scale.finest_m.max(4.);
        for reach in &self.reaches {
            if !reach.perennial || !reach.metric {
                continue;
            }
            let total_m = d.kernel.length(&reach.geometry)?.max(1.);
            let mut mods: Vec<CorridorModulation> = Vec::new();
            let mut excluded_along_m: Vec<f64> = Vec::new();

            if let Some(subjects) = by_reach.get(&reach.id) {
                for subj in subjects {
                    let CarrierAnchor::OnCourse { start_frac, .. } = subj.anchor else {
                        continue;
                    };
                    excluded_along_m.push(start_frac * total_m);
                    let asm = subj.domain.assembly.unwrap_or_default().to_locus_assembly();
                    let spec = CorridorLocusSpec {
                        seed,
                        place_id: subj.place_id,
                        course: &reach.geometry,
                        course_len_m: total_m,
                        frac: start_frac,
                        locus_point: subj.locus_point(),
                        corridor_width_m: reach.width_m,
                        relief_m: subj.domain.drop_m,
                        base_incision_m: reach.depth_m,
                        rim_competence: subj.domain.resistance,
                        finest_m: scale.finest_m,
                        shape_corridor: true,
                        assembly: asm,
                    };
                    mods.extend(corridor_locus_modulations(&spec));
                }
            }

            // Scan non-waterfall segments of every metric reach for bedrock water-gap pinches and
            // low-gradient alluvial braided bars through the shared corridor shaper.
            mods.extend(scan_corridor_regimes(
                &CorridorRegimeSpec {
                    seed,
                    course_id: reach.id,
                    course: &reach.geometry,
                    course_len_m: total_m,
                    base_width_m: reach.width_m,
                    excluded_along_m: &excluded_along_m,
                },
                &|pt, _| sample_course_station(d, scale.finest_m, reach.width_m, pt),
            )?);

            if mods.is_empty() {
                continue;
            }
            let base_w = reach.width_m.max(2.);
            let mut edge = Edge::of_map(seed ^ 0x51a7_ca5c, "modulated channel surface", mesh_m);
            edge.pull_m = edge.pull_m.min(0.14 * base_w);
            edge.mesh_m = edge.mesh_m.min(0.45 * base_w).max(2.);
            if let Some(modulated) = shape_modulated_corridor(
                d.kernel,
                &reach.geometry,
                &|pt, _| reach.section(pt).map_or(base_w, |(sw, _)| sw.max(2.)),
                &mods,
                &edge,
            )? {
                if let Some(existing) = self
                    .landforms
                    .iter_mut()
                    .find(|f| f.kind == "channel-surface" && f.cause == reach.id)
                {
                    existing.geometry = modulated;
                } else {
                    self.landforms.push(HydroFeature::new(
                        Id::v5(reach.id, b"channel-surface"),
                        "rivers",
                        "channel-surface",
                        modulated,
                        reach.id,
                    ));
                }
            }
        }
        Ok(())
    }

    fn emit_reconciled_cascades(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        seed: u64,
        params: &CascadeScaleParams,
        records: &[ReconciledSubject<CascadeDomain>],
    ) -> Result<(), String> {
        let surfaces_by_reach: BTreeMap<Id, Geometry> = self
            .landforms
            .iter()
            .filter(|f| f.kind == "channel-surface")
            .map(|f| (f.cause, f.geometry.clone()))
            .collect();
        let reaches_by_id: BTreeMap<Id, Reach> =
            self.reaches.iter().map(|r| (r.id, r.clone())).collect();
        let mut base_incision_by_reach: BTreeMap<Id, f64> = BTreeMap::new();
        if params.shape_metric_corridors {
            for r in &self.reaches {
                if let Ok(vp) = super::water_forms::metric_valley_profile(d, c, r) {
                    base_incision_by_reach.insert(r.id, vp.incision_depth_m);
                }
            }
        }

        let mut cascade_features: Vec<HydroFeature> = Vec::new();
        let mut gorge_features: Vec<HydroFeature> = Vec::new();

        for rec in records {
            let subj = &rec.subject;
            let CarrierAnchor::OnCourse { course_id, .. } = subj.anchor else {
                continue;
            };
            let Some(reach) = reaches_by_id.get(&course_id) else {
                continue;
            };
            let reach_len_m = d.kernel.length(&reach.geometry)?.max(1.);
            let base_incision_m = base_incision_by_reach
                .get(&course_id)
                .copied()
                .unwrap_or(reach.depth_m);
            let is_part = subj
                .relations
                .iter()
                .any(|r| matches!(r, SemanticRelation::PartOf { .. }));

            let (geom, maybe_gorge) = self.realize_cascade_subject(
                (d, c, seed, params),
                subj,
                reach,
                (reach_len_m, base_incision_m, is_part),
                surfaces_by_reach.get(&course_id),
            )?;
            if let Some(gf) = maybe_gorge {
                gorge_features.push(gf);
            }

            let mut hf = HydroFeature::new(subj.place_id, "rivers", &subj.kind, geom, course_id);
            hf.attributes
                .insert("dropMetres".into(), json!(subj.domain.drop_m));
            hf.attributes
                .insert("widthMetres".into(), json!(reach.width_m));
            if let Some(asm) = subj.domain.assembly {
                hf.attributes
                    .insert("brinkPlanform".into(), json!(id_of(&asm.planform)));
                hf.attributes
                    .insert("flowSplit".into(), json!(id_of(&asm.split)));
                hf.attributes
                    .insert("incisionMode".into(), json!(id_of(&asm.incision)));
                hf.attributes
                    .insert("toeResponse".into(), json!(id_of(&asm.toe)));
            }
            hf.subject = subj.to_meta();
            cascade_features.push(hf);

            if !is_part && (subj.kind == "waterfall" || subj.kind == "cataract") {
                self.detail_triggers.push(DetailTrigger::disc(
                    subj.locus_point(),
                    (reach.width_m * 3.5 + 120.).max(params.scale.finest_m * 1.5),
                ));
            }
        }

        self.landforms.extend(cascade_features);
        self.landforms.extend(gorge_features);
        Ok(())
    }

    fn realize_cascade_subject(
        &mut self,
        (d, c, seed, params): (&Domain<'_>, &WaterControls, u64, &CascadeScaleParams),
        subj: &Subject<CascadeDomain>,
        reach: &Reach,
        (reach_len_m, base_incision_m, is_part): (f64, f64, bool),
        channel_surface: Option<&Geometry>,
    ) -> Result<(Geometry, Option<HydroFeature>), String> {
        if subj.kind == "waterfall" {
            let frac = match subj.anchor {
                CarrierAnchor::OnCourse { start_frac, .. } => start_frac,
                _ => 0.5,
            };
            let asm = subj.domain.assembly.unwrap_or_default();
            let spec = CorridorLocusSpec {
                seed,
                place_id: subj.place_id,
                course: &reach.geometry,
                course_len_m: reach_len_m,
                frac,
                locus_point: subj.locus_point(),
                corridor_width_m: reach.width_m,
                relief_m: subj.domain.drop_m,
                base_incision_m,
                rim_competence: subj.domain.resistance,
                finest_m: params.scale.finest_m,
                shape_corridor: params.shape_metric_corridors,
                assembly: asm.to_locus_assembly(),
            };
            let realized = realize_corridor_locus(d.kernel, &spec, channel_surface)?;

            for piece in realized.earthworks {
                let kind = if piece.displacement_m > 0. {
                    Earthwork::Alluvium
                } else {
                    Earthwork::ChannelBed
                };
                if let Some(work) = c.shaping.amendment(
                    d,
                    subj.place_id,
                    kind,
                    &piece.axis,
                    piece.radius_m,
                    piece.displacement_m,
                )? {
                    self.amendments.push(work);
                }
            }

            let gorge = if !is_part {
                if let Some(axis) = &realized.recession_gorge_axis {
                    build_gorge_feature(
                        d,
                        seed,
                        params.scale,
                        subj.place_id,
                        axis,
                        (reach.width_m, subj.domain.drop_m),
                    )?
                } else {
                    None
                }
            } else {
                None
            };
            return Ok((realized.crest_geometry, gorge));
        }

        let mut gorge = None;
        if subj.kind == "cataract" && subj.domain.drop_m >= 14. {
            let (sf, ef) = match subj.anchor {
                CarrierAnchor::OnCourse {
                    start_frac,
                    end_frac,
                    ..
                } => (start_frac, end_frac),
                _ => (0.4, 0.6),
            };
            let tail_m = reach.width_m * 5.0 + subj.domain.drop_m * 5.0;
            let tail_frac = (tail_m / reach_len_m).clamp(0.01, 0.35);
            if let Some(gorge_axis) =
                slice_line_fraction(&reach.geometry, sf, (ef + tail_frac).min(1.))
            {
                if params.shape_metric_corridors {
                    if let Some(work) = c.shaping.amendment(
                        d,
                        subj.place_id,
                        Earthwork::ChannelBed,
                        &gorge_axis,
                        (reach.width_m * 1.15 + 0.35 * subj.domain.drop_m).max(8.),
                        -(base_incision_m + 0.72 * subj.domain.drop_m),
                    )? {
                        self.amendments.push(work);
                    }
                }
                let span_m = d.kernel.length(&gorge_axis)?;
                if subj.domain.resistance >= 0.34 && span_m >= params.scale.finest_m * 1.8 {
                    gorge = build_gorge_feature(
                        d,
                        seed,
                        params.scale,
                        subj.place_id,
                        &gorge_axis,
                        (reach.width_m, subj.domain.drop_m),
                    )?;
                }
            }
        }
        Ok((subj.geometry.clone(), gorge))
    }
}

fn sample_course_station(
    d: &Domain<'_>,
    finest_m: f64,
    width_m: f64,
    pt: Point,
) -> Result<CourseStationSample, String> {
    let site = (d.sample)(pt)?;
    let h = match &d.fine_height {
        Some(fh) => fh(pt, finest_m)?,
        None => site.height,
    };
    let competence = (0.7 * site.hardness + 0.3 * (1. - site.permeability)).clamp(0., 1.);
    Ok(CourseStationSample {
        value: h,
        modifier: competence,
        width_m,
    })
}

fn sample_cascade_context(
    (d, ice, c): (&Domain<'_>, &IceGeography, &WaterControls),
    params: &CascadeScaleParams,
    reach: &Reach,
    (reach_len_m, frac, drop_m): (f64, f64, f64),
) -> Result<SiteContext, String> {
    let look_m = (1.25 * reach.width_m)
        .max(0.65 * params.organize.short_window_m)
        .max(18.0);
    let up_f = (frac - look_m / reach_len_m).clamp(0., 1.);
    let dn_f = (frac + look_m / reach_len_m).clamp(0., 1.);

    let (center_pt, tan) =
        sample_line_fraction(&reach.geometry, frac).unwrap_or(([0., 0.], [1., 0.]));
    let up_pt = sample_line_fraction(&reach.geometry, up_f).map_or(center_pt, |(p, _)| p);
    let dn_pt = sample_line_fraction(&reach.geometry, dn_f).map_or(center_pt, |(p, _)| p);

    let up_site = (d.sample)(up_pt)?;
    let dn_site = (d.sample)(dn_pt)?;

    let mut ctx = SiteContext::from_rocks(up_site.rock, dn_site.rock);
    // Honour direct `Site.hardness` / `Site.permeability` overrides in constructed test domains.
    if (up_site.hardness - up_site.rock.item().hardness()).abs() > 0.05
        || (dn_site.hardness - dn_site.rock.item().hardness()).abs() > 0.05
    {
        ctx.hardness = up_site.hardness.clamp(0., 1.);
        ctx.permeability = up_site.permeability.clamp(0., 1.);
        let synthetic_step = (up_site.hardness - dn_site.hardness).max(0.);
        ctx.undercutting = ctx.undercutting.max((1.6 * synthetic_step).clamp(0., 1.));
    }

    // Measure lateral valley-wall confinement across `±2.2 * width` perpendicular to the reach.
    let normal = [-tan[1], tan[0]];
    let probe_d = (2.2 * reach.width_m).max(30.);
    let center_h = d.height_at(center_pt, params.scale.finest_m)?;
    let left_h = d.height_at(
        [
            center_pt[0] + normal[0] * probe_d,
            center_pt[1] + normal[1] * probe_d,
        ],
        params.scale.finest_m,
    )?;
    let right_h = d.height_at(
        [
            center_pt[0] - normal[0] * probe_d,
            center_pt[1] - normal[1] * probe_d,
        ],
        params.scale.finest_m,
    )?;
    let side_slope =
        (((left_h - center_h).max(0.) + (right_h - center_h).max(0.)) / (2.0 * probe_d)).max(0.);
    let confinement = (1.0 - (-side_slope / 0.24).exp()).clamp(0.10, 1.0);

    let flux_power =
        (1.0 - (-(reach.runoff_m3_s.max(0.1) * drop_m.max(2.)) / 650.0).exp()).clamp(0.08, 1.0);
    let glaciation = ice_scour_weight(ice, center_pt);
    let age_maturity = (0.35 + 0.45 * c.incision + 0.20 * (1.0 - glaciation)).clamp(0., 1.);

    Ok(ctx
        .with_geometry(drop_m, reach.width_m, confinement)
        .with_forcing(flux_power, glaciation, age_maturity))
}

fn ice_scour_weight(ice: &IceGeography, pt: Point) -> f64 {
    let Some(r) = ice.reshaping.as_deref() else {
        return 0.0;
    };
    let Some(around) = r.grid.around(pt) else {
        return 0.0;
    };
    around
        .into_iter()
        .filter(|&(idx, _)| r.texture[idx] == Texture::Scour)
        .map(|(_, w)| w)
        .sum::<f64>()
        .clamp(0., 1.)
}

fn segment_to_candidate(
    d: &Domain<'_>,
    r: &Reach,
    seg: CourseSegment,
    params: &CascadeScaleParams,
) -> Option<Candidate<CascadeDomain>> {
    if !params.allow_rapids_texture && seg.regime == CourseRegime::SustainedSpan {
        return None;
    }
    let sample = (d.sample)(seg.center).ok()?;
    let center_comp = (0.7 * sample.hardness + 0.3 * (1. - sample.permeability)).clamp(0., 1.);
    let competence = (center_comp + 0.7 * seg.modifier_delta).clamp(0., 1.);

    let regime = if competence < 0.26 && seg.total_change < 35. && seg.modifier_delta < 0.15 {
        if seg.mean_rate >= 0.025 {
            CourseRegime::SustainedSpan
        } else {
            return None;
        }
    } else {
        seg.regime
    };
    if !params.allow_rapids_texture && regime == CourseRegime::SustainedSpan {
        return None;
    }

    let (kind, salience, decomposable) = match regime {
        CourseRegime::LocalizedImpulse => ("waterfall", Salience::Landmark, false),
        CourseRegime::SteppedCluster => ("cataract", Salience::Landmark, true),
        CourseRegime::SustainedSpan => ("rapids", Salience::Subordinate, false),
    };

    let anchor = if regime == CourseRegime::LocalizedImpulse {
        CarrierAnchor::course_point(r.id, 0.5 * (seg.start_frac + seg.end_frac))
    } else {
        CarrierAnchor::course_stretch(r.id, seg.start_frac, seg.end_frac)
    };

    let slack_m = (0.85 * params.scale.spacing_m).max(params.scale.finest_m * 1.2);
    let mut roles = RoleSet::default().with_locus(seg.center, slack_m);
    if regime != CourseRegime::LocalizedImpulse {
        roles = roles.with_stretch(CourseStretch {
            course_id: r.id,
            geometry: seg.geometry.clone(),
            drop_m: seg.total_change,
            width_m: r.width_m,
        });
    }
    if regime != CourseRegime::SustainedSpan {
        let mist_reach = r.width_m * 4.0 + seg.total_change * 6.0;
        roles = roles.with_influence(Influence::new(
            seg.center,
            mist_reach,
            1. - (-seg.total_change / 40.).exp(),
        ));
    }

    let steps = seg
        .impulses
        .iter()
        .map(|s| CascadeLedge {
            frac: s.frac,
            point: s.point,
            tangent: s.tangent,
            drop_m: s.impulse,
        })
        .collect();
    let magnitude =
        seg.total_change * (0.65 + 0.35 * seg.peak_contrast.min(3.5)) * (0.7 + 0.3 * competence);

    Some(Candidate {
        kind: kind.into(),
        cause_id: r.id,
        geometry: seg.geometry,
        anchor,
        roles,
        salience,
        decomposable,
        magnitude,
        clearance_m: (params.scale.finest_m * 1.5).max(r.width_m * 1.5),
        domain: CascadeDomain {
            drop_m: seg.total_change,
            width_m: r.width_m,
            resistance: competence,
            assembly: None,
            steps,
        },
    })
}

fn decompose_cataract_steps(
    d: &Domain<'_>,
    seed: u64,
    whole: &Subject<CascadeDomain>,
    reach_map: &BTreeMap<Id, Geometry>,
    ctx: ScaleContext,
) -> Vec<Candidate<CascadeDomain>> {
    let CarrierAnchor::OnCourse {
        course_id,
        start_frac,
        end_frac,
    } = whole.anchor
    else {
        return Vec::new();
    };
    let Some(course_geom) = reach_map.get(&course_id) else {
        return Vec::new();
    };
    let course_len_m = d.kernel.length(course_geom).unwrap_or(1.).max(1.);

    let ledges: Vec<CascadeLedge> = if whole.domain.steps.len() >= 2 {
        whole
            .domain
            .steps
            .iter()
            .filter_map(|s| {
                let frac = s.frac.clamp(start_frac, end_frac);
                let (pt, tan) = sample_line_fraction(course_geom, frac)?;
                Some(CascadeLedge {
                    frac,
                    point: pt,
                    tangent: tan,
                    drop_m: s.drop_m,
                })
            })
            .collect()
    } else {
        decompose_course_stretch(
            &StretchDecomposeSpec {
                seed,
                whole_id: whole.place_id,
                course: course_geom,
                course_len_m,
                start_frac,
                end_frac,
                total_drop_m: whole.domain.drop_m,
                finest_m: ctx.finest_m,
            },
            &|pt, _| sample_course_station(d, ctx.finest_m, whole.domain.width_m, pt),
        )
        .unwrap_or_default()
        .into_iter()
        .map(|step| CascadeLedge {
            frac: step.frac,
            point: step.point,
            tangent: step.tangent,
            drop_m: step.drop_m,
        })
        .collect()
    };

    ledges
        .into_iter()
        .map(|ledge| Candidate {
            kind: "waterfall".into(),
            cause_id: whole.place_id,
            geometry: Geometry::Point {
                coordinates: Position::XY(ledge.point),
            },
            anchor: CarrierAnchor::course_point(course_id, ledge.frac),
            roles: RoleSet::default().with_locus(ledge.point, (0.4 * ctx.finest_m).max(6.)),
            salience: Salience::Subordinate,
            decomposable: false,
            magnitude: ledge.drop_m,
            clearance_m: (whole.domain.width_m * 0.8).max(12.),
            domain: CascadeDomain {
                drop_m: ledge.drop_m,
                width_m: whole.domain.width_m,
                resistance: whole.domain.resistance,
                assembly: None,
                steps: Vec::new(),
            },
        })
        .collect()
}

fn authored_waterfall_subjects(
    d: &Domain<'_>,
    c: &WaterControls,
    reaches: &[Reach],
) -> Vec<Subject<CascadeDomain>> {
    let mut out = Vec::new();
    for (idx, req) in c.requirements.iter().enumerate() {
        let WaterRequirement::Waterfall { near, tolerance_m } = *req else {
            continue;
        };
        let mut best: Option<(Id, Point, f64, f64, f64)> = None;
        for r in reaches.iter().filter(|r| r.perennial) {
            if let Some((proj, frac, dist)) = project_onto_line(&r.geometry, near) {
                if dist <= tolerance_m && best.is_none_or(|(_, _, _, best_d, _)| dist < best_d) {
                    best = Some((r.id, proj, frac, dist, r.width_m));
                }
            }
        }
        if let Some((course_id, proj, frac, _, width_m)) = best {
            let pid = lineage_discovery_id(d.lineage, course_id, "authored-waterfall", idx);
            out.push(
                Subject::new(
                    pid,
                    "waterfall",
                    Geometry::Point {
                        coordinates: Position::XY(proj),
                    },
                    CascadeDomain {
                        drop_m: 16.,
                        width_m,
                        resistance: 0.75,
                        assembly: None,
                        steps: Vec::new(),
                    },
                )
                .with_anchor(CarrierAnchor::course_point(course_id, frac))
                .with_slack(tolerance_m.min(d.spacing).max(20.))
                .with_authority(Authority::Required),
            );
        }
    }
    out
}

fn build_gorge_feature(
    d: &Domain<'_>,
    seed: u64,
    scale: ScaleContext,
    cascade_place_id: Id,
    gorge_axis: &Geometry,
    (width_m, drop_m): (f64, f64),
) -> Result<Option<HydroFeature>, String> {
    let mesh_m = scale.finest_m.max(4.);
    let axis_len_m = d.kernel.length(gorge_axis)?.max(1.);
    let gorge_half_w = (0.68 * width_m + 0.22 * drop_m)
        .max(mesh_m * 0.9)
        .min(0.24 * axis_len_m);
    if axis_len_m < gorge_half_w * 2.2 {
        return Ok(None);
    }
    let edge = Edge::of_map(
        seed ^ 0x6076_e5ca,
        "waterfall gorge",
        mesh_m.min(gorge_half_w),
    );
    let Some(raw) = corridor(d.kernel, gorge_axis, &|_, _| gorge_half_w, &edge)? else {
        return Ok(None);
    };
    let Some(clipped) = d.clip(&raw)?.and_then(atlas_map::regions::polygon) else {
        return Ok(None);
    };
    let gorge_id = lineage_discovery_id(d.lineage, cascade_place_id, "gorge", 0);
    let mut hf = HydroFeature::new(
        gorge_id,
        "geology",
        "gorge",
        clipped.clone(),
        cascade_place_id,
    );
    hf.attributes
        .insert("depthMetres".into(), json!((drop_m * 0.85).max(8.)));
    hf.subject = SubjectMeta::default()
        .with_place_id(gorge_id)
        .with_footprint(clipped)
        .with_relation(SemanticRelation::ManifestationOf {
            cause: cascade_place_id,
        });
    Ok(Some(hf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_gis::geometry::NativeGeos;

    fn test_reach(id: Id, coords: Vec<Point>, width_m: f64, metric: bool) -> Reach {
        Reach {
            id,
            pinned: false,
            downstream: None,
            outlet: Outlet {
                id: Id::from_name("sea"),
                kind: OutletKind::Ocean,
                position: *coords.last().unwrap(),
            },
            geometry: Geometry::LineString {
                coordinates: coords.into_iter().map(Position::XY).collect(),
            },
            contributing_area_m2: 2.5e9,
            runoff_m3_s: 140.,
            perennial: true,
            width_m,
            depth_m: 4.5,
            stages_m: [180., 10.],
            slope: 0.01,
            metric,
        }
    }

    #[test]
    fn four_waterfall_morphology_catalogues_keep_closed_contract_and_diverge_by_lithology() {
        assert_eq!(atlas_catalogue::check_closed::<BrinkPlanform>(), Ok(()));
        assert_eq!(atlas_catalogue::check_closed::<FlowSplit>(), Ok(()));
        assert_eq!(atlas_catalogue::check_closed::<IncisionMode>(), Ok(()));
        assert_eq!(atlas_catalogue::check_closed::<ToeResponse>(), Ok(()));

        // 1. Bedded sandstone caprock over soft shale on a broad powerful river.
        let caprock = SiteContext::from_rocks(Rock::Sandstone, Rock::Shale)
            .with_geometry(22., 48., 0.45)
            .with_forcing(0.75, 0.0, 0.70);

        // 2. Massive monolithic granite hanging cliff (`drop >> width`).
        let hanging_granite = SiteContext::from_rocks(Rock::Granite, Rock::Granite)
            .with_geometry(95., 18., 0.80)
            .with_forcing(0.35, 0.65, 0.30);

        // 3. Pervasively jointed basalt gorge defile.
        let jointed_basalt = SiteContext::from_rocks(Rock::Basalt, Rock::Basalt)
            .with_geometry(28., 22., 0.90)
            .with_forcing(0.70, 0.0, 0.55);

        // 4. Soluble carbonate tufa / limestone ledges.
        let carbonate = SiteContext::from_rocks(Rock::Limestone, Rock::Limestone)
            .with_geometry(14., 32., 0.40)
            .with_forcing(0.45, 0.0, 0.60);

        // Hard structural exclusions (`weight == 0.`) prevent stereotyped Niagara stamps on granite:
        assert_eq!(
            BrinkPlanform::HorseshoeAmphitheatre
                .item()
                .weight(&hanging_granite),
            0.0
        );
        assert_eq!(
            FlowSplit::CaprockIslandSplit
                .item()
                .weight(&hanging_granite),
            0.0
        );
        assert_eq!(
            IncisionMode::HeadwardGorge.item().weight(&hanging_granite),
            0.0
        );
        assert_eq!(
            ToeResponse::TravertineTarnPools.item().weight(&caprock),
            0.0
        );

        // Dominant odds shift sharply across the 4 geological settings:
        let top_planform = |ctx: &SiteContext| {
            BRINK_PLANFORMS
                .odds(ctx)
                .into_iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap()
                .0
                .key()
        };
        let top_incision = |ctx: &SiteContext| {
            INCISION_MODES
                .odds(ctx)
                .into_iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap()
                .0
                .key()
        };
        let top_toe = |ctx: &SiteContext| {
            TOE_RESPONSES
                .odds(ctx)
                .into_iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap()
                .0
                .key()
        };

        assert_eq!(top_planform(&caprock), BrinkPlanform::HorseshoeAmphitheatre);
        assert_eq!(top_incision(&caprock), IncisionMode::HeadwardGorge);

        assert_eq!(top_planform(&hanging_granite), BrinkPlanform::StraightLedge);
        assert_eq!(top_incision(&hanging_granite), IncisionMode::SheerCliffFace);
        assert_eq!(top_toe(&hanging_granite), ToeResponse::BoulderTalusApron);

        assert_eq!(
            top_planform(&jointed_basalt),
            BrinkPlanform::ZigzagJointNotch
        );
        assert_eq!(top_incision(&jointed_basalt), IncisionMode::JointedSlot);
        assert_eq!(top_toe(&jointed_basalt), ToeResponse::EnclosedPunchbowl);

        assert_eq!(top_planform(&carbonate), BrinkPlanform::SteppedTerraces);
        assert_eq!(top_toe(&carbonate), ToeResponse::TravertineTarnPools);
    }

    #[test]
    fn massive_granite_hanging_plunge_suppresses_fake_recession_gorge_and_goat_island() {
        let k = Box::leak(Box::new(NativeGeos::new(0.01).unwrap()));
        let reach_id = Id::from_name("granite-creek");
        let mut net = WaterNetwork {
            reaches: vec![test_reach(
                reach_id,
                vec![[0., 0.], [1_600., 0.]],
                26.,
                true,
            )],
            ..Default::default()
        };

        let cliff_h = |pt: Point| -> f64 {
            let step = if pt[0] < 788. {
                0.
            } else if pt[0] > 812. {
                -72.
            } else {
                -72. * ((pt[0] - 788.) / 24.)
            };
            320. - 0.015 * pt[0] + step + 0.30 * pt[1].abs()
        };

        let bounds = Bounds(0., -400., 1_600., 400.);
        let dom = Domain {
            kernel: k,
            bounds,
            outline: rectangle(bounds),
            spacing: 24.,
            adaptive: 1,
            lineage: Lineage::of_world(31).refined(b"granite-valley"),
            detail: Detail::Metric,
            wrap: None,
            protected: Vec::new(),
            coast_distance: None,
            bed_height: Some(Box::new(move |pt| Ok(cliff_h(pt)))),
            fine_height: Some(Box::new(move |pt, _| Ok(cliff_h(pt)))),
            volcanic_thermal: None,
            sample: Box::new(move |pt| {
                Ok(Site {
                    height: cliff_h(pt),
                    coast: 8_000.,
                    inland_sea: false,
                    rock: Rock::Granite,
                    permeability: Rock::Granite.item().permeability(),
                    hardness: Rock::Granite.item().hardness(),
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 8.,
                        seasonal_range_c: 9.,
                        rainfall_mm_year: 1_050.,
                        ..Default::default()
                    },
                })
            }),
        };

        net.reach_forms(&dom, &WaterControls::default(), 0, None)
            .unwrap();
        net.resolve_waterfalls_and_rapids(
            &dom,
            &IceGeography::default(),
            &WaterControls::default(),
            31,
        )
        .unwrap();

        let falls = net
            .landforms
            .iter()
            .find(|f| f.kind == "waterfall")
            .expect("hanging granite cliff must discover a waterfall");
        assert_eq!(
            falls
                .attributes
                .get("incisionMode")
                .and_then(|v| v.as_str()),
            Some("sheerCliffFace"),
            "monolithic granite hanging cliff must select sheerCliffFace rather than headward sapping gorge"
        );
        assert_ne!(
            falls.attributes.get("flowSplit").and_then(|v| v.as_str()),
            Some("caprockIslandSplit"),
            "monolithic granite hanging cliff must never stamp a caprock Goat Island"
        );
        assert!(
            !net.landforms.iter().any(|f| f.kind == "gorge"),
            "sheer monolithic granite cliff plunge must not emit a fake 1.4 km downstream recession gorge"
        );
    }

    #[test]
    fn non_waterfall_metric_river_pinches_through_hard_bedrock_water_gap() {
        let k = Box::leak(Box::new(NativeGeos::new(0.01).unwrap()));
        let reach_id = Id::from_name("water-gap-river");
        let mut net = WaterNetwork {
            reaches: vec![test_reach(
                reach_id,
                vec![[0., 0.], [1_200., 0.]],
                36.,
                true,
            )],
            ..Default::default()
        };

        let bounds = Bounds(0., -300., 1_200., 300.);
        let dom = Domain {
            kernel: k,
            bounds,
            outline: rectangle(bounds),
            spacing: 24.,
            adaptive: 1,
            lineage: Lineage::of_world(41).refined(b"water-gap"),
            detail: Detail::Metric,
            wrap: None,
            protected: Vec::new(),
            coast_distance: None,
            bed_height: Some(Box::new(|pt| Ok(80. - 0.006 * pt[0]))),
            fine_height: Some(Box::new(|pt, _| Ok(80. - 0.006 * pt[0]))),
            volcanic_thermal: None,
            sample: Box::new(|pt| {
                // Resistant quartzite rib at x in [520, 680] crossing weak shale plains, with a
                // gentle uniform 0.6% river grade (no waterfall knickpoint).
                let rock = if (520. ..=680.).contains(&pt[0]) {
                    Rock::Quartzite
                } else {
                    Rock::Shale
                };
                Ok(Site {
                    height: 80. - 0.006 * pt[0],
                    coast: 4_000.,
                    inland_sea: false,
                    rock,
                    permeability: rock.item().permeability(),
                    hardness: rock.item().hardness(),
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 13.,
                        seasonal_range_c: 7.,
                        rainfall_mm_year: 850.,
                        ..Default::default()
                    },
                })
            }),
        };

        net.reach_forms(&dom, &WaterControls::default(), 0, None)
            .unwrap();
        net.resolve_waterfalls_and_rapids(
            &dom,
            &IceGeography::default(),
            &WaterControls::default(),
            41,
        )
        .unwrap();

        assert!(
            !net.landforms
                .iter()
                .any(|f| matches!(f.kind.as_str(), "waterfall" | "cataract")),
            "gentle 0.6% river must have no waterfalls"
        );
        let surface = net
            .landforms
            .iter()
            .find(|f| f.kind == "channel-surface" && f.cause == reach_id)
            .expect("channel-surface emitted");

        // Measure channel-surface cross-width inside the quartzite rib (x = 600) vs open shale (x = 200).
        let cross_span_at = |x: f64| -> f64 {
            let probe = Geometry::LineString {
                coordinates: vec![Position::XY([x, -120.]), Position::XY([x, 120.])],
            };
            let clipped = k
                .overlay(&probe, &surface.geometry, Overlay::Intersection)
                .unwrap()
                .unwrap();
            k.length(&clipped).unwrap()
        };
        let w_shale = cross_span_at(200.);
        let w_gap = cross_span_at(600.);
        assert!(
            w_gap < w_shale * 0.80,
            "river channel must pinch markedly through quartzite water gap: w_gap={w_gap:.1}m vs w_shale={w_shale:.1}m"
        );
    }

    #[test]
    fn metric_cataract_reprojects_onto_meander_modulates_channel_and_decomposes_into_subordinate_waterfalls(
    ) {
        let k = Box::leak(Box::new(NativeGeos::new(0.01).unwrap()));
        let reach_id = Id::from_name("southmere-river");
        let cat_id = Id::from_name("southmere-cataract");

        let mut net = WaterNetwork {
            reaches: vec![test_reach(
                reach_id,
                vec![[0., 0.], [400., -120.], [800., -120.], [1_200., 0.]],
                54.,
                true,
            )],
            ..Default::default()
        };
        let parent_subj = Subject::new(
            cat_id,
            "cataract",
            Geometry::LineString {
                coordinates: vec![Position::XY([380., 0.]), Position::XY([820., 0.])],
            },
            CascadeDomain {
                drop_m: 28.,
                width_m: 54.,
                resistance: 0.8,
                assembly: None,
                steps: Vec::new(),
            },
        )
        .with_anchor(CarrierAnchor::course_stretch(reach_id, 0.32, 0.68))
        .with_slack(250.)
        .with_decomposable(true);
        net.cascades = SubjectSet::from_subjects(vec![parent_subj]);

        let bounds = Bounds(-200., -400., 1_400., 400.);
        let dom = Domain {
            kernel: k,
            bounds,
            outline: rectangle(bounds),
            spacing: 24.,
            adaptive: 1,
            lineage: Lineage::of_world(19).refined(b"city"),
            detail: Detail::Metric,
            wrap: None,
            protected: Vec::new(),
            coast_distance: None,
            bed_height: None,
            fine_height: Some(Box::new(|pt, _| Ok(120. - 0.04 * pt[0]))),
            volcanic_thermal: None,
            sample: Box::new(|pt| {
                Ok(Site {
                    height: 120. - 0.04 * pt[0],
                    coast: 5_000.,
                    inland_sea: false,
                    rock: Rock::Sandstone,
                    permeability: 0.15,
                    hardness: 0.85,
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 12.,
                        seasonal_range_c: 8.,
                        rainfall_mm_year: 950.,
                        ..Default::default()
                    },
                })
            }),
        };

        net.resolve_waterfalls_and_rapids(
            &dom,
            &IceGeography::default(),
            &WaterControls::default(),
            19,
        )
        .unwrap();

        assert!(
            !net.landforms
                .iter()
                .any(|f| f.kind == "steep-reach" || f.kind == "cataract-step"),
            "retired steep-reach and cataract-step kinds must never be emitted"
        );
        let retained = net
            .landforms
            .iter()
            .find(|f| f.subject.place_id == Some(cat_id))
            .expect("cataract place_id preserved");
        let mid = xy(k.line_at(&retained.geometry, 0.5).unwrap());
        assert!(
            mid[1] < -80.,
            "reprojected cataract stretch must follow southern meander bend, got {mid:?}"
        );

        let parts: Vec<&HydroFeature> = net
            .landforms
            .iter()
            .filter(|f| {
                f.kind == "waterfall"
                    && f.subject
                        .relations
                        .contains(&SemanticRelation::PartOf { whole: cat_id })
            })
            .collect();
        assert!(parts.len() >= 2);
        assert!(
            parts
                .iter()
                .all(|p| p.subject.salience == Salience::Subordinate),
            "constituent cataract steps must be Salience::Subordinate so they do not spam regional labels"
        );
        assert!(
            net.landforms.iter().any(|f| f.kind == "channel-surface"),
            "modulated channel-surface polygon must be emitted on Metric waterfall/cataract reaches"
        );
    }

    #[test]
    fn inherited_metric_river_seats_into_curved_thalweg_and_carves_valley_escarpment_and_gorge() {
        let k = Box::leak(Box::new(NativeGeos::new(0.01).unwrap()));
        let reach_id = Id::from_name("escarpment-river");

        let parent_net = WaterNetwork {
            reaches: vec![test_reach(
                reach_id,
                vec![[0., 0.], [2_000., 0.]],
                38.,
                false,
            )],
            ..Default::default()
        };

        let terrain_h = |pt: Point| -> f64 {
            let valley_y = -160. * (std::f64::consts::PI * (pt[0] / 2_000.).clamp(0., 1.)).sin();
            let cross = (pt[1] - valley_y).abs();
            let valley_wall = 0.22 * cross + 0.0004 * cross * cross;
            let step = if pt[0] < 985. {
                0.
            } else if pt[0] > 1_015. {
                -26.
            } else {
                -26. * ((pt[0] - 985.) / 30.)
            };
            220. - 0.012 * pt[0] + step + valley_wall
        };

        let bounds = Bounds(0., -500., 2_000., 500.);
        let dom = Domain {
            kernel: k,
            bounds,
            outline: rectangle(bounds),
            spacing: 45.,
            adaptive: 8,
            lineage: Lineage::of_world(23).refined(b"escarpment-city"),
            detail: Detail::Metric,
            wrap: None,
            protected: Vec::new(),
            coast_distance: Some(Box::new(|pt| Ok(3_000. - pt[0]))),
            bed_height: Some(Box::new(move |pt| Ok(terrain_h(pt)))),
            fine_height: Some(Box::new(move |pt, _| Ok(terrain_h(pt)))),
            volcanic_thermal: None,
            sample: Box::new(move |pt| {
                let (rock, hard) = if pt[0] <= 1_005. {
                    (Rock::Sandstone, 0.88)
                } else {
                    (Rock::Shale, 0.42)
                };
                Ok(Site {
                    height: terrain_h(pt),
                    coast: 3_000. - pt[0],
                    inland_sea: false,
                    rock,
                    permeability: 0.14,
                    hardness: hard,
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 11.,
                        seasonal_range_c: 7.,
                        rainfall_mm_year: 920.,
                        ..Default::default()
                    },
                })
            }),
        };

        let ice = IceGeography::default();
        let up =
            crate::geography::Upstream::of(crate::processes::ProcessId::RiversLakes).with(&ice);
        let child_net =
            WaterNetwork::generate(&dom, &up, 23, &WaterControls::default(), Some(&parent_net))
                .unwrap();

        let refined_reach = child_net
            .reaches
            .iter()
            .find(|r| r.id == reach_id)
            .expect("inherited trunk reach retained");
        let mid = xy(k.line_at(&refined_reach.geometry, 0.5).unwrap());
        assert!(
            mid[1] < -110.,
            "inherited straight chord must seat into southern valley thalweg (y ≈ -160), got {mid:?}"
        );

        let falls = child_net
            .landforms
            .iter()
            .find(|f| f.kind == "waterfall" && f.cause == reach_id)
            .expect("caprock escarpment on trunk river must discover a waterfall");
        let falls_place = falls.subject.place_id.unwrap();
        let gorge = child_net
            .landforms
            .iter()
            .find(|f| f.kind == "gorge" && f.cause == falls_place)
            .expect("competent caprock-over-shale escarpment must emit a downstream gorge feature");
        assert!(gorge
            .subject
            .relations
            .contains(&SemanticRelation::ManifestationOf { cause: falls_place }));

        let works = Earthworks::new(k, &child_net.amendments).unwrap();
        let lip_pt = falls
            .subject
            .place_id
            .and_then(|pid| {
                child_net
                    .cascades
                    .get(pid)
                    .ok()
                    .flatten()
                    .map(|s| s.locus_point())
            })
            .unwrap();
        let up_pt = [lip_pt[0] - 45., lip_pt[1]];
        let plunge_pt = [lip_pt[0] + 22., lip_pt[1]];
        let far_bank = [lip_pt[0], lip_pt[1] + 380.];
        let d_up = works.displacement(up_pt).unwrap();
        let d_plunge = works.displacement(plunge_pt).unwrap();
        let d_far = works.displacement(far_bank).unwrap();
        assert!(
            d_up < -4. && d_far == 0.,
            "carve_valley_corridor must incise the valley floor while leaving distant hillsides untouched: d_up={d_up}, d_far={d_far}"
        );
        assert!(
            d_plunge < d_up - 12.,
            "carve_transverse_scarp must cut a sharp step below the upstream valley floor: d_plunge={d_plunge} vs d_up={d_up}"
        );
    }
}
