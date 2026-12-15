//! Regional fortresses, temples, academies, mines, quarries, waystations, mills,
//! battlefields, great works, and ruins: the `Landmarks` [`Family`] of [`crate::resolution`].
//!
//! Chronicle battlefields, fallen-city ruins, great works, craft halls, seats of power,
//! temples, academies, mines, quarries, and waystations founded by [`super::RegionalPlaces`]
//! enter [`resolve`] as anchored subjects while inhabited rural zones and overland road
//! corridors open residual landmark [`Distribution`]s. Finer country, province, and local
//! maps progressively localize country watermills, wayside inns, border watchtowers, rural
//! shrines, small quarries, lode adits, and overgrown ruins, articulate compound precinct
//! footprints with smooth world-noise contours, and decompose major fortresses, temples,
//! mines, and ruins into `PartOf` outer works.
use super::catalogues::places::place_title;
use super::crossings_works::is_crossing_work_place;
use super::{child, point, Domain, Place, PlaceControls, PlaceKind, RegionalWays, Settlements};
use crate::{
    chance::{Chance, Noise},
    ecology::{ResourceKind, Resources},
    forming::{halo, Edge as FormEdge},
    hydrology::{Amendment, Earthwork, WaterNetwork},
    resolution::{
        draw_weighed, resolve, Articulation, Authority, Body, BodyZone, CarrierAnchor,
        Distribution, DistributionSpec, Effect, Family, FamilyKey, Occurrence, Radii, RoleSet,
        Salience, Search, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{xy, Point},
    stage::ProcessFeature,
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{
    regions::polygon,
    spatial::{AreaMask, SpatialIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{f64::consts::PI, rc::Rc};

/// Morphogenetic regional landmark form in [`LANDMARK_FORMS`].
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum LandmarkForm {
    BorderFortress,
    SacredTemple,
    LearnedAcademy,
    OreMine,
    StoneQuarry,
    RoadWaystation,
    WaterMill,
    HistoricBattlefield,
    CivicGreatWork,
    AncientRuin,
}

impl LandmarkForm {
    pub const ALL: [Self; 10] = [
        Self::BorderFortress,
        Self::SacredTemple,
        Self::LearnedAcademy,
        Self::OreMine,
        Self::StoneQuarry,
        Self::RoadWaystation,
        Self::WaterMill,
        Self::HistoricBattlefield,
        Self::CivicGreatWork,
        Self::AncientRuin,
    ];

    pub fn from_place_kind(kind: PlaceKind) -> Self {
        match kind {
            PlaceKind::Fortress => Self::BorderFortress,
            PlaceKind::Sanctuary
            | PlaceKind::Temple
            | PlaceKind::BurialGround
            | PlaceKind::HealingSpring => Self::SacredTemple,
            PlaceKind::Academy | PlaceKind::IceArchive | PlaceKind::SoundingStation => {
                Self::LearnedAcademy
            }
            PlaceKind::Mine => Self::OreMine,
            PlaceKind::Quarry => Self::StoneQuarry,
            PlaceKind::Waystation | PlaceKind::DoorHouse => Self::RoadWaystation,
            PlaceKind::Battlefield => Self::HistoricBattlefield,
            PlaceKind::Ruin => Self::AncientRuin,
            PlaceKind::GreatWork
            | PlaceKind::MarketHall
            | PlaceKind::ForgeHall
            | PlaceKind::OathCourt
            | PlaceKind::Palace
            | PlaceKind::Harbor
            | PlaceKind::FerryLanding
            | PlaceKind::Dam => Self::CivicGreatWork,
        }
    }
}

/// Catalogue facts for one [`LandmarkForm`] in [`LANDMARK_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LandmarkFormFacts {
    #[serde(flatten)]
    pub entry: Entry<LandmarkForm>,
    pub layer: &'static str,
    pub published_kind: &'static str,
    pub elongation: f64,
    pub excavates: bool,
    pub decomposes: bool,
    pub constituent_share: Option<f64>,
    pub base_weight: f64,
}

impl CatalogueItem for LandmarkFormFacts {
    type Key = LandmarkForm;
    fn entry(&self) -> &Entry<LandmarkForm> {
        &self.entry
    }
}
impl CatalogueKey for LandmarkForm {
    type Item = LandmarkFormFacts;
    fn catalogue() -> &'static Catalogue<LandmarkFormFacts> {
        &LANDMARK_FORMS
    }
}
impl Closed for LandmarkForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// Physical and social setting against which [`LANDMARK_FORMS`] is weighed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LandmarkSetting {
    /// Proximity to an overland road or pass corridor (`0..=1`).
    pub road_access: f64,
    /// Proximity to perennial flowing river water (`0..=1`).
    pub stream_power: f64,
    /// Nearby mineral lode or exposed rock escarpment (`0..=1`).
    pub mineral_rock: f64,
    /// Upland ridge or frontier relief (`0..=1`).
    pub relief: f64,
    /// Rural and market settlement intensity (`0..=1`).
    pub settlement_pull: f64,
}

impl Inputs for LandmarkSetting {
    fn typical() -> Self {
        Self {
            road_access: 0.45,
            stream_power: 0.40,
            mineral_rock: 0.25,
            relief: 0.30,
            settlement_pull: 0.50,
        }
    }
}

impl Weighed<LandmarkSetting> for LandmarkFormFacts {
    fn weight(&self, s: &LandmarkSetting) -> f64 {
        let road = s.road_access.clamp(0., 1.);
        let stream = s.stream_power.clamp(0., 1.);
        let rock = s.mineral_rock.clamp(0., 1.);
        let relief = s.relief.clamp(0., 1.);
        let pull = s.settlement_pull.clamp(0., 1.);
        let fit = match self.entry.key {
            LandmarkForm::BorderFortress => relief * (0.35 + 0.65 * road),
            LandmarkForm::SacredTemple => 0.30 + 0.45 * pull + 0.30 * relief,
            LandmarkForm::LearnedAcademy => pull * pull * 0.45,
            LandmarkForm::OreMine => rock * (0.45 + 0.55 * relief),
            LandmarkForm::StoneQuarry => rock * (0.40 + 0.60 * pull),
            LandmarkForm::RoadWaystation => road * (0.55 + 0.45 * (1. - pull * 0.5)),
            LandmarkForm::WaterMill => stream * (0.45 + 0.75 * pull),
            LandmarkForm::HistoricBattlefield => road * (1. - 0.5 * relief) * 0.15,
            LandmarkForm::CivicGreatWork => pull * pull * 0.20,
            LandmarkForm::AncientRuin => (1. - 0.55 * pull) * (0.35 + 0.45 * relief),
        };
        (self.base_weight * fit).max(0.)
    }
}

pub static LANDMARK_FORMS: Catalogue<LandmarkFormFacts> = Catalogue {
    id: "landmark-forms",
    name: "Regional landmark forms",
    about: "Civic, sacred, defensive, extractive, and wayside landmarks resolved across regional and local scales.",
    items: &[
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::BorderFortress, "Fortress").about(
                "Hilltop keep, pass citadel, or frontier watchtower commanding approaches.",
            ),
            layer: "landmarks",
            published_kind: "fortress",
            elongation: 1.35,
            excavates: false,
            decomposes: true,
            constituent_share: Some(0.28),
            base_weight: 0.75,
        },
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::SacredTemple, "Temple").about(
                "Sanctuary precinct, monastery, pilgrimage temple, or rural shrine.",
            ),
            layer: "landmarks",
            published_kind: "temple",
            elongation: 1.25,
            excavates: false,
            decomposes: true,
            constituent_share: Some(0.26),
            base_weight: 0.90,
        },
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::LearnedAcademy, "Academy").about(
                "Collegiate precinct, archive, observatory, or sounding house.",
            ),
            layer: "landmarks",
            published_kind: "academy",
            elongation: 1.22,
            excavates: false,
            decomposes: false,
            constituent_share: None,
            base_weight: 0.45,
        },
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::OreMine, "Mine").about(
                "Adit complex, shaft headworks, or placer washing workings on an ore deposit.",
            ),
            layer: "landmarks",
            published_kind: "mine",
            elongation: 1.55,
            excavates: false,
            decomposes: true,
            constituent_share: Some(0.30),
            base_weight: 0.85,
        },
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::StoneQuarry, "Quarry").about(
                "Open-pit building-stone or gravel quarry cut into bedrock.",
            ),
            layer: "landmarks",
            published_kind: "quarry",
            elongation: 1.45,
            excavates: true,
            decomposes: false,
            constituent_share: None,
            base_weight: 0.80,
        },
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::RoadWaystation, "Waystation").about(
                "Wayside post-house, caravan inn, or gate hostel along a regional road.",
            ),
            layer: "landmarks",
            published_kind: "waystation",
            elongation: 1.30,
            excavates: false,
            decomposes: false,
            constituent_share: None,
            base_weight: 1.05,
        },
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::WaterMill, "Mill").about(
                "Grain, fulling, or timber watermill anchored along a perennial stream.",
            ),
            layer: "landmarks",
            published_kind: "mill",
            elongation: 1.40,
            excavates: false,
            decomposes: false,
            constituent_share: None,
            base_weight: 1.10,
        },
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::HistoricBattlefield, "Battlefield").about(
                "Field of a decisive historical engagement marked by earthworks or cairns.",
            ),
            layer: "landmarks",
            published_kind: "battlefield",
            elongation: 1.50,
            excavates: false,
            decomposes: false,
            constituent_share: None,
            base_weight: 0.25,
        },
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::CivicGreatWork, "Great work").about(
                "Monumental seat, craft hall, oath court, market hall, or wonder.",
            ),
            layer: "landmarks",
            published_kind: "great-work",
            elongation: 1.30,
            excavates: false,
            decomposes: false,
            constituent_share: None,
            base_weight: 0.30,
        },
        LandmarkFormFacts {
            entry: Entry::new(LandmarkForm::AncientRuin, "Ruin").about(
                "Fallen settlement, abandoned keep, or overgrown monument from an earlier age.",
            ),
            layer: "settlements",
            published_kind: "ruin",
            elongation: 1.35,
            excavates: false,
            decomposes: true,
            constituent_share: Some(0.28),
            base_weight: 0.65,
        },
    ],
};

/// Domain state persisted on each [`Subject<LandmarkDomain>`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LandmarkDomain {
    pub form: LandmarkForm,
    pub place_kind: Option<PlaceKind>,
    pub settlement: Option<Id>,
    pub sponsor: Option<Id>,
    pub access: Option<Id>,
    pub evidence: Vec<Id>,
    pub purpose: String,
    pub title: Option<String>,
    pub name: Option<String>,
    pub condition: f64,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub is_tract: bool,
    pub setting: LandmarkSetting,
}

impl Default for LandmarkDomain {
    fn default() -> Self {
        Self {
            form: LandmarkForm::RoadWaystation,
            place_kind: None,
            settlement: None,
            sponsor: None,
            access: None,
            evidence: Vec::new(),
            purpose: "wayside shelter".into(),
            title: Some("Waystation".into()),
            name: None,
            condition: 0.72,
            half_length_m: 65.,
            half_width_m: 48.,
            bearing_rad: 0.,
            is_tract: false,
            setting: LandmarkSetting::typical(),
        }
    }
}

const SITE_CANDIDATES: usize = 20;

struct Landmarks<'a, 'b> {
    d: &'a Domain<'b>,
    scale: ScaleContext,
    seed: u64,
    controls: &'a PlaceControls,
    towns: &'a Settlements,
    outline_mask: Rc<dyn AreaMask>,
    roads: Vec<Geometry>,
    road_ids: Vec<Id>,
    road_index: Box<dyn SpatialIndex + 'a>,
    rivers: Vec<Geometry>,
    river_ids: Vec<Id>,
    river_index: Box<dyn SpatialIndex + 'a>,
    deposits: Vec<Geometry>,
    deposit_ids: Vec<Id>,
    deposit_index: Box<dyn SpatialIndex + 'a>,
    town_index: Box<dyn SpatialIndex + 'a>,
}

impl Landmarks<'_, '_> {
    fn kernel(&self) -> &dyn SpatialKernel {
        self.d.kernel
    }

    fn holds_frame(&self, p: Point) -> bool {
        let f = self.d.frame;
        p[0] >= f.0 && p[0] <= f.2 && p[1] >= f.1 && p[1] <= f.3
    }

    fn inside_town(&self, p: Point) -> bool {
        !self
            .town_index
            .covering(Position::XY(p))
            .map_or(true, |hits| hits.is_empty())
    }

    fn nearest_in<'i>(
        &self,
        index: &dyn SpatialIndex,
        shapes: &'i [Geometry],
        p: Point,
        within_m: f64,
    ) -> Option<(usize, Point, f64, &'i Geometry)> {
        let b = Bounds(
            p[0] - within_m,
            p[1] - within_m,
            p[0] + within_m,
            p[1] + within_m,
        );
        let (idx, dist) = index
            .distances(b, Position::XY(p))
            .ok()?
            .into_iter()
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        if dist > within_m {
            return None;
        }
        let near = self
            .kernel()
            .nearest_points(&point(p), &shapes[idx])
            .ok()
            .map(|pts| xy(pts[1]))
            .unwrap_or(p);
        Some((idx, near, dist, &shapes[idx]))
    }
}

impl Family for Landmarks<'_, '_> {
    type Domain = LandmarkDomain;
    type Ground = Amendment;
    const KEY: FamilyKey = FamilyKey::Landmarks;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<Self::Domain>>, String> {
        let density = 0.45 + 1.10 * self.controls.density;
        let mut out = Vec::new();
        for (idx, zone) in self.towns.zones.iter().enumerate() {
            if zone.rural_km2 <= 0.15 || zone.area_km2 <= 0.5 {
                continue;
            }
            let Some(clipped) = self
                .outline_mask
                .intersection(&zone.geometry)?
                .and_then(polygon)
            else {
                continue;
            };
            let area_m2 = self.kernel().area(&clipped)?;
            if area_m2 < 250_000. {
                continue;
            }
            let vis_km2 = area_m2 * 1e-6;
            let span_m = area_m2.sqrt();
            let octave = (span_m.max(100.).ln() / 1.6).floor() as i32;
            let zb = geometry_bounds(&clipped);
            let has_road = !self.road_index.query(zb)?.is_empty();
            let has_river = !self.river_index.query(zb)?.is_empty();
            let has_deposit = !self.deposit_index.query(zb)?.is_empty();
            let setting = LandmarkSetting {
                road_access: if has_road { 0.75 } else { 0.15 },
                stream_power: if has_river { 0.70 } else { 0.10 },
                mineral_rock: if has_deposit { 0.75 } else { 0.15 },
                relief: 0.30,
                settlement_pull: (zone.rural_km2 / 40.).clamp(0.1, 1.0),
            };
            let spacing_m = (0.34 * span_m / density.sqrt()).max(1_100.);
            let budget = (vis_km2.sqrt() * 0.42 * density).max(0.8);
            let id = child(
                Id::from_name("landmark-zone-dist"),
                &format!(
                    "{octave}:{}:{}:{}",
                    (zone.center[0] * 0.01).round() as i64,
                    (zone.center[1] * 0.01).round() as i64,
                    idx
                ),
            );
            let distribution = Distribution::new(clipped, budget, spacing_m)
                .with_uncertainty((0.20 * span_m).max(scale.spacing_m * 1.1));
            out.push(DistributionSpec {
                id,
                kind: format!("regional-landmarks-{octave}"),
                distribution,
                anchor: CarrierAnchor::Free,
                domain: LandmarkDomain {
                    is_tract: true,
                    setting,
                    ..Default::default()
                },
            });
        }
        Ok(out)
    }

    fn radii(&self, distribution: &Subject<Self::Domain>, magnitude: f64) -> Radii {
        let floor_m = self.scale.finest_m.max(8.);
        let scale_mult = 0.65 + 0.85 * self.controls.scale;
        let hw = (60.0 * scale_mult).max(floor_m);
        let hl = hw * 1.35;
        let spacing_m = distribution
            .roles
            .distribution
            .as_ref()
            .map_or(3_200., |d| d.spacing_m);
        let share = distribution
            .roles
            .distribution
            .as_ref()
            .map_or(0.1, |d| (magnitude / d.budget.max(0.1)).clamp(0.01, 1.));
        let localize_m = (spacing_m * (0.65 + 1.35 * share.sqrt())).max(2. * hl);
        Radii::of_extent(2. * hw).with_localize(localize_m)
    }

    fn sites(&self, search: &Search<'_, Self::Domain>) -> Result<Vec<Site>, String> {
        if let Some(subj) = search.established {
            let center = subj.locus_point();
            if self.holds_frame(center) && self.d.contains(center)? {
                return Ok(vec![Site {
                    point: center,
                    anchor: subj.anchor,
                    weight: 1.5,
                    bearing_rad: subj.domain.bearing_rad,
                }]);
            }
        }

        let spread = search
            .within_m
            .min(self.scale.span_m * 0.45)
            .max(self.scale.finest_m * 3.);
        let scatter = Chance::for_seed(self.seed ^ 0x1A4D_11A4, "landmark.sites")
            .about(&search.at[0].to_bits().to_le_bytes())
            .about(&search.at[1].to_bits().to_le_bytes());
        let mut out = Vec::new();
        for i in 0..SITE_CANDIDATES {
            let sub = scatter.nth(i as i32);
            let ang = sub.angle([0., 0.]);
            let r = spread * sub.unit([1., 0.]).sqrt();
            let pt = [search.at[0] + r * ang.cos(), search.at[1] + r * ang.sin()];
            if !self.holds_frame(pt) || !self.d.habitable(pt)? || self.inside_town(pt) {
                continue;
            }
            if let Some(dist_subj) = search.distribution {
                if !self
                    .kernel()
                    .covers_points(&dist_subj.geometry, &[Position::XY(pt)])
                    .is_ok_and(|c| c[0])
                {
                    continue;
                }
            }
            let road_w = self
                .nearest_in(self.road_index.as_ref(), &self.roads, pt, 2_500.)
                .map_or(0., |(_, _, d, _)| 0.85 * (1. - d / 2_500.).max(0.));
            let river_w = self
                .nearest_in(self.river_index.as_ref(), &self.rivers, pt, 1_800.)
                .map_or(0., |(_, _, d, _)| 0.90 * (1. - d / 1_800.).max(0.));
            let dep_w = self
                .nearest_in(self.deposit_index.as_ref(), &self.deposits, pt, 2_500.)
                .map_or(0., |(_, _, d, _)| 1.10 * (1. - d / 2_500.).max(0.));
            let h = (self.d.height)(pt).unwrap_or(80.);
            let hill_w = (h / 1_200.).clamp(0., 0.65);
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight: (0.25 + road_w + river_w + dep_w + hill_w).max(0.05),
                bearing_rad: sub.unit([2., 0.]) * PI,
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
        let road_hit = self.nearest_in(self.road_index.as_ref(), &self.roads, site.point, 2_200.);
        let river_hit =
            self.nearest_in(self.river_index.as_ref(), &self.rivers, site.point, 1_600.);
        let dep_hit =
            self.nearest_in(self.deposit_index.as_ref(), &self.deposits, site.point, 2_200.);
        let h = (self.d.height)(site.point).unwrap_or(80.);
        let setting = LandmarkSetting {
            road_access: road_hit.map_or(0.05, |(_, _, d, _)| (1. - d / 2_200.).clamp(0.1, 1.)),
            stream_power: river_hit.map_or(0.05, |(_, _, d, _)| (1. - d / 1_600.).clamp(0.1, 1.)),
            mineral_rock: dep_hit.map_or(0.08, |(_, _, d, _)| (1. - d / 2_200.).clamp(0.15, 1.)),
            relief: (h / 950.).clamp(0.1, 1.),
            settlement_pull: (self.towns.intensity(site.point) * 0.6).clamp(0.1, 1.),
        };
        let mut form = draw_weighed(&LANDMARK_FORMS, self.seed, "landmark.form", id, &setting)
            .map_or(LandmarkForm::RoadWaystation, |item| item.entry.key);
        if matches!(
            form,
            LandmarkForm::HistoricBattlefield
                | LandmarkForm::CivicGreatWork
                | LandmarkForm::LearnedAcademy
        ) {
            form = if river_hit.is_some() {
                LandmarkForm::WaterMill
            } else if road_hit.is_some() {
                LandmarkForm::RoadWaystation
            } else {
                LandmarkForm::SacredTemple
            };
        }
        let facts = form.item();
        let mut pt = site.point;
        let mut access = None;
        let mut evidence = Vec::new();
        match form {
            LandmarkForm::WaterMill => {
                if let Some((idx, near, _, _)) = river_hit {
                    pt = [0.35 * pt[0] + 0.65 * near[0], 0.35 * pt[1] + 0.65 * near[1]];
                    evidence.push(self.river_ids[idx]);
                }
            }
            LandmarkForm::RoadWaystation => {
                if let Some((idx, near, _, _)) = road_hit {
                    pt = [0.35 * pt[0] + 0.65 * near[0], 0.35 * pt[1] + 0.65 * near[1]];
                    access = Some(self.road_ids[idx]);
                }
            }
            LandmarkForm::OreMine | LandmarkForm::StoneQuarry => {
                if let Some((idx, near, _, _)) = dep_hit {
                    pt = [0.40 * pt[0] + 0.60 * near[0], 0.40 * pt[1] + 0.60 * near[1]];
                    evidence.push(self.deposit_ids[idx]);
                }
            }
            _ => {}
        }
        if !self.d.contains(pt)? {
            pt = site.point;
        }
        let scale_mult = 0.65 + 0.85 * self.controls.scale;
        let floor_m = self.scale.finest_m.max(8.);
        let base_half_w = match form {
            LandmarkForm::WaterMill => 28.0,
            LandmarkForm::RoadWaystation => 42.0,
            LandmarkForm::SacredTemple => 65.0,
            LandmarkForm::BorderFortress => 85.0,
            LandmarkForm::StoneQuarry | LandmarkForm::OreMine => 110.0,
            LandmarkForm::AncientRuin => 135.0,
            _ => 75.0,
        } * scale_mult;
        let half_width_m = base_half_w.max(floor_m);
        let half_length_m = (half_width_m * facts.elongation).max(half_width_m);
        let mut radii = self.radii(distribution, magnitude);
        radii.extent_m = 2. * half_width_m;
        radii.localize_m = radii.localize_m.max(2. * half_length_m);
        if let Some(cs) = facts.constituent_share {
            radii = radii.with_constituents((2. * half_width_m * cs).max(16.));
        }
        let settlement = self
            .towns
            .market_at(pt)
            .or_else(|| self.towns.centers.first())
            .map(|s| s.id);
        let (title, purpose) = match form {
            LandmarkForm::WaterMill => ("Watermill", "mill turned by perennial streamflow"),
            LandmarkForm::RoadWaystation => ("Waystation", "wayside post-house and hostel"),
            LandmarkForm::BorderFortress => {
                ("Watchtower", "high-ground watch over valley approaches")
            }
            LandmarkForm::SacredTemple => ("Country shrine", "rural shrine kept by nearby folk"),
            LandmarkForm::StoneQuarry => ("Stone quarry", "local building-stone cutting"),
            LandmarkForm::OreMine => ("Mine", "adit worked on a prospectable vein"),
            LandmarkForm::AncientRuin => {
                ("Overgrown ruin", "abandoned stones of an older holding")
            }
            _ => (facts.entry.name, "regional site"),
        };
        let condition = if form == LandmarkForm::AncientRuin {
            0.12
        } else {
            (0.45 + 0.50 * self.controls.condition).clamp(0.1, 1.0)
        };
        Ok(Occurrence {
            kind: facts.published_kind.into(),
            at: pt,
            geometry: point(pt),
            anchor: site.anchor,
            stretch: None,
            radii,
            salience: Salience::Landmark,
            domain: LandmarkDomain {
                form,
                place_kind: None,
                settlement,
                sponsor: settlement,
                access,
                evidence,
                purpose: purpose.into(),
                title: Some(title.into()),
                name: None,
                condition,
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
        let k = self.kernel();
        let seed = id_seed(subject.place_id);
        let mesh_m = self
            .scale
            .finest_m
            .max(0.10 * dom.half_width_m)
            .max(2.5);
        let mut edge = FormEdge::of_map(seed, "landmark-precinct", mesh_m);
        edge.pull_m = edge.pull_m.max(0.12 * dom.half_width_m);
        edge.scale_m = edge.scale_m.max(0.55 * dom.half_width_m);
        let lobe_noise = Noise::new(
            Chance::for_seed(seed, "landmark-lobe"),
            (0.85 * dom.half_width_m).max(mesh_m * 4.),
            3,
        );
        let raw = if matches!(
            subject.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        ) {
            Some(subject.geometry.clone())
        } else {
            halo(
                k,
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
                    (base * (1.0 + 0.18 * lobe_noise.signed(probe))).max(mesh_m)
                },
                &edge,
            )?
        };
        let Some(mut geom) = raw.and_then(polygon) else {
            return Ok(Articulation::default());
        };
        if let Some(on_land) = self.d.dry(&geom)? {
            geom = on_land;
        }
        if let Some(in_outline) = self.outline_mask.intersection(&geom)?.and_then(polygon) {
            geom = in_outline;
        }
        subject.geometry = geom.clone();
        let mut ground = Vec::new();
        if dom.form.item().excavates
            && dom.place_kind.is_none()
            && self.controls.works.permit_excavation
            && self.controls.works.excavation_m > 0.
        {
            let radius_m = (k.area(&geom)? / PI).sqrt();
            if radius_m >= 4.0 {
                ground.push(Amendment {
                    cause: subject.place_id,
                    kind: Earthwork::QuarryExcavation,
                    axis: point(center),
                    support: geom.clone(),
                    radius_m,
                    displacement_m: -self.controls.works.excavation_m,
                });
            }
        }
        Ok(Articulation {
            body: Some(Body::new(geom, dom.half_width_m)),
            ground,
        })
    }

    fn decompose(
        &self,
        whole: &Subject<Self::Domain>,
    ) -> Result<Vec<Occurrence<Self::Domain>>, String> {
        let dom = &whole.domain;
        if dom.is_tract || !dom.form.item().decomposes || dom.half_width_m < 60. {
            return Ok(Vec::new());
        }
        let Some(part_extent) = whole.radii.constituent_m else {
            return Ok(Vec::new());
        };
        let center = whole.locus_point();
        let draw =
            Chance::for_seed(self.seed, "landmark.decompose").about(&whole.place_id.to_bytes());
        let count = 1 + (draw.unit([0., 0.]) * 1.9) as usize;
        let facts = dom.form.item();
        let mut out = Vec::new();
        for idx in 0..count {
            let sub = draw.nth(idx as i32 + 1);
            let ang = sub.angle([1., 0.]);
            let dist = dom.half_length_m * (1.15 + 0.85 * sub.unit([2., 0.]));
            let pt = [center[0] + dist * ang.cos(), center[1] + dist * ang.sin()];
            if !self.holds_frame(pt) || !self.d.contains(pt)? {
                continue;
            }
            let half_width_m = (0.5 * part_extent * (0.75 + 0.45 * sub.unit([3., 0.]))).max(10.);
            let half_length_m = half_width_m * facts.elongation;
            let radii = Radii::of_extent(2. * half_width_m).with_localize(dist * 0.85);
            let sub_title = match dom.form {
                LandmarkForm::BorderFortress => "Outwork",
                LandmarkForm::SacredTemple => "Wayside chapel",
                LandmarkForm::OreMine => "Mine adit",
                LandmarkForm::AncientRuin => "Outlying ruin",
                _ => facts.entry.name,
            };
            out.push(Occurrence {
                kind: facts.published_kind.into(),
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
                domain: LandmarkDomain {
                    title: Some(sub_title.into()),
                    half_length_m,
                    half_width_m,
                    bearing_rad: sub.unit([4., 0.]) * PI,
                    ..dom.clone()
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
            0.35
        }
    }
}

fn id_seed(id: Id) -> u64 {
    let b = id.to_bytes();
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_landmarks(
    d: &Domain<'_>,
    scale: ScaleContext,
    water: &WaterNetwork,
    resources: &Resources,
    towns: &Settlements,
    ways: &RegionalWays,
    sites: &[Place],
    controls: &PlaceControls,
    seed: u64,
    parent: Option<&SubjectSet<LandmarkDomain>>,
) -> Result<(SubjectSet<LandmarkDomain>, Vec<Amendment>), String> {
    let k = d.kernel;
    let outline_mask = k.prepare_area(d.outline())?;

    let mut roads = Vec::new();
    let mut road_ids = Vec::new();
    for w in &ways.segments {
        if w.mode.overland() {
            roads.push(w.geometry.clone());
            road_ids.push(w.id);
        }
    }
    let road_index = k.index(&roads)?;

    let mut rivers = Vec::new();
    let mut river_ids = Vec::new();
    for r in &water.reaches {
        if r.perennial && r.runoff_m3_s >= 2.0 {
            rivers.push(r.geometry.clone());
            river_ids.push(r.id);
        }
    }
    let river_index = k.index(&rivers)?;

    let mut deposits = Vec::new();
    let mut deposit_ids = Vec::new();
    for s in &resources.sites {
        if matches!(
            s.kind,
            ResourceKind::MineralVein
                | ResourceKind::Placer
                | ResourceKind::Evaporite
                | ResourceKind::Quarry
        ) {
            deposits.push(s.geometry.clone());
            deposit_ids.push(s.id);
        }
    }
    let deposit_index = k.index(&deposits)?;

    let town_envelopes: Vec<Geometry> = towns
        .centers
        .iter()
        .filter(|s| {
            matches!(
                s.envelope,
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
            )
        })
        .map(|s| s.envelope.clone())
        .collect();
    let town_index = k.index(&town_envelopes)?;

    let mut known: Vec<Subject<LandmarkDomain>> = Vec::new();
    for p in sites.iter().filter(|s| !is_crossing_work_place(s.kind)) {
        let form = LandmarkForm::from_place_kind(p.kind);
        let facts = form.item();
        let articulated = matches!(
            p.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        );
        let area_m2 = if articulated {
            k.area(&p.geometry).unwrap_or(20_000.).max(400.)
        } else {
            20_000.
        };
        let half_width_m = ((area_m2 / (PI * facts.elongation)).sqrt()).max(12.);
        let half_length_m = half_width_m * facts.elongation;
        let mut radii =
            Radii::of_extent(2. * half_width_m).with_localize((2. * half_length_m).max(2_000.));
        if let Some(cs) = facts.constituent_share.filter(|_| half_width_m >= 60.) {
            radii = radii.with_constituents((2. * half_width_m * cs).max(16.));
        }
        let mut roles = RoleSet::default().with_locus(p.center, 0.);
        if articulated {
            roles = roles.with_body(Body::new(p.geometry.clone(), half_width_m));
        }
        known.push(
            Subject::new(
                p.id,
                p.kind.item().feature_kind,
                p.geometry.clone(),
                LandmarkDomain {
                    form,
                    place_kind: Some(p.kind),
                    settlement: Some(p.settlement),
                    sponsor: Some(p.sponsor),
                    access: p.access,
                    evidence: p.evidence.clone(),
                    purpose: p.purpose.clone(),
                    title: place_title(p).map(Into::into),
                    name: p.name.clone(),
                    condition: p.condition,
                    half_length_m,
                    half_width_m,
                    bearing_rad: 0.,
                    is_tract: false,
                    setting: LandmarkSetting::typical(),
                },
            )
            .with_roles(roles)
            .with_radii(radii)
            .with_articulated(articulated)
            .with_authority(Authority::Pinned)
            .with_salience(Salience::Landmark),
        );
    }

    let family = Landmarks {
        d,
        scale,
        seed,
        controls,
        towns,
        outline_mask,
        roads,
        road_ids,
        road_index,
        rivers,
        river_ids,
        river_index,
        deposits,
        deposit_ids,
        deposit_index,
        town_index,
    };

    let resolved = resolve(&family, k, scale, parent, known)?;
    Ok((resolved.set, resolved.ground))
}

pub(crate) fn landmark_features(set: &SubjectSet<LandmarkDomain>) -> Vec<ProcessFeature> {
    let Ok(subjects) = set.all() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for subj in subjects {
        if subj.is_distribution() || subj.domain.is_tract {
            continue;
        }
        let dom = &subj.domain;
        let (layer, kind) = match dom.place_kind {
            Some(pk) => (pk.item().layer, pk.item().feature_kind),
            None => {
                let facts = dom.form.item();
                (facts.layer, facts.published_kind)
            }
        };
        let geom = subj
            .roles
            .body
            .as_ref()
            .map_or_else(|| subj.geometry.clone(), |b| b.geometry.clone());
        out.push(ProcessFeature {
            id: subj.place_id,
            layer,
            kind: kind.into(),
            geometry: geom,
            attributes: json!({
                "placeKind": dom.place_kind,
                "settlement": dom.settlement,
                "sponsor": dom.sponsor,
                "purpose": dom.purpose,
                "access": dom.access,
                "evidence": dom.evidence,
                "condition": (dom.condition * 100.).round() / 100.,
                "name": dom.name,
                "title": dom.title,
            }),
            subject: subj.to_meta(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        civilization::{CivilInputs, Detail, RuralZone},
        continents::{Continents, LandOrigin, Landmass},
        elevation::Terrain,
        hydrology::{Outlet, OutletKind, Reach},
        landforms::Landforms,
        structure::Structure,
    };
    use atlas_catalogue::check_closed;
    use atlas_map::regions::rectangle;
    use atlas_publication::identity::Lineage;
    use atlas_spatial::geometry::NativeGeos;
    use std::sync::Arc;

    #[test]
    fn landmark_forms_catalogue_is_closed_and_weighs_stream_road_and_mineral_settings() {
        assert_eq!(check_closed::<LandmarkForm>(), Ok(()));
        let stream_valley = LandmarkSetting {
            stream_power: 0.95,
            settlement_pull: 0.80,
            road_access: 0.15,
            mineral_rock: 0.05,
            relief: 0.10,
        };
        assert!(
            LandmarkForm::WaterMill.item().weight(&stream_valley)
                > LandmarkForm::OreMine.item().weight(&stream_valley)
        );
    }

    #[test]
    fn populated_river_valley_localizes_country_landmarks_at_local_scale() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 16_000., 16_000.);
        let continents = Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("land"),
                origin: LandOrigin::default(),
                geometry: rectangle(frame),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        };
        let terrain = Terrain {
            earthworks: vec![],
            geography: None,
            sampling_metres: Some(25.),
            adaptive_multiplier: None,
            constructed: false,
            local: true,
            frame,
            footprint: None,
            wavelength: 10_000.,
            belt_width: None,
            seed: 13,
            roughness: 0.,
            continents: Arc::new(continents),
            structure: Arc::new(Structure {
                provinces: vec![],
                belts: vec![],
            }),
            forms: Arc::new(Landforms::default()),
            anchors: vec![],
            grades: vec![],
            parent: None,
            baked_parent: None,
        };
        let civil = CivilInputs {
            rivers: &[],
            opportunities: &[],
        };
        let d = Domain::new(&k, &terrain, Detail::City, Lineage::of_world(13), &civil).unwrap();
        let scale = ScaleContext::from_sampling(frame, 25., 4, true, true);
        let water = WaterNetwork {
            reaches: vec![Reach {
                id: Id::from_name("mill-stream"),
                pinned: false,
                downstream: None,
                outlet: Outlet {
                    id: Id::from_name("mill-out"),
                    kind: OutletKind::Ocean,
                    position: [15_000., 8_000.],
                },
                geometry: crate::civilization::line(&[[1_000., 8_000.], [15_000., 8_000.]]),
                contributing_area_m2: 2e7,
                runoff_m3_s: 12.0,
                perennial: true,
                width_m: 14.0,
                depth_m: 1.5,
                stages_m: [40.0, 10.0],
                slope: 0.002,
                metric: false,
            }],
            ..Default::default()
        };
        let towns = Settlements {
            zones: vec![RuralZone {
                bounds: frame,
                center: [8_000., 8_000.],
                area_km2: 256.0,
                rural_km2: 32.0,
                market: None,
                region: None,
                geometry: rectangle(frame),
            }],
            ..Default::default()
        };
        let (set, _) = resolve_landmarks(
            &d,
            scale,
            &water,
            &Resources::default(),
            &towns,
            &RegionalWays::default(),
            &[],
            &PlaceControls::default(),
            13,
            None,
        )
        .unwrap();
        let feats = landmark_features(&set);
        assert!(
            !feats.is_empty(),
            "populated river valley at local scale must localize rural landmarks"
        );
    }
}
