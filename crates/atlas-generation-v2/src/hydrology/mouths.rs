//! Prograding river deltas, tidal estuaries, distributary lobes, and mouth shoals:
//! the `RiverMouths` [`Family`] of [`crate::resolution`].
//!
//! Terminal river reaches meeting an ocean or inland sea open aggregate coastal-mouth
//! [`Distribution`]s sized continuously from catchment area, discharge, slope, and marine wave
//! exposure. [`resolve`] localizes `delta` fans and `estuary` funnels once a map's sampling lattice
//! resolves their coastal width, settles inherited mouths onto refined river termini, articulates
//! flaring prograding fan polygons (`Earthwork::ShoreAccretion`) or scoured estuarine funnels
//! (`Earthwork::ShoreScour`) **once**, and decomposes large mouths into `PartOf` secondary lobes.
use super::{point, trace, Domain, Earthwork, HydroFeature, OutletKind, Reach};
use crate::{
    chance::Chance,
    forming::{corridor_by_share, halo, Edge},
    resolution::{
        draw_weighed, organize_on_network, resolve, Articulation, Body, BodyZone, CarrierAnchor,
        Distribution, DistributionSpec, EarthworkPiece, Effect, Family, FamilyKey,
        NetworkOrganizeSpec, NetworkSegment, Occupied, Occurrence, Radii, Salience, Search,
        SemanticRelation, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{intersects, mix, trace_paths, xy, Point},
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::f64::consts::PI;

// ---------------------------------------------------------------------------
// 1. Catalogue of River Mouth Morphologies (`RIVER_MOUTH_FORMS`)
// ---------------------------------------------------------------------------

/// Morphological habit of a river-sea mouth or decomposed mouth lobe.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum RiverMouthForm {
    ArcuateDelta,
    BirdsFootDelta,
    TidalEstuary,
    RiaEstuary,
    DistributaryLobe,
    EstuaryArm,
}

/// Catalogue properties of one [`RiverMouthForm`] in [`RIVER_MOUTH_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RiverMouthFormFacts {
    #[serde(flatten)]
    pub entry: Entry<RiverMouthForm>,
    pub published_kind: &'static str,
    pub is_delta: bool,
    pub landmark: bool,
    pub decomposes: bool,
    pub elongation: f64,
    pub accretion_m: f64,
    pub scour_m: f64,
}

impl RiverMouthForm {
    pub const ALL: [Self; 6] = [
        Self::ArcuateDelta,
        Self::BirdsFootDelta,
        Self::TidalEstuary,
        Self::RiaEstuary,
        Self::DistributaryLobe,
        Self::EstuaryArm,
    ];
}

impl CatalogueKey for RiverMouthForm {
    type Item = RiverMouthFormFacts;
    fn catalogue() -> &'static Catalogue<RiverMouthFormFacts> {
        &RIVER_MOUTH_FORMS
    }
}
impl Closed for RiverMouthForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for RiverMouthFormFacts {
    type Key = RiverMouthForm;
    fn entry(&self) -> &Entry<RiverMouthForm> {
        &self.entry
    }
}

/// Catchment sediment supply, wave/tidal exposure, terminal gradient, and size weighed when
/// drawing a [`RiverMouthForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MouthSetting {
    pub sediment_supply: f64,
    pub marine_exposure: f64,
    pub gradient: f64,
    pub constituent: f64,
}

impl Inputs for MouthSetting {
    fn typical() -> Self {
        Self {
            sediment_supply: 0.55,
            marine_exposure: 0.40,
            gradient: 0.20,
            constituent: 0.0,
        }
    }
}

impl Weighed<MouthSetting> for RiverMouthFormFacts {
    fn weight(&self, at: &MouthSetting) -> f64 {
        if at.constituent >= 0.5 {
            return match self.entry.key {
                RiverMouthForm::DistributaryLobe => at.sediment_supply.max(0.05),
                RiverMouthForm::EstuaryArm => (1. - at.sediment_supply).max(0.05),
                _ => 0.0,
            };
        }
        match self.entry.key {
            RiverMouthForm::ArcuateDelta => {
                if at.gradient > 0.55 || at.sediment_supply < 0.25 {
                    0.0
                } else {
                    2.1 * at.sediment_supply
                        * (1.0 - 0.55 * at.marine_exposure)
                        * (1.0 - at.gradient)
                }
            }
            RiverMouthForm::BirdsFootDelta => {
                if at.gradient > 0.35 || at.marine_exposure > 0.45 || at.sediment_supply < 0.35 {
                    0.0
                } else {
                    2.6 * at.sediment_supply
                        * (0.50 - at.marine_exposure).max(0.)
                        * (1.0 - 1.5 * at.gradient).max(0.1)
                }
            }
            RiverMouthForm::TidalEstuary => {
                if at.sediment_supply > 0.55 && at.marine_exposure < 0.24 && at.gradient < 0.20 {
                    0.0
                } else {
                    (0.35 + 1.55 * at.marine_exposure)
                        * (1.25 - 0.65 * at.sediment_supply).max(0.2)
                        * (1.1 - 0.5 * at.gradient).max(0.2)
                }
            }
            RiverMouthForm::RiaEstuary => {
                if at.gradient < 0.15 && at.sediment_supply > 0.50 {
                    0.0
                } else {
                    (0.15 + 2.2 * at.gradient) * (0.45 + 0.85 * at.marine_exposure)
                }
            }
            RiverMouthForm::DistributaryLobe | RiverMouthForm::EstuaryArm => 0.0,
        }
    }
}

pub static RIVER_MOUTH_FORMS: Catalogue<RiverMouthFormFacts> = Catalogue {
    id: "riverMouthForms",
    name: "River delta and estuary forms",
    about: "Prograding arcuate and bird's-foot river deltas, flaring tidal and drowned-valley estuaries, and decomposed distributary lobes.",
    items: &[
        RiverMouthFormFacts {
            entry: Entry::new(RiverMouthForm::ArcuateDelta, "Arcuate delta").about(
                "A fan-shaped prograding coastal delta built where abundant river sediment meets moderate wave reworking.",
            ),
            published_kind: "delta",
            is_delta: true,
            landmark: true,
            decomposes: true,
            elongation: 1.25,
            accretion_m: 4.5,
            scour_m: 0.0,
        },
        RiverMouthFormFacts {
            entry: Entry::new(RiverMouthForm::BirdsFootDelta, "Bird's-foot delta").about(
                "fingered prograding distributary levees building seaward into a sheltered marine basin.",
            ),
            published_kind: "delta",
            is_delta: true,
            landmark: true,
            decomposes: true,
            elongation: 1.75,
            accretion_m: 5.5,
            scour_m: 0.0,
        },
        RiverMouthFormFacts {
            entry: Entry::new(RiverMouthForm::TidalEstuary, "Tidal estuary").about(
                "A flaring funnel-shaped river mouth scoured and reworked by coastal tides and waves.",
            ),
            published_kind: "estuary",
            is_delta: false,
            landmark: true,
            decomposes: true,
            elongation: 2.25,
            accretion_m: 0.0,
            scour_m: 4.0,
        },
        RiverMouthFormFacts {
            entry: Entry::new(RiverMouthForm::RiaEstuary, "Drowned ria mouth").about(
                "A steep-sided bedrock river mouth where marine water penetrates an incised coastal valley.",
            ),
            published_kind: "estuary",
            is_delta: false,
            landmark: true,
            decomposes: false,
            elongation: 2.75,
            accretion_m: 0.0,
            scour_m: 6.5,
        },
        RiverMouthFormFacts {
            entry: Entry::new(RiverMouthForm::DistributaryLobe, "Distributary delta lobe").about(
                "An individual prograding delta island and mouth-bar lobe flanking a split distributary channel.",
            ),
            published_kind: "delta",
            is_delta: true,
            landmark: false,
            decomposes: false,
            elongation: 1.60,
            accretion_m: 3.0,
            scour_m: 0.0,
        },
        RiverMouthFormFacts {
            entry: Entry::new(RiverMouthForm::EstuaryArm, "Tidal estuary arm").about(
                "A side tidal channel and shoal bay branching within a broad estuarine funnel.",
            ),
            published_kind: "estuary",
            is_delta: false,
            landmark: false,
            decomposes: false,
            elongation: 2.10,
            accretion_m: 0.0,
            scour_m: 2.5,
        },
    ],
};

// ---------------------------------------------------------------------------
// 2. Persisted Domain Payload (`RiverMouthDomain`) & Articulated Ground
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RiverMouthDomain {
    pub reach_id: Id,
    pub form: RiverMouthForm,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub seaward_rad: f64,
    pub river_width_m: f64,
    pub river_depth_m: f64,
}

impl RiverMouthDomain {
    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }
}

pub struct RiverMouthGround {
    pub place_id: Id,
    pub feature: HydroFeature,
    pub earthworks: Vec<(Earthwork, EarthworkPiece)>,
}

pub struct RiverMouthContext<'a, 'd> {
    pub domain: &'a Domain<'d>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub deltas_control: f64,
    pub reaches: &'a [Reach],
    pub parent: Option<&'a SubjectSet<RiverMouthDomain>>,
}

// ---------------------------------------------------------------------------
// 3. The `RiverMouths` Family
// ---------------------------------------------------------------------------

const MOUTH_ZONE_KIND: &str = "river-mouth-zone";
const MOUTH_CONSTITUENT_SHARE: f64 = 0.08;

fn mouth_axes(ground_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let hw = (ground_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(12.);
    (hw * e, hw)
}

fn fan_reach(dir: Point, seaward_rad: f64, along_m: f64, across_m: f64) -> f64 {
    let (sin, cos) = seaward_rad.sin_cos();
    let on = dir[0] * cos + dir[1] * sin;
    let off = dir[1] * cos - dir[0] * sin;
    // Fan flares wider on the seaward side (`on > 0`) and tapers toward the apex (`on < 0`).
    let eff_across = across_m * (0.72 + 0.42 * on);
    let eff_along = along_m * if on >= 0. { 1.15 } else { 0.65 };
    eff_along * eff_across
        / (eff_across * on)
            .hypot(eff_along * off)
            .max(f64::MIN_POSITIVE)
}

struct TerminalMouth {
    reach_id: Id,
    outlet_pt: Point,
    seaward_rad: f64,
    width_m: f64,
    depth_m: f64,
    slope: f64,
    runoff_m3_s: f64,
    catchment_km2: f64,
}

struct RiverMouths<'a, 'd> {
    domain: &'a Domain<'d>,
    scale: ScaleContext,
    seed: u64,
    deltas_control: f64,
    terminals: Vec<TerminalMouth>,
}

impl<'a, 'd> RiverMouths<'a, 'd> {
    fn new(ctx: &'a RiverMouthContext<'a, 'd>) -> Self {
        let mut terminals = Vec::new();
        let pad = ctx.scale.resolve_m * 3.;
        let search_box = Bounds(
            ctx.scale.frame.0 - pad,
            ctx.scale.frame.1 - pad,
            ctx.scale.frame.2 + pad,
            ctx.scale.frame.3 + pad,
        );
        for r in ctx.reaches {
            // A river that leaves the map ends at its edge, and has its mouth elsewhere.
            if r.downstream.is_some()
                || !matches!(r.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea)
                || !crate::spatial::contains(search_box, r.outlet.position)
            {
                continue;
            }
            let Some(path) = trace_paths(&r.geometry).into_iter().last() else {
                continue;
            };
            if path.len() < 2 {
                continue;
            }
            let b = xy(*path.last().unwrap());
            let a = xy(path[path.len() - 2]);
            if b[0] < search_box.0
                || b[0] > search_box.2
                || b[1] < search_box.1
                || b[1] > search_box.3
            {
                continue;
            }
            if ctx
                .domain
                .coast(b)
                .is_ok_and(|c| c.abs() > (ctx.scale.resolve_m * 1.75).max(120.))
            {
                continue;
            }
            let seaward_rad = (b[1] - a[1]).atan2(b[0] - a[0]);
            terminals.push(TerminalMouth {
                reach_id: r.id,
                outlet_pt: b,
                seaward_rad,
                width_m: r.width_m.max(3.),
                depth_m: r.depth_m.max(0.4),
                slope: r.slope.max(0.),
                runoff_m3_s: r.runoff_m3_s.max(0.05),
                catchment_km2: (r.contributing_area_m2 / 1e6).max(0.2),
            });
        }
        Self {
            domain: ctx.domain,
            scale: ctx.scale,
            seed: ctx.seed,
            deltas_control: ctx.deltas_control,
            terminals,
        }
    }

    fn kernel(&self) -> &'d dyn SpatialKernel {
        self.domain.kernel
    }

    fn find_terminal(&self, reach_id: Id, near: Point) -> Option<&TerminalMouth> {
        self.terminals
            .iter()
            .find(|t| t.reach_id == reach_id)
            .or_else(|| {
                self.terminals.iter().min_by(|a, b| {
                    let da = (a.outlet_pt[0] - near[0]).hypot(a.outlet_pt[1] - near[1]);
                    let db = (b.outlet_pt[0] - near[0]).hypot(b.outlet_pt[1] - near[1]);
                    da.total_cmp(&db)
                })
            })
    }

    fn mouth_budget_km2(&self, t: &TerminalMouth) -> Result<f64, String> {
        let site = (self.domain.sample)(t.outlet_pt)?;
        let exposure = site.climate.marine_exposure.clamp(0., 1.);
        let scale_w = (t.width_m * (9.5 + 14. * self.deltas_control) * (1.15 - 0.35 * exposure))
            .max(t.width_m * 4.5);
        let from_width_km2 = PI * scale_w * scale_w * 1.4 / 1e6;
        let from_catchment_km2 = (0.008 + 0.018 * self.deltas_control) * t.catchment_km2.powf(0.92);
        Ok(from_width_km2.max(from_catchment_km2.min(t.catchment_km2 * 0.06)))
    }

    fn setting_for(&self, t: &TerminalMouth, constituent: bool) -> Result<MouthSetting, String> {
        let site = (self.domain.sample)(t.outlet_pt)?;
        let exposure = site.climate.marine_exposure.clamp(0., 1.);
        let gradient = (t.slope / 0.018).clamp(0., 1.);
        let discharge_score = (t.runoff_m3_s.ln_1p() / 7.5).clamp(0.05, 1.);
        let sediment_supply =
            ((0.25 + 0.95 * self.deltas_control) * discharge_score * (1.0 - 0.65 * gradient))
                .clamp(0., 1.);
        Ok(MouthSetting {
            sediment_supply,
            marine_exposure: exposure,
            gradient,
            constituent: if constituent { 1.0 } else { 0.0 },
        })
    }

    fn build_occurrence(
        &self,
        facts: &RiverMouthFormFacts,
        _id: Id,
        (at, anchor): (Point, CarrierAnchor),
        (half_len_m, half_wid_m, seaward_rad): (f64, f64, f64),
        (reach_id, river_width_m, river_depth_m): (Id, f64, f64),
    ) -> Occurrence<RiverMouthDomain> {
        let extent_m = 2. * half_wid_m;
        let localize_m = (2. * half_len_m).max(extent_m);
        let mut radii = Radii::of_extent(extent_m).with_localize(localize_m);
        if facts.decomposes {
            radii = radii.with_constituents(MOUTH_CONSTITUENT_SHARE * extent_m);
        }
        Occurrence {
            kind: facts.published_kind.into(),
            at,
            geometry: point(at),
            anchor,
            stretch: None,
            radii,
            salience: if facts.landmark {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            domain: RiverMouthDomain {
                reach_id,
                form: facts.entry.key,
                half_length_m: half_len_m,
                half_width_m: half_wid_m,
                seaward_rad,
                river_width_m,
                river_depth_m,
            },
        }
    }
}

impl Family for RiverMouths<'_, '_> {
    type Domain = RiverMouthDomain;
    type Ground = RiverMouthGround;
    const KEY: FamilyKey = FamilyKey::RiverMouths;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<RiverMouthDomain>>, String> {
        let mut out = Vec::new();
        for t in &self.terminals {
            let budget_km2 = self.mouth_budget_km2(t)?;
            if budget_km2 <= 0. {
                continue;
            }
            let (_, hw) = mouth_axes(budget_km2, 1.4);
            let support_r = hw * 0.75;
            let Some(support) = self.kernel().buffer(&point(t.outlet_pt), support_r)? else {
                continue;
            };
            if !intersects(geometry_bounds(&support), scale.frame) {
                continue;
            }
            // Concentrated coastal-mouth budget (`concentration = 0.88`) so the primary delta/estuary
            // takes the dominant share while allowing minor mouth-bar occurrences at fine scales.
            let support_area = self.kernel().area(&support)?.max(16.);
            let spacing_m = (0.12 * support_area.sqrt()).max(16.);
            out.push(DistributionSpec {
                id: Id::v5(t.reach_id, b"mouth-zone"),
                kind: MOUTH_ZONE_KIND.into(),
                distribution: Distribution::new(support, budget_km2 * 1.65, spacing_m)
                    .with_uncertainty(support_r * 1.85)
                    .with_character(0.88, 0.25),
                anchor: CarrierAnchor::Free,
                domain: RiverMouthDomain {
                    reach_id: t.reach_id,
                    form: RiverMouthForm::TidalEstuary,
                    half_length_m: hw * 1.4,
                    half_width_m: hw,
                    seaward_rad: t.seaward_rad,
                    river_width_m: t.width_m,
                    river_depth_m: t.depth_m,
                },
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<RiverMouthDomain>, magnitude: f64) -> Radii {
        let (hl, hw) = mouth_axes(magnitude, 1.5);
        Radii::of_extent(2. * hw).with_localize(2. * hl)
    }

    fn sites(&self, search: &Search<'_, RiverMouthDomain>) -> Result<Vec<Site>, String> {
        let host = search.established.or(search.distribution);
        let Some(host) = host else {
            return Ok(Vec::new());
        };
        if let Some(t) = self.find_terminal(host.domain.reach_id, search.at) {
            let dist = (t.outlet_pt[0] - search.at[0]).hypot(t.outlet_pt[1] - search.at[1]);
            if dist <= search.within_m * 1.5 + self.scale.resolve_m {
                return Ok(vec![Site {
                    point: t.outlet_pt,
                    anchor: CarrierAnchor::Free,
                    weight: 2.0,
                    bearing_rad: t.seaward_rad,
                }]);
            }
        }
        if self.domain.holds(search.at) {
            Ok(vec![Site {
                point: search.at,
                anchor: CarrierAnchor::Free,
                weight: 1.0,
                bearing_rad: host.domain.seaward_rad,
            }])
        } else {
            Ok(Vec::new())
        }
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<RiverMouthDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<RiverMouthDomain>, String> {
        let d = &distribution.domain;
        let setting = match self.find_terminal(d.reach_id, site.point) {
            Some(t) => self.setting_for(t, false)?,
            None => MouthSetting::typical(),
        };
        let facts = draw_weighed(&RIVER_MOUTH_FORMS, self.seed, "mouth.form", id, &setting)
            .unwrap_or(RiverMouthForm::TidalEstuary.item());
        let (half_len_m, half_wid_m) = mouth_axes(magnitude, facts.elongation);
        Ok(self.build_occurrence(
            facts,
            id,
            (site.point, CarrierAnchor::Free),
            (half_len_m, half_wid_m, site.bearing_rad),
            (d.reach_id, d.river_width_m, d.river_depth_m),
        ))
    }

    fn settle(&self, subject: &mut Subject<RiverMouthDomain>, site: &Site) -> Result<(), String> {
        subject.domain.seaward_rad = site.bearing_rad;
        if matches!(subject.geometry, Geometry::Point { .. }) {
            subject.geometry = point(site.point);
        }
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<RiverMouthDomain>,
    ) -> Result<Articulation<RiverMouthGround>, String> {
        let center = subject.locus_point();
        let d = &subject.domain;
        let facts = d.form.item();
        let edge = Edge::of_body(
            self.seed ^ 0xd317_a5e0,
            "river mouth",
            d.half_width_m,
            self.scale.grain_m(d.half_width_m),
        );
        let (sin, cos) = d.seaward_rad.sin_cos();
        let mut earthworks = Vec::new();

        let poly = if facts.is_delta {
            let shifted = [
                center[0] + cos * d.half_length_m * 0.32,
                center[1] + sin * d.half_length_m * 0.32,
            ];
            let reach = |dir: Point| fan_reach(dir, d.seaward_rad, d.half_length_m, d.half_width_m);
            let fan = halo(self.kernel(), shifted, &reach, &edge)?
                .and_then(|g| self.domain.clip(&g).ok().flatten());
            if let Some(ref g) = fan {
                let accretion_h = (d.river_depth_m * 0.8 + facts.accretion_m).clamp(1.5, 24.);
                earthworks.push((
                    Earthwork::ShoreAccretion,
                    EarthworkPiece {
                        axis: g.clone(),
                        radius_m: (0.45 * d.half_width_m).max(d.river_width_m * 1.5),
                        displacement_m: accretion_h,
                    },
                ));
            }
            fan
        } else {
            let axis = trace(&[
                [
                    center[0] - cos * d.half_length_m * 0.85,
                    center[1] - sin * d.half_length_m * 0.85,
                ],
                center,
                [
                    center[0] + cos * d.half_length_m * 0.65,
                    center[1] + sin * d.half_length_m * 0.65,
                ],
            ]);
            let funnel = corridor_by_share(
                self.kernel(),
                &axis,
                &|share| {
                    mix(
                        d.river_width_m.max(0.22 * d.half_width_m),
                        d.half_width_m,
                        share,
                    )
                },
                &edge,
            )?
            .and_then(|g| self.domain.clip(&g).ok().flatten());
            if let Some(ref g) = funnel {
                let scour_h = (d.river_depth_m + facts.scour_m).clamp(2., 28.);
                earthworks.push((
                    Earthwork::ShoreScour,
                    EarthworkPiece {
                        axis: g.clone(),
                        radius_m: (0.40 * d.half_width_m).max(d.river_width_m),
                        displacement_m: -scour_h,
                    },
                ));
            }
            funnel
        };

        let Some(geom) = poly else {
            return Ok(Articulation::default());
        };
        subject.geometry = geom.clone();
        let body = Some(Body::new(geom.clone(), d.half_width_m));
        let mut feature = HydroFeature::new(
            subject.place_id,
            "rivers",
            facts.published_kind,
            geom,
            d.reach_id,
        );
        feature
            .attributes
            .insert("mouthStyle".into(), json!(facts.id()));
        feature.subject = subject.to_meta();
        Ok(Articulation {
            body,
            ground: vec![RiverMouthGround {
                place_id: subject.place_id,
                feature,
                earthworks,
            }],
        })
    }

    fn decompose(
        &self,
        whole: &Subject<RiverMouthDomain>,
    ) -> Result<Vec<Occurrence<RiverMouthDomain>>, String> {
        let already_part = whole
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if !whole.domain.form.item().decomposes || already_part {
            return Ok(Vec::new());
        }
        let d = &whole.domain;
        let center = whole.locus_point();
        let hw = d.half_width_m;
        let hl = d.half_length_m;
        let roll = Chance::for_seed(self.seed, "mouth.lobes").about(&whole.place_id.to_bytes());
        let (sin, cos) = d.seaward_rad.sin_cos();
        let front_arc: Vec<Point> = (-3..=3)
            .map(|k| {
                let a = d.seaward_rad + (f64::from(k) / 3.) * 0.95;
                let r = (0.72 + 0.22 * roll.unit([f64::from(k + 3), 1.])) * hl.max(hw);
                [
                    center[0] + cos * 0.15 * hl + r * a.cos(),
                    center[1] + sin * 0.15 * hl + r * a.sin(),
                ]
            })
            .collect();
        let segs = vec![NetworkSegment {
            id: Id::v5(whole.place_id, b"mouth-front"),
            points: front_arc,
            weight: 1.0,
        }];
        let spacing_m = (0.95 * hw).max(24.);
        let organized = organize_on_network(
            &segs,
            &Occupied::new(),
            &NetworkOrganizeSpec {
                seed: self.seed ^ (whole.place_id.0 as u64),
                purpose: "river mouth lobes",
                sample_step_m: 0.35 * spacing_m,
                along_strike_spacing_m: spacing_m,
                cross_strike_spacing_m: 1.3 * spacing_m,
                junction_boost: 0.1,
                min_score: 0.30,
            },
            &|pt, _| Ok(if self.domain.holds(pt) { 0.85 } else { 0.0 }),
        )?;
        let part_facts = if d.form.item().is_delta {
            RiverMouthForm::DistributaryLobe.item()
        } else {
            RiverMouthForm::EstuaryArm.item()
        };
        let mut parts = Vec::new();
        for (n, site) in organized.sites.into_iter().enumerate() {
            let nr = roll.nth(30 + n as i32);
            let lobe_hw = (hw * nr.between([0., 0.], [0.28, 0.42])).max(10.);
            let lobe_hl = lobe_hw * part_facts.elongation;
            let (dx, dy) = (site.point[0] - center[0], site.point[1] - center[1]);
            parts.push(self.build_occurrence(
                part_facts,
                Id::v5(whole.place_id, &(n as u64).to_le_bytes()),
                (
                    site.point,
                    CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone: BodyZone::Rim,
                        azimuth_rad: dy.atan2(dx),
                        radial_share: dx.hypot(dy) / hw.max(1.),
                    },
                ),
                (lobe_hl, lobe_hw, dy.atan2(dx)),
                (d.reach_id, d.river_width_m * 0.45, d.river_depth_m * 0.65),
            ));
        }
        Ok(parts)
    }

    fn effects(&self, _: &Subject<RiverMouthDomain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<RiverMouthDomain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<RiverMouthDomain>) -> f64 {
        let part = subject
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if part {
            0.
        } else {
            subject.domain.ground_km2()
        }
    }
}

pub(super) struct ResolvedRiverMouths {
    pub set: SubjectSet<RiverMouthDomain>,
    pub ground: Vec<RiverMouthGround>,
}

pub(super) fn resolve_river_mouths(
    ctx: RiverMouthContext<'_, '_>,
) -> Result<ResolvedRiverMouths, String> {
    let family = RiverMouths::new(&ctx);
    let resolved = resolve(
        &family,
        ctx.domain.kernel,
        ctx.scale,
        ctx.parent,
        Vec::new(),
    )?;
    Ok(ResolvedRiverMouths {
        set: resolved.set,
        ground: resolved.ground,
    })
}

pub(super) fn published_mouth_features(
    domain: &Domain<'_>,
    set: &SubjectSet<RiverMouthDomain>,
    existing: &[HydroFeature],
) -> Result<Vec<HydroFeature>, String> {
    let by_id: std::collections::BTreeMap<Id, &HydroFeature> = existing
        .iter()
        .filter(|f| matches!(f.kind.as_str(), "delta" | "estuary"))
        .map(|f| (f.id, f))
        .collect();
    let mut out = Vec::new();
    for subj in set.all()? {
        if subj.is_distribution() {
            continue;
        }
        if let Some(&f) = by_id.get(&subj.place_id) {
            if let Some(mut clipped) = f.capture(domain)? {
                clipped.subject = subj.to_meta();
                out.push(clipped);
            }
            continue;
        }
        let Some(geom) = domain.clip(&subj.geometry)? else {
            continue;
        };
        let facts = subj.domain.form.item();
        let mut f = HydroFeature::new(
            subj.place_id,
            "rivers",
            facts.published_kind,
            geom,
            subj.domain.reach_id,
        );
        f.attributes.insert("mouthStyle".into(), json!(facts.id()));
        f.subject = subj.to_meta();
        out.push(f);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hydrology::{Detail, HydroClimate, Outlet, Site as HydroSite};
    use atlas_map::regions::rectangle;
    use atlas_publication::identity::Lineage;
    use atlas_spatial::geometry::NativeGeos;

    const BOUNDS: Bounds = Bounds(0., 0., 24_000., 24_000.);
    /// A lowland coast facing south, its sea as exposed as `exposure`.
    fn lowland_coast(k: &NativeGeos, spacing: f64, exposure: f64) -> Domain<'_> {
        let bounds = BOUNDS;
        Domain {
            kernel: k,
            bounds,
            outline: rectangle(bounds),
            spacing,
            adaptive: 1,
            scale: crate::scale::ScaleContext::from_lengths(bounds, spacing, 1, false, true),
            lineage: Lineage::of_world(29),
            detail: Detail::Region,
            wrap: None,
            protected: vec![],
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            presences: Default::default(),
            sample: Box::new(move |p| {
                let coast = p[1] - 8_000.;
                Ok(HydroSite {
                    height: if coast >= 0. {
                        2. + coast * 0.001
                    } else {
                        -12.
                    },
                    coast,
                    climate: HydroClimate {
                        temperature_c: 14.,
                        rainfall_mm_year: 1_100.,
                        marine_exposure: exposure,
                        ..Default::default()
                    },
                    ..Default::default()
                })
            }),
        }
    }
    fn great_trunk() -> Reach {
        let reach_id = Id::from_name("great-trunk");
        Reach {
            id: reach_id,
            pinned: false,
            downstream: None,
            outlet: Outlet {
                id: Id::v5(reach_id, b"outlet"),
                kind: OutletKind::Ocean,
                position: [12_000., 8_000.],
            },
            geometry: trace(&[[12_000., 22_000.], [12_000., 8_000.]]),
            contributing_area_m2: 18_000. * 1e6,
            runoff_m3_s: 320.,
            perennial: true,
            width_m: 140.,
            depth_m: 4.5,
            stages_m: [18., 0.],
            slope: 0.0008,
            metric: false,
        }
    }

    /// A river that crosses the map and reaches the sea beyond it has no mouth where the map cuts
    /// it, however near the coast that is.
    #[test]
    fn a_river_has_no_mouth_where_the_map_cuts_it() {
        let k = NativeGeos::new(0.01).unwrap();
        let coast = lowland_coast(&k, 120., 0.9);
        let mut crossing = great_trunk();
        crossing.geometry = trace(&[[12_000., 9_000.], [0., 8_050.]]);
        crossing.outlet.position = [-450_000., 8_000.];
        let mouths = resolve_river_mouths(RiverMouthContext {
            domain: &coast,
            scale: coast.scale,
            seed: 61,
            deltas_control: 0.1,
            reaches: &[crossing],
            parent: None,
        })
        .unwrap();
        assert!(mouths.set.all().unwrap().is_empty());
        assert!(mouths.ground.is_empty());
    }

    /// An estuary is a funnel as long and wide as its river opens it, not the sea about it.
    #[test]
    fn an_estuary_keeps_to_its_own_length_and_width() {
        let k = NativeGeos::new(0.01).unwrap();
        let mut drawn = 0;
        for seed in 60..68 {
            let coast = lowland_coast(&k, 120., 0.9);
            let mouths = resolve_river_mouths(RiverMouthContext {
                domain: &coast,
                scale: coast.scale,
                seed,
                deltas_control: 0.1,
                reaches: &[great_trunk()],
                parent: None,
            })
            .unwrap();
            for s in mouths.set.all().unwrap() {
                let d = &s.domain;
                if s.kind != "estuary" || matches!(s.geometry, Geometry::Point { .. }) {
                    continue;
                }
                let funnel_m2 = 4. * d.half_length_m * d.half_width_m;
                let area_m2 = k.area(&s.geometry).unwrap();
                assert!(
                    (0.25..1.6).contains(&(area_m2 / funnel_m2)),
                    "estuary {:.0} by {:.0} m covers {:.1} km2",
                    2. * d.half_length_m,
                    2. * d.half_width_m,
                    area_m2 / 1e6
                );
                drawn += 1;
            }
        }
        assert!(drawn > 0, "an exposed river mouth opens as an estuary");
    }

    #[test]
    fn terminal_reaches_articulate_deltas_and_estuaries_and_decompose_lobes() {
        let k = NativeGeos::new(0.01).unwrap();
        let bounds = BOUNDS;
        let make_domain = |spacing, exposure| lowland_coast(&k, spacing, exposure);
        let reach = great_trunk();

        let coarse_dom = make_domain(450., 0.12);
        let parent = resolve_river_mouths(RiverMouthContext {
            domain: &coarse_dom,
            scale: ScaleContext::from_lengths(bounds, 450., 1, false, true),
            seed: 67,
            deltas_control: 0.75,
            reaches: std::slice::from_ref(&reach),
            parent: None,
        })
        .unwrap();
        let deltas: Vec<_> = parent
            .set
            .all()
            .unwrap()
            .into_iter()
            .filter(|s| s.kind == "delta")
            .collect();
        assert!(
            !deltas.is_empty(),
            "sheltered sediment-rich river mouth must localize a delta"
        );
        assert!(
            parent.ground.iter().any(|g| {
                matches!(
                    g.feature.geometry,
                    Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
                ) && g
                    .earthworks
                    .iter()
                    .any(|(kind, _)| *kind == Earthwork::ShoreAccretion)
            }),
            "articulated delta must build a polygon fan and ShoreAccretion earthwork"
        );

        let fine_dom = make_domain(40., 0.12);
        let child = resolve_river_mouths(RiverMouthContext {
            domain: &fine_dom,
            scale: ScaleContext::from_lengths(bounds, 40., 1, false, true),
            seed: 67,
            deltas_control: 0.75,
            reaches: std::slice::from_ref(&reach),
            parent: Some(&parent.set),
        })
        .unwrap();
        let lobes: Vec<_> = child
            .set
            .all()
            .unwrap()
            .into_iter()
            .filter(|s| {
                s.relations
                    .iter()
                    .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
            })
            .collect();
        assert!(
            !lobes.is_empty(),
            "finer scale must decompose delta fan into PartOf distributary lobes"
        );
    }
}
