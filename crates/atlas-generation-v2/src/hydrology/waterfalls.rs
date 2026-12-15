//! Waterfalls, cataracts, divided arms, and rapids: the cascades family of [`crate::resolution`].
//!
//! A perennial reach that descends faster than its equilibrium grade holds the excess descent as
//! an aggregate [`Distribution`] over the steep stretch ([`Cascades::distributions`]). [`resolve`]
//! localizes occurrences in rank order once a map's sampling lattice resolves their longitudinal
//! profile perturbation ([`Radii::localize_m`]), settles coarse loci onto finer river courses,
//! articulates the local rock-and-flow landform ([`Cascades::articulate`]) **once** when a map's
//! fine mesh resolves [`Radii::extent_m`], decomposes stepped cataracts and island-split brinks
//! into `PartOf` constituents ([`Cascades::decompose`]), and manifests drifting [`EffectMedium::Spray`]
//! plumes read downstream through [`crate::resolution::Presences`]. The brink and gorge walls are
//! shaped below the river's width by the form each cascade draws from
//! [`super::cascade_form::CASCADE_FORMS`].
use super::{
    cascade_form::{
        CascadeFormFacts as CascadeLineForm, CascadeGround as CascadeLineGround, CascadeKind,
    },
    cascade_lines::{cascade_form, shape_brink, shape_gorge, Shaping as LineShaping},
    water_forms::{metric_valley_profile, sample_course_station},
    *,
};
use crate::{
    detail::DetailTrigger,
    forming::{corridor, halo, Edge},
    resolution::{
        corridor_locus_modulations, decompose_course_stretch, draw_weighed, organize_along_course,
        project_onto_line, realize_corridor_locus, resolve, sample_line_fraction,
        shape_modulated_corridor, slice_line_fraction, Articulation, Authority, Body, BrinkIsland,
        CarrierAnchor, CorridorLocusSpec, CourseOrganizeSpec, CourseRegime, CourseStationSample,
        CourseStretch, DeformOp, Distribution, DistributionSpec, EarthworkPiece, Effect,
        EffectMedium, Family, FamilyKey, LocusAssembly, Occupied, Occurrence, PlanformOp, Radii,
        Salience, Search, SemanticRelation, Site, SiteContext, SplitOp, StretchDecomposeSpec,
        Subject, SubjectMeta, ToeOp,
    },
    scale::ScaleContext,
    spatial::{intersects, trace_paths},
    store::geometry_bounds,
};
use atlas_catalogue::{
    id_of, Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Span, Weighed,
};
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
                min_cells_across: 4.5,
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
                min_drop_over_width: 100.0,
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
                min_drop_over_width: 0.28,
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
                min_drop_over_width: 0.28,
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
// 2. Cascade Tiers (`CASCADE_TIERS`) and Domain Payloads
// ---------------------------------------------------------------------------

/// The tier in which a river spends a localized share of a steep stretch's descent.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum CascadeTier {
    Waterfall,
    Cataract,
    Rapids,
}

/// Physical and publication properties of one [`CascadeTier`] in [`CASCADE_TIERS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CascadeTierFacts {
    #[serde(flatten)]
    pub entry: Entry<CascadeTier>,
    /// Published GIS feature kind.
    pub kind: &'static str,
    /// Whether an occurrence stands as a named landmark rather than subordinate river texture.
    pub landmark: bool,
    /// Whether it falls in a concentrated plunge articulated by the 4-axis morphology catalogues.
    pub plunges: bool,
    /// Longitudinal run in channel widths before drop-proportional extension.
    pub run_widths: f64,
    /// Longitudinal run added per metre of drop.
    pub run_per_drop: f64,
    /// Profile-anomaly localization scale as a share of a single plunge of equal drop.
    pub localize_share: f64,
    /// Whether it decomposes into `PartOf` ledges once a finer map resolves their spacing.
    pub stepped: bool,
    /// Spray emission strength relative to a free single plunge of equal drop.
    pub spray_share: f64,
}

impl CascadeTier {
    pub const ALL: [Self; 3] = [Self::Waterfall, Self::Cataract, Self::Rapids];
}
impl CatalogueKey for CascadeTier {
    type Item = CascadeTierFacts;
    fn catalogue() -> &'static Catalogue<CascadeTierFacts> {
        &CASCADE_TIERS
    }
}
impl Closed for CascadeTier {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for CascadeTierFacts {
    type Key = CascadeTier;
    fn entry(&self) -> &Entry<CascadeTier> {
        &self.entry
    }
}
impl Weighed<SiteContext> for CascadeTierFacts {
    fn weight(&self, ctx: &SiteContext) -> f64 {
        let tall = ctx.aspect_relief_over_width / (1. + ctx.aspect_relief_over_width);
        let emergence = ctx.aspect_relief_over_width
            / (SUBMERGENCE_ASPECT_PIVOT + ctx.aspect_relief_over_width);
        let ground_down = ctx.flux_power * tall;
        match self.entry.key {
            CascadeTier::Waterfall => {
                ctx.hardness
                    * (0.35
                        + 1.40 * ctx.undercutting
                        + 0.90 * ctx.massive_cliff
                        + 0.80 * ctx.glaciation)
                    * emergence.powi(2)
                    * (0.40 + tall)
                    * (1. - 0.8 * ground_down)
            }
            CascadeTier::Cataract => {
                (0.25 + ctx.hardness)
                    * (0.30 + 1.20 * ctx.bedding + 0.90 * ctx.jointing)
                    * emergence.powi(2)
                    * (1.10 - 0.60 * tall + 1.5 * ground_down)
            }
            CascadeTier::Rapids => {
                (1.15 - 0.85 * ctx.hardness) * (0.60 + 0.80 * ctx.flux_power) * (1.20 - tall)
            }
        }
    }
}

pub static CASCADE_TIERS: Catalogue<CascadeTierFacts> = Catalogue {
    id: "cascadeTiers",
    name: "Cascade tiers",
    about: "The tiers in which a river spends descent beyond grade, weighed on the rock and the river at the site.",
    items: &[
        CascadeTierFacts {
            entry: Entry::new(CascadeTier::Waterfall, "Waterfall").about(
                "One plunge over a lip of resistant rock: caprock undercut from below, a massive cliff, or the mouth of a hanging valley.",
            ),
            kind: "waterfall",
            landmark: true,
            plunges: true,
            run_widths: 0.,
            run_per_drop: 0.,
            localize_share: 1.,
            stepped: false,
            spray_share: 1.,
        },
        CascadeTierFacts {
            entry: Entry::new(CascadeTier::Cataract, "Cataract").about(
                "A broken descent over ledges of bedded or jointed rock, each ledge a fall of its own once a map can resolve its spacing.",
            ),
            kind: "cataract",
            landmark: true,
            plunges: false,
            run_widths: 6.,
            run_per_drop: 8.,
            localize_share: 1.,
            stepped: true,
            spray_share: 0.6,
        },
        CascadeTierFacts {
            entry: Entry::new(CascadeTier::Rapids, "Rapids").about(
                "A long steep run of broken water over weak or loose bed, with no single lip.",
            ),
            kind: "rapids",
            landmark: false,
            plunges: false,
            run_widths: 10.,
            run_per_drop: 30.,
            localize_share: 0.15,
            stepped: false,
            spray_share: 0.,
        },
    ],
};

pub(super) fn form_of(kind: &str) -> Option<&'static CascadeTierFacts> {
    CASCADE_TIERS.iter().find(|form| form.kind == kind)
}

/// Composed 4-axis waterfall morphology persisted across refinement scales once articulated.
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

/// Distinct structural role of an established or aggregate cascade subject.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CascadeRole {
    /// Concentrated plunge across the host channel, optionally split by mid-brink islands.
    Plunge {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        assembly: Option<CascadeAssembly>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        islands: Vec<BrinkIsland>,
    },
    /// Lateral divided arm of an island-split plunge (`PartOf` its host waterfall).
    DividedArm { assembly: CascadeAssembly },
    /// Multi-ledge stepped descent (`Cataract`) that decomposes into `PartOf` plunges.
    Stepped,
    /// Diffuse broken-water descent (`Rapids`) or aggregate `steep-stretch` distribution.
    #[default]
    Run,
}

impl CascadeRole {
    pub fn assembly(&self) -> Option<CascadeAssembly> {
        match *self {
            Self::Plunge { assembly, .. } => assembly,
            Self::DividedArm { assembly } => Some(assembly),
            Self::Stepped | Self::Run => None,
        }
    }
}

/// Domain-specific physical state persisted in `WaterNetwork::cascades`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CascadeDomain {
    pub drop_m: f64,
    pub width_m: f64,
    #[serde(default)]
    pub depth_m: f64,
    #[serde(default)]
    pub runoff_m3_s: f64,
    pub resistance: f64,
    #[serde(default)]
    pub role: CascadeRole,
}

/// Physical ground work emitted once by [`Cascades::articulate`] and applied by `WaterNetwork`.
pub(super) struct CascadeGround {
    pub place_id: Id,
    pub earthworks: Vec<EarthworkPiece>,
    pub gorge: Option<HydroFeature>,
}

// ---------------------------------------------------------------------------
// 3. Physical Scaling Constants & Helpers
// ---------------------------------------------------------------------------

/// Internal subject kind of an aggregate steep-stretch distribution (never published directly).
const STEEP_STRETCH: &str = "steep-stretch";
/// Equilibrium graded bed slope at `1 m^3/s` discharge and power-law discharge exponent.
const GRADED_SLOPE_AT_UNIT_FLOW: f64 = 0.02;
const GRADED_SLOPE_FALLOFF: f64 = 0.4;
/// Drop-over-width ratio at which a step emerges above typical channel depth (`depth ~ 0.12 * W`).
const SUBMERGENCE_ASPECT_PIVOT: f64 = 0.18;
/// Characteristic pool-step wavelength along a steep channel in river widths.
const CASCADE_SPACING_WIDTHS: f64 = 6.;
/// Minimum cumulative free-overfall budget on a brook, scaled up continuously with channel depth
/// (`1.25 * reach.depth_m`) on deeper rivers so submerged subcritical bed waves stay riffles.
const LEAST_DESCENT_M: f64 = 1.0;
const SUBMERGENCE_CLEARANCE_DEPTHS: f64 = 1.25;
/// Longitudinal profile window and contrast multiples for super-grade `steep-stretch` discovery.
const SHORT_PROFILE_STEPS: f64 = 2.0;
const BACKGROUND_PROFILE_STEPS: f64 = 6.0;
const MIN_IMPULSE_GRADE_MULT: f64 = 1.5;
const MIN_IMPULSE_DEPTH_SHARE: f64 = 0.25;
const MIN_SUSTAINED_GRADE_SHARE: f64 = 0.15;
const IMPULSE_CONTRAST_RATIO: f64 = 1.65;
const LITHOLOGY_STEP_CONTRAST_WEIGHT: f64 = 0.35;
const PROFILE_RECOVERY_STEPS: f64 = 2.5;
const MAX_STRETCH_ROCK_SAMPLES: usize = 64;
const IMPULSE_CONCENTRATION_BONUS: f64 = 0.12;
const CLUSTER_BUNCHING_BONUS: f64 = 0.14;
const MIN_DISTRIBUTION_CHARACTER: f64 = 0.05;
const MAX_DISTRIBUTION_CHARACTER: f64 = 0.85;
/// Inequality (heavy-tail concentration) and flight-clustering spans across rock contrast/hardness.
const CONCENTRATION_BY_CONTRAST: Span = Span::new(0.15, 0.70);
const CLUSTERING_BY_HARDNESS: Span = Span::new(0.10, 0.70);
/// Plunge-and-pool body length extension per metre of drop (`extent_m = width_m + 2.0 * drop_m`).
const EXTENT_PER_DROP: f64 = 2.0;
/// Characteristic share of a cataract's drop and run taken by one constituent ledge.
const LEDGE_SHARE: f64 = 0.25;
/// Site-selection preference per unit of hard-over-weak lithology competence contrast.
const LIP_FAVOUR: f64 = 6.0;
/// Maximum candidate readings sampled each way from a search center.
const SEARCH_READINGS: f64 = 48.;
/// Upstream/downstream body-span shares around a point plunge and corridor half-breadth factors.
const BODY_UPSTREAM_SPAN_SHARE: f64 = 0.30;
const BODY_DOWNSTREAM_SPAN_SHARE: f64 = 0.70;
const BODY_HALF_WIDTHS: f64 = 0.68;
const BODY_HALF_PER_DROP: f64 = 0.22;
/// Divided-arm footprint and crest-bow proportions relative to arm width and drop.
const ARM_BODY_HALF_WIDTHS: f64 = 0.55;
const ARM_BODY_HALF_PER_DROP: f64 = 0.15;
const ARM_CREST_BOW_SHARE: f64 = 0.12;
const ARM_MIN_GAP_FINEST_SHARE: f64 = 0.25;
/// Stepped-cataract longitudinal incision earthwork width, drop extension, and depth share.
const STEPPED_EARTHWORK_WIDTHS: f64 = 0.85;
const STEPPED_EARTHWORK_PER_DROP: f64 = 0.25;
const STEPPED_INCISION_DROP_SHARE: f64 = 0.55;
/// Spray reach in channel widths and per metre of drop, saturation drop, and upstream drift share.
const SPRAY_REACH_WIDTHS: f64 = 4.0;
const SPRAY_REACH_PER_DROP: f64 = 6.0;
const SPRAY_FULL_DROP_M: f64 = 40.;
const SPRAY_UPSTREAM_SHARE: f64 = 0.25;
/// Default physical drop and rock competence of an authored waterfall requirement.
const AUTHORED_DROP_M: f64 = 16.;
const AUTHORED_RESISTANCE: f64 = 0.75;
/// Rock competence, vertical aspect, and planform proportions for standing bedrock gorges.
const GORGE_HOLDING_RESISTANCE: f64 = 0.34;
const MIN_GORGE_DROP_OVER_WIDTH: f64 = 0.28;
const GORGE_MIN_MESH_HALF_WIDTH: f64 = 0.90;
const GORGE_MAX_LENGTH_HALF_WIDTH: f64 = 0.24;
const GORGE_MIN_ASPECT_RATIO: f64 = 2.2;
const GORGE_PUBLISHED_DEPTH_SHARE: f64 = 0.85;
/// Site-context lithology lookahead, valley-wall confinement probe, stream-power, and maturity scales.
const CONTEXT_LOOKAHEAD_WIDTHS: f64 = 1.25;
const CONTEXT_LOOKAHEAD_FINEST: f64 = 0.70;
const SYNTHETIC_HARDNESS_TOLERANCE: f64 = 0.05;
const SYNTHETIC_UNDERCUT_GAIN: f64 = 1.6;
const VALLEY_WALL_PROBE_WIDTHS: f64 = 2.2;
const VALLEY_WALL_PROBE_FINEST: f64 = 1.5;
const CONFINEMENT_SLOPE_SCALE: f64 = 0.24;
const MIN_CONFINEMENT: f64 = 0.10;
const STREAM_POWER_SCALE_M4_S: f64 = 650.0;
const MIN_FLUX_POWER: f64 = 0.08;
const BASE_AGE_MATURITY: f64 = 0.35;
const INCISION_MATURITY_WEIGHT: f64 = 0.45;
const UNGLACIATED_MATURITY_WEIGHT: f64 = 0.20;
/// Adaptive terrain detail-trigger radius multiples around landmark falls and cataracts.
const DETAIL_TRIGGER_WIDTHS: f64 = 3.5;
const DETAIL_TRIGGER_PER_DROP: f64 = 3.0;
const DETAIL_TRIGGER_MIN_FINEST: f64 = 1.5;

/// Equilibrium bed slope carried at grade by a river of `runoff_m3_s`.
fn graded_slope(runoff_m3_s: f64) -> f64 {
    GRADED_SLOPE_AT_UNIT_FLOW
        * runoff_m3_s
            .max(f64::MIN_POSITIVE)
            .powf(-GRADED_SLOPE_FALLOFF)
}

/// Radius-Test physical extents of a single plunge of `drop_m` on a channel of `(width_m, depth_m)`
/// and discharge `runoff_m3_s`.
///
/// `localize_m` is the physical river length (`drop_m / graded_slope(runoff_m3_s)`, in metres) over
/// which the river would spend `drop_m` at equilibrium grade, attenuated by hydraulic emergence
/// (`drop_m / (drop_m + depth_m)`) when a shallow step is drowned beneath channel depth `depth_m`.
fn cascade_radii(drop_m: f64, (width_m, depth_m): (f64, f64), runoff_m3_s: f64) -> Radii {
    let drop = drop_m.max(0.);
    let extent_m = width_m + EXTENT_PER_DROP * drop;
    let emergence = if drop > 0. {
        drop / (drop + depth_m.max(0.))
    } else {
        0.
    };
    let localize_m = (drop / graded_slope(runoff_m3_s)) * emergence;
    Radii::of_extent(extent_m).with_localize(localize_m)
}

/// Lineage-derived world seed shared identically by cascade articulation and channel modulation.
fn world_locus_seed(d: &Domain<'_>) -> u64 {
    u64::from_le_bytes(d.lineage.world.to_bytes()[..8].try_into().unwrap_or([0; 8]))
}

/// Build the single authoritative [`CorridorLocusSpec`] for an articulated plunge `subject` on
/// `reach`, shared between [`Cascades::articulate`] and [`WaterNetwork::cascade_channel_modulations`]
/// so cut ground, brink crests, islands, and modulated water surfaces never diverge.
fn cascade_corridor_locus<'a>(
    d: &Domain<'_>,
    c: &WaterControls,
    reach: &'a Reach,
    reach_len_m: f64,
    subject: &Subject<CascadeDomain>,
    assembly: CascadeAssembly,
) -> Result<CorridorLocusSpec<'a>, String> {
    let locus_point = subject.locus_point();
    let frac = project_onto_line(&reach.geometry, locus_point).map_or(0.5, |(_, f, _)| f);
    let base_incision_m = metric_valley_profile(d, c, reach)?.incision_depth_m;
    Ok(CorridorLocusSpec {
        seed: world_locus_seed(d),
        place_id: subject.place_id,
        course: &reach.geometry,
        course_len_m: reach_len_m.max(1.),
        frac,
        locus_point,
        corridor_width_m: reach.width_m,
        relief_m: subject.domain.drop_m,
        base_incision_m,
        rim_competence: subject.domain.resistance,
        finest_m: d.scale_context().finest_m,
        shape_corridor: true,
        assembly: assembly.to_locus_assembly(),
    })
}

fn point_at(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}

struct Carrier<'a> {
    reach: &'a Reach,
    length_m: f64,
    bounds: Bounds,
}

// ---------------------------------------------------------------------------
// 4. The `Cascades` Family (`impl Family`)
// ---------------------------------------------------------------------------

struct Cascades<'a, 'd> {
    d: &'a Domain<'d>,
    ice: &'a IceGeography,
    c: &'a WaterControls,
    seed: u64,
    scale: ScaleContext,
    carriers: Vec<Carrier<'a>>,
    by_id: BTreeMap<Id, usize>,
}

impl<'a, 'd> Cascades<'a, 'd> {
    fn new(
        (d, ice, c): (&'a Domain<'d>, &'a IceGeography, &'a WaterControls),
        seed: u64,
        scale: ScaleContext,
        reaches: &'a [Reach],
    ) -> Result<Self, String> {
        let mut carriers = Vec::new();
        for reach in reaches.iter().filter(|r| r.perennial) {
            let length_m = d.kernel.length(&reach.geometry)?;
            if length_m > 0. {
                carriers.push(Carrier {
                    reach,
                    length_m,
                    bounds: geometry_bounds(&reach.geometry),
                });
            }
        }
        let by_id = carriers
            .iter()
            .enumerate()
            .map(|(n, carrier)| (carrier.reach.id, n))
            .collect();
        Ok(Self {
            d,
            ice,
            c,
            seed,
            scale,
            carriers,
            by_id,
        })
    }

    fn carrier_by_anchor(&self, anchor: CarrierAnchor) -> Option<(&Carrier<'a>, f64, f64)> {
        let CarrierAnchor::OnCourse {
            course_id,
            start_frac,
            end_frac,
        } = anchor
        else {
            return None;
        };
        let carrier = &self.carriers[*self.by_id.get(&course_id)?];
        Some((carrier, start_frac, end_frac))
    }

    /// Re-project a subject's world-space locus or stretch onto this map's clipped reach geometry
    /// so asymmetric child crops always resolve exact local arc-length fractions (ADR 0001).
    fn carrier_span(&self, subject: &Subject<CascadeDomain>) -> Option<(&Carrier<'a>, f64, f64)> {
        let (carrier, raw_from, raw_to) = self.carrier_by_anchor(subject.anchor)?;
        if let Some(stretch) = &subject.roles.stretch {
            let pts: Vec<Point> = crate::spatial::trace_paths(&stretch.geometry)
                .into_iter()
                .flatten()
                .map(xy)
                .collect();
            if let (Some(&first), Some(&last)) = (pts.first(), pts.last()) {
                if let (Some((_, f0, _)), Some((_, f1, _))) = (
                    project_onto_line(&carrier.reach.geometry, first),
                    project_onto_line(&carrier.reach.geometry, last),
                ) {
                    return Some((carrier, f0.min(f1), f0.max(f1)));
                }
            }
        }
        if let Some((_, frac, _)) =
            project_onto_line(&carrier.reach.geometry, subject.locus_point())
        {
            return Some((carrier, frac, frac));
        }
        Some((carrier, raw_from, raw_to))
    }

    fn reading(&self, carrier: &Carrier<'_>, pt: Point) -> Result<CourseStationSample, String> {
        sample_course_station(self.d, self.scale.finest_m, carrier.reach.width_m, pt)
    }

    fn context(
        &self,
        carrier: &Carrier<'_>,
        frac: f64,
        drop_m: f64,
    ) -> Result<SiteContext, String> {
        sample_cascade_context(
            (self.d, self.ice, self.c),
            self.scale.finest_m,
            carrier.reach,
            (carrier.length_m, frac, drop_m),
        )
    }

    fn run_of(
        &self,
        form: &CascadeTierFacts,
        carrier: &Carrier<'_>,
        frac: f64,
        drop_m: f64,
    ) -> Option<(f64, f64, Geometry)> {
        let run_m = form.run_widths * carrier.reach.width_m + form.run_per_drop * drop_m;
        if run_m <= 0. {
            return None;
        }
        let half = 0.5 * run_m / carrier.length_m;
        let (from, to) = ((frac - half).max(0.), (frac + half).min(1.));
        slice_line_fraction(&carrier.reach.geometry, from, to)
            .filter(|line| matches!(line, Geometry::LineString { .. }))
            .map(|line| (from, to, line))
    }

    fn formed(
        &self,
        form: &CascadeTierFacts,
        (carrier, frac, at): (&Carrier<'_>, f64, Point),
        drop_m: f64,
        resistance: f64,
    ) -> Occurrence<CascadeDomain> {
        let reach = carrier.reach;
        let plunge = cascade_radii(drop_m, (reach.width_m, reach.depth_m), reach.runoff_m3_s);
        let (geometry, anchor, stretch, extent_m) = match self.run_of(form, carrier, frac, drop_m) {
            Some((from, to, line)) => (
                line.clone(),
                CarrierAnchor::course_stretch(reach.id, from, to),
                Some(CourseStretch {
                    course_id: reach.id,
                    geometry: line,
                    drop_m,
                    width_m: reach.width_m,
                }),
                plunge.extent_m.max((to - from) * carrier.length_m),
            ),
            None => (
                point_at(at),
                CarrierAnchor::course_point(reach.id, frac),
                None,
                plunge.extent_m,
            ),
        };
        let mut radii =
            Radii::of_extent(extent_m).with_localize(form.localize_share * plunge.localize_m);
        let role = if form.plunges {
            CascadeRole::Plunge {
                assembly: None,
                islands: Vec::new(),
            }
        } else if form.stepped {
            let ledge = cascade_radii(
                LEDGE_SHARE * drop_m,
                (reach.width_m, reach.depth_m),
                reach.runoff_m3_s,
            );
            radii = radii.with_constituents(ledge.localize_m.min(LEDGE_SHARE * extent_m));
            CascadeRole::Stepped
        } else {
            CascadeRole::Run
        };
        Occurrence {
            kind: form.kind.into(),
            at,
            geometry,
            anchor,
            stretch,
            radii,
            salience: if form.landmark {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            domain: CascadeDomain {
                drop_m,
                width_m: reach.width_m,
                depth_m: reach.depth_m,
                runoff_m3_s: reach.runoff_m3_s,
                resistance,
                role,
            },
        }
    }

    fn authored(&self) -> Result<Vec<Subject<CascadeDomain>>, String> {
        let mut out = Vec::new();
        for req in &self.c.requirements {
            let WaterRequirement::Waterfall { near, tolerance_m } = *req else {
                continue;
            };
            let mut best: Option<(&Carrier<'_>, Point, f64, f64)> = None;
            for carrier in &self.carriers {
                if let Some((proj, frac, dist)) = project_onto_line(&carrier.reach.geometry, near) {
                    if dist <= tolerance_m && best.is_none_or(|(_, _, _, held)| dist < held) {
                        best = Some((carrier, proj, frac, dist));
                    }
                }
            }
            let Some((carrier, at, frac, _)) = best else {
                continue;
            };
            let mut name = [0u8; 16];
            name[..8].copy_from_slice(&near[0].to_le_bytes());
            name[8..].copy_from_slice(&near[1].to_le_bytes());
            let id = Id::v5(Id::from_name("authored waterfall"), &name);
            let occ = self.formed(
                CascadeTier::Waterfall.item(),
                (carrier, frac, at),
                AUTHORED_DROP_M,
                AUTHORED_RESISTANCE,
            );
            out.push(
                Subject::new(id, occ.kind, occ.geometry, occ.domain)
                    .with_anchor(occ.anchor)
                    .with_uncertainty(tolerance_m)
                    .with_radii(occ.radii)
                    .with_authority(Authority::Required),
            );
        }
        Ok(out)
    }

    fn build_body(
        &self,
        carrier: &Carrier<'_>,
        (from, to): (f64, f64),
        extent_m: f64,
        (width_m, drop_m): (f64, f64),
    ) -> Result<Option<Body>, String> {
        let (start_f, end_f) = if to > from {
            (from, to)
        } else {
            let span_f = (extent_m / carrier.length_m.max(1.)).clamp(1e-4, 1.);
            (
                (from - BODY_UPSTREAM_SPAN_SHARE * span_f).max(0.),
                (from + BODY_DOWNSTREAM_SPAN_SHARE * span_f).min(1.),
            )
        };
        let Some(axis) = slice_line_fraction(&carrier.reach.geometry, start_f, end_f)
            .filter(|line| matches!(line, Geometry::LineString { .. }))
        else {
            return Ok(None);
        };
        let half_m = BODY_HALF_WIDTHS * width_m + BODY_HALF_PER_DROP * drop_m;
        let edge = Edge::of_map(
            self.seed ^ 0xca5c_ade0,
            "cascade ground",
            self.scale.finest_m.min(half_m),
        );
        let Some(raw) = corridor(self.d.kernel, &axis, &|_, _| half_m, &edge)? else {
            return Ok(None);
        };
        Ok(self
            .d
            .clip(&raw)?
            .and_then(atlas_map::regions::polygon)
            .map(|ground| Body::new(ground, extent_m)))
    }

    fn articulate_divided_arm(
        &self,
        subject: &mut Subject<CascadeDomain>,
    ) -> Result<Articulation<CascadeGround>, String> {
        let width_m = subject.domain.width_m.max(self.scale.finest_m);
        subject.domain.width_m = width_m;
        let half_m = (ARM_BODY_HALF_WIDTHS * width_m
            + ARM_BODY_HALF_PER_DROP * subject.domain.drop_m)
            .max(self.scale.finest_m);
        let edge = Edge::of_map(
            self.seed ^ 0xca5c_a711,
            "cascade arm ground",
            self.scale.finest_m.min(half_m),
        );
        let body = halo(self.d.kernel, subject.locus_point(), &|_| half_m, &edge)?
            .map(|raw| self.d.clip(&raw))
            .transpose()?
            .flatten()
            .and_then(atlas_map::regions::polygon)
            .map(|ground| Body::new(ground, subject.radii.extent_m));
        Ok(Articulation {
            body,
            ground: Vec::new(),
        })
    }

    fn articulate_plunge(
        &self,
        subject: &mut Subject<CascadeDomain>,
        carrier: &Carrier<'_>,
        (from, to): (f64, f64),
        existing: Option<CascadeAssembly>,
    ) -> Result<Articulation<CascadeGround>, String> {
        let reach = carrier.reach;
        let drop_m = subject.domain.drop_m;
        subject.domain.width_m = reach.width_m;
        let body = self.build_body(
            carrier,
            (from, to),
            subject.radii.extent_m,
            (reach.width_m, drop_m),
        )?;
        let assembly = match existing {
            Some(asm) => asm,
            None => {
                let ctx = self.context(carrier, from, drop_m)?;
                CascadeAssembly::compose(world_locus_seed(self.d), subject.place_id, &ctx)
            }
        };
        let spec =
            cascade_corridor_locus(self.d, self.c, reach, carrier.length_m, subject, assembly)?;
        let local_mods = corridor_locus_modulations(&spec);
        let edge = Edge::of_map(
            world_locus_seed(self.d) ^ 0xca5c_b71c,
            "cascade local channel",
            self.scale.finest_m.min(0.5 * reach.width_m.max(2.)),
        );
        let local_corridor = shape_modulated_corridor(
            self.d.kernel,
            &reach.geometry,
            &|pt, _| reach.section(pt).map_or(reach.width_m, |s| s.0),
            &local_mods,
            &edge,
        )?;
        let realized = realize_corridor_locus(self.d.kernel, &spec, local_corridor.as_ref())?;
        let is_part = subject
            .relations
            .iter()
            .any(|r| matches!(r, SemanticRelation::PartOf { .. }));
        let line_form = cascade_form(
            self.seed,
            subject.place_id,
            &CascadeLineGround {
                kind: if is_part {
                    CascadeKind::Step
                } else {
                    CascadeKind::Fall
                },
                drop_m,
                width_m: reach.width_m,
                resistance: subject.domain.resistance,
            },
        );
        let mut crest = realized.crest_geometry;
        if let Some(form) = line_form {
            let flow_dir =
                sample_line_fraction(&reach.geometry, spec.frac).map_or([1., 0.], |(_, tan)| tan);
            crest = shape_brink(
                self.d.kernel,
                &crest,
                flow_dir,
                local_corridor.as_ref(),
                LineShaping {
                    form,
                    place_id: subject.place_id,
                    seed: self.seed,
                    finest_m: self.scale.finest_m,
                },
            )?;
        }
        subject.geometry = crest;
        if !realized.islands.is_empty() {
            let arm_width_m = reach.width_m / (realized.islands.len() as f64 + 1.0);
            subject.radii = subject.radii.with_constituents(arm_width_m);
        }
        subject.domain.role = CascadeRole::Plunge {
            assembly: Some(assembly),
            islands: realized.islands,
        };
        let gorge = match &realized.recession_gorge_axis {
            Some(axis) => build_gorge_feature(
                self.d,
                self.seed,
                self.scale,
                (subject.place_id, line_form),
                axis,
                (reach.width_m, drop_m),
            )?,
            None => None,
        };
        Ok(Articulation {
            body,
            ground: vec![CascadeGround {
                place_id: subject.place_id,
                earthworks: realized.earthworks,
                gorge,
            }],
        })
    }

    fn articulate_stepped(
        &self,
        subject: &mut Subject<CascadeDomain>,
        carrier: &Carrier<'_>,
        (from, to): (f64, f64),
    ) -> Result<Articulation<CascadeGround>, String> {
        let reach = carrier.reach;
        let drop_m = subject.domain.drop_m;
        subject.domain.width_m = reach.width_m;
        let body = self.build_body(
            carrier,
            (from, to),
            subject.radii.extent_m,
            (reach.width_m, drop_m),
        )?;
        let mut earthworks = Vec::new();
        let mut gorge = None;
        if let Some(axis) = slice_line_fraction(&reach.geometry, from, to)
            .filter(|line| matches!(line, Geometry::LineString { .. }))
        {
            let base_incision_m = metric_valley_profile(self.d, self.c, reach)?.incision_depth_m;
            earthworks.push(EarthworkPiece {
                axis: axis.clone(),
                radius_m: (STEPPED_EARTHWORK_WIDTHS * reach.width_m
                    + STEPPED_EARTHWORK_PER_DROP * drop_m)
                    .max(self.scale.finest_m),
                displacement_m: -(base_incision_m + STEPPED_INCISION_DROP_SHARE * drop_m),
            });
            if subject.domain.resistance >= GORGE_HOLDING_RESISTANCE
                && drop_m >= MIN_GORGE_DROP_OVER_WIDTH * reach.width_m
            {
                let line_form = cascade_form(
                    self.seed,
                    subject.place_id,
                    &CascadeLineGround {
                        kind: CascadeKind::Cataract,
                        drop_m,
                        width_m: reach.width_m,
                        resistance: subject.domain.resistance,
                    },
                );
                gorge = build_gorge_feature(
                    self.d,
                    self.seed,
                    self.scale,
                    (subject.place_id, line_form),
                    &axis,
                    (reach.width_m, drop_m),
                )?;
            }
        }
        Ok(Articulation {
            body,
            ground: vec![CascadeGround {
                place_id: subject.place_id,
                earthworks,
                gorge,
            }],
        })
    }

    fn decompose_stepped_ledges(
        &self,
        whole: &Subject<CascadeDomain>,
        carrier: &Carrier<'_>,
        (from, to): (f64, f64),
    ) -> Result<Vec<Occurrence<CascadeDomain>>, String> {
        let steps = decompose_course_stretch(
            &StretchDecomposeSpec {
                seed: self.seed,
                whole_id: whole.place_id,
                course: &carrier.reach.geometry,
                course_len_m: carrier.length_m,
                start_frac: from,
                end_frac: to,
                total_drop_m: whole.domain.drop_m,
                corridor_width_m: carrier.reach.width_m,
                finest_m: self.scale.finest_m,
            },
            &|pt, _| self.reading(carrier, pt),
        )?;
        let mut ledges = Vec::with_capacity(steps.len());
        for step in steps {
            let mut ledge = self.formed(
                CascadeTier::Waterfall.item(),
                (carrier, step.frac, step.point),
                step.drop_m,
                step.modifier,
            );
            ledge.salience = Salience::Subordinate;
            ledges.push(ledge);
        }
        Ok(ledges)
    }

    fn decompose_island_arms(
        &self,
        whole: &Subject<CascadeDomain>,
        carrier: &Carrier<'_>,
        from: f64,
        assembly: CascadeAssembly,
        islands: &[BrinkIsland],
    ) -> Vec<Occurrence<CascadeDomain>> {
        let (center, flow_dir) = sample_line_fraction(&carrier.reach.geometry, from)
            .unwrap_or((whole.locus_point(), [1., 0.]));
        let normal = [-flow_dir[1], flow_dir[0]];
        let half_w = 0.5 * carrier.reach.width_m.max(self.scale.finest_m);
        let mut edges: Vec<(f64, f64)> = islands
            .iter()
            .map(|isl| {
                let lat = (isl.center[0] - center[0]) * normal[0]
                    + (isl.center[1] - center[1]) * normal[1];
                let hw = 0.5 * isl.width_m;
                (
                    (lat - hw).clamp(-half_w, half_w),
                    (lat + hw).clamp(-half_w, half_w),
                )
            })
            .collect();
        edges.sort_by(|a, b| a.0.total_cmp(&b.0));

        let min_gap_m = ARM_MIN_GAP_FINEST_SHARE * self.scale.finest_m;
        let mut gaps: Vec<(f64, f64)> = Vec::with_capacity(edges.len() + 1);
        let mut cursor = -half_w;
        for (lo, hi) in edges {
            if lo > cursor + min_gap_m {
                gaps.push((cursor, lo));
            }
            cursor = cursor.max(hi);
        }
        if half_w > cursor + min_gap_m {
            gaps.push((cursor, half_w));
        }

        let mut arms = Vec::with_capacity(gaps.len());
        for (lo, hi) in gaps {
            let arm_w = (hi - lo).max(self.scale.finest_m);
            let mid = 0.5 * (lo + hi);
            let arm_pt = [center[0] + normal[0] * mid, center[1] + normal[1] * mid];
            let bow = ARM_CREST_BOW_SHARE * arm_w;
            let left = [center[0] + normal[0] * lo, center[1] + normal[1] * lo];
            let apex = [arm_pt[0] - flow_dir[0] * bow, arm_pt[1] - flow_dir[1] * bow];
            let right = [center[0] + normal[0] * hi, center[1] + normal[1] * hi];
            let arm_geom = Geometry::LineString {
                coordinates: vec![Position::XY(left), Position::XY(apex), Position::XY(right)],
            };
            let extent_m = arm_w + EXTENT_PER_DROP * whole.domain.drop_m;
            arms.push(Occurrence {
                kind: CascadeTier::Waterfall.item().kind.into(),
                at: arm_pt,
                geometry: arm_geom,
                anchor: CarrierAnchor::course_point(carrier.reach.id, from),
                stretch: None,
                radii: Radii::of_extent(extent_m),
                salience: Salience::Subordinate,
                domain: CascadeDomain {
                    drop_m: whole.domain.drop_m,
                    width_m: arm_w,
                    depth_m: carrier.reach.depth_m,
                    runoff_m3_s: carrier.reach.runoff_m3_s,
                    resistance: whole.domain.resistance,
                    role: CascadeRole::DividedArm { assembly },
                },
            });
        }
        arms
    }
}

impl Family for Cascades<'_, '_> {
    type Domain = CascadeDomain;
    type Ground = CascadeGround;
    const KEY: FamilyKey = FamilyKey::Cascades;

    /// Discover super-grade river intervals via [`organize_along_course`] over each perennial
    /// reach's grade-compensated longitudinal [`PrefixProfile`].
    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<CascadeDomain>>, String> {
        let mut found = Vec::new();
        let occupied = Occupied::new();
        let mut profile = PrefixProfile::with_capacity(64);

        for carrier in &self.carriers {
            let reach = carrier.reach;
            let step_m = scale.spacing_m.max(reach.width_m);
            let short_w = SHORT_PROFILE_STEPS * step_m;
            let graded = graded_slope(reach.runoff_m3_s);
            let spec = CourseOrganizeSpec {
                station_step_m: step_m,
                short_window_m: short_w,
                background_window_m: carrier.length_m.max(BACKGROUND_PROFILE_STEPS * step_m),
                min_impulse: (MIN_IMPULSE_GRADE_MULT * graded * short_w)
                    .max(MIN_IMPULSE_DEPTH_SHARE * reach.depth_m),
                min_sustained_rate: MIN_SUSTAINED_GRADE_SHARE * graded,
                impulse_contrast: IMPULSE_CONTRAST_RATIO,
                modifier_step_weight: LITHOLOGY_STEP_CONTRAST_WEIGHT,
                recovery_gap_m: PROFILE_RECOVERY_STEPS * step_m,
                min_separation_m: step_m,
            };
            let segments = organize_along_course(
                reach.id,
                &carrier.reach.geometry,
                &mut profile,
                &occupied,
                &spec,
                &|pt, frac| {
                    let mut s = self.reading(carrier, pt)?;
                    s.value += graded * (frac * carrier.length_m);
                    Ok(s)
                },
            )?;

            let min_budget_m = LEAST_DESCENT_M.max(SUBMERGENCE_CLEARANCE_DEPTHS * reach.depth_m);
            for seg in segments {
                if seg.total_change < min_budget_m {
                    continue;
                }
                let (from, to) = if seg.end_frac > seg.start_frac {
                    (seg.start_frac, seg.end_frac)
                } else {
                    let half = (short_w / carrier.length_m.max(1.)).min(0.5);
                    (
                        (seg.start_frac - half).max(0.),
                        (seg.start_frac + half).min(1.),
                    )
                };
                let Some(support) = slice_line_fraction(&reach.geometry, from, to) else {
                    continue;
                };
                let sample_n = (((to - from) * carrier.length_m / step_m).ceil() as usize + 1)
                    .clamp(2, MAX_STRETCH_ROCK_SAMPLES);
                let mut sum_c = 0.;
                let mut hardest = 0_f64;
                let mut weakest = 1_f64;
                let mut count_c = 0usize;
                for k in 0..sample_n {
                    let f = from + (to - from) * (k as f64 / (sample_n - 1) as f64);
                    if let Some((pt, _)) = sample_line_fraction(&reach.geometry, f) {
                        let c = self.reading(carrier, pt)?.modifier;
                        sum_c += c;
                        hardest = hardest.max(c);
                        weakest = weakest.min(c);
                        count_c += 1;
                    }
                }
                let mean = if count_c > 0 {
                    sum_c / count_c as f64
                } else {
                    0.5
                };
                let (regime_conc, regime_clust) = match seg.regime {
                    CourseRegime::LocalizedImpulse => (IMPULSE_CONCENTRATION_BONUS, 0.0),
                    CourseRegime::SteppedCluster => (0.0, CLUSTER_BUNCHING_BONUS),
                    CourseRegime::SustainedSpan => (0.0, 0.0),
                };
                let concentration =
                    (CONCENTRATION_BY_CONTRAST.at((hardest - weakest).clamp(0., 1.)) + regime_conc)
                        .clamp(MIN_DISTRIBUTION_CHARACTER, MAX_DISTRIBUTION_CHARACTER);
                let clustering = (CLUSTERING_BY_HARDNESS.at(mean.clamp(0., 1.)) + regime_clust)
                    .clamp(MIN_DISTRIBUTION_CHARACTER, MAX_DISTRIBUTION_CHARACTER);

                let start_permille = (from * 1_000.0).round() as u64;
                let mut name = *b"steep stretch\0\0\0\0\0\0\0\0";
                name[13..].copy_from_slice(&start_permille.to_le_bytes());
                found.push(DistributionSpec {
                    id: Id::v5(reach.id, &name),
                    kind: STEEP_STRETCH.into(),
                    distribution: Distribution::new(
                        support,
                        seg.total_change,
                        CASCADE_SPACING_WIDTHS * reach.width_m,
                    )
                    .with_uncertainty(scale.spacing_m)
                    .with_character(concentration, clustering),
                    anchor: CarrierAnchor::course_stretch(reach.id, from, to),
                    domain: CascadeDomain {
                        drop_m: seg.total_change,
                        width_m: reach.width_m,
                        depth_m: reach.depth_m,
                        runoff_m3_s: reach.runoff_m3_s,
                        resistance: mean,
                        role: CascadeRole::Run,
                    },
                });
            }
        }
        Ok(found)
    }

    fn radii(&self, distribution: &Subject<CascadeDomain>, magnitude: f64) -> Radii {
        cascade_radii(
            magnitude,
            (distribution.domain.width_m, distribution.domain.depth_m),
            distribution.domain.runoff_m3_s,
        )
    }

    fn sites(&self, search: &Search<'_, CascadeDomain>) -> Result<Vec<Site>, String> {
        let held = search.established.or(search.distribution);
        let own = held
            .and_then(|s| self.carrier_by_anchor(s.anchor))
            .map(|(c, _, _)| c.reach.id);
        let river_width = held.map_or(0., |s| s.domain.width_m);
        let reach_m = search.within_m;
        let window = Bounds(
            search.at[0] - reach_m,
            search.at[1] - reach_m,
            search.at[0] + reach_m,
            search.at[1] + reach_m,
        );
        let mut sites = Vec::new();
        for carrier in &self.carriers {
            let reach = carrier.reach;
            if own.is_some_and(|id| id != reach.id) || !intersects(carrier.bounds, window) {
                continue;
            }
            let Some((_, middle, off_m)) = project_onto_line(&reach.geometry, search.at) else {
                continue;
            };
            if off_m > reach_m {
                continue;
            }
            let station_m = self
                .scale
                .finest_m
                .max(reach.width_m)
                .max(reach_m / SEARCH_READINGS);
            let each_way = (reach_m / station_m).floor() as i64 + 1;
            let alike = if river_width > 0. {
                (reach.width_m / river_width).min(river_width / reach.width_m)
            } else {
                1.
            };
            let mut readings = Vec::new();
            for k in -each_way..=each_way {
                let frac = middle + k as f64 * station_m / carrier.length_m;
                if !(0. ..=1.).contains(&frac) {
                    continue;
                }
                let Some((pt, tangent)) = sample_line_fraction(&reach.geometry, frac) else {
                    continue;
                };
                readings.push((frac, pt, tangent, self.reading(carrier, pt)?.modifier));
            }
            for (n, &(frac, pt, tangent, here)) in readings.iter().enumerate() {
                if (pt[0] - search.at[0]).hypot(pt[1] - search.at[1]) > reach_m {
                    continue;
                }
                let above = readings.get(n.wrapping_sub(1)).map_or(here, |r| r.3);
                let below = readings.get(n + 1).map_or(here, |r| r.3);
                sites.push(Site {
                    point: pt,
                    anchor: CarrierAnchor::course_point(reach.id, frac),
                    weight: alike * (1. + LIP_FAVOUR * (above - below).max(0.)),
                    bearing_rad: tangent[1].atan2(tangent[0]),
                });
            }
        }
        Ok(sites)
    }

    fn localize(
        &self,
        id: Id,
        _: &Subject<CascadeDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<CascadeDomain>, String> {
        let (carrier, frac, _) = self
            .carrier_by_anchor(site.anchor)
            .ok_or("A cascade's site is on no reach of this map")?;
        let ctx = self.context(carrier, frac, magnitude)?;
        let form = draw_weighed(&CASCADE_TIERS, self.seed, "cascade.form", id, &ctx)
            .unwrap_or(CascadeTier::Rapids.item());
        let resistance = self.reading(carrier, site.point)?.modifier;
        Ok(self.formed(form, (carrier, frac, site.point), magnitude, resistance))
    }

    fn settle(&self, subject: &mut Subject<CascadeDomain>, site: &Site) -> Result<(), String> {
        let (Some(form), Some((carrier, frac, _))) =
            (form_of(&subject.kind), self.carrier_by_anchor(site.anchor))
        else {
            return Ok(());
        };
        let reach = carrier.reach;
        let drop_m = subject.domain.drop_m;
        subject.domain.width_m = reach.width_m;
        match self.run_of(form, carrier, frac, drop_m) {
            Some((from, to, line)) => {
                subject.anchor = CarrierAnchor::course_stretch(reach.id, from, to);
                subject.roles.stretch = Some(CourseStretch {
                    course_id: reach.id,
                    geometry: line.clone(),
                    drop_m,
                    width_m: reach.width_m,
                });
                subject.geometry = line;
            }
            None => subject.geometry = point_at(site.point),
        }
        Ok(())
    }

    /// Articulate local rock-and-flow morphology, occupied [`Body`], and physical [`CascadeGround`]
    /// **once** on the first map whose fine mesh resolves `subject.radii.extent_m`.
    fn articulate(
        &self,
        subject: &mut Subject<CascadeDomain>,
    ) -> Result<Articulation<CascadeGround>, String> {
        let Some((carrier, from, to)) = self.carrier_span(subject) else {
            return Ok(Articulation::default());
        };
        subject.domain.runoff_m3_s = carrier.reach.runoff_m3_s;
        match subject.domain.role.clone() {
            CascadeRole::DividedArm { .. } => self.articulate_divided_arm(subject),
            CascadeRole::Plunge { assembly, .. } => {
                self.articulate_plunge(subject, carrier, (from, to), assembly)
            }
            CascadeRole::Stepped => self.articulate_stepped(subject, carrier, (from, to)),
            CascadeRole::Run => {
                let width_m = carrier.reach.width_m;
                subject.domain.width_m = width_m;
                let body = self.build_body(
                    carrier,
                    (from, to),
                    subject.radii.extent_m,
                    (width_m, subject.domain.drop_m),
                )?;
                Ok(Articulation {
                    body,
                    ground: Vec::new(),
                })
            }
        }
    }

    /// Decompose a stepped `Cataract` into `PartOf` `Waterfall` ledges along its run, or an
    /// island-split `Waterfall` into lateral `PartOf` divided arms flanking its mid-brink island(s).
    fn decompose(
        &self,
        whole: &Subject<CascadeDomain>,
    ) -> Result<Vec<Occurrence<CascadeDomain>>, String> {
        let Some((carrier, from, to)) = self.carrier_span(whole) else {
            return Ok(Vec::new());
        };
        match &whole.domain.role {
            CascadeRole::Stepped => self.decompose_stepped_ledges(whole, carrier, (from, to)),
            CascadeRole::Plunge {
                assembly: Some(assembly),
                islands,
            } if !islands.is_empty() => {
                Ok(self.decompose_island_arms(whole, carrier, from, *assembly, islands))
            }
            _ => Ok(Vec::new()),
        }
    }

    fn effects(&self, subject: &Subject<CascadeDomain>) -> Result<Vec<Effect>, String> {
        let Some(form) = form_of(&subject.kind).filter(|form| form.spray_share > 0.) else {
            return Ok(Vec::new());
        };
        let drop_m = subject.domain.drop_m;
        Ok(vec![Effect::new(
            EffectMedium::Spray,
            subject.locus_point(),
            SPRAY_REACH_WIDTHS * subject.domain.width_m + SPRAY_REACH_PER_DROP * drop_m,
            form.spray_share * (1. - (-drop_m / SPRAY_FULL_DROP_M).exp()),
        )])
    }

    fn effect_footprint(
        &self,
        subject: &Subject<CascadeDomain>,
        effect: &Effect,
    ) -> Result<Option<Geometry>, String> {
        let down = self
            .carrier_span(subject)
            .and_then(|(carrier, from, _)| sample_line_fraction(&carrier.reach.geometry, from))
            .map_or([1., 0.], |(_, tangent)| tangent);
        let reach = |dir: Point| {
            let downstream = (dir[0] * down[0] + dir[1] * down[1]).max(0.);
            effect.reach_m * (SPRAY_UPSTREAM_SHARE + (1. - SPRAY_UPSTREAM_SHARE) * downstream)
        };
        let edge = Edge::of_map(
            self.seed ^ 0x5b7a_11ed,
            "cascade spray",
            self.scale.finest_m,
        );
        halo(self.d.kernel, effect.origin, &reach, &edge)
    }

    fn accounted_budget(&self, subject: &Subject<CascadeDomain>) -> f64 {
        if subject
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }))
        {
            0.
        } else {
            subject.domain.drop_m
        }
    }
}

// ---------------------------------------------------------------------------
// 5. Site Context & Gorge Feature Builders
// ---------------------------------------------------------------------------

fn sample_cascade_context(
    (d, ice, c): (&Domain<'_>, &IceGeography, &WaterControls),
    finest_m: f64,
    reach: &Reach,
    (reach_len_m, frac, drop_m): (f64, f64, f64),
) -> Result<SiteContext, String> {
    let look_m =
        (CONTEXT_LOOKAHEAD_WIDTHS * reach.width_m).max(CONTEXT_LOOKAHEAD_FINEST * finest_m);
    let up_f = (frac - look_m / reach_len_m).clamp(0., 1.);
    let dn_f = (frac + look_m / reach_len_m).clamp(0., 1.);

    let (center_pt, tan) =
        sample_line_fraction(&reach.geometry, frac).unwrap_or(([0., 0.], [1., 0.]));
    let up_pt = sample_line_fraction(&reach.geometry, up_f).map_or(center_pt, |(p, _)| p);
    let dn_pt = sample_line_fraction(&reach.geometry, dn_f).map_or(center_pt, |(p, _)| p);

    let up_site = (d.sample)(up_pt)?;
    let dn_site = (d.sample)(dn_pt)?;

    let mut ctx = SiteContext::from_rocks(up_site.rock, dn_site.rock);
    if (up_site.hardness - up_site.rock.item().hardness()).abs() > SYNTHETIC_HARDNESS_TOLERANCE
        || (dn_site.hardness - dn_site.rock.item().hardness()).abs() > SYNTHETIC_HARDNESS_TOLERANCE
    {
        ctx.hardness = up_site.hardness.clamp(0., 1.);
        ctx.permeability = up_site.permeability.clamp(0., 1.);
        let synthetic_step = (up_site.hardness - dn_site.hardness).max(0.);
        ctx.undercutting = ctx
            .undercutting
            .max((SYNTHETIC_UNDERCUT_GAIN * synthetic_step).clamp(0., 1.));
    }

    let normal = [-tan[1], tan[0]];
    let probe_d =
        (VALLEY_WALL_PROBE_WIDTHS * reach.width_m).max(VALLEY_WALL_PROBE_FINEST * finest_m);
    let center_h = d.height_at(center_pt, finest_m)?;
    let left_h = d.height_at(
        [
            center_pt[0] + normal[0] * probe_d,
            center_pt[1] + normal[1] * probe_d,
        ],
        finest_m,
    )?;
    let right_h = d.height_at(
        [
            center_pt[0] - normal[0] * probe_d,
            center_pt[1] - normal[1] * probe_d,
        ],
        finest_m,
    )?;
    let side_slope =
        (((left_h - center_h).max(0.) + (right_h - center_h).max(0.)) / (2.0 * probe_d)).max(0.);
    let confinement =
        (1.0 - (-side_slope / CONFINEMENT_SLOPE_SCALE).exp()).clamp(MIN_CONFINEMENT, 1.0);

    let flux_power = (1.0
        - (-(reach.runoff_m3_s.max(0.1) * drop_m.max(0.5)) / STREAM_POWER_SCALE_M4_S).exp())
    .clamp(MIN_FLUX_POWER, 1.0);
    let glaciation = ice_scour_weight(ice, center_pt);
    let age_maturity = (BASE_AGE_MATURITY
        + INCISION_MATURITY_WEIGHT * c.incision
        + UNGLACIATED_MATURITY_WEIGHT * (1.0 - glaciation))
        .clamp(0., 1.);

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

fn build_gorge_feature(
    d: &Domain<'_>,
    seed: u64,
    scale: ScaleContext,
    (cascade_place_id, form): (Id, Option<&CascadeLineForm>),
    gorge_axis: &Geometry,
    (width_m, drop_m): (f64, f64),
) -> Result<Option<HydroFeature>, String> {
    let mesh_m = scale.finest_m.max(1.);
    let axis_len_m = d.kernel.length(gorge_axis)?.max(1.);
    let gorge_half_w = (BODY_HALF_WIDTHS * width_m + BODY_HALF_PER_DROP * drop_m)
        .max(mesh_m * GORGE_MIN_MESH_HALF_WIDTH)
        .min(GORGE_MAX_LENGTH_HALF_WIDTH * axis_len_m);
    if axis_len_m < gorge_half_w * GORGE_MIN_ASPECT_RATIO {
        return Ok(None);
    }
    let edge = Edge::of_map(
        seed ^ 0x6076_e5ca,
        "waterfall gorge",
        mesh_m.min(gorge_half_w),
    );
    let Some(mut raw) = corridor(d.kernel, gorge_axis, &|_, _| gorge_half_w, &edge)? else {
        return Ok(None);
    };
    if let Some(form) = form {
        let path: Vec<Point> = trace_paths(gorge_axis)
            .into_iter()
            .flatten()
            .map(xy)
            .collect();
        if let (Some(a), Some(b)) = (path.first(), path.last()) {
            let shaping = LineShaping {
                form,
                place_id: cascade_place_id,
                seed,
                finest_m: mesh_m,
            };
            let along = [b[0] - a[0], b[1] - a[1]];
            if let Some(shaped) = shape_gorge(&raw, along, 2. * gorge_half_w, shaping) {
                raw = shaped;
            }
        }
    }
    let Some(clipped) = d.clip(&raw)?.and_then(atlas_map::regions::polygon) else {
        return Ok(None);
    };
    let gorge_id = Id::v5(cascade_place_id, b"gorge");
    let mut hf = HydroFeature::new(
        gorge_id,
        "geology",
        "gorge",
        clipped.clone(),
        cascade_place_id,
    );
    hf.attributes.insert(
        "depthMetres".into(),
        json!(drop_m * GORGE_PUBLISHED_DEPTH_SHARE),
    );
    hf.subject = SubjectMeta::default()
        .with_place_id(gorge_id)
        .with_footprint(clipped)
        .with_relation(SemanticRelation::ManifestationOf {
            cause: cascade_place_id,
        });
    Ok(Some(hf))
}

// ---------------------------------------------------------------------------
// 6. `WaterNetwork` Cascade Resolution Entrypoint
// ---------------------------------------------------------------------------

impl WaterNetwork {
    /// Collect channel-width modulations (`Pinch`, `Flare`, `Island`) and excluded arc-length
    /// stations along `reach` from articulated plunges using [`cascade_corridor_locus`].
    pub(super) fn cascade_channel_modulations(
        &self,
        d: &Domain<'_>,
        c: &WaterControls,
        reach: &Reach,
        reach_len_m: f64,
    ) -> Result<(Vec<crate::resolution::CorridorModulation>, Vec<f64>), String> {
        let mut mods = Vec::new();
        let mut excluded_along_m = Vec::new();
        for subj in self.cascades.query(geometry_bounds(&reach.geometry))? {
            if subj.is_distribution() || !subj.articulated {
                continue;
            }
            let CarrierAnchor::OnCourse { course_id, .. } = subj.anchor else {
                continue;
            };
            if course_id != reach.id {
                continue;
            }
            let CascadeRole::Plunge {
                assembly: Some(assembly),
                ..
            } = subj.domain.role
            else {
                continue;
            };
            let spec = cascade_corridor_locus(d, c, reach, reach_len_m, &subj, assembly)?;
            excluded_along_m.push(spec.frac * reach_len_m);
            mods.extend(corridor_locus_modulations(&spec));
        }
        Ok((mods, excluded_along_m))
    }

    /// Resolve all cascades on this map through [`resolve`], apply newly articulated
    /// [`CascadeGround`] once, and publish visible falls, cataracts, divided arms, and rapids.
    pub(super) fn resolve_waterfalls_and_rapids(
        &mut self,
        d: &Domain<'_>,
        ice: &IceGeography,
        c: &WaterControls,
        seed: u64,
    ) -> Result<(), String> {
        self.landforms
            .retain(|f| !matches!(f.kind.as_str(), "waterfall" | "cataract" | "rapids"));

        let scale = d.scale_context();
        let parent = (!self.cascades.is_empty()).then(|| self.cascades.clone());
        let resolved = {
            let family = Cascades::new((d, ice, c), seed, scale, &self.reaches)?;
            let known = family.authored()?;
            resolve(&family, d.kernel, scale, parent.as_ref(), known)?
        };
        self.cascades = resolved.set;
        self.apply_cascade_ground(d, c, resolved.ground)?;

        for rec in &resolved.records {
            let subj = &rec.subject;
            if !rec.on_map || subj.is_distribution() {
                continue;
            }
            let Some(form) = form_of(&subj.kind) else {
                continue;
            };
            let CarrierAnchor::OnCourse { course_id, .. } = subj.anchor else {
                continue;
            };
            let figure = if !form.plunges {
                subj.roles
                    .stretch
                    .as_ref()
                    .and_then(|stretch| {
                        let reach = self.reaches.iter().find(|r| r.id == course_id)?;
                        let pts: Vec<Point> = crate::spatial::trace_paths(&stretch.geometry)
                            .into_iter()
                            .flatten()
                            .map(xy)
                            .collect();
                        let (_, f0, _) = project_onto_line(&reach.geometry, *pts.first()?)?;
                        let (_, f1, _) = project_onto_line(&reach.geometry, *pts.last()?)?;
                        let (lo, hi) = (f0.min(f1), f0.max(f1));
                        (hi > lo)
                            .then(|| slice_line_fraction(&reach.geometry, lo, hi))
                            .flatten()
                    })
                    .unwrap_or_else(|| subj.geometry.clone())
            } else {
                subj.geometry.clone()
            };
            let Some(geom) = d.clip(&figure)? else {
                continue;
            };
            let mut hf = HydroFeature::new(subj.place_id, "rivers", &subj.kind, geom, course_id);
            hf.attributes
                .insert("dropMetres".into(), json!(subj.domain.drop_m));
            hf.attributes
                .insert("widthMetres".into(), json!(subj.domain.width_m));
            if let Some(asm) = subj.domain.role.assembly() {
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
            self.landforms.push(hf);

            let is_part = subj
                .relations
                .iter()
                .any(|r| matches!(r, SemanticRelation::PartOf { .. }));
            if !is_part && form.landmark {
                self.detail_triggers.push(DetailTrigger::disc(
                    subj.locus_point(),
                    (subj.domain.width_m * DETAIL_TRIGGER_WIDTHS
                        + DETAIL_TRIGGER_PER_DROP * subj.domain.drop_m)
                        .max(scale.finest_m * DETAIL_TRIGGER_MIN_FINEST),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_spatial::geometry::NativeGeos;

    fn runoff_of_width(width_m: f64) -> f64 {
        (width_m.max(0.25) / 3.2).powf(1. / 0.46)
    }

    fn depth_of_width(width_m: f64) -> f64 {
        (0.32 * runoff_of_width(width_m).powf(0.31)).max(0.08)
    }

    fn test_reach(id: Id, coords: Vec<Point>, width_m: f64, metric: bool) -> Reach {
        let runoff_m3_s = runoff_of_width(width_m);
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
            runoff_m3_s,
            perennial: true,
            width_m,
            depth_m: depth_of_width(width_m),
            stages_m: [180., 10.],
            slope: 0.01,
            metric,
        }
    }

    fn ground<'a>(
        k: &'a NativeGeos,
        (bounds, spacing, detail): (Bounds, f64, Detail),
        height: impl Fn(Point) -> f64 + Copy + 'a,
        rock: Rock,
    ) -> Domain<'a> {
        Domain {
            kernel: k,
            bounds,
            outline: rectangle(bounds),
            spacing,
            adaptive: u8::from(detail == Detail::Metric),
            lineage: Lineage::of_world(31).refined(b"cascade-ground"),
            detail,
            wrap: None,
            protected: Vec::new(),
            coast_distance: None,
            bed_height: Some(Box::new(move |pt| Ok(height(pt)))),
            fine_height: Some(Box::new(move |pt, _| Ok(height(pt)))),
            presences: Default::default(),
            sample: Box::new(move |pt| {
                Ok(crate::hydrology::Site {
                    height: height(pt),
                    coast: 8_000.,
                    inland_sea: false,
                    rock,
                    permeability: rock.item().permeability(),
                    hardness: rock.item().hardness(),
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 8.,
                        seasonal_range_c: 9.,
                        rainfall_mm_year: 1_050.,
                        ..Default::default()
                    },
                })
            }),
        }
    }

    fn cascades_of(net: &WaterNetwork) -> Vec<&HydroFeature> {
        net.landforms
            .iter()
            .filter(|f| matches!(f.kind.as_str(), "waterfall" | "cataract" | "rapids"))
            .collect()
    }

    fn map_scale(across_m: f64) -> ScaleContext {
        ScaleContext::from_sampling(
            Bounds(0., 0., across_m, across_m),
            across_m / 200.,
            1,
            false,
            true,
        )
    }

    const VILLAGE_M: f64 = 5_000.;
    const TOWN_M: f64 = 28_000.;
    const PROVINCE_M: f64 = 160_000.;
    const COUNTRY_M: f64 = 800_000.;
    const WORLD_M: f64 = 3_000_000.;

    #[test]
    fn four_waterfall_morphology_catalogues_keep_closed_contract_and_diverge_by_lithology() {
        assert_eq!(atlas_catalogue::check_closed::<BrinkPlanform>(), Ok(()));
        assert_eq!(atlas_catalogue::check_closed::<FlowSplit>(), Ok(()));
        assert_eq!(atlas_catalogue::check_closed::<IncisionMode>(), Ok(()));
        assert_eq!(atlas_catalogue::check_closed::<ToeResponse>(), Ok(()));
        assert_eq!(atlas_catalogue::check_closed::<CascadeTier>(), Ok(()));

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

        // Thickly bedded uniform Sandstone still undercuts via interbed sapping (> 0).
        let uniform_sandstone = SiteContext::from_rocks(Rock::Sandstone, Rock::Sandstone)
            .with_geometry(20., 40., 0.45)
            .with_forcing(0.70, 0.0, 0.65);
        assert!(
            BrinkPlanform::HorseshoeAmphitheatre
                .item()
                .weight(&uniform_sandstone)
                > 0.1
        );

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
            presences: Default::default(),
            sample: Box::new(|pt| {
                let rock = if (520. ..=680.).contains(&pt[0]) {
                    Rock::Quartzite
                } else {
                    Rock::Shale
                };
                Ok(crate::hydrology::Site {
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

        net.resolve_waterfalls_and_rapids(
            &dom,
            &IceGeography::default(),
            &WaterControls::default(),
            41,
        )
        .unwrap();
        net.reach_forms(&dom, &WaterControls::default(), 0, None)
            .unwrap();

        assert!(
            !net.landforms
                .iter()
                .any(|f| matches!(f.kind.as_str(), "waterfall" | "cataract")),
            "gentle 0.6% trunk river must have no waterfalls"
        );
        let surface = net
            .landforms
            .iter()
            .find(|f| f.kind == "channel-surface" && f.cause == reach_id)
            .expect("channel-surface emitted");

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
    fn physical_localization_ladder_separates_falls_by_lattice_spacing_not_map_frame_size() {
        let ladder = [
            (2., 3., VILLAGE_M, TOWN_M),
            (5., 5., TOWN_M, PROVINCE_M),
            (12., 7., PROVINCE_M, COUNTRY_M),
            (30., 25., COUNTRY_M, WORLD_M),
        ];
        for (drop_m, width_m, resolved_on, subgrid_on) in ladder {
            let localize_m = cascade_radii(
                drop_m,
                (width_m, depth_of_width(width_m)),
                runoff_of_width(width_m),
            )
            .localize_m;
            assert!(
                localize_m >= map_scale(resolved_on).spacing_m,
                "a {drop_m} m fall on a {width_m} m river (localize_m={localize_m:.0} m) must \
                 localize at spacing {:.0} m",
                map_scale(resolved_on).spacing_m
            );
            assert!(
                localize_m < map_scale(subgrid_on).spacing_m,
                "a {drop_m} m fall on a {width_m} m river (localize_m={localize_m:.0} m) must \
                 remain in its distribution at spacing {:.0} m",
                map_scale(subgrid_on).spacing_m
            );
        }
        assert!(
            cascade_radii(50., (100., depth_of_width(100.)), runoff_of_width(100.),).localize_m
                >= map_scale(WORLD_M).spacing_m,
            "fifty metres over a hundred-metre trunk river localizes on the world lattice"
        );

        let ordinary_steps = [
            (WORLD_M, 31., 0.0018),
            (WORLD_M, 66., 0.0064),
            (COUNTRY_M, 12., 0.0070),
            (COUNTRY_M, 26., 0.0218),
            (PROVINCE_M, 3.2, 0.0188),
            (PROVINCE_M, 7.1, 0.0671),
            (TOWN_M, 1.1, 0.0358),
            (TOWN_M, 2.5, 0.0694),
        ];
        for (across_m, width_m, gradient) in ordinary_steps {
            let step_m = gradient * CASCADE_SPACING_WIDTHS * width_m;
            let localize_m = cascade_radii(
                step_m,
                (width_m, depth_of_width(width_m)),
                runoff_of_width(width_m),
            )
            .localize_m;
            assert!(
                localize_m < map_scale(across_m).spacing_m,
                "ordinary pool-riffle step ({step_m:.1} m on {width_m} m river) stays sub-grid at spacing {:.0} m",
                map_scale(across_m).spacing_m
            );
        }
    }

    #[test]
    fn the_steep_rivers_of_every_map_scale_hold_descent_and_the_ordinary_river_little() {
        let rivers = [
            ("world", 139., 0.0018, 0.0064),
            ("country", 16.4, 0.0070, 0.0218),
            ("province", 1.0, 0.0188, 0.0671),
            ("town", 0.098, 0.0358, 0.0694),
        ];
        for (scale, runoff_m3_s, ordinary, steep) in rivers {
            let graded = graded_slope(runoff_m3_s);
            assert!(
                steep > 1.25 * graded,
                "the steep rivers of a {scale} map fall at {steep} against {graded:.4} at grade"
            );
            assert!(
                ordinary < 1.25 * graded,
                "the ordinary river of a {scale} map falls at {ordinary} against {graded:.4} at grade"
            );
        }
    }

    #[test]
    fn a_steep_river_holds_a_descent_distribution_that_finer_maps_localize_and_decompose() {
        let k = NativeGeos::new(0.01).unwrap();
        let river = Id::from_name("long-descent");
        let river_w = 30.;
        let bed = |pt: Point| 1_000. - 0.015 * pt[0] + 0.3 * pt[1].abs();
        let reach = || test_reach(river, vec![[0., 0.], [60_000., 0.]], river_w, false);
        let resolved =
            |frame: Bounds, spacing: f64, detail: Detail, parent: Option<&WaterNetwork>| {
                let dom = ground(&k, (frame, spacing, detail), bed, Rock::Sandstone);
                let mut net = WaterNetwork {
                    reaches: vec![Reach {
                        metric: detail == Detail::Metric,
                        ..reach()
                    }],
                    cascades: parent.map(|p| p.cascades.clone()).unwrap_or_default(),
                    ..Default::default()
                };
                net.resolve_waterfalls_and_rapids(
                    &dom,
                    &IceGeography::default(),
                    &WaterControls::default(),
                    31,
                )
                .unwrap();
                net
            };
        let established_of = |net: &WaterNetwork| -> Vec<Subject<CascadeDomain>> {
            net.cascades
                .all()
                .unwrap()
                .into_iter()
                .filter(|s| !s.is_distribution())
                .collect()
        };

        // 1. Country scale (`spacing = 4,000 m`): river holds an aggregate Distribution only.
        let country = resolved(
            Bounds(-370_000., -400_000., 430_000., 400_000.),
            4_000.,
            Detail::Region,
            None,
        );
        let held = country.cascades.all().unwrap();
        let stretch = held
            .iter()
            .find(|s| s.is_distribution())
            .expect("steep river held as an aggregate distribution");
        let budget = stretch.roles.distribution.as_ref().unwrap().budget;
        let graded = graded_slope(runoff_of_width(river_w)) * 60_000.;
        assert!(
            (budget - (900. - graded)).abs() < 0.2 * budget,
            "stretch holds {budget:.0} m of {:.0} m excess descent",
            900. - graded
        );
        assert!(!country.landforms.iter().any(|f| f.kind == STEEP_STRETCH));
        assert!(established_of(&country).is_empty() && cascades_of(&country).is_empty());

        // 2. District scale (`spacing = 300 m`): inherits the distribution and localizes major cascades.
        let district = resolved(
            Bounds(0., -30_000., 60_000., 30_000.),
            300.,
            Detail::Region,
            Some(&country),
        );
        let district_falls = established_of(&district);
        assert!(
            district_falls.len() >= 2,
            "district localizes multiple cascades: {}",
            district_falls.len()
        );
        assert_eq!(cascades_of(&district).len(), district_falls.len());
        assert_eq!(
            district
                .cascades
                .all()
                .unwrap()
                .iter()
                .filter(|s| s.is_distribution())
                .count(),
            1
        );
        let greatest = district_falls
            .iter()
            .map(|s| s.domain.drop_m)
            .fold(0., f64::max);
        assert!(greatest < 0.25 * budget);

        // 3. Town scale (`spacing = 100 m`): keeps district cascades within uncertainty_m and localizes more.
        let town_frame = Bounds(20_000., -10_000., 40_000., 10_000.);
        let town = resolved(town_frame, 100., Detail::Region, Some(&district));
        let in_town = |falls: &[Subject<CascadeDomain>]| -> Vec<Subject<CascadeDomain>> {
            falls
                .iter()
                .filter(|s| crate::spatial::contains(town_frame, s.locus_point()))
                .cloned()
                .collect()
        };
        let before = in_town(&district_falls);
        let after = in_town(&established_of(&town));
        assert!(after.len() > before.len());
        let steps = 20_000. / (CASCADE_SPACING_WIDTHS * river_w);
        assert!((after.len() as f64) < 0.85 * steps);
        assert!(
            !established_of(&town).iter().any(|s| s
                .relations
                .iter()
                .any(|r| matches!(r, SemanticRelation::PartOf { .. }))),
            "cataract ledges remain un-decomposed while constituent_m < 100 m"
        );
        let spent: f64 = established_of(&town).iter().map(|s| s.domain.drop_m).sum();
        assert!(spent <= budget + 1e-6);
        for was in &before {
            let is = after
                .iter()
                .find(|s| s.place_id == was.place_id)
                .expect("inherited cascade stays put");
            let moved = (is.locus_point()[0] - was.locus_point()[0]).abs();
            assert!(moved <= was.uncertainty_m(), "moved {moved:.0} m");
            assert_eq!(is.kind, was.kind);
            assert_eq!(is.domain.drop_m, was.domain.drop_m);
        }

        // 4. Local City scale (`spacing = 20 m`) around a cataract in `town` decomposes it into PartOf ledges.
        if let Some(cataract) = after.iter().find(|s| s.kind == "cataract") {
            let cx = cataract.locus_point()[0];
            let local_frame = Bounds(cx - 1_500., -800., cx + 1_500., 800.);
            let local = resolved(local_frame, 20., Detail::Metric, Some(&town));
            let parts: Vec<_> = established_of(&local)
                .into_iter()
                .filter(|s| {
                    s.relations.contains(&SemanticRelation::PartOf {
                        whole: cataract.place_id,
                    })
                })
                .collect();
            assert!(
                parts.len() >= 2,
                "cataract decomposes into >= 2 PartOf falls at 20 m spacing, got {}",
                parts.len()
            );
        }
    }

    #[test]
    fn the_rock_at_a_site_decides_whether_descent_is_spent_in_a_plunge_or_a_run() {
        let share = |ctx: &SiteContext, form: CascadeTier| {
            CASCADE_TIERS
                .odds(ctx)
                .into_iter()
                .find(|(facts, _)| facts.key() == form)
                .map_or(0., |(_, share)| share)
        };
        let caprock = SiteContext::from_rocks(Rock::Sandstone, Rock::Shale)
            .with_geometry(30., 40., 0.5)
            .with_forcing(0.6, 0.0, 0.6);
        let weak = SiteContext::from_rocks(Rock::Shale, Rock::Shale)
            .with_geometry(30., 40., 0.5)
            .with_forcing(0.6, 0.0, 0.6);
        assert!(
            share(&caprock, CascadeTier::Waterfall) > 2. * share(&weak, CascadeTier::Waterfall)
        );
        assert!(share(&weak, CascadeTier::Rapids) > share(&caprock, CascadeTier::Rapids));
        assert!(share(&weak, CascadeTier::Rapids) > share(&weak, CascadeTier::Waterfall));

        // Hydraulic submergence: a 2 m drop across a 64 m trunk river stays rapids even on hard rock.
        let drowned_hard = SiteContext::from_rocks(Rock::Sandstone, Rock::Sandstone)
            .with_geometry(2.2, 64., 0.5)
            .with_forcing(0.7, 0.0, 0.6);
        assert!(
            share(&drowned_hard, CascadeTier::Rapids)
                > 4. * share(&drowned_hard, CascadeTier::Waterfall)
                && share(&drowned_hard, CascadeTier::Rapids)
                    > 4. * share(&drowned_hard, CascadeTier::Cataract),
            "sub-depth step on a broad river must favour rapids over waterfall or cataract"
        );
    }

    #[test]
    fn articulated_fall_cuts_brink_once_shapes_channel_emits_spray_and_never_double_carves_child() {
        let k = NativeGeos::new(0.01).unwrap();
        let creek = Id::from_name("granite-creek");
        let bed = |pt: Point| 320. - 0.05 * pt[0] + 0.3 * pt[1].abs();
        let frame = Bounds(0., -400., 1_600., 400.);
        let dom = ground(&k, (frame, 24., Detail::Metric), bed, Rock::Sandstone);
        let asked = WaterControls {
            requirements: vec![WaterRequirement::Waterfall {
                near: [800., 0.],
                tolerance_m: 60.,
            }],
            ..Default::default()
        };
        let mut net = WaterNetwork {
            reaches: vec![test_reach(creek, vec![[0., 0.], [1_600., 0.]], 36., true)],
            ..Default::default()
        };
        net.resolve_waterfalls_and_rapids(&dom, &IceGeography::default(), &asked, 31)
            .unwrap();
        net.reach_forms(&dom, &asked, 0, None).unwrap();

        let held = net.cascades.all().unwrap();
        let fall = held
            .iter()
            .filter(|s| {
                s.kind == "waterfall" && matches!(s.domain.role, CascadeRole::Plunge { .. })
            })
            .min_by(|a, b| {
                (a.locus_point()[0] - 800.)
                    .abs()
                    .total_cmp(&(b.locus_point()[0] - 800.).abs())
            })
            .expect("authored waterfall present");
        let at = fall.locus_point();
        assert!((at[0] - 800.).abs() <= 60. && at[1].abs() < 1.);
        assert!(fall.articulated);
        assert!(fall.domain.role.assembly().is_some());
        assert!(fall.roles.body.is_some());
        assert!(
            matches!(
                fall.geometry,
                Geometry::LineString { .. } | Geometry::MultiLineString { .. }
            ),
            "articulated waterfall publishes a transverse crest line rather than a bare point"
        );

        let test_terrain = |bounds: Bounds, spacing: f64| {
            let cover = rectangle(Bounds(-2_000., -2_000., 4_000., 2_000.));
            let land = std::sync::Arc::new(crate::continents::Continents {
                land: vec![std::sync::Arc::new(crate::continents::Landmass {
                    id: Id::from_name("creek-land"),
                    origin: crate::continents::LandOrigin::Continental,
                    geometry: cover.clone(),
                    pinned: false,
                    reaches: Vec::new(),
                })],
                ..Default::default()
            });
            let structure = std::sync::Arc::new(crate::structure::Structure {
                provinces: vec![std::sync::Arc::new(crate::structure::Province {
                    pinned: false,
                    id: Id::from_name("creek-prov"),
                    parent: Id::NIL,
                    geometry: cover,
                    center: [800., 0.],
                    crust: atlas_materials::Crust::Shield,
                    bearing: 0.,
                    length: 6_000.,
                    corridors: crate::spatial::Graph::default(),
                })],
                belts: vec![],
            });
            Terrain {
                earthworks: vec![],
                belt_width: None,
                wavelength: 20_000.,
                sampling_metres: Some(spacing),
                adaptive_multiplier: Some(1),
                geography: None,
                constructed: true,
                local: false,
                frame: bounds,
                footprint: None,
                seed: 31,
                roughness: 0.05,
                continents: land,
                structure,
                forms: std::sync::Arc::new(crate::landforms::Landforms::default()),
                anchors: vec![],
                grades: vec![],
                parent: None,
                baked_parent: None,
            }
        };

        // Verify actual terrain surface drop across the articulated brink via Terrain::evaluator,
        // and verify baking into a Ground child map does NOT double-carve (`2x` drop).
        let mut city_terrain = test_terrain(frame, 24.);
        let base_ev = city_terrain.evaluator(&k).unwrap();
        let up_pt = [at[0] - 28., 0.];
        let dn_pt = [at[0] + 44., 0.];
        let uncarved_drop = base_ev.height(up_pt, 0.).unwrap() - base_ev.height(dn_pt, 0.).unwrap();
        city_terrain
            .earthworks
            .push(crate::elevation::SurfaceChange::Displacement(
                net.amendments.clone().into(),
            ));
        let city_ev = city_terrain.evaluator(&k).unwrap();
        let city_drop = city_ev.height(up_pt, 0.).unwrap() - city_ev.height(dn_pt, 0.).unwrap();
        assert!(
            city_drop > uncarved_drop + 8.0,
            "articulated waterfall scarp must deepen brink drop in Terrain::evaluator: carved={city_drop:.1}m vs uncarved={uncarved_drop:.1}m"
        );

        // Simulate asymmetrically cropped child Ground map (`[650, 1050]`, spacing 4 m) capturing `net`.
        let child_frame = Bounds(650., -200., 1_050., 200.);
        let child_dom = ground(&k, (child_frame, 4., Detail::Metric), bed, Rock::Sandstone);
        let mut child_net = WaterNetwork::default();
        child_net.capture(&child_dom, &net).unwrap();
        child_net
            .resolve_waterfalls_and_rapids(&child_dom, &IceGeography::default(), &asked, 31)
            .unwrap();
        let child_fall = child_net
            .cascades
            .get(fall.place_id)
            .unwrap()
            .expect("inherited waterfall preserved");
        assert!(child_fall.articulated);
        let parent_fall_works = net
            .amendments
            .iter()
            .filter(|a| a.cause == fall.place_id)
            .count();
        assert!(parent_fall_works > 0);
        assert_eq!(
            child_net
                .amendments
                .iter()
                .filter(|a| a.cause == fall.place_id)
                .count(),
            parent_fall_works,
            "child Ground map inherits parent scarp vector amendments without emitting a second copy"
        );
        let baked = city_terrain
            .bake_for_child(
                &k,
                child_frame,
                None,
                &crate::landforms::Landforms::default(),
                true,
            )
            .unwrap();
        let mut ground_terrain = test_terrain(child_frame, 4.);
        ground_terrain.local = true;
        ground_terrain.baked_parent = Some(std::sync::Arc::new(baked));
        ground_terrain
            .earthworks
            .push(crate::elevation::SurfaceChange::Displacement(
                child_net.amendments.clone().into(),
            ));
        let ground_ev = ground_terrain.evaluator(&k).unwrap();
        let ground_drop =
            ground_ev.height(up_pt, 0.).unwrap() - ground_ev.height(dn_pt, 0.).unwrap();
        assert!(
            (ground_drop - city_drop).abs() < 4.5,
            "child Ground map must preserve parent scarp drop without 2x double-carving: ground={ground_drop:.1}m vs city={city_drop:.1}m"
        );

        // Spray is read through Presences and drifts further downstream than upstream.
        let seen = crate::resolution::Presences::gather([net
            .cascades
            .presences(FamilyKey::Cascades)
            .unwrap()]);
        let spray = fall.roles.effects.first().expect("a plunge throws spray");
        assert!(spray.footprint.is_some());
        let reach = spray.reach_m;
        let from = |along: f64| {
            seen.strongest(&k, EffectMedium::Spray, [at[0] + along, 0.])
                .unwrap()
                .filter(|(source, _)| *source == fall.place_id)
        };
        assert!(from(0.6 * reach).is_some());
        assert!(from(-0.6 * reach).is_none());
    }
}
