//! Declarative street-layout catalogue: street hierarchy tiers, physical grade/crossing
//! bounds, coupled street-plan styles, and continuous demand/posture grain profiles.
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
    urban::{CivicOrder, DistrictTrait, SocialCharacter},
};
use serde::{Deserialize, Serialize};
use std::f64::consts::FRAC_PI_4;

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

/// Declarative physical specification for one tier of the metric street hierarchy.
#[derive(Clone, Copy, Debug)]
pub struct StreetTierSpec {
    pub kind: StreetKind,
    /// Published catalogue kind on the `"roads"` layer.
    pub label: &'static str,
    /// Multiplier applied to `StreetControls::width_m`.
    pub width_share: f64,
    /// Maximum sustained longitudinal grade for this tier (vehicle or pedestrian).
    pub max_grade: f64,
    /// Lateral curvature amplitude as a share of link length on organic ground.
    pub curve_share: f64,
    /// Whether this tier may span rivers via a full bridge (otherwise fords / footbridges).
    pub bridge_eligible: bool,
}

pub const STREET_TIERS: [StreetTierSpec; 5] = [
    StreetTierSpec {
        kind: StreetKind::Principal,
        label: "thoroughfare",
        width_share: 1.55,
        max_grade: 0.14,
        curve_share: 0.09,
        bridge_eligible: true,
    },
    StreetTierSpec {
        kind: StreetKind::Street,
        label: "street",
        width_share: 1.05,
        max_grade: 0.16,
        curve_share: 0.11,
        bridge_eligible: true,
    },
    StreetTierSpec {
        kind: StreetKind::Lane,
        label: "lane",
        width_share: 0.68,
        max_grade: 0.20,
        curve_share: 0.15,
        bridge_eligible: true,
    },
    StreetTierSpec {
        kind: StreetKind::Alley,
        label: "alley",
        width_share: 0.42,
        max_grade: MAX_STAIRS_GRADE,
        curve_share: 0.08,
        bridge_eligible: true,
    },
    StreetTierSpec {
        kind: StreetKind::Track,
        label: "track",
        width_share: 0.52,
        max_grade: 0.22,
        curve_share: 0.20,
        bridge_eligible: false,
    },
];

pub fn street_tier_spec(kind: StreetKind) -> &'static StreetTierSpec {
    STREET_TIERS
        .iter()
        .find(|s| s.kind == kind)
        .unwrap_or(&STREET_TIERS[1])
}

/// Distinct street-plan style selected from existing civic, social, craft, trait, and
/// physical-site identifiers. Every style drives the same continuous street grower via
/// declarative tensor weights, branching kinematics, and open-space expression.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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

/// Geometric silhouette and naming family for open spaces formed within a street style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// Declarative tensor, growth-kinematics, and open-space parameters for one [`StreetStyle`].
#[derive(Clone, Copy, Debug)]
pub struct StreetStyleSpec {
    pub kind: StreetStyle,
    pub label: &'static str,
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
}

pub const STREET_STYLES: [StreetStyleSpec; 8] = [
    StreetStyleSpec {
        kind: StreetStyle::FormalOrthogonal,
        label: "formal-orthogonal",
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
    },
    StreetStyleSpec {
        kind: StreetStyle::RadialCompass,
        label: "radial-compass",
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
    },
    StreetStyleSpec {
        kind: StreetStyle::OrganicWeb,
        label: "organic-web",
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
    },
    StreetStyleSpec {
        kind: StreetStyle::TerracedHillside,
        label: "terraced-hillside",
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
    },
    StreetStyleSpec {
        kind: StreetStyle::WaterfrontComb,
        label: "waterfront-comb",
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
    },
    StreetStyleSpec {
        kind: StreetStyle::GroveWeaving,
        label: "grove-weaving",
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
    },
    StreetStyleSpec {
        kind: StreetStyle::VeilFractured,
        label: "veil-fractured",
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
    },
    StreetStyleSpec {
        kind: StreetStyle::FoundrySpines,
        label: "foundry-spines",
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
    },
];

pub fn street_style_spec(style: StreetStyle) -> &'static StreetStyleSpec {
    STREET_STYLES
        .iter()
        .find(|s| s.kind == style)
        .unwrap_or(&STREET_STYLES[2])
}

/// Measured physical site conditions of one neighborhood used together with its civic,
/// social, trait, and magic identifiers to resolve its [`StreetStyle`].
#[derive(Clone, Copy, Debug, Default)]
pub struct SiteSignals {
    pub mean_slope: f64,
    pub water_frontage: f64,
    pub wind_strength: f64,
}

/// Resolve a neighborhood's [`StreetStyle`] directly from its existing civic order, posture,
/// social character, district traits, practised magic craft, demand, physical site, and
/// authoring order control via `atlas-chance` weighted selection.
pub fn resolve_street_style(
    area: &Neighborhood,
    site: SiteSignals,
    c: &StreetControls,
    seed: u64,
) -> StreetStyle {
    if area.farm.is_some() {
        return StreetStyle::OrganicWeb;
    }
    let mut weights = [0.22_f64; 8];
    add_civic_style_weights(area, &mut weights);
    add_social_style_weights(area, &mut weights);
    add_magic_and_trait_weights(area, &mut weights);
    add_site_and_order_weights(area, site, c, &mut weights);

    let draw = Chance::for_seed(seed, "street plan style").about(&area.id.to_bytes());
    draw.weighted(
        STREET_STYLES.iter().enumerate(),
        |(idx, _)| [*idx as f64, 1.0],
        |(idx, _)| weights[*idx].max(0.01).powf(2.5),
    )
    .map_or(StreetStyle::OrganicWeb, |(_, spec)| spec.kind)
}

fn add_civic_style_weights(area: &Neighborhood, weights: &mut [f64; 8]) {
    match area.civic_order {
        CivicOrder::Autocracy => {
            weights[0] += 2.6;
            weights[1] += 1.4;
            weights[7] += 0.6;
        }
        CivicOrder::PrincelySeat => {
            weights[1] += 2.4;
            weights[0] += 1.5;
        }
        CivicOrder::Theocracy => {
            weights[1] += 3.0;
            weights[0] += 1.1;
        }
        CivicOrder::SlaveHolding => {
            weights[0] += 2.1;
            weights[7] += 1.4;
            weights[2] += 0.4;
        }
        CivicOrder::MerchantCouncil => {
            weights[4] += 1.2;
            weights[7] += 1.5;
            weights[0] += 0.9;
            weights[2] += 0.9;
        }
        CivicOrder::Freehold => {
            weights[2] += 2.5;
            weights[5] += 0.9;
        }
        CivicOrder::CouncilOfElders => {
            weights[2] += 2.2;
            weights[5] += 0.8;
            weights[1] += 0.4;
        }
        CivicOrder::Democracy => {
            weights[2] += 1.6;
            weights[0] += 1.0;
            weights[5] += 0.7;
        }
    }
    weights[0] += 1.6 * area.posture.planned_order;
    weights[1] += 1.6 * area.posture.citadel_focus;
    weights[2] += 1.4 * (1. - area.posture.planned_order);
}

fn add_social_style_weights(area: &Neighborhood, weights: &mut [f64; 8]) {
    match area.social {
        Some(SocialCharacter::Estates) => {
            weights[5] += 2.4;
            weights[1] += 0.9;
            weights[0] += 0.6;
        }
        Some(SocialCharacter::Tenements) => {
            weights[2] += 1.8;
            weights[7] += 1.1;
            weights[6] += 0.6;
        }
        Some(SocialCharacter::Guild) => {
            weights[7] += 2.1;
            weights[0] += 0.9;
            weights[4] += 0.7;
        }
        Some(SocialCharacter::Newcomers) => {
            weights[2] += 2.2;
            weights[6] += 1.7;
        }
        Some(SocialCharacter::FreeCommons) => {
            weights[5] += 1.6;
            weights[2] += 1.5;
        }
        None => {
            weights[2] += 1.8;
            if area.demand.green > 0.45 {
                weights[5] += 1.1;
            }
        }
    }
}

fn add_magic_and_trait_weights(area: &Neighborhood, weights: &mut [f64; 8]) {
    match area.practised_craft {
        Some(Craft::Hallowed) => weights[1] += 3.2,
        Some(Craft::Greenwood) => weights[5] += 3.8,
        Some(Craft::Veil) => weights[6] += 4.2,
        Some(Craft::Fire) => weights[7] += 3.4,
        Some(Craft::Aurora) => {
            weights[3] += 2.2;
            weights[1] += 1.2;
        }
        Some(Craft::Pressure) => {
            weights[4] += 2.4;
            weights[7] += 1.1;
        }
        Some(Craft::Salt) => {
            weights[0] += 2.8;
            weights[7] += 0.8;
        }
        None => (),
    }
    for &t in &area.traits {
        match t {
            DistrictTrait::HallowedGround => weights[1] += 3.6,
            DistrictTrait::Greenwood | DistrictTrait::Rookery => weights[5] += 3.8,
            DistrictTrait::Veil => weights[6] += 4.5,
            DistrictTrait::Ruins | DistrictTrait::OldWall => {
                weights[6] += 2.2;
                weights[2] += 0.8;
            }
            DistrictTrait::FireHearth => weights[7] += 3.8,
            DistrictTrait::AuroraSpire => {
                weights[3] += 2.4;
                weights[1] += 1.4;
            }
            DistrictTrait::PressureVault => weights[4] += 2.8,
            DistrictTrait::Ossuary => weights[0] += 2.4,
            DistrictTrait::Spring => {
                weights[5] += 1.4;
                weights[1] += 0.7;
            }
            DistrictTrait::Ordinary | DistrictTrait::Flood | DistrictTrait::Resident => (),
        }
    }
}

fn add_site_and_order_weights(
    area: &Neighborhood,
    site: SiteSignals,
    c: &StreetControls,
    weights: &mut [f64; 8],
) {
    if site.mean_slope > 0.065 {
        let steepness = ((site.mean_slope - 0.065) / 0.06).clamp(0., 3.5);
        weights[3] += 2.8 + 2.6 * steepness;
        weights[0] *= 0.45;
    }
    if site.water_frontage > 0.06 {
        let shore = ((site.water_frontage - 0.06) / 0.16).clamp(0., 3.0);
        weights[4] += 2.4 + 2.4 * shore;
    }
    if site.wind_strength > 0.85 {
        weights[7] += 0.8;
        weights[4] += 0.5;
    }
    weights[7] += 1.4 * area.demand.work.clamp(0., 1.);
    weights[5] += 1.4 * area.demand.green.clamp(0., 1.);
    weights[1] += 0.9 * area.demand.civic.clamp(0., 1.);
    if c.order >= 0.72 {
        let push = (c.order - 0.72) / 0.28;
        weights[0] += 5.5 * push;
        weights[1] += 1.4 * push;
        weights[2] *= 1. - 0.8 * push;
    } else if c.order <= 0.22 {
        let push = (0.22 - c.order) / 0.22;
        weights[2] += 4.2 * push;
        weights[5] += 1.5 * push;
        weights[0] *= 1. - 0.85 * push;
    }
}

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

fn social_grain_adjustments(social: Option<SocialCharacter>) -> (f64, f64, f64, f64) {
    // (density_adj, span_mult, alley_adj, dead_end_adj)
    match social {
        Some(SocialCharacter::Tenements) => (0.12, 0.84, 0.86, 0.0),
        Some(SocialCharacter::Estates) => (-0.18, 1.28, 1.28, 0.08),
        Some(SocialCharacter::Guild) => (0.0, 0.95, 1.0, 0.0),
        Some(SocialCharacter::Newcomers) => (0.04, 1.0, 1.0, 0.14),
        Some(SocialCharacter::FreeCommons) => (-0.06, 1.12, 1.0, 0.0),
        None => (0.0, 1.0, 1.0, 0.0),
    }
}

impl GrainProfile {
    pub fn resolve(area: &Neighborhood, c: &StreetControls) -> Self {
        let demand = area.demand;
        let posture = area.posture;
        let is_farm = area.farm.is_some();
        let is_district = area.district.is_some();
        let spec = street_style_spec(area.style);
        let (density_adj, span_mult, alley_adj, dead_adj) = social_grain_adjustments(area.social);
        let intensity = (demand.density * (0.45 + c.density) + density_adj).clamp(0.06, 1.0);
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
            (lot_depth * base_mult * perm_adj * spec.step_mult * span_mult).clamp(26., 195.);
        let cross_span_m = (block_span_m * spec.cross_ratio).clamp(22., 195.);
        // Only cut interior urban back-alleys in dense city districts (never slice rural village gardens).
        let alley_cut_depth_m = if is_farm || !is_district || intensity < 0.58 {
            f64::INFINITY
        } else {
            (lot_depth * (1.10 + 0.72 * (1. - intensity)) * alley_adj).clamp(18., 48.)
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
            (spec.dead_end_share + dead_adj + 0.62 * (1. - intensity)).clamp(0.04, 0.92);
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
    /// Multipliers applied to `[Dwelling, WorkYard, Trading, Civic, Court, Garden, Common]`.
    pub use_bias: [f64; 7],
}

impl ParcelProfile {
    pub fn resolve(area: &Neighborhood, c: &HoldingControls) -> Self {
        let is_district = area.district.is_some();
        let d = area.demand;
        let style_spec = street_style_spec(area.style);
        let (front_mult, depth_mult, base_standing, social_gap, court_bias, social_use) =
            match area.social {
                Some(SocialCharacter::Tenements) => (
                    0.70,
                    0.85,
                    0.22,
                    0.05,
                    0.65,
                    [1.45, 0.85, 0.90, 0.65, 1.50, 0.20, 0.25],
                ),
                Some(SocialCharacter::Estates) => (
                    1.75,
                    1.48,
                    0.84,
                    0.48,
                    0.20,
                    [1.15, 0.35, 0.45, 0.90, 0.45, 1.95, 0.80],
                ),
                Some(SocialCharacter::Guild) => (
                    1.05,
                    1.05,
                    0.58,
                    0.12,
                    0.38,
                    [0.95, 1.45, 1.30, 1.15, 0.90, 0.55, 0.50],
                ),
                Some(SocialCharacter::Newcomers) => (
                    0.88,
                    0.92,
                    0.34,
                    0.16,
                    0.42,
                    [1.25, 1.15, 1.15, 0.70, 0.95, 0.45, 0.40],
                ),
                Some(SocialCharacter::FreeCommons) => (
                    1.16,
                    1.10,
                    0.52,
                    0.28,
                    0.32,
                    [1.05, 0.90, 0.95, 1.15, 0.75, 1.30, 1.35],
                ),
                None => {
                    // Standalone villages and hamlets favour airy homesteads with generous green space.
                    (
                        1.32,
                        1.18,
                        0.45,
                        0.68,
                        0.12,
                        [1.30, 0.90, 0.85, 0.85, 0.30, 1.25, 0.95],
                    )
                }
            };
        let intensity = if is_district {
            (d.density * 0.92 + 0.08).clamp(0.14, 1.0)
        } else {
            d.density.clamp(0.10, 0.78)
        };
        let style_front = match area.style {
            StreetStyle::FormalOrthogonal | StreetStyle::FoundrySpines => 0.96,
            StreetStyle::WaterfrontComb => 0.86,
            StreetStyle::GroveWeaving => 1.24,
            _ => 1.0,
        };
        let density_narrow = 1.42 - 0.68 * intensity;
        let frontage_m = (c.grain_m * density_narrow * front_mult * style_front).clamp(5.8, 34.0);
        let depth_m =
            (c.frontage_depth_m * (1.16 - 0.34 * intensity) * depth_mult).clamp(11.0, 44.0);
        let min_area_m2 = (frontage_m * depth_m * 0.22).clamp(MIN_SLIVER_AREA_M2, 110.0);
        let diversity = (c.diversity
            * (1.0 - 0.45 * area.posture.planned_order)
            * if area.social == Some(SocialCharacter::Newcomers) {
                1.25
            } else if matches!(
                area.style,
                StreetStyle::FormalOrthogonal | StreetStyle::FoundrySpines
            ) {
                0.72
            } else {
                1.0
            })
        .clamp(0.12, 0.92);
        let grove_gap: f64 = if area.style == StreetStyle::GroveWeaving
            || area.traits.contains(&DistrictTrait::Greenwood)
        {
            0.22
        } else {
            0.0
        };
        let max_gap_share = (social_gap + grove_gap).clamp(0.0, 0.76);

        let mut use_bias = social_use;
        if area.practised_craft == Some(Craft::Fire)
            || area.traits.contains(&DistrictTrait::FireHearth)
            || area.traits.contains(&DistrictTrait::PressureVault)
        {
            use_bias[1] *= 1.45;
        }
        if area.practised_craft == Some(Craft::Greenwood)
            || area.traits.contains(&DistrictTrait::Greenwood)
        {
            use_bias[5] *= 1.55;
            use_bias[6] *= 1.35;
        }
        if area.practised_craft == Some(Craft::Hallowed)
            || area.traits.contains(&DistrictTrait::HallowedGround)
            || area.traits.contains(&DistrictTrait::AuroraSpire)
        {
            use_bias[3] *= 1.55;
        }
        if area.traits.contains(&DistrictTrait::Flood) {
            use_bias[5] *= 1.30;
            use_bias[6] *= 1.40;
            use_bias[0] *= 0.78;
        }
        if style_spec.kind == StreetStyle::FoundrySpines {
            use_bias[1] *= 1.30;
        }

        let standing = (0.55 * base_standing + 0.45 * area.wealth.clamp(0., 1.)).clamp(0.05, 0.98);
        let court_propensity = (court_bias * (0.45 + 0.75 * intensity)).clamp(0.05, 0.85);
        Self {
            frontage_m,
            depth_m,
            min_area_m2,
            diversity,
            intensity,
            max_gap_share,
            base_standing: standing,
            court_propensity,
            use_bias,
        }
    }
}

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

/// Allocate a parcel's [`HoldingUse`] from continuous site signals, resolved [`ParcelProfile`],
/// street hierarchy, corners, square frontage, and `atlas-chance` weighted selection.
pub fn allocate_holding_use(
    area: &Neighborhood,
    profile: &ParcelProfile,
    site: ParcelSiteContext,
    c: &HoldingControls,
    draw: Chance,
    p: Point,
) -> HoldingUse {
    use HoldingUse::*;
    if let Some(farm) = area.farm {
        return match farm {
            LandUse::Arable
            | LandUse::Irrigated
            | LandUse::Terraced
            | LandUse::FloodRecession
            | LandUse::WetFields
            | LandUse::FungalBeds => Field,
            LandUse::Pasture | LandUse::Transhumance | LandUse::Range => Pasture,
            LandUse::Orchard => Orchard,
            LandUse::ManagedWood | LandUse::Foraging => Common,
        };
    }
    if site.interior_court {
        return if area.social == Some(SocialCharacter::Estates)
            || area.style == StreetStyle::GroveWeaving
        {
            Garden
        } else {
            Court
        };
    }
    let frontage_access = match site.street_kind {
        StreetKind::Principal => 1.0,
        StreetKind::Street => 0.88,
        StreetKind::Lane => 0.65,
        StreetKind::Alley => 0.30,
        StreetKind::Track => 0.42,
    };
    let d = area.demand.at_site(
        frontage_access,
        site.local_intensity,
        site.ground.hazard,
        site.grade,
    );
    let b = profile.use_bias;
    let dense_urban = area.district.is_some()
        && site.local_intensity >= 0.56
        && area.social != Some(SocialCharacter::Estates);
    let prime_front = site.square_facing
        || (site.corner && matches!(site.street_kind, StreetKind::Principal | StreetKind::Street));

    // Dense active street frontages avoid punching random empty Garden/Common holes; prime corners
    // and market squares strongly attract Trading and Civic premises.
    let green_suppress = if prime_front {
        0.04
    } else if dense_urban {
        0.14
    } else {
        1.0
    };
    let trade_intensity = (0.32 + 0.90 * site.local_intensity).clamp(0.32, 1.15);
    let trade_boost = if site.square_facing {
        2.35
    } else if site.corner && matches!(site.street_kind, StreetKind::Principal | StreetKind::Street)
    {
        1.55 * trade_intensity
    } else if site.street_kind == StreetKind::Principal {
        (1.15 + 0.35 * area.posture.use_mixing) * trade_intensity
    } else if site.street_kind == StreetKind::Alley {
        0.28
    } else {
        0.72 * trade_intensity
    };
    let civic_boost = if site.square_facing {
        2.10
    } else if site.corner {
        1.25
    } else if site.street_kind == StreetKind::Alley {
        0.35
    } else {
        1.0
    };
    let work_boost = if matches!(site.street_kind, StreetKind::Alley | StreetKind::Lane)
        && !site.square_facing
    {
        1.20
    } else {
        1.0
    };
    let dwelling_boost = if site.street_kind == StreetKind::Alley {
        1.35
    } else if site.square_facing {
        0.72
    } else if !dense_urban {
        1.45
    } else {
        1.0
    };

    let uses = [
        (Dwelling, d.housing * b[0] * dwelling_boost),
        (WorkYard, d.work * b[1] * work_boost),
        (Trading, d.trade * b[2] * trade_boost),
        (Civic, d.civic * 0.65 * b[3] * civic_boost),
        (
            Court,
            d.civic * site.local_intensity * 0.22 * b[4] * green_suppress,
        ),
        (
            Garden,
            d.green * (c.gardens + site.ground.fertility * 0.32) * b[5] * green_suppress,
        ),
        (
            Common,
            d.green * (c.commons + site.ground.woodland * 0.42) * b[6] * green_suppress,
        ),
    ];
    draw.about(&p[0].to_le_bytes())
        .weighted(uses, |(kind, _)| [*kind as u8 as f64, p[1]], |(_, w)| *w)
        .map_or(Dwelling, |x| x.0)
}

// ---------------------------------------------------------------------------
// Phase 6 (`premises`): Declarative TTRPG premises & trade specialty catalogue
// ---------------------------------------------------------------------------

/// Palette-swappable TTRPG trade or magic-craft specialty carried by economic or craft premises.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn spec(self) -> &'static TradeSpec {
        trade_spec(self)
    }
}

/// Declarative facts for one [`TradeSpecialty`] — standing/nuisance influence, mixed-use
/// residential share, economy affinities, and optional magic-craft requirement.
#[derive(Clone, Copy, Debug)]
pub struct TradeSpec {
    pub kind: TradeSpecialty,
    pub label: &'static str,
    pub occupation: Occupation,
    pub standing_delta: f64,
    pub trade_draw: f64,
    pub nuisance: f64,
    pub residential_share: f64,
    pub min_standing: f64,
    pub craft: Option<Craft>,
    pub economies: &'static [Trade],
}

static TRADE_SPECS: [TradeSpec; 22] = [
    TradeSpec {
        kind: TradeSpecialty::Smith,
        label: "smith",
        occupation: Occupation::Workshop,
        standing_delta: -0.06,
        trade_draw: 0.70,
        nuisance: 0.55,
        residential_share: 0.34,
        min_standing: 0.0,
        craft: None,
        economies: &[Trade::Ore, Trade::Craft],
    },
    TradeSpec {
        kind: TradeSpecialty::Carpenter,
        label: "carpenter",
        occupation: Occupation::Workshop,
        standing_delta: -0.02,
        trade_draw: 0.55,
        nuisance: 0.30,
        residential_share: 0.36,
        min_standing: 0.0,
        craft: None,
        economies: &[Trade::Timber, Trade::Craft],
    },
    TradeSpec {
        kind: TradeSpecialty::Baker,
        label: "baker",
        occupation: Occupation::Shop,
        standing_delta: 0.02,
        trade_draw: 0.80,
        nuisance: 0.12,
        residential_share: 0.42,
        min_standing: 0.0,
        craft: None,
        economies: &[Trade::Grain, Trade::Service],
    },
    TradeSpec {
        kind: TradeSpecialty::Weaver,
        label: "weaver",
        occupation: Occupation::Shop,
        standing_delta: 0.05,
        trade_draw: 0.72,
        nuisance: 0.08,
        residential_share: 0.44,
        min_standing: 0.12,
        craft: None,
        economies: &[Trade::Livestock, Trade::Craft],
    },
    TradeSpec {
        kind: TradeSpecialty::Tanner,
        label: "tanner",
        occupation: Occupation::Workshop,
        standing_delta: -0.22,
        trade_draw: 0.35,
        nuisance: 0.88,
        residential_share: 0.24,
        min_standing: 0.0,
        craft: None,
        economies: &[Trade::Livestock, Trade::Hunting],
    },
    TradeSpec {
        kind: TradeSpecialty::Potter,
        label: "potter",
        occupation: Occupation::Workshop,
        standing_delta: -0.04,
        trade_draw: 0.52,
        nuisance: 0.35,
        residential_share: 0.36,
        min_standing: 0.0,
        craft: None,
        economies: &[Trade::Ore, Trade::Craft],
    },
    TradeSpec {
        kind: TradeSpecialty::Chandler,
        label: "chandler",
        occupation: Occupation::Shop,
        standing_delta: 0.03,
        trade_draw: 0.76,
        nuisance: 0.10,
        residential_share: 0.40,
        min_standing: 0.08,
        craft: None,
        economies: &[Trade::Fish, Trade::Transport, Trade::Service],
    },
    TradeSpec {
        kind: TradeSpecialty::Apothecary,
        label: "apothecary",
        occupation: Occupation::Shop,
        standing_delta: 0.11,
        trade_draw: 0.82,
        nuisance: 0.06,
        residential_share: 0.40,
        min_standing: 0.25,
        craft: None,
        economies: &[Trade::Service, Trade::Timber, Trade::Peat],
    },
    TradeSpec {
        kind: TradeSpecialty::Jeweler,
        label: "jeweler",
        occupation: Occupation::Shop,
        standing_delta: 0.18,
        trade_draw: 0.90,
        nuisance: 0.0,
        residential_share: 0.36,
        min_standing: 0.46,
        craft: None,
        economies: &[Trade::Ore, Trade::Craft, Trade::Service],
    },
    TradeSpec {
        kind: TradeSpecialty::Bookseller,
        label: "bookseller",
        occupation: Occupation::Shop,
        standing_delta: 0.16,
        trade_draw: 0.84,
        nuisance: 0.0,
        residential_share: 0.38,
        min_standing: 0.40,
        craft: None,
        economies: &[Trade::Service, Trade::Craft],
    },
    TradeSpec {
        kind: TradeSpecialty::Mercer,
        label: "mercer",
        occupation: Occupation::Shop,
        standing_delta: 0.14,
        trade_draw: 0.92,
        nuisance: 0.0,
        residential_share: 0.38,
        min_standing: 0.34,
        craft: None,
        economies: &[Trade::Transport, Trade::Service, Trade::Livestock],
    },
    TradeSpec {
        kind: TradeSpecialty::Shipwright,
        label: "shipwright",
        occupation: Occupation::Workshop,
        standing_delta: 0.02,
        trade_draw: 0.62,
        nuisance: 0.42,
        residential_share: 0.28,
        min_standing: 0.0,
        craft: None,
        economies: &[Trade::Fish, Trade::Timber, Trade::Transport],
    },
    TradeSpec {
        kind: TradeSpecialty::Provisioner,
        label: "provisioner",
        occupation: Occupation::Warehouse,
        standing_delta: 0.01,
        trade_draw: 0.65,
        nuisance: 0.18,
        residential_share: 0.18,
        min_standing: 0.0,
        craft: None,
        economies: &[Trade::Grain, Trade::Fish, Trade::Transport],
    },
    TradeSpec {
        kind: TradeSpecialty::Tavern,
        label: "tavern-inn",
        occupation: Occupation::Inn,
        standing_delta: 0.06,
        trade_draw: 0.95,
        nuisance: 0.16,
        residential_share: 0.68,
        min_standing: 0.0,
        craft: None,
        economies: &[Trade::Transport, Trade::Service, Trade::Grain],
    },
    TradeSpec {
        kind: TradeSpecialty::Stables,
        label: "stables",
        occupation: Occupation::Warehouse,
        standing_delta: -0.05,
        trade_draw: 0.58,
        nuisance: 0.48,
        residential_share: 0.16,
        min_standing: 0.0,
        craft: None,
        economies: &[Trade::Transport, Trade::Livestock],
    },
    TradeSpec {
        kind: TradeSpecialty::FireForge,
        label: "fire-forge",
        occupation: Occupation::Workshop,
        standing_delta: 0.06,
        trade_draw: 0.85,
        nuisance: 0.65,
        residential_share: 0.30,
        min_standing: 0.15,
        craft: Some(Craft::Fire),
        economies: &[Trade::Ore, Trade::Craft],
    },
    TradeSpec {
        kind: TradeSpecialty::AuroraObservatory,
        label: "aurora-observatory",
        occupation: Occupation::Institution,
        standing_delta: 0.22,
        trade_draw: 0.72,
        nuisance: 0.0,
        residential_share: 0.25,
        min_standing: 0.35,
        craft: Some(Craft::Aurora),
        economies: &[Trade::Service],
    },
    TradeSpec {
        kind: TradeSpecialty::PressureWorks,
        label: "pressure-works",
        occupation: Occupation::Workshop,
        standing_delta: 0.04,
        trade_draw: 0.78,
        nuisance: 0.45,
        residential_share: 0.26,
        min_standing: 0.10,
        craft: Some(Craft::Pressure),
        economies: &[Trade::Craft, Trade::Transport],
    },
    TradeSpec {
        kind: TradeSpecialty::SaltRefinery,
        label: "salt-refinery",
        occupation: Occupation::Workshop,
        standing_delta: 0.05,
        trade_draw: 0.76,
        nuisance: 0.38,
        residential_share: 0.26,
        min_standing: 0.10,
        craft: Some(Craft::Salt),
        economies: &[Trade::Water, Trade::Ore, Trade::Craft],
    },
    TradeSpec {
        kind: TradeSpecialty::GreenwoodConservatory,
        label: "greenwood-conservatory",
        occupation: Occupation::Shop,
        standing_delta: 0.18,
        trade_draw: 0.80,
        nuisance: 0.0,
        residential_share: 0.38,
        min_standing: 0.25,
        craft: Some(Craft::Greenwood),
        economies: &[Trade::Timber, Trade::Service],
    },
    TradeSpec {
        kind: TradeSpecialty::VeilCuriosity,
        label: "veil-curiosity",
        occupation: Occupation::Shop,
        standing_delta: 0.08,
        trade_draw: 0.86,
        nuisance: 0.12,
        residential_share: 0.34,
        min_standing: 0.20,
        craft: Some(Craft::Veil),
        economies: &[Trade::Service, Trade::Craft],
    },
    TradeSpec {
        kind: TradeSpecialty::HallowedScriptorium,
        label: "hallowed-scriptorium",
        occupation: Occupation::Institution,
        standing_delta: 0.24,
        trade_draw: 0.75,
        nuisance: 0.0,
        residential_share: 0.28,
        min_standing: 0.30,
        craft: Some(Craft::Hallowed),
        economies: &[Trade::Service],
    },
];

pub fn trade_spec(kind: TradeSpecialty) -> &'static TradeSpec {
    &TRADE_SPECS[kind as usize]
}

/// Declarative TTRPG building archetype mapped onto a published [`Occupation`] and [`Form`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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
    pub fn spec(self) -> &'static PremisesSpec {
        premises_spec(self)
    }
}

/// Declarative architectural, coverage, occupancy, and standing properties for one [`PremisesKind`].
#[derive(Clone, Copy, Debug)]
pub struct PremisesSpec {
    pub kind: PremisesKind,
    pub label: &'static str,
    pub occupation: Occupation,
    pub form: Form,
    pub tier: u8,
    /// Target fraction of lot depth occupied by the main structure in dense vs open contexts.
    pub depth_share: f64,
    pub residential_share: f64,
    pub standing_delta: f64,
    pub min_frontage_m: f64,
    pub min_area_m2: f64,
}

static PREMISES_SPECS: [PremisesSpec; 19] = [
    PremisesSpec {
        kind: PremisesKind::Cottage,
        label: "cottage",
        occupation: Occupation::Home,
        form: Form::Detached,
        tier: 1,
        depth_share: 0.56,
        residential_share: 0.90,
        standing_delta: 0.0,
        min_frontage_m: 4.5,
        min_area_m2: 24.,
    },
    PremisesSpec {
        kind: PremisesKind::Farmhouse,
        label: "farmhouse",
        occupation: Occupation::Home,
        form: Form::Detached,
        tier: 1,
        depth_share: 0.42,
        residential_share: 0.85,
        standing_delta: 0.02,
        min_frontage_m: 7.0,
        min_area_m2: 80.,
    },
    PremisesSpec {
        kind: PremisesKind::Townhouse,
        label: "townhouse",
        occupation: Occupation::Home,
        form: Form::RowHouse,
        tier: 2,
        depth_share: 0.84,
        residential_share: 0.90,
        standing_delta: 0.06,
        min_frontage_m: 4.5,
        min_area_m2: 24.,
    },
    PremisesSpec {
        kind: PremisesKind::RowTenement,
        label: "row-tenement",
        occupation: Occupation::Home,
        form: Form::Tenement,
        tier: 1,
        depth_share: 0.90,
        residential_share: 0.94,
        standing_delta: -0.05,
        min_frontage_m: 4.2,
        min_area_m2: 24.,
    },
    PremisesSpec {
        kind: PremisesKind::CourtyardHouse,
        label: "courtyard-house",
        occupation: Occupation::Home,
        form: Form::CourtHouse,
        tier: 2,
        depth_share: 0.82,
        residential_share: 0.84,
        standing_delta: 0.16,
        min_frontage_m: 11.0,
        min_area_m2: 140.,
    },
    PremisesSpec {
        kind: PremisesKind::Manor,
        label: "manor",
        occupation: Occupation::Home,
        form: Form::Compound,
        tier: 3,
        depth_share: 0.62,
        residential_share: 0.72,
        standing_delta: 0.28,
        min_frontage_m: 14.0,
        min_area_m2: 260.,
    },
    PremisesSpec {
        kind: PremisesKind::Outbuilding,
        label: "outbuilding",
        occupation: Occupation::Warehouse,
        form: Form::Detached,
        tier: 1,
        depth_share: 0.34,
        residential_share: 0.0,
        standing_delta: 0.0,
        min_frontage_m: 4.0,
        min_area_m2: 20.,
    },
    PremisesSpec {
        kind: PremisesKind::Shopfront,
        label: "shopfront",
        occupation: Occupation::Shop,
        form: Form::RowHouse,
        tier: 1,
        depth_share: 0.85,
        residential_share: 0.40,
        standing_delta: 0.04,
        min_frontage_m: 4.2,
        min_area_m2: 24.,
    },
    PremisesSpec {
        kind: PremisesKind::CountingHouse,
        label: "counting-house",
        occupation: Occupation::Shop,
        form: Form::Hall,
        tier: 3,
        depth_share: 0.86,
        residential_share: 0.30,
        standing_delta: 0.22,
        min_frontage_m: 9.0,
        min_area_m2: 110.,
    },
    PremisesSpec {
        kind: PremisesKind::ArtisanWorkshop,
        label: "artisan-workshop",
        occupation: Occupation::Workshop,
        form: Form::Workshop,
        tier: 1,
        depth_share: 0.82,
        residential_share: 0.34,
        standing_delta: -0.02,
        min_frontage_m: 4.5,
        min_area_m2: 28.,
    },
    PremisesSpec {
        kind: PremisesKind::Foundry,
        label: "foundry",
        occupation: Occupation::Workshop,
        form: Form::Compound,
        tier: 3,
        depth_share: 0.84,
        residential_share: 0.24,
        standing_delta: -0.08,
        min_frontage_m: 10.0,
        min_area_m2: 120.,
    },
    PremisesSpec {
        kind: PremisesKind::Storehouse,
        label: "storehouse",
        occupation: Occupation::Warehouse,
        form: Form::Compound,
        tier: 2,
        depth_share: 0.84,
        residential_share: 0.12,
        standing_delta: -0.03,
        min_frontage_m: 6.0,
        min_area_m2: 45.,
    },
    PremisesSpec {
        kind: PremisesKind::TavernInn,
        label: "tavern-inn",
        occupation: Occupation::Inn,
        form: Form::Hall,
        tier: 2,
        depth_share: 0.84,
        residential_share: 0.68,
        standing_delta: 0.05,
        min_frontage_m: 6.0,
        min_area_m2: 50.,
    },
    PremisesSpec {
        kind: PremisesKind::GrandInn,
        label: "grand-inn",
        occupation: Occupation::Inn,
        form: Form::CourtHouse,
        tier: 3,
        depth_share: 0.86,
        residential_share: 0.72,
        standing_delta: 0.18,
        min_frontage_m: 10.0,
        min_area_m2: 130.,
    },
    PremisesSpec {
        kind: PremisesKind::ShrineHall,
        label: "shrine-hall",
        occupation: Occupation::Institution,
        form: Form::Hall,
        tier: 2,
        depth_share: 0.72,
        residential_share: 0.14,
        standing_delta: 0.18,
        min_frontage_m: 6.0,
        min_area_m2: 55.,
    },
    PremisesSpec {
        kind: PremisesKind::Guildhall,
        label: "guildhall",
        occupation: Occupation::Institution,
        form: Form::Hall,
        tier: 3,
        depth_share: 0.82,
        residential_share: 0.12,
        standing_delta: 0.24,
        min_frontage_m: 9.0,
        min_area_m2: 110.,
    },
    PremisesSpec {
        kind: PremisesKind::CivicHall,
        label: "civic-hall",
        occupation: Occupation::Institution,
        form: Form::Hall,
        tier: 3,
        depth_share: 0.80,
        residential_share: 0.10,
        standing_delta: 0.26,
        min_frontage_m: 9.0,
        min_area_m2: 110.,
    },
    PremisesSpec {
        kind: PremisesKind::AcademyHall,
        label: "academy-hall",
        occupation: Occupation::Institution,
        form: Form::CourtHouse,
        tier: 3,
        depth_share: 0.78,
        residential_share: 0.24,
        standing_delta: 0.24,
        min_frontage_m: 10.0,
        min_area_m2: 120.,
    },
    PremisesSpec {
        kind: PremisesKind::CraftSanctuary,
        label: "craft-sanctuary",
        occupation: Occupation::Institution,
        form: Form::Hall,
        tier: 3,
        depth_share: 0.78,
        residential_share: 0.20,
        standing_delta: 0.22,
        min_frontage_m: 7.5,
        min_area_m2: 80.,
    },
];

pub fn premises_spec(kind: PremisesKind) -> &'static PremisesSpec {
    &PREMISES_SPECS[kind as usize]
}

/// Draw 2-4 non-exclusive signature trades for one neighborhood from its local economy,
/// practised magic craft, district traits, social character, and street style.
pub fn draw_signature_trades(
    area: &Neighborhood,
    economy_trade: Option<Trade>,
    draw: Chance,
) -> Vec<TradeSpecialty> {
    let mut pool: Vec<(TradeSpecialty, f64)> = Vec::new();
    for spec in &TRADE_SPECS {
        let mut w = 0.25_f64;
        if let Some(c) = spec.craft {
            let active = area.practised_craft == Some(c) || trait_matches_craft(&area.traits, c);
            if !active {
                continue;
            }
            w = 3.2;
        }
        if let Some(tr) = economy_trade {
            if spec.economies.contains(&tr) {
                w += 1.65;
            }
        }
        if area.style == StreetStyle::WaterfrontComb
            && matches!(
                spec.kind,
                TradeSpecialty::Shipwright | TradeSpecialty::Chandler | TradeSpecialty::Provisioner
            )
        {
            w += 1.8;
        }
        if area.style == StreetStyle::FoundrySpines
            && matches!(
                spec.kind,
                TradeSpecialty::Smith | TradeSpecialty::Potter | TradeSpecialty::FireForge
            )
        {
            w += 1.7;
        }
        if matches!(
            area.social,
            Some(SocialCharacter::Estates | SocialCharacter::Guild)
        ) && spec.min_standing >= 0.30
        {
            w += 1.25;
        }
        if area.traits.contains(&DistrictTrait::HallowedGround)
            && matches!(
                spec.kind,
                TradeSpecialty::Bookseller | TradeSpecialty::HallowedScriptorium
            )
        {
            w += 1.6;
        }
        pool.push((spec.kind, w));
    }

    let count = if area.district.is_some() { 3 } else { 2 };
    let mut chosen = Vec::with_capacity(count);
    for k in 0..count {
        let remaining: Vec<(TradeSpecialty, f64)> = pool
            .iter()
            .copied()
            .filter(|(t, _)| !chosen.contains(t))
            .collect();
        if let Some((t, _)) = draw.weighted(
            remaining,
            |(t, _)| [*t as u8 as f64, k as f64 + 7.0],
            |(_, w)| *w,
        ) {
            chosen.push(t);
        }
    }
    chosen
}

fn trait_matches_craft(traits: &[DistrictTrait], craft: Craft) -> bool {
    traits.iter().any(|t| {
        matches!(
            (t, craft),
            (DistrictTrait::FireHearth, Craft::Fire)
                | (DistrictTrait::AuroraSpire, Craft::Aurora)
                | (DistrictTrait::PressureVault, Craft::Pressure)
                | (DistrictTrait::Ossuary, Craft::Salt)
                | (DistrictTrait::Greenwood, Craft::Greenwood)
                | (DistrictTrait::Veil, Craft::Veil)
                | (DistrictTrait::HallowedGround, Craft::Hallowed)
        )
    })
}

/// Site-level context passed into [`select_premises`] during priority siting.
pub struct PremisesSiteInput<'a> {
    pub lot: &'a Holding,
    pub area: &'a Neighborhood,
    pub lot_area_m2: f64,
    pub local_standing: f64,
    pub street_trades: &'a [f64; 22],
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
        HoldingUse::Farmstead => Some(PremisesChoice {
            kind: PremisesKind::Farmhouse,
            trade: None,
            occupation: Occupation::Home,
            form: Form::Detached,
            tier: 1,
        }),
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
    let spec = kind.spec();
    PremisesChoice {
        kind,
        trade: None,
        occupation: spec.occupation,
        form: spec.form,
        tier: spec.tier,
    }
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
    let spec = kind.spec();
    let form = if !site.dense_urban && kind == PremisesKind::Shopfront {
        Form::Detached
    } else {
        spec.form
    };
    PremisesChoice {
        kind,
        trade: Some(trade),
        occupation: spec.occupation,
        form,
        tier: spec.tier,
    }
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
    let tspec = trade.spec();
    let kind = if tspec.occupation == Occupation::Warehouse {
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
    let spec = kind.spec();
    PremisesChoice {
        kind,
        trade: Some(trade),
        occupation: spec.occupation,
        form: spec.form,
        tier: spec.tier,
    }
}

fn select_civic(
    site: &PremisesSiteInput<'_>,
    eff_standing: f64,
    prime: bool,
    local: Chance,
) -> PremisesChoice {
    let area = site.area;
    let has_magic = area.practised_craft.is_some();
    let mut candidates: Vec<(PremisesKind, Option<TradeSpecialty>, f64)> = vec![
        (PremisesKind::CivicHall, None, if prime { 2.0 } else { 0.8 }),
        (
            PremisesKind::Guildhall,
            None,
            if matches!(
                area.civic_order,
                CivicOrder::MerchantCouncil | CivicOrder::Democracy
            ) || area.social == Some(SocialCharacter::Guild)
            {
                2.2
            } else {
                0.7
            },
        ),
        (
            PremisesKind::ShrineHall,
            None,
            if area.civic_order == CivicOrder::Theocracy
                || area.traits.contains(&DistrictTrait::HallowedGround)
            {
                2.4
            } else {
                1.0
            },
        ),
        (
            PremisesKind::AcademyHall,
            None,
            if eff_standing >= 0.55 && site.lot_area_m2 >= 110. {
                1.2
            } else {
                0.35
            },
        ),
    ];
    if let Some(craft) = area.practised_craft {
        let mtrade = match craft {
            Craft::Aurora => Some(TradeSpecialty::AuroraObservatory),
            Craft::Hallowed => Some(TradeSpecialty::HallowedScriptorium),
            _ => None,
        };
        candidates.push((
            PremisesKind::CraftSanctuary,
            mtrade,
            if has_magic { 2.1 } else { 0.0 },
        ));
    }
    let chosen = local
        .weighted(
            candidates,
            |(k, _, _)| [*k as u8 as f64, 4.3],
            |(_, _, w)| *w,
        )
        .unwrap_or((PremisesKind::CivicHall, None, 1.0));
    let spec = chosen.0.spec();
    PremisesChoice {
        kind: chosen.0,
        trade: chosen.1,
        occupation: Occupation::Institution,
        form: spec.form,
        tier: spec.tier,
    }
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
            PremisesChoice {
                kind,
                trade: Some(trade),
                occupation: Occupation::Shop,
                form: kind.spec().form,
                tier: kind.spec().tier,
            }
        }
        Occupation::Inn => {
            let kind = if prime && site.lot_area_m2 >= 120. {
                PremisesKind::GrandInn
            } else {
                PremisesKind::TavernInn
            };
            PremisesChoice {
                kind,
                trade: Some(TradeSpecialty::Tavern),
                occupation: Occupation::Inn,
                form: kind.spec().form,
                tier: kind.spec().tier,
            }
        }
        Occupation::Workshop => {
            let trade = draw_trade_for_site(
                site,
                &[Occupation::Workshop],
                eff_standing,
                c.trade_clustering,
                local,
            );
            PremisesChoice {
                kind: PremisesKind::ArtisanWorkshop,
                trade: Some(trade),
                occupation: Occupation::Workshop,
                form: Form::Workshop,
                tier: 1,
            }
        }
        Occupation::Warehouse => {
            let trade = draw_trade_for_site(
                site,
                &[Occupation::Warehouse],
                eff_standing,
                c.trade_clustering,
                local,
            );
            PremisesChoice {
                kind: PremisesKind::Storehouse,
                trade: Some(trade),
                occupation: Occupation::Warehouse,
                form: Form::Compound,
                tier: 2,
            }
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
    let area = site.area;
    let mut weights: Vec<(TradeSpecialty, f64)> = Vec::new();
    for spec in &TRADE_SPECS {
        if !allowed.contains(&spec.occupation) {
            continue;
        }
        if let Some(craft) = spec.craft {
            if area.practised_craft != Some(craft) && !trait_matches_craft(&area.traits, craft) {
                continue;
            }
        }
        let mut w = 0.35 + 0.45 * spec.trade_draw;
        if eff_standing < spec.min_standing {
            w *= 0.20;
        } else if spec.min_standing >= 0.30 {
            w *= 1.0 + 1.4 * (eff_standing - spec.min_standing);
        }
        if site.signatures.contains(&spec.kind) {
            w *= 2.35;
        }
        if let Some(tr) = site.economy_trade {
            if spec.economies.contains(&tr) {
                w *= 1.45;
            }
        }
        // Street trade clustering: earlier shops/workshops along this street attract peers.
        let same_street = site.street_trades[spec.kind.index()];
        if same_street > 0.0 {
            w *= 1.0 + clustering * 4.5 * same_street.min(2.5);
        }
        // High-standing streets push high-nuisance workshops (tanners, heavy smithies) away.
        if spec.nuisance > 0.4 && eff_standing > 0.55 {
            w *= (1.0 - 0.75 * spec.nuisance * area.posture.standing_segregation).clamp(0.10, 1.0);
        }
        if spec.kind == TradeSpecialty::Tavern {
            if site.lot.square_facing || site.lot.corner {
                w *= 1.65;
            } else {
                w *= 0.45;
            }
        }
        weights.push((spec.kind, w.max(0.02)));
    }
    local
        .weighted(weights, |(t, _)| [*t as u8 as f64, 9.1], |(_, w)| *w)
        .map_or(TradeSpecialty::Baker, |(t, _)| t)
}

/// Declarative physical catchment, population support, spacing, and role metadata for one
/// [`ServiceKind`] in `local-works`. Replaces flat hardcoded thresholds and prevents identical
/// urban checklists from stamping onto hamlets or every city block.
#[derive(Clone, Copy, Debug)]
pub struct ServiceSpec {
    pub kind: ServiceKind,
    pub label: &'static str,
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
}

pub const SERVICE_SPECS: [ServiceSpec; 10] = [
    ServiceSpec {
        kind: ServiceKind::Well,
        label: "well",
        reach_mult: 0.65,
        base_need: 32.0,
        min_spacing_m: 95.0,
        min_density: 0.0,
        min_wealth: 0.0,
    },
    ServiceSpec {
        kind: ServiceKind::Mill,
        label: "mill",
        reach_mult: 2.35,
        base_need: 120.0,
        min_spacing_m: 320.0,
        min_density: 0.0,
        min_wealth: 0.0,
    },
    ServiceSpec {
        kind: ServiceKind::Market,
        label: "market",
        reach_mult: 1.95,
        base_need: 240.0,
        min_spacing_m: 290.0,
        min_density: 0.16,
        min_wealth: 0.12,
    },
    ServiceSpec {
        kind: ServiceKind::Workshop,
        label: "public-workshop",
        reach_mult: 1.75,
        base_need: 210.0,
        min_spacing_m: 260.0,
        min_density: 0.22,
        min_wealth: 0.0,
    },
    ServiceSpec {
        kind: ServiceKind::Sanitation,
        label: "sanitation",
        reach_mult: 1.05,
        base_need: 140.0,
        min_spacing_m: 155.0,
        min_density: 0.52,
        min_wealth: 0.0,
    },
    ServiceSpec {
        kind: ServiceKind::Shrine,
        label: "shrine",
        reach_mult: 1.65,
        base_need: 150.0,
        min_spacing_m: 240.0,
        min_density: 0.0,
        min_wealth: 0.0,
    },
    ServiceSpec {
        kind: ServiceKind::School,
        label: "school",
        reach_mult: 2.50,
        base_need: 420.0,
        min_spacing_m: 380.0,
        min_density: 0.35,
        min_wealth: 0.28,
    },
    ServiceSpec {
        kind: ServiceKind::Common,
        label: "meeting-ground",
        reach_mult: 1.50,
        base_need: 55.0,
        min_spacing_m: 210.0,
        min_density: 0.0,
        min_wealth: 0.0,
    },
    ServiceSpec {
        kind: ServiceKind::Watchpost,
        label: "watchhouse",
        reach_mult: 2.00,
        base_need: 160.0,
        min_spacing_m: 280.0,
        min_density: 0.14,
        min_wealth: 0.0,
    },
    ServiceSpec {
        kind: ServiceKind::CraftWard,
        label: "craft-ward",
        reach_mult: 1.85,
        base_need: 110.0,
        min_spacing_m: 270.0,
        min_density: 0.0,
        min_wealth: 0.0,
    },
];

pub fn service_spec(kind: ServiceKind) -> &'static ServiceSpec {
    &SERVICE_SPECS[kind as usize]
}

/// Resolve the evidenced magic craft active in a neighborhood (either city charter craft or an
/// active magic `DistrictTrait`). Returns `None` on non-magical towns/districts.
pub fn evidenced_local_craft(area: &Neighborhood) -> Option<Craft> {
    if let Some(c) = area.practised_craft {
        return Some(c);
    }
    for &t in &area.traits {
        match t {
            DistrictTrait::FireHearth => return Some(Craft::Fire),
            DistrictTrait::AuroraSpire => return Some(Craft::Aurora),
            DistrictTrait::PressureVault => return Some(Craft::Pressure),
            DistrictTrait::Ossuary => return Some(Craft::Salt),
            DistrictTrait::Greenwood => return Some(Craft::Greenwood),
            DistrictTrait::Veil => return Some(Craft::Veil),
            DistrictTrait::HallowedGround => return Some(Craft::Hallowed),
            _ => (),
        }
    }
    None
}

/// Civic/social/premises affinity multiplier for siting one [`ServiceKind`] on a specific lot
/// and optional Phase 6 [`Building`]. Never branches on district IDs.
pub fn service_affinity(
    kind: ServiceKind,
    area: &Neighborhood,
    lot: &Holding,
    building: Option<&Building>,
    c: &ServiceControls,
) -> f64 {
    let pkind = building.and_then(|b| b.premises_kind);
    let site_mult = service_site_bonus(kind, lot, pkind);
    let area_mult = service_area_bonus(kind, area, c);
    site_mult * area_mult
}

fn service_site_bonus(kind: ServiceKind, lot: &Holding, pkind: Option<PremisesKind>) -> f64 {
    match kind {
        ServiceKind::Well => {
            if lot.square_facing || lot.use_kind == HoldingUse::Court {
                1.55
            } else {
                1.0
            }
        }
        ServiceKind::Market => {
            let loc = if lot.square_facing {
                2.40
            } else if lot.corner {
                1.35
            } else {
                0.65
            };
            let bld = if matches!(
                pkind,
                Some(PremisesKind::CountingHouse | PremisesKind::GrandInn)
            ) {
                1.45
            } else {
                1.0
            };
            loc * bld
        }
        ServiceKind::Workshop => {
            if matches!(pkind, Some(PremisesKind::Guildhall | PremisesKind::Foundry)) {
                1.85
            } else {
                1.0
            }
        }
        ServiceKind::Shrine => {
            let bld = if matches!(pkind, Some(PremisesKind::ShrineHall)) {
                2.20
            } else {
                1.0
            };
            bld * if lot.square_facing { 1.30 } else { 1.0 }
        }
        ServiceKind::School => match pkind {
            Some(PremisesKind::AcademyHall) => 2.40,
            Some(PremisesKind::CivicHall | PremisesKind::Guildhall) => 1.20,
            _ => 1.0,
        },
        ServiceKind::Common => {
            if lot.square_facing {
                2.00
            } else {
                1.0
            }
        }
        ServiceKind::Watchpost => {
            if matches!(pkind, Some(PremisesKind::CivicHall)) {
                1.45
            } else {
                1.0
            }
        }
        ServiceKind::CraftWard => {
            let bld = if matches!(pkind, Some(PremisesKind::CraftSanctuary)) {
                2.40
            } else {
                1.0
            };
            bld * if lot.square_facing || lot.corner {
                1.35
            } else {
                1.0
            }
        }
        ServiceKind::Mill => {
            if matches!(
                pkind,
                Some(PremisesKind::Foundry | PremisesKind::ArtisanWorkshop)
            ) {
                1.25
            } else {
                1.0
            }
        }
        ServiceKind::Sanitation => 1.0,
    }
}

fn service_area_bonus(kind: ServiceKind, area: &Neighborhood, c: &ServiceControls) -> f64 {
    match kind {
        ServiceKind::Well => {
            let ten = if area.social == Some(SocialCharacter::Tenements) {
                1.30
            } else {
                1.0
            };
            let spr = if area.traits.contains(&DistrictTrait::Spring) {
                1.50
            } else {
                1.0
            };
            ten * spr
        }
        ServiceKind::Market => {
            if area.civic_order == CivicOrder::MerchantCouncil
                || area.social == Some(SocialCharacter::Guild)
            {
                1.35
            } else {
                1.0
            }
        }
        ServiceKind::Workshop => {
            if area.social == Some(SocialCharacter::Guild) {
                1.40
            } else {
                1.0
            }
        }
        ServiceKind::Sanitation => {
            let ten = if area.social == Some(SocialCharacter::Tenements) {
                1.45
            } else {
                1.0
            };
            let plan = if area.posture.planned_order >= 0.55 {
                1.25
            } else {
                1.0
            };
            ten * plan
        }
        ServiceKind::Shrine => {
            if area.civic_order == CivicOrder::Theocracy
                || area.traits.contains(&DistrictTrait::HallowedGround)
            {
                1.65
            } else {
                1.0
            }
        }
        ServiceKind::School => {
            let soc = if matches!(
                area.social,
                Some(SocialCharacter::Estates | SocialCharacter::Guild)
            ) {
                1.30
            } else {
                1.0
            };
            soc * (0.75 + 0.55 * c.civic)
        }
        ServiceKind::Common => {
            if matches!(
                area.civic_order,
                CivicOrder::Freehold | CivicOrder::CouncilOfElders | CivicOrder::Democracy
            ) || area.social == Some(SocialCharacter::FreeCommons)
            {
                1.45
            } else {
                1.0
            }
        }
        ServiceKind::Watchpost => {
            let ord = if matches!(
                area.civic_order,
                CivicOrder::Autocracy | CivicOrder::PrincelySeat | CivicOrder::SlaveHolding
            ) {
                1.35
            } else {
                1.0
            };
            ord * (0.65 + 1.15 * area.posture.fortification)
        }
        ServiceKind::CraftWard | ServiceKind::Mill => 1.0,
    }
}
