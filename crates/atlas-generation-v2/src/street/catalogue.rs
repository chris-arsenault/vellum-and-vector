//! Declarative street-layout catalogues: street hierarchy tiers, physical grade/crossing
//! bounds, coupled street-plan styles, holding uses, trades, premises and services, with
//! the weights each is drawn by.
//!
//! Keeps facts separated from routing and geometry logic in `street/network.rs` and
//! `street/access.rs`. Never branches on district type IDs — responds strictly to
//! existing civic order, posture, social character, district traits, practised magic craft,
//! continuous demand, terrain, water, wind, and settlement scale.

use super::{
    Building, Form, Holding, HoldingControls, HoldingUse, Neighborhood, Occupation, Point,
    PremisesControls, ServiceControls, ServiceKind, StreetControls, StreetGround, StreetKind,
};
use crate::{
    chance::Chance,
    civilization::{LandUse, Trade},
    crafts::Craft,
    urban::{CivicOrder, DistrictTrait, SocialCharacter, SocialGrain, SocialParcels},
};
use atlas_catalogue::{
    added, level, scaled, Added, Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs,
    Level, Scaled, Weighed,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, f64::consts::FRAC_PI_4};

/// Maximum stream width (m) crossed by an unbridged ford.
pub const FORD_MAX_WIDTH_M: f64 = 4.0;
/// Maximum clear river span (m) bridged by local street-scale crossings.
pub const BRIDGE_MAX_SPAN_M: f64 = 36.0;
/// Maximum vertical cut/fill earthwork (m) accepted for bounded local road grading.
pub const MAX_GRADE_CUT_M: f64 = 3.5;
/// Slope grade above which an alley/lane transitions to stepped pedestrian stairs.
pub const STAIRS_GRADE: f64 = 0.17;
/// Maximum pedestrian stair grade accepted on hillside alleys.
pub const MAX_STAIRS_GRADE: f64 = 0.36;
/// Minimum local edge length (m) retained after intersection planarization.
pub const MIN_LINK_LENGTH_M: f64 = 6.0;
/// Collar padding (m) outside a district polygon used to connect cross-border approaches
/// so district boundaries never behave as walls.
pub const DISTRICT_COLLAR_M: f64 = 180.0;
/// Maximum organic standalone core radius (m) below the city/district threshold.
pub const STANDALONE_MAX_RADIUS_M: f64 = 560.0;
/// Minimum organic standalone core radius (m) for tiny hamlets.
pub const STANDALONE_MIN_RADIUS_M: f64 = 95.0;

/// Ties an enum key to its catalogue and item, for keys whose ordinal is their position.
macro_rules! closed_catalogue {
    ($key:ty, $item:ty, $catalogue:expr) => {
        impl CatalogueItem for $item {
            type Key = $key;
            fn entry(&self) -> &Entry<$key> {
                &self.entry
            }
        }
        impl CatalogueKey for $key {
            type Item = $item;
            fn catalogue() -> &'static Catalogue<$item> {
                &$catalogue
            }
        }
        impl Closed for $key {
            const KEYS: &'static [Self] = &Self::ALL;
            fn ordinal(self) -> usize {
                self as usize
            }
        }
    };
}

// ---------------------------------------------------------------------------
// Street tiers
// ---------------------------------------------------------------------------

/// One tier of the metric street hierarchy in [`STREET_TIERS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreetTierFacts {
    #[serde(flatten)]
    pub entry: Entry<StreetKind>,
    /// Published feature kind on the `"roads"` layer.
    pub feature_kind: &'static str,
    /// Multiplier applied to `StreetControls::width_m`.
    pub width_share: f64,
    /// Maximum sustained longitudinal grade for this tier (vehicle or pedestrian).
    pub max_grade: f64,
    /// Lateral curvature amplitude as a share of link length on organic ground.
    pub curve_share: f64,
    /// Whether this tier may span rivers via a full bridge (otherwise fords / footbridges).
    pub bridge_eligible: bool,
    /// How much passing custom a holding fronting this tier sees (`0..1`).
    pub frontage_access: f64,
}
closed_catalogue!(StreetKind, StreetTierFacts, STREET_TIERS);

pub static STREET_TIERS: Catalogue<StreetTierFacts> = Catalogue {
    id: "street-tier",
    name: "Street tiers",
    about: "The ranks of a town's streets, from thoroughfares to country tracks: how wide, \
            how steep and how winding each may be, and whether it bridges rivers.",
    items: &[
        StreetTierFacts {
            entry: Entry::new(StreetKind::Principal, "Thoroughfare"),
            feature_kind: "thoroughfare",
            width_share: 1.55,
            max_grade: 0.14,
            curve_share: 0.09,
            bridge_eligible: true,
            frontage_access: 1.0,
        },
        StreetTierFacts {
            entry: Entry::new(StreetKind::Street, "Street"),
            feature_kind: "street",
            width_share: 1.05,
            max_grade: 0.16,
            curve_share: 0.11,
            bridge_eligible: true,
            frontage_access: 0.88,
        },
        StreetTierFacts {
            entry: Entry::new(StreetKind::Lane, "Lane"),
            feature_kind: "lane",
            width_share: 0.68,
            max_grade: 0.20,
            curve_share: 0.15,
            bridge_eligible: true,
            frontage_access: 0.65,
        },
        StreetTierFacts {
            entry: Entry::new(StreetKind::Alley, "Alley"),
            feature_kind: "alley",
            width_share: 0.42,
            max_grade: MAX_STAIRS_GRADE,
            curve_share: 0.08,
            bridge_eligible: true,
            frontage_access: 0.30,
        },
        StreetTierFacts {
            entry: Entry::new(StreetKind::Track, "Track"),
            feature_kind: "track",
            width_share: 0.52,
            max_grade: 0.22,
            curve_share: 0.20,
            bridge_eligible: false,
            frontage_access: 0.42,
        },
    ],
};

// ---------------------------------------------------------------------------
// Street styles
// ---------------------------------------------------------------------------

/// Distinct street-plan style selected from existing civic, social, craft, trait, and
/// physical-site identifiers. Every style drives the same continuous street grower via
/// declarative tensor weights, branching kinematics, and open-space expression.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum StreetStyle {
    /// Crisp axial avenues and rectilinear cross-streets (Autocracy, planned seats, Salt courts).
    FormalOrthogonal,
    /// Concentric rings and radial spokes around a citadel, sanctuary, or compass axis.
    RadialCompass,
    /// Crooked medieval web with staggered T-junctions, variable block sizes, and irregular bends.
    #[default]
    OrganicWeb,
    /// Long contour-hugging hillside terraces linked by steep cross-slope stair alleys.
    TerracedHillside,
    /// Waterfront quay spine with tight perpendicular comb lanes running back from shore.
    WaterfrontComb,
    /// Sinuous lanes weaving widely around preserved green grove clearings and leafy courts.
    GroveWeaving,
    /// Patch-domains whose street grain shifts across noise seams with bent alleys and blind pockets.
    VeilFractured,
    /// Broad straight hauling spines feeding tight parallel foundry/yard cross-lanes.
    FoundrySpines,
}
impl StreetStyle {
    pub const ALL: [Self; 8] = [
        Self::FormalOrthogonal,
        Self::RadialCompass,
        Self::OrganicWeb,
        Self::TerracedHillside,
        Self::WaterfrontComb,
        Self::GroveWeaving,
        Self::VeilFractured,
        Self::FoundrySpines,
    ];
}

/// Geometric silhouette and naming family for open spaces formed within a street style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SquareForm {
    FormalRect,
    RadialCircle,
    IrregularGreen,
    GroveClearing,
    QuayApron,
    TerracePlaza,
    WidenedCrossroads,
}

/// Weight added once a site measure passes its threshold: a fixed amount at the threshold,
/// and a further amount per unit the measure runs past it.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ramp {
    /// Weight added where the measure first passes its threshold.
    pub start: f64,
    /// Weight added per unit of the measure past its threshold.
    pub per_unit: f64,
}
impl Ramp {
    const NONE: Self = Self::new(0., 0.);
    pub const fn new(start: f64, per_unit: f64) -> Self {
        Self { start, per_unit }
    }
}

/// What draws a neighborhood toward a street style: its order, people, craft, traits,
/// ground and demand, and the order control.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StylePull {
    /// Added under each civic order.
    pub orders: &'static [Added<CivicOrder>],
    /// Added per unit of the order posture's planning, citadel focus and lack of planning.
    pub planned: f64,
    pub citadel: f64,
    pub unplanned: f64,
    /// Added for each social character.
    pub socials: &'static [Added<SocialCharacter>],
    /// Added where the area has no social character, and further where it wants green.
    pub unsocial: f64,
    pub unsocial_green: f64,
    /// Added for the craft the city practises.
    pub crafts: &'static [Added<Craft>],
    /// Added for each district trait present.
    pub traits: &'static [Added<DistrictTrait>],
    /// On sloping ground: the share of the weight kept, then the weight added at the slope's
    /// start and per unit of steepness.
    pub slope_keep: f64,
    pub slope: Ramp,
    /// On a shore: added at the shore's start and per unit of frontage.
    pub shore: Ramp,
    /// Added on windy ground.
    pub windy: f64,
    /// Added per unit of the area's work, green and civic demand.
    pub work: f64,
    pub green: f64,
    pub civic: f64,
    /// Under a high order control: added, and the share lost, per unit of push.
    pub ordered: f64,
    pub ordered_loss: f64,
    /// Under a low order control: added, and the share lost, per unit of push.
    pub unordered: f64,
    pub unordered_loss: f64,
}
impl StylePull {
    const NONE: Self = Self {
        orders: &[],
        planned: 0.,
        citadel: 0.,
        unplanned: 0.,
        socials: &[],
        unsocial: 0.,
        unsocial_green: 0.,
        crafts: &[],
        traits: &[],
        slope_keep: 1.,
        slope: Ramp::NONE,
        shore: Ramp::NONE,
        windy: 0.,
        work: 0.,
        green: 0.,
        civic: 0.,
        ordered: 0.,
        ordered_loss: 0.,
        unordered: 0.,
        unordered_loss: 0.,
    };
}

/// One [`StreetStyle`] of [`STREET_STYLES`]: tensor, growth-kinematics, open-space and
/// parcel parameters, and what draws a neighborhood to it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreetStyleFacts {
    #[serde(flatten)]
    pub entry: Entry<StreetStyle>,
    // --- Direction tensor weights ---
    pub axial_weight: f64,
    pub radial_weight: f64,
    pub compass_weight: f64,
    pub contour_weight: f64,
    pub water_weight: f64,
    pub wind_weight: f64,
    pub curl_weight: f64,
    /// Discrete orientation jump (radians) across Veil/fracture noise patches (0 = smooth).
    pub phase_jump_rad: f64,
    /// True when the style explicitly separates major-axis (ring/contour/shore/spine) vs
    /// minor-axis (spoke/stair/inland slip/alley) spacing and bearing.
    pub anisotropic: bool,
    // --- Growth kinematics ---
    /// Additive bias to geometric regularity (`-0.35..+0.35`).
    pub order_bias: f64,
    /// Multiplier on major-axis step length.
    pub step_mult: f64,
    /// Ratio of minor-axis step length to major-axis step length (`< 1` = elongated blocks).
    pub cross_ratio: f64,
    /// Random heading spread (radians) on newly spawned side branches.
    pub branch_jitter_rad: f64,
    /// Share of side junctions staggered into T-junctions rather than 4-way crossroads.
    pub stagger_share: f64,
    /// Multiplier on curved polyline bow amplitude.
    pub meander_mult: f64,
    /// Base share of minor branches allowed to end as cul-de-sacs / courts instead of looping.
    pub dead_end_share: f64,
    /// Multiplier on primary collector/boulevard street widths.
    pub collector_width_mult: f64,
    // --- Open-space expression ---
    pub square_form: SquareForm,
    pub square_propensity: f64,
    // --- Parcels ---
    /// Multiplier on lot frontage.
    pub frontage_mult: f64,
    /// Multiplier on lot width diversity.
    pub diversity_mult: f64,
    /// Green gap share left between lots.
    pub garden_gap: f64,
    pub pull: StylePull,
}
closed_catalogue!(StreetStyle, StreetStyleFacts, STREET_STYLES);

/// Measured physical site conditions of one neighborhood used together with its civic,
/// social, trait, and magic identifiers to resolve its [`StreetStyle`].
#[derive(Clone, Copy, Debug, Default)]
pub struct SiteSignals {
    /// Mean terrain slope across the area's dry ground, as rise over run.
    pub mean_slope: f64,
    /// Share of the area's dry ground within 75 m of water, nought to one.
    pub water_frontage: f64,
    /// Mean prevailing wind speed, relative to a plain wind of one.
    pub wind_strength: f64,
}

/// What a neighborhood brings to the choice of its street style: its order, people, craft,
/// traits and demand, the ground it stands on, and the order control.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StyleGround {
    /// The civic order governing the neighborhood's town.
    pub civic_order: CivicOrder,
    /// How strongly that order plans its streets, nought to one.
    pub planned_order: f64,
    /// How tightly that order draws its town around a ruling citadel, nought to one.
    pub citadel_focus: f64,
    /// The neighborhood's social character; none in a standalone town.
    pub social: Option<SocialCharacter>,
    /// The magic craft the city practises, if any.
    pub practised_craft: Option<Craft>,
    /// The district traits the neighborhood holds.
    pub traits: Vec<DistrictTrait>,
    /// The neighborhood's demand for working ground, counted from nought to one.
    pub work_demand: f64,
    /// Its demand for gardens and open ground, counted from nought to one.
    pub green_demand: f64,
    /// Its demand for civic ground, counted from nought to one.
    pub civic_demand: f64,
    /// Mean terrain slope across its dry ground, as rise over run.
    pub mean_slope: f64,
    /// Share of its dry ground within 75 m of water, nought to one.
    pub water_frontage: f64,
    /// Mean prevailing wind speed over its ground, relative to a plain wind of one.
    pub wind_strength: f64,
    /// The order control: how regular streets are asked to be, nought (organic) to one
    /// (ordered).
    pub order_control: f64,
}
impl StyleGround {
    pub fn new(area: &Neighborhood, site: SiteSignals, c: &StreetControls) -> Self {
        Self {
            civic_order: area.civic_order,
            planned_order: area.posture.planned_order,
            citadel_focus: area.posture.citadel_focus,
            social: area.social,
            practised_craft: area.practised_craft,
            traits: area.traits.clone(),
            work_demand: area.demand.work,
            green_demand: area.demand.green,
            civic_demand: area.demand.civic,
            mean_slope: site.mean_slope,
            water_frontage: site.water_frontage,
            wind_strength: site.wind_strength,
            order_control: c.order,
        }
    }
}
impl Inputs for StyleGround {
    fn typical() -> Self {
        let order = CivicOrder::CouncilOfElders;
        let posture = order.item().posture;
        Self {
            civic_order: order,
            planned_order: posture.planned_order,
            citadel_focus: posture.citadel_focus,
            social: Some(SocialCharacter::Guild),
            practised_craft: None,
            traits: Vec::new(),
            work_demand: 0.4,
            green_demand: 0.3,
            civic_demand: 0.4,
            mean_slope: 0.03,
            water_frontage: 0.,
            wind_strength: 0.6,
            order_control: StreetControls::default().order,
        }
    }
}
/// Weight every style starts from.
const STYLE_BASE_WEIGHT: f64 = 0.22;
/// Sharpness of the style draw: the strongest pulls win most neighborhoods.
const STYLE_SHARPNESS: f64 = 2.5;
/// Least pull a style keeps before [`STYLE_SHARPNESS`], so every style stays possible.
const STYLE_LEAST_PULL: f64 = 0.01;
/// Green demand above which a neighborhood with no social character takes a style's
/// `unsocial_green` pull as well as its `unsocial` one.
const UNSOCIAL_GREEN_DEMAND: f64 = 0.45;
/// Mean slope (rise over run) past which a style's slope pull applies.
const SLOPE_FROM: f64 = 0.065;
/// Slope (rise over run) past [`SLOPE_FROM`] that makes one unit of steepness.
const SLOPE_PER_UNIT: f64 = 0.06;
/// Most units of steepness a slope counts for.
const SLOPE_MOST_UNITS: f64 = 3.5;
/// Share of ground near water past which a style's shore pull applies.
const SHORE_FROM: f64 = 0.06;
/// Share of ground near water past [`SHORE_FROM`] that makes one unit of frontage.
const SHORE_PER_UNIT: f64 = 0.16;
/// Most units of frontage a shore counts for.
const SHORE_MOST_UNITS: f64 = 3.0;
/// Relative wind speed past which ground counts as windy.
const WINDY_FROM: f64 = 0.85;
/// Order control at and above which the ordered push applies.
const ORDERED_FROM: f64 = 0.72;
/// Order control past [`ORDERED_FROM`] that makes a full push.
const ORDERED_SPAN: f64 = 0.28;
/// Order control at and below which the unordered push applies; it makes a full push
/// at nought.
const UNORDERED_FROM: f64 = 0.22;

impl Weighed<StyleGround> for StreetStyleFacts {
    fn weight(&self, g: &StyleGround) -> f64 {
        let p = &self.pull;
        let social = match g.social {
            Some(s) => added(p.socials, &s),
            None if g.green_demand > UNSOCIAL_GREEN_DEMAND => p.unsocial + p.unsocial_green,
            None => p.unsocial,
        };
        let mut w = STYLE_BASE_WEIGHT
            + added(p.orders, &g.civic_order)
            + p.planned * g.planned_order
            + p.citadel * g.citadel_focus
            + p.unplanned * (1. - g.planned_order)
            + social
            + g.practised_craft.map_or(0., |k| added(p.crafts, &k))
            + g.traits.iter().map(|t| added(p.traits, t)).sum::<f64>();
        if g.mean_slope > SLOPE_FROM {
            let steepness =
                ((g.mean_slope - SLOPE_FROM) / SLOPE_PER_UNIT).clamp(0., SLOPE_MOST_UNITS);
            w = w * p.slope_keep + p.slope.start + p.slope.per_unit * steepness;
        }
        if g.water_frontage > SHORE_FROM {
            let shore =
                ((g.water_frontage - SHORE_FROM) / SHORE_PER_UNIT).clamp(0., SHORE_MOST_UNITS);
            w += p.shore.start + p.shore.per_unit * shore;
        }
        if g.wind_strength > WINDY_FROM {
            w += p.windy;
        }
        w += p.work * g.work_demand.clamp(0., 1.)
            + p.green * g.green_demand.clamp(0., 1.)
            + p.civic * g.civic_demand.clamp(0., 1.);
        let order = g.order_control;
        if order >= ORDERED_FROM {
            let push = (order - ORDERED_FROM) / ORDERED_SPAN;
            w = (w + p.ordered * push) * (1. - p.ordered_loss * push);
        } else if order <= UNORDERED_FROM {
            let push = (UNORDERED_FROM - order) / UNORDERED_FROM;
            w = (w + p.unordered * push) * (1. - p.unordered_loss * push);
        }
        w.max(STYLE_LEAST_PULL).powf(STYLE_SHARPNESS)
    }
}

pub static STREET_STYLES: Catalogue<StreetStyleFacts> = Catalogue {
    id: "street-style",
    name: "Street styles",
    about: "How a neighborhood's streets are laid: the directions they follow, how they \
            branch and bend, the squares they open, and what in a town's order, people, \
            craft and ground draws it to each.",
    items: &[
        StreetStyleFacts {
            entry: Entry::new(StreetStyle::FormalOrthogonal, "Formal orthogonal"),
            axial_weight: 0.90,
            radial_weight: 0.00,
            compass_weight: 0.35,
            contour_weight: 0.20,
            water_weight: 0.25,
            wind_weight: 0.05,
            curl_weight: 0.04,
            phase_jump_rad: 0.0,
            anisotropic: false,
            order_bias: 0.34,
            step_mult: 1.02,
            cross_ratio: 0.95,
            branch_jitter_rad: 0.04,
            stagger_share: 0.12,
            meander_mult: 0.14,
            dead_end_share: 0.05,
            collector_width_mult: 1.32,
            square_form: SquareForm::FormalRect,
            square_propensity: 0.72,
            frontage_mult: 0.96,
            diversity_mult: 0.72,
            garden_gap: 0.,
            pull: StylePull {
                orders: &[
                    Added::new(CivicOrder::Autocracy, 2.6),
                    Added::new(CivicOrder::PrincelySeat, 1.5),
                    Added::new(CivicOrder::Theocracy, 1.1),
                    Added::new(CivicOrder::SlaveHolding, 2.1),
                    Added::new(CivicOrder::MerchantCouncil, 0.9),
                    Added::new(CivicOrder::Democracy, 1.0),
                ],
                planned: 1.6,
                socials: &[
                    Added::new(SocialCharacter::Estates, 0.6),
                    Added::new(SocialCharacter::Guild, 0.9),
                ],
                crafts: &[Added::new(Craft::Salt, 2.8)],
                traits: &[Added::new(DistrictTrait::Ossuary, 2.4)],
                slope_keep: 0.45,
                ordered: 5.5,
                unordered_loss: 0.85,
                ..StylePull::NONE
            },
        },
        StreetStyleFacts {
            entry: Entry::new(StreetStyle::RadialCompass, "Radial compass"),
            axial_weight: 0.15,
            radial_weight: 1.00,
            compass_weight: 0.25,
            contour_weight: 0.18,
            water_weight: 0.15,
            wind_weight: 0.00,
            curl_weight: 0.08,
            phase_jump_rad: 0.0,
            anisotropic: true,
            order_bias: 0.22,
            step_mult: 0.96,
            cross_ratio: 1.05,
            branch_jitter_rad: 0.09,
            stagger_share: 0.35,
            meander_mult: 0.45,
            dead_end_share: 0.10,
            collector_width_mult: 1.30,
            square_form: SquareForm::RadialCircle,
            square_propensity: 0.88,
            frontage_mult: 1.0,
            diversity_mult: 1.0,
            garden_gap: 0.,
            pull: StylePull {
                orders: &[
                    Added::new(CivicOrder::Autocracy, 1.4),
                    Added::new(CivicOrder::PrincelySeat, 2.4),
                    Added::new(CivicOrder::Theocracy, 3.0),
                    Added::new(CivicOrder::CouncilOfElders, 0.4),
                ],
                citadel: 1.6,
                socials: &[Added::new(SocialCharacter::Estates, 0.9)],
                crafts: &[
                    Added::new(Craft::Hallowed, 3.2),
                    Added::new(Craft::Aurora, 1.2),
                ],
                traits: &[
                    Added::new(DistrictTrait::HallowedGround, 3.6),
                    Added::new(DistrictTrait::AuroraSpire, 1.4),
                    Added::new(DistrictTrait::Spring, 0.7),
                ],
                civic: 0.9,
                ordered: 1.4,
                ..StylePull::NONE
            },
        },
        StreetStyleFacts {
            entry: Entry::new(StreetStyle::OrganicWeb, "Organic web"),
            axial_weight: 0.38,
            radial_weight: 0.08,
            compass_weight: 0.00,
            contour_weight: 0.45,
            water_weight: 0.35,
            wind_weight: 0.08,
            curl_weight: 0.78,
            phase_jump_rad: 0.16,
            anisotropic: false,
            order_bias: -0.28,
            step_mult: 1.00,
            cross_ratio: 0.92,
            branch_jitter_rad: 0.36,
            stagger_share: 0.68,
            meander_mult: 1.68,
            dead_end_share: 0.26,
            collector_width_mult: 0.94,
            square_form: SquareForm::WidenedCrossroads,
            square_propensity: 0.50,
            frontage_mult: 1.0,
            diversity_mult: 1.0,
            garden_gap: 0.,
            pull: StylePull {
                orders: &[
                    Added::new(CivicOrder::SlaveHolding, 0.4),
                    Added::new(CivicOrder::MerchantCouncil, 0.9),
                    Added::new(CivicOrder::Freehold, 2.5),
                    Added::new(CivicOrder::CouncilOfElders, 2.2),
                    Added::new(CivicOrder::Democracy, 1.6),
                ],
                unplanned: 1.4,
                socials: &[
                    Added::new(SocialCharacter::Tenements, 1.8),
                    Added::new(SocialCharacter::Newcomers, 2.2),
                    Added::new(SocialCharacter::FreeCommons, 1.5),
                ],
                unsocial: 1.8,
                traits: &[
                    Added::new(DistrictTrait::Ruins, 0.8),
                    Added::new(DistrictTrait::OldWall, 0.8),
                ],
                ordered_loss: 0.8,
                unordered: 4.2,
                ..StylePull::NONE
            },
        },
        StreetStyleFacts {
            entry: Entry::new(StreetStyle::TerracedHillside, "Terraced hillside"),
            axial_weight: 0.18,
            radial_weight: 0.00,
            compass_weight: 0.00,
            contour_weight: 1.25,
            water_weight: 0.20,
            wind_weight: 0.05,
            curl_weight: 0.22,
            phase_jump_rad: 0.0,
            anisotropic: true,
            order_bias: -0.10,
            step_mult: 1.12,
            cross_ratio: 0.64,
            branch_jitter_rad: 0.16,
            stagger_share: 0.56,
            meander_mult: 1.15,
            dead_end_share: 0.22,
            collector_width_mult: 1.02,
            square_form: SquareForm::TerracePlaza,
            square_propensity: 0.48,
            frontage_mult: 1.0,
            diversity_mult: 1.0,
            garden_gap: 0.,
            pull: StylePull {
                crafts: &[Added::new(Craft::Aurora, 2.2)],
                traits: &[Added::new(DistrictTrait::AuroraSpire, 2.4)],
                slope: Ramp::new(2.8, 2.6),
                ..StylePull::NONE
            },
        },
        StreetStyleFacts {
            entry: Entry::new(StreetStyle::WaterfrontComb, "Waterfront comb"),
            axial_weight: 0.28,
            radial_weight: 0.00,
            compass_weight: 0.00,
            contour_weight: 0.25,
            water_weight: 1.30,
            wind_weight: 0.15,
            curl_weight: 0.16,
            phase_jump_rad: 0.0,
            anisotropic: true,
            order_bias: 0.08,
            step_mult: 1.06,
            cross_ratio: 0.62,
            branch_jitter_rad: 0.12,
            stagger_share: 0.40,
            meander_mult: 0.65,
            dead_end_share: 0.18,
            collector_width_mult: 1.14,
            square_form: SquareForm::QuayApron,
            square_propensity: 0.66,
            frontage_mult: 0.86,
            diversity_mult: 1.0,
            garden_gap: 0.,
            pull: StylePull {
                orders: &[Added::new(CivicOrder::MerchantCouncil, 1.2)],
                socials: &[Added::new(SocialCharacter::Guild, 0.7)],
                crafts: &[Added::new(Craft::Pressure, 2.4)],
                traits: &[Added::new(DistrictTrait::PressureVault, 2.8)],
                shore: Ramp::new(2.4, 2.4),
                windy: 0.5,
                ..StylePull::NONE
            },
        },
        StreetStyleFacts {
            entry: Entry::new(StreetStyle::GroveWeaving, "Grove weaving"),
            axial_weight: 0.22,
            radial_weight: 0.10,
            compass_weight: 0.00,
            contour_weight: 0.40,
            water_weight: 0.30,
            wind_weight: 0.12,
            curl_weight: 0.92,
            phase_jump_rad: 0.0,
            anisotropic: false,
            order_bias: -0.24,
            step_mult: 1.26,
            cross_ratio: 0.96,
            branch_jitter_rad: 0.30,
            stagger_share: 0.62,
            meander_mult: 1.88,
            dead_end_share: 0.24,
            collector_width_mult: 0.92,
            square_form: SquareForm::GroveClearing,
            square_propensity: 0.86,
            frontage_mult: 1.24,
            diversity_mult: 1.0,
            garden_gap: 0.22,
            pull: StylePull {
                orders: &[
                    Added::new(CivicOrder::Freehold, 0.9),
                    Added::new(CivicOrder::CouncilOfElders, 0.8),
                    Added::new(CivicOrder::Democracy, 0.7),
                ],
                socials: &[
                    Added::new(SocialCharacter::Estates, 2.4),
                    Added::new(SocialCharacter::FreeCommons, 1.6),
                ],
                unsocial_green: 1.1,
                crafts: &[Added::new(Craft::Greenwood, 3.8)],
                traits: &[
                    Added::new(DistrictTrait::Greenwood, 3.8),
                    Added::new(DistrictTrait::Rookery, 3.8),
                    Added::new(DistrictTrait::Spring, 1.4),
                ],
                green: 1.4,
                unordered: 1.5,
                ..StylePull::NONE
            },
        },
        StreetStyleFacts {
            entry: Entry::new(StreetStyle::VeilFractured, "Veil fractured"),
            axial_weight: 0.45,
            radial_weight: 0.00,
            compass_weight: 0.15,
            contour_weight: 0.25,
            water_weight: 0.20,
            wind_weight: 0.05,
            curl_weight: 0.40,
            phase_jump_rad: FRAC_PI_4 * 0.92,
            anisotropic: false,
            order_bias: -0.14,
            step_mult: 0.94,
            cross_ratio: 0.88,
            branch_jitter_rad: 0.42,
            stagger_share: 0.78,
            meander_mult: 1.05,
            dead_end_share: 0.40,
            collector_width_mult: 0.96,
            square_form: SquareForm::WidenedCrossroads,
            square_propensity: 0.42,
            frontage_mult: 1.0,
            diversity_mult: 1.0,
            garden_gap: 0.,
            pull: StylePull {
                socials: &[
                    Added::new(SocialCharacter::Tenements, 0.6),
                    Added::new(SocialCharacter::Newcomers, 1.7),
                ],
                crafts: &[Added::new(Craft::Veil, 4.2)],
                traits: &[
                    Added::new(DistrictTrait::Veil, 4.5),
                    Added::new(DistrictTrait::Ruins, 2.2),
                    Added::new(DistrictTrait::OldWall, 2.2),
                ],
                ..StylePull::NONE
            },
        },
        StreetStyleFacts {
            entry: Entry::new(StreetStyle::FoundrySpines, "Foundry spines"),
            axial_weight: 0.92,
            radial_weight: 0.00,
            compass_weight: 0.10,
            contour_weight: 0.22,
            water_weight: 0.25,
            wind_weight: 0.28,
            curl_weight: 0.10,
            phase_jump_rad: 0.0,
            anisotropic: true,
            order_bias: 0.20,
            step_mult: 1.18,
            cross_ratio: 0.58,
            branch_jitter_rad: 0.08,
            stagger_share: 0.30,
            meander_mult: 0.34,
            dead_end_share: 0.16,
            collector_width_mult: 1.24,
            square_form: SquareForm::FormalRect,
            square_propensity: 0.54,
            frontage_mult: 0.96,
            diversity_mult: 0.72,
            garden_gap: 0.,
            pull: StylePull {
                orders: &[
                    Added::new(CivicOrder::Autocracy, 0.6),
                    Added::new(CivicOrder::SlaveHolding, 1.4),
                    Added::new(CivicOrder::MerchantCouncil, 1.5),
                ],
                socials: &[
                    Added::new(SocialCharacter::Tenements, 1.1),
                    Added::new(SocialCharacter::Guild, 2.1),
                ],
                crafts: &[
                    Added::new(Craft::Fire, 3.4),
                    Added::new(Craft::Pressure, 1.1),
                    Added::new(Craft::Salt, 0.8),
                ],
                traits: &[Added::new(DistrictTrait::FireHearth, 3.8)],
                windy: 0.8,
                work: 1.4,
                ..StylePull::NONE
            },
        },
    ],
};

/// Resolve a neighborhood's [`StreetStyle`]: farms keep the organic web; every other
/// neighborhood draws among the styles by what pulls it toward each.
pub fn resolve_street_style(
    area: &Neighborhood,
    site: SiteSignals,
    c: &StreetControls,
    seed: u64,
) -> StreetStyle {
    if area.farm.is_some() {
        return StreetStyle::OrganicWeb;
    }
    let ground = StyleGround::new(area, site, c);
    Chance::for_seed(seed, "street plan style")
        .about(&area.id.to_bytes())
        .item(&STREET_STYLES, [1., 0.], &ground)
        .map_or(StreetStyle::OrganicWeb, |s| s.entry.key)
}

// ---------------------------------------------------------------------------
// Grain and parcel profiles
// ---------------------------------------------------------------------------

/// Street grain of a standalone village or hamlet, which has no district social character.
pub const STANDALONE_GRAIN: SocialGrain = SocialGrain {
    density: 0.0,
    span: 1.0,
    alley: 1.0,
    dead_end: 0.0,
};
/// Parcels of a standalone village or hamlet: airy homesteads with generous green space.
pub const STANDALONE_PARCELS: SocialParcels = SocialParcels {
    frontage: 1.32,
    depth: 1.18,
    standing: 0.45,
    gap: 0.68,
    court: 0.12,
    diversity: None,
};

/// Resolved local grain and block-depth targets derived continuously from owner demand,
/// civic posture, social character, resolved [`StreetStyle`], and authoring controls.
#[derive(Clone, Copy, Debug)]
pub struct GrainProfile {
    /// Target major-axis center-to-center spacing (m) between streets/lanes.
    pub block_span_m: f64,
    /// Target minor-axis (cross-street) spacing (m), supporting anisotropic terrace/comb/foundry blocks.
    pub cross_span_m: f64,
    /// Interior distance threshold (m) from any street above which a dense block receives
    /// an interior back-lane or courtyard alley (preventing hollow 120 m interiors).
    pub alley_cut_depth_m: f64,
    /// Cramped-site minimum spacing (m) near cliffs, walls, water, and wedges.
    pub cramped_min_m: f64,
    /// Effective geometric regularity (`0` = organic curved lanes, `1` = aligned ordered grid).
    pub effective_order: f64,
    /// Target probability / share of non-tree loop closures forming closed city blocks.
    pub loop_share: f64,
    /// Probability that a low-tier branch ends as an open cul-de-sac / court / country track.
    pub dead_end_share: f64,
    /// Target radius (m) of a convergence open square when local junctions merit one.
    pub square_radius_m: f64,
    /// Effective local urban intensity (`0..1`).
    pub intensity: f64,
}

impl GrainProfile {
    pub fn resolve(area: &Neighborhood, c: &StreetControls) -> Self {
        let demand = area.demand;
        let posture = area.posture;
        let is_farm = area.farm.is_some();
        let is_district = area.district.is_some();
        let spec = area.style.item();
        let social = area.social.map_or(&STANDALONE_GRAIN, |s| &s.item().grain);
        let intensity = (demand.density * (0.45 + c.density) + social.density).clamp(0.06, 1.0);
        let effective_order =
            (0.55 * c.order + 0.30 * posture.planned_order + 0.45 * spec.order_bias + 0.08)
                .clamp(0.04, 0.98);
        let lot_depth = c.frontage_depth_m.clamp(12., 34.);
        let base_mult = if is_farm {
            5.4
        } else if is_district {
            1.75 + 1.65 * (1. - intensity)
        } else {
            // Standalone villages and hamlets stay airy (~65-105 m between curving lanes, like
            // historic rural villages) instead of cramming urban block spacing into countryside.
            2.45 + 2.30 * (1. - intensity)
        };
        let perm_adj = 1.12 - 0.24 * demand.permeability.clamp(0., 1.);
        let block_span_m =
            (lot_depth * base_mult * perm_adj * spec.step_mult * social.span).clamp(26., 195.);
        let cross_span_m = (block_span_m * spec.cross_ratio).clamp(22., 195.);
        // Only cut interior urban back-alleys in dense city districts (never slice rural village gardens).
        let alley_cut_depth_m = if is_farm || !is_district || intensity < 0.58 {
            f64::INFINITY
        } else {
            (lot_depth * (1.10 + 0.72 * (1. - intensity)) * social.alley).clamp(18., 48.)
        };
        let cramped_min_m = if is_farm {
            30.
        } else {
            (10. + 9. * (1. - intensity)).clamp(10., 24.)
        };
        let loop_base = if is_farm {
            0.14
        } else if is_district {
            0.36 + 0.56 * intensity
        } else {
            0.10 + 0.62 * intensity
        };
        let loop_share = (loop_base * (0.50 + 0.78 * c.connectivity) + 0.14 * demand.permeability
            - 0.25 * spec.dead_end_share)
            .clamp(0.06, 0.95);
        let dead_end_share =
            (spec.dead_end_share + social.dead_end + 0.62 * (1. - intensity)).clamp(0.04, 0.92);
        let openness = (1. - posture.fortification * 0.50) * (0.55 + 0.45 * posture.use_mixing);
        let civic_pull = (0.52 * demand.trade + 0.48 * demand.civic).clamp(0., 1.);
        let square_radius_m = (12. + 13. * openness + 11. * civic_pull).clamp(11., 34.);
        Self {
            block_span_m,
            cross_span_m,
            alley_cut_depth_m,
            cramped_min_m,
            effective_order,
            loop_share,
            dead_end_share,
            square_radius_m,
            intensity,
        }
    }
}

/// Minimum developable face area (m²) eligible for urban or rural parcel subdivision.
pub const MIN_FACE_AREA_M2: f64 = 28.0;
/// Minimum parcel area (m²) retained before merging a corner sliver into an adjacent lot.
pub const MIN_SLIVER_AREA_M2: f64 = 24.0;
/// Maximum street-edge offset (m) for classifying a face boundary segment as active frontage.
pub const FRONTAGE_TOUCH_TOL_M: f64 = 1.6;
/// Maximum distance (m) from an `OpenSquare` for a parcel to count as square-facing.
pub const SQUARE_FRONTAGE_TOL_M: f64 = 10.5;
/// Green gap share greenwood encroachment leaves between lots.
const GREENWOOD_GARDEN_GAP: f64 = 0.22;

/// Declarative parcel-fabric parameters resolved continuously from a neighborhood's existing
/// civic order, social character, street style, traits, magic craft, demand, and controls.
#[derive(Clone, Copy, Debug)]
pub struct ParcelProfile {
    /// Target lot frontage width (m) along active streets.
    pub frontage_m: f64,
    /// Target lot depth (m) inward from active streets.
    pub depth_m: f64,
    /// Minimum retained parcel area (m²) before merging slivers into neighboring lots.
    pub min_area_m2: f64,
    /// Effective width diversity spread (`0..1`).
    pub diversity: f64,
    /// Base local urban parcel intensity (`0..1`).
    pub intensity: f64,
    /// Maximum inter-lot green gap fraction reached in low-intensity villages/hamlets/estates.
    pub max_gap_share: f64,
    /// Base household/parcel social standing (`0..1`) before local spatial modulation.
    pub base_standing: f64,
    /// Propensity to carve a shared interior `Court` inside unusually deep urban blocks.
    pub court_propensity: f64,
}

impl ParcelProfile {
    pub fn resolve(area: &Neighborhood, c: &HoldingControls) -> Self {
        let is_district = area.district.is_some();
        let d = area.demand;
        let style = area.style.item();
        let social = area
            .social
            .map_or(&STANDALONE_PARCELS, |s| &s.item().parcels);
        let intensity = if is_district {
            (d.density * 0.92 + 0.08).clamp(0.14, 1.0)
        } else {
            d.density.clamp(0.10, 0.78)
        };
        let density_narrow = 1.42 - 0.68 * intensity;
        let frontage_m =
            (c.grain_m * density_narrow * social.frontage * style.frontage_mult).clamp(5.8, 34.0);
        let depth_m =
            (c.frontage_depth_m * (1.16 - 0.34 * intensity) * social.depth).clamp(11.0, 44.0);
        let min_area_m2 = (frontage_m * depth_m * 0.22).clamp(MIN_SLIVER_AREA_M2, 110.0);
        let diversity = (c.diversity
            * (1.0 - 0.45 * area.posture.planned_order)
            * social.diversity.unwrap_or(style.diversity_mult))
        .clamp(0.12, 0.92);
        let greenwood = if area.traits.contains(&DistrictTrait::Greenwood) {
            GREENWOOD_GARDEN_GAP
        } else {
            0.
        };
        let max_gap_share = (social.gap + style.garden_gap.max(greenwood)).clamp(0.0, 0.76);
        let standing =
            (0.55 * social.standing + 0.45 * area.wealth.clamp(0., 1.)).clamp(0.05, 0.98);
        let court_propensity = (social.court * (0.45 + 0.75 * intensity)).clamp(0.05, 0.85);
        Self {
            frontage_m,
            depth_m,
            min_area_m2,
            diversity,
            intensity,
            max_gap_share,
            base_standing: standing,
            court_propensity,
        }
    }
}

// ---------------------------------------------------------------------------
// Holding uses
// ---------------------------------------------------------------------------

/// A multiplier on a holding use where its neighborhood practises one of `crafts` or
/// holds one of `traits`, applied once however many match.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UseLift {
    pub crafts: &'static [Craft],
    pub traits: &'static [DistrictTrait],
    pub factor: f64,
}
impl UseLift {
    fn applies(&self, practised_craft: Option<Craft>, traits: &[DistrictTrait]) -> bool {
        practised_craft.is_some_and(|c| self.crafts.contains(&c))
            || traits.iter().any(|t| self.traits.contains(t))
    }
}

/// One [`HoldingUse`] of [`HOLDING_USES`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HoldingUseFacts {
    #[serde(flatten)]
    pub entry: Entry<HoldingUse>,
    /// Published feature kind.
    pub feature_kind: &'static str,
    /// Multiplier under each social character.
    pub socials: &'static [Scaled<SocialCharacter>],
    /// Multiplier where the area has no social character (standalone towns).
    pub unsocial: f64,
    /// Multipliers where the neighborhood practises a craft or holds a trait.
    pub lifts: &'static [UseLift],
    /// Multiplier under each street style.
    pub styles: &'static [Scaled<StreetStyle>],
    /// What draws a town parcel to the use, before its people, craft, traits and style.
    pub draw: HoldingDraw,
}
impl HoldingUseFacts {
    /// How strongly the site's people, craft, traits and street style favour this use.
    pub fn bias(&self, h: &HoldingSite<'_>) -> f64 {
        let social = h.social.map_or(self.unsocial, |s| scaled(self.socials, &s));
        let lifts: f64 = self
            .lifts
            .iter()
            .filter(|l| l.applies(h.practised_craft, &h.traits))
            .map(|l| l.factor)
            .product();
        social * lifts * scaled(self.styles, &h.style)
    }
}

/// What draws a town parcel to a holding use.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HoldingDraw {
    /// A farm holding: the land gives it, and a town parcel never draws it.
    Farm,
    /// A town use: the site's demand for `demand`, times `times`, times the lot's local
    /// intensity where `with_local_intensity`, times the pull of `open_ground` where it
    /// keeps open ground, times the first of `frontage` that holds for the lot (one where
    /// none holds).
    #[serde(rename_all = "camelCase")]
    Town {
        /// The demand the use answers.
        demand: SiteDemand,
        /// Multiplier on that demand.
        times: f64,
        /// Whether the weight scales with the lot's local intensity (nought to one).
        with_local_intensity: bool,
        /// The open ground the use keeps, if any.
        open_ground: Option<OpenGround>,
        /// Multipliers by the lot's frontage, checked in order.
        frontage: &'static [FrontageTimes],
    },
}

/// One of a neighborhood's demands, as felt at a parcel's site.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SiteDemand {
    Housing,
    Work,
    Trade,
    Civic,
    Green,
}

/// The pull of open ground a town keeps on a parcel: the control's amount, plus
/// `per_unit` for each unit of the lot's `measure`.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpenGround {
    /// The control that sets how much such ground a town keeps.
    pub control: OpenControl,
    /// The lot's ground measure that favours it.
    pub measure: GroundMeasure,
    /// Added per unit of that measure.
    pub per_unit: f64,
}
/// A holding control setting how much open ground a town keeps.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum OpenControl {
    Gardens,
    Commons,
}
/// A measure of a lot's ground, nought to one.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum GroundMeasure {
    /// Soil fertility.
    Fertility,
    /// Woodland cover.
    Woodland,
}

/// A multiplier on a holding use's weight for lots of one frontage: `times`, plus
/// `per_mixing` for each unit of the civic order's use mixing, times the site's trade
/// intensity where `with_trade_intensity`.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FrontageTimes {
    /// The lots it applies to.
    pub frontage: Frontage,
    /// Multiplier on such a lot.
    pub times: f64,
    /// Added to the multiplier per unit of the civic order's use mixing (nought to one).
    pub per_mixing: f64,
    /// Whether the multiplier scales with the site's trade intensity, which rises with its
    /// local intensity between a floor and a ceiling (`TRADE_INTENSITY_*`).
    pub with_trade_intensity: bool,
}
impl FrontageTimes {
    /// `times` for lots of `frontage`, with no mixing or intensity.
    pub const fn at(frontage: Frontage, times: f64) -> Self {
        Self {
            frontage,
            times,
            per_mixing: 0.,
            with_trade_intensity: false,
        }
    }
}
/// Which lots a [`FrontageTimes`] applies to.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Frontage {
    /// Every lot.
    Any,
    /// A lot facing a square.
    Square,
    /// A lot on a corner.
    Corner,
    /// A lot on a corner of a thoroughfare or street.
    MainCorner,
    /// A lot fronting a street of this tier.
    Street(StreetKind),
    /// A lot in a dense urban district outside the estates.
    Dense,
    /// A lot outside a dense urban district.
    NotDense,
}

/// Local intensity at and above which a district parcel outside the estates is dense urban.
const DENSE_URBAN_INTENSITY: f64 = 0.56;
/// Trade intensity of a site with no local intensity, and the least it takes.
const TRADE_INTENSITY_BASE: f64 = 0.32;
/// Trade intensity added per unit of a site's local intensity.
const TRADE_INTENSITY_PER: f64 = 0.90;
/// Most trade intensity a site takes.
const TRADE_INTENSITY_MOST: f64 = 1.15;
impl HoldingUse {
    pub const ALL: [Self; 11] = [
        Self::Dwelling,
        Self::WorkYard,
        Self::Trading,
        Self::Civic,
        Self::Court,
        Self::Garden,
        Self::Common,
        Self::Field,
        Self::Pasture,
        Self::Orchard,
        Self::Farmstead,
    ];
    /// The holding a farm tract of `land` use becomes.
    pub fn of_farm(land: LandUse) -> Self {
        match land {
            LandUse::Arable
            | LandUse::Irrigated
            | LandUse::Terraced
            | LandUse::FloodRecession
            | LandUse::WetFields
            | LandUse::FungalBeds => Self::Field,
            LandUse::Pasture | LandUse::Transhumance | LandUse::Range => Self::Pasture,
            LandUse::Orchard => Self::Orchard,
            LandUse::ManagedWood | LandUse::Foraging => Self::Common,
        }
    }
}
closed_catalogue!(HoldingUse, HoldingUseFacts, HOLDING_USES);

/// Spatial and street-hierarchy context evaluated for one candidate parcel's use allocation.
#[derive(Clone, Copy, Debug)]
pub struct ParcelSiteContext {
    pub street_kind: StreetKind,
    pub corner: bool,
    pub square_facing: bool,
    pub interior_court: bool,
    pub local_intensity: f64,
    pub grade: f64,
    pub ground: StreetGround,
}

/// What a parcel's site brings to the choice of its use: the neighborhood's people, craft,
/// traits and style, its demand as felt at the site, the lot's frontage and ground, and
/// the open-ground controls.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HoldingSite<'a> {
    /// The neighborhood's social character; none in a standalone town.
    pub social: Option<SocialCharacter>,
    /// The magic craft the city practises, if any.
    pub practised_craft: Option<Craft>,
    /// The district traits the neighborhood holds.
    pub traits: Cow<'a, [DistrictTrait]>,
    /// The neighborhood's street style.
    pub style: StreetStyle,
    /// How strongly the civic order mixes trade and housing on one street, nought to one.
    pub use_mixing: f64,
    /// Demand for housing as felt at the site: the neighborhood's, less on steep, wet or
    /// thinly built ground.
    pub housing_demand: f64,
    /// Demand for working ground as felt at the site: less on steep or wet ground and off
    /// busy streets.
    pub work_demand: f64,
    /// Demand for trade as felt at the site: less off busy streets.
    pub trade_demand: f64,
    /// Demand for civic ground as felt at the site: less on steep or wet ground and off
    /// busy streets.
    pub civic_demand: f64,
    /// Demand for gardens and open ground as felt at the site: less where built up or
    /// steep.
    pub green_demand: f64,
    /// The tier of the street the lot fronts.
    pub street_kind: StreetKind,
    /// Whether the lot holds a corner.
    pub corner: bool,
    /// Whether the lot faces a square.
    pub square_facing: bool,
    /// Whether the lot lies in a dense urban district outside the estates.
    pub dense_urban: bool,
    /// Urban intensity around the lot, nought to one.
    pub local_intensity: f64,
    /// Soil fertility of the lot, nought to one.
    pub fertility: f64,
    /// Woodland cover of the lot, nought to one.
    pub woodland: f64,
    /// The gardens control: how much ground a town keeps as gardens, nought to one.
    pub gardens: f64,
    /// The commons control: how much ground a town keeps as commons, nought to one.
    pub commons: f64,
}
impl<'a> HoldingSite<'a> {
    pub fn new(
        area: &'a Neighborhood,
        site: ParcelSiteContext,
        controls: &HoldingControls,
    ) -> Self {
        let demand = area.demand.at_site(
            site.street_kind.item().frontage_access,
            site.local_intensity,
            site.ground.hazard,
            site.grade,
        );
        Self {
            social: area.social,
            practised_craft: area.practised_craft,
            traits: Cow::Borrowed(area.traits.as_slice()),
            style: area.style,
            use_mixing: area.posture.use_mixing,
            housing_demand: demand.housing,
            work_demand: demand.work,
            trade_demand: demand.trade,
            civic_demand: demand.civic,
            green_demand: demand.green,
            street_kind: site.street_kind,
            corner: site.corner,
            square_facing: site.square_facing,
            dense_urban: area.district.is_some()
                && site.local_intensity >= DENSE_URBAN_INTENSITY
                && area.social != Some(SocialCharacter::Estates),
            local_intensity: site.local_intensity,
            fertility: site.ground.fertility,
            woodland: site.ground.woodland,
            gardens: controls.gardens,
            commons: controls.commons,
        }
    }
}
impl HoldingSite<'_> {
    fn demand(&self, demand: SiteDemand) -> f64 {
        match demand {
            SiteDemand::Housing => self.housing_demand,
            SiteDemand::Work => self.work_demand,
            SiteDemand::Trade => self.trade_demand,
            SiteDemand::Civic => self.civic_demand,
            SiteDemand::Green => self.green_demand,
        }
    }
    fn has(&self, frontage: Frontage) -> bool {
        match frontage {
            Frontage::Any => true,
            Frontage::Square => self.square_facing,
            Frontage::Corner => self.corner,
            Frontage::MainCorner => {
                self.corner
                    && matches!(self.street_kind, StreetKind::Principal | StreetKind::Street)
            }
            Frontage::Street(kind) => self.street_kind == kind,
            Frontage::Dense => self.dense_urban,
            Frontage::NotDense => !self.dense_urban,
        }
    }
    fn trade_intensity(&self) -> f64 {
        (TRADE_INTENSITY_BASE + TRADE_INTENSITY_PER * self.local_intensity)
            .clamp(TRADE_INTENSITY_BASE, TRADE_INTENSITY_MOST)
    }
    /// The first multiplier of `frontage` that holds for the lot; one where none holds.
    fn frontage(&self, frontage: &[FrontageTimes]) -> f64 {
        frontage
            .iter()
            .find(|f| self.has(f.frontage))
            .map_or(1., |f| {
                let times = f.times + f.per_mixing * self.use_mixing;
                if f.with_trade_intensity {
                    times * self.trade_intensity()
                } else {
                    times
                }
            })
    }
    fn open_ground(&self, open: OpenGround) -> f64 {
        let control = match open.control {
            OpenControl::Gardens => self.gardens,
            OpenControl::Commons => self.commons,
        };
        let measure = match open.measure {
            GroundMeasure::Fertility => self.fertility,
            GroundMeasure::Woodland => self.woodland,
        };
        control + measure * open.per_unit
    }
}
impl Inputs for HoldingSite<'static> {
    fn typical() -> Self {
        let controls = HoldingControls::default();
        Self {
            social: Some(SocialCharacter::Guild),
            practised_craft: None,
            traits: Cow::Owned(Vec::new()),
            style: StreetStyle::OrganicWeb,
            use_mixing: CivicOrder::CouncilOfElders.item().posture.use_mixing,
            housing_demand: 0.45,
            work_demand: 0.3,
            trade_demand: 0.35,
            civic_demand: 0.25,
            green_demand: 0.2,
            street_kind: StreetKind::Street,
            corner: false,
            square_facing: false,
            dense_urban: true,
            local_intensity: 0.6,
            fertility: 0.4,
            woodland: 0.1,
            gardens: controls.gardens,
            commons: controls.commons,
        }
    }
}
impl Weighed<HoldingSite<'_>> for HoldingUseFacts {
    fn weight(&self, h: &HoldingSite<'_>) -> f64 {
        let HoldingDraw::Town {
            demand,
            times,
            with_local_intensity,
            open_ground,
            frontage,
        } = self.draw
        else {
            return 0.;
        };
        let mut site = h.demand(demand);
        if with_local_intensity {
            site *= h.local_intensity;
        }
        site *= times;
        if let Some(open) = open_ground {
            site *= h.open_ground(open);
        }
        site *= h.frontage(frontage);
        site * self.bias(h)
    }
}

/// Floods drive houses off low ground and leave it to gardens and commons.
const FLOOD_DWELLING: UseLift = UseLift {
    crafts: &[],
    traits: &[DistrictTrait::Flood],
    factor: 0.78,
};
/// Open ground keeps off prime and dense frontage: squares and main-street corners keep
/// their custom, and dense districts their built rows.
const OPEN_FRONTAGE: &[FrontageTimes] = &[
    FrontageTimes::at(Frontage::Square, 0.04),
    FrontageTimes::at(Frontage::MainCorner, 0.04),
    FrontageTimes::at(Frontage::Dense, 0.14),
];

/// A farm holding, which the land gives rather than the town.
const fn farm_use(entry: Entry<HoldingUse>, feature_kind: &'static str) -> HoldingUseFacts {
    HoldingUseFacts {
        entry,
        feature_kind,
        socials: &[],
        unsocial: 1.,
        lifts: &[],
        styles: &[],
        draw: HoldingDraw::Farm,
    }
}

use SocialCharacter::{Estates, FreeCommons, Guild, Newcomers, Tenements};

pub static HOLDING_USES: Catalogue<HoldingUseFacts> = Catalogue {
    id: "holding-use",
    name: "Holding uses",
    about: "What a parcel of a town or its fields is used for, and how a neighborhood's \
            people, craft, traits and street style favour each use.",
    items: &[
        HoldingUseFacts {
            entry: Entry::new(HoldingUse::Dwelling, "House lot"),
            feature_kind: "house-lot",
            socials: &[
                Scaled::new(Tenements, 1.45),
                Scaled::new(Estates, 1.15),
                Scaled::new(Guild, 0.95),
                Scaled::new(Newcomers, 1.25),
                Scaled::new(FreeCommons, 1.05),
            ],
            unsocial: 1.30,
            lifts: &[FLOOD_DWELLING],
            styles: &[],
            // Homes crowd alleys, keep off squares, and spread outside dense districts.
            draw: HoldingDraw::Town {
                demand: SiteDemand::Housing,
                times: 1.,
                with_local_intensity: false,
                open_ground: None,
                frontage: &[
                    FrontageTimes::at(Frontage::Street(StreetKind::Alley), 1.35),
                    FrontageTimes::at(Frontage::Square, 0.72),
                    FrontageTimes::at(Frontage::NotDense, 1.45),
                ],
            },
        },
        HoldingUseFacts {
            entry: Entry::new(HoldingUse::WorkYard, "Work yard"),
            feature_kind: "work-yard",
            socials: &[
                Scaled::new(Tenements, 0.85),
                Scaled::new(Estates, 0.35),
                Scaled::new(Guild, 1.45),
                Scaled::new(Newcomers, 1.15),
                Scaled::new(FreeCommons, 0.90),
            ],
            unsocial: 0.90,
            lifts: &[UseLift {
                crafts: &[Craft::Fire],
                traits: &[DistrictTrait::FireHearth, DistrictTrait::PressureVault],
                factor: 1.45,
            }],
            styles: &[Scaled::new(StreetStyle::FoundrySpines, 1.30)],
            // Yards take the back lanes and alleys, away from squares.
            draw: HoldingDraw::Town {
                demand: SiteDemand::Work,
                times: 1.,
                with_local_intensity: false,
                open_ground: None,
                frontage: &[
                    FrontageTimes::at(Frontage::Square, 1.),
                    FrontageTimes::at(Frontage::Street(StreetKind::Alley), 1.20),
                    FrontageTimes::at(Frontage::Street(StreetKind::Lane), 1.20),
                ],
            },
        },
        HoldingUseFacts {
            entry: Entry::new(HoldingUse::Trading, "Trading lot"),
            feature_kind: "trading-lot",
            socials: &[
                Scaled::new(Tenements, 0.90),
                Scaled::new(Estates, 0.45),
                Scaled::new(Guild, 1.30),
                Scaled::new(Newcomers, 1.15),
                Scaled::new(FreeCommons, 0.95),
            ],
            unsocial: 0.85,
            lifts: &[],
            styles: &[],
            // Market squares and main-street corners strongly attract trading premises.
            draw: HoldingDraw::Town {
                demand: SiteDemand::Trade,
                times: 1.,
                with_local_intensity: false,
                open_ground: None,
                frontage: &[
                    FrontageTimes::at(Frontage::Square, 2.35),
                    FrontageTimes {
                        with_trade_intensity: true,
                        ..FrontageTimes::at(Frontage::MainCorner, 1.55)
                    },
                    FrontageTimes {
                        per_mixing: 0.35,
                        with_trade_intensity: true,
                        ..FrontageTimes::at(Frontage::Street(StreetKind::Principal), 1.15)
                    },
                    FrontageTimes::at(Frontage::Street(StreetKind::Alley), 0.28),
                    FrontageTimes {
                        with_trade_intensity: true,
                        ..FrontageTimes::at(Frontage::Any, 0.72)
                    },
                ],
            },
        },
        HoldingUseFacts {
            entry: Entry::new(HoldingUse::Civic, "Civic lot"),
            feature_kind: "civic-lot",
            socials: &[
                Scaled::new(Tenements, 0.65),
                Scaled::new(Estates, 0.90),
                Scaled::new(Guild, 1.15),
                Scaled::new(Newcomers, 0.70),
                Scaled::new(FreeCommons, 1.15),
            ],
            unsocial: 0.85,
            lifts: &[UseLift {
                crafts: &[Craft::Hallowed],
                traits: &[DistrictTrait::HallowedGround, DistrictTrait::AuroraSpire],
                factor: 1.55,
            }],
            styles: &[],
            draw: HoldingDraw::Town {
                demand: SiteDemand::Civic,
                times: 0.65,
                with_local_intensity: false,
                open_ground: None,
                frontage: &[
                    FrontageTimes::at(Frontage::Square, 2.10),
                    FrontageTimes::at(Frontage::Corner, 1.25),
                    FrontageTimes::at(Frontage::Street(StreetKind::Alley), 0.35),
                ],
            },
        },
        HoldingUseFacts {
            entry: Entry::new(HoldingUse::Court, "Court"),
            feature_kind: "court",
            socials: &[
                Scaled::new(Tenements, 1.50),
                Scaled::new(Estates, 0.45),
                Scaled::new(Guild, 0.90),
                Scaled::new(Newcomers, 0.95),
                Scaled::new(FreeCommons, 0.75),
            ],
            unsocial: 0.30,
            lifts: &[],
            styles: &[],
            // Courts open inside intense blocks.
            draw: HoldingDraw::Town {
                demand: SiteDemand::Civic,
                times: 0.22,
                with_local_intensity: true,
                open_ground: None,
                frontage: OPEN_FRONTAGE,
            },
        },
        HoldingUseFacts {
            entry: Entry::new(HoldingUse::Garden, "Garden"),
            feature_kind: "garden",
            socials: &[
                Scaled::new(Tenements, 0.20),
                Scaled::new(Estates, 1.95),
                Scaled::new(Guild, 0.55),
                Scaled::new(Newcomers, 0.45),
                Scaled::new(FreeCommons, 1.30),
            ],
            unsocial: 1.25,
            lifts: &[
                UseLift {
                    crafts: &[Craft::Greenwood],
                    traits: &[DistrictTrait::Greenwood],
                    factor: 1.55,
                },
                UseLift {
                    crafts: &[],
                    traits: &[DistrictTrait::Flood],
                    factor: 1.30,
                },
            ],
            styles: &[],
            draw: HoldingDraw::Town {
                demand: SiteDemand::Green,
                times: 1.,
                with_local_intensity: false,
                open_ground: Some(OpenGround {
                    control: OpenControl::Gardens,
                    measure: GroundMeasure::Fertility,
                    per_unit: 0.32,
                }),
                frontage: OPEN_FRONTAGE,
            },
        },
        HoldingUseFacts {
            entry: Entry::new(HoldingUse::Common, "Common"),
            feature_kind: "common",
            socials: &[
                Scaled::new(Tenements, 0.25),
                Scaled::new(Estates, 0.80),
                Scaled::new(Guild, 0.50),
                Scaled::new(Newcomers, 0.40),
                Scaled::new(FreeCommons, 1.35),
            ],
            unsocial: 0.95,
            lifts: &[
                UseLift {
                    crafts: &[Craft::Greenwood],
                    traits: &[DistrictTrait::Greenwood],
                    factor: 1.35,
                },
                UseLift {
                    crafts: &[],
                    traits: &[DistrictTrait::Flood],
                    factor: 1.40,
                },
            ],
            styles: &[],
            draw: HoldingDraw::Town {
                demand: SiteDemand::Green,
                times: 1.,
                with_local_intensity: false,
                open_ground: Some(OpenGround {
                    control: OpenControl::Commons,
                    measure: GroundMeasure::Woodland,
                    per_unit: 0.42,
                }),
                frontage: OPEN_FRONTAGE,
            },
        },
        farm_use(Entry::new(HoldingUse::Field, "Field"), "field"),
        farm_use(Entry::new(HoldingUse::Pasture, "Pasture"), "pasture"),
        farm_use(Entry::new(HoldingUse::Orchard, "Orchard"), "orchard"),
        farm_use(Entry::new(HoldingUse::Farmstead, "Farmstead"), "farmstead"),
    ],
};

/// Allocate a parcel's [`HoldingUse`]: farm tracts take the use their land gives, interior
/// courts become gardens or courts, and every other parcel draws among the town uses by its
/// site, street, demand and neighborhood.
pub fn allocate_holding_use(
    area: &Neighborhood,
    site: ParcelSiteContext,
    c: &HoldingControls,
    draw: Chance,
    p: Point,
) -> HoldingUse {
    if let Some(farm) = area.farm {
        return HoldingUse::of_farm(farm);
    }
    if site.interior_court {
        return if area.social == Some(SocialCharacter::Estates)
            || area.style == StreetStyle::GroveWeaving
        {
            HoldingUse::Garden
        } else {
            HoldingUse::Court
        };
    }
    draw.about(&p[0].to_le_bytes())
        .item(&HOLDING_USES, [p[1], 0.], &HoldingSite::new(area, site, c))
        .map_or(HoldingUse::Dwelling, |u| u.entry.key)
}

// ---------------------------------------------------------------------------
// Trades
// ---------------------------------------------------------------------------

/// Palette-swappable TTRPG trade or magic-craft specialty carried by economic or craft premises.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum TradeSpecialty {
    Smith,
    Carpenter,
    Baker,
    Weaver,
    Tanner,
    Potter,
    Chandler,
    Apothecary,
    Jeweler,
    Bookseller,
    Mercer,
    Shipwright,
    Provisioner,
    Tavern,
    Stables,
    FireForge,
    AuroraObservatory,
    PressureWorks,
    SaltRefinery,
    GreenwoodConservatory,
    VeilCuriosity,
    HallowedScriptorium,
}

impl TradeSpecialty {
    pub const ALL: [Self; 22] = [
        Self::Smith,
        Self::Carpenter,
        Self::Baker,
        Self::Weaver,
        Self::Tanner,
        Self::Potter,
        Self::Chandler,
        Self::Apothecary,
        Self::Jeweler,
        Self::Bookseller,
        Self::Mercer,
        Self::Shipwright,
        Self::Provisioner,
        Self::Tavern,
        Self::Stables,
        Self::FireForge,
        Self::AuroraObservatory,
        Self::PressureWorks,
        Self::SaltRefinery,
        Self::GreenwoodConservatory,
        Self::VeilCuriosity,
        Self::HallowedScriptorium,
    ];
}

/// One [`TradeSpecialty`] of [`TRADES`] — standing/nuisance influence, mixed-use
/// residential share, economy affinities, and optional magic-craft requirement.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TradeFacts {
    #[serde(flatten)]
    pub entry: Entry<TradeSpecialty>,
    /// The trade's name on published premises.
    pub published_as: &'static str,
    /// What its premises are occupied as.
    pub occupation: Occupation,
    /// Shift in its street's standing for each premises carrying it, on the nought-to-one
    /// standing scale.
    pub standing_delta: f64,
    /// Its pull on passing custom, nought to one.
    pub trade_draw: f64,
    /// How much noise, smoke and stench it makes, nought to one.
    pub nuisance: f64,
    /// Share of its premises lived in, nought to one.
    pub residential_share: f64,
    /// Least lot standing it seeks, nought to one.
    pub min_standing: f64,
    /// The craft whose practice or landscape the trade needs.
    pub craft: Option<Craft>,
    /// The settlement economies the trade serves.
    pub economies: &'static [Trade],
    /// Added to its weight as a signature trade under each street style.
    pub styles: &'static [Added<StreetStyle>],
    /// Added to its weight as a signature trade for each district trait present.
    pub traits: &'static [Added<DistrictTrait>],
    /// Multipliers on its weight by where the lot stands.
    pub frontage: TradeFrontage,
}

/// Multipliers on a trade's weight by where its lot stands.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TradeFrontage {
    /// Multiplier for a lot facing a square or holding a corner.
    pub square_or_corner: f64,
    /// Multiplier for any other lot.
    pub elsewhere: f64,
}
impl TradeFrontage {
    /// No preference between prime and ordinary lots.
    const EVEN: Self = Self {
        square_or_corner: 1.,
        elsewhere: 1.,
    };
}
impl TradeFacts {
    /// Whether a neighborhood practising `practised_craft` and holding `traits` practises
    /// the trade's craft or holds its landscape.
    fn craft_open(&self, practised_craft: Option<Craft>, traits: &[DistrictTrait]) -> bool {
        self.craft.is_none_or(|c| {
            practised_craft == Some(c) || traits.contains(&DistrictTrait::of_craft(c))
        })
    }
}
closed_catalogue!(TradeSpecialty, TradeFacts, TRADES);

/// Least standing a trade asks for to count as genteel: estates and guild quarters draw it
/// as a signature, and a lot above its least standing draws it the more.
const GENTEEL_STANDING: f64 = 0.30;
/// Social characters that draw genteel trades as signatures.
const GENTEEL_SOCIALS: &[SocialCharacter] = &[SocialCharacter::Estates, SocialCharacter::Guild];
/// Signature weight a craft trade starts from where its craft is open.
const SIGNATURE_CRAFT_WEIGHT: f64 = 3.2;
/// Signature weight a trade with no craft starts from.
const SIGNATURE_PLAIN_WEIGHT: f64 = 0.25;
/// Signature weight added where the trade serves the settlement's economy.
const SIGNATURE_ECONOMY_ADD: f64 = 1.65;
/// Signature weight added for a genteel trade in a quarter of [`GENTEEL_SOCIALS`].
const SIGNATURE_GENTEEL_ADD: f64 = 1.25;

/// What a neighborhood brings to the choice of its signature trades.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignatureGround {
    /// The magic craft the city practises, if any.
    pub practised_craft: Option<Craft>,
    /// The district traits the neighborhood holds.
    pub traits: Vec<DistrictTrait>,
    /// The trade its settlement's economy lives by, if any.
    pub economy_trade: Option<Trade>,
    /// The neighborhood's street style.
    pub style: StreetStyle,
    /// The neighborhood's social character; none in a standalone town.
    pub social: Option<SocialCharacter>,
}
impl SignatureGround {
    pub fn new(area: &Neighborhood, economy_trade: Option<Trade>) -> Self {
        Self {
            practised_craft: area.practised_craft,
            traits: area.traits.clone(),
            economy_trade,
            style: area.style,
            social: area.social,
        }
    }
}
impl Inputs for SignatureGround {
    fn typical() -> Self {
        Self {
            practised_craft: None,
            traits: Vec::new(),
            economy_trade: Some(Trade::Craft),
            style: StreetStyle::OrganicWeb,
            social: Some(SocialCharacter::Guild),
        }
    }
}
impl Weighed<SignatureGround> for TradeFacts {
    fn weight(&self, g: &SignatureGround) -> f64 {
        if !self.craft_open(g.practised_craft, &g.traits) {
            return 0.;
        }
        let mut w = if self.craft.is_some() {
            SIGNATURE_CRAFT_WEIGHT
        } else {
            SIGNATURE_PLAIN_WEIGHT
        };
        if g.economy_trade.is_some_and(|t| self.economies.contains(&t)) {
            w += SIGNATURE_ECONOMY_ADD;
        }
        w += added(self.styles, &g.style);
        if g.social.is_some_and(|s| GENTEEL_SOCIALS.contains(&s))
            && self.min_standing >= GENTEEL_STANDING
        {
            w += SIGNATURE_GENTEEL_ADD;
        }
        w + g.traits.iter().map(|t| added(self.traits, t)).sum::<f64>()
    }
}

/// Weight every trade a lot admits starts from.
const TRADE_BASE_WEIGHT: f64 = 0.35;
/// Weight added per unit of a trade's pull on custom.
const TRADE_PER_DRAW: f64 = 0.45;
/// Multiplier on a trade where the lot stands below the trade's least standing.
const BELOW_STANDING_TIMES: f64 = 0.20;
/// Multiplier added on a genteel trade per unit of standing the lot holds above the trade's
/// least.
const GENTEEL_PER_STANDING: f64 = 1.4;
/// Multiplier on one of the neighborhood's signature trades.
const SIGNATURE_TIMES: f64 = 2.35;
/// Multiplier on a trade serving the settlement's economy.
const ECONOMY_TIMES: f64 = 1.45;
/// Multiplier added per like trade already along the street, per unit of the clustering
/// control.
const CLUSTER_PER_PEER: f64 = 4.5;
/// Most like trades along a street that count toward clustering.
const CLUSTER_MOST_PEERS: f64 = 2.5;
/// Nuisance (nought to one) above which a trade is pushed off high-standing streets.
const NUISANCE_FROM: f64 = 0.4;
/// Lot standing above which nuisance trades are pushed away.
const NUISANCE_STANDING: f64 = 0.55;
/// Share of a nuisance trade's weight lost per unit of nuisance and of the order's standing
/// segregation.
const NUISANCE_PUSH: f64 = 0.75;
/// Least multiplier the nuisance push leaves.
const NUISANCE_LEAST_TIMES: f64 = 0.10;
/// Least weight any admitted trade keeps.
const TRADE_LEAST_WEIGHT: f64 = 0.02;

/// What a lot brings to the choice of the trade its premises carry.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TradeSite<'a> {
    /// The occupations the lot's use admits; a trade of another occupation is left out.
    pub allowed: Cow<'a, [Occupation]>,
    /// The lot's standing, blended from its own and its street's, nought to one.
    pub standing: f64,
    /// The trade clustering control: how strongly like trades gather along a street,
    /// nought to one.
    pub clustering: f64,
    /// The magic craft the city practises, if any.
    pub practised_craft: Option<Craft>,
    /// The district traits the neighborhood holds.
    pub traits: Cow<'a, [DistrictTrait]>,
    /// The neighborhood's signature trades.
    pub signatures: Cow<'a, [TradeSpecialty]>,
    /// The trade its settlement's economy lives by, if any.
    pub economy_trade: Option<Trade>,
    /// Trades already along the lot's street: one for each premises carrying the trade on
    /// it, and a part for each on a street meeting it. A trade not yet there is left out.
    pub street_trades: Cow<'a, [Level<TradeSpecialty>]>,
    /// How strongly the civic order sorts households by standing, nought to one.
    pub standing_segregation: f64,
    /// Whether the lot faces a square or holds a corner.
    pub square_or_corner: bool,
}
impl<'a> TradeSite<'a> {
    pub fn new(
        site: &PremisesSiteInput<'a>,
        allowed: &'a [Occupation],
        standing: f64,
        clustering: f64,
    ) -> Self {
        Self {
            allowed: Cow::Borrowed(allowed),
            standing,
            clustering,
            practised_craft: site.area.practised_craft,
            traits: Cow::Borrowed(site.area.traits.as_slice()),
            signatures: Cow::Borrowed(site.signatures),
            economy_trade: site.economy_trade,
            street_trades: Cow::Borrowed(site.street_trades),
            standing_segregation: site.area.posture.standing_segregation,
            square_or_corner: site.lot.square_facing || site.lot.corner,
        }
    }
}
impl Inputs for TradeSite<'static> {
    fn typical() -> Self {
        Self {
            allowed: Cow::Owned(vec![Occupation::Shop, Occupation::Inn]),
            standing: 0.5,
            clustering: PremisesControls::default().trade_clustering,
            practised_craft: None,
            traits: Cow::Owned(Vec::new()),
            signatures: Cow::Owned(vec![TradeSpecialty::Baker, TradeSpecialty::Weaver]),
            economy_trade: Some(Trade::Craft),
            street_trades: Cow::Owned(vec![Level::new(TradeSpecialty::Baker, 1.)]),
            standing_segregation: CivicOrder::CouncilOfElders
                .item()
                .posture
                .standing_segregation,
            square_or_corner: false,
        }
    }
}
impl Weighed<TradeSite<'_>> for TradeFacts {
    fn weight(&self, t: &TradeSite<'_>) -> f64 {
        if !t.allowed.contains(&self.occupation) || !self.craft_open(t.practised_craft, &t.traits) {
            return 0.;
        }
        let mut w = TRADE_BASE_WEIGHT + TRADE_PER_DRAW * self.trade_draw;
        if t.standing < self.min_standing {
            w *= BELOW_STANDING_TIMES;
        } else if self.min_standing >= GENTEEL_STANDING {
            w *= 1.0 + GENTEEL_PER_STANDING * (t.standing - self.min_standing);
        }
        if t.signatures.contains(&self.entry.key) {
            w *= SIGNATURE_TIMES;
        }
        if t.economy_trade
            .is_some_and(|tr| self.economies.contains(&tr))
        {
            w *= ECONOMY_TIMES;
        }
        // Street trade clustering: earlier shops/workshops along this street attract peers.
        let same_street = level(&t.street_trades, &self.entry.key);
        if same_street > 0.0 {
            w *= 1.0 + t.clustering * CLUSTER_PER_PEER * same_street.min(CLUSTER_MOST_PEERS);
        }
        // High-standing streets push high-nuisance workshops (tanners, heavy smithies) away.
        if self.nuisance > NUISANCE_FROM && t.standing > NUISANCE_STANDING {
            w *= (1.0 - NUISANCE_PUSH * self.nuisance * t.standing_segregation)
                .clamp(NUISANCE_LEAST_TIMES, 1.0);
        }
        w *= if t.square_or_corner {
            self.frontage.square_or_corner
        } else {
            self.frontage.elsewhere
        };
        w.max(TRADE_LEAST_WEIGHT)
    }
}

/// Trades a waterfront comb gathers on its quays.
const QUAYSIDE: &[Added<StreetStyle>] = &[Added::new(StreetStyle::WaterfrontComb, 1.8)];
/// Trades foundry spines gather in their yards.
const YARDSIDE: &[Added<StreetStyle>] = &[Added::new(StreetStyle::FoundrySpines, 1.7)];
/// Trades hallowed ground draws.
const HALLOWED: &[Added<DistrictTrait>] = &[Added::new(DistrictTrait::HallowedGround, 1.6)];

pub static TRADES: Catalogue<TradeFacts> = Catalogue {
    id: "trade-specialty",
    name: "Trades",
    about: "The trades a town's shops, workshops, stores and inns carry: their standing, \
            nuisance and pull on custom, the economies and crafts they serve, and where \
            they gather.",
    items: &[
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Smith, "Smith"),
            published_as: "smith",
            occupation: Occupation::Workshop,
            standing_delta: -0.06,
            trade_draw: 0.70,
            nuisance: 0.55,
            residential_share: 0.34,
            min_standing: 0.0,
            craft: None,
            economies: &[Trade::Ore, Trade::Craft],
            styles: YARDSIDE,
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Carpenter, "Carpenter"),
            published_as: "carpenter",
            occupation: Occupation::Workshop,
            standing_delta: -0.02,
            trade_draw: 0.55,
            nuisance: 0.30,
            residential_share: 0.36,
            min_standing: 0.0,
            craft: None,
            economies: &[Trade::Timber, Trade::Craft],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Baker, "Baker"),
            published_as: "baker",
            occupation: Occupation::Shop,
            standing_delta: 0.02,
            trade_draw: 0.80,
            nuisance: 0.12,
            residential_share: 0.42,
            min_standing: 0.0,
            craft: None,
            economies: &[Trade::Grain, Trade::Service],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Weaver, "Weaver"),
            published_as: "weaver",
            occupation: Occupation::Shop,
            standing_delta: 0.05,
            trade_draw: 0.72,
            nuisance: 0.08,
            residential_share: 0.44,
            min_standing: 0.12,
            craft: None,
            economies: &[Trade::Livestock, Trade::Craft],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Tanner, "Tanner"),
            published_as: "tanner",
            occupation: Occupation::Workshop,
            standing_delta: -0.22,
            trade_draw: 0.35,
            nuisance: 0.88,
            residential_share: 0.24,
            min_standing: 0.0,
            craft: None,
            economies: &[Trade::Livestock, Trade::Hunting],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Potter, "Potter"),
            published_as: "potter",
            occupation: Occupation::Workshop,
            standing_delta: -0.04,
            trade_draw: 0.52,
            nuisance: 0.35,
            residential_share: 0.36,
            min_standing: 0.0,
            craft: None,
            economies: &[Trade::Ore, Trade::Craft],
            styles: YARDSIDE,
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Chandler, "Chandler"),
            published_as: "chandler",
            occupation: Occupation::Shop,
            standing_delta: 0.03,
            trade_draw: 0.76,
            nuisance: 0.10,
            residential_share: 0.40,
            min_standing: 0.08,
            craft: None,
            economies: &[Trade::Fish, Trade::Transport, Trade::Service],
            styles: QUAYSIDE,
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Apothecary, "Apothecary"),
            published_as: "apothecary",
            occupation: Occupation::Shop,
            standing_delta: 0.11,
            trade_draw: 0.82,
            nuisance: 0.06,
            residential_share: 0.40,
            min_standing: 0.25,
            craft: None,
            economies: &[Trade::Service, Trade::Timber, Trade::Peat],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Jeweler, "Jeweler"),
            published_as: "jeweler",
            occupation: Occupation::Shop,
            standing_delta: 0.18,
            trade_draw: 0.90,
            nuisance: 0.0,
            residential_share: 0.36,
            min_standing: 0.46,
            craft: None,
            economies: &[Trade::Ore, Trade::Craft, Trade::Service],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Bookseller, "Bookseller"),
            published_as: "bookseller",
            occupation: Occupation::Shop,
            standing_delta: 0.16,
            trade_draw: 0.84,
            nuisance: 0.0,
            residential_share: 0.38,
            min_standing: 0.40,
            craft: None,
            economies: &[Trade::Service, Trade::Craft],
            styles: &[],
            traits: HALLOWED,
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Mercer, "Mercer"),
            published_as: "mercer",
            occupation: Occupation::Shop,
            standing_delta: 0.14,
            trade_draw: 0.92,
            nuisance: 0.0,
            residential_share: 0.38,
            min_standing: 0.34,
            craft: None,
            economies: &[Trade::Transport, Trade::Service, Trade::Livestock],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Shipwright, "Shipwright"),
            published_as: "shipwright",
            occupation: Occupation::Workshop,
            standing_delta: 0.02,
            trade_draw: 0.62,
            nuisance: 0.42,
            residential_share: 0.28,
            min_standing: 0.0,
            craft: None,
            economies: &[Trade::Fish, Trade::Timber, Trade::Transport],
            styles: QUAYSIDE,
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Provisioner, "Provisioner"),
            published_as: "provisioner",
            occupation: Occupation::Warehouse,
            standing_delta: 0.01,
            trade_draw: 0.65,
            nuisance: 0.18,
            residential_share: 0.18,
            min_standing: 0.0,
            craft: None,
            economies: &[Trade::Grain, Trade::Fish, Trade::Transport],
            styles: QUAYSIDE,
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Tavern, "Tavern and inn"),
            published_as: "tavern-inn",
            occupation: Occupation::Inn,
            standing_delta: 0.06,
            trade_draw: 0.95,
            nuisance: 0.16,
            residential_share: 0.68,
            min_standing: 0.0,
            craft: None,
            economies: &[Trade::Transport, Trade::Service, Trade::Grain],
            styles: &[],
            traits: &[],
            // Taverns seek the custom of squares and corners.
            frontage: TradeFrontage {
                square_or_corner: 1.65,
                elsewhere: 0.45,
            },
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::Stables, "Stables"),
            published_as: "stables",
            occupation: Occupation::Warehouse,
            standing_delta: -0.05,
            trade_draw: 0.58,
            nuisance: 0.48,
            residential_share: 0.16,
            min_standing: 0.0,
            craft: None,
            economies: &[Trade::Transport, Trade::Livestock],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::FireForge, "Fire forge"),
            published_as: "fire-forge",
            occupation: Occupation::Workshop,
            standing_delta: 0.06,
            trade_draw: 0.85,
            nuisance: 0.65,
            residential_share: 0.30,
            min_standing: 0.15,
            craft: Some(Craft::Fire),
            economies: &[Trade::Ore, Trade::Craft],
            styles: YARDSIDE,
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::AuroraObservatory, "Aurora observatory"),
            published_as: "aurora-observatory",
            occupation: Occupation::Institution,
            standing_delta: 0.22,
            trade_draw: 0.72,
            nuisance: 0.0,
            residential_share: 0.25,
            min_standing: 0.35,
            craft: Some(Craft::Aurora),
            economies: &[Trade::Service],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::PressureWorks, "Pressure works"),
            published_as: "pressure-works",
            occupation: Occupation::Workshop,
            standing_delta: 0.04,
            trade_draw: 0.78,
            nuisance: 0.45,
            residential_share: 0.26,
            min_standing: 0.10,
            craft: Some(Craft::Pressure),
            economies: &[Trade::Craft, Trade::Transport],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::SaltRefinery, "Salt refinery"),
            published_as: "salt-refinery",
            occupation: Occupation::Workshop,
            standing_delta: 0.05,
            trade_draw: 0.76,
            nuisance: 0.38,
            residential_share: 0.26,
            min_standing: 0.10,
            craft: Some(Craft::Salt),
            economies: &[Trade::Water, Trade::Ore, Trade::Craft],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(
                TradeSpecialty::GreenwoodConservatory,
                "Greenwood conservatory",
            ),
            published_as: "greenwood-conservatory",
            occupation: Occupation::Shop,
            standing_delta: 0.18,
            trade_draw: 0.80,
            nuisance: 0.0,
            residential_share: 0.38,
            min_standing: 0.25,
            craft: Some(Craft::Greenwood),
            economies: &[Trade::Timber, Trade::Service],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::VeilCuriosity, "Veil curiosity"),
            published_as: "veil-curiosity",
            occupation: Occupation::Shop,
            standing_delta: 0.08,
            trade_draw: 0.86,
            nuisance: 0.12,
            residential_share: 0.34,
            min_standing: 0.20,
            craft: Some(Craft::Veil),
            economies: &[Trade::Service, Trade::Craft],
            styles: &[],
            traits: &[],
            frontage: TradeFrontage::EVEN,
        },
        TradeFacts {
            entry: Entry::new(TradeSpecialty::HallowedScriptorium, "Hallowed scriptorium"),
            published_as: "hallowed-scriptorium",
            occupation: Occupation::Institution,
            standing_delta: 0.24,
            trade_draw: 0.75,
            nuisance: 0.0,
            residential_share: 0.28,
            min_standing: 0.30,
            craft: Some(Craft::Hallowed),
            economies: &[Trade::Service],
            styles: &[],
            traits: HALLOWED,
            frontage: TradeFrontage::EVEN,
        },
    ],
};

/// Draw a neighborhood's distinct signature trades (three in a district, two elsewhere)
/// from its local economy, practised magic craft, district traits, social character, and
/// street style.
pub fn draw_signature_trades(
    area: &Neighborhood,
    economy_trade: Option<Trade>,
    draw: Chance,
) -> Vec<TradeSpecialty> {
    let count = if area.district.is_some() { 3 } else { 2 };
    let ground = SignatureGround::new(area, economy_trade);
    draw.items(&TRADES, [7., 0.], &ground, count)
        .into_iter()
        .map(|t| t.entry.key)
        .collect()
}

// ---------------------------------------------------------------------------
// Premises
// ---------------------------------------------------------------------------

/// Declarative TTRPG building archetype mapped onto a published [`Occupation`] and [`Form`].
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum PremisesKind {
    Cottage,
    Farmhouse,
    Townhouse,
    RowTenement,
    CourtyardHouse,
    Manor,
    Outbuilding,
    Shopfront,
    CountingHouse,
    ArtisanWorkshop,
    Foundry,
    Storehouse,
    TavernInn,
    GrandInn,
    ShrineHall,
    Guildhall,
    CivicHall,
    AcademyHall,
    CraftSanctuary,
}
impl PremisesKind {
    pub const ALL: [Self; 19] = [
        Self::Cottage,
        Self::Farmhouse,
        Self::Townhouse,
        Self::RowTenement,
        Self::CourtyardHouse,
        Self::Manor,
        Self::Outbuilding,
        Self::Shopfront,
        Self::CountingHouse,
        Self::ArtisanWorkshop,
        Self::Foundry,
        Self::Storehouse,
        Self::TavernInn,
        Self::GrandInn,
        Self::ShrineHall,
        Self::Guildhall,
        Self::CivicHall,
        Self::AcademyHall,
        Self::CraftSanctuary,
    ];
}

/// One [`PremisesKind`] of [`PREMISES`]: architectural, coverage, occupancy, and standing
/// properties.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PremisesFacts {
    #[serde(flatten)]
    pub entry: Entry<PremisesKind>,
    /// The premises' name on published buildings.
    pub published_as: &'static str,
    /// What the premises are occupied as.
    pub occupation: Occupation,
    /// The building's form.
    pub form: Form,
    /// Its rank among premises of its occupation, one (plain) to three (grand).
    pub tier: u8,
    /// Target fraction of lot depth occupied by the main structure in dense vs open contexts.
    pub depth_share: f64,
    /// Share of the premises lived in, nought to one.
    pub residential_share: f64,
    /// Shift in its street's standing for each such premises, on the nought-to-one standing
    /// scale.
    pub standing_delta: f64,
    /// Least lot frontage it needs, in metres.
    pub min_frontage_m: f64,
    /// Least lot area it needs, in m².
    pub min_area_m2: f64,
    /// What draws a civic lot to house it as an institution.
    pub draw: PremisesDraw,
}
closed_catalogue!(PremisesKind, PremisesFacts, PREMISES);

/// What draws a civic lot to house premises as an institution.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PremisesDraw {
    /// Homes, shops, workshops, stores and inns: never an institution.
    NotInstitution,
    /// An institution: weighs `favoured` where any of `favoured_by` holds, and `otherwise`
    /// elsewhere.
    #[serde(rename_all = "camelCase")]
    Institution {
        /// What favours it; any one suffices.
        favoured_by: &'static [Favour],
        /// Weight where it is favoured.
        favoured: f64,
        /// Weight elsewhere; nought leaves it out.
        otherwise: f64,
    },
}
/// Something about a civic lot or its neighborhood that favours an institution.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Favour {
    /// The lot is prime: an anchor, facing a square, or a corner of good standing.
    PrimeLot,
    /// The town is governed under this civic order.
    Order(CivicOrder),
    /// The neighborhood has this social character.
    Social(SocialCharacter),
    /// The neighborhood holds this district trait.
    Trait(DistrictTrait),
    /// The city practises a magic craft.
    PractisedCraft,
    /// The lot stands at least `min_standing` (nought to one) and covers at least
    /// `min_area_m2` (m²).
    #[serde(rename_all = "camelCase")]
    GrandLot { min_standing: f64, min_area_m2: f64 },
}
impl Favour {
    fn holds(&self, i: &InstitutionSite<'_>) -> bool {
        match *self {
            Favour::PrimeLot => i.prime,
            Favour::Order(order) => i.civic_order == order,
            Favour::Social(social) => i.social == Some(social),
            Favour::Trait(t) => i.traits.contains(&t),
            Favour::PractisedCraft => i.practised_craft.is_some(),
            Favour::GrandLot {
                min_standing,
                min_area_m2,
            } => i.standing >= min_standing && i.lot_area_m2 >= min_area_m2,
        }
    }
}

/// What a civic lot brings to the choice of the institution it houses.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstitutionSite<'a> {
    /// Whether the lot is prime: an anchor, facing a square, or a corner of good standing.
    pub prime: bool,
    /// The lot's standing, blended from its own and its street's, nought to one.
    pub standing: f64,
    /// The lot's area, in m².
    pub lot_area_m2: f64,
    /// The civic order governing the town.
    pub civic_order: CivicOrder,
    /// The neighborhood's social character; none in a standalone town.
    pub social: Option<SocialCharacter>,
    /// The district traits the neighborhood holds.
    pub traits: Cow<'a, [DistrictTrait]>,
    /// The magic craft the city practises, if any.
    pub practised_craft: Option<Craft>,
}
impl<'a> InstitutionSite<'a> {
    pub fn new(site: &PremisesSiteInput<'a>, standing: f64, prime: bool) -> Self {
        Self {
            prime,
            standing,
            lot_area_m2: site.lot_area_m2,
            civic_order: site.area.civic_order,
            social: site.area.social,
            traits: Cow::Borrowed(site.area.traits.as_slice()),
            practised_craft: site.area.practised_craft,
        }
    }
}
impl Inputs for InstitutionSite<'static> {
    fn typical() -> Self {
        Self {
            prime: false,
            standing: 0.5,
            lot_area_m2: 120.,
            civic_order: CivicOrder::CouncilOfElders,
            social: Some(SocialCharacter::Guild),
            traits: Cow::Owned(Vec::new()),
            practised_craft: None,
        }
    }
}
impl Weighed<InstitutionSite<'_>> for PremisesFacts {
    fn weight(&self, i: &InstitutionSite<'_>) -> f64 {
        match self.draw {
            PremisesDraw::NotInstitution => 0.,
            PremisesDraw::Institution {
                favoured_by,
                favoured,
                otherwise,
            } => {
                if favoured_by.iter().any(|f| f.holds(i)) {
                    favoured
                } else {
                    otherwise
                }
            }
        }
    }
}

pub static PREMISES: Catalogue<PremisesFacts> = Catalogue {
    id: "premises",
    name: "Premises",
    about: "The buildings that stand on a town's lots, from cottages to guildhalls: their \
            occupation and form, how much of the lot they cover, who lives in them and the \
            standing they lend their street.",
    items: &[
        PremisesFacts {
            entry: Entry::new(PremisesKind::Cottage, "Cottage"),
            published_as: "cottage",
            occupation: Occupation::Home,
            form: Form::Detached,
            tier: 1,
            depth_share: 0.56,
            residential_share: 0.90,
            standing_delta: 0.0,
            min_frontage_m: 4.5,
            min_area_m2: 24.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::Farmhouse, "Farmhouse"),
            published_as: "farmhouse",
            occupation: Occupation::Home,
            form: Form::Detached,
            tier: 1,
            depth_share: 0.42,
            residential_share: 0.85,
            standing_delta: 0.02,
            min_frontage_m: 7.0,
            min_area_m2: 80.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::Townhouse, "Townhouse"),
            published_as: "townhouse",
            occupation: Occupation::Home,
            form: Form::RowHouse,
            tier: 2,
            depth_share: 0.84,
            residential_share: 0.90,
            standing_delta: 0.06,
            min_frontage_m: 4.5,
            min_area_m2: 24.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::RowTenement, "Row tenement"),
            published_as: "row-tenement",
            occupation: Occupation::Home,
            form: Form::Tenement,
            tier: 1,
            depth_share: 0.90,
            residential_share: 0.94,
            standing_delta: -0.05,
            min_frontage_m: 4.2,
            min_area_m2: 24.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::CourtyardHouse, "Courtyard house"),
            published_as: "courtyard-house",
            occupation: Occupation::Home,
            form: Form::CourtHouse,
            tier: 2,
            depth_share: 0.82,
            residential_share: 0.84,
            standing_delta: 0.16,
            min_frontage_m: 11.0,
            min_area_m2: 140.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::Manor, "Manor"),
            published_as: "manor",
            occupation: Occupation::Home,
            form: Form::Compound,
            tier: 3,
            depth_share: 0.62,
            residential_share: 0.72,
            standing_delta: 0.28,
            min_frontage_m: 14.0,
            min_area_m2: 260.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::Outbuilding, "Outbuilding"),
            published_as: "outbuilding",
            occupation: Occupation::Warehouse,
            form: Form::Detached,
            tier: 1,
            depth_share: 0.34,
            residential_share: 0.0,
            standing_delta: 0.0,
            min_frontage_m: 4.0,
            min_area_m2: 20.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::Shopfront, "Shopfront"),
            published_as: "shopfront",
            occupation: Occupation::Shop,
            form: Form::RowHouse,
            tier: 1,
            depth_share: 0.85,
            residential_share: 0.40,
            standing_delta: 0.04,
            min_frontage_m: 4.2,
            min_area_m2: 24.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::CountingHouse, "Counting house"),
            published_as: "counting-house",
            occupation: Occupation::Shop,
            form: Form::Hall,
            tier: 3,
            depth_share: 0.86,
            residential_share: 0.30,
            standing_delta: 0.22,
            min_frontage_m: 9.0,
            min_area_m2: 110.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::ArtisanWorkshop, "Artisan workshop"),
            published_as: "artisan-workshop",
            occupation: Occupation::Workshop,
            form: Form::Workshop,
            tier: 1,
            depth_share: 0.82,
            residential_share: 0.34,
            standing_delta: -0.02,
            min_frontage_m: 4.5,
            min_area_m2: 28.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::Foundry, "Foundry"),
            published_as: "foundry",
            occupation: Occupation::Workshop,
            form: Form::Compound,
            tier: 3,
            depth_share: 0.84,
            residential_share: 0.24,
            standing_delta: -0.08,
            min_frontage_m: 10.0,
            min_area_m2: 120.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::Storehouse, "Storehouse"),
            published_as: "storehouse",
            occupation: Occupation::Warehouse,
            form: Form::Compound,
            tier: 2,
            depth_share: 0.84,
            residential_share: 0.12,
            standing_delta: -0.03,
            min_frontage_m: 6.0,
            min_area_m2: 45.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::TavernInn, "Tavern inn"),
            published_as: "tavern-inn",
            occupation: Occupation::Inn,
            form: Form::Hall,
            tier: 2,
            depth_share: 0.84,
            residential_share: 0.68,
            standing_delta: 0.05,
            min_frontage_m: 6.0,
            min_area_m2: 50.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::GrandInn, "Grand inn"),
            published_as: "grand-inn",
            occupation: Occupation::Inn,
            form: Form::CourtHouse,
            tier: 3,
            depth_share: 0.86,
            residential_share: 0.72,
            standing_delta: 0.18,
            min_frontage_m: 10.0,
            min_area_m2: 130.,
            draw: PremisesDraw::NotInstitution,
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::ShrineHall, "Shrine hall"),
            published_as: "shrine-hall",
            occupation: Occupation::Institution,
            form: Form::Hall,
            tier: 2,
            depth_share: 0.72,
            residential_share: 0.14,
            standing_delta: 0.18,
            min_frontage_m: 6.0,
            min_area_m2: 55.,
            draw: PremisesDraw::Institution {
                favoured_by: &[
                    Favour::Order(CivicOrder::Theocracy),
                    Favour::Trait(DistrictTrait::HallowedGround),
                ],
                favoured: 2.4,
                otherwise: 1.0,
            },
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::Guildhall, "Guildhall"),
            published_as: "guildhall",
            occupation: Occupation::Institution,
            form: Form::Hall,
            tier: 3,
            depth_share: 0.82,
            residential_share: 0.12,
            standing_delta: 0.24,
            min_frontage_m: 9.0,
            min_area_m2: 110.,
            draw: PremisesDraw::Institution {
                favoured_by: &[
                    Favour::Order(CivicOrder::MerchantCouncil),
                    Favour::Order(CivicOrder::Democracy),
                    Favour::Social(SocialCharacter::Guild),
                ],
                favoured: 2.2,
                otherwise: 0.7,
            },
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::CivicHall, "Civic hall"),
            published_as: "civic-hall",
            occupation: Occupation::Institution,
            form: Form::Hall,
            tier: 3,
            depth_share: 0.80,
            residential_share: 0.10,
            standing_delta: 0.26,
            min_frontage_m: 9.0,
            min_area_m2: 110.,
            draw: PremisesDraw::Institution {
                favoured_by: &[Favour::PrimeLot],
                favoured: 2.0,
                otherwise: 0.8,
            },
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::AcademyHall, "Academy hall"),
            published_as: "academy-hall",
            occupation: Occupation::Institution,
            form: Form::CourtHouse,
            tier: 3,
            depth_share: 0.78,
            residential_share: 0.24,
            standing_delta: 0.24,
            min_frontage_m: 10.0,
            min_area_m2: 120.,
            draw: PremisesDraw::Institution {
                favoured_by: &[Favour::GrandLot {
                    min_standing: 0.55,
                    min_area_m2: 110.,
                }],
                favoured: 1.2,
                otherwise: 0.35,
            },
        },
        PremisesFacts {
            entry: Entry::new(PremisesKind::CraftSanctuary, "Craft sanctuary"),
            published_as: "craft-sanctuary",
            occupation: Occupation::Institution,
            form: Form::Hall,
            tier: 3,
            depth_share: 0.78,
            residential_share: 0.20,
            standing_delta: 0.22,
            min_frontage_m: 7.5,
            min_area_m2: 80.,
            draw: PremisesDraw::Institution {
                favoured_by: &[Favour::PractisedCraft],
                favoured: 2.1,
                otherwise: 0.,
            },
        },
    ],
};

/// Site-level context passed into [`select_premises`] during priority siting.
pub struct PremisesSiteInput<'a> {
    pub lot: &'a Holding,
    pub area: &'a Neighborhood,
    pub lot_area_m2: f64,
    pub local_standing: f64,
    /// Trades already along the lot's street; a trade not yet there is left out.
    pub street_trades: &'a [Level<TradeSpecialty>],
    pub signatures: &'a [TradeSpecialty],
    pub economy_trade: Option<Trade>,
    pub anchor: bool,
    pub dense_urban: bool,
}

/// Resolved premises assignment for one holding.
#[derive(Clone, Copy, Debug)]
pub struct PremisesChoice {
    pub kind: PremisesKind,
    pub trade: Option<TradeSpecialty>,
    pub occupation: Occupation,
    pub form: Form,
    pub tier: u8,
}
impl PremisesChoice {
    /// `kind` as its catalogue item builds it, carrying `trade`.
    fn built(kind: PremisesKind, trade: Option<TradeSpecialty>) -> Self {
        let item = kind.item();
        Self {
            kind,
            trade,
            occupation: item.occupation,
            form: item.form,
            tier: item.tier,
        }
    }
}

/// Select a premises archetype and optional trade specialty from holding use, standing field,
/// street trade clustering, signature trades, and tier elevation on prime sites.
pub fn select_premises(
    site: &PremisesSiteInput<'_>,
    c: &PremisesControls,
    forced_use: Option<Occupation>,
    local: Chance,
) -> Option<PremisesChoice> {
    let lot = site.lot;
    let eff_standing = (0.55 * lot.standing + 0.45 * site.local_standing).clamp(0.02, 0.98);
    let prime = site.anchor || lot.square_facing || (lot.corner && eff_standing >= 0.56);

    if let Some(occ) = forced_use {
        return Some(resolve_forced_occupation(
            site,
            occ,
            eff_standing,
            prime,
            c,
            local,
        ));
    }

    match lot.use_kind {
        HoldingUse::Farmstead => Some(PremisesChoice::built(PremisesKind::Farmhouse, None)),
        HoldingUse::Dwelling => Some(select_residential(site, eff_standing, prime, c, local)),
        HoldingUse::Trading => Some(select_commercial(site, eff_standing, prime, c, local)),
        HoldingUse::WorkYard => Some(select_workyard(site, eff_standing, prime, c, local)),
        HoldingUse::Civic => Some(select_civic(site, eff_standing, prime, local)),
        _ => None,
    }
}

fn select_residential(
    site: &PremisesSiteInput<'_>,
    eff_standing: f64,
    prime: bool,
    c: &PremisesControls,
    local: Chance,
) -> PremisesChoice {
    let lot = site.lot;
    let area = site.area;
    let kind = if !site.dense_urban {
        if area.social == Some(SocialCharacter::Estates)
            && site.lot_area_m2 >= 260.
            && (eff_standing >= 0.62 || prime)
        {
            PremisesKind::Manor
        } else if site.lot_area_m2 >= 160. && eff_standing >= 0.58 && lot.frontage_m >= 11. {
            PremisesKind::CourtyardHouse
        } else {
            PremisesKind::Cottage
        }
    } else if site.lot_area_m2 >= 260.
        && lot.frontage_m >= 13.
        && (eff_standing >= 0.72
            || (area.social == Some(SocialCharacter::Estates) && eff_standing >= 0.58))
    {
        PremisesKind::Manor
    } else if site.lot_area_m2 >= 140.
        && lot.frontage_m >= 10.5
        && (eff_standing >= 0.60 || (prime && eff_standing >= 0.52))
    {
        PremisesKind::CourtyardHouse
    } else if (area.social == Some(SocialCharacter::Tenements)
        || area.demand.density >= 0.76
        || eff_standing < 0.36)
        && c.height >= 0.30
        && local.unit([2.1, 3.7]) < 0.72
    {
        PremisesKind::RowTenement
    } else {
        PremisesKind::Townhouse
    };
    PremisesChoice::built(kind, None)
}

fn select_commercial(
    site: &PremisesSiteInput<'_>,
    eff_standing: f64,
    prime: bool,
    c: &PremisesControls,
    local: Chance,
) -> PremisesChoice {
    let trade = draw_trade_for_site(
        site,
        &[Occupation::Shop, Occupation::Inn],
        eff_standing,
        c.trade_clustering,
        local,
    );
    let kind = if trade == TradeSpecialty::Tavern {
        if prime && site.lot_area_m2 >= 120. && eff_standing >= 0.50 {
            PremisesKind::GrandInn
        } else {
            PremisesKind::TavernInn
        }
    } else if prime && site.lot_area_m2 >= 110. && eff_standing >= 0.58 {
        PremisesKind::CountingHouse
    } else {
        PremisesKind::Shopfront
    };
    let mut choice = PremisesChoice::built(kind, Some(trade));
    if !site.dense_urban && kind == PremisesKind::Shopfront {
        choice.form = Form::Detached;
    }
    choice
}

fn select_workyard(
    site: &PremisesSiteInput<'_>,
    eff_standing: f64,
    prime: bool,
    c: &PremisesControls,
    local: Chance,
) -> PremisesChoice {
    let trade = draw_trade_for_site(
        site,
        &[Occupation::Workshop, Occupation::Warehouse],
        eff_standing,
        c.trade_clustering,
        local,
    );
    let kind = if trade.item().occupation == Occupation::Warehouse {
        PremisesKind::Storehouse
    } else if (prime || site.lot_area_m2 >= 135.)
        && matches!(
            trade,
            TradeSpecialty::Smith | TradeSpecialty::FireForge | TradeSpecialty::PressureWorks
        )
    {
        PremisesKind::Foundry
    } else {
        PremisesKind::ArtisanWorkshop
    };
    PremisesChoice::built(kind, Some(trade))
}

fn select_civic(
    site: &PremisesSiteInput<'_>,
    eff_standing: f64,
    prime: bool,
    local: Chance,
) -> PremisesChoice {
    let institution = InstitutionSite::new(site, eff_standing, prime);
    let kind = local
        .item(&PREMISES, [4.3, 0.], &institution)
        .map_or(PremisesKind::CivicHall, |p| p.entry.key);
    // A craft sanctuary houses the craft's own institution, where the craft has one.
    let trade = (kind == PremisesKind::CraftSanctuary)
        .then(|| {
            TRADES
                .iter()
                .find(|t| {
                    t.occupation == Occupation::Institution
                        && t.craft.is_some()
                        && t.craft == site.area.practised_craft
                })
                .map(|t| t.entry.key)
        })
        .flatten();
    let mut choice = PremisesChoice::built(kind, trade);
    choice.occupation = Occupation::Institution;
    choice
}

fn resolve_forced_occupation(
    site: &PremisesSiteInput<'_>,
    occ: Occupation,
    eff_standing: f64,
    prime: bool,
    c: &PremisesControls,
    local: Chance,
) -> PremisesChoice {
    match occ {
        Occupation::Home => select_residential(site, eff_standing, prime, c, local),
        Occupation::Shop => {
            let trade = draw_trade_for_site(
                site,
                &[Occupation::Shop],
                eff_standing,
                c.trade_clustering,
                local,
            );
            let kind = if prime && site.lot_area_m2 >= 110. {
                PremisesKind::CountingHouse
            } else {
                PremisesKind::Shopfront
            };
            PremisesChoice::built(kind, Some(trade))
        }
        Occupation::Inn => {
            let kind = if prime && site.lot_area_m2 >= 120. {
                PremisesKind::GrandInn
            } else {
                PremisesKind::TavernInn
            };
            PremisesChoice::built(kind, Some(TradeSpecialty::Tavern))
        }
        Occupation::Workshop => {
            let trade = draw_trade_for_site(
                site,
                &[Occupation::Workshop],
                eff_standing,
                c.trade_clustering,
                local,
            );
            PremisesChoice::built(PremisesKind::ArtisanWorkshop, Some(trade))
        }
        Occupation::Warehouse => {
            let trade = draw_trade_for_site(
                site,
                &[Occupation::Warehouse],
                eff_standing,
                c.trade_clustering,
                local,
            );
            PremisesChoice::built(PremisesKind::Storehouse, Some(trade))
        }
        Occupation::Institution => select_civic(site, eff_standing, prime, local),
    }
}

fn draw_trade_for_site(
    site: &PremisesSiteInput<'_>,
    allowed: &[Occupation],
    eff_standing: f64,
    clustering: f64,
    local: Chance,
) -> TradeSpecialty {
    let ground = TradeSite::new(site, allowed, eff_standing, clustering);
    local
        .item(&TRADES, [9.1, 0.], &ground)
        .map_or(TradeSpecialty::Baker, |t| t.entry.key)
}

// ---------------------------------------------------------------------------
// Services
// ---------------------------------------------------------------------------

impl ServiceKind {
    pub const ALL: [Self; 10] = [
        Self::Well,
        Self::Mill,
        Self::Market,
        Self::Workshop,
        Self::Sanitation,
        Self::Shrine,
        Self::School,
        Self::Common,
        Self::Watchpost,
        Self::CraftWard,
    ];
}

/// One [`ServiceKind`] of [`SERVICES`] in `local-works`: physical catchment, population
/// support, spacing, and role metadata, so identical urban checklists never stamp onto
/// hamlets or every city block.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceFacts {
    #[serde(flatten)]
    pub entry: Entry<ServiceKind>,
    /// Published feature kind.
    pub feature_kind: &'static str,
    /// Multiplier applied to `ServiceControls::walk_m` for this facility's service catchment.
    pub reach_mult: f64,
    /// Baseline population/activity demand required to justify one facility at neutral coverage.
    pub base_need: f64,
    /// Minimum separation (m) from any existing facility of the same kind.
    pub min_spacing_m: f64,
    /// Minimum local urban density required (`0.0` = allowed in hamlets/villages).
    pub min_density: f64,
    /// Minimum settlement/area wealth required (`0.0` = unrestricted).
    pub min_wealth: f64,
    /// What draws the service to a lot and a neighborhood.
    pub draw: ServiceDraw,
}
closed_catalogue!(ServiceKind, ServiceFacts, SERVICES);

/// What draws a service to a lot and its neighborhood, as one multiplier: its frontage
/// tiers, times each favour that holds, times each rise.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDraw {
    /// Its multiplier by the lot's frontage, where frontage matters to it.
    pub frontage: Option<ServiceFrontage>,
    /// Multipliers that apply where any of their conditions holds.
    pub favours: &'static [ServiceFavour],
    /// Multipliers that rise with a measure of the town.
    pub rises: &'static [ServiceRise],
}
/// A service's multiplier on a lot facing a square, on a corner, or elsewhere.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceFrontage {
    pub square: f64,
    pub corner: f64,
    pub elsewhere: f64,
}
/// A multiplier on a service where any of its conditions holds; one elsewhere.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceFavour {
    pub when: &'static [ServiceWhen],
    pub times: f64,
}
/// A condition of a lot or its neighborhood that favours a service.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ServiceWhen {
    /// The lot faces a square.
    SquareFacing,
    /// The lot stands on a corner.
    Corner,
    /// The lot is held for this use.
    Use(HoldingUse),
    /// The lot's building houses these premises.
    Premises(PremisesKind),
    /// The neighborhood has this social character.
    Social(SocialCharacter),
    /// The neighborhood has this trait.
    Trait(DistrictTrait),
    /// The town keeps this civic order.
    Order(CivicOrder),
    /// The neighborhood is planned at least this much, nought to one.
    PlannedAtLeast(f64),
}
/// A multiplier of `base` plus `per_unit` for each unit of a measure.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceRise {
    pub measure: ServiceMeasure,
    pub base: f64,
    pub per_unit: f64,
}
/// A measure of a town a service rises with.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ServiceMeasure {
    /// The town's civic demand control, nought to one.
    CivicDemand,
    /// How fortified the neighborhood stands, nought to one.
    Fortification,
}
const NO_SERVICE_DRAW: ServiceDraw = ServiceDraw {
    frontage: None,
    favours: &[],
    rises: &[],
};

impl ServiceFacts {
    /// Civic/social/premises affinity multiplier for siting this service on `lot` with its
    /// optional [`Building`]. Never branches on district IDs.
    pub fn affinity(
        &self,
        area: &Neighborhood,
        lot: &Holding,
        building: Option<&Building>,
        c: &ServiceControls,
    ) -> f64 {
        let premises = building.and_then(|b| b.premises_kind);
        let holds = |when: &ServiceWhen| match *when {
            ServiceWhen::SquareFacing => lot.square_facing,
            ServiceWhen::Corner => lot.corner,
            ServiceWhen::Use(u) => lot.use_kind == u,
            ServiceWhen::Premises(p) => premises == Some(p),
            ServiceWhen::Social(s) => area.social == Some(s),
            ServiceWhen::Trait(t) => area.traits.contains(&t),
            ServiceWhen::Order(o) => area.civic_order == o,
            ServiceWhen::PlannedAtLeast(least) => area.posture.planned_order >= least,
        };
        let d = &self.draw;
        let mut times = d.frontage.map_or(1., |f| {
            if lot.square_facing {
                f.square
            } else if lot.corner {
                f.corner
            } else {
                f.elsewhere
            }
        });
        for favour in d.favours {
            if favour.when.iter().any(holds) {
                times *= favour.times;
            }
        }
        for rise in d.rises {
            let measure = match rise.measure {
                ServiceMeasure::CivicDemand => c.civic,
                ServiceMeasure::Fortification => area.posture.fortification,
            };
            times *= rise.base + rise.per_unit * measure;
        }
        times
    }
}

pub static SERVICES: Catalogue<ServiceFacts> = Catalogue {
    id: "service",
    name: "Local services",
    about: "The everyday works a neighborhood keeps where its people need them: wells, \
            mills, markets, shrines, schools, watchhouses and the rest, each with the reach \
            it serves and the need that justifies it.",
    items: &[
        ServiceFacts {
            entry: Entry::new(ServiceKind::Well, "Well"),
            feature_kind: "well",
            reach_mult: 0.65,
            base_need: 32.0,
            min_spacing_m: 95.0,
            min_density: 0.0,
            min_wealth: 0.0,
            draw: ServiceDraw {
                favours: &[
                    ServiceFavour {
                        when: &[
                            ServiceWhen::SquareFacing,
                            ServiceWhen::Use(HoldingUse::Court),
                        ],
                        times: 1.55,
                    },
                    ServiceFavour {
                        when: &[ServiceWhen::Social(Tenements)],
                        times: 1.30,
                    },
                    ServiceFavour {
                        when: &[ServiceWhen::Trait(DistrictTrait::Spring)],
                        times: 1.50,
                    },
                ],
                ..NO_SERVICE_DRAW
            },
        },
        ServiceFacts {
            entry: Entry::new(ServiceKind::Mill, "Mill"),
            feature_kind: "mill",
            reach_mult: 2.35,
            base_need: 120.0,
            min_spacing_m: 320.0,
            min_density: 0.0,
            min_wealth: 0.0,
            draw: ServiceDraw {
                favours: &[ServiceFavour {
                    when: &[
                        ServiceWhen::Premises(PremisesKind::Foundry),
                        ServiceWhen::Premises(PremisesKind::ArtisanWorkshop),
                    ],
                    times: 1.25,
                }],
                ..NO_SERVICE_DRAW
            },
        },
        ServiceFacts {
            entry: Entry::new(ServiceKind::Market, "Market"),
            feature_kind: "market",
            reach_mult: 1.95,
            base_need: 240.0,
            min_spacing_m: 290.0,
            min_density: 0.16,
            min_wealth: 0.12,
            draw: ServiceDraw {
                frontage: Some(ServiceFrontage {
                    square: 2.40,
                    corner: 1.35,
                    elsewhere: 0.65,
                }),
                favours: &[
                    ServiceFavour {
                        when: &[
                            ServiceWhen::Premises(PremisesKind::CountingHouse),
                            ServiceWhen::Premises(PremisesKind::GrandInn),
                        ],
                        times: 1.45,
                    },
                    ServiceFavour {
                        when: &[
                            ServiceWhen::Order(CivicOrder::MerchantCouncil),
                            ServiceWhen::Social(Guild),
                        ],
                        times: 1.35,
                    },
                ],
                rises: &[],
            },
        },
        ServiceFacts {
            entry: Entry::new(ServiceKind::Workshop, "Public workshop"),
            feature_kind: "public-workshop",
            reach_mult: 1.75,
            base_need: 210.0,
            min_spacing_m: 260.0,
            min_density: 0.22,
            min_wealth: 0.0,
            draw: ServiceDraw {
                favours: &[
                    ServiceFavour {
                        when: &[
                            ServiceWhen::Premises(PremisesKind::Guildhall),
                            ServiceWhen::Premises(PremisesKind::Foundry),
                        ],
                        times: 1.85,
                    },
                    ServiceFavour {
                        when: &[ServiceWhen::Social(Guild)],
                        times: 1.40,
                    },
                ],
                ..NO_SERVICE_DRAW
            },
        },
        ServiceFacts {
            entry: Entry::new(ServiceKind::Sanitation, "Sanitation"),
            feature_kind: "sanitation",
            reach_mult: 1.05,
            base_need: 140.0,
            min_spacing_m: 155.0,
            min_density: 0.52,
            min_wealth: 0.0,
            draw: ServiceDraw {
                favours: &[
                    ServiceFavour {
                        when: &[ServiceWhen::Social(Tenements)],
                        times: 1.45,
                    },
                    ServiceFavour {
                        when: &[ServiceWhen::PlannedAtLeast(0.55)],
                        times: 1.25,
                    },
                ],
                ..NO_SERVICE_DRAW
            },
        },
        ServiceFacts {
            entry: Entry::new(ServiceKind::Shrine, "Shrine"),
            feature_kind: "shrine",
            reach_mult: 1.65,
            base_need: 150.0,
            min_spacing_m: 240.0,
            min_density: 0.0,
            min_wealth: 0.0,
            draw: ServiceDraw {
                favours: &[
                    ServiceFavour {
                        when: &[ServiceWhen::Premises(PremisesKind::ShrineHall)],
                        times: 2.20,
                    },
                    ServiceFavour {
                        when: &[ServiceWhen::SquareFacing],
                        times: 1.30,
                    },
                    ServiceFavour {
                        when: &[
                            ServiceWhen::Order(CivicOrder::Theocracy),
                            ServiceWhen::Trait(DistrictTrait::HallowedGround),
                        ],
                        times: 1.65,
                    },
                ],
                ..NO_SERVICE_DRAW
            },
        },
        ServiceFacts {
            entry: Entry::new(ServiceKind::School, "School"),
            feature_kind: "school",
            reach_mult: 2.50,
            base_need: 420.0,
            min_spacing_m: 380.0,
            min_density: 0.35,
            min_wealth: 0.28,
            draw: ServiceDraw {
                frontage: None,
                favours: &[
                    ServiceFavour {
                        when: &[ServiceWhen::Premises(PremisesKind::AcademyHall)],
                        times: 2.40,
                    },
                    ServiceFavour {
                        when: &[
                            ServiceWhen::Premises(PremisesKind::CivicHall),
                            ServiceWhen::Premises(PremisesKind::Guildhall),
                        ],
                        times: 1.20,
                    },
                    ServiceFavour {
                        when: &[ServiceWhen::Social(Estates), ServiceWhen::Social(Guild)],
                        times: 1.30,
                    },
                ],
                rises: &[ServiceRise {
                    measure: ServiceMeasure::CivicDemand,
                    base: 0.75,
                    per_unit: 0.55,
                }],
            },
        },
        ServiceFacts {
            entry: Entry::new(ServiceKind::Common, "Meeting ground"),
            feature_kind: "meeting-ground",
            reach_mult: 1.50,
            base_need: 55.0,
            min_spacing_m: 210.0,
            min_density: 0.0,
            min_wealth: 0.0,
            draw: ServiceDraw {
                favours: &[
                    ServiceFavour {
                        when: &[ServiceWhen::SquareFacing],
                        times: 2.00,
                    },
                    ServiceFavour {
                        when: &[
                            ServiceWhen::Order(CivicOrder::Freehold),
                            ServiceWhen::Order(CivicOrder::CouncilOfElders),
                            ServiceWhen::Order(CivicOrder::Democracy),
                            ServiceWhen::Social(FreeCommons),
                        ],
                        times: 1.45,
                    },
                ],
                ..NO_SERVICE_DRAW
            },
        },
        // A neighborhood's watch keeps a watchhouse; the key keeps its stored name.
        ServiceFacts {
            entry: Entry::new(ServiceKind::Watchpost, "Watchhouse"),
            feature_kind: "watchhouse",
            reach_mult: 2.00,
            base_need: 160.0,
            min_spacing_m: 280.0,
            min_density: 0.14,
            min_wealth: 0.0,
            draw: ServiceDraw {
                frontage: None,
                favours: &[
                    ServiceFavour {
                        when: &[ServiceWhen::Premises(PremisesKind::CivicHall)],
                        times: 1.45,
                    },
                    ServiceFavour {
                        when: &[
                            ServiceWhen::Order(CivicOrder::Autocracy),
                            ServiceWhen::Order(CivicOrder::PrincelySeat),
                            ServiceWhen::Order(CivicOrder::SlaveHolding),
                        ],
                        times: 1.35,
                    },
                ],
                rises: &[ServiceRise {
                    measure: ServiceMeasure::Fortification,
                    base: 0.65,
                    per_unit: 1.15,
                }],
            },
        },
        ServiceFacts {
            entry: Entry::new(ServiceKind::CraftWard, "Craft ward"),
            feature_kind: "craft-ward",
            reach_mult: 1.85,
            base_need: 110.0,
            min_spacing_m: 270.0,
            min_density: 0.0,
            min_wealth: 0.0,
            draw: ServiceDraw {
                favours: &[
                    ServiceFavour {
                        when: &[ServiceWhen::Premises(PremisesKind::CraftSanctuary)],
                        times: 2.40,
                    },
                    ServiceFavour {
                        when: &[ServiceWhen::SquareFacing, ServiceWhen::Corner],
                        times: 1.35,
                    },
                ],
                ..NO_SERVICE_DRAW
            },
        },
    ],
};

/// The magic craft evidenced in a neighborhood: the city's practised craft, or the craft of
/// an active magic [`DistrictTrait`]. `None` on non-magical towns and districts.
pub fn evidenced_local_craft(area: &Neighborhood) -> Option<Craft> {
    area.practised_craft
        .or_else(|| area.traits.iter().find_map(|t| t.item().craft()))
}
