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
    urban::{CivicOrder, Demand, DistrictTrait, SocialCharacter, SocialGrain, SocialParcels},
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Weighed};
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

/// The summed weight `pulls` give `key`.
fn pull<K: PartialEq>(pulls: &[(K, f64)], key: K) -> f64 {
    pulls
        .iter()
        .filter(|(k, _)| *k == key)
        .map(|(_, w)| w)
        .sum()
}

// ---------------------------------------------------------------------------
// Street tiers
// ---------------------------------------------------------------------------

/// One tier of the metric street hierarchy in [`STREET_TIERS`].
#[derive(Debug, Serialize)]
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

/// What draws a neighborhood toward a street style: its order, people, craft, traits,
/// ground and demand, and the order control.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StylePull {
    /// Added under each civic order.
    pub orders: &'static [(CivicOrder, f64)],
    /// Added per unit of the order posture's planning, citadel focus and lack of planning.
    pub planned: f64,
    pub citadel: f64,
    pub unplanned: f64,
    /// Added for each social character.
    pub socials: &'static [(SocialCharacter, f64)],
    /// Added where the area has no social character, and further where it wants green.
    pub unsocial: f64,
    pub unsocial_green: f64,
    /// Added for the craft the city practises.
    pub crafts: &'static [(Craft, f64)],
    /// Added for each district trait present.
    pub traits: &'static [(DistrictTrait, f64)],
    /// On sloping ground: the share of the weight kept, then the weight added at the slope's
    /// start and per unit of steepness.
    pub slope_keep: f64,
    pub slope: [f64; 2],
    /// On a shore: added at the shore's start and per unit of frontage.
    pub shore: [f64; 2],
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
        slope: [0., 0.],
        shore: [0., 0.],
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
#[derive(Debug, Serialize)]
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
    pub mean_slope: f64,
    pub water_frontage: f64,
    pub wind_strength: f64,
}

/// What a neighborhood brings to the choice of its street style.
pub struct StyleGround<'a> {
    pub area: &'a Neighborhood,
    pub site: SiteSignals,
    pub controls: &'a StreetControls,
}
/// Weight every style starts from.
const STYLE_BASE_WEIGHT: f64 = 0.22;
/// Sharpness of the style draw: the strongest pulls win most neighborhoods.
const STYLE_SHARPNESS: f64 = 2.5;

impl Weighed<StyleGround<'_>> for StreetStyleFacts {
    fn weight(&self, g: &StyleGround<'_>) -> f64 {
        let (a, site, c, p) = (g.area, g.site, g.controls, &self.pull);
        let social = match a.social {
            Some(s) => pull(p.socials, s),
            None if a.demand.green > 0.45 => p.unsocial + p.unsocial_green,
            None => p.unsocial,
        };
        let mut w = STYLE_BASE_WEIGHT
            + pull(p.orders, a.civic_order)
            + p.planned * a.posture.planned_order
            + p.citadel * a.posture.citadel_focus
            + p.unplanned * (1. - a.posture.planned_order)
            + social
            + a.practised_craft.map_or(0., |k| pull(p.crafts, k))
            + a.traits.iter().map(|t| pull(p.traits, *t)).sum::<f64>();
        if site.mean_slope > 0.065 {
            let steepness = ((site.mean_slope - 0.065) / 0.06).clamp(0., 3.5);
            w = w * p.slope_keep + p.slope[0] + p.slope[1] * steepness;
        }
        if site.water_frontage > 0.06 {
            let shore = ((site.water_frontage - 0.06) / 0.16).clamp(0., 3.0);
            w += p.shore[0] + p.shore[1] * shore;
        }
        if site.wind_strength > 0.85 {
            w += p.windy;
        }
        w += p.work * a.demand.work.clamp(0., 1.)
            + p.green * a.demand.green.clamp(0., 1.)
            + p.civic * a.demand.civic.clamp(0., 1.);
        if c.order >= 0.72 {
            let push = (c.order - 0.72) / 0.28;
            w = (w + p.ordered * push) * (1. - p.ordered_loss * push);
        } else if c.order <= 0.22 {
            let push = (0.22 - c.order) / 0.22;
            w = (w + p.unordered * push) * (1. - p.unordered_loss * push);
        }
        w.max(0.01).powf(STYLE_SHARPNESS)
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
                    (CivicOrder::Autocracy, 2.6),
                    (CivicOrder::PrincelySeat, 1.5),
                    (CivicOrder::Theocracy, 1.1),
                    (CivicOrder::SlaveHolding, 2.1),
                    (CivicOrder::MerchantCouncil, 0.9),
                    (CivicOrder::Democracy, 1.0),
                ],
                planned: 1.6,
                socials: &[
                    (SocialCharacter::Estates, 0.6),
                    (SocialCharacter::Guild, 0.9),
                ],
                crafts: &[(Craft::Salt, 2.8)],
                traits: &[(DistrictTrait::Ossuary, 2.4)],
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
                    (CivicOrder::Autocracy, 1.4),
                    (CivicOrder::PrincelySeat, 2.4),
                    (CivicOrder::Theocracy, 3.0),
                    (CivicOrder::CouncilOfElders, 0.4),
                ],
                citadel: 1.6,
                socials: &[(SocialCharacter::Estates, 0.9)],
                crafts: &[(Craft::Hallowed, 3.2), (Craft::Aurora, 1.2)],
                traits: &[
                    (DistrictTrait::HallowedGround, 3.6),
                    (DistrictTrait::AuroraSpire, 1.4),
                    (DistrictTrait::Spring, 0.7),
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
                    (CivicOrder::SlaveHolding, 0.4),
                    (CivicOrder::MerchantCouncil, 0.9),
                    (CivicOrder::Freehold, 2.5),
                    (CivicOrder::CouncilOfElders, 2.2),
                    (CivicOrder::Democracy, 1.6),
                ],
                unplanned: 1.4,
                socials: &[
                    (SocialCharacter::Tenements, 1.8),
                    (SocialCharacter::Newcomers, 2.2),
                    (SocialCharacter::FreeCommons, 1.5),
                ],
                unsocial: 1.8,
                traits: &[(DistrictTrait::Ruins, 0.8), (DistrictTrait::OldWall, 0.8)],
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
                crafts: &[(Craft::Aurora, 2.2)],
                traits: &[(DistrictTrait::AuroraSpire, 2.4)],
                slope: [2.8, 2.6],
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
                orders: &[(CivicOrder::MerchantCouncil, 1.2)],
                socials: &[(SocialCharacter::Guild, 0.7)],
                crafts: &[(Craft::Pressure, 2.4)],
                traits: &[(DistrictTrait::PressureVault, 2.8)],
                shore: [2.4, 2.4],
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
                    (CivicOrder::Freehold, 0.9),
                    (CivicOrder::CouncilOfElders, 0.8),
                    (CivicOrder::Democracy, 0.7),
                ],
                socials: &[
                    (SocialCharacter::Estates, 2.4),
                    (SocialCharacter::FreeCommons, 1.6),
                ],
                unsocial_green: 1.1,
                crafts: &[(Craft::Greenwood, 3.8)],
                traits: &[
                    (DistrictTrait::Greenwood, 3.8),
                    (DistrictTrait::Rookery, 3.8),
                    (DistrictTrait::Spring, 1.4),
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
                    (SocialCharacter::Tenements, 0.6),
                    (SocialCharacter::Newcomers, 1.7),
                ],
                crafts: &[(Craft::Veil, 4.2)],
                traits: &[
                    (DistrictTrait::Veil, 4.5),
                    (DistrictTrait::Ruins, 2.2),
                    (DistrictTrait::OldWall, 2.2),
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
                    (CivicOrder::Autocracy, 0.6),
                    (CivicOrder::SlaveHolding, 1.4),
                    (CivicOrder::MerchantCouncil, 1.5),
                ],
                socials: &[
                    (SocialCharacter::Tenements, 1.1),
                    (SocialCharacter::Guild, 2.1),
                ],
                crafts: &[
                    (Craft::Fire, 3.4),
                    (Craft::Pressure, 1.1),
                    (Craft::Salt, 0.8),
                ],
                traits: &[(DistrictTrait::FireHearth, 3.8)],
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
    let ground = StyleGround {
        area,
        site,
        controls: c,
    };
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
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UseLift {
    pub crafts: &'static [Craft],
    pub traits: &'static [DistrictTrait],
    pub factor: f64,
}
impl UseLift {
    fn applies(&self, area: &Neighborhood) -> bool {
        area.practised_craft
            .is_some_and(|c| self.crafts.contains(&c))
            || area.traits.iter().any(|t| self.traits.contains(t))
    }
}

/// One [`HoldingUse`] of [`HOLDING_USES`].
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HoldingUseFacts {
    #[serde(flatten)]
    pub entry: Entry<HoldingUse>,
    /// Published feature kind.
    pub feature_kind: &'static str,
    /// Multiplier under each social character.
    pub socials: &'static [(SocialCharacter, f64)],
    /// Multiplier where the area has no social character (standalone towns).
    pub unsocial: f64,
    pub lifts: &'static [UseLift],
    /// Multiplier under each street style.
    pub styles: &'static [(StreetStyle, f64)],
}
impl HoldingUseFacts {
    /// How strongly `area`'s people, craft, traits and street style favour this use.
    pub fn bias(&self, area: &Neighborhood) -> f64 {
        let social = area.social.map_or(self.unsocial, |s| {
            self.socials
                .iter()
                .find(|(k, _)| *k == s)
                .map_or(1., |(_, w)| *w)
        });
        let lifts: f64 = self
            .lifts
            .iter()
            .filter(|l| l.applies(area))
            .map(|l| l.factor)
            .product();
        let styles: f64 = self
            .styles
            .iter()
            .filter(|(s, _)| *s == area.style)
            .map(|(_, w)| w)
            .product();
        social * lifts * styles
    }
}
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

/// What a parcel's site brings to the choice of its use.
pub struct HoldingSite<'a> {
    pub area: &'a Neighborhood,
    pub site: ParcelSiteContext,
    pub controls: &'a HoldingControls,
    /// The area's demand as felt at this site.
    demand: Demand,
    /// Whether the site lies in a dense urban district outside the estates.
    dense_urban: bool,
    /// Whether the site faces a square or holds a corner of a main street.
    prime_front: bool,
}
impl<'a> HoldingSite<'a> {
    pub fn new(
        area: &'a Neighborhood,
        site: ParcelSiteContext,
        controls: &'a HoldingControls,
    ) -> Self {
        let demand = area.demand.at_site(
            site.street_kind.item().frontage_access,
            site.local_intensity,
            site.ground.hazard,
            site.grade,
        );
        let dense_urban = area.district.is_some()
            && site.local_intensity >= 0.56
            && area.social != Some(SocialCharacter::Estates);
        let prime_front = site.square_facing
            || (site.corner
                && matches!(site.street_kind, StreetKind::Principal | StreetKind::Street));
        Self {
            area,
            site,
            controls,
            demand,
            dense_urban,
            prime_front,
        }
    }
    /// Dense active street frontages avoid punching random empty green holes.
    fn green_suppress(&self) -> f64 {
        if self.prime_front {
            0.04
        } else if self.dense_urban {
            0.14
        } else {
            1.0
        }
    }
    /// Prime corners and market squares strongly attract trading premises.
    fn trade_boost(&self) -> f64 {
        let s = &self.site;
        let trade_intensity = (0.32 + 0.90 * s.local_intensity).clamp(0.32, 1.15);
        if s.square_facing {
            2.35
        } else if s.corner && matches!(s.street_kind, StreetKind::Principal | StreetKind::Street) {
            1.55 * trade_intensity
        } else if s.street_kind == StreetKind::Principal {
            (1.15 + 0.35 * self.area.posture.use_mixing) * trade_intensity
        } else if s.street_kind == StreetKind::Alley {
            0.28
        } else {
            0.72 * trade_intensity
        }
    }
    fn civic_boost(&self) -> f64 {
        let s = &self.site;
        if s.square_facing {
            2.10
        } else if s.corner {
            1.25
        } else if s.street_kind == StreetKind::Alley {
            0.35
        } else {
            1.0
        }
    }
    fn work_boost(&self) -> f64 {
        let s = &self.site;
        if matches!(s.street_kind, StreetKind::Alley | StreetKind::Lane) && !s.square_facing {
            1.20
        } else {
            1.0
        }
    }
    fn dwelling_boost(&self) -> f64 {
        let s = &self.site;
        if s.street_kind == StreetKind::Alley {
            1.35
        } else if s.square_facing {
            0.72
        } else if !self.dense_urban {
            1.45
        } else {
            1.0
        }
    }
}
impl Weighed<HoldingSite<'_>> for HoldingUseFacts {
    fn weight(&self, h: &HoldingSite<'_>) -> f64 {
        let (d, s, c) = (&h.demand, &h.site, h.controls);
        let site = match self.entry.key {
            HoldingUse::Dwelling => d.housing * h.dwelling_boost(),
            HoldingUse::WorkYard => d.work * h.work_boost(),
            HoldingUse::Trading => d.trade * h.trade_boost(),
            HoldingUse::Civic => d.civic * 0.65 * h.civic_boost(),
            HoldingUse::Court => d.civic * s.local_intensity * 0.22 * h.green_suppress(),
            HoldingUse::Garden => {
                d.green * (c.gardens + s.ground.fertility * 0.32) * h.green_suppress()
            }
            HoldingUse::Common => {
                d.green * (c.commons + s.ground.woodland * 0.42) * h.green_suppress()
            }
            // Farm holdings follow the land, never a town parcel's draw.
            HoldingUse::Field
            | HoldingUse::Pasture
            | HoldingUse::Orchard
            | HoldingUse::Farmstead => 0.,
        };
        site * self.bias(h.area)
    }
}

/// Floods drive houses off low ground and leave it to gardens and commons.
const FLOOD_DWELLING: UseLift = UseLift {
    crafts: &[],
    traits: &[DistrictTrait::Flood],
    factor: 0.78,
};

const fn holding_use(
    entry: Entry<HoldingUse>,
    feature_kind: &'static str,
    socials: &'static [(SocialCharacter, f64)],
    unsocial: f64,
    lifts: &'static [UseLift],
) -> HoldingUseFacts {
    HoldingUseFacts {
        entry,
        feature_kind,
        socials,
        unsocial,
        lifts,
        styles: &[],
    }
}
/// A farm holding, which the land gives rather than the town.
const fn farm_use(entry: Entry<HoldingUse>, feature_kind: &'static str) -> HoldingUseFacts {
    holding_use(entry, feature_kind, &[], 1., &[])
}

use SocialCharacter::{Estates, FreeCommons, Guild, Newcomers, Tenements};

pub static HOLDING_USES: Catalogue<HoldingUseFacts> = Catalogue {
    id: "holding-use",
    name: "Holding uses",
    about: "What a parcel of a town or its fields is used for, and how a neighborhood's \
            people, craft, traits and street style favour each use.",
    items: &[
        holding_use(
            Entry::new(HoldingUse::Dwelling, "House lot"),
            "house-lot",
            &[
                (Tenements, 1.45),
                (Estates, 1.15),
                (Guild, 0.95),
                (Newcomers, 1.25),
                (FreeCommons, 1.05),
            ],
            1.30,
            &[FLOOD_DWELLING],
        ),
        HoldingUseFacts {
            styles: &[(StreetStyle::FoundrySpines, 1.30)],
            ..holding_use(
                Entry::new(HoldingUse::WorkYard, "Work yard"),
                "work-yard",
                &[
                    (Tenements, 0.85),
                    (Estates, 0.35),
                    (Guild, 1.45),
                    (Newcomers, 1.15),
                    (FreeCommons, 0.90),
                ],
                0.90,
                &[UseLift {
                    crafts: &[Craft::Fire],
                    traits: &[DistrictTrait::FireHearth, DistrictTrait::PressureVault],
                    factor: 1.45,
                }],
            )
        },
        holding_use(
            Entry::new(HoldingUse::Trading, "Trading lot"),
            "trading-lot",
            &[
                (Tenements, 0.90),
                (Estates, 0.45),
                (Guild, 1.30),
                (Newcomers, 1.15),
                (FreeCommons, 0.95),
            ],
            0.85,
            &[],
        ),
        holding_use(
            Entry::new(HoldingUse::Civic, "Civic lot"),
            "civic-lot",
            &[
                (Tenements, 0.65),
                (Estates, 0.90),
                (Guild, 1.15),
                (Newcomers, 0.70),
                (FreeCommons, 1.15),
            ],
            0.85,
            &[UseLift {
                crafts: &[Craft::Hallowed],
                traits: &[DistrictTrait::HallowedGround, DistrictTrait::AuroraSpire],
                factor: 1.55,
            }],
        ),
        holding_use(
            Entry::new(HoldingUse::Court, "Court"),
            "court",
            &[
                (Tenements, 1.50),
                (Estates, 0.45),
                (Guild, 0.90),
                (Newcomers, 0.95),
                (FreeCommons, 0.75),
            ],
            0.30,
            &[],
        ),
        holding_use(
            Entry::new(HoldingUse::Garden, "Garden"),
            "garden",
            &[
                (Tenements, 0.20),
                (Estates, 1.95),
                (Guild, 0.55),
                (Newcomers, 0.45),
                (FreeCommons, 1.30),
            ],
            1.25,
            &[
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
        ),
        holding_use(
            Entry::new(HoldingUse::Common, "Common"),
            "common",
            &[
                (Tenements, 0.25),
                (Estates, 0.80),
                (Guild, 0.50),
                (Newcomers, 0.40),
                (FreeCommons, 1.35),
            ],
            0.95,
            &[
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
        ),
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
}

/// One [`TradeSpecialty`] of [`TRADES`] — standing/nuisance influence, mixed-use
/// residential share, economy affinities, and optional magic-craft requirement.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeFacts {
    #[serde(flatten)]
    pub entry: Entry<TradeSpecialty>,
    /// The trade's name on published premises.
    pub published_as: &'static str,
    pub occupation: Occupation,
    pub standing_delta: f64,
    pub trade_draw: f64,
    pub nuisance: f64,
    pub residential_share: f64,
    pub min_standing: f64,
    /// The craft whose practice or landscape the trade needs.
    pub craft: Option<Craft>,
    /// The settlement economies the trade serves.
    pub economies: &'static [Trade],
    /// Added to its weight as a signature trade under each street style.
    pub styles: &'static [(StreetStyle, f64)],
    /// Added to its weight as a signature trade for each district trait present.
    pub traits: &'static [(DistrictTrait, f64)],
    /// Multipliers on its weight for a lot on a square or corner, and for any other lot.
    pub frontage: [f64; 2],
}
impl TradeFacts {
    /// Whether `area` practises the trade's craft or holds its landscape.
    fn craft_open(&self, area: &Neighborhood) -> bool {
        self.craft.is_none_or(|c| {
            area.practised_craft == Some(c) || area.traits.contains(&DistrictTrait::of_craft(c))
        })
    }
}
closed_catalogue!(TradeSpecialty, TradeFacts, TRADES);

/// What a neighborhood brings to the choice of its signature trades.
pub struct SignatureGround<'a> {
    pub area: &'a Neighborhood,
    pub economy_trade: Option<Trade>,
}
impl Weighed<SignatureGround<'_>> for TradeFacts {
    fn weight(&self, g: &SignatureGround<'_>) -> f64 {
        let area = g.area;
        if !self.craft_open(area) {
            return 0.;
        }
        let mut w = if self.craft.is_some() { 3.2 } else { 0.25 };
        if g.economy_trade.is_some_and(|t| self.economies.contains(&t)) {
            w += 1.65;
        }
        w += pull(self.styles, area.style);
        if matches!(
            area.social,
            Some(SocialCharacter::Estates | SocialCharacter::Guild)
        ) && self.min_standing >= 0.30
        {
            w += 1.25;
        }
        w + area
            .traits
            .iter()
            .map(|t| pull(self.traits, *t))
            .sum::<f64>()
    }
}

/// What a lot brings to the choice of the trade its premises carry.
pub struct TradeSite<'a, 's> {
    pub site: &'s PremisesSiteInput<'a>,
    pub allowed: &'s [Occupation],
    pub standing: f64,
    pub clustering: f64,
}
impl Weighed<TradeSite<'_, '_>> for TradeFacts {
    fn weight(&self, t: &TradeSite<'_, '_>) -> f64 {
        let (site, area) = (t.site, t.site.area);
        if !t.allowed.contains(&self.occupation) || !self.craft_open(area) {
            return 0.;
        }
        let mut w = 0.35 + 0.45 * self.trade_draw;
        if t.standing < self.min_standing {
            w *= 0.20;
        } else if self.min_standing >= 0.30 {
            w *= 1.0 + 1.4 * (t.standing - self.min_standing);
        }
        if site.signatures.contains(&self.entry.key) {
            w *= 2.35;
        }
        if site
            .economy_trade
            .is_some_and(|tr| self.economies.contains(&tr))
        {
            w *= 1.45;
        }
        // Street trade clustering: earlier shops/workshops along this street attract peers.
        let same_street = site.street_trades[self.entry.key.ordinal()];
        if same_street > 0.0 {
            w *= 1.0 + t.clustering * 4.5 * same_street.min(2.5);
        }
        // High-standing streets push high-nuisance workshops (tanners, heavy smithies) away.
        if self.nuisance > 0.4 && t.standing > 0.55 {
            w *= (1.0 - 0.75 * self.nuisance * area.posture.standing_segregation).clamp(0.10, 1.0);
        }
        w *= if site.lot.square_facing || site.lot.corner {
            self.frontage[0]
        } else {
            self.frontage[1]
        };
        w.max(0.02)
    }
}

/// A trade with no style, trait or frontage leanings.
#[allow(clippy::too_many_arguments)]
const fn trade(
    entry: Entry<TradeSpecialty>,
    published_as: &'static str,
    occupation: Occupation,
    [standing_delta, trade_draw, nuisance, residential_share, min_standing]: [f64; 5],
    craft: Option<Craft>,
    economies: &'static [Trade],
) -> TradeFacts {
    TradeFacts {
        entry,
        published_as,
        occupation,
        standing_delta,
        trade_draw,
        nuisance,
        residential_share,
        min_standing,
        craft,
        economies,
        styles: &[],
        traits: &[],
        frontage: [1., 1.],
    }
}

/// Trades a waterfront comb gathers on its quays.
const QUAYSIDE: &[(StreetStyle, f64)] = &[(StreetStyle::WaterfrontComb, 1.8)];
/// Trades foundry spines gather in their yards.
const YARDSIDE: &[(StreetStyle, f64)] = &[(StreetStyle::FoundrySpines, 1.7)];
/// Trades hallowed ground draws.
const HALLOWED: &[(DistrictTrait, f64)] = &[(DistrictTrait::HallowedGround, 1.6)];

pub static TRADES: Catalogue<TradeFacts> = Catalogue {
    id: "trade-specialty",
    name: "Trades",
    about: "The trades a town's shops, workshops, stores and inns carry: their standing, \
            nuisance and pull on custom, the economies and crafts they serve, and where \
            they gather.",
    items: &[
        TradeFacts {
            styles: YARDSIDE,
            ..trade(
                Entry::new(TradeSpecialty::Smith, "Smith"),
                "smith",
                Occupation::Workshop,
                [-0.06, 0.70, 0.55, 0.34, 0.0],
                None,
                &[Trade::Ore, Trade::Craft],
            )
        },
        trade(
            Entry::new(TradeSpecialty::Carpenter, "Carpenter"),
            "carpenter",
            Occupation::Workshop,
            [-0.02, 0.55, 0.30, 0.36, 0.0],
            None,
            &[Trade::Timber, Trade::Craft],
        ),
        trade(
            Entry::new(TradeSpecialty::Baker, "Baker"),
            "baker",
            Occupation::Shop,
            [0.02, 0.80, 0.12, 0.42, 0.0],
            None,
            &[Trade::Grain, Trade::Service],
        ),
        trade(
            Entry::new(TradeSpecialty::Weaver, "Weaver"),
            "weaver",
            Occupation::Shop,
            [0.05, 0.72, 0.08, 0.44, 0.12],
            None,
            &[Trade::Livestock, Trade::Craft],
        ),
        trade(
            Entry::new(TradeSpecialty::Tanner, "Tanner"),
            "tanner",
            Occupation::Workshop,
            [-0.22, 0.35, 0.88, 0.24, 0.0],
            None,
            &[Trade::Livestock, Trade::Hunting],
        ),
        TradeFacts {
            styles: YARDSIDE,
            ..trade(
                Entry::new(TradeSpecialty::Potter, "Potter"),
                "potter",
                Occupation::Workshop,
                [-0.04, 0.52, 0.35, 0.36, 0.0],
                None,
                &[Trade::Ore, Trade::Craft],
            )
        },
        TradeFacts {
            styles: QUAYSIDE,
            ..trade(
                Entry::new(TradeSpecialty::Chandler, "Chandler"),
                "chandler",
                Occupation::Shop,
                [0.03, 0.76, 0.10, 0.40, 0.08],
                None,
                &[Trade::Fish, Trade::Transport, Trade::Service],
            )
        },
        trade(
            Entry::new(TradeSpecialty::Apothecary, "Apothecary"),
            "apothecary",
            Occupation::Shop,
            [0.11, 0.82, 0.06, 0.40, 0.25],
            None,
            &[Trade::Service, Trade::Timber, Trade::Peat],
        ),
        trade(
            Entry::new(TradeSpecialty::Jeweler, "Jeweler"),
            "jeweler",
            Occupation::Shop,
            [0.18, 0.90, 0.0, 0.36, 0.46],
            None,
            &[Trade::Ore, Trade::Craft, Trade::Service],
        ),
        TradeFacts {
            traits: HALLOWED,
            ..trade(
                Entry::new(TradeSpecialty::Bookseller, "Bookseller"),
                "bookseller",
                Occupation::Shop,
                [0.16, 0.84, 0.0, 0.38, 0.40],
                None,
                &[Trade::Service, Trade::Craft],
            )
        },
        trade(
            Entry::new(TradeSpecialty::Mercer, "Mercer"),
            "mercer",
            Occupation::Shop,
            [0.14, 0.92, 0.0, 0.38, 0.34],
            None,
            &[Trade::Transport, Trade::Service, Trade::Livestock],
        ),
        TradeFacts {
            styles: QUAYSIDE,
            ..trade(
                Entry::new(TradeSpecialty::Shipwright, "Shipwright"),
                "shipwright",
                Occupation::Workshop,
                [0.02, 0.62, 0.42, 0.28, 0.0],
                None,
                &[Trade::Fish, Trade::Timber, Trade::Transport],
            )
        },
        TradeFacts {
            styles: QUAYSIDE,
            ..trade(
                Entry::new(TradeSpecialty::Provisioner, "Provisioner"),
                "provisioner",
                Occupation::Warehouse,
                [0.01, 0.65, 0.18, 0.18, 0.0],
                None,
                &[Trade::Grain, Trade::Fish, Trade::Transport],
            )
        },
        TradeFacts {
            // Taverns seek the custom of squares and corners.
            frontage: [1.65, 0.45],
            ..trade(
                Entry::new(TradeSpecialty::Tavern, "Tavern and inn"),
                "tavern-inn",
                Occupation::Inn,
                [0.06, 0.95, 0.16, 0.68, 0.0],
                None,
                &[Trade::Transport, Trade::Service, Trade::Grain],
            )
        },
        trade(
            Entry::new(TradeSpecialty::Stables, "Stables"),
            "stables",
            Occupation::Warehouse,
            [-0.05, 0.58, 0.48, 0.16, 0.0],
            None,
            &[Trade::Transport, Trade::Livestock],
        ),
        TradeFacts {
            styles: YARDSIDE,
            ..trade(
                Entry::new(TradeSpecialty::FireForge, "Fire forge"),
                "fire-forge",
                Occupation::Workshop,
                [0.06, 0.85, 0.65, 0.30, 0.15],
                Some(Craft::Fire),
                &[Trade::Ore, Trade::Craft],
            )
        },
        trade(
            Entry::new(TradeSpecialty::AuroraObservatory, "Aurora observatory"),
            "aurora-observatory",
            Occupation::Institution,
            [0.22, 0.72, 0.0, 0.25, 0.35],
            Some(Craft::Aurora),
            &[Trade::Service],
        ),
        trade(
            Entry::new(TradeSpecialty::PressureWorks, "Pressure works"),
            "pressure-works",
            Occupation::Workshop,
            [0.04, 0.78, 0.45, 0.26, 0.10],
            Some(Craft::Pressure),
            &[Trade::Craft, Trade::Transport],
        ),
        trade(
            Entry::new(TradeSpecialty::SaltRefinery, "Salt refinery"),
            "salt-refinery",
            Occupation::Workshop,
            [0.05, 0.76, 0.38, 0.26, 0.10],
            Some(Craft::Salt),
            &[Trade::Water, Trade::Ore, Trade::Craft],
        ),
        trade(
            Entry::new(
                TradeSpecialty::GreenwoodConservatory,
                "Greenwood conservatory",
            ),
            "greenwood-conservatory",
            Occupation::Shop,
            [0.18, 0.80, 0.0, 0.38, 0.25],
            Some(Craft::Greenwood),
            &[Trade::Timber, Trade::Service],
        ),
        trade(
            Entry::new(TradeSpecialty::VeilCuriosity, "Veil curiosity"),
            "veil-curiosity",
            Occupation::Shop,
            [0.08, 0.86, 0.12, 0.34, 0.20],
            Some(Craft::Veil),
            &[Trade::Service, Trade::Craft],
        ),
        TradeFacts {
            traits: HALLOWED,
            ..trade(
                Entry::new(TradeSpecialty::HallowedScriptorium, "Hallowed scriptorium"),
                "hallowed-scriptorium",
                Occupation::Institution,
                [0.24, 0.75, 0.0, 0.28, 0.30],
                Some(Craft::Hallowed),
                &[Trade::Service],
            )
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
    let ground = SignatureGround {
        area,
        economy_trade,
    };
    draw.items(&TRADES, [7., 0.], &ground, count)
        .into_iter()
        .map(|t| t.entry.key)
        .collect()
}

// ---------------------------------------------------------------------------
// Premises
// ---------------------------------------------------------------------------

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
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PremisesFacts {
    #[serde(flatten)]
    pub entry: Entry<PremisesKind>,
    /// The premises' name on published buildings.
    pub published_as: &'static str,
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
closed_catalogue!(PremisesKind, PremisesFacts, PREMISES);

/// What a civic lot brings to the choice of the institution it houses.
pub struct InstitutionSite<'a, 's> {
    pub site: &'s PremisesSiteInput<'a>,
    pub standing: f64,
    pub prime: bool,
}
impl Weighed<InstitutionSite<'_, '_>> for PremisesFacts {
    fn weight(&self, i: &InstitutionSite<'_, '_>) -> f64 {
        let area = i.site.area;
        let favoured = |yes: bool, [then, otherwise]: [f64; 2]| if yes { then } else { otherwise };
        match self.entry.key {
            PremisesKind::CivicHall => favoured(i.prime, [2.0, 0.8]),
            PremisesKind::Guildhall => favoured(
                matches!(
                    area.civic_order,
                    CivicOrder::MerchantCouncil | CivicOrder::Democracy
                ) || area.social == Some(SocialCharacter::Guild),
                [2.2, 0.7],
            ),
            PremisesKind::ShrineHall => favoured(
                area.civic_order == CivicOrder::Theocracy
                    || area.traits.contains(&DistrictTrait::HallowedGround),
                [2.4, 1.0],
            ),
            PremisesKind::AcademyHall => favoured(
                i.standing >= 0.55 && i.site.lot_area_m2 >= 110.,
                [1.2, 0.35],
            ),
            PremisesKind::CraftSanctuary => favoured(area.practised_craft.is_some(), [2.1, 0.]),
            // Homes, shops, workshops, stores and inns are never institutions.
            _ => 0.,
        }
    }
}

#[allow(clippy::too_many_arguments)]
const fn premises(
    entry: Entry<PremisesKind>,
    published_as: &'static str,
    occupation: Occupation,
    form: Form,
    tier: u8,
    [depth_share, residential_share, standing_delta]: [f64; 3],
    [min_frontage_m, min_area_m2]: [f64; 2],
) -> PremisesFacts {
    PremisesFacts {
        entry,
        published_as,
        occupation,
        form,
        tier,
        depth_share,
        residential_share,
        standing_delta,
        min_frontage_m,
        min_area_m2,
    }
}

pub static PREMISES: Catalogue<PremisesFacts> = Catalogue {
    id: "premises",
    name: "Premises",
    about: "The buildings that stand on a town's lots, from cottages to guildhalls: their \
            occupation and form, how much of the lot they cover, who lives in them and the \
            standing they lend their street.",
    items: &[
        premises(
            Entry::new(PremisesKind::Cottage, "Cottage"),
            "cottage",
            Occupation::Home,
            Form::Detached,
            1,
            [0.56, 0.90, 0.0],
            [4.5, 24.],
        ),
        premises(
            Entry::new(PremisesKind::Farmhouse, "Farmhouse"),
            "farmhouse",
            Occupation::Home,
            Form::Detached,
            1,
            [0.42, 0.85, 0.02],
            [7.0, 80.],
        ),
        premises(
            Entry::new(PremisesKind::Townhouse, "Townhouse"),
            "townhouse",
            Occupation::Home,
            Form::RowHouse,
            2,
            [0.84, 0.90, 0.06],
            [4.5, 24.],
        ),
        premises(
            Entry::new(PremisesKind::RowTenement, "Row tenement"),
            "row-tenement",
            Occupation::Home,
            Form::Tenement,
            1,
            [0.90, 0.94, -0.05],
            [4.2, 24.],
        ),
        premises(
            Entry::new(PremisesKind::CourtyardHouse, "Courtyard house"),
            "courtyard-house",
            Occupation::Home,
            Form::CourtHouse,
            2,
            [0.82, 0.84, 0.16],
            [11.0, 140.],
        ),
        premises(
            Entry::new(PremisesKind::Manor, "Manor"),
            "manor",
            Occupation::Home,
            Form::Compound,
            3,
            [0.62, 0.72, 0.28],
            [14.0, 260.],
        ),
        premises(
            Entry::new(PremisesKind::Outbuilding, "Outbuilding"),
            "outbuilding",
            Occupation::Warehouse,
            Form::Detached,
            1,
            [0.34, 0.0, 0.0],
            [4.0, 20.],
        ),
        premises(
            Entry::new(PremisesKind::Shopfront, "Shopfront"),
            "shopfront",
            Occupation::Shop,
            Form::RowHouse,
            1,
            [0.85, 0.40, 0.04],
            [4.2, 24.],
        ),
        premises(
            Entry::new(PremisesKind::CountingHouse, "Counting house"),
            "counting-house",
            Occupation::Shop,
            Form::Hall,
            3,
            [0.86, 0.30, 0.22],
            [9.0, 110.],
        ),
        premises(
            Entry::new(PremisesKind::ArtisanWorkshop, "Artisan workshop"),
            "artisan-workshop",
            Occupation::Workshop,
            Form::Workshop,
            1,
            [0.82, 0.34, -0.02],
            [4.5, 28.],
        ),
        premises(
            Entry::new(PremisesKind::Foundry, "Foundry"),
            "foundry",
            Occupation::Workshop,
            Form::Compound,
            3,
            [0.84, 0.24, -0.08],
            [10.0, 120.],
        ),
        premises(
            Entry::new(PremisesKind::Storehouse, "Storehouse"),
            "storehouse",
            Occupation::Warehouse,
            Form::Compound,
            2,
            [0.84, 0.12, -0.03],
            [6.0, 45.],
        ),
        premises(
            Entry::new(PremisesKind::TavernInn, "Tavern inn"),
            "tavern-inn",
            Occupation::Inn,
            Form::Hall,
            2,
            [0.84, 0.68, 0.05],
            [6.0, 50.],
        ),
        premises(
            Entry::new(PremisesKind::GrandInn, "Grand inn"),
            "grand-inn",
            Occupation::Inn,
            Form::CourtHouse,
            3,
            [0.86, 0.72, 0.18],
            [10.0, 130.],
        ),
        premises(
            Entry::new(PremisesKind::ShrineHall, "Shrine hall"),
            "shrine-hall",
            Occupation::Institution,
            Form::Hall,
            2,
            [0.72, 0.14, 0.18],
            [6.0, 55.],
        ),
        premises(
            Entry::new(PremisesKind::Guildhall, "Guildhall"),
            "guildhall",
            Occupation::Institution,
            Form::Hall,
            3,
            [0.82, 0.12, 0.24],
            [9.0, 110.],
        ),
        premises(
            Entry::new(PremisesKind::CivicHall, "Civic hall"),
            "civic-hall",
            Occupation::Institution,
            Form::Hall,
            3,
            [0.80, 0.10, 0.26],
            [9.0, 110.],
        ),
        premises(
            Entry::new(PremisesKind::AcademyHall, "Academy hall"),
            "academy-hall",
            Occupation::Institution,
            Form::CourtHouse,
            3,
            [0.78, 0.24, 0.24],
            [10.0, 120.],
        ),
        premises(
            Entry::new(PremisesKind::CraftSanctuary, "Craft sanctuary"),
            "craft-sanctuary",
            Occupation::Institution,
            Form::Hall,
            3,
            [0.78, 0.20, 0.22],
            [7.5, 80.],
        ),
    ],
};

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
    let institution = InstitutionSite {
        site,
        standing: eff_standing,
        prime,
    };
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
    let ground = TradeSite {
        site,
        allowed,
        standing: eff_standing,
        clustering,
    };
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
#[derive(Debug, Serialize)]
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
}
closed_catalogue!(ServiceKind, ServiceFacts, SERVICES);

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
        self.site_bonus(lot, premises) * self.area_bonus(area, c)
    }

    fn site_bonus(&self, lot: &Holding, pkind: Option<PremisesKind>) -> f64 {
        let on = |yes: bool, bonus: f64| if yes { bonus } else { 1.0 };
        match self.entry.key {
            ServiceKind::Well => on(lot.square_facing || lot.use_kind == HoldingUse::Court, 1.55),
            ServiceKind::Market => {
                let loc = if lot.square_facing {
                    2.40
                } else if lot.corner {
                    1.35
                } else {
                    0.65
                };
                loc * on(
                    matches!(
                        pkind,
                        Some(PremisesKind::CountingHouse | PremisesKind::GrandInn)
                    ),
                    1.45,
                )
            }
            ServiceKind::Workshop => on(
                matches!(pkind, Some(PremisesKind::Guildhall | PremisesKind::Foundry)),
                1.85,
            ),
            ServiceKind::Shrine => {
                on(pkind == Some(PremisesKind::ShrineHall), 2.20) * on(lot.square_facing, 1.30)
            }
            ServiceKind::School => match pkind {
                Some(PremisesKind::AcademyHall) => 2.40,
                Some(PremisesKind::CivicHall | PremisesKind::Guildhall) => 1.20,
                _ => 1.0,
            },
            ServiceKind::Common => on(lot.square_facing, 2.00),
            ServiceKind::Watchpost => on(pkind == Some(PremisesKind::CivicHall), 1.45),
            ServiceKind::CraftWard => {
                on(pkind == Some(PremisesKind::CraftSanctuary), 2.40)
                    * on(lot.square_facing || lot.corner, 1.35)
            }
            ServiceKind::Mill => on(
                matches!(
                    pkind,
                    Some(PremisesKind::Foundry | PremisesKind::ArtisanWorkshop)
                ),
                1.25,
            ),
            ServiceKind::Sanitation => 1.0,
        }
    }

    fn area_bonus(&self, area: &Neighborhood, c: &ServiceControls) -> f64 {
        let on = |yes: bool, bonus: f64| if yes { bonus } else { 1.0 };
        let social = |s: SocialCharacter| area.social == Some(s);
        match self.entry.key {
            ServiceKind::Well => {
                on(social(SocialCharacter::Tenements), 1.30)
                    * on(area.traits.contains(&DistrictTrait::Spring), 1.50)
            }
            ServiceKind::Market => on(
                area.civic_order == CivicOrder::MerchantCouncil || social(SocialCharacter::Guild),
                1.35,
            ),
            ServiceKind::Workshop => on(social(SocialCharacter::Guild), 1.40),
            ServiceKind::Sanitation => {
                on(social(SocialCharacter::Tenements), 1.45)
                    * on(area.posture.planned_order >= 0.55, 1.25)
            }
            ServiceKind::Shrine => on(
                area.civic_order == CivicOrder::Theocracy
                    || area.traits.contains(&DistrictTrait::HallowedGround),
                1.65,
            ),
            ServiceKind::School => {
                on(
                    social(SocialCharacter::Estates) || social(SocialCharacter::Guild),
                    1.30,
                ) * (0.75 + 0.55 * c.civic)
            }
            ServiceKind::Common => on(
                matches!(
                    area.civic_order,
                    CivicOrder::Freehold | CivicOrder::CouncilOfElders | CivicOrder::Democracy
                ) || social(SocialCharacter::FreeCommons),
                1.45,
            ),
            ServiceKind::Watchpost => {
                on(
                    matches!(
                        area.civic_order,
                        CivicOrder::Autocracy | CivicOrder::PrincelySeat | CivicOrder::SlaveHolding
                    ),
                    1.35,
                ) * (0.65 + 1.15 * area.posture.fortification)
            }
            ServiceKind::CraftWard | ServiceKind::Mill => 1.0,
        }
    }
}

const fn service(
    entry: Entry<ServiceKind>,
    feature_kind: &'static str,
    [reach_mult, base_need, min_spacing_m]: [f64; 3],
    [min_density, min_wealth]: [f64; 2],
) -> ServiceFacts {
    ServiceFacts {
        entry,
        feature_kind,
        reach_mult,
        base_need,
        min_spacing_m,
        min_density,
        min_wealth,
    }
}

pub static SERVICES: Catalogue<ServiceFacts> = Catalogue {
    id: "service",
    name: "Local services",
    about: "The everyday works a neighborhood keeps where its people need them: wells, \
            mills, markets, shrines, schools, watchhouses and the rest, each with the reach \
            it serves and the need that justifies it.",
    items: &[
        service(
            Entry::new(ServiceKind::Well, "Well"),
            "well",
            [0.65, 32.0, 95.0],
            [0.0, 0.0],
        ),
        service(
            Entry::new(ServiceKind::Mill, "Mill"),
            "mill",
            [2.35, 120.0, 320.0],
            [0.0, 0.0],
        ),
        service(
            Entry::new(ServiceKind::Market, "Market"),
            "market",
            [1.95, 240.0, 290.0],
            [0.16, 0.12],
        ),
        service(
            Entry::new(ServiceKind::Workshop, "Public workshop"),
            "public-workshop",
            [1.75, 210.0, 260.0],
            [0.22, 0.0],
        ),
        service(
            Entry::new(ServiceKind::Sanitation, "Sanitation"),
            "sanitation",
            [1.05, 140.0, 155.0],
            [0.52, 0.0],
        ),
        service(
            Entry::new(ServiceKind::Shrine, "Shrine"),
            "shrine",
            [1.65, 150.0, 240.0],
            [0.0, 0.0],
        ),
        service(
            Entry::new(ServiceKind::School, "School"),
            "school",
            [2.50, 420.0, 380.0],
            [0.35, 0.28],
        ),
        service(
            Entry::new(ServiceKind::Common, "Meeting ground"),
            "meeting-ground",
            [1.50, 55.0, 210.0],
            [0.0, 0.0],
        ),
        // A neighborhood's watch keeps a watchhouse; the key keeps its stored name.
        service(
            Entry::new(ServiceKind::Watchpost, "Watchhouse"),
            "watchhouse",
            [2.00, 160.0, 280.0],
            [0.14, 0.0],
        ),
        service(
            Entry::new(ServiceKind::CraftWard, "Craft ward"),
            "craft-ward",
            [1.85, 110.0, 270.0],
            [0.0, 0.0],
        ),
    ],
};

/// The magic craft evidenced in a neighborhood: the city's practised craft, or the craft of
/// an active magic [`DistrictTrait`]. `None` on non-magical towns and districts.
pub fn evidenced_local_craft(area: &Neighborhood) -> Option<Craft> {
    area.practised_craft
        .or_else(|| area.traits.iter().find_map(|t| t.item().craft()))
}
