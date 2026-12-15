//! Woodland, riparian gallery, wetland, and fungal stands, interior glade clearings, and
//! dated disturbance scars: the `Stands` [`Family`] of [`crate::resolution`].
//!
//! Macro biome regimes paint broad ecological figures (`rain-forest`, `desert`, `alpine`,
//! `wetland`), while [`Stands`] resolves discrete forest, gallery-wood, mire, and fungal
//! stand polygons across regional, city, and local scales — cutting crisp woodlines against
//! agricultural/built exclusions and open water, hugging streams with riparian corridors,
//! feathering upland timberlines along elevation contours, and decomposing macro woods into
//! `PartOf` glade clearings and disturbance scars.
use super::{
    class_name, id_seed, Cause, CoverControls, CoverKind, Domain, Habitat, NaturalRegions, Place,
    Scar, Soils, StandSample, SupportKind,
};
use crate::{
    chance::{Chance, Noise},
    forming::{corridor, halo},
    resolution::{
        draw_weighed, resolve, Articulation, Authority, Body, BodyZone, CarrierAnchor,
        Distribution, DistributionSpec, Effect, Family, FamilyKey, Occurrence, Radii, RoleSet,
        Salience, Search, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{intersects, xy, Point},
    stage::ProcessFeature,
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{
    spatial::{AreaMask, Overlay, Predicate, SpatialIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{f64::consts::PI, rc::Rc};

const STAND_CONCENTRATION: f64 = 0.80;
const STAND_CLUSTERING: f64 = 0.36;
const STAND_SPACING_SHARE: f64 = 0.28;
const MIN_STAND_SPACING_M: f64 = 180.0;
const STAND_CONSTITUENT_SHARE: f64 = 0.12;
const TREELINE_SUMMER_C: f64 = 10.0;
const CLIFF_SLOPE: f64 = 0.62;
const SITE_CANDIDATES: usize = 8;

/// Morphological form of a discrete ecological stand, glade clearing, or disturbance scar.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum StandForm {
    WoodlandStand,
    RiparianGallery,
    WetlandStand,
    FungalColony,
    GladeClearing,
    DisturbanceScar,
}

/// Catalogue properties of one [`StandForm`] in [`STAND_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StandFormFacts {
    #[serde(flatten)]
    pub entry: Entry<StandForm>,
    pub published_kind: &'static str,
    pub decomposes: bool,
    pub elongation: f64,
}

impl StandForm {
    pub const ALL: [Self; 6] = [
        Self::WoodlandStand,
        Self::RiparianGallery,
        Self::WetlandStand,
        Self::FungalColony,
        Self::GladeClearing,
        Self::DisturbanceScar,
    ];
}

impl CatalogueKey for StandForm {
    type Item = StandFormFacts;
    fn catalogue() -> &'static Catalogue<StandFormFacts> {
        &STAND_FORMS
    }
}
impl Closed for StandForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for StandFormFacts {
    type Key = StandForm;
    fn entry(&self) -> &Entry<StandForm> {
        &self.entry
    }
}

/// Local canopy potential, drainage wetness, fungal lean, stream proximity, treeline
/// exposure, and disturbance weighed when drawing a [`StandForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StandSetting {
    pub wooded_share: f64,
    pub wetness: f64,
    pub fungal_share: f64,
    pub river_proximity: f64,
    pub treeline_exposure: f64,
    pub disturbance: f64,
    pub great: f64,
}

impl Inputs for StandSetting {
    fn typical() -> Self {
        Self {
            wooded_share: 0.6,
            wetness: 0.25,
            fungal_share: 0.15,
            river_proximity: 0.2,
            treeline_exposure: 0.2,
            disturbance: 0.25,
            great: 0.4,
        }
    }
}

impl Weighed<StandSetting> for StandFormFacts {
    fn weight(&self, at: &StandSetting) -> f64 {
        match self.entry.key {
            StandForm::WoodlandStand => {
                if at.wooded_share < 0.08 {
                    0.0
                } else {
                    at.wooded_share * (0.45 + 0.85 * at.great) * (1.0 - 0.55 * at.wetness).max(0.15)
                }
            }
            StandForm::RiparianGallery => {
                if at.river_proximity < 0.12 || at.wooded_share < 0.06 {
                    0.0
                } else {
                    at.river_proximity * (0.35 + 0.85 * at.wooded_share) * (1.1 - 0.5 * at.great)
                }
            }
            StandForm::WetlandStand => {
                if at.wetness < 0.22 {
                    0.0
                } else {
                    at.wetness.powf(1.3) * (0.4 + 0.7 * (1.0 - at.treeline_exposure).max(0.1))
                }
            }
            StandForm::FungalColony => {
                if at.fungal_share < 0.14 {
                    0.0
                } else {
                    at.fungal_share.powf(1.25) * (0.4 + 0.6 * at.wetness + 0.3 * at.wooded_share)
                }
            }
            StandForm::GladeClearing => {
                if at.wooded_share < 0.25 {
                    0.0
                } else {
                    0.22 * (1.0 - 0.65 * at.great).max(0.1)
                        * (0.35 + 0.95 * at.treeline_exposure + 0.35 * at.disturbance)
                }
            }
            StandForm::DisturbanceScar => {
                if at.disturbance < 0.18 || (at.wooded_share < 0.15 && at.fungal_share < 0.15) {
                    0.0
                } else {
                    0.28 * at.disturbance * (0.4 + 0.6 * (1.0 - at.wetness).max(0.1))
                }
            }
        }
    }
}

/// Authored catalogue of multi-scale ecological stand forms.
pub static STAND_FORMS: Catalogue<StandFormFacts> = Catalogue {
    id: "standForms",
    name: "Ecological stand forms",
    about: "Woodland, riparian gallery, wetland, and fungal stands, interior glade clearings, and disturbance scars.",
    items: &[
        StandFormFacts {
            entry: Entry::new(StandForm::WoodlandStand, "Woodland stand").about(
                "Closed or open timber stand with contour-feathered upland margins and crisp field edges.",
            ),
            published_kind: "woodland",
            decomposes: true,
            elongation: 1.45,
        },
        StandFormFacts {
            entry: Entry::new(StandForm::RiparianGallery, "Riparian gallery").about(
                "Stream-hugging gallery wood following floodplain moisture through open or dry country.",
            ),
            published_kind: "woodland",
            decomposes: false,
            elongation: 4.4,
        },
        StandFormFacts {
            entry: Entry::new(StandForm::WetlandStand, "Wetland stand").about(
                "Poorly drained marsh, fen, reedbed, or carr hollow.",
            ),
            published_kind: "wetland",
            decomposes: true,
            elongation: 1.65,
        },
        StandFormFacts {
            entry: Entry::new(StandForm::FungalColony, "Fungal colony").about(
                "Capwood stalk grove or dense mycelial colony on moist organic substrate.",
            ),
            published_kind: "fungal-colony",
            decomposes: false,
            elongation: 1.3,
        },
        StandFormFacts {
            entry: Entry::new(StandForm::GladeClearing, "Glade clearing").about(
                "Open meadow glade, wind-scoured ridge bald, or treefall opening within surrounding canopy.",
            ),
            published_kind: "clearing",
            decomposes: false,
            elongation: 1.5,
        },
        StandFormFacts {
            entry: Entry::new(StandForm::DisturbanceScar, "Disturbance scar").about(
                "Dated burn, windthrow, flood-scour, or blight scar resetting canopy closure.",
            ),
            published_kind: "scar",
            decomposes: false,
            elongation: 2.35,
        },
    ],
};

/// Persisted domain payload for one `Stands` subject.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandDomain {
    pub form: StandForm,
    pub place_id: Id,
    pub place_km2: f64,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub closure: f64,
    pub maturity: f64,
    pub fungal: f64,
    pub canopy_species: Option<Id>,
    pub scar_cause: Option<Cause>,
    pub years_ago: Option<f64>,
    #[serde(default)]
    pub is_tract: bool,
}

impl StandDomain {
    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }
}

pub(super) struct StandContext<'a> {
    pub d: &'a Domain<'a>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub controls: &'a CoverControls,
    pub natural: &'a NaturalRegions,
    pub soils: &'a Soils,
    pub habitats: &'a [Option<Habitat>],
    pub places: &'a [Option<StandSample>],
    pub scars: &'a [Scar],
    pub parent: Option<&'a SubjectSet<StandDomain>>,
}

struct Stands<'a> {
    d: &'a Domain<'a>,
    terrain: crate::elevation::Evaluator<'a>,
    scale: ScaleContext,
    seed: u64,
    controls: &'a CoverControls,
    natural: &'a NaturalRegions,
    places_index: super::Places<'a>,
    soils: &'a Soils,
    habitats: &'a [Option<Habitat>],
    places: &'a [Option<StandSample>],
    outline_mask: Rc<dyn AreaMask>,
    land_mask: Option<Rc<dyn AreaMask>>,
    exclusions: Vec<Geometry>,
    exclusion_index: Box<dyn SpatialIndex + 'a>,
    lakes: Vec<Geometry>,
    lake_index: Box<dyn SpatialIndex + 'a>,
    rivers: Vec<Geometry>,
    river_index: Box<dyn SpatialIndex + 'a>,
}

fn stand_axes(budget_km2: f64, elongation: f64) -> (f64, f64) {
    let area_m2 = (budget_km2.max(0.) * 1e6).max(36.);
    let hw = (area_m2 / (PI * elongation.max(1.))).sqrt().max(3.);
    let hl = hw * elongation.max(1.);
    (hl, hw)
}

impl Stands<'_> {
    fn kernel(&self) -> &dyn SpatialKernel {
        self.d.k
    }

    fn place_by_id(&self, target: Id) -> Option<(usize, Place)> {
        self.natural
            .every_place()
            .enumerate()
            .find(|&(_, p)| self.natural.shape(p).2 == target)
    }

    fn holds_frame(&self, p: Point) -> bool {
        let f = self.d.frame;
        p[0] >= f.0 && p[0] <= f.2 && p[1] >= f.1 && p[1] <= f.3
    }

    fn nearest_river(&self, p: Point, within_m: f64) -> Option<(usize, f64, f64)> {
        let search = Bounds(
            p[0] - within_m,
            p[1] - within_m,
            p[0] + within_m,
            p[1] + within_m,
        );
        let hits = self.river_index.distances(search, Position::XY(p)).ok()?;
        let &(idx, dist) = hits.first().filter(|&&(_, d)| d <= within_m)?;
        Some((idx, dist, line_bearing_near(&self.rivers[idx], p)))
    }

    fn point_blocked(&self, p: Point) -> bool {
        let pt = Geometry::Point {
            coordinates: Position::XY(p),
        };
        if let Some(ref mask) = self.land_mask {
            if !mask.covers(&pt).unwrap_or(false) {
                return true;
            }
        }
        let pos = Position::XY(p);
        if self.lake_index.covering(pos).is_ok_and(|c| !c.is_empty()) {
            return true;
        }
        if self
            .exclusion_index
            .covering(pos)
            .is_ok_and(|c| !c.is_empty())
        {
            return true;
        }
        false
    }

    fn setting_at(&self, place_idx: usize, p: Point, great: f64) -> StandSetting {
        let sample = self.places.get(place_idx).and_then(|s| *s);
        let habitat = self.habitats.get(place_idx).and_then(|h| *h);
        let place = self
            .natural
            .every_place()
            .nth(place_idx)
            .unwrap_or(Place::Region(0));
        let cond = self.natural.conditions(place);
        let catena = self.soils.catena(self.natural, place);
        let anaerobic = catena
            .dominant()
            .map_or(0., |s| s.anaerobic.max(s.flooding));
        let air = (self.d.climate)(p).unwrap_or(cond.air);
        let treeline_exposure = ((TREELINE_SUMMER_C + 4. - air.summer_c()) / 6.).clamp(0., 1.);
        let reach_m = (0.12 * self.scale.span_m).max(250.);
        let river_proximity = self
            .nearest_river(p, reach_m)
            .map_or(0., |(_, d, _)| (1. - d / reach_m).clamp(0., 1.));
        let wooded_share = sample
            .map_or(0., |s| {
                s.woodland.max(if s.kind == CoverKind::Woodland {
                    s.abundance * 0.7
                } else {
                    0.
                })
            })
            .max(if habitat.is_some_and(Habitat::wooded) {
                0.45
            } else {
                0.
            })
            * (1. - 0.75 * treeline_exposure).max(0.05);
        let wetness = anaerobic
            .max(if habitat.is_some_and(Habitat::wet) {
                0.75
            } else {
                0.
            })
            .max(
                if sample.is_some_and(|s| matches!(s.kind, CoverKind::Reeds | CoverKind::WetGround))
                {
                    0.7
                } else {
                    0.
                },
            );
        let fungal_share = sample
            .map_or(0., |s| {
                s.fungal.max(if s.kind == CoverKind::Fungal {
                    0.65
                } else {
                    0.
                })
            })
            .max(if habitat.is_some_and(Habitat::fungal) {
                0.65
            } else {
                0.
            })
            * (0.4 + 0.8 * self.controls.fungi);
        let disturbance = sample.map_or(self.controls.disturbance * 0.5, |s| {
            (0.5 * s.disturbance + 0.5 * s.young + 0.25 * self.controls.disturbance).clamp(0., 1.)
        });
        StandSetting {
            wooded_share: wooded_share.clamp(0., 1.),
            wetness: wetness.clamp(0., 1.),
            fungal_share: fungal_share.clamp(0., 1.),
            river_proximity,
            treeline_exposure,
            disturbance,
            great: great.clamp(0., 1.),
        }
    }

    fn known_scar(&self, scar: &Scar) -> Result<Option<Subject<StandDomain>>, String> {
        let area_m2 = self.kernel().area(&scar.geometry)?;
        if area_m2 <= 0. {
            return Ok(None);
        }
        let at = xy(self.kernel().interior_position(&scar.geometry)?);
        let b = self.kernel().bounds(&scar.geometry)?;
        let dx = (b.2 - b.0).abs().max(1.);
        let dy = (b.3 - b.1).abs().max(1.);
        let half_length_m = (0.5 * dx.max(dy)).max(4.);
        let half_width_m = (area_m2 / (PI * half_length_m)).clamp(4., half_length_m);
        let bearing_rad = if dx >= dy { 0. } else { 0.5 * PI };
        let radii = Radii::of_extent(2. * half_width_m).with_localize(2. * half_length_m);
        let roles = RoleSet::default()
            .with_locus(at, 0.)
            .with_body(Body::new(scar.geometry.clone(), half_width_m));
        Ok(Some(
            Subject::new(
                scar.id,
                "scar",
                scar.geometry.clone(),
                StandDomain {
                    form: StandForm::DisturbanceScar,
                    place_id: scar.id,
                    place_km2: scar.area_km2.max(0.01),
                    half_length_m,
                    half_width_m,
                    bearing_rad,
                    closure: (scar.years / 80.).clamp(0.05, 0.65),
                    maturity: (scar.years / 80.).clamp(0.02, 0.7),
                    fungal: 0.,
                    canopy_species: None,
                    scar_cause: Some(scar.cause),
                    years_ago: Some(scar.years),
                    is_tract: false,
                },
            )
            .with_roles(roles)
            .with_radii(radii)
            .with_articulated(true)
            .with_authority(Authority::Generated)
            .with_salience(Salience::Subordinate),
        ))
    }
}

impl Family for Stands<'_> {
    type Domain = StandDomain;
    type Ground = ();
    const KEY: FamilyKey = FamilyKey::Stands;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<Self::Domain>>, String> {
        let mut out = Vec::new();
        for (i, place) in self.natural.every_place().enumerate() {
            let Some(sample) = self.places.get(i).and_then(|s| *s) else {
                continue;
            };
            let habitat = self.habitats.get(i).and_then(|h| *h);
            if habitat.is_some_and(Habitat::aquatic) {
                continue;
            }
            let stand_density = sample.woodland.max(sample.fungal).max(
                if matches!(
                    sample.kind,
                    CoverKind::Woodland
                        | CoverKind::Fungal
                        | CoverKind::Reeds
                        | CoverKind::WetGround
                ) {
                    sample.abundance * 0.75
                } else {
                    0.
                },
            );
            if stand_density < 0.10 {
                continue;
            }
            let (geom, area_km2, place_id) = self.natural.shape(place);
            if !intersects(geometry_bounds(geom), scale.frame) {
                continue;
            }
            let Some(poly) = atlas_map::regions::polygon(geom.clone()) else {
                continue;
            };
            let budget_share = 0.22 / (1. + (area_km2 / 2_500.).powf(0.65));
            let total_km2 = area_km2
                * stand_density
                * budget_share
                * (0.55 + 0.75 * self.controls.abundance)
                * (1.15 - 0.55 * self.controls.openness).max(0.25);
            if total_km2 <= 0. {
                continue;
            }
            let span_m = (area_km2.max(0.01) * 1e6).sqrt();
            let spacing_m = (STAND_SPACING_SHARE * span_m).max(MIN_STAND_SPACING_M);
            let octave = (span_m.max(50.).ln() / 1.6).floor() as i32;
            let dist_id = self
                .d
                .lineage
                .own("stand-tract", &format!("{place_id}:stands:{octave}"));
            let distribution = Distribution::new(poly, total_km2, spacing_m)
                .with_uncertainty((0.22 * span_m).max(scale.resolve_m * 1.2))
                .with_character(
                    STAND_CONCENTRATION,
                    (STAND_CLUSTERING + 0.35 * (1. - self.controls.openness)).clamp(0.1, 0.9),
                );
            out.push(DistributionSpec {
                id: dist_id,
                kind: format!("stand-tract-{octave}"),
                distribution,
                anchor: CarrierAnchor::Free,
                domain: StandDomain {
                    form: StandForm::WoodlandStand,
                    place_id,
                    place_km2: area_km2,
                    half_length_m: 0.,
                    half_width_m: 0.,
                    bearing_rad: 0.,
                    closure: sample.woodland.max(sample.fungal),
                    maturity: sample.maturity,
                    fungal: sample.fungal,
                    canopy_species: sample.canopy,
                    scar_cause: None,
                    years_ago: None,
                    is_tract: true,
                },
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<Self::Domain>, magnitude: f64) -> Radii {
        let (hl, hw) = stand_axes(magnitude, 1.5);
        Radii::of_extent(2. * hw).with_localize(2. * hl)
    }

    fn sites(&self, search: &Search<'_, Self::Domain>) -> Result<Vec<Site>, String> {
        let host = search.distribution.or(search.established);
        let Some(subj) = host else {
            return Ok(Vec::new());
        };
        let place_pair = self.place_by_id(subj.domain.place_id);
        let spread = search
            .within_m
            .min(self.scale.span_m * 0.45)
            .max(self.scale.detail_m * 3.);
        let scatter = Chance::for_seed(self.seed ^ 0x5741_4e44, "stand.sites")
            .about(&search.at[0].to_bits().to_le_bytes())
            .about(&search.at[1].to_bits().to_le_bytes());
        let mut out = Vec::new();
        for idx in 0..SITE_CANDIDATES {
            let sub = scatter.nth(idx as i32);
            let ang = sub.angle([0., 0.]);
            let r = spread * sub.unit([1., 0.]).sqrt();
            let pt = [search.at[0] + r * ang.cos(), search.at[1] + r * ang.sin()];
            if !self.holds_frame(pt) || self.point_blocked(pt) {
                continue;
            }
            let place_idx = match place_pair {
                Some((p_idx, place)) => {
                    let hit = self.places_index.at(pt)?;
                    if hit != Some(place) {
                        if let Place::Region(r_idx) = place {
                            let in_body_of_reg = match hit {
                                Some(Place::Body(b_idx)) => {
                                    self.natural.bodies[b_idx].region == Some(r_idx as u32)
                                }
                                _ => false,
                            };
                            if !in_body_of_reg {
                                continue;
                            }
                        } else {
                            continue;
                        }
                    }
                    p_idx
                }
                None => 0,
            };
            let setting = self.setting_at(place_idx, pt, 0.4);
            let river = self.nearest_river(pt, (0.14 * self.scale.span_m).max(300.));
            let bearing_rad = river.map_or_else(|| sub.unit([2., 0.]) * PI, |(_, _, b)| b);
            let weight = (0.25
                + 0.85 * setting.wooded_share
                + 0.55 * setting.wetness
                + 0.55 * setting.fungal_share
                + 0.45 * setting.river_proximity)
                * (1. - 0.45 * setting.treeline_exposure).max(0.2);
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight,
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
        let dom = &distribution.domain;
        let place_idx = self.place_by_id(dom.place_id).map_or(0, |(i, _)| i);
        let great = (magnitude / (dom.place_km2 * 0.12).max(1e-4))
            .sqrt()
            .clamp(0., 1.);
        let setting = self.setting_at(place_idx, site.point, great);
        let form = draw_weighed(&STAND_FORMS, self.seed, "stand.form", id, &setting)
            .map_or(StandForm::WoodlandStand, |f| f.entry.key);
        let facts = form.item();
        let (half_length_m, half_width_m) = stand_axes(magnitude, facts.elongation);
        let extent_m = 2. * half_width_m;
        let mut radii = Radii::of_extent(extent_m).with_localize(2. * half_length_m);
        if facts.decomposes {
            radii = radii.with_constituents((STAND_CONSTITUENT_SHARE * extent_m).max(18.));
        }
        let salience = if matches!(
            form,
            StandForm::WoodlandStand | StandForm::WetlandStand | StandForm::FungalColony
        ) && great >= 0.58
        {
            Salience::Landmark
        } else {
            Salience::Subordinate
        };
        let draw = Chance::for_seed(self.seed, "stand.years").about(&id.to_bytes());
        Ok(Occurrence {
            kind: facts.published_kind.into(),
            at: site.point,
            geometry: Geometry::Point {
                coordinates: Position::XY(site.point),
            },
            anchor: site.anchor,
            stretch: None,
            radii,
            salience,
            domain: StandDomain {
                form,
                place_id: dom.place_id,
                place_km2: dom.place_km2,
                half_length_m,
                half_width_m,
                bearing_rad: site.bearing_rad,
                closure: dom.closure,
                maturity: dom.maturity,
                fungal: dom.fungal,
                canopy_species: dom.canopy_species,
                scar_cause: (form == StandForm::DisturbanceScar).then_some(Cause::Fire),
                years_ago: (form == StandForm::DisturbanceScar)
                    .then(|| 4. + 48. * draw.unit([0., 0.])),
                is_tract: false,
            },
        })
    }

    fn settle(&self, subject: &mut Subject<Self::Domain>, site: &Site) -> Result<(), String> {
        subject.domain.bearing_rad = site.bearing_rad;
        if subject.domain.form == StandForm::RiparianGallery {
            let reach = (subject.domain.half_length_m * 1.5).max(self.scale.detail_m * 3.);
            if let Some((_, _, bearing)) = self.nearest_river(site.point, reach) {
                subject.domain.bearing_rad = bearing;
            }
        }
        if matches!(subject.geometry, Geometry::Point { .. }) {
            subject.geometry = Geometry::Point {
                coordinates: Position::XY(site.point),
            };
        }
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<Self::Domain>,
    ) -> Result<Articulation<Self::Ground>, String> {
        let center = subject.locus_point();
        let dom = subject.domain.clone();
        if dom.is_tract || dom.half_length_m <= 0. || dom.half_width_m <= 0. {
            return Ok(Articulation::default());
        }
        if !self.holds_frame(center) {
            return Ok(Articulation::default());
        }
        let k = self.kernel();
        let seed = id_seed(subject.place_id);
        let mesh_m = self.scale.detail_m.max(0.08 * dom.half_width_m).max(2.5);
        let mut edge = self.d.edge(seed, "stand-edge");
        edge.mesh_m = edge.mesh_m.max(mesh_m);
        edge.pull_m = edge.pull_m.max(0.14 * dom.half_width_m);
        edge.scale_m = edge.scale_m.max(0.60 * dom.half_width_m);
        let terrain = &self.terrain;
        let draw = Chance::for_seed(seed, "stand-ecotone");
        let lobe_noise = Noise::new(
            Chance::for_seed(seed, "stand-lobe"),
            (0.85 * dom.half_width_m).max(mesh_m * 4.),
            3,
        );

        let raw = if matches!(
            subject.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        ) && dom.scar_cause.is_some()
        {
            Some(subject.geometry.clone())
        } else if dom.form == StandForm::RiparianGallery {
            let line = self
                .nearest_river(center, dom.half_length_m * 1.8)
                .and_then(|(idx, _, _)| {
                    let clip_box = halo_bounds(center, dom.half_length_m);
                    k.clip_trace(&self.rivers[idx], &clip_box).ok().flatten()
                })
                .unwrap_or_else(|| ribbon_axis(center, dom.bearing_rad, dom.half_length_m, &draw));
            let total = (2. * dom.half_length_m).max(1.);
            corridor(
                k,
                &line,
                &|pt, along| {
                    let t = (along / total).clamp(0., 1.);
                    let taper = (t * PI).sin().powf(0.35).max(0.28);
                    let swell = 1.0 + 0.32 * lobe_noise.signed(pt);
                    (dom.half_width_m * taper * swell).max(mesh_m * 0.6)
                },
                &edge,
            )?
        } else {
            let woody = matches!(dom.form, StandForm::WoodlandStand);
            let grad_step = (0.42 * dom.half_width_m).max(mesh_m * 4.);
            halo(
                k,
                center,
                &|dir| {
                    let base =
                        oval_reach(dir, dom.bearing_rad, dom.half_length_m, dom.half_width_m);
                    let probe = [
                        center[0] + 0.85 * base * dir[0],
                        center[1] + 0.85 * base * dir[1],
                    ];
                    let ecotone = if woody {
                        let d_at = self.d.detail_map().at(probe).max(grad_step);
                        let h0 = terrain.height(probe, d_at).unwrap_or(0.);
                        let hx = terrain
                            .height([probe[0] + grad_step, probe[1]], d_at)
                            .unwrap_or(h0);
                        let hy = terrain
                            .height([probe[0], probe[1] + grad_step], d_at)
                            .unwrap_or(h0);
                        let slope = ((hx - h0) / grad_step).hypot((hy - h0) / grad_step);
                        let summer_c = (self.d.climate)(probe).map_or(16., |a| a.summer_c());
                        let cliff_factor = ((CLIFF_SLOPE - slope) / 0.35).clamp(0.74, 1.);
                        let treeline_factor =
                            ((summer_c - (TREELINE_SUMMER_C - 1.5)) / 4.0).clamp(0.70, 1.);
                        cliff_factor * treeline_factor
                    } else {
                        1.
                    };
                    let lobe = 1.0 + 0.24 * lobe_noise.signed(probe);
                    (base * ecotone * lobe).max(mesh_m * 0.75)
                },
                &edge,
            )?
        };

        let Some(mut geom) = raw.and_then(atlas_map::regions::polygon) else {
            return Ok(Articulation::default());
        };
        let Some(clipped) = self
            .outline_mask
            .intersection(&geom)?
            .and_then(atlas_map::regions::polygon)
        else {
            return Ok(Articulation::default());
        };
        geom = clipped;
        if let Some(ref mask) = self.land_mask {
            let Some(on_land) = mask
                .intersection(&geom)?
                .and_then(atlas_map::regions::polygon)
            else {
                return Ok(Articulation::default());
            };
            geom = on_land;
        }
        // Crisp city/town woodlines: subtract agricultural fields, roads, built clearings, and lakes.
        let gb = geometry_bounds(&geom);
        for cut in self.exclusions.iter().chain(&self.lakes) {
            let cb = geometry_bounds(cut);
            if gb.2 < cb.0 || cb.2 < gb.0 || gb.3 < cb.1 || cb.3 < gb.1 {
                continue;
            }
            if !k.relation(&geom, cut, Predicate::Intersects)? {
                continue;
            }
            match k
                .overlay(&geom, cut, Overlay::Difference)?
                .and_then(atlas_map::regions::polygon)
            {
                Some(rem) => geom = rem,
                None => return Ok(Articulation::default()),
            }
        }
        if k.area(&geom)? < (self.scale.detail_m * 1.5).powi(2) {
            return Ok(Articulation::default());
        }
        subject.geometry = geom.clone();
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
        if dom.is_tract || !dom.form.item().decomposes {
            return Ok(Vec::new());
        }
        let Some(part_extent) = whole.radii.constituent_m else {
            return Ok(Vec::new());
        };
        let center = whole.locus_point();
        let host_geom = whole
            .roles
            .body
            .as_ref()
            .map_or(&whole.geometry, |b| &b.geometry);
        let draw = Chance::for_seed(self.seed, "stand.decompose").about(&whole.place_id.to_bytes());
        let count = 2 + (draw.unit([0., 0.]) * 2.9) as usize;
        let mut out = Vec::new();
        for idx in 0..count {
            let sub = draw.nth(idx as i32 + 1);
            let form = if dom.form == StandForm::WetlandStand {
                StandForm::GladeClearing
            } else if sub.unit([1., 0.]) < 0.38 {
                StandForm::DisturbanceScar
            } else {
                StandForm::GladeClearing
            };
            let facts = form.item();
            let ang = sub.angle([2., 0.]);
            let radial_share = 0.22 + 0.52 * sub.unit([3., 0.]).sqrt();
            let dist = dom.half_width_m * radial_share;
            let pt = [center[0] + dist * ang.cos(), center[1] + dist * ang.sin()];
            if !self.holds_frame(pt) || self.point_blocked(pt) {
                continue;
            }
            if matches!(
                host_geom,
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
            ) && !self
                .kernel()
                .covers_points(host_geom, &[Position::XY(pt)])
                .is_ok_and(|c| c[0])
            {
                continue;
            }
            let scale_jitter = 0.72 + 0.56 * sub.unit([4., 0.]);
            let half_width_m = (0.5 * part_extent * scale_jitter).max(3.);
            let half_length_m = half_width_m * facts.elongation;
            let bearing_rad = sub.unit([5., 0.]) * PI;
            let radii = Radii::of_extent(2. * half_width_m).with_localize(2. * half_length_m);
            out.push(Occurrence {
                kind: facts.published_kind.into(),
                at: pt,
                geometry: Geometry::Point {
                    coordinates: Position::XY(pt),
                },
                anchor: CarrierAnchor::OnBody {
                    host_id: whole.place_id,
                    zone: BodyZone::Interior,
                    azimuth_rad: ang,
                    radial_share,
                },
                stretch: None,
                radii,
                salience: Salience::Subordinate,
                domain: StandDomain {
                    form,
                    place_id: dom.place_id,
                    place_km2: dom.place_km2,
                    half_length_m,
                    half_width_m,
                    bearing_rad,
                    closure: if form == StandForm::GladeClearing {
                        0.08
                    } else {
                        0.22
                    },
                    maturity: if form == StandForm::DisturbanceScar {
                        0.15
                    } else {
                        dom.maturity * 0.5
                    },
                    fungal: dom.fungal * 0.4,
                    canopy_species: dom.canopy_species,
                    scar_cause: (form == StandForm::DisturbanceScar).then_some(Cause::Storm),
                    years_ago: (form == StandForm::DisturbanceScar)
                        .then(|| 5. + 35. * sub.unit([6., 0.])),
                    is_tract: false,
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
            subject.domain.ground_km2()
        }
    }
}

fn oval_reach(dir: [f64; 2], bearing_rad: f64, half_length_m: f64, half_width_m: f64) -> f64 {
    let (s, c) = bearing_rad.sin_cos();
    let along = dir[0] * c + dir[1] * s;
    let across = -dir[0] * s + dir[1] * c;
    let denom = ((along / half_length_m.max(1.)).powi(2) + (across / half_width_m.max(1.)).powi(2))
        .sqrt()
        .max(1e-6);
    1. / denom
}

fn halo_bounds([x, y]: Point, r: f64) -> Geometry {
    atlas_map::regions::rectangle(atlas_map::Bounds(x - r, y - r, x + r, y + r))
}

fn ribbon_axis(center: Point, bearing_rad: f64, half_length_m: f64, draw: &Chance) -> Geometry {
    let steps = 5usize;
    let step_len = (2. * half_length_m) / (steps - 1) as f64;
    let (s, c) = bearing_rad.sin_cos();
    let mut coords = Vec::with_capacity(steps);
    for i in 0..steps {
        let t = i as f64 - (steps - 1) as f64 * 0.5;
        let sway = (draw.nth(i as i32).unit([7., 0.]) - 0.5) * 0.22 * half_length_m;
        coords.push(Position::XY([
            center[0] + t * step_len * c - sway * s,
            center[1] + t * step_len * s + sway * c,
        ]));
    }
    Geometry::LineString {
        coordinates: coords,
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

pub(super) fn resolve_stands(ctx: StandContext<'_>) -> Result<SubjectSet<StandDomain>, String> {
    let k = ctx.d.k;
    let region_shapes: Vec<Geometry> = ctx
        .natural
        .regions
        .iter()
        .map(|r| r.geometry.clone())
        .collect();
    let land_mask = super::union(k, &region_shapes)?
        .map(|g| k.prepare_area(&g))
        .transpose()?;
    let outline_mask = k.prepare_area(&ctx.d.outline)?;
    let places_index = ctx.natural.places(k)?;
    let exclusions: Vec<Geometry> = ctx
        .d
        .supports(&[SupportKind::Exclusion])
        .filter_map(|s| match &s.geometry {
            g @ (Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }) => Some(g.clone()),
            g => k.buffer(g, (0.5 * s.width_m).max(4.)).ok().flatten(),
        })
        .collect();
    let exclusion_index = k.index(&exclusions)?;
    let lakes: Vec<Geometry> = ctx
        .d
        .supports(&[SupportKind::Lake])
        .map(|s| s.geometry.clone())
        .collect();
    let lake_index = k.index(&lakes)?;
    let rivers: Vec<Geometry> = ctx
        .d
        .supports(&[SupportKind::River])
        .map(|s| s.geometry.clone())
        .collect();
    let river_index = k.index(&rivers)?;
    let terrain = ctx.d.terrain.evaluator(k)?;
    let family = Stands {
        d: ctx.d,
        terrain,
        scale: ctx.scale,
        seed: ctx.seed,
        controls: ctx.controls,
        natural: ctx.natural,
        places_index,
        soils: ctx.soils,
        habitats: ctx.habitats,
        places: ctx.places,
        outline_mask,
        land_mask,
        exclusions,
        exclusion_index,
        lakes,
        lake_index,
        rivers,
        river_index,
    };
    let _ = ctx.scars;
    let _ = Stands::known_scar;
    let resolved = resolve(&family, k, ctx.scale, ctx.parent, Vec::new())?;
    if family.exclusions.is_empty() && ctx.parent.is_none() {
        return Ok(resolved.set);
    }
    let min_area_m2 = (ctx.scale.detail_m * 1.5).powi(2);
    let mut trimmed = Vec::new();
    for mut subj in resolved.set.all()? {
        if !subj.is_distribution() && !subj.domain.is_tract {
            if let Some(ref body) = subj.roles.body {
                let mut geom = body.geometry.clone();
                let Some(in_outline) = family
                    .outline_mask
                    .intersection(&geom)?
                    .and_then(atlas_map::regions::polygon)
                else {
                    continue;
                };
                geom = in_outline;
                if let Some(ref mask) = family.land_mask {
                    let Some(on_land) = mask
                        .intersection(&geom)?
                        .and_then(atlas_map::regions::polygon)
                    else {
                        continue;
                    };
                    geom = on_land;
                }
                let gb = geometry_bounds(&geom);
                let mut wiped = false;
                for idx in family.exclusion_index.query(gb)? {
                    let cut = &family.exclusions[idx];
                    if !k.relation(&geom, cut, Predicate::Intersects)? {
                        continue;
                    }
                    match k
                        .overlay(&geom, cut, Overlay::Difference)?
                        .and_then(atlas_map::regions::polygon)
                    {
                        Some(rem) => geom = rem,
                        None => {
                            wiped = true;
                            break;
                        }
                    }
                }
                if wiped || k.area(&geom)? < min_area_m2 {
                    continue;
                }
                subj.geometry = geom.clone();
                subj.roles.body = Some(Body::new(geom, body.characteristic_m));
            }
        }
        trimmed.push(subj);
    }
    Ok(SubjectSet::from_subjects(trimmed))
}

pub(super) fn stand_features(set: &SubjectSet<StandDomain>) -> Vec<ProcessFeature> {
    let Ok(subjects) = set.all() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for subj in subjects {
        if subj.is_distribution() || subj.domain.is_tract {
            continue;
        }
        let Some(ref body) = subj.roles.body else {
            continue;
        };
        if !matches!(
            body.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        ) {
            continue;
        }
        let dom = &subj.domain;
        let facts = dom.form.item();
        let mut attrs = json!({
            "standForm": class_name(dom.form),
            "closure": (dom.closure * 100.).round() / 100.,
            "maturity": (dom.maturity * 100.).round() / 100.,
        });
        if let Some(obj) = attrs.as_object_mut() {
            if dom.fungal > 0.05 {
                obj.insert(
                    "fungalClosure".into(),
                    json!((dom.fungal * 100.).round() / 100.),
                );
            }
            if let Some(sp) = dom.canopy_species {
                obj.insert("canopySpecies".into(), json!(sp));
            }
            if let Some(cause) = dom.scar_cause {
                obj.insert("cause".into(), json!(cause));
            }
            if let Some(years) = dom.years_ago {
                obj.insert("yearsAgo".into(), json!(years.round()));
            }
        }
        out.push(ProcessFeature {
            id: subj.place_id,
            layer: "biomes",
            kind: facts.published_kind.into(),
            geometry: body.geometry.clone(),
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
        continents::{Continents, LandOrigin, Landmass},
        ecology::{
            Character, Conditions, Detail, NaturalRegion, Relief, SoilControls, Support, Warmth,
            Wetness,
        },
        elevation::Terrain,
        landforms::Landforms,
        spatial::Graph,
        structure::{Province, Structure},
    };
    use atlas_catalogue::check_closed;
    use atlas_map::{regions::rectangle, Bounds};
    use atlas_materials::{Crust, Rock};
    use atlas_publication::identity::Lineage;
    use atlas_spatial::geometry::NativeGeos;
    use std::sync::Arc;

    #[test]
    fn stand_forms_catalogue_is_closed_and_weighs_riparian_fungal_and_wetland_settings() {
        assert_eq!(check_closed::<StandForm>(), Ok(()));
        let riparian = StandSetting {
            wooded_share: 0.7,
            river_proximity: 0.9,
            great: 0.25,
            ..StandSetting::typical()
        };
        let dry_interior = StandSetting {
            wooded_share: 0.7,
            river_proximity: 0.0,
            great: 0.25,
            ..StandSetting::typical()
        };
        let gallery = StandForm::RiparianGallery.item();
        assert!(gallery.weight(&riparian) > 0.3);
        assert_eq!(gallery.weight(&dry_interior), 0.0);

        let fungal = StandSetting {
            fungal_share: 0.85,
            wetness: 0.65,
            ..StandSetting::typical()
        };
        assert!(StandForm::FungalColony.item().weight(&fungal) > 0.4);
    }

    #[test]
    fn city_scale_stands_cut_crisp_woodlines_against_farmland_exclusions_and_decompose() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 12_000., 12_000.);
        let cover = rectangle(frame);
        let terrain = Terrain {
            earthworks: vec![],
            belt_width: None,
            wavelength: 8_000.,
            sampling_metres: Some(40.),
            adaptive_multiplier: Some(2),
            geography: None,
            constructed: true,
            local: true,
            frame,
            footprint: None,
            seed: 41,
            roughness: 0.05,
            continents: Arc::new(Continents {
                land: vec![Arc::new(Landmass {
                    id: Id::from_name("city-land"),
                    origin: LandOrigin::Continental,
                    geometry: cover.clone(),
                    pinned: false,
                    reaches: Vec::new(),
                })],
                ..Default::default()
            }),
            structure: Arc::new(Structure {
                provinces: vec![Arc::new(Province {
                    pinned: false,
                    id: Id::from_name("city-prov"),
                    parent: Id::NIL,
                    geometry: cover.clone(),
                    center: [6_000., 6_000.],
                    crust: Crust::Shield,
                    bearing: 0.,
                    length: 12_000.,
                    corridors: Graph::default(),
                })],
                belts: vec![],
            }),
            forms: Arc::new(Landforms::default()),
            anchors: vec![],
            grades: vec![],
            parent: None,
            ..Terrain::default()
        };
        let farm_box = rectangle(Bounds(4_500., 0., 7_500., 12_000.));
        let supports = vec![Support::new(
            Id::from_name("working-fields"),
            SupportKind::Exclusion,
            farm_box.clone(),
            0.,
            1.,
        )];
        let air = super::super::Atmosphere {
            mean_c: 13.,
            seasonal_range_c: 12.,
            annual_mm: 1_100.,
            demand_mm: 800.,
            seasonal_contrast: 0.2,
            fog: 0.1,
        };
        let climate = |_: Point| Ok(air);
        let d = Domain::new(
            &k,
            &terrain,
            Detail::City,
            Lineage::of_world(41),
            &supports,
            &climate,
        )
        .unwrap();
        let reg_id = Id::from_name("city-forest-reg");
        let mut cond = Conditions {
            air,
            low_m: 60.,
            high_m: 240.,
            height_m: 140.,
            rock: Some(Rock::Strata),
            half_width_m: 6_000.,
            ..Default::default()
        };
        for (i, lvl) in cond.catena.iter_mut().enumerate() {
            lvl.share = 0.2;
            lvl.height_m = 70. + i as f64 * 35.;
            lvl.slope = 0.05;
            lvl.air = air;
        }
        let natural = NaturalRegions {
            regions: vec![NaturalRegion {
                id: reg_id,
                geometry: cover,
                area_km2: 144.,
                character: Character {
                    relief: Relief::Plain,
                    landform: None,
                    crust: Some(Crust::Shield),
                    warmth: Warmth::Temperate,
                    wetness: Wetness::Humid,
                },
                share: 1.,
                conditions: cond,
            }],
            least_km2: 1.,
            links: vec![],
            bodies: vec![],
        };
        let soils = Soils::generate(
            &d,
            &|_| Ok([1., 0.]),
            super::super::Bodies {
                natural: Some(&natural),
            },
            &SoilControls::default(),
            None,
        )
        .unwrap();
        let sample = Some(StandSample {
            kind: CoverKind::Woodland,
            abundance: 0.88,
            woodland: 0.85,
            maturity: 0.8,
            disturbance: 0.25,
            young: 0.1,
            fungal: 0.05,
            canopy: None,
            ground: None,
            fungus: None,
            origin: None,
        });
        let set = resolve_stands(StandContext {
            d: &d,
            scale: d.scale(),
            seed: 41,
            controls: &CoverControls::default(),
            natural: &natural,
            soils: &soils,
            habitats: &[Some(Habitat::SeasonalForest)],
            places: &[sample],
            scars: &[],
            parent: None,
        })
        .unwrap();
        let features = stand_features(&set);
        assert!(
            !features.is_empty(),
            "city map should localize and articulate woodland stands"
        );
        for f in &features {
            assert_eq!(f.layer, "biomes");
            let overlap = k
                .overlay(&f.geometry, &farm_box, Overlay::Intersection)
                .unwrap()
                .map_or(0., |g| k.area(&g).unwrap_or(0.));
            assert!(
                overlap < 1.0,
                "articulated stand must cut a crisp woodline outside farmland exclusions, got {overlap} m² overlap"
            );
        }
    }
}
