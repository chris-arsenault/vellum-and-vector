//! Progressive multi-scale resolution for inhabited places (`FamilyKey::Settlements`).
//!
//! World chronicle seats, inherited parent towns, and authored requests enter [`resolve`] as
//! anchored subjects, while each peopled [`RuralZone`] opens an aggregate rural-occupation
//! [`Distribution`] whose spacing derives continuously from the zone's physical span. Finer
//! country, province, and city-hinterland maps progressively localize market towns, river
//! landings, coastal havens, pass towns, mining camps, farming villages, and seasonal camps,
//! settle waterfront/valley orientations within positional uncertainty, articulate irregular
//! `settlement-footprint` [`Body`] envelopes, and decompose large towns into `PartOf` outlying
//! satellite hamlets.
use super::chronicle::PlaceStatus;
use super::peoples::{CultureLookup, Pattern};
use super::settlements::{
    founding_text, order_for_pop, point_in_chart, Order, RuralZone, Settlement, SettlementInputs,
    SettlementRole,
};
use super::{child, point, SettlementControls};
use crate::{
    chance::{Chance, Noise},
    ecology::ResourceKind,
    forming::{halo, Edge as FormEdge},
    resolution::{
        draw_weighed, resolve, Articulation, Authority, Body, BodyZone, CarrierAnchor,
        Distribution, DistributionSpec, Effect, Family, FamilyKey, Occurrence, Radii, RoleSet,
        Salience, Search, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{xy, Point},
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{
    regions::polygon,
    spatial::{AreaMask, Overlay, SpatialIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, f64::consts::PI, rc::Rc};

/// Morphogenetic form of a localized settlement in [`SETTLEMENT_FORMS`].
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum SettlementForm {
    CentralMarket,
    CoastalHaven,
    RiverLanding,
    FarmingVillage,
    PassStronghold,
    MiningTown,
    SeasonalCamp,
}

impl SettlementForm {
    pub const ALL: [Self; 7] = [
        Self::CentralMarket,
        Self::CoastalHaven,
        Self::RiverLanding,
        Self::FarmingVillage,
        Self::PassStronghold,
        Self::MiningTown,
        Self::SeasonalCamp,
    ];

    pub fn role(self) -> SettlementRole {
        match self {
            Self::CentralMarket => SettlementRole::Market,
            Self::CoastalHaven => SettlementRole::Port,
            Self::RiverLanding => SettlementRole::RiverPort,
            Self::FarmingVillage => SettlementRole::Farming,
            Self::PassStronghold => SettlementRole::Pass,
            Self::MiningTown => SettlementRole::Mining,
            Self::SeasonalCamp => SettlementRole::Camp,
        }
    }

    pub fn from_role_order(role: SettlementRole, order: Order) -> Self {
        if order == Order::Camp || role == SettlementRole::Camp {
            return Self::SeasonalCamp;
        }
        match role {
            SettlementRole::Port | SettlementRole::Fishing | SettlementRole::Sounding => {
                Self::CoastalHaven
            }
            SettlementRole::RiverPort | SettlementRole::Crossing => Self::RiverLanding,
            SettlementRole::Farming | SettlementRole::Grove => Self::FarmingVillage,
            SettlementRole::Pass | SettlementRole::Stronghold => Self::PassStronghold,
            SettlementRole::Mining | SettlementRole::Forge => Self::MiningTown,
            _ => Self::CentralMarket,
        }
    }
}

/// Catalogue facts for one [`SettlementForm`] in [`SETTLEMENT_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettlementFormFacts {
    #[serde(flatten)]
    pub entry: Entry<SettlementForm>,
    pub published_kind: &'static str,
    pub elongation: f64,
    pub base_weight: f64,
    pub decomposes: bool,
    pub constituent_share: Option<f64>,
}

impl CatalogueItem for SettlementFormFacts {
    type Key = SettlementForm;
    fn entry(&self) -> &Entry<SettlementForm> {
        &self.entry
    }
}
impl CatalogueKey for SettlementForm {
    type Item = SettlementFormFacts;
    fn catalogue() -> &'static Catalogue<SettlementFormFacts> {
        &SETTLEMENT_FORMS
    }
}
impl Closed for SettlementForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// Environmental and cultural context against which [`SETTLEMENT_FORMS`] is weighed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettlementSetting {
    /// Share of coastal access (`0..=1`).
    pub coastal_share: f64,
    /// Share of perennial river access (`0..=1`).
    pub river_share: f64,
    /// Upland/mountain relief share (`0..=1`).
    pub relief_share: f64,
    /// Nearby mineral deposit richness (`0..=1`).
    pub mineral_share: f64,
    /// Mobile/pastoral cultural leaning (`0..=1`).
    pub nomadic_share: f64,
    /// Normalized rural population density (`0..=1`).
    pub rural_density: f64,
}

impl Inputs for SettlementSetting {
    fn typical() -> Self {
        Self {
            coastal_share: 0.2,
            river_share: 0.45,
            relief_share: 0.25,
            mineral_share: 0.15,
            nomadic_share: 0.1,
            rural_density: 0.5,
        }
    }
}

impl Weighed<SettlementSetting> for SettlementFormFacts {
    fn weight(&self, s: &SettlementSetting) -> f64 {
        let coastal = s.coastal_share.clamp(0., 1.);
        let river = s.river_share.clamp(0., 1.);
        let relief = s.relief_share.clamp(0., 1.);
        let mineral = s.mineral_share.clamp(0., 1.);
        let nomadic = s.nomadic_share.clamp(0., 1.);
        let settled = (1. - 0.85 * nomadic).max(0.05);
        let density = s.rural_density.clamp(0., 1.);
        let fit = match self.entry.key {
            SettlementForm::CentralMarket => settled * (0.30 + 0.85 * density),
            SettlementForm::CoastalHaven => settled * coastal * (0.45 + 0.65 * density),
            SettlementForm::RiverLanding => settled * river * (0.50 + 0.65 * density),
            SettlementForm::FarmingVillage => {
                settled * (1. - 0.55 * relief) * (0.40 + 0.90 * density)
            }
            SettlementForm::PassStronghold => settled * relief * (0.35 + 0.45 * density),
            SettlementForm::MiningTown => settled * mineral * (0.45 + 0.55 * relief),
            SettlementForm::SeasonalCamp => nomadic * (0.55 + 0.55 * (1. - density)),
        };
        (self.base_weight * fit).max(0.)
    }
}

pub static SETTLEMENT_FORMS: Catalogue<SettlementFormFacts> = Catalogue {
    id: "settlement-forms",
    name: "Settlement forms",
    about: "Inhabited settlement forms localized across scales from rural occupation, coasts, rivers, passes, and mineral lodes.",
    items: &[
        SettlementFormFacts {
            entry: Entry::new(SettlementForm::CentralMarket, "Central market").about(
                "Market town or crossroads village serving surrounding agricultural valleys.",
            ),
            published_kind: "settlement",
            elongation: 1.20,
            base_weight: 0.95,
            decomposes: true,
            constituent_share: Some(0.26),
        },
        SettlementFormFacts {
            entry: Entry::new(SettlementForm::CoastalHaven, "Coastal haven").about(
                "Harbor town or fishing village nestled along a sheltered sea inlet.",
            ),
            published_kind: "settlement",
            elongation: 1.38,
            base_weight: 0.90,
            decomposes: true,
            constituent_share: Some(0.24),
        },
        SettlementFormFacts {
            entry: Entry::new(SettlementForm::RiverLanding, "River landing").about(
                "Navigable-river landing, ford village, or confluence trading town.",
            ),
            published_kind: "settlement",
            elongation: 1.45,
            base_weight: 1.00,
            decomposes: true,
            constituent_share: Some(0.25),
        },
        SettlementFormFacts {
            entry: Entry::new(SettlementForm::FarmingVillage, "Farming village").about(
                "Nucleated rural village or hamlet surrounded by tilled fields and orchards.",
            ),
            published_kind: "settlement",
            elongation: 1.18,
            base_weight: 1.25,
            decomposes: false,
            constituent_share: None,
        },
        SettlementFormFacts {
            entry: Entry::new(SettlementForm::PassStronghold, "Pass stronghold").about(
                "Upland col town or frontier stronghold guarding a mountain corridor.",
            ),
            published_kind: "settlement",
            elongation: 1.30,
            base_weight: 0.65,
            decomposes: false,
            constituent_share: None,
        },
        SettlementFormFacts {
            entry: Entry::new(SettlementForm::MiningTown, "Mining town").about(
                "Ore-working town or quarry village anchored beside extractable mineral veins.",
            ),
            published_kind: "settlement",
            elongation: 1.25,
            base_weight: 0.80,
            decomposes: false,
            constituent_share: None,
        },
        SettlementFormFacts {
            entry: Entry::new(SettlementForm::SeasonalCamp, "Seasonal camp").about(
                "Mobile pastoral encampment on seasonal grazing and watering grounds.",
            ),
            published_kind: "settlement",
            elongation: 1.15,
            base_weight: 0.95,
            decomposes: false,
            constituent_share: None,
        },
    ],
};

/// Domain state persisted on each [`Subject<SettlementDomain>`] in `Settlements::subjects`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettlementDomain {
    pub form: SettlementForm,
    pub role: SettlementRole,
    pub order: Order,
    pub census: u64,
    pub reach_m: f64,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub is_tract: bool,
    pub setting: SettlementSetting,
}

impl Default for SettlementDomain {
    fn default() -> Self {
        Self {
            form: SettlementForm::FarmingVillage,
            role: SettlementRole::Farming,
            order: Order::Village,
            census: 350,
            reach_m: 3_500.,
            half_length_m: 140.,
            half_width_m: 115.,
            bearing_rad: 0.,
            is_tract: false,
            setting: SettlementSetting::typical(),
        }
    }
}

const NUCLEATION_SHARE: f64 = 0.24;
const ZONE_SPACING_SHARE: f64 = 0.26;
const BUILT_M2_PER_CAPITA: f64 = 48.0;
const SITE_CANDIDATES: usize = 20;

fn settlement_axes(census: u64, compactness: f64, elongation: f64, floor_m: f64) -> (f64, f64) {
    let comp = 0.55 + 0.90 * compactness;
    let area_m2 = ((census as f64) * BUILT_M2_PER_CAPITA / comp).max(3_600.);
    let hw = ((area_m2 / (PI * elongation)).sqrt()).max(floor_m);
    let hl = (hw * elongation).max(hw);
    (hl, hw)
}

struct SettlementResolution<'a> {
    k: &'a dyn SpatialKernel,
    frame: Bounds,
    scale: ScaleContext,
    seed: u64,
    controls: &'a SettlementControls,
    zones: &'a [RuralZone],
    zone_settings: Vec<SettlementSetting>,
    zone_index: Box<dyn SpatialIndex + 'a>,
    outline_mask: Rc<dyn AreaMask>,
    land_mask: Option<Rc<dyn AreaMask>>,
    rivers: Vec<Geometry>,
    river_index: Box<dyn SpatialIndex + 'a>,
    deposits: Vec<Geometry>,
    deposit_index: Box<dyn SpatialIndex + 'a>,
    height: &'a dyn Fn(Point) -> Result<f64, String>,
}

impl SettlementResolution<'_> {
    fn holds_frame(&self, p: Point) -> bool {
        p[0] >= self.frame.0 && p[0] <= self.frame.2 && p[1] >= self.frame.1 && p[1] <= self.frame.3
    }

    fn on_dry_land(&self, p: Point) -> bool {
        self.land_mask
            .as_ref()
            .is_some_and(|m| m.covers(&point(p)).unwrap_or(false))
    }

    fn nearest_river(&self, p: Point, within_m: f64) -> Option<(usize, Point, f64)> {
        let b = Bounds(
            p[0] - within_m,
            p[1] - within_m,
            p[0] + within_m,
            p[1] + within_m,
        );
        let (idx, d) = self
            .river_index
            .distances(b, Position::XY(p))
            .ok()?
            .into_iter()
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        if d > within_m {
            return None;
        }
        let near = self
            .k
            .nearest_points(&point(p), &self.rivers[idx])
            .ok()
            .map(|pts| xy(pts[1]))
            .unwrap_or(p);
        Some((idx, near, d))
    }

    fn nearest_deposit(&self, p: Point, within_m: f64) -> Option<(Point, f64)> {
        let b = Bounds(
            p[0] - within_m,
            p[1] - within_m,
            p[0] + within_m,
            p[1] + within_m,
        );
        let (idx, d) = self
            .deposit_index
            .distances(b, Position::XY(p))
            .ok()?
            .into_iter()
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        if d > within_m {
            return None;
        }
        let near = self
            .k
            .nearest_points(&point(p), &self.deposits[idx])
            .ok()
            .map(|pts| xy(pts[1]))
            .unwrap_or(p);
        Some((near, d))
    }
}

impl Family for SettlementResolution<'_> {
    type Domain = SettlementDomain;
    type Ground = ();
    const KEY: FamilyKey = FamilyKey::Settlements;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<Self::Domain>>, String> {
        let abundance = 0.55 + 0.90 * self.controls.abundance;
        let mut out = Vec::new();
        for (idx, zone) in self.zones.iter().enumerate() {
            if zone.rural_km2 <= 0.25 || zone.area_km2 <= 0.5 {
                continue;
            }
            let Some(clipped) = self
                .outline_mask
                .intersection(&zone.geometry)?
                .and_then(polygon)
            else {
                continue;
            };
            let area_m2 = self.k.area(&clipped)?;
            if area_m2 < 250_000. {
                continue;
            }
            let vis_km2 = area_m2 * 1e-6;
            let span_m = area_m2.sqrt();
            let octave = (span_m.max(100.).ln() / 1.6).floor() as i32;
            let budget = (zone.rural_km2 * vis_km2 * NUCLEATION_SHARE * abundance).max(0.);
            if budget < 60. {
                continue;
            }
            let spacing_m = (ZONE_SPACING_SHARE * span_m / abundance.sqrt()).max(850.);
            let setting = self.zone_settings[idx];
            let id = child(
                Id::from_name("settlement-rural-zone"),
                &format!(
                    "{octave}:{}:{}:{}",
                    (zone.center[0] * 0.01).round() as i64,
                    (zone.center[1] * 0.01).round() as i64,
                    idx
                ),
            );
            let distribution = Distribution::new(clipped, budget, spacing_m)
                .with_uncertainty((0.20 * span_m).max(scale.spacing_m * 1.2));
            out.push(DistributionSpec {
                id,
                kind: format!("rural-settlements-{octave}"),
                distribution,
                anchor: CarrierAnchor::Free,
                domain: SettlementDomain {
                    is_tract: true,
                    setting,
                    ..Default::default()
                },
            });
        }
        Ok(out)
    }

    fn radii(&self, distribution: &Subject<Self::Domain>, magnitude: f64) -> Radii {
        let census = (magnitude.round() as u64).max(65);
        let floor_m = self.scale.finest_m.max(18.);
        let (hl, hw) = settlement_axes(census, self.controls.compactness, 1.25, floor_m);
        let spacing_m = distribution
            .roles
            .distribution
            .as_ref()
            .map_or(3_500., |d| d.spacing_m);
        let share = distribution
            .roles
            .distribution
            .as_ref()
            .map_or(0.1, |d| (magnitude / d.budget.max(1.)).clamp(0.01, 1.));
        let localize_m = (spacing_m * (0.65 + 1.45 * share.sqrt())).max(2. * hl);
        Radii::of_extent(2. * hw).with_localize(localize_m)
    }

    fn sites(&self, search: &Search<'_, Self::Domain>) -> Result<Vec<Site>, String> {
        if let Some(subj) = search.established {
            let center = subj.locus_point();
            if self.holds_frame(center) && self.on_dry_land(center) {
                let mut best_pt = center;
                let mut best_bearing = subj.domain.bearing_rad;
                let slack = search.within_m.min(3_500.);
                if slack > 25. {
                    match subj.domain.form {
                        SettlementForm::RiverLanding => {
                            if let Some((r_idx, bank_pt, _)) =
                                self.nearest_river(center, slack.max(1_200.))
                            {
                                best_bearing = line_bearing_near(&self.rivers[r_idx], bank_pt);
                                let step = (subj.domain.half_width_m * 1.15).max(35.);
                                let cand = [
                                    bank_pt[0] - step * best_bearing.sin(),
                                    bank_pt[1] + step * best_bearing.cos(),
                                ];
                                if self.holds_frame(cand) && self.on_dry_land(cand) {
                                    best_pt = cand;
                                }
                            }
                        }
                        SettlementForm::MiningTown => {
                            if let Some((lode_pt, _)) =
                                self.nearest_deposit(center, slack.max(1_500.))
                            {
                                let cand = [
                                    0.35 * center[0] + 0.65 * lode_pt[0],
                                    0.35 * center[1] + 0.65 * lode_pt[1],
                                ];
                                if self.holds_frame(cand) && self.on_dry_land(cand) {
                                    best_pt = cand;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                return Ok(vec![Site {
                    point: best_pt,
                    anchor: subj.anchor,
                    weight: 1.5,
                    bearing_rad: best_bearing,
                }]);
            }
        }

        let spread = search
            .within_m
            .min(self.scale.span_m * 0.45)
            .max(self.scale.finest_m * 3.);
        let scatter = Chance::for_seed(self.seed ^ 0x5E77_1E11, "settlement.sites")
            .about(&search.at[0].to_bits().to_le_bytes())
            .about(&search.at[1].to_bits().to_le_bytes());
        let mut out = Vec::new();
        for idx in 0..SITE_CANDIDATES {
            let sub = scatter.nth(idx as i32);
            let ang = sub.angle([0., 0.]);
            let r = spread * sub.unit([1., 0.]).sqrt();
            let pt = [search.at[0] + r * ang.cos(), search.at[1] + r * ang.sin()];
            if !self.holds_frame(pt) || !self.on_dry_land(pt) {
                continue;
            }
            if let Some(dist_subj) = search.distribution {
                if !self
                    .k
                    .covers_points(&dist_subj.geometry, &[Position::XY(pt)])
                    .is_ok_and(|c| c[0])
                {
                    continue;
                }
            }
            let h = (self.height)(pt).unwrap_or(80.);
            if h < 1. {
                continue;
            }
            let river_hit = self.nearest_river(pt, 4_500.);
            let river_bonus = river_hit.map_or(0., |(_, _, d)| 1.2 * (1. - d / 4_500.).max(0.));
            let deposit_bonus = self
                .nearest_deposit(pt, 5_000.)
                .map_or(0., |(_, d)| 0.85 * (1. - d / 5_000.).max(0.));
            let bearing_rad = river_hit
                .map(|(r_idx, near, _)| line_bearing_near(&self.rivers[r_idx], near))
                .unwrap_or_else(|| sub.unit([2., 0.]) * PI);
            let valley_pref = (1.35 - (h / 1_400.).clamp(0., 0.85)).max(0.25);
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight: (valley_pref + river_bonus + deposit_bonus).max(0.05),
                bearing_rad,
            });
        }
        Ok(out)
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<Self::Domain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<Self::Domain>, String> {
        let census = (magnitude.round() as u64).max(65);
        let mut setting = distribution.domain.setting;
        if let Some(&z_idx) = self.zone_index.covering(Position::XY(site.point))?.first() {
            setting = self.zone_settings[z_idx];
        }
        if self.nearest_river(site.point, 2_200.).is_some() {
            setting.river_share = (setting.river_share + 0.45).clamp(0., 1.);
        }
        if self.nearest_deposit(site.point, 2_800.).is_some() {
            setting.mineral_share = (setting.mineral_share + 0.50).clamp(0., 1.);
        }
        let form = draw_weighed(&SETTLEMENT_FORMS, self.seed, "settlement.form", id, &setting)
            .map_or(SettlementForm::FarmingVillage, |item| item.entry.key);
        let facts = form.item();
        let order = if form == SettlementForm::SeasonalCamp {
            Order::Camp
        } else {
            order_for_pop(census)
        };
        let floor_m = self.scale.finest_m.max(18.);
        let (half_length_m, half_width_m) =
            settlement_axes(census, self.controls.compactness, facts.elongation, floor_m);
        let mut radii = self.radii(distribution, magnitude);
        radii.extent_m = 2. * half_width_m;
        radii.localize_m = radii.localize_m.max(2. * half_length_m);
        if let Some(cs) = facts.constituent_share.filter(|_| census >= 2_500) {
            radii = radii.with_constituents((2. * half_width_m * cs).max(65.));
        }
        let reach_m = (0.45_f64 * radii.localize_m).max(1_800.);
        Ok(Occurrence {
            kind: facts.published_kind.into(),
            at: site.point,
            geometry: point(site.point),
            anchor: site.anchor,
            stretch: None,
            radii,
            salience: Salience::Landmark,
            domain: SettlementDomain {
                form,
                role: form.role(),
                order,
                census,
                reach_m,
                half_length_m,
                half_width_m,
                bearing_rad: site.bearing_rad,
                is_tract: false,
                setting,
            },
        })
    }

    fn settle(&self, subject: &mut Subject<Self::Domain>, site: &Site) -> Result<(), String> {
        subject.domain.bearing_rad = site.bearing_rad;
        if matches!(subject.geometry, Geometry::Point { .. }) {
            subject.geometry = point(site.point);
        }
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<Self::Domain>,
    ) -> Result<Articulation<Self::Ground>, String> {
        let dom = subject.domain.clone();
        let center = subject.locus_point();
        if dom.is_tract || dom.half_width_m <= 0. || !self.holds_frame(center) {
            return Ok(Articulation::default());
        }
        let seed = id_seed(subject.place_id);
        let mesh_m = self
            .scale
            .finest_m
            .max(0.08 * dom.half_width_m)
            .max(3.0);
        let mut edge = FormEdge::of_map(seed, "settlement-footprint", mesh_m);
        edge.pull_m = edge.pull_m.max(0.14 * dom.half_width_m);
        edge.scale_m = edge.scale_m.max(0.60 * dom.half_width_m);
        let lobe_noise = Noise::new(
            Chance::for_seed(seed, "settlement-lobe"),
            (0.85 * dom.half_width_m).max(mesh_m * 4.),
            3,
        );
        let raw = halo(
            self.k,
            center,
            &|dir| {
                let (s, c) = dom.bearing_rad.sin_cos();
                let along = dir[0] * c + dir[1] * s;
                let across = -dir[0] * s + dir[1] * c;
                let denom = ((along / dom.half_length_m.max(1.)).powi(2)
                    + (across / dom.half_width_m.max(1.)).powi(2))
                .sqrt()
                .max(1e-6);
                let base = 1. / denom;
                let probe = [center[0] + base * dir[0], center[1] + base * dir[1]];
                let lobe = 1.0 + 0.20 * lobe_noise.signed(probe);
                (base * lobe).max(mesh_m * 0.75)
            },
            &edge,
        )?;
        let Some(mut geom) = raw.and_then(polygon) else {
            return Ok(Articulation::default());
        };
        if let Some(ref mask) = self.land_mask {
            if let Some(on_land) = mask.intersection(&geom)?.and_then(polygon) {
                geom = on_land;
            }
        }
        if let Some(in_outline) = self.outline_mask.intersection(&geom)?.and_then(polygon) {
            geom = in_outline;
        }
        Ok(Articulation {
            body: Some(Body::new(geom, dom.half_width_m)),
            ground: Vec::new(),
        })
    }

    fn decompose(
        &self,
        whole: &Subject<Self::Domain>,
    ) -> Result<Vec<Occurrence<Self::Domain>>, String> {
        let dom = &whole.domain;
        if dom.is_tract || !dom.form.item().decomposes || dom.census < 2_500 {
            return Ok(Vec::new());
        }
        let Some(part_extent) = whole.radii.constituent_m else {
            return Ok(Vec::new());
        };
        let center = whole.locus_point();
        let draw =
            Chance::for_seed(self.seed, "settlement.decompose").about(&whole.place_id.to_bytes());
        let count = 1 + (draw.unit([0., 0.]) * 2.2) as usize;
        let mut out = Vec::new();
        for idx in 0..count {
            let sub = draw.nth(idx as i32 + 1);
            let ang = sub.angle([1., 0.]);
            let dist = dom.half_length_m * (1.8 + 1.6 * sub.unit([2., 0.]));
            let pt = [center[0] + dist * ang.cos(), center[1] + dist * ang.sin()];
            if !self.holds_frame(pt) || !self.on_dry_land(pt) {
                continue;
            }
            let half_width_m = (0.5 * part_extent * (0.75 + 0.45 * sub.unit([3., 0.]))).max(24.);
            let half_length_m = half_width_m * 1.22;
            let census = ((dom.census as f64 * 0.04).round() as u64).clamp(75, 650);
            let radii = Radii::of_extent(2. * half_width_m).with_localize(dist * 0.85);
            out.push(Occurrence {
                kind: "settlement".into(),
                at: pt,
                geometry: point(pt),
                anchor: CarrierAnchor::OnBody {
                    host_id: whole.place_id,
                    zone: BodyZone::Rim,
                    azimuth_rad: ang,
                    radial_share: 1.0,
                },
                stretch: None,
                radii,
                salience: Salience::Subordinate,
                domain: SettlementDomain {
                    form: SettlementForm::FarmingVillage,
                    role: SettlementRole::Farming,
                    order: Order::Village,
                    census,
                    reach_m: (dist * 0.6_f64).max(1_200.),
                    half_length_m,
                    half_width_m,
                    bearing_rad: sub.unit([4., 0.]) * PI,
                    is_tract: false,
                    setting: dom.setting,
                },
            });
        }
        Ok(out)
    }

    fn effects(&self, _: &Subject<Self::Domain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<Self::Domain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<Self::Domain>) -> f64 {
        if subject.domain.is_tract {
            0.
        } else {
            (subject.domain.census as f64 * 0.35).max(60.)
        }
    }
}

fn id_seed(id: Id) -> u64 {
    let b = id.to_bytes();
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

fn line_bearing_near(line: &Geometry, p: Point) -> f64 {
    let coords = match line {
        Geometry::LineString { coordinates } => coordinates.as_slice(),
        Geometry::MultiLineString { coordinates } => {
            coordinates.first().map_or(&[][..], Vec::as_slice)
        }
        _ => return 0.,
    };
    if coords.len() < 2 {
        return 0.;
    }
    let mut best = (f64::INFINITY, 0.);
    for pair in coords.windows(2) {
        let a = xy(pair[0]);
        let b = xy(pair[1]);
        let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
        let d2 = (mid[0] - p[0]).powi(2) + (mid[1] - p[1]).powi(2);
        if d2 < best.0 {
            best = (d2, (b[1] - a[1]).atan2(b[0] - a[0]));
        }
    }
    best.1
}

fn known_settlement(
    k: &dyn SpatialKernel,
    s: &Settlement,
    pinned: bool,
) -> Subject<SettlementDomain> {
    let form = SettlementForm::from_role_order(s.role, s.order);
    let facts = form.item();
    let census = s.census.unwrap_or(1_500);
    let articulated = matches!(
        s.envelope,
        Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
    );
    let area_m2 = if articulated {
        k.area(&s.envelope).unwrap_or(0.).max(4_000.)
    } else {
        ((census as f64) * BUILT_M2_PER_CAPITA).max(4_000.)
    };
    let half_width_m = ((area_m2 / (PI * facts.elongation)).sqrt()).max(25.);
    let half_length_m = (half_width_m * facts.elongation).max(half_width_m);
    let mut radii = Radii::of_extent(2. * half_width_m)
        .with_localize(s.order.spacing_m().max(2. * half_length_m));
    if let Some(cs) = facts.constituent_share.filter(|_| census >= 2_500) {
        radii = radii.with_constituents((2. * half_width_m * cs).max(65.));
    }
    let mut roles = RoleSet::default().with_locus(s.center, 0.);
    if articulated {
        roles = roles.with_body(Body::new(s.envelope.clone(), half_width_m));
    }
    let auth = if pinned {
        Authority::Pinned
    } else {
        Authority::Generated
    };
    Subject::new(
        s.id,
        "settlement",
        point(s.center),
        SettlementDomain {
            form,
            role: s.role,
            order: s.order,
            census,
            reach_m: s.reach_m.max(1_500.),
            half_length_m,
            half_width_m,
            bearing_rad: 0.,
            is_tract: false,
            setting: SettlementSetting::typical(),
        },
    )
    .with_roles(roles)
    .with_radii(radii)
    .with_articulated(articulated)
    .with_authority(auth)
    .with_salience(Salience::Landmark)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_settlement_subjects(
    inputs: &SettlementInputs<'_>,
    scale: ScaleContext,
    cultures_ix: &CultureLookup<'_>,
    zones: &[RuralZone],
    seed: u64,
    controls: &SettlementControls,
    parent: Option<&SubjectSet<SettlementDomain>>,
    centers: &mut Vec<Settlement>,
    metas: &mut Vec<super::settlements::living::PlaceMeta>,
) -> Result<SubjectSet<SettlementDomain>, String> {
    let k = inputs.kernel;
    let outline_mask = k.prepare_area(inputs.outline)?;
    let mut dry_parts = Vec::new();
    for m in &inputs.continents.land {
        let local =
            atlas_publication::features::chart::working(&m.geometry, inputs.frame, inputs.wrap, k)?;
        if let Some(cut) = k
            .overlay(&local, inputs.outline, Overlay::Intersection)?
            .and_then(polygon)
        {
            dry_parts.push(cut);
        }
    }
    let land_mask = crate::spatial::gather(k, dry_parts)?
        .map(|g| k.prepare_area(&g))
        .transpose()?;

    let rivers: Vec<Geometry> = inputs
        .water
        .reaches
        .iter()
        .filter(|r| r.runoff_m3_s >= 4.0)
        .map(|r| r.geometry.clone())
        .collect();
    let river_index = k.index(&rivers)?;
    let deposits: Vec<Geometry> = inputs
        .resources
        .sites
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                ResourceKind::MineralVein | ResourceKind::Placer | ResourceKind::Evaporite
            )
        })
        .map(|s| s.geometry.clone())
        .collect();
    let deposit_index = k.index(&deposits)?;
    let zone_shapes: Vec<Geometry> = zones.iter().map(|z| z.geometry.clone()).collect();
    let zone_index = k.index(&zone_shapes)?;
    let zone_settings: Vec<SettlementSetting> = zones
        .iter()
        .map(|z| {
            let nr = z
                .region
                .and_then(|ri| inputs.natural.regions.get(ri as usize));
            let coastal_share = nr.map_or(0.1, |r| {
                if r.conditions.coast_km < 35. {
                    (1. - r.conditions.coast_km / 35.).clamp(0., 1.)
                } else {
                    0.
                }
            });
            let river_share = nr.map_or(0.4, |r| (r.conditions.floodplain * 2.2).clamp(0.1, 1.));
            let relief_share = nr.map_or(0.2, |r| (r.conditions.slope * 2.6).clamp(0., 1.));
            let nomadic_share = cultures_ix
                .at(z.center)
                .ok()
                .flatten()
                .map_or(0., |h| usize::from(h.people.ways.pattern == Pattern::Mobile) as f64);
            let mineral_share = if deposit_index
                .query(z.bounds)
                .is_ok_and(|hits| !hits.is_empty())
            {
                0.65
            } else {
                0.08
            };
            SettlementSetting {
                coastal_share,
                river_share,
                relief_share,
                mineral_share,
                nomadic_share,
                rural_density: (z.rural_km2 / 45.).clamp(0.05, 1.),
            }
        })
        .collect();

    let family = SettlementResolution {
        k,
        frame: inputs.frame,
        scale,
        seed,
        controls,
        zones,
        zone_settings,
        zone_index,
        outline_mask,
        land_mask,
        rivers,
        river_index,
        deposits,
        deposit_index,
        height: inputs.height,
    };

    let known: Vec<Subject<SettlementDomain>> = centers
        .iter()
        .zip(metas.iter())
        .map(|(s, m)| {
            let pinned = m.inherited
                || m.requested_census.is_some()
                || m.has_requested_envelope
                || !s.chronicle.is_empty();
            known_settlement(k, s, pinned)
        })
        .collect();

    let resolved = resolve(&family, k, scale, parent, known)?;
    let mut existing: BTreeSet<Id> = centers.iter().map(|s| s.id).collect();

    for subj in resolved.set.all()? {
        if subj.is_distribution() || subj.domain.is_tract || !existing.insert(subj.place_id) {
            continue;
        }
        let center = point_in_chart(subj.locus_point(), inputs.frame, inputs.wrap);
        if center[0] < inputs.frame.0
            || center[0] > inputs.frame.2
            || center[1] < inputs.frame.1
            || center[1] > inputs.frame.3
        {
            continue;
        }
        let dom = &subj.domain;
        let envelope = subj
            .roles
            .body
            .as_ref()
            .map_or_else(|| point(center), |b| b.geometry.clone());
        let mut s = Settlement::new(subj.place_id, center, envelope);
        s.role = dom.role;
        s.functions = vec![dom.role];
        if dom.role != SettlementRole::Market && dom.order >= Order::MarketTown {
            s.functions.push(SettlementRole::Market);
        }
        s.order = dom.order;
        s.census = Some(dom.census);
        s.reach_m = dom.reach_m;
        s.founding = founding_text(dom.role, dom.order);
        s.status = PlaceStatus::Living;
        centers.push(s);
        metas.push(super::settlements::living::PlaceMeta {
            offer_weight: 0.45,
            ..Default::default()
        });
    }

    Ok(resolved.set)
}

pub(crate) fn sync_settlement_subjects(
    k: &dyn SpatialKernel,
    set: SubjectSet<SettlementDomain>,
    centers: &[Settlement],
) -> Result<SubjectSet<SettlementDomain>, String> {
    let by_id: std::collections::BTreeMap<Id, &Settlement> =
        centers.iter().map(|s| (s.id, s)).collect();
    let mut subjects = set.all()?;
    for subj in &mut subjects {
        if subj.is_distribution() || subj.domain.is_tract {
            continue;
        }
        if let Some(s) = by_id.get(&subj.place_id) {
            subj.domain.role = s.role;
            subj.domain.order = s.order;
            subj.domain.census = s.census.unwrap_or(subj.domain.census);
            subj.domain.reach_m = s.reach_m;
            if matches!(
                s.envelope,
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
            ) {
                let area_m2 = k.area(&s.envelope).unwrap_or(4_000.).max(100.);
                let r_m = (area_m2 / PI).sqrt();
                subj.roles.body = Some(Body::new(s.envelope.clone(), r_m));
                subj.articulated = true;
            }
        }
    }
    Ok(SubjectSet::from_subjects(subjects))
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_catalogue::check_closed;

    #[test]
    fn settlement_forms_catalogue_is_closed_and_weighs_coastal_river_mineral_and_nomadic_grounds() {
        assert_eq!(check_closed::<SettlementForm>(), Ok(()));
        let coastal = SettlementSetting {
            coastal_share: 0.95,
            river_share: 0.1,
            nomadic_share: 0.0,
            ..SettlementSetting::typical()
        };
        let nomadic = SettlementSetting {
            nomadic_share: 0.95,
            rural_density: 0.15,
            ..SettlementSetting::typical()
        };
        let port_w = SettlementForm::CoastalHaven.item().weight(&coastal);
        let camp_on_coast = SettlementForm::SeasonalCamp.item().weight(&coastal);
        assert!(port_w > camp_on_coast);
        let camp_w = SettlementForm::SeasonalCamp.item().weight(&nomadic);
        let farm_in_steppe = SettlementForm::FarmingVillage.item().weight(&nomadic);
        assert!(camp_w > farm_in_steppe);
    }
}
