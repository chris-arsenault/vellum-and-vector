//! Basin lakes, cirque tarns, kettle ponds, oxbow pools, salt pans, and springs:
//! the `Lakes` [`Family`] of [`crate::resolution`].
//!
//! Macro watershed-filled [`Lake`]s and closed-basin `salt-pan`s enter as known established
//! subjects (preserving spillway connections and re-contoured shorelines while discounting their
//! footprint from aggregate budgets). Across glaciated massifs, low-gradient alluvial corridors,
//! arid depressions, and permeable or geothermally warmed aquifers, [`Lakes`] opens aggregate
//! [`Distribution`]s that progressively localize cirque tarns, kettle ponds, crescentic oxbow
//! pools, playa pans, and cold or volcanic-warmed `spring`s (`ManifestationOf` volcanic `Heat`).
use super::{point, Domain, Earthwork, HydroFeature, Lake, Outlet, OutletKind, Reach};
use crate::{
    chance::Chance,
    forming::{corridor_by_share, halo, Edge},
    resolution::{
        draw_weighed, organize_on_network, project_onto_line, resolve, sample_line_fraction,
        Articulation, Authority, Body, BodyZone, CarrierAnchor, Distribution, DistributionSpec,
        EarthworkPiece, Effect, EffectMedium, Family, FamilyKey, NetworkOrganizeSpec,
        NetworkSegment, Occupied, Occurrence, Radii, RoleSet, Salience, Search, SemanticRelation,
        Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{intersects, Point},
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::f64::consts::PI;

// ---------------------------------------------------------------------------
// 1. Catalogue of Standing-Water & Spring Forms (`LAKE_FORMS`)
// ---------------------------------------------------------------------------

/// Morphological habit of a standing water body, dry evaporite pan, or emerging spring.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum LakeForm {
    BasinLake,
    CirqueTarn,
    KettlePond,
    OxbowPool,
    PlayaPan,
    HeadwaterSpring,
    ThermalSpring,
}

/// Catalogue properties of one [`LakeForm`] in [`LAKE_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LakeFormFacts {
    #[serde(flatten)]
    pub entry: Entry<LakeForm>,
    pub layer: &'static str,
    pub published_kind: &'static str,
    pub landmark: bool,
    pub decomposes: bool,
    pub open_water: bool,
    pub elongation: f64,
    pub bowl_depth_share: f64,
}

impl LakeForm {
    pub const ALL: [Self; 7] = [
        Self::BasinLake,
        Self::CirqueTarn,
        Self::KettlePond,
        Self::OxbowPool,
        Self::PlayaPan,
        Self::HeadwaterSpring,
        Self::ThermalSpring,
    ];
}

impl CatalogueKey for LakeForm {
    type Item = LakeFormFacts;
    fn catalogue() -> &'static Catalogue<LakeFormFacts> {
        &LAKE_FORMS
    }
}
impl Closed for LakeForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for LakeFormFacts {
    type Key = LakeForm;
    fn entry(&self) -> &Entry<LakeForm> {
        &self.entry
    }
}

/// Local glaciation, alluvial corridor, aridity, rock permeability, and geothermal heat weighed
/// when drawing a [`LakeForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LakeSetting {
    pub glaciated: f64,
    pub mountain_relief: f64,
    pub alluvial_corridor: f64,
    pub aridity: f64,
    pub permeability: f64,
    pub geothermal_heat: f64,
    pub great: f64,
}

impl Inputs for LakeSetting {
    fn typical() -> Self {
        Self {
            glaciated: 0.35,
            mountain_relief: 0.35,
            alluvial_corridor: 0.25,
            aridity: 0.25,
            permeability: 0.5,
            geothermal_heat: 0.0,
            great: 0.35,
        }
    }
}

impl Weighed<LakeSetting> for LakeFormFacts {
    fn weight(&self, at: &LakeSetting) -> f64 {
        match self.entry.key {
            LakeForm::BasinLake => {
                if at.aridity > 0.78 {
                    0.0
                } else {
                    at.great.powi(3) * (1.1 - 0.8 * at.aridity).max(0.1)
                }
            }
            LakeForm::CirqueTarn => {
                if at.aridity > 0.72 {
                    0.0
                } else {
                    (1.0 - 0.65 * at.great).max(0.1)
                        * (0.15 + 1.45 * at.glaciated)
                        * (0.25 + 1.35 * at.mountain_relief)
                }
            }
            LakeForm::KettlePond => {
                if at.glaciated < 0.15 || at.aridity > 0.70 {
                    0.0
                } else {
                    (1.0 - 0.55 * at.great).max(0.15)
                        * 1.85
                        * at.glaciated
                        * (1.15 - 0.75 * at.mountain_relief).max(0.2)
                }
            }
            LakeForm::OxbowPool => {
                if at.alluvial_corridor < 0.20 || at.aridity > 0.82 {
                    0.0
                } else {
                    (1.0 - 0.65 * at.great).max(0.1) * 2.4 * at.alluvial_corridor
                }
            }
            LakeForm::PlayaPan => {
                if at.aridity < 0.55 {
                    0.0
                } else {
                    (0.35 + 0.65 * at.great)
                        * 2.6
                        * (at.aridity - 0.50).max(0.)
                        * (1.1 - 0.7 * at.mountain_relief).max(0.2)
                }
            }
            LakeForm::HeadwaterSpring => {
                if at.aridity > 0.85 {
                    0.0
                } else {
                    (1.0 - 2.6 * at.great).max(0.)
                        * 2.2
                        * (0.30 + 1.20 * at.permeability)
                        * (0.35 + 0.65 * at.mountain_relief)
                }
            }
            LakeForm::ThermalSpring => {
                if at.geothermal_heat < 0.18 {
                    0.0
                } else {
                    (1.0 - 2.1 * at.great).max(0.08) * 4.2 * at.geothermal_heat
                }
            }
        }
    }
}

pub static LAKE_FORMS: Catalogue<LakeFormFacts> = Catalogue {
    id: "lakeForms",
    name: "Lakes, tarns, salt pans, and springs",
    about: "Basin lakes, alpine cirque tarns, glacial kettle ponds, cutoff oxbow pools, arid salt pans, and cold or thermal springs.",
    items: &[
        LakeFormFacts {
            entry: Entry::new(LakeForm::BasinLake, "Basin lake").about(
                "A perennial open or closed basin lake filling a structural or scoured depression.",
            ),
            layer: "lakes",
            published_kind: "lake",
            landmark: true,
            decomposes: false,
            open_water: true,
            elongation: 1.55,
            bowl_depth_share: 0.08,
        },
        LakeFormFacts {
            entry: Entry::new(LakeForm::CirqueTarn, "Cirque tarn").about(
                "A cold rock-rimmed mountain lake impounded behind a glacially plucked cirque threshold.",
            ),
            layer: "lakes",
            published_kind: "lake",
            landmark: true,
            decomposes: false,
            open_water: true,
            elongation: 1.30,
            bowl_depth_share: 0.14,
        },
        LakeFormFacts {
            entry: Entry::new(LakeForm::KettlePond, "Kettle pond").about(
                "A moraine- or till-pitted glacial hollow holding clear standing water and satellite pools.",
            ),
            layer: "lakes",
            published_kind: "lake",
            landmark: false,
            decomposes: true,
            open_water: true,
            elongation: 1.40,
            bowl_depth_share: 0.10,
        },
        LakeFormFacts {
            entry: Entry::new(LakeForm::OxbowPool, "Oxbow pool").about(
                "A crescentic cutoff meander loop standing beside a low-gradient alluvial river.",
            ),
            layer: "lakes",
            published_kind: "lake",
            landmark: false,
            decomposes: false,
            open_water: true,
            elongation: 2.80,
            bowl_depth_share: 0.07,
        },
        LakeFormFacts {
            entry: Entry::new(LakeForm::PlayaPan, "Playa salt pan").about(
                "An arid closed basin floor encrusted with evaporite salts where seasonal runoff dries.",
            ),
            layer: "lakes",
            published_kind: "salt-pan",
            landmark: false,
            decomposes: false,
            open_water: false,
            elongation: 1.50,
            bowl_depth_share: 0.03,
        },
        LakeFormFacts {
            entry: Entry::new(LakeForm::HeadwaterSpring, "Groundwater spring").about(
                "A perennial groundwater emergence at a permeable rock contact or valley head.",
            ),
            layer: "rivers",
            published_kind: "spring",
            landmark: false,
            decomposes: false,
            open_water: false,
            elongation: 1.0,
            bowl_depth_share: 0.05,
        },
        LakeFormFacts {
            entry: Entry::new(LakeForm::ThermalSpring, "Geothermal hot spring").about(
                "A steaming mineral-rich spring warmed by nearby volcanic or magmatic heat.",
            ),
            layer: "rivers",
            published_kind: "spring",
            landmark: true,
            decomposes: true,
            open_water: false,
            elongation: 1.0,
            bowl_depth_share: 0.06,
        },
    ],
};

// ---------------------------------------------------------------------------
// 2. Persisted Domain Payload (`LakeDomain`) & Articulated Ground
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LakeDomain {
    pub form: LakeForm,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub stage_m: f64,
    pub depth_m: f64,
    pub saline: bool,
    pub thermal_cause: Option<Id>,
    pub thermal_strength: f64,
}

impl LakeDomain {
    fn tract() -> Self {
        Self {
            form: LakeForm::KettlePond,
            half_length_m: 0.,
            half_width_m: 0.,
            bearing_rad: 0.,
            stage_m: 0.,
            depth_m: 0.,
            saline: false,
            thermal_cause: None,
            thermal_strength: 0.,
        }
    }

    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }
}

/// Physical basin earthworks, realized [`Lake`] body, or `spring` / `salt-pan` [`HydroFeature`].
pub struct LakeGround {
    pub place_id: Id,
    pub lake: Option<Lake>,
    pub feature: Option<HydroFeature>,
    pub earthworks: Vec<(Earthwork, EarthworkPiece)>,
}

pub struct LakeZoneSpec {
    pub id: Id,
    pub support: Geometry,
    pub glaciated: f64,
    pub intensity: f64,
}

pub struct LakeContext<'a, 'd> {
    pub domain: &'a Domain<'d>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub lakes_control: f64,
    pub zones: Vec<LakeZoneSpec>,
    pub reaches: &'a [Reach],
    pub known_lakes: &'a [Lake],
    pub known_pans: Vec<HydroFeature>,
    pub known_springs: Vec<HydroFeature>,
    pub parent: Option<&'a SubjectSet<LakeDomain>>,
}

// ---------------------------------------------------------------------------
// 3. The `Lakes` Family
// ---------------------------------------------------------------------------

const STANDING_WATER_TRACT: &str = "standing-water-tract";
const LAKE_GROUND_SHARE: f64 = 0.016;
const LAKE_CONCENTRATION: f64 = 0.60;
const LAKE_CLUSTERING: f64 = 0.45;
const LAKE_SPACING_SHARE: f64 = 0.042;
const MIN_LAKE_SPACING_M: f64 = 42.;
const LAKE_SEARCH_SHARE: f64 = 0.14;
const MIN_LAKE_LN_KM2: f64 = -9.2;
const MAX_LAKE_LN_KM2: f64 = 4.6;
const KETTLE_CONSTITUENT_SHARE: f64 = 0.25;
const SITE_CANDIDATES: usize = 8;

fn lake_axes(ground_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let hw = (ground_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(3.5);
    (hw * e, hw)
}

fn oval_reach(dir: Point, strike_rad: f64, along_m: f64, across_m: f64) -> f64 {
    let (sin, cos) = strike_rad.sin_cos();
    let (on, off) = (dir[0] * cos + dir[1] * sin, dir[1] * cos - dir[0] * sin);
    along_m * across_m / (across_m * on).hypot(along_m * off).max(f64::MIN_POSITIVE)
}

fn oxbow_arc(center: Point, bearing_rad: f64, half_span_m: f64, bow_sign: f64) -> Geometry {
    let (s, c) = bearing_rad.sin_cos();
    let coords: Vec<Position> = (-4..=4)
        .map(|k| {
            let t = f64::from(k) / 4.;
            let along = t * half_span_m;
            let across = bow_sign * half_span_m * 0.62 * (1. - t * t);
            Position::xy(
                center[0] + along * c - across * s,
                center[1] + along * s + across * c,
            )
        })
        .collect();
    Geometry::LineString {
        coordinates: coords,
    }
}

struct AlluvialReach {
    line: Geometry,
    bounds: Bounds,
    width_m: f64,
}

struct SampledLakeSite {
    setting: LakeSetting,
    thermal: Option<(Id, f64)>,
    corridor_bearing: f64,
}

struct Lakes<'a, 'd> {
    domain: &'a Domain<'d>,
    scale: ScaleContext,
    seed: u64,
    lakes_control: f64,
    zones: &'a [LakeZoneSpec],
    corridors: Vec<AlluvialReach>,
}

impl<'a, 'd> Lakes<'a, 'd> {
    fn new(ctx: &'a LakeContext<'a, 'd>) -> Self {
        let corridors = ctx
            .reaches
            .iter()
            .filter(|r| r.perennial && r.slope < 0.006 && r.width_m >= 4.)
            .map(|r| AlluvialReach {
                bounds: geometry_bounds(&r.geometry),
                line: r.geometry.clone(),
                width_m: r.width_m,
            })
            .collect();
        Self {
            domain: ctx.domain,
            scale: ctx.scale,
            seed: ctx.seed,
            lakes_control: ctx.lakes_control,
            zones: &ctx.zones,
            corridors,
        }
    }

    fn kernel(&self) -> &'d dyn SpatialKernel {
        self.domain.kernel
    }

    fn corridor_affinity(&self, p: Point) -> (f64, f64) {
        let mut best = 0.0_f64;
        let mut bearing = 0.0_f64;
        for c in &self.corridors {
            let reach_m = (c.width_m * 14.).max(120.);
            let window = Bounds(
                p[0] - reach_m,
                p[1] - reach_m,
                p[0] + reach_m,
                p[1] + reach_m,
            );
            if !intersects(c.bounds, window) {
                continue;
            }
            if let Some((_, frac, dist)) = project_onto_line(&c.line, p) {
                if dist <= reach_m && dist >= c.width_m * 0.9 {
                    let score = (1. - dist / reach_m).clamp(0., 1.);
                    if score > best {
                        best = score;
                        if let Some((_, dir)) = sample_line_fraction(&c.line, frac) {
                            bearing = dir[1].atan2(dir[0]);
                        }
                    }
                }
            }
        }
        (best, bearing)
    }

    fn setting_at(
        &self,
        p: Point,
        ground_km2: f64,
        zone_glaciated: f64,
    ) -> Result<SampledLakeSite, String> {
        let site = (self.domain.sample)(p)?;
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
        let slope = ((h_xp - h_xn).hypot(h_yp - h_yn) / (2. * probe) / 0.14).clamp(0., 1.);
        let (alluvial_corridor, corridor_bearing) = self.corridor_affinity(p);
        let aridity = ((520. - site.climate.rainfall_mm_year) / 480.).clamp(0., 1.);
        let thermal = self
            .domain
            .presences
            .strongest(self.kernel(), EffectMedium::Heat, p)?
            .filter(|&(_, strength)| strength >= 0.18);
        let geothermal_heat = thermal.map_or(0., |(_, s)| s.clamp(0., 1.));
        let ln_area = ground_km2.max(1e-6).ln();
        let great =
            ((ln_area - MIN_LAKE_LN_KM2) / (MAX_LAKE_LN_KM2 - MIN_LAKE_LN_KM2)).clamp(0., 1.);
        Ok(SampledLakeSite {
            setting: LakeSetting {
                glaciated: zone_glaciated.clamp(0., 1.),
                mountain_relief: slope,
                alluvial_corridor,
                aridity,
                permeability: site.permeability.clamp(0., 1.),
                geothermal_heat,
                great,
            },
            thermal,
            corridor_bearing,
        })
    }

    fn build_occurrence(
        &self,
        facts: &LakeFormFacts,
        _id: Id,
        (at, anchor): (Point, CarrierAnchor),
        (half_len_m, half_wid_m, bearing_rad): (f64, f64, f64),
        thermal: Option<(Id, f64)>,
    ) -> Result<Occurrence<LakeDomain>, String> {
        let stage_m = self.domain.height_at(at, self.scale.detail_m)?.max(0.5);
        let depth_m = (half_wid_m * facts.bowl_depth_share).clamp(1.2, 65.);
        let extent_m = 2. * half_wid_m;
        let mut radii = Radii::of_extent(extent_m);
        if facts.decomposes {
            radii = radii.with_constituents(KETTLE_CONSTITUENT_SHARE * extent_m);
        }
        Ok(Occurrence {
            kind: facts.published_kind.into(),
            at,
            geometry: point(at),
            anchor,
            stretch: None,
            radii,
            salience: if facts.landmark || thermal.is_some() {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            domain: LakeDomain {
                form: facts.entry.key,
                half_length_m: half_len_m,
                half_width_m: half_wid_m,
                bearing_rad,
                stage_m,
                depth_m,
                saline: facts.entry.key == LakeForm::PlayaPan,
                thermal_cause: thermal.map(|(c, _)| c),
                thermal_strength: thermal.map_or(0., |(_, s)| s),
            },
        })
    }

    fn known_lake(&self, lake: &Lake) -> Result<Subject<LakeDomain>, String> {
        let area_m2 = self.kernel().area(&lake.geometry)?.max(100.);
        let hw = (area_m2 / (PI * 1.5)).sqrt().max(12.);
        let hl = hw * 1.5;
        let b = self.kernel().bounds(&lake.geometry)?;
        let center = [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)];
        let roles = RoleSet::default()
            .with_locus(center, 0.)
            .with_body(Body::new(lake.geometry.clone(), hw));
        Ok(Subject::new(
            lake.id,
            "lake",
            lake.geometry.clone(),
            LakeDomain {
                form: LakeForm::BasinLake,
                half_length_m: hl,
                half_width_m: hw,
                bearing_rad: 0.,
                stage_m: lake.stage_m,
                depth_m: (lake.stage_m - lake.bed_m).max(1.5),
                saline: lake.saline,
                thermal_cause: None,
                thermal_strength: 0.,
            },
        )
        .with_roles(roles)
        .with_radii(Radii::of_extent(2. * hw))
        .with_articulated(true)
        .with_authority(Authority::Generated)
        .with_salience(Salience::Landmark))
    }

    fn known_feature(
        &self,
        f: &HydroFeature,
        form: LakeForm,
    ) -> Result<Subject<LakeDomain>, String> {
        let b = self.kernel().bounds(&f.geometry)?;
        let center = [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)];
        let area_m2 = self.kernel().area(&f.geometry)?.max(36.);
        let hw = (area_m2 / PI).sqrt().max(4.);
        let thermal_cause = f.subject.relations.iter().find_map(|rel| match rel {
            SemanticRelation::ManifestationOf { cause } => Some(*cause),
            _ => None,
        });
        let thermal_strength = f
            .attributes
            .get("thermalStrength")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.);
        let mut roles = RoleSet::default().with_locus(center, 0.);
        let is_poly = matches!(
            f.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        );
        if is_poly {
            roles = roles.with_body(Body::new(f.geometry.clone(), hw));
        }
        let mut subj = Subject::new(
            f.id,
            form.item().published_kind,
            f.geometry.clone(),
            LakeDomain {
                form,
                half_length_m: hw,
                half_width_m: hw,
                bearing_rad: 0.,
                stage_m: self.domain.height_at(center, self.scale.detail_m)?,
                depth_m: 1.5,
                saline: form == LakeForm::PlayaPan,
                thermal_cause,
                thermal_strength,
            },
        )
        .with_roles(roles)
        .with_radii(Radii::of_extent(2. * hw))
        .with_articulated(true)
        .with_authority(Authority::Generated)
        .with_salience(if form.item().landmark || thermal_cause.is_some() {
            Salience::Landmark
        } else {
            Salience::Subordinate
        });
        if let Some(cause) = thermal_cause {
            subj.relations
                .push(SemanticRelation::ManifestationOf { cause });
        }
        Ok(subj)
    }
}

impl Family for Lakes<'_, '_> {
    type Domain = LakeDomain;
    type Ground = LakeGround;
    const KEY: FamilyKey = FamilyKey::Lakes;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<LakeDomain>>, String> {
        if self.lakes_control <= 0. {
            return Ok(Vec::new());
        }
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
            let spacing_m = (LAKE_SPACING_SHARE * span_m).max(MIN_LAKE_SPACING_M);
            let budget_km2 = LAKE_GROUND_SHARE
                * (0.35 + 1.15 * self.lakes_control)
                * z.intensity.clamp(0.15, 2.2)
                * (area_m2 / 1e6);
            if budget_km2 <= 0. {
                continue;
            }
            let mut dom = LakeDomain::tract();
            dom.thermal_strength = z.glaciated.clamp(0., 1.);
            out.push(DistributionSpec {
                id: Id::v5(z.id, b"standing-water-tract"),
                kind: STANDING_WATER_TRACT.into(),
                distribution: Distribution::new(z.support.clone(), budget_km2, spacing_m)
                    .with_uncertainty(LAKE_SEARCH_SHARE * span_m)
                    .with_character(LAKE_CONCENTRATION, LAKE_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: dom,
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<LakeDomain>, magnitude: f64) -> Radii {
        let (_, hw) = lake_axes(magnitude, 1.45);
        Radii::of_extent(2. * hw)
    }

    fn sites(&self, search: &Search<'_, LakeDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let scatter = Chance::for_seed(self.seed, "lakes.sites")
            .about(&at[0].to_bits().to_le_bytes())
            .about(&at[1].to_bits().to_le_bytes());
        let spread = within_m.min(self.scale.span_m * 0.35);
        let mut out = Vec::new();
        for k in 0..SITE_CANDIDATES {
            let draw = scatter.nth(k as i32);
            let a = draw.angle([0., 0.]);
            let r = spread * draw.unit([1., 0.]).sqrt();
            let pt = [at[0] + r * a.cos(), at[1] + r * a.sin()];
            if !self.domain.holds(pt)
                || self.domain.coast(pt)? <= (self.scale.detail_m * 1.5).max(8.)
            {
                continue;
            }
            let h = self.domain.height_at(pt, self.scale.detail_m)?;
            if h <= 0.5 {
                continue;
            }
            let (corr_score, corr_bearing) = self.corridor_affinity(pt);
            let heat = self
                .domain
                .presences
                .strongest(self.kernel(), EffectMedium::Heat, pt)?
                .map_or(0., |(_, s)| s);
            let bearing = if corr_score > 0.2 {
                corr_bearing
            } else {
                draw.angle([2., 0.])
            };
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight: 0.45 + 1.15 * corr_score + 1.45 * heat,
                bearing_rad: bearing,
            });
        }
        Ok(out)
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<LakeDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<LakeDomain>, String> {
        let zone_glaciated = distribution.domain.thermal_strength;
        let SampledLakeSite {
            setting,
            thermal,
            corridor_bearing: corr_bearing,
        } = self.setting_at(site.point, magnitude, zone_glaciated)?;
        let facts = draw_weighed(&LAKE_FORMS, self.seed, "lake.form", id, &setting)
            .unwrap_or(LakeForm::HeadwaterSpring.item());
        let (half_len_m, half_wid_m) = lake_axes(magnitude, facts.elongation);
        let bearing = if facts.entry.key == LakeForm::OxbowPool && setting.alluvial_corridor > 0.1 {
            corr_bearing
        } else {
            site.bearing_rad
        };
        self.build_occurrence(
            facts,
            id,
            (site.point, CarrierAnchor::Free),
            (half_len_m, half_wid_m, bearing),
            thermal,
        )
    }

    fn settle(&self, subject: &mut Subject<LakeDomain>, site: &Site) -> Result<(), String> {
        subject.domain.bearing_rad = site.bearing_rad;
        subject.domain.stage_m = self
            .domain
            .height_at(site.point, self.scale.detail_m)?
            .max(0.5);
        if matches!(subject.geometry, Geometry::Point { .. }) {
            subject.geometry = point(site.point);
        }
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<LakeDomain>,
    ) -> Result<Articulation<LakeGround>, String> {
        let center = subject.locus_point();
        if !self.domain.holds(center) || self.domain.coast(center)? <= 0. {
            return Ok(Articulation::default());
        }
        if let Some(cause) = subject.domain.thermal_cause {
            if !subject
                .relations
                .iter()
                .any(|r| matches!(r, SemanticRelation::ManifestationOf { .. }))
            {
                subject
                    .relations
                    .push(SemanticRelation::ManifestationOf { cause });
            }
        }
        let d = &subject.domain;
        let facts = d.form.item();
        let edge = Edge::of_body(
            self.seed ^ 0x1a4e_5b0d,
            "lake and spring ground",
            d.half_width_m,
            self.scale.grain_m(d.half_width_m),
        );

        if matches!(d.form, LakeForm::HeadwaterSpring | LakeForm::ThermalSpring) {
            let geom = point(center);
            subject.geometry = geom.clone();
            let mut feat = HydroFeature::new(
                subject.place_id,
                "rivers",
                "spring",
                geom.clone(),
                subject.place_id,
            );
            if d.thermal_cause.is_some() {
                feat.attributes.insert("thermal".into(), json!(true));
                feat.attributes
                    .insert("thermalStrength".into(), json!(d.thermal_strength));
            }
            feat.subject = subject.to_meta();
            let alcove = EarthworkPiece {
                axis: geom,
                radius_m: d.half_width_m.clamp(3., 24.),
                displacement_m: -d.depth_m.clamp(0.6, 4.5),
            };
            return Ok(Articulation {
                body: None,
                ground: vec![LakeGround {
                    place_id: subject.place_id,
                    lake: None,
                    feature: Some(feat),
                    earthworks: vec![(Earthwork::ChannelBed, alcove)],
                }],
            });
        }

        let poly = if d.form == LakeForm::OxbowPool {
            let roll = Chance::for_seed(self.seed, "oxbow.bow").about(&subject.place_id.to_bytes());
            let sign = if roll.unit([0., 0.]) < 0.5 { 1. } else { -1. };
            let arc = oxbow_arc(center, d.bearing_rad, d.half_length_m, sign);
            corridor_by_share(
                self.kernel(),
                &arc,
                &|share| d.half_width_m * (0.45 + 0.55 * (PI * share).sin()),
                &edge,
            )?
            .and_then(|g| self.domain.clip(&g).ok().flatten())
        } else {
            let reach =
                |dir: Point| oval_reach(dir, d.bearing_rad, d.half_length_m, d.half_width_m);
            halo(self.kernel(), center, &reach, &edge)?
                .and_then(|g| self.domain.clip(&g).ok().flatten())
        };
        let Some(poly) = poly else {
            return Ok(Articulation::default());
        };
        subject.geometry = poly.clone();
        let body = Some(Body::new(poly.clone(), d.half_width_m));
        let earthworks = vec![(
            Earthwork::ChannelBed,
            EarthworkPiece {
                axis: poly.clone(),
                radius_m: (0.45 * d.half_width_m).max(6.),
                displacement_m: -d.depth_m,
            },
        )];

        if facts.open_water {
            let stage_m = self.domain.height_at(center, self.scale.detail_m)?.max(0.5);
            let lake = Lake {
                id: subject.place_id,
                geometry: poly,
                stage_m,
                bed_m: stage_m - d.depth_m,
                outlet: Outlet {
                    id: subject.place_id,
                    kind: OutletKind::ClosedBasin,
                    position: center,
                },
                spill: None,
                saline: d.saline,
                crater: false,
            };
            Ok(Articulation {
                body,
                ground: vec![LakeGround {
                    place_id: subject.place_id,
                    lake: Some(lake),
                    feature: None,
                    earthworks,
                }],
            })
        } else {
            let mut pan = HydroFeature::new(
                subject.place_id,
                "lakes",
                "salt-pan",
                poly,
                subject.place_id,
            );
            pan.subject = subject.to_meta();
            Ok(Articulation {
                body,
                ground: vec![LakeGround {
                    place_id: subject.place_id,
                    lake: None,
                    feature: Some(pan),
                    earthworks,
                }],
            })
        }
    }

    fn decompose(
        &self,
        whole: &Subject<LakeDomain>,
    ) -> Result<Vec<Occurrence<LakeDomain>>, String> {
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
        let roll =
            Chance::for_seed(self.seed, "lakes.satellites").about(&whole.place_id.to_bytes());
        let arc_center = whole.domain.bearing_rad + roll.signed([0., 0.]) * PI;
        let sector: Vec<Point> = (0..5)
            .map(|i| {
                let a = arc_center + (i as f64 / 4. - 0.5) * 1.6;
                let dir = [a.cos(), a.sin()];
                let r = (1.35 + 0.35 * roll.unit([i as f64, 2.]))
                    * oval_reach(dir, whole.domain.bearing_rad, hl, hw);
                [center[0] + r * dir[0], center[1] + r * dir[1]]
            })
            .collect();
        let segs = vec![NetworkSegment {
            id: Id::v5(whole.place_id, b"satellite-arc"),
            points: sector,
            weight: 1.0,
        }];
        let spacing_m = (1.45 * hw).max(18.);
        let organized = organize_on_network(
            &segs,
            &Occupied::new(),
            &NetworkOrganizeSpec {
                seed: self.seed ^ (whole.place_id.0 as u64),
                purpose: "kettle and thermal spring satellites",
                sample_step_m: 0.35 * spacing_m,
                along_strike_spacing_m: spacing_m,
                cross_strike_spacing_m: 1.4 * spacing_m,
                junction_boost: 0.1,
                min_score: 0.35,
            },
            &|pt, _| {
                if !self.domain.holds(pt) || self.domain.coast(pt)? <= 6. {
                    return Ok(0.);
                }
                Ok(0.85)
            },
        )?;
        let part_facts = match whole.domain.form {
            LakeForm::ThermalSpring => LakeForm::ThermalSpring.item(),
            _ => LakeForm::KettlePond.item(),
        };
        let thermal = whole
            .domain
            .thermal_cause
            .map(|c| (c, whole.domain.thermal_strength));
        let mut parts = Vec::new();
        for (n, site) in organized.sites.into_iter().enumerate() {
            let nr = roll.nth(20 + n as i32);
            let sub_hw = (hw * nr.between([0., 0.], [0.25, 0.42])).max(3.5);
            let sub_hl = sub_hw * part_facts.elongation;
            let (dx, dy) = (site.point[0] - center[0], site.point[1] - center[1]);
            parts.push(self.build_occurrence(
                part_facts,
                Id::v5(whole.place_id, &(n as u64).to_le_bytes()),
                (
                    site.point,
                    CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone: BodyZone::Flank,
                        azimuth_rad: dy.atan2(dx),
                        radial_share: dx.hypot(dy) / hw.max(1.),
                    },
                ),
                (sub_hl, sub_hw, site.strike[1].atan2(site.strike[0])),
                thermal,
            )?);
        }
        Ok(parts)
    }

    fn effects(&self, _: &Subject<LakeDomain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<LakeDomain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<LakeDomain>) -> f64 {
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

pub(super) struct ResolvedLakes {
    pub set: SubjectSet<LakeDomain>,
    pub ground: Vec<LakeGround>,
}

pub(super) fn resolve_lakes(ctx: LakeContext<'_, '_>) -> Result<ResolvedLakes, String> {
    let family = Lakes::new(&ctx);
    let mut known = Vec::new();
    for lake in ctx.known_lakes {
        let held = match ctx.parent {
            Some(set) => set.get(lake.id)?.is_some(),
            None => false,
        };
        if !held {
            known.push(family.known_lake(lake)?);
        }
    }
    for pan in &ctx.known_pans {
        let held = match ctx.parent {
            Some(set) => set.get(pan.id)?.is_some(),
            None => false,
        };
        if !held {
            known.push(family.known_feature(pan, LakeForm::PlayaPan)?);
        }
    }
    for sp in &ctx.known_springs {
        let held = match ctx.parent {
            Some(set) => set.get(sp.id)?.is_some(),
            None => false,
        };
        if !held {
            let form = if sp
                .attributes
                .get("thermal")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                LakeForm::ThermalSpring
            } else {
                LakeForm::HeadwaterSpring
            };
            known.push(family.known_feature(sp, form)?);
        }
    }
    let resolved = resolve(&family, ctx.domain.kernel, ctx.scale, ctx.parent, known)?;
    Ok(ResolvedLakes {
        set: resolved.set,
        ground: resolved.ground,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        hydrology::{Detail, HydroClimate, Site as HydroSite},
        resolution::Presences,
    };
    use atlas_map::regions::rectangle;
    use atlas_publication::identity::Lineage;
    use atlas_spatial::geometry::NativeGeos;
    use std::rc::Rc;

    #[test]
    fn glaciated_and_heated_ground_localizes_tarns_oxbows_and_thermal_springs() {
        let k = NativeGeos::new(0.01).unwrap();
        let bounds = Bounds(0., 0., 16_000., 16_000.);
        let volcano_id = Id::from_name("test-volcano");
        let mut heat_host = Subject::new(volcano_id, "volcano", point([8_000., 8_000.]), 0_u8);
        heat_host.roles.effects.push(Effect::new(
            EffectMedium::Heat,
            [8_000., 8_000.],
            6_500.,
            0.92,
        ));
        let heat_set = SubjectSet::from_subjects(vec![heat_host]);
        let presences = Rc::new(Presences::gather([heat_set
            .presences(FamilyKey::Volcanics)
            .unwrap()]));

        let dom = Domain {
            kernel: &k,
            bounds,
            outline: rectangle(bounds),
            spacing: 80.,
            adaptive: 1,
            scale: crate::scale::ScaleContext::from_lengths(bounds, 80., 1, false, true),
            lineage: Lineage::of_world(23),
            detail: Detail::Region,
            wrap: None,
            protected: vec![],
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            presences,
            sample: Box::new(|p| {
                Ok(HydroSite {
                    height: 320. + p[0] * 0.006,
                    coast: 40_000.,
                    permeability: 0.72,
                    climate: HydroClimate {
                        temperature_c: 8.,
                        seasonal_range_c: 9.,
                        rainfall_mm_year: 1_250.,
                        ..Default::default()
                    },
                    ..Default::default()
                })
            }),
        };

        let resolved = resolve_lakes(LakeContext {
            domain: &dom,
            scale: ScaleContext::from_lengths(bounds, 80., 1, false, true),
            seed: 53,
            lakes_control: 0.75,
            zones: vec![LakeZoneSpec {
                id: Id::from_name("glaciated-volcanic-basin"),
                support: rectangle(Bounds(1_500., 1_500., 14_500., 14_500.)),
                glaciated: 0.85,
                intensity: 1.35,
            }],
            reaches: &[],
            known_lakes: &[],
            known_pans: vec![],
            known_springs: vec![],
            parent: None,
        })
        .unwrap();

        let subjects: Vec<_> = resolved
            .set
            .all()
            .unwrap()
            .into_iter()
            .filter(|s| !s.is_distribution())
            .collect();
        assert!(!subjects.is_empty(), "expected localized lakes and springs");
        assert!(
            subjects.iter().any(|s| {
                s.kind == "spring"
                    && s.relations.iter().any(|r| {
                        matches!(r, SemanticRelation::ManifestationOf { cause } if *cause == volcano_id)
                    })
            }),
            "springs inside volcanic Heat presence must carry ManifestationOf link to the volcano"
        );
        assert!(
            resolved.ground.iter().any(|g| g.lake.is_some()),
            "glaciated zone must articulate open-water tarn/kettle Lake bodies with excavated bowls"
        );
    }
}
