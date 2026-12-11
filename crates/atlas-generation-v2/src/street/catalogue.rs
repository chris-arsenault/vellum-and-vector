//! Declarative street-layout catalogue: street hierarchy tiers, physical grade/crossing
//! bounds, coupled street-plan styles, and continuous demand/posture grain profiles.
//!
//! Keeps facts separated from routing and geometry logic in `street/network.rs` and
//! `street/access.rs`. Never branches on district type IDs — responds strictly to
//! existing civic order, posture, social character, district traits, practised magic craft,
//! continuous demand, terrain, water, wind, and settlement scale.

use super::{Neighborhood, StreetControls, StreetKind};
use crate::{
    chance::Chance,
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
