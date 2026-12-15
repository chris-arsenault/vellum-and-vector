//! River and marsh crossings, mountain passes, harbors, raised wetland causeways, and
//! valley-impounding reservoir dams: the `CrossingsAndWorks` [`Family`] of [`crate::resolution`].
//!
//! Overland route-river intersections (`bridge`, `ford`, `ferry`), mountain cols (`pass`),
//! flood-plain and wetland crossings (`causeway`), coastal and river quays (`harbor`), and
//! engineered valley dams (`dam`) enter [`resolve`] as anchored or localized subjects while
//! inhabited river corridors open residual crossing [`Distribution`]s so finer regional and
//! local maps localize country bridges, fords, ferries, and marsh causeways. Articulation
//! raises physical embankment [`Amendment`] earthworks under `causeway`s and `dam`s.
use super::catalogues::places::place_title;
use super::{child, line, point, Domain, Passage, Place, PlaceKind, RegionalWays, Settlements};
use crate::{
    chance::{Chance, Noise},
    forming::{corridor, halo, Edge as FormEdge},
    hydrology::{Amendment, Earthwork, WaterNetwork},
    resolution::{
        draw_weighed, resolve, Articulation, Authority, Body, CarrierAnchor, Distribution,
        DistributionSpec, Effect, Family, FamilyKey, Occurrence, Radii, RoleSet, Salience, Search,
        Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{xy, Point},
    stage::ProcessFeature,
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{
    regions::polygon,
    spatial::{AreaMask, Overlay, Predicate, SpatialIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{f64::consts::PI, rc::Rc};

/// Morphogenetic crossing or hydraulic work form in [`CROSSING_WORK_FORMS`].
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum CrossingWorkForm {
    StoneBridge,
    ShallowFord,
    RiverFerry,
    MountainPass,
    WetlandCauseway,
    ShelteredHarbor,
    ReservoirDam,
}

impl CrossingWorkForm {
    pub const ALL: [Self; 7] = [
        Self::StoneBridge,
        Self::ShallowFord,
        Self::RiverFerry,
        Self::MountainPass,
        Self::WetlandCauseway,
        Self::ShelteredHarbor,
        Self::ReservoirDam,
    ];
}

/// Catalogue facts for one [`CrossingWorkForm`] in [`CROSSING_WORK_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrossingWorkFormFacts {
    #[serde(flatten)]
    pub entry: Entry<CrossingWorkForm>,
    pub layer: &'static str,
    pub published_kind: &'static str,
    pub elongation: f64,
    pub point_locus: bool,
    pub raises_embankment: bool,
    pub base_weight: f64,
}

impl CatalogueItem for CrossingWorkFormFacts {
    type Key = CrossingWorkForm;
    fn entry(&self) -> &Entry<CrossingWorkForm> {
        &self.entry
    }
}
impl CatalogueKey for CrossingWorkForm {
    type Item = CrossingWorkFormFacts;
    fn catalogue() -> &'static Catalogue<CrossingWorkFormFacts> {
        &CROSSING_WORK_FORMS
    }
}
impl Closed for CrossingWorkForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// Physical and route setting against which [`CROSSING_WORK_FORMS`] is weighed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrossingWorkSetting {
    /// Normalized channel width or crossing span (`0..=1`).
    pub channel_span: f64,
    /// Traffic and civic engineering intensity (`0..=1`).
    pub route_load: f64,
    /// Wetland / floodplain wetness (`0..=1`).
    pub wetness: f64,
    /// Mountain ridge / gorge relief (`0..=1`).
    pub relief: f64,
    /// Coastal or navigable-harbor frontage (`0..=1`).
    pub coastal_access: f64,
}

impl Inputs for CrossingWorkSetting {
    fn typical() -> Self {
        Self {
            channel_span: 0.35,
            route_load: 0.55,
            wetness: 0.30,
            relief: 0.25,
            coastal_access: 0.15,
        }
    }
}

impl Weighed<CrossingWorkSetting> for CrossingWorkFormFacts {
    fn weight(&self, s: &CrossingWorkSetting) -> f64 {
        let span = s.channel_span.clamp(0., 1.);
        let load = s.route_load.clamp(0., 1.);
        let wet = s.wetness.clamp(0., 1.);
        let relief = s.relief.clamp(0., 1.);
        let coast = s.coastal_access.clamp(0., 1.);
        let fit = match self.entry.key {
            CrossingWorkForm::StoneBridge => (1. - 0.65 * span) * (0.35 + 0.90 * load),
            CrossingWorkForm::ShallowFord => (1. - 0.80 * span) * (0.85 - 0.45 * load).max(0.1),
            CrossingWorkForm::RiverFerry => span * (0.35 + 0.70 * load),
            CrossingWorkForm::MountainPass => relief * (0.40 + 0.60 * load),
            CrossingWorkForm::WetlandCauseway => wet * (0.40 + 0.85 * load),
            CrossingWorkForm::ShelteredHarbor => coast * (0.35 + 0.85 * load),
            CrossingWorkForm::ReservoirDam => relief * span * load * 0.45,
        };
        (self.base_weight * fit).max(0.)
    }
}

pub static CROSSING_WORK_FORMS: Catalogue<CrossingWorkFormFacts> = Catalogue {
    id: "crossing-work-forms",
    name: "Crossing and hydraulic work forms",
    about: "Engineered crossings, passes, raised wetland causeways, harbors, and valley-impounding dams resolved across map scales.",
    items: &[
        CrossingWorkFormFacts {
            entry: Entry::new(CrossingWorkForm::StoneBridge, "Bridge").about(
                "Timber or masonry bridge spanning a firm-bank river throat.",
            ),
            layer: "roads",
            published_kind: "bridge",
            elongation: 2.8,
            point_locus: true,
            raises_embankment: false,
            base_weight: 1.0,
        },
        CrossingWorkFormFacts {
            entry: Entry::new(CrossingWorkForm::ShallowFord, "Ford").about(
                "Gravel-bar or shallow riffle ford where tracks wade a stream.",
            ),
            layer: "roads",
            published_kind: "ford",
            elongation: 2.2,
            point_locus: true,
            raises_embankment: false,
            base_weight: 1.15,
        },
        CrossingWorkFormFacts {
            entry: Entry::new(CrossingWorkForm::RiverFerry, "Ferry").about(
                "Cable or boat ferry landing across a wide navigable river or strait.",
            ),
            layer: "roads",
            published_kind: "ferry",
            elongation: 2.0,
            point_locus: true,
            raises_embankment: false,
            base_weight: 0.85,
        },
        CrossingWorkFormFacts {
            entry: Entry::new(CrossingWorkForm::MountainPass, "Mountain pass").about(
                "Saddle col where an overland corridor crosses a ridge or range divide.",
            ),
            layer: "roads",
            published_kind: "pass",
            elongation: 2.4,
            point_locus: true,
            raises_embankment: false,
            base_weight: 0.70,
        },
        CrossingWorkFormFacts {
            entry: Entry::new(CrossingWorkForm::WetlandCauseway, "Causeway").about(
                "Raised dry stone-and-earth embankment carrying a road across marsh or floodplain.",
            ),
            layer: "roads",
            published_kind: "causeway",
            elongation: 7.5,
            point_locus: false,
            raises_embankment: true,
            base_weight: 0.85,
        },
        CrossingWorkFormFacts {
            entry: Entry::new(CrossingWorkForm::ShelteredHarbor, "Harbor").about(
                "Sheltered coastal or river quay basin serving cargo and fishing vessels.",
            ),
            layer: "landmarks",
            published_kind: "harbor",
            elongation: 1.8,
            point_locus: false,
            raises_embankment: false,
            base_weight: 0.65,
        },
        CrossingWorkFormFacts {
            entry: Entry::new(CrossingWorkForm::ReservoirDam, "Dam").about(
                "Valley-spanning embankment or masonry dam impounding an upstream reservoir.",
            ),
            layer: "landmarks",
            published_kind: "dam",
            elongation: 3.4,
            point_locus: false,
            raises_embankment: true,
            base_weight: 0.35,
        },
    ],
};

/// Domain state persisted on each [`Subject<CrossingWorkDomain>`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossingWorkDomain {
    pub form: CrossingWorkForm,
    pub water: Option<Id>,
    pub segment: Option<Id>,
    pub settlement: Option<Id>,
    pub sponsor: Option<Id>,
    pub name: Option<String>,
    pub title: Option<String>,
    pub purpose: String,
    pub height_m: Option<f64>,
    pub rise_m: f64,
    pub condition: f64,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub trace: Vec<Point>,
    pub is_tract: bool,
    pub setting: CrossingWorkSetting,
}

impl Default for CrossingWorkDomain {
    fn default() -> Self {
        Self {
            form: CrossingWorkForm::ShallowFord,
            water: None,
            segment: None,
            settlement: None,
            sponsor: None,
            name: None,
            title: None,
            purpose: String::new(),
            height_m: None,
            rise_m: 2.2,
            condition: 0.75,
            half_length_m: 45.,
            half_width_m: 12.,
            bearing_rad: 0.,
            trace: Vec::new(),
            is_tract: false,
            setting: CrossingWorkSetting::typical(),
        }
    }
}

struct CrossingWorks<'a, 'b> {
    d: &'a Domain<'b>,
    scale: ScaleContext,
    seed: u64,
    water: &'a WaterNetwork,
    towns: &'a Settlements,
    outline_mask: Rc<dyn AreaMask>,
    rivers: Vec<Geometry>,
    river_ids: Vec<Id>,
    river_widths: Vec<f64>,
    river_index: Box<dyn SpatialIndex + 'a>,
    wet_index: Box<dyn SpatialIndex + 'a>,
}

impl CrossingWorks<'_, '_> {
    fn kernel(&self) -> &dyn SpatialKernel {
        self.d.kernel
    }

    fn holds_frame(&self, p: Point) -> bool {
        let f = self.d.frame;
        p[0] >= f.0 && p[0] <= f.2 && p[1] >= f.1 && p[1] <= f.3
    }

    fn nearest_river(&self, p: Point, within_m: f64) -> Option<(usize, Point, f64)> {
        let b = Bounds(
            p[0] - within_m,
            p[1] - within_m,
            p[0] + within_m,
            p[1] + within_m,
        );
        let (idx, dist) = self
            .river_index
            .distances(b, Position::XY(p))
            .ok()?
            .into_iter()
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        if dist > within_m {
            return None;
        }
        let near = self
            .kernel()
            .nearest_points(&point(p), &self.rivers[idx])
            .ok()
            .map(|pts| xy(pts[1]))
            .unwrap_or(p);
        Some((idx, near, dist))
    }
}

impl Family for CrossingWorks<'_, '_> {
    type Domain = CrossingWorkDomain;
    type Ground = Amendment;
    const KEY: FamilyKey = FamilyKey::CrossingsAndWorks;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<Self::Domain>>, String> {
        let k = self.kernel();
        let mut out = Vec::new();
        for (idx, reach) in self.water.reaches.iter().enumerate() {
            if reach.runoff_m3_s < 6.0 {
                continue;
            }
            let Some(clipped) = k.clip_trace(&reach.geometry, self.d.outline())? else {
                continue;
            };
            let len_m = k.length(&clipped)?;
            if len_m < 1_500. {
                continue;
            }
            let mid = midpoint_of(&clipped);
            let lived = self.towns.intensity(mid);
            if lived < 0.08 {
                continue;
            }
            let len_km = len_m * 1e-3;
            let octave = (len_m.max(100.).ln() / 1.6).floor() as i32;
            let spacing_m = (0.34 * len_m / (0.6 + lived).sqrt()).max(1_200.);
            let budget = (len_km * (0.28 + 0.55 * lived.min(1.5))).max(0.4);
            let wet_hit = !self.wet_index.query(geometry_bounds(&clipped))?.is_empty();
            let setting = CrossingWorkSetting {
                channel_span: (reach.width_m / 180.).clamp(0.05, 1.),
                route_load: (lived * 0.55).clamp(0.15, 0.95),
                wetness: if wet_hit { 0.65 } else { 0.15 },
                relief: 0.20,
                coastal_access: 0.0,
            };
            let id = child(reach.id, &format!("river-crossing-dist:{octave}:{idx}"));
            let distribution = Distribution::new(clipped, budget, spacing_m)
                .with_uncertainty((0.18 * len_m).max(scale.resolve_m * 1.1));
            out.push(DistributionSpec {
                id,
                kind: format!("river-crossings-{octave}"),
                distribution,
                anchor: CarrierAnchor::course_point(reach.id, 0.5),
                domain: CrossingWorkDomain {
                    water: Some(reach.id),
                    is_tract: true,
                    setting,
                    ..Default::default()
                },
            });
        }
        Ok(out)
    }

    fn radii(&self, distribution: &Subject<Self::Domain>, magnitude: f64) -> Radii {
        let floor_m = self.scale.detail_m.max(4.);
        let hw = (8.0 + 35.0 * distribution.domain.setting.channel_span).max(floor_m);
        let hl = hw * 2.5;
        let spacing_m = distribution
            .roles
            .distribution
            .as_ref()
            .map_or(3_500., |d| d.spacing_m);
        let share = distribution
            .roles
            .distribution
            .as_ref()
            .map_or(0.1, |d| (magnitude / d.budget.max(0.1)).clamp(0.01, 1.));
        let localize_m = (spacing_m * (0.60 + 1.35 * share.sqrt())).max(2. * hl);
        Radii::of_extent(2. * hw).with_localize(localize_m)
    }

    fn sites(&self, search: &Search<'_, Self::Domain>) -> Result<Vec<Site>, String> {
        let draw = Chance::for_seed(self.seed, "crossing.sites")
            .about(&search.at[0].to_bits().to_le_bytes())
            .about(&search.at[1].to_bits().to_le_bytes());
        let mut out = Vec::new();
        if let Some(subj) = search.established {
            let center = subj.locus_point();
            if self.holds_frame(center) {
                let mut pt = center;
                let mut bearing = subj.domain.bearing_rad;
                if matches!(
                    subj.domain.form,
                    CrossingWorkForm::StoneBridge
                        | CrossingWorkForm::ShallowFord
                        | CrossingWorkForm::RiverFerry
                        | CrossingWorkForm::ReservoirDam
                ) {
                    let slack = search.within_m.clamp(30., 2_500.);
                    if let Some((idx, near, _)) = self.nearest_river(center, slack) {
                        pt = near;
                        bearing = line_bearing_near(&self.rivers[idx], near) + 0.5 * PI;
                    }
                }
                out.push(Site {
                    point: pt,
                    anchor: subj.anchor,
                    weight: 1.5,
                    bearing_rad: bearing,
                });
                return Ok(out);
            }
        }

        let course_id = search.distribution.and_then(|d| d.domain.water);
        if let Some(cid) = course_id {
            if let Some(r_idx) = self.river_ids.iter().position(|&id| id == cid) {
                let line_geom = &self.rivers[r_idx];
                let pts: Vec<Point> = crate::spatial::trace_paths(line_geom)
                    .into_iter()
                    .flatten()
                    .map(xy)
                    .collect();
                if !pts.is_empty() {
                    let samples = 14usize.min(pts.len());
                    for i in 0..samples {
                        let sub = draw.nth(i as i32 + 1);
                        let at_idx =
                            ((sub.unit([0., 0.]) * pts.len() as f64) as usize).min(pts.len() - 1);
                        let pt = pts[at_idx];
                        if !self.holds_frame(pt) {
                            continue;
                        }
                        let frac = at_idx as f64 / pts.len().max(1) as f64;
                        let river_dir = line_bearing_near(line_geom, pt);
                        let weight = (0.35 + self.towns.intensity(pt)).clamp(0.1, 3.0);
                        out.push(Site {
                            point: pt,
                            anchor: CarrierAnchor::course_point(cid, frac),
                            weight,
                            bearing_rad: river_dir + 0.5 * PI,
                        });
                    }
                }
            }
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
        let mut setting = distribution.domain.setting;
        let wet_hit = !self
            .wet_index
            .covering(Position::XY(site.point))?
            .is_empty();
        if wet_hit {
            setting.wetness = (setting.wetness + 0.55).clamp(0., 1.);
        }
        let mut width_m = 18.0;
        if let Some((idx, _, _)) = self.nearest_river(site.point, 500.) {
            width_m = self.river_widths[idx].max(6.0);
            setting.channel_span = (width_m / 180.).clamp(0.05, 1.);
        }
        let mut form = draw_weighed(
            &CROSSING_WORK_FORMS,
            self.seed,
            "crossing.form",
            id,
            &setting,
        )
        .map_or(CrossingWorkForm::ShallowFord, |item| item.entry.key);
        if matches!(
            form,
            CrossingWorkForm::ShelteredHarbor
                | CrossingWorkForm::MountainPass
                | CrossingWorkForm::ReservoirDam
        ) {
            form = if wet_hit {
                CrossingWorkForm::WetlandCauseway
            } else if width_m > 65. {
                CrossingWorkForm::RiverFerry
            } else if setting.route_load > 0.45 {
                CrossingWorkForm::StoneBridge
            } else {
                CrossingWorkForm::ShallowFord
            };
        }
        let facts = form.item();
        let floor_m = self.scale.detail_m.max(4.);
        let half_width_m = if form == CrossingWorkForm::WetlandCauseway {
            (7.0 + 9.0 * setting.route_load).max(floor_m)
        } else {
            (0.5 * width_m).max(floor_m)
        };
        let half_length_m = (half_width_m * facts.elongation).max(half_width_m);
        let mut radii = self.radii(distribution, magnitude);
        radii.extent_m = 2. * half_width_m;
        radii.localize_m = radii.localize_m.max(2. * half_length_m);
        let trace = if form == CrossingWorkForm::WetlandCauseway {
            let (s, c) = site.bearing_rad.sin_cos();
            vec![
                [
                    site.point[0] - half_length_m * c,
                    site.point[1] - half_length_m * s,
                ],
                site.point,
                [
                    site.point[0] + half_length_m * c,
                    site.point[1] + half_length_m * s,
                ],
            ]
        } else {
            Vec::new()
        };
        Ok(Occurrence {
            kind: facts.published_kind.into(),
            at: site.point,
            geometry: if trace.len() >= 2 {
                line(&trace)
            } else {
                point(site.point)
            },
            anchor: site.anchor,
            stretch: None,
            radii,
            salience: Salience::Landmark,
            domain: CrossingWorkDomain {
                form,
                water: distribution.domain.water,
                segment: None,
                settlement: self.towns.market_at(site.point).map(|s| s.id),
                sponsor: None,
                name: None,
                title: None,
                purpose: "local valley crossing".into(),
                height_m: None,
                rise_m: 2.0 + 1.2 * setting.route_load,
                condition: 0.72,
                half_length_m,
                half_width_m,
                bearing_rad: site.bearing_rad,
                trace,
                is_tract: false,
                setting,
            },
        })
    }

    fn settle(&self, subject: &mut Subject<Self::Domain>, site: &Site) -> Result<(), String> {
        subject.domain.bearing_rad = site.bearing_rad;
        if subject.domain.trace.is_empty() && matches!(subject.geometry, Geometry::Point { .. }) {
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
        if dom.is_tract || !self.holds_frame(center) {
            return Ok(Articulation::default());
        }
        let k = self.kernel();
        let facts = dom.form.item();
        let seed = id_seed(subject.place_id);
        let mesh_m = self.scale.detail_m.max(0.10 * dom.half_width_m).max(2.5);
        let edge = FormEdge::of_map(seed, "crossing-work-edge", mesh_m);

        if facts.point_locus {
            let pt_geom = point(center);
            let pad = dom.half_width_m.max(mesh_m);
            let body_geom = halo(k, center, &|_| pad, &edge)?.unwrap_or_else(|| pt_geom.clone());
            subject.geometry = pt_geom;
            return Ok(Articulation {
                body: Some(Body::new(body_geom, dom.half_width_m)),
                ground: Vec::new(),
            });
        }

        if dom.form == CrossingWorkForm::WetlandCauseway {
            let axis_pts = if dom.trace.len() >= 2 {
                dom.trace.clone()
            } else {
                let (s, c) = dom.bearing_rad.sin_cos();
                vec![
                    [
                        center[0] - dom.half_length_m * c,
                        center[1] - dom.half_length_m * s,
                    ],
                    [
                        center[0] + dom.half_length_m * c,
                        center[1] + dom.half_length_m * s,
                    ],
                ]
            };
            let axis = line(&axis_pts);
            let Some(clipped_axis) = k.clip_trace(&axis, self.d.outline())? else {
                return Ok(Articulation::default());
            };
            let embankment = corridor(
                k,
                &clipped_axis,
                &|_, _| dom.half_width_m.max(mesh_m * 0.6),
                &edge,
            )?
            .and_then(polygon);
            subject.geometry = clipped_axis.clone();
            let mut ground = Vec::new();
            if let Some(ref support) = embankment {
                ground.push(Amendment {
                    cause: subject.place_id,
                    kind: Earthwork::ShoreAccretion,
                    axis: clipped_axis.clone(),
                    support: support.clone(),
                    radius_m: (dom.half_width_m * 1.35).max(4.0),
                    displacement_m: dom.rise_m.clamp(1.2, 4.5),
                });
            }
            let body_geom = embankment.unwrap_or(clipped_axis);
            return Ok(Articulation {
                body: Some(Body::new(body_geom, dom.half_width_m)),
                ground,
            });
        }

        let lobe_noise = Noise::new(
            Chance::for_seed(seed, "work-lobe"),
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
                    (base * (1.0 + 0.16 * lobe_noise.signed(probe))).max(mesh_m)
                },
                &edge,
            )?
        };
        let Some(mut geom) = raw.and_then(polygon) else {
            return Ok(Articulation::default());
        };
        if let Some(in_outline) = self.outline_mask.intersection(&geom)?.and_then(polygon) {
            geom = in_outline;
        }
        subject.geometry = geom.clone();
        let mut ground = Vec::new();
        if dom.form == CrossingWorkForm::ReservoirDam && dom.rise_m > 0.5 {
            let (s, c) = dom.bearing_rad.sin_cos();
            let axis = line(&[
                [
                    center[0] - dom.half_length_m * c,
                    center[1] - dom.half_length_m * s,
                ],
                [
                    center[0] + dom.half_length_m * c,
                    center[1] + dom.half_length_m * s,
                ],
            ]);
            ground.push(Amendment {
                cause: subject.place_id,
                kind: Earthwork::ShoreAccretion,
                axis,
                support: geom.clone(),
                radius_m: dom.half_width_m.max(8.0),
                displacement_m: dom.rise_m.clamp(2.0, 28.0),
            });
        }
        Ok(Articulation {
            body: Some(Body::new(geom, dom.half_width_m)),
            ground,
        })
    }

    fn decompose(
        &self,
        _: &Subject<Self::Domain>,
    ) -> Result<Vec<Occurrence<Self::Domain>>, String> {
        Ok(Vec::new())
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
            (2. * subject.domain.half_length_m * 1e-3).max(0.25)
        }
    }
}

fn id_seed(id: Id) -> u64 {
    let b = id.to_bytes();
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

fn midpoint_of(geom: &Geometry) -> Point {
    let pts: Vec<Point> = crate::spatial::trace_paths(geom)
        .into_iter()
        .flatten()
        .map(xy)
        .collect();
    if pts.is_empty() {
        [0., 0.]
    } else {
        pts[pts.len() / 2]
    }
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

fn extract_causeway_known(
    k: &dyn SpatialKernel,
    ways: &RegionalWays,
    wet_areas: &[Geometry],
    wet_index: &dyn SpatialIndex,
) -> Result<Vec<Subject<CrossingWorkDomain>>, String> {
    let mut out = Vec::new();
    if wet_areas.is_empty() {
        return Ok(out);
    }
    for way in &ways.segments {
        if !matches!(way.mode, Passage::Highway | Passage::Road) {
            continue;
        }
        let wb = geometry_bounds(&way.geometry);
        for (ci, w_idx) in wet_index.query(wb)?.into_iter().enumerate() {
            let wet = &wet_areas[w_idx];
            if !k.relation(&way.geometry, wet, Predicate::Intersects)? {
                continue;
            }
            let Some(piece) = k.overlay(&way.geometry, wet, Overlay::Intersection)? else {
                continue;
            };
            for (pi, path) in crate::spatial::trace_paths(&piece).into_iter().enumerate() {
                let pts: Vec<Point> = path.into_iter().map(xy).collect();
                if pts.len() < 2 {
                    continue;
                }
                let len_m: f64 = pts
                    .windows(2)
                    .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                    .sum();
                if len_m < 140. {
                    continue;
                }
                let mid = pts[pts.len() / 2];
                let first = pts[0];
                let last = pts[pts.len() - 1];
                let bearing = (last[1] - first[1]).atan2(last[0] - first[0]);
                let half_width_m = way.mode.ground_width_m().unwrap_or(6.0) * 1.35;
                let half_length_m = (0.5 * len_m).max(half_width_m);
                let id = child(way.id, &format!("causeway:{w_idx}:{ci}:{pi}"));
                let radii = Radii::of_extent(2. * half_width_m)
                    .with_localize((2. * half_length_m).max(800.));
                let geom = line(&pts);
                let roles = RoleSet::default().with_locus(mid, 0.);
                out.push(
                    Subject::new(
                        id,
                        "causeway",
                        geom,
                        CrossingWorkDomain {
                            form: CrossingWorkForm::WetlandCauseway,
                            water: None,
                            segment: Some(way.id),
                            settlement: None,
                            sponsor: None,
                            name: None,
                            title: Some("Causeway".into()),
                            purpose: "raised dry causeway across wetland or floodplain".into(),
                            height_m: None,
                            rise_m: if way.mode == Passage::Highway {
                                2.8
                            } else {
                                2.0
                            },
                            condition: 0.82,
                            half_length_m,
                            half_width_m,
                            bearing_rad: bearing,
                            trace: pts,
                            is_tract: false,
                            setting: CrossingWorkSetting {
                                wetness: 0.9,
                                route_load: way.use_weight.clamp(0.2, 1.0),
                                ..CrossingWorkSetting::typical()
                            },
                        },
                    )
                    .with_roles(roles)
                    .with_radii(radii)
                    .with_authority(Authority::Pinned)
                    .with_salience(Salience::Landmark),
                );
            }
        }
    }
    Ok(out)
}

pub(crate) fn is_crossing_work_place(kind: PlaceKind) -> bool {
    matches!(
        kind,
        PlaceKind::Harbor | PlaceKind::FerryLanding | PlaceKind::Dam
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_crossings_and_works(
    d: &Domain<'_>,
    scale: ScaleContext,
    water: &WaterNetwork,
    towns: &Settlements,
    ways: &RegionalWays,
    sites: &[Place],
    seed: u64,
    parent: Option<&SubjectSet<CrossingWorkDomain>>,
) -> Result<(SubjectSet<CrossingWorkDomain>, Vec<Amendment>), String> {
    let k = d.kernel;
    let outline_mask = k.prepare_area(d.outline())?;
    let mut rivers = Vec::new();
    let mut river_ids = Vec::new();
    let mut river_widths = Vec::new();
    for r in &water.reaches {
        rivers.push(r.geometry.clone());
        river_ids.push(r.id);
        river_widths.push(r.width_m.max(4.0));
    }
    let river_index = k.index(&rivers)?;

    let wet_areas: Vec<Geometry> = water
        .landforms
        .iter()
        .filter(|f| {
            matches!(f.kind.as_str(), "floodplain" | "delta" | "lake-flat")
                && matches!(
                    f.geometry,
                    Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
                )
        })
        .map(|f| f.geometry.clone())
        .collect();
    let wet_index = k.index(&wet_areas)?;

    let mut known: Vec<Subject<CrossingWorkDomain>> = Vec::new();

    for w in &ways.segments {
        for (i, c) in w.crossings.iter().enumerate() {
            let form = if c.bridge {
                CrossingWorkForm::StoneBridge
            } else if c.ferry {
                CrossingWorkForm::RiverFerry
            } else {
                CrossingWorkForm::ShallowFord
            };
            let facts = form.item();
            let id = child(w.id, &format!("crossing {i}"));
            let width_m = river_ids
                .iter()
                .position(|&rid| rid == c.water)
                .map_or(18., |ri| river_widths[ri])
                .max(8.);
            let half_width_m = 0.5 * width_m;
            let half_length_m = half_width_m * facts.elongation;
            let radii =
                Radii::of_extent(2. * half_width_m).with_localize((2. * half_length_m).max(600.));
            let roles = RoleSet::default().with_locus(c.point, 0.);
            known.push(
                Subject::new(
                    id,
                    facts.published_kind,
                    point(c.point),
                    CrossingWorkDomain {
                        form,
                        water: Some(c.water),
                        segment: Some(w.id),
                        purpose: "overland route river crossing".into(),
                        half_length_m,
                        half_width_m,
                        ..Default::default()
                    },
                )
                .with_anchor(CarrierAnchor::course_point(c.water, 0.5))
                .with_roles(roles)
                .with_radii(radii)
                .with_authority(Authority::Pinned)
                .with_salience(Salience::Landmark),
            );
        }
    }

    for p in &ways.passes {
        let radii = Radii::of_extent(80.).with_localize(2_500.);
        let roles = RoleSet::default().with_locus(p.point, 0.);
        known.push(
            Subject::new(
                p.id,
                "pass",
                point(p.point),
                CrossingWorkDomain {
                    form: CrossingWorkForm::MountainPass,
                    segment: Some(p.way),
                    height_m: Some(p.height_m),
                    purpose: "mountain pass col".into(),
                    half_length_m: 95.,
                    half_width_m: 40.,
                    ..Default::default()
                },
            )
            .with_roles(roles)
            .with_radii(radii)
            .with_authority(Authority::Pinned)
            .with_salience(Salience::Landmark),
        );
    }

    known.extend(extract_causeway_known(
        k,
        ways,
        &wet_areas,
        wet_index.as_ref(),
    )?);

    for site in sites.iter().filter(|s| is_crossing_work_place(s.kind)) {
        let form = match site.kind {
            PlaceKind::Dam => CrossingWorkForm::ReservoirDam,
            PlaceKind::Harbor | PlaceKind::FerryLanding => CrossingWorkForm::ShelteredHarbor,
            _ => continue,
        };
        let facts = form.item();
        let articulated = matches!(
            site.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        );
        let area_m2 = if articulated {
            k.area(&site.geometry).unwrap_or(16_000.).max(400.)
        } else {
            16_000.
        };
        let half_width_m = ((area_m2 / (PI * facts.elongation)).sqrt()).max(12.);
        let half_length_m = half_width_m * facts.elongation;
        let radii =
            Radii::of_extent(2. * half_width_m).with_localize((2. * half_length_m).max(1_500.));
        let mut roles = RoleSet::default().with_locus(site.center, 0.);
        if articulated {
            roles = roles.with_body(Body::new(site.geometry.clone(), half_width_m));
        }
        known.push(
            Subject::new(
                site.id,
                facts.published_kind,
                site.geometry.clone(),
                CrossingWorkDomain {
                    form,
                    water: site.evidence.first().copied(),
                    segment: site.access,
                    settlement: Some(site.settlement),
                    sponsor: Some(site.sponsor),
                    name: site.name.clone(),
                    title: place_title(site).map(Into::into),
                    purpose: site.purpose.clone(),
                    height_m: None,
                    rise_m: if form == CrossingWorkForm::ReservoirDam {
                        8.0
                    } else {
                        0.0
                    },
                    condition: site.condition,
                    half_length_m,
                    half_width_m,
                    bearing_rad: 0.,
                    trace: Vec::new(),
                    is_tract: false,
                    setting: CrossingWorkSetting::typical(),
                },
            )
            .with_roles(roles)
            .with_radii(radii)
            .with_articulated(articulated && form != CrossingWorkForm::ReservoirDam)
            .with_authority(Authority::Pinned)
            .with_salience(Salience::Landmark),
        );
    }

    let family = CrossingWorks {
        d,
        scale,
        seed,
        water,
        towns,
        outline_mask,
        rivers,
        river_ids,
        river_widths,
        river_index,
        wet_index,
    };

    let resolved = resolve(&family, k, scale, parent, known)?;
    Ok((resolved.set, resolved.ground))
}

pub(crate) fn crossing_work_features(set: &SubjectSet<CrossingWorkDomain>) -> Vec<ProcessFeature> {
    let Ok(subjects) = set.all() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for subj in subjects {
        if subj.is_distribution() || subj.domain.is_tract {
            continue;
        }
        let dom = &subj.domain;
        let facts = dom.form.item();
        let geom = if facts.point_locus || dom.form == CrossingWorkForm::WetlandCauseway {
            subj.geometry.clone()
        } else {
            subj.roles
                .body
                .as_ref()
                .map_or_else(|| subj.geometry.clone(), |b| b.geometry.clone())
        };
        let mut attrs = json!({
            "purpose": dom.purpose,
            "condition": (dom.condition * 100.).round() / 100.,
        });
        if let Some(obj) = attrs.as_object_mut() {
            if let Some(w) = dom.water {
                obj.insert("water".into(), json!(w));
            }
            if let Some(seg) = dom.segment {
                obj.insert("segment".into(), json!(seg));
            }
            if let Some(s) = dom.settlement {
                obj.insert("settlement".into(), json!(s));
            }
            if let Some(sp) = dom.sponsor {
                obj.insert("sponsor".into(), json!(sp));
            }
            if let Some(ref name) = dom.name {
                obj.insert("name".into(), json!(name));
            }
            if let Some(ref title) = dom.title {
                obj.insert("title".into(), json!(title));
            }
            if let Some(h) = dom.height_m {
                obj.insert("heightM".into(), json!(h.round()));
            }
            if facts.raises_embankment && dom.rise_m > 0. {
                obj.insert(
                    "embankmentRiseM".into(),
                    json!((dom.rise_m * 10.).round() / 10.),
                );
            }
        }
        out.push(ProcessFeature {
            id: subj.place_id,
            layer: facts.layer,
            kind: facts.published_kind.into(),
            geometry: geom,
            attributes: attrs,
            subject: subj.to_meta(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        civilization::{CivilInputs, Detail, Way},
        continents::{Continents, LandOrigin, Landmass},
        elevation::Terrain,
        hydrology::HydroFeature,
        landforms::Landforms,
        structure::Structure,
    };
    use atlas_catalogue::check_closed;
    use atlas_map::regions::rectangle;
    use atlas_publication::identity::Lineage;
    use atlas_spatial::geometry::NativeGeos;
    use std::sync::Arc;

    #[test]
    fn crossing_work_forms_catalogue_is_closed_and_weighs_wetland_coastal_and_channel_settings() {
        assert_eq!(check_closed::<CrossingWorkForm>(), Ok(()));
        let marsh = CrossingWorkSetting {
            wetness: 0.95,
            route_load: 0.85,
            channel_span: 0.1,
            relief: 0.05,
            coastal_access: 0.0,
        };
        assert!(
            CrossingWorkForm::WetlandCauseway.item().weight(&marsh)
                > CrossingWorkForm::MountainPass.item().weight(&marsh)
        );
    }

    #[test]
    fn highway_across_floodplain_articulates_causeway_and_raises_embankment_earthwork() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 12_000., 12_000.);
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
            sampling_metres: Some(20.),
            adaptive_multiplier: None,
            constructed: false,
            local: true,
            frame,
            footprint: None,
            wavelength: 8_000.,
            belt_width: None,
            seed: 7,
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
            ..Terrain::default()
        };
        let civil = CivilInputs {
            rivers: &[],
            opportunities: &[],
        };
        let d = Domain::new(&k, &terrain, Detail::City, Lineage::of_world(7), &civil).unwrap();
        let scale = ScaleContext::from_lengths(frame, 20., 4, true, true);
        let water = WaterNetwork {
            landforms: vec![HydroFeature {
                id: Id::from_name("marsh-flat"),
                kind: "floodplain".into(),
                layer: "rivers".into(),
                geometry: rectangle(Bounds(4_000., 2_000., 8_000., 10_000.)),
                cause: Id::from_name("marsh-river"),
                attributes: Default::default(),
                subject: Default::default(),
            }],
            ..Default::default()
        };
        let ways = RegionalWays {
            segments: vec![Way {
                id: Id::from_name("trunk-highway"),
                from: Id::from_name("a"),
                to: Id::from_name("b"),
                geometry: line(&[[1_000., 6_000.], [6_000., 6_000.], [11_000., 6_000.]]),
                mode: Passage::Highway,
                use_weight: 0.9,
                crossings: vec![],
                causes: vec![],
            }],
            ..Default::default()
        };
        let (set, ground) = resolve_crossings_and_works(
            &d,
            scale,
            &water,
            &Settlements::default(),
            &ways,
            &[],
            7,
            None,
        )
        .unwrap();
        let feats = crossing_work_features(&set);
        assert!(
            feats
                .iter()
                .any(|f| f.layer == "roads" && f.kind == "causeway"),
            "floodplain highway crossing must articulate a roads/causeway feature"
        );
        assert!(
            ground.iter().any(|op| op.displacement_m > 1.5),
            "articulated causeway must raise positive dry embankment earthwork"
        );
    }
}
