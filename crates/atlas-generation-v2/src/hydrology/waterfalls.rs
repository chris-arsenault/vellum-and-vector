//! Waterfalls, cataracts and rapids: the cascades family of [`crate::resolution`].
//!
//! A river that descends faster than its bed would carry at grade holds the excess as a budget
//! over the steep stretch ([`Cascades::openings`]). At world scale that is all a map knows: the
//! slope is steep. The library draws the stretch's members from the budget and establishes those
//! a map can show, so a great fall can stand on the world map while its lesser neighbours wait
//! for a regional one. What a member becomes — a single plunge, a stepped cataract, a run of
//! rapids — is a weighed draw on the rock and the river at its site ([`CASCADE_FORMS`]), times
//! the four catalogues that shape a plunge (`BRINK_PLANFORMS × FLOW_SPLITS × INCISION_MODES ×
//! TOE_RESPONSES`). Nothing here scans the bed for a fall that is already there: the bed is cut
//! to make the drop where the fall was placed.
use super::*;
use crate::{
    detail::DetailTrigger,
    forming::{corridor, halo, Edge},
    resolution::{
        corridor_locus_modulations, decompose_course_stretch, draw_weighed, project_onto_line,
        realize_corridor_locus, resolve, sample_line_fraction, scan_corridor_regimes,
        shape_modulated_corridor, slice_line_fraction, Authority, Body, CarrierAnchor,
        CorridorLocusSpec, CorridorModulation, CorridorRegimeSpec, CourseStationSample,
        CourseStretch, DeformOp, Effect, EffectMedium, Family, FamilyKey, LocusAssembly, Member,
        Opening, PlanformOp, Population, Record, Salience, Search, SemanticRelation, Site,
        SiteContext, Sizes, SplitOp, StretchDecomposeSpec, Subject, SubjectMeta, ToeOp,
    },
    scale::ScaleContext,
    spatial::intersects,
    store::geometry_bounds,
};
use atlas_catalogue::{
    id_of, Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Span, Weighed,
};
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
// 2. The forms a member of a steep stretch takes
// ---------------------------------------------------------------------------

/// The form in which a river spends a share of a steep stretch's descent.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum CascadeForm {
    Waterfall,
    Cataract,
    Rapids,
}

/// One form of [`CASCADE_FORMS`]: what the library and the map need to know of it, so no code
/// asks which form a feature is.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CascadeFormFacts {
    #[serde(flatten)]
    pub entry: Entry<CascadeForm>,
    /// The kind its features are published as.
    pub kind: &'static str,
    /// Whether one stands as a place of its own rather than as texture of its river.
    pub landmark: bool,
    /// Whether it falls in one plunge, shaped by the brink, split, incision and toe catalogues.
    pub plunges: bool,
    /// How far it runs along the river in channel widths, before what its drop adds.
    pub run_widths: f64,
    /// How many metres it runs along the river for each metre it drops.
    pub run_per_drop: f64,
    /// Its renown as a share of a single plunge's of the same drop.
    pub renown_share: f64,
    /// Whether it breaks into ledges that are falls in their own right.
    pub stepped: bool,
    /// The spray it throws as a share of a single plunge's of the same drop.
    pub spray_share: f64,
}

impl CascadeForm {
    pub const ALL: [Self; 3] = [Self::Waterfall, Self::Cataract, Self::Rapids];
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
impl CatalogueItem for CascadeFormFacts {
    type Key = CascadeForm;
    fn entry(&self) -> &Entry<CascadeForm> {
        &self.entry
    }
}
impl Weighed<SiteContext> for CascadeFormFacts {
    fn weight(&self, ctx: &SiteContext) -> f64 {
        // How tall the drop stands against the river's width, from nought (a broad low sill)
        // toward one (a ribbon off a cliff).
        let tall = ctx.aspect_relief_over_width / (1. + ctx.aspect_relief_over_width);
        // A powerful river grinds a tall drop back into a gorge of ledges; only a slight stream
        // leaves a great height standing as one plunge.
        let ground_down = ctx.flux_power * tall;
        match self.entry.key {
            CascadeForm::Waterfall => {
                ctx.hardness
                    * (0.35
                        + 1.40 * ctx.undercutting
                        + 0.90 * ctx.massive_cliff
                        + 0.80 * ctx.glaciation)
                    * (0.40 + tall)
                    * (1. - 0.8 * ground_down)
            }
            CascadeForm::Cataract => {
                (0.25 + ctx.hardness)
                    * (0.30 + 1.20 * ctx.bedding + 0.90 * ctx.jointing)
                    * (1.10 - 0.60 * tall + 1.5 * ground_down)
            }
            CascadeForm::Rapids => {
                (1.15 - ctx.hardness) * (0.60 + 0.80 * ctx.flux_power) * (1.20 - tall)
            }
        }
    }
}

pub static CASCADE_FORMS: Catalogue<CascadeFormFacts> = Catalogue {
    id: "cascadeForms",
    name: "Cascade forms",
    about: "The forms in which a river spends descent beyond grade, weighed on the rock and the river at the site.",
    items: &[
        CascadeFormFacts {
            entry: Entry::new(CascadeForm::Waterfall, "Waterfall").about(
                "One plunge over a lip of resistant rock: caprock undercut from below, a massive cliff, or the mouth of a hanging valley.",
            ),
            kind: "waterfall",
            landmark: true,
            plunges: true,
            run_widths: 0.,
            run_per_drop: 0.,
            renown_share: 1.,
            stepped: false,
            spray_share: 1.,
        },
        CascadeFormFacts {
            entry: Entry::new(CascadeForm::Cataract, "Cataract").about(
                "A broken descent over ledges of bedded or jointed rock, each ledge a fall of its own once a map can show it.",
            ),
            kind: "cataract",
            landmark: true,
            plunges: false,
            run_widths: 6.,
            run_per_drop: 8.,
            renown_share: 1.,
            stepped: true,
            spray_share: 0.6,
        },
        CascadeFormFacts {
            entry: Entry::new(CascadeForm::Rapids, "Rapids").about(
                "A long steep run of broken water over weak or loose bed, with no single lip.",
            ),
            kind: "rapids",
            landmark: false,
            plunges: false,
            run_widths: 10.,
            run_per_drop: 30.,
            renown_share: 0.2,
            stepped: false,
            spray_share: 0.,
        },
    ],
};

/// The form whose features are published as `kind`.
fn form_of(kind: &str) -> Option<&'static CascadeFormFacts> {
    CASCADE_FORMS.iter().find(|form| form.kind == kind)
}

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

/// Domain-specific physical state persisted in `WaterNetwork::cascades`. On an open steep
/// stretch `drop_m` is the descent it still holds beyond grade; on a fall it is the fall's drop.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CascadeDomain {
    pub drop_m: f64,
    pub width_m: f64,
    pub resistance: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly: Option<CascadeAssembly>,
}

// ---------------------------------------------------------------------------
// 4. The cascades family
// ---------------------------------------------------------------------------

/// The kind an open steep stretch is held as. It is never published: a map shows its members.
const STEEP_STRETCH: &str = "steep-stretch";
/// The bed slope a river of one cubic metre a second carries at grade, and how fast that slope
/// falls as the river grows: a brook of a tenth of a cubic metre runs at five in a hundred
/// without falling, a river of a hundred and forty at a quarter of one in a hundred. This is
/// the slope the ordinary river of each flow carries, so the steeper half of rivers hold some
/// descent beyond it and the steep tenth hold most of what they fall.
const GRADED_SLOPE_AT_UNIT_FLOW: f64 = 0.02;
const GRADED_SLOPE_FALLOFF: f64 = 0.4;
/// A steep river steps down about once every this many of its own widths, so the usual cascade
/// spends the descent beyond grade the river makes over that run: a few metres, with a rare
/// great fall among them.
const CASCADE_SPACING_WIDTHS: f64 = 6.;
/// The least descent beyond grade a stretch holds as a budget; less is an ordinary riffle.
const LEAST_DESCENT_M: f64 = 1.0;
/// How unequal a stretch's members are, from rock of one resistance throughout (many alike) to
/// the sharpest contrast along it (a rare great fall among many small ones).
const CONCENTRATION_BY_CONTRAST: Span = Span::new(0.15, 0.70);
/// How strongly a stretch's members bunch, from the weakest bed to the hardest: hard rock holds
/// its ledges together in flights.
const CLUSTERING_BY_HARDNESS: Span = Span::new(0.10, 0.70);
/// A fall's ground runs its river's width and this many metres more for each metre it drops:
/// its brink, its pool and the head of its gorge.
const EXTENT_PER_DROP: f64 = 2.0;
/// A fall is the notable thing of its kind this many times its own extent away for each metre it
/// drops. A two-metre step on a brook is known across its own village, a five-metre fall on
/// a stream across its town, a thirty-metre fall on a river across its country, and fifty
/// metres over a great river across the world.
const RENOWN_PER_DROP_M: f64 = 10.;
/// The share of a cataract's drop one of its ledges takes, for the size of a ledge.
const LEDGE_SHARE: f64 = 0.25;
/// How much a site is favoured for each step of rock competence the river crosses there, hard
/// above and weak below: the lip a fall hangs on.
const LIP_FAVOUR: f64 = 6.0;
/// The most readings a search takes of a course each way from its middle. Finer, and a wide
/// search on a fine map would read the bed every few metres for kilometres.
const SEARCH_READINGS: f64 = 48.;
/// Half the breadth of a cascade's ground, in channel widths and in metres for each metre of drop.
const BODY_HALF_WIDTHS: f64 = 0.68;
const BODY_HALF_PER_DROP: f64 = 0.22;
/// How far spray reaches, in channel widths and in metres for each metre of drop; the drop at
/// which a fall throws nearly all the spray it can; and the share of its reach it has upstream.
const SPRAY_REACH_WIDTHS: f64 = 4.0;
const SPRAY_REACH_PER_DROP: f64 = 6.0;
const SPRAY_FULL_DROP_M: f64 = 40.;
const SPRAY_UPSTREAM_SHARE: f64 = 0.25;

/// The bed slope a river of this flow carries at grade.
fn graded_slope(runoff_m3_s: f64) -> f64 {
    GRADED_SLOPE_AT_UNIT_FLOW
        * runoff_m3_s
            .max(f64::MIN_POSITIVE)
            .powf(-GRADED_SLOPE_FALLOFF)
}

/// The sizes of a single plunge of this drop on a river this wide.
fn cascade_sizes(drop_m: f64, width_m: f64) -> Sizes {
    let extent_m = width_m + EXTENT_PER_DROP * drop_m;
    Sizes::of_extent(extent_m).with_renown(RENOWN_PER_DROP_M * drop_m * extent_m)
}

fn point_at(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}

/// A reach a cascade can sit on.
struct Carrier<'a> {
    reach: &'a Reach,
    length_m: f64,
    bounds: Bounds,
}

/// A run of readings along a reach over which the bed descends faster than grade.
struct Stretch {
    /// The reading it starts at, which names it.
    first: usize,
    from: f64,
    to: f64,
    excess_m: f64,
    /// The rock's competence at each reading along it.
    competence: Vec<f64>,
}

/// The cascades family on one map.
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

    /// The reach an anchor is on and the fractions of it the anchor spans.
    fn carrier_of(&self, anchor: CarrierAnchor) -> Option<(&Carrier<'a>, f64, f64)> {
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

    fn reading(&self, carrier: &Carrier<'_>, pt: Point) -> Result<CourseStationSample, String> {
        sample_course_station(self.d, self.scale.finest_m, carrier.reach.width_m, pt)
    }

    /// The rock and the river about `frac` of a reach, for a drop of `drop_m` there.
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

    /// The stretch of a reach a form of this drop runs over about `frac`, for a form that runs.
    fn run_of(
        &self,
        form: &CascadeFormFacts,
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

    /// A cascade of this form and drop at `frac` of a reach.
    fn formed(
        &self,
        id: Id,
        form: &CascadeFormFacts,
        (carrier, frac, at): (&Carrier<'_>, f64, Point),
        drop_m: f64,
        resistance: f64,
    ) -> Result<Member<CascadeDomain>, String> {
        let reach = carrier.reach;
        let plunge = cascade_sizes(drop_m, reach.width_m);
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
        let mut sizes = Sizes::of_extent(extent_m).with_renown(form.renown_share * plunge.renown_m);
        if form.stepped {
            // A ledge is known as a fall of its size is, and no further than its share of the
            // run it stands in: a sheet marks the ledges once it can part them.
            let ledge = cascade_sizes(LEDGE_SHARE * drop_m, reach.width_m);
            sizes = sizes.with_parts(ledge.renown_m.min(LEDGE_SHARE * extent_m));
        }
        let assembly = if form.plunges {
            let ctx = self.context(carrier, frac, drop_m)?;
            Some(CascadeAssembly::compose(self.seed, id, &ctx))
        } else {
            None
        };
        Ok(Member {
            kind: form.kind.into(),
            at,
            geometry,
            anchor,
            stretch,
            sizes,
            salience: if form.landmark {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            domain: CascadeDomain {
                drop_m,
                width_m: reach.width_m,
                resistance,
                assembly,
            },
        })
    }

    /// The population a steep stretch opens, if it holds descent enough.
    fn opened(&self, carrier: &Carrier<'_>, stretch: Stretch) -> Option<Opening<CascadeDomain>> {
        if stretch.excess_m < LEAST_DESCENT_M {
            return None;
        }
        let reach = carrier.reach;
        let support = slice_line_fraction(&reach.geometry, stretch.from, stretch.to)?;
        let readings = stretch.competence.len().max(1) as f64;
        let mean = stretch.competence.iter().sum::<f64>() / readings;
        let hardest = stretch.competence.iter().copied().fold(0., f64::max);
        let weakest = stretch.competence.iter().copied().fold(1., f64::min);
        let mut name = *b"steep stretch\0\0\0\0\0\0\0\0";
        name[13..].copy_from_slice(&(stretch.first as u64).to_le_bytes());
        Some(Opening {
            id: Id::v5(reach.id, &name),
            kind: STEEP_STRETCH.into(),
            // A member looks for its site as far as this map reads the river, since the
            // stretch itself is known no more closely than that.
            population: Population::new(
                support,
                stretch.excess_m,
                CASCADE_SPACING_WIDTHS * reach.width_m,
            )
            .searching(self.scale.spacing_m)
            .with_character(
                CONCENTRATION_BY_CONTRAST.at((hardest - weakest).clamp(0., 1.)),
                CLUSTERING_BY_HARDNESS.at(mean.clamp(0., 1.)),
            ),
            anchor: CarrierAnchor::course_stretch(reach.id, stretch.from, stretch.to),
            domain: CascadeDomain {
                drop_m: stretch.excess_m,
                width_m: reach.width_m,
                resistance: mean,
                assembly: None,
            },
        })
    }

    /// The falls an author asked for, each on the perennial reach nearest where it was asked.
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
            // The same request names the same fall on every map that holds it.
            let mut name = [0u8; 16];
            name[..8].copy_from_slice(&near[0].to_le_bytes());
            name[8..].copy_from_slice(&near[1].to_le_bytes());
            let id = Id::v5(Id::from_name("authored waterfall"), &name);
            let member = self.formed(
                id,
                CascadeForm::Waterfall.item(),
                (carrier, frac, at),
                AUTHORED_DROP_M,
                AUTHORED_RESISTANCE,
            )?;
            out.push(
                Subject::new(id, member.kind, member.geometry, member.domain)
                    .with_anchor(member.anchor)
                    .with_slack(tolerance_m)
                    .with_sizes(member.sizes)
                    .with_authority(Authority::Required),
            );
        }
        Ok(out)
    }
}

/// The drop and the rock an authored fall is given where its author named neither.
const AUTHORED_DROP_M: f64 = 16.;
const AUTHORED_RESISTANCE: f64 = 0.75;
/// Rock resistance at or above which a cataract's walls stand as a gorge beside its run.
const GORGE_HOLDING_RESISTANCE: f64 = 0.34;

impl Family for Cascades<'_, '_> {
    type Domain = CascadeDomain;
    const KEY: FamilyKey = FamilyKey::Cascades;

    /// Steep stretches: runs of a perennial reach, read once every map spacing, over which the
    /// bed descends faster than a river of that flow carries at grade. The excess is the budget.
    fn openings(&self, scale: ScaleContext) -> Result<Vec<Opening<CascadeDomain>>, String> {
        let mut found = Vec::new();
        for carrier in &self.carriers {
            let reach = carrier.reach;
            let reading_m = scale.spacing_m.max(reach.width_m);
            let count = ((carrier.length_m / reading_m).ceil() as usize).max(1);
            let graded = graded_slope(reach.runoff_m3_s);
            let mut readings = Vec::with_capacity(count + 1);
            for n in 0..=count {
                let frac = n as f64 / count as f64;
                let Some((pt, _)) = sample_line_fraction(&reach.geometry, frac) else {
                    break;
                };
                readings.push((frac, self.reading(carrier, pt)?));
            }
            let mut run: Option<Stretch> = None;
            for (n, pair) in readings.windows(2).enumerate() {
                let ((from, upper), (to, lower)) = (pair[0], pair[1]);
                let excess_m =
                    (upper.value - lower.value) - graded * (to - from) * carrier.length_m;
                if excess_m > 0. {
                    let stretch = run.get_or_insert_with(|| Stretch {
                        first: n,
                        from,
                        to,
                        excess_m: 0.,
                        competence: vec![upper.modifier],
                    });
                    stretch.to = to;
                    stretch.excess_m += excess_m;
                    stretch.competence.push(lower.modifier);
                } else if let Some(stretch) = run.take() {
                    found.extend(self.opened(carrier, stretch));
                }
            }
            if let Some(stretch) = run.take() {
                found.extend(self.opened(carrier, stretch));
            }
        }
        Ok(found)
    }

    fn sizes(&self, population: &Subject<CascadeDomain>, magnitude: f64) -> Sizes {
        cascade_sizes(magnitude, population.domain.width_m)
    }

    /// Readings along every reach in the search. Each is a place a cascade can be built; one
    /// where the river crosses from hard rock to weak is favoured, and one on a river unlike the
    /// feature's own in size is not.
    fn sites(&self, search: &Search<'_, CascadeDomain>) -> Result<Vec<Site>, String> {
        let held = search.individual.or(search.population);
        let own = held
            .and_then(|s| self.carrier_of(s.anchor))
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

    fn member(
        &self,
        id: Id,
        _: &Subject<CascadeDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Member<CascadeDomain>, String> {
        let (carrier, frac, _) = self
            .carrier_of(site.anchor)
            .ok_or("A cascade's site is on no reach of this map")?;
        let ctx = self.context(carrier, frac, magnitude)?;
        let form = draw_weighed(&CASCADE_FORMS, self.seed, "cascade.form", id, &ctx)
            .unwrap_or(CascadeForm::Rapids.item());
        let resistance = self.reading(carrier, site.point)?.modifier;
        self.formed(id, form, (carrier, frac, site.point), magnitude, resistance)
    }

    fn reseat(&self, individual: &mut Subject<CascadeDomain>, site: &Site) -> Result<(), String> {
        let (Some(form), Some((carrier, frac, _))) =
            (form_of(&individual.kind), self.carrier_of(site.anchor))
        else {
            return Ok(());
        };
        let reach = carrier.reach;
        let drop_m = individual.domain.drop_m;
        individual.domain.width_m = reach.width_m;
        match self.run_of(form, carrier, frac, drop_m) {
            Some((from, to, line)) => {
                individual.anchor = CarrierAnchor::course_stretch(reach.id, from, to);
                individual.roles.stretch = Some(CourseStretch {
                    course_id: reach.id,
                    geometry: line.clone(),
                    drop_m,
                    width_m: reach.width_m,
                });
                individual.geometry = line;
            }
            None => individual.geometry = point_at(site.point),
        }
        Ok(())
    }

    /// The ground a cascade covers: its run along the river, or for a plunge the reach from its
    /// brink to the foot of its pool, as broad as the channel and broader for a taller drop.
    fn body(&self, individual: &Subject<CascadeDomain>) -> Result<Option<Body>, String> {
        let Some((carrier, from, to)) = self.carrier_of(individual.anchor) else {
            return Ok(None);
        };
        let to = if to > from {
            to
        } else {
            (from + individual.sizes.extent_m / carrier.length_m).min(1.)
        };
        let Some(axis) = slice_line_fraction(&carrier.reach.geometry, from, to)
            .filter(|line| matches!(line, Geometry::LineString { .. }))
        else {
            return Ok(None);
        };
        let half_m = BODY_HALF_WIDTHS * carrier.reach.width_m
            + BODY_HALF_PER_DROP * individual.domain.drop_m;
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
            .map(|ground| Body::new(ground, individual.sizes.extent_m)))
    }

    /// A cataract's ledges, read from the fine bed along its run; each is a fall of its own.
    fn parts(&self, whole: &Subject<CascadeDomain>) -> Result<Vec<Member<CascadeDomain>>, String> {
        let Some((carrier, from, to)) = self.carrier_of(whole.anchor) else {
            return Ok(Vec::new());
        };
        let steps = decompose_course_stretch(
            &StretchDecomposeSpec {
                seed: self.seed,
                whole_id: whole.place_id,
                course: &carrier.reach.geometry,
                course_len_m: carrier.length_m,
                start_frac: from,
                end_frac: to,
                total_drop_m: whole.domain.drop_m,
                finest_m: self.scale.finest_m,
            },
            &|pt, _| self.reading(carrier, pt),
        )?;
        let mut ledges = Vec::with_capacity(steps.len());
        for (n, step) in steps.into_iter().enumerate() {
            let draws_as = Id::v5(whole.place_id, &(n as u64).to_le_bytes());
            let mut ledge = self.formed(
                draws_as,
                CascadeForm::Waterfall.item(),
                (carrier, step.frac, step.point),
                step.drop_m,
                whole.domain.resistance,
            )?;
            ledge.salience = Salience::Subordinate;
            ledges.push(ledge);
        }
        Ok(ledges)
    }

    fn effects(&self, individual: &Subject<CascadeDomain>) -> Result<Vec<Effect>, String> {
        let Some(form) = form_of(&individual.kind).filter(|form| form.spray_share > 0.) else {
            return Ok(Vec::new());
        };
        let drop_m = individual.domain.drop_m;
        Ok(vec![Effect::new(
            EffectMedium::Spray,
            individual.locus_point(),
            SPRAY_REACH_WIDTHS * individual.domain.width_m + SPRAY_REACH_PER_DROP * drop_m,
            form.spray_share * (1. - (-drop_m / SPRAY_FULL_DROP_M).exp()),
        )])
    }

    /// Spray drifts down the gorge: its ground reaches far below the fall and a little above.
    fn outline(
        &self,
        individual: &Subject<CascadeDomain>,
        effect: &Effect,
    ) -> Result<Option<Geometry>, String> {
        let down = self
            .carrier_of(individual.anchor)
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

    fn cost(&self, individual: &Subject<CascadeDomain>) -> f64 {
        individual.domain.drop_m
    }
}

// ---------------------------------------------------------------------------
// 5. Publication and ground
// ---------------------------------------------------------------------------

impl WaterNetwork {
    /// Resolve the cascades this map holds and cut their ground: carry what coarser maps held,
    /// let the library place what this map can show, then publish each fall, cataract and run of
    /// rapids and shape the bed of every one whose river has a channel surface here.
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

        let scale = d.scale_context();
        let parent = (!self.cascades.is_empty()).then(|| self.cascades.clone());
        let resolved = {
            let family = Cascades::new((d, ice, c), seed, scale, &self.reaches)?;
            let known = family.authored()?;
            resolve(&family, d.kernel, scale, parent.as_ref(), known)?
        };
        self.cascades = resolved.set;
        self.modulate_metric_corridors(d, seed, scale, &resolved.records)?;
        self.emit_cascades(d, c, seed, scale, &resolved.records)
    }

    fn modulate_metric_corridors(
        &mut self,
        d: &Domain<'_>,
        seed: u64,
        scale: ScaleContext,
        records: &[Record<CascadeDomain>],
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

    fn emit_cascades(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        seed: u64,
        scale: ScaleContext,
        records: &[Record<CascadeDomain>],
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
        for r in self.reaches.iter().filter(|r| r.metric) {
            if let Ok(vp) = super::water_forms::metric_valley_profile(d, c, r) {
                base_incision_by_reach.insert(r.id, vp.incision_depth_m);
            }
        }

        let mut cascade_features: Vec<HydroFeature> = Vec::new();
        let mut gorge_features: Vec<HydroFeature> = Vec::new();

        for rec in records {
            let subj = &rec.subject;
            // An open steep stretch is not a feature of the map: its members are.
            let Some(form) = form_of(&subj.kind) else {
                continue;
            };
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
                (d, c, seed, scale),
                (subj, form),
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

            if !is_part && form.landmark {
                self.detail_triggers.push(DetailTrigger::disc(
                    subj.locus_point(),
                    (reach.width_m * 3.5 + 120.).max(scale.finest_m * 1.5),
                ));
            }
        }

        self.landforms.extend(cascade_features);
        self.landforms.extend(gorge_features);
        Ok(())
    }

    fn realize_cascade_subject(
        &mut self,
        (d, c, seed, scale): (&Domain<'_>, &WaterControls, u64, ScaleContext),
        (subj, form): (&Subject<CascadeDomain>, &CascadeFormFacts),
        reach: &Reach,
        (reach_len_m, base_incision_m, is_part): (f64, f64, bool),
        channel_surface: Option<&Geometry>,
    ) -> Result<(Geometry, Option<HydroFeature>), String> {
        // The bed is cut wherever the cascade's river has a channel surface on this map.
        let cuts_bed = reach.metric;
        if form.plunges {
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
                finest_m: scale.finest_m,
                shape_corridor: cuts_bed,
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
                        scale,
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
        if form.stepped {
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
                if cuts_bed {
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
                if subj.domain.resistance >= GORGE_HOLDING_RESISTANCE
                    && scale.resolves_extent(span_m)
                {
                    gorge = build_gorge_feature(
                        d,
                        seed,
                        scale,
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
    finest_m: f64,
    reach: &Reach,
    (reach_len_m, frac, drop_m): (f64, f64, f64),
) -> Result<SiteContext, String> {
    let look_m = (1.25 * reach.width_m).max(0.7 * finest_m);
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
    // A fall's gorge is the same gorge on every map that draws it.
    let gorge_id = Id::v5(cascade_place_id, b"gorge");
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
        assert_eq!(atlas_catalogue::check_closed::<CascadeForm>(), Ok(()));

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
                // Resistant quartzite rib at x in [520, 680] crossing weak shale plains, with a
                // gentle uniform 0.6% river grade (no waterfall knickpoint).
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

    /// A map of `bounds` read every `spacing` metres, over ground of one rock whose height is
    /// `height`.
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

    /// A square sheet this far across.
    fn sheet(across_m: f64) -> ScaleContext {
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

    /// Each fall is named on sheets up to the one its renown reaches across, and on no broader
    /// one: the sizes a cartographer would mark at each scale.
    #[test]
    fn a_sheet_names_the_falls_known_across_a_good_part_of_it() {
        // Drop, river width, the broadest sheet that names it, the next sheet, which does not.
        let ladder = [
            (2., 3., VILLAGE_M, TOWN_M),
            (5., 5., TOWN_M, PROVINCE_M),
            (12., 7., PROVINCE_M, COUNTRY_M),
            (30., 25., COUNTRY_M, WORLD_M),
        ];
        for (drop_m, width_m, named_on, not_on) in ladder {
            let renown_m = cascade_sizes(drop_m, width_m).renown_m;
            assert!(
                sheet(named_on).notes_renown(renown_m),
                "a {drop_m} m fall on a {width_m} m river is known {renown_m:.0} m off, too \
                 little for a sheet {named_on} m across"
            );
            assert!(
                !sheet(not_on).notes_renown(renown_m),
                "a {drop_m} m fall on a {width_m} m river is known {renown_m:.0} m off, enough \
                 for a sheet {not_on} m across"
            );
        }
        assert!(
            sheet(WORLD_M).notes_renown(cascade_sizes(50., 100.).renown_m),
            "fifty metres over a great river is on the map of the world"
        );
    }

    /// The ordinary river of each map scale runs near grade and holds little descent to spend;
    /// the steep tenth holds a budget. Each row is the flow of the median river a kept map of
    /// that scale carries, with the median gradient and the gradient of the steep tenth.
    #[test]
    fn the_steep_rivers_of_every_map_scale_hold_descent_and_the_ordinary_river_little() {
        // Flow in cubic metres a second, median gradient, gradient of the steep tenth.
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

    /// The usual step of a river is not a feature of a map of that river's own scale. The widths
    /// and gradients are the median and the steep tenth of the rivers each kept map carries.
    #[test]
    fn the_usual_step_of_a_river_is_not_named_on_a_sheet_of_its_own_scale() {
        // Sheet, river width, river gradient.
        let rivers = [
            (WORLD_M, 31., 0.0018),
            (WORLD_M, 66., 0.0064),
            (COUNTRY_M, 12., 0.0070),
            (COUNTRY_M, 26., 0.0218),
            (PROVINCE_M, 3.2, 0.0188),
            (PROVINCE_M, 7.1, 0.0671),
            (TOWN_M, 1.1, 0.0358),
            (TOWN_M, 2.5, 0.0694),
        ];
        for (across_m, width_m, gradient) in rivers {
            let step_m = gradient * CASCADE_SPACING_WIDTHS * width_m;
            let renown_m = cascade_sizes(step_m, width_m).renown_m;
            assert!(
                !sheet(across_m).notes_renown(renown_m),
                "a {step_m:.1} m step on a {width_m} m river is named on a sheet {across_m} m across"
            );
        }
    }

    #[test]
    fn a_steep_river_holds_a_descent_budget_that_finer_maps_spend_on_several_cascades() {
        let k = NativeGeos::new(0.01).unwrap();
        let river = Id::from_name("long-descent");
        // Sixty kilometres falling evenly at 1.5%: no break anywhere in the bed to find.
        let bed = |pt: Point| 1_000. - 0.015 * pt[0] + 0.3 * pt[1].abs();
        let reach = || test_reach(river, vec![[0., 0.], [60_000., 0.]], 30., false);
        let resolved = |frame: Bounds, spacing: f64, parent: Option<&WaterNetwork>| {
            let dom = ground(&k, (frame, spacing, Detail::Region), bed, Rock::Sandstone);
            let mut net = WaterNetwork {
                reaches: vec![reach()],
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
        let falls_of = |net: &WaterNetwork| -> Vec<Subject<CascadeDomain>> {
            net.cascades
                .all()
                .unwrap()
                .into_iter()
                .filter(|s| !s.is_open())
                .collect()
        };

        // On the sheet of the country the river crosses it is only steep.
        let country = resolved(
            Bounds(-370_000., -400_000., 430_000., 400_000.),
            4_000.,
            None,
        );
        let held = country.cascades.all().unwrap();
        let stretch = held
            .iter()
            .find(|s| s.is_open())
            .expect("the steep river is held as an open stretch");
        let budget = stretch.roles.population.as_ref().unwrap().budget;
        let graded = graded_slope(140.) * 60_000.;
        assert!(
            (budget - (900. - graded)).abs() < 0.2 * budget,
            "the stretch holds {budget:.0} m of the {:.0} m the river falls beyond grade",
            900. - graded
        );
        assert!(
            !country.landforms.iter().any(|f| f.kind == STEEP_STRETCH),
            "a steep stretch is not a feature of the map"
        );
        assert!(
            falls_of(&country).is_empty() && cascades_of(&country).is_empty(),
            "a river that is only steep carries no fall on the sheet of its country"
        );

        // The sheet of the river's own district inherits the stretch and spends its descent.
        let district = resolved(Bounds(0., -30_000., 60_000., 30_000.), 300., Some(&country));
        let district_falls = falls_of(&district);
        assert!(
            district_falls.len() >= 2,
            "one river holds several cascades on the sheet of its district: {}",
            district_falls.len()
        );
        assert_eq!(cascades_of(&district).len(), district_falls.len());
        let district_held = district.cascades.all().unwrap();
        assert_eq!(district_held.iter().filter(|s| s.is_open()).count(), 1);
        let greatest = district_falls
            .iter()
            .map(|s| s.domain.drop_m)
            .fold(0., f64::max);
        assert!(
            greatest < 0.25 * budget,
            "no one cascade takes the river's descent: {greatest:.0} m of {budget:.0} m"
        );

        // The sheet of a town on the river keeps the district's cascades and adds lesser ones,
        // and still marks only those that stand apart on it, not every step of the river.
        let town_frame = Bounds(20_000., -10_000., 40_000., 10_000.);
        let town = resolved(town_frame, 100., Some(&district));
        let in_town = |falls: &[Subject<CascadeDomain>]| -> Vec<Subject<CascadeDomain>> {
            falls
                .iter()
                .filter(|s| crate::spatial::contains(town_frame, s.locus_point()))
                .cloned()
                .collect()
        };
        let before = in_town(&district_falls);
        let after = in_town(&falls_of(&town));
        assert!(
            after.len() > before.len(),
            "the town's sheet holds {} cascades against {} there on the district's",
            after.len(),
            before.len()
        );
        let steps = 20_000. / (CASCADE_SPACING_WIDTHS * 30.);
        assert!(
            (after.len() as f64) < 0.7 * steps,
            "the town's sheet marks {} of the river's {steps:.0} steps across it",
            after.len()
        );
        assert!(
            !falls_of(&town).iter().any(|s| s
                .relations
                .iter()
                .any(|r| matches!(r, SemanticRelation::PartOf { .. }))),
            "a cataract's ledges are not marked on a sheet too broad to part them"
        );
        let spent: f64 = falls_of(&town).iter().map(|s| s.domain.drop_m).sum();
        assert!(
            spent <= budget + 1e-6,
            "cascades drop {spent:.0} m of {budget:.0} m"
        );
        for was in &before {
            let is = after
                .iter()
                .find(|s| s.place_id == was.place_id)
                .expect("a cascade the district's sheet placed is still there");
            let moved = (is.locus_point()[0] - was.locus_point()[0]).abs();
            assert!(moved <= was.slack_m(), "moved {moved:.0} m");
            assert_eq!(is.kind, was.kind);
            assert_eq!(is.domain.drop_m, was.domain.drop_m);
        }
    }

    #[test]
    fn the_rock_at_a_site_decides_whether_descent_is_spent_in_a_plunge_or_a_run() {
        let share = |ctx: &SiteContext, form: CascadeForm| {
            CASCADE_FORMS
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
            share(&caprock, CascadeForm::Waterfall) > 2. * share(&weak, CascadeForm::Waterfall)
        );
        assert!(share(&weak, CascadeForm::Rapids) > share(&caprock, CascadeForm::Rapids));
        assert!(share(&weak, CascadeForm::Rapids) > share(&weak, CascadeForm::Waterfall));
    }

    #[test]
    fn a_fall_on_a_metric_river_is_built_where_it_was_placed_with_ground_and_drifting_spray() {
        let k = NativeGeos::new(0.01).unwrap();
        let creek = Id::from_name("granite-creek");
        // An even 5% bed: steep throughout, with no cliff in the terrain for a scan to find.
        let bed = |pt: Point| 320. - 0.05 * pt[0] + 0.3 * pt[1].abs();
        let frame = Bounds(0., -400., 1_600., 400.);
        let dom = ground(&k, (frame, 24., Detail::Metric), bed, Rock::Granite);
        let asked = WaterControls {
            requirements: vec![WaterRequirement::Waterfall {
                near: [800., 0.],
                tolerance_m: 60.,
            }],
            ..Default::default()
        };
        let mut net = WaterNetwork {
            reaches: vec![test_reach(creek, vec![[0., 0.], [1_600., 0.]], 26., true)],
            ..Default::default()
        };
        net.reach_forms(&dom, &asked, 0, None).unwrap();
        let cut_before = net.amendments.len();
        net.resolve_waterfalls_and_rapids(&dom, &IceGeography::default(), &asked, 31)
            .unwrap();

        let held = net.cascades.all().unwrap();
        let fall = held
            .iter()
            .filter(|s| s.kind == "waterfall")
            .min_by(|a, b| {
                (a.locus_point()[0] - 800.)
                    .abs()
                    .total_cmp(&(b.locus_point()[0] - 800.).abs())
            })
            .expect("the fall an author asked for stands on the creek");
        let at = fall.locus_point();
        assert!((at[0] - 800.).abs() <= 60. && at[1].abs() < 1.);
        assert!(fall.domain.assembly.is_some());
        assert!(
            fall.roles.body.is_some(),
            "a metric map draws the fall's ground"
        );
        assert!(
            net.amendments.len() > cut_before,
            "the bed is cut to make the drop where the fall was placed"
        );
        assert!(
            held.iter().filter(|s| !s.is_open()).count() >= 2,
            "the creek's own descent adds cascades beside the one asked for"
        );

        // Spray is read through the shared lookup, and drifts further down the gorge than up it.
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
