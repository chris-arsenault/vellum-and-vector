//! Soluble-rock subterranean karst drainage, collapse sinkholes, and resurgence cave mouths:
//! the `Karst` [`Family`] of [`crate::resolution`].
//!
//! Soluble carbonate and evaporite tracts in moist climates open aggregate [`Distribution`]s
//! measured in square kilometres of subterranean karst drainage. Coarse and regional maps localize
//! `("geology", "karst")` polje valleys and limestone-pavement plateaus; local maps (`< 90 m`
//! resolution) localize and decompose `PartOf` `("caveEntrances", "sinkhole")` collapse dolines
//! (excavating real 3D pits) and `("caveEntrances", "caveMouth")` resurgence entrances.
use super::{point, Domain, Earthwork, HydroFeature};
use crate::{
    chance::Chance,
    forming::{halo, Edge},
    resolution::{
        draw_weighed, organize_on_network, resolve, Articulation, Authority, Body, BodyZone,
        CarrierAnchor, Distribution, DistributionSpec, EarthworkPiece, Effect, Family, FamilyKey,
        NetworkOrganizeSpec, NetworkSegment, Occupied, Occurrence, Radii, RoleSet, Salience,
        Search, SemanticRelation, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{intersects, Point},
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::f64::consts::PI;

// ---------------------------------------------------------------------------
// 1. Catalogue of Karst & Subterranean Entrance Forms (`KARST_FORMS`)
// ---------------------------------------------------------------------------

/// Morphological habit of a karst drainage tract, collapse sinkhole, or cave entrance.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum KarstForm {
    PoljeField,
    PittedPavement,
    CollapseSinkhole,
    ResurgenceCaveMouth,
}

/// Catalogue properties of one [`KarstForm`] in [`KARST_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KarstFormFacts {
    #[serde(flatten)]
    pub entry: Entry<KarstForm>,
    pub layer: &'static str,
    pub published_kind: &'static str,
    pub landmark: bool,
    pub decomposes: bool,
    pub elongation: f64,
    pub pit_depth_share: f64,
}

impl KarstForm {
    pub const ALL: [Self; 4] = [
        Self::PoljeField,
        Self::PittedPavement,
        Self::CollapseSinkhole,
        Self::ResurgenceCaveMouth,
    ];
}

impl CatalogueKey for KarstForm {
    type Item = KarstFormFacts;
    fn catalogue() -> &'static Catalogue<KarstFormFacts> {
        &KARST_FORMS
    }
}
impl Closed for KarstForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for KarstFormFacts {
    type Key = KarstForm;
    fn entry(&self) -> &Entry<KarstForm> {
        &self.entry
    }
}

/// Rock solubility/permeability, climate moisture, slope, and log-area scale weighed when drawing
/// a [`KarstForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KarstSetting {
    pub solubility: f64,
    pub moisture: f64,
    pub slope: f64,
    pub great: f64,
}

impl Inputs for KarstSetting {
    fn typical() -> Self {
        Self {
            solubility: 0.75,
            moisture: 0.65,
            slope: 0.35,
            great: 0.40,
        }
    }
}

impl Weighed<KarstSetting> for KarstFormFacts {
    fn weight(&self, at: &KarstSetting) -> f64 {
        match self.entry.key {
            KarstForm::PoljeField => {
                if at.great < 0.25 {
                    0.0
                } else {
                    (at.great - 0.22).max(0.)
                        * 2.8
                        * at.solubility
                        * at.moisture
                        * (1.15 - 0.65 * at.slope)
                }
            }
            KarstForm::PittedPavement => {
                if at.great < 0.22 {
                    0.0
                } else {
                    (at.great - 0.20).max(0.) * 2.4 * at.solubility * (0.45 + 0.85 * at.slope)
                }
            }
            // Local (< ~90 m extent, `great < 0.24`) collapse sinkholes and cave mouths resolve
            // exclusively once physical resolution reaches local / real-scale ground.
            KarstForm::CollapseSinkhole => {
                if at.great >= 0.24 {
                    0.0
                } else {
                    (0.24 - at.great) * 8.5 * at.solubility * (1.15 - 0.55 * at.slope)
                }
            }
            KarstForm::ResurgenceCaveMouth => {
                if at.great >= 0.19 {
                    0.0
                } else {
                    (0.19 - at.great) * 10.5 * at.solubility * (0.35 + 1.25 * at.slope)
                }
            }
        }
    }
}

pub static KARST_FORMS: Catalogue<KarstFormFacts> = Catalogue {
    id: "karstForms",
    name: "Karst drainage, sinkholes, and cave mouths",
    about: "Regional polje solution valleys, pitted limestone pavements, local collapse sinkholes, and cliff-foot resurgence cave mouths.",
    items: &[
        KarstFormFacts {
            entry: Entry::new(KarstForm::PoljeField, "Karst solution valley").about(
                "A flat-floored enclosed or semi-enclosed karst basin drained underground through swallow holes.",
            ),
            layer: "geology",
            published_kind: "karst",
            landmark: true,
            decomposes: true,
            elongation: 1.85,
            pit_depth_share: 0.04,
        },
        KarstFormFacts {
            entry: Entry::new(KarstForm::PittedPavement, "Limestone karst plateau").about(
                "An upland carbonate tableland dissected by solution grikes, dolines, and sinking streams.",
            ),
            layer: "geology",
            published_kind: "karst",
            landmark: true,
            decomposes: true,
            elongation: 1.40,
            pit_depth_share: 0.03,
        },
        KarstFormFacts {
            entry: Entry::new(KarstForm::CollapseSinkhole, "Collapse sinkhole").about(
                "A steep-walled doline or cenote where a dissolved subterranean chamber roof collapsed.",
            ),
            layer: "caveEntrances",
            published_kind: "sinkhole",
            landmark: false,
            decomposes: false,
            elongation: 1.20,
            pit_depth_share: 0.34,
        },
        KarstFormFacts {
            entry: Entry::new(KarstForm::ResurgenceCaveMouth, "Cave mouth").about(
                "A bedrock cave portal opening at a valley margin, cliff foot, or underground stream resurgence.",
            ),
            layer: "caveEntrances",
            published_kind: "caveMouth",
            landmark: true,
            decomposes: false,
            elongation: 1.0,
            pit_depth_share: 0.22,
        },
    ],
};

// ---------------------------------------------------------------------------
// 2. Persisted Domain Payload (`KarstDomain`) & Articulated Ground
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KarstDomain {
    pub form: KarstForm,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub resurgent_spring: bool,
}

impl KarstDomain {
    fn tract() -> Self {
        Self {
            form: KarstForm::PittedPavement,
            half_length_m: 0.,
            half_width_m: 0.,
            bearing_rad: 0.,
            resurgent_spring: false,
        }
    }

    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }
}

pub struct KarstGround {
    pub place_id: Id,
    pub features: Vec<HydroFeature>,
    pub earthworks: Vec<(Earthwork, EarthworkPiece)>,
}

pub struct KarstZoneSpec {
    pub id: Id,
    pub support: Geometry,
    pub intensity: f64,
}

pub struct KarstContext<'a, 'd> {
    pub domain: &'a Domain<'d>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub zones: Vec<KarstZoneSpec>,
    pub known_tracts: Vec<HydroFeature>,
    pub parent: Option<&'a SubjectSet<KarstDomain>>,
}

// ---------------------------------------------------------------------------
// 3. The `Karst` Family
// ---------------------------------------------------------------------------

const KARST_TRACT_KIND: &str = "karst-tract";
const KARST_GROUND_SHARE: f64 = 0.045;
const KARST_CONCENTRATION: f64 = 0.58;
const KARST_CLUSTERING: f64 = 0.48;
const KARST_SPACING_SHARE: f64 = 0.045;
const MIN_KARST_SPACING_M: f64 = 24.;
const KARST_SEARCH_SHARE: f64 = 0.14;
// `great = 0.24` corresponds to `ln_km2 ≈ -6.02` -> `area ≈ 0.0024 km²` -> `extent_m ≈ 50 m`,
// so `CollapseSinkhole` and `ResurgenceCaveMouth` resolve naturally at local (< 25 m) spacing!
const MIN_KARST_LN_KM2: f64 = -9.6;
const MAX_KARST_LN_KM2: f64 = 5.3;
const LOCAL_ENTRANCE_EXTENT_M: f64 = 28.;
const SITE_CANDIDATES: usize = 8;

fn karst_axes(ground_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let hw = (ground_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(2.5);
    (hw * e, hw)
}

fn oval_reach(dir: Point, strike_rad: f64, along_m: f64, across_m: f64) -> f64 {
    let (sin, cos) = strike_rad.sin_cos();
    let (on, off) = (dir[0] * cos + dir[1] * sin, dir[1] * cos - dir[0] * sin);
    along_m * across_m / (across_m * on).hypot(along_m * off).max(f64::MIN_POSITIVE)
}

struct Karst<'a, 'd> {
    domain: &'a Domain<'d>,
    scale: ScaleContext,
    seed: u64,
    zones: &'a [KarstZoneSpec],
}

impl<'a, 'd> Karst<'a, 'd> {
    fn kernel(&self) -> &'d dyn SpatialKernel {
        self.domain.kernel
    }

    fn setting_at(&self, p: Point, ground_km2: f64) -> Result<KarstSetting, String> {
        let site = (self.domain.sample)(p)?;
        let soluble_rock = site.rock.properties().solubility;
        let solubility = soluble_rock.max(((site.permeability - 0.65) / 0.30).clamp(0., 1.));
        let moisture = ((site.climate.rainfall_mm_year - 400.) / 1_100.).clamp(0., 1.);
        let probe = 0.5 * (ground_km2 * 1e6).sqrt();
        let h_xp = self
            .domain
            .height_at([p[0] + probe, p[1]], self.scale.detail_m)?;
        let h_xn = self
            .domain
            .height_at([p[0] - probe, p[1]], self.scale.detail_m)?;
        let h_yp = self
            .domain
            .height_at([p[0], p[1] + probe], self.scale.detail_m)?;
        let h_yn = self
            .domain
            .height_at([p[0], p[1] - probe], self.scale.detail_m)?;
        let slope = ((h_xp - h_xn).hypot(h_yp - h_yn) / (2. * probe) / 0.16).clamp(0., 1.);
        let ln_area = ground_km2.max(1e-6).ln();
        let great =
            ((ln_area - MIN_KARST_LN_KM2) / (MAX_KARST_LN_KM2 - MIN_KARST_LN_KM2)).clamp(0., 1.);
        Ok(KarstSetting {
            solubility: solubility.max(0.25),
            moisture: moisture.max(0.20),
            slope,
            great,
        })
    }

    fn build_occurrence(
        &self,
        facts: &KarstFormFacts,
        _id: Id,
        (at, anchor): (Point, CarrierAnchor),
        (half_len_m, half_wid_m, bearing_rad): (f64, f64, f64),
        resurgent_spring: bool,
    ) -> Occurrence<KarstDomain> {
        let extent_m = 2. * half_wid_m;
        let mut radii = Radii::of_extent(extent_m);
        if facts.decomposes {
            // Karst fields decompose directly into local (< 45 m) sinkholes and cave mouths
            // once a child map reaches local/city/ground resolution.
            radii = radii.with_constituents(LOCAL_ENTRANCE_EXTENT_M);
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
            domain: KarstDomain {
                form: facts.entry.key,
                half_length_m: half_len_m,
                half_width_m: half_wid_m,
                bearing_rad,
                resurgent_spring,
            },
        }
    }

    fn known_tract(&self, f: &HydroFeature) -> Result<Subject<KarstDomain>, String> {
        let area_m2 = self.kernel().area(&f.geometry)?.max(1_000.);
        let hw = (area_m2 / (PI * 1.6)).sqrt().max(40.);
        let hl = hw * 1.6;
        let b = self.kernel().bounds(&f.geometry)?;
        let center = [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)];
        let roles = RoleSet::default()
            .with_locus(center, 0.)
            .with_body(Body::new(f.geometry.clone(), hw));
        Ok(Subject::new(
            f.id,
            "karst",
            f.geometry.clone(),
            KarstDomain {
                form: KarstForm::PoljeField,
                half_length_m: hl,
                half_width_m: hw,
                bearing_rad: 0.,
                resurgent_spring: false,
            },
        )
        .with_roles(roles)
        .with_radii(Radii::of_extent(2. * hw).with_constituents(LOCAL_ENTRANCE_EXTENT_M))
        .with_articulated(true)
        .with_authority(Authority::Generated)
        .with_salience(Salience::Landmark))
    }
}

impl Family for Karst<'_, '_> {
    type Domain = KarstDomain;
    type Ground = KarstGround;
    const KEY: FamilyKey = FamilyKey::Karst;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<KarstDomain>>, String> {
        let mut out = Vec::new();
        for z in self.zones {
            if !intersects(geometry_bounds(&z.support), scale.frame) {
                continue;
            }
            let area_m2 = self.kernel().area(&z.support)?;
            if area_m2 <= 0. {
                continue;
            }
            let span_m = area_m2.sqrt();
            let spacing_m = (KARST_SPACING_SHARE * span_m).max(MIN_KARST_SPACING_M);
            let budget_km2 = KARST_GROUND_SHARE * z.intensity.clamp(0.2, 1.8) * (area_m2 / 1e6);
            if budget_km2 <= 0. {
                continue;
            }
            out.push(DistributionSpec {
                id: Id::v5(z.id, b"karst-tract"),
                kind: KARST_TRACT_KIND.into(),
                distribution: Distribution::new(z.support.clone(), budget_km2, spacing_m)
                    .with_uncertainty(KARST_SEARCH_SHARE * span_m)
                    .with_character(KARST_CONCENTRATION, KARST_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: KarstDomain::tract(),
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<KarstDomain>, magnitude: f64) -> Radii {
        let (_, hw) = karst_axes(magnitude, 1.4);
        Radii::of_extent(2. * hw)
    }

    fn sites(&self, search: &Search<'_, KarstDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let scatter = Chance::for_seed(self.seed, "karst.sites")
            .about(&at[0].to_bits().to_le_bytes())
            .about(&at[1].to_bits().to_le_bytes());
        let spread = within_m.min(self.scale.span_m * 0.35);
        let mut out = Vec::new();
        for k in 0..SITE_CANDIDATES {
            let draw = scatter.nth(k as i32);
            let a = draw.angle([0., 0.]);
            let r = spread * draw.unit([1., 0.]).sqrt();
            let pt = [at[0] + r * a.cos(), at[1] + r * a.sin()];
            if !self.domain.holds(pt) || self.domain.coast(pt)? <= 6. {
                continue;
            }
            let site = (self.domain.sample)(pt)?;
            let soluble = site
                .rock
                .properties()
                .solubility
                .max(((site.permeability - 0.65) / 0.30).clamp(0., 1.));
            if soluble <= 0.05 || site.climate.rainfall_mm_year < 380. {
                continue;
            }
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight: 0.35 + 1.45 * soluble,
                bearing_rad: draw.angle([2., 0.]),
            });
        }
        Ok(out)
    }

    fn localize(
        &self,
        id: Id,
        _: &Subject<KarstDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<KarstDomain>, String> {
        let setting = self.setting_at(site.point, magnitude)?;
        let facts = draw_weighed(&KARST_FORMS, self.seed, "karst.form", id, &setting)
            .unwrap_or(KarstForm::CollapseSinkhole.item());
        let (half_len_m, half_wid_m) = karst_axes(magnitude, facts.elongation);
        let roll = Chance::for_seed(self.seed, "karst.resurgence").about(&id.to_bytes());
        let resurgent = facts.entry.key == KarstForm::ResurgenceCaveMouth
            && setting.moisture > 0.35
            && roll.unit([0., 0.]) < 0.55;
        Ok(self.build_occurrence(
            facts,
            id,
            (site.point, CarrierAnchor::Free),
            (half_len_m, half_wid_m, site.bearing_rad),
            resurgent,
        ))
    }

    fn settle(&self, subject: &mut Subject<KarstDomain>, site: &Site) -> Result<(), String> {
        subject.domain.bearing_rad = site.bearing_rad;
        if matches!(subject.geometry, Geometry::Point { .. }) {
            subject.geometry = point(site.point);
        }
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<KarstDomain>,
    ) -> Result<Articulation<KarstGround>, String> {
        let center = subject.locus_point();
        if !self.domain.holds(center) || self.domain.coast(center)? <= 0. {
            return Ok(Articulation::default());
        }
        let d = &subject.domain;
        let facts = d.form.item();
        let mut features = Vec::new();
        let mut earthworks = Vec::new();

        match d.form {
            KarstForm::PoljeField | KarstForm::PittedPavement => {
                let edge = Edge::of_body(
                    self.seed ^ 0x4a75_7f1d,
                    "karst tract",
                    d.half_width_m,
                    self.scale.grain_m(d.half_width_m),
                );
                let reach =
                    |dir: Point| oval_reach(dir, d.bearing_rad, d.half_length_m, d.half_width_m);
                let Some(poly) = halo(self.kernel(), center, &reach, &edge)?
                    .and_then(|g| self.domain.clip(&g).ok().flatten())
                else {
                    return Ok(Articulation::default());
                };
                subject.geometry = poly.clone();
                let body = Some(Body::new(poly.clone(), d.half_width_m));
                let mut feat = HydroFeature::new(
                    subject.place_id,
                    "geology",
                    "karst",
                    poly.clone(),
                    subject.place_id,
                );
                feat.attributes
                    .insert("karstStyle".into(), json!(facts.id()));
                feat.subject = subject.to_meta();
                features.push(feat);
                earthworks.push((
                    Earthwork::ChannelBed,
                    EarthworkPiece {
                        axis: poly,
                        radius_m: (0.35 * d.half_width_m).max(16.),
                        displacement_m: -(d.half_width_m * facts.pit_depth_share).clamp(3., 32.),
                    },
                ));
                Ok(Articulation {
                    body,
                    ground: vec![KarstGround {
                        place_id: subject.place_id,
                        features,
                        earthworks,
                    }],
                })
            }
            KarstForm::CollapseSinkhole | KarstForm::ResurgenceCaveMouth => {
                let geom = point(center);
                subject.geometry = geom.clone();
                let mut feat = HydroFeature::new(
                    subject.place_id,
                    facts.layer,
                    facts.published_kind,
                    geom.clone(),
                    subject.place_id,
                );
                feat.attributes
                    .insert("diameterM".into(), json!(2. * d.half_width_m));
                feat.subject = subject.to_meta();
                features.push(feat);
                let pit_depth = (d.half_width_m * facts.pit_depth_share).clamp(2.5, 26.);
                earthworks.push((
                    Earthwork::ChannelBed,
                    EarthworkPiece {
                        axis: geom.clone(),
                        radius_m: d.half_width_m.clamp(3.5, 45.),
                        displacement_m: -pit_depth,
                    },
                ));
                if d.resurgent_spring {
                    let spring_id = Id::v5(subject.place_id, b"karst-resurgence");
                    let mut spring =
                        HydroFeature::new(spring_id, "rivers", "spring", geom, subject.place_id);
                    spring
                        .attributes
                        .insert("karstResurgence".into(), json!(true));
                    spring.subject = crate::resolution::SubjectMeta::default()
                        .with_place_id(spring_id)
                        .with_relation(SemanticRelation::ManifestationOf {
                            cause: subject.place_id,
                        });
                    features.push(spring);
                }
                Ok(Articulation {
                    body: None,
                    ground: vec![KarstGround {
                        place_id: subject.place_id,
                        features,
                        earthworks,
                    }],
                })
            }
        }
    }

    fn decompose(
        &self,
        whole: &Subject<KarstDomain>,
    ) -> Result<Vec<Occurrence<KarstDomain>>, String> {
        let already_part = whole
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if !whole.domain.form.item().decomposes || already_part {
            return Ok(Vec::new());
        }
        let center = whole.locus_point();
        let hw = whole.domain.half_width_m;
        let hl = whole.domain.half_length_m;
        let roll = Chance::for_seed(self.seed, "karst.entrances").about(&whole.place_id.to_bytes());
        let b = self.scale.frame;
        let clip_box = Bounds(
            b.0.max(center[0] - hl * 1.15),
            b.1.max(center[1] - hw * 1.15),
            b.2.min(center[0] + hl * 1.15),
            b.3.min(center[1] + hw * 1.15),
        );
        if clip_box.2 <= clip_box.0 || clip_box.3 <= clip_box.1 {
            return Ok(Vec::new());
        }
        // Sample two joint-guided fracture lines across the visible window of the karst tract.
        let strike = whole.domain.bearing_rad;
        let (s, c) = strike.sin_cos();
        let cx = 0.5 * (clip_box.0 + clip_box.2);
        let cy = 0.5 * (clip_box.1 + clip_box.3);
        let span = ((clip_box.2 - clip_box.0).hypot(clip_box.3 - clip_box.1) * 0.45).max(40.);
        let mut segs = Vec::new();
        for k in [-1_i32, 1] {
            let off = f64::from(k) * 0.22 * span;
            let base = [cx - off * s, cy + off * c];
            segs.push(NetworkSegment {
                id: Id::v5(whole.place_id, &k.to_le_bytes()),
                points: vec![
                    [base[0] - 0.5 * span * c, base[1] - 0.5 * span * s],
                    [base[0] + 0.5 * span * c, base[1] + 0.5 * span * s],
                ],
                weight: 1.0,
            });
        }
        let spacing_m = (span * 0.34).clamp(65., 420.);
        let organized = organize_on_network(
            &segs,
            &Occupied::new(),
            &NetworkOrganizeSpec {
                seed: self.seed ^ (whole.place_id.0 as u64),
                purpose: "karst sinkholes and cave mouths",
                sample_step_m: 0.35 * spacing_m,
                along_strike_spacing_m: spacing_m,
                cross_strike_spacing_m: 1.25 * spacing_m,
                junction_boost: 0.2,
                min_score: 0.35,
            },
            &|pt, _| {
                if !self.domain.holds(pt) || self.domain.coast(pt)? <= 6. {
                    return Ok(0.);
                }
                Ok(0.85)
            },
        )?;
        let mut parts = Vec::new();
        for (n, site) in organized.sites.into_iter().enumerate() {
            let nr = roll.nth(40 + n as i32);
            let sub_hw = nr.between([0., 0.], [14., 28.]);
            let sub_km2 = PI * sub_hw * sub_hw * 1.15 / 1e6;
            let part_id = Id::v5(whole.place_id, &(n as u64).to_le_bytes());
            let setting = self.setting_at(site.point, sub_km2)?;
            let part_facts =
                draw_weighed(&KARST_FORMS, self.seed, "karst.entrance", part_id, &setting)
                    .unwrap_or(KarstForm::CollapseSinkhole.item());
            let resurgent =
                part_facts.entry.key == KarstForm::ResurgenceCaveMouth && nr.unit([2., 0.]) < 0.55;
            let (dx, dy) = (site.point[0] - center[0], site.point[1] - center[1]);
            parts.push(self.build_occurrence(
                part_facts,
                part_id,
                (
                    site.point,
                    CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone: BodyZone::Interior,
                        azimuth_rad: dy.atan2(dx),
                        radial_share: (dx.hypot(dy) / hw.max(1.)).min(1.),
                    },
                ),
                (
                    sub_hw * part_facts.elongation,
                    sub_hw,
                    site.strike[1].atan2(site.strike[0]),
                ),
                resurgent,
            ));
        }
        Ok(parts)
    }

    fn effects(&self, _: &Subject<KarstDomain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<KarstDomain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<KarstDomain>) -> f64 {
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

pub(super) struct ResolvedKarst {
    pub set: SubjectSet<KarstDomain>,
    pub ground: Vec<KarstGround>,
}

pub(super) fn resolve_karst(ctx: KarstContext<'_, '_>) -> Result<ResolvedKarst, String> {
    let family = Karst {
        domain: ctx.domain,
        scale: ctx.scale,
        seed: ctx.seed,
        zones: &ctx.zones,
    };
    let mut known = Vec::new();
    for tract in &ctx.known_tracts {
        let held = match ctx.parent {
            Some(set) => set.get(tract.id)?.is_some(),
            None => false,
        };
        if !held {
            known.push(family.known_tract(tract)?);
        }
    }
    let resolved = resolve(&family, ctx.domain.kernel, ctx.scale, ctx.parent, known)?;
    Ok(ResolvedKarst {
        set: resolved.set,
        ground: resolved.ground,
    })
}

pub(super) fn published_karst_features(
    domain: &Domain<'_>,
    set: &SubjectSet<KarstDomain>,
    existing: &[HydroFeature],
) -> Result<Vec<HydroFeature>, String> {
    let by_id: std::collections::BTreeMap<Id, &HydroFeature> = existing
        .iter()
        .filter(|f| matches!(f.kind.as_str(), "karst" | "sinkhole" | "caveMouth"))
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
            facts.layer,
            facts.published_kind,
            geom,
            subj.place_id,
        );
        f.subject = subj.to_meta();
        out.push(f);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hydrology::{Detail, HydroClimate, Site as HydroSite};
    use atlas_map::regions::rectangle;
    use crate::materials::Rock;
    use atlas_publication::identity::Lineage;
    use atlas_spatial::geometry::NativeGeos;

    #[test]
    fn soluble_wet_ground_localizes_karst_and_decomposes_sinkholes_and_cave_mouths() {
        let k = NativeGeos::new(0.01).unwrap();
        let coarse_bounds = Bounds(0., 0., 40_000., 40_000.);
        let make_domain = |bounds: Bounds, spacing: f64| Domain {
            kernel: &k,
            bounds,
            outline: rectangle(bounds),
            spacing,
            adaptive: 1,
            scale: crate::scale::ScaleContext::from_lengths(bounds, spacing, 1, false, true),
            lineage: Lineage::of_world(37),
            detail: Detail::Region,
            wrap: None,
            protected: vec![],
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            presences: Default::default(),
            sample: Box::new(|p| {
                Ok(HydroSite {
                    height: 360. + p[0] * 0.008,
                    coast: 60_000.,
                    rock: Rock::Limestone,
                    permeability: 0.86,
                    hardness: 0.55,
                    climate: HydroClimate {
                        temperature_c: 13.,
                        rainfall_mm_year: 1_450.,
                        ..Default::default()
                    },
                    ..Default::default()
                })
            }),
        };

        let coarse_dom = make_domain(coarse_bounds, 600.);
        let parent = resolve_karst(KarstContext {
            domain: &coarse_dom,
            scale: ScaleContext::from_lengths(coarse_bounds, 600., 1, false, true),
            seed: 71,
            zones: vec![KarstZoneSpec {
                id: Id::from_name("limestone-table"),
                support: rectangle(Bounds(4_000., 4_000., 36_000., 36_000.)),
                intensity: 1.25,
            }],
            known_tracts: vec![],
            parent: None,
        })
        .unwrap();
        let karst_tracts: Vec<_> = parent
            .set
            .all()
            .unwrap()
            .into_iter()
            .filter(|s| s.kind == "karst")
            .collect();
        assert!(
            !karst_tracts.is_empty(),
            "wet carbonate ground must localize regional karst tracts"
        );
        assert!(
            parent
                .set
                .all()
                .unwrap()
                .iter()
                .all(|s| !matches!(s.kind.as_str(), "sinkhole" | "caveMouth")),
            "regional 600 m spacing must not emit local-only caveEntrances"
        );

        let host_center = karst_tracts[0].locus_point();
        let local_bounds = Bounds(
            host_center[0] - 1_200.,
            host_center[1] - 1_200.,
            host_center[0] + 1_200.,
            host_center[1] + 1_200.,
        );
        let local_dom = make_domain(local_bounds, 8.);
        let child = resolve_karst(KarstContext {
            domain: &local_dom,
            scale: ScaleContext::from_lengths(local_bounds, 8., 1, true, true),
            seed: 71,
            zones: vec![],
            known_tracts: vec![],
            parent: Some(&parent.set.slice_bounds(local_bounds).unwrap()),
        })
        .unwrap();
        let entrances: Vec<_> = child
            .set
            .all()
            .unwrap()
            .into_iter()
            .filter(|s| {
                matches!(s.kind.as_str(), "sinkhole" | "caveMouth")
                    && s.relations
                        .iter()
                        .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
            })
            .collect();
        assert!(
            !entrances.is_empty(),
            "local 8 m spacing must decompose karst tracts into PartOf sinkholes and cave mouths"
        );
        assert!(
            child.ground.iter().any(|g| !g.earthworks.is_empty()),
            "articulated sinkholes and cave mouths must excavate local pit earthworks"
        );
    }
}
