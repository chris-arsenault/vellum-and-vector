//! Highland ice caps, valley glacier tongues, cirque amphitheatres, and terminal moraines:
//! the `Glaciers` [`Family`] of [`crate::resolution`].
//!
//! Cold accumulation massifs and formerly glaciated mountain spines open aggregate [`Distribution`]s
//! measured in square kilometres of glacial ice, cirque, and moraine ground. Macro highland
//! `ice-cap` domes and valley `glacier` stems claim their footprint first; [`resolve`] localizes
//! smaller alpine valley tongues, headwall `cirque` bowls, and crescentic `moraine` ridges across
//! scales, articulates U-shaped trough carving and raised moraine earthworks **once**, and
//! decomposes ice caps and valley glaciers into `PartOf` outlet tongues, cirques, and moraines.
use super::{point, trace, Domain, Earthwork, HydroFeature, Meltwater};
use crate::{
    chance::Chance,
    forming::{corridor, corridor_by_share, halo, Edge},
    resolution::{
        carve_valley_corridor, draw_weighed, resolve, Articulation, Authority, Body, BodyZone,
        CarrierAnchor, Distribution, DistributionSpec, EarthworkPiece, Effect, Family, FamilyKey,
        Occurrence, Radii, RoleSet, Salience, Search, SemanticRelation, Site, Subject, SubjectSet,
        ValleyProfile,
    },
    scale::ScaleContext,
    spatial::{intersects, mix, Point},
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{spatial::SpatialKernel, Geometry, Id};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::f64::consts::PI;

// ---------------------------------------------------------------------------
// 1. Catalogue of Glacier & Glacial Landform Habits (`GLACIER_FORMS`)
// ---------------------------------------------------------------------------

/// Morphological habit of a glacial ice body or sculpted alpine glacial landform.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum GlacierForm {
    IceCapDome,
    ValleyGlacier,
    CirqueAmphitheatre,
    TerminalMoraine,
}

/// Catalogue properties of one [`GlacierForm`] in [`GLACIER_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GlacierFormFacts {
    #[serde(flatten)]
    pub entry: Entry<GlacierForm>,
    pub layer: &'static str,
    pub published_kind: &'static str,
    pub landmark: bool,
    pub decomposes: bool,
    pub elongation: f64,
    pub incision_share: f64,
    pub deposition_share: f64,
}

impl GlacierForm {
    pub const ALL: [Self; 4] = [
        Self::IceCapDome,
        Self::ValleyGlacier,
        Self::CirqueAmphitheatre,
        Self::TerminalMoraine,
    ];
}

impl CatalogueKey for GlacierForm {
    type Item = GlacierFormFacts;
    fn catalogue() -> &'static Catalogue<GlacierFormFacts> {
        &GLACIER_FORMS
    }
}
impl Closed for GlacierForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for GlacierFormFacts {
    type Key = GlacierForm;
    fn entry(&self) -> &Entry<GlacierForm> {
        &self.entry
    }
}

/// Physical snow-balance, relief, and scale readings weighed when drawing a [`GlacierForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GlacierSetting {
    /// Active perennial snow/ice balance in `[0, 1]`.
    pub active_ice: f64,
    /// Relict glacial cooling scar intensity in `[0, 1]`.
    pub relict_ice: f64,
    /// Local mountain slope / headwall steepness in `[0, 1]`.
    pub relief_slope: f64,
    /// Normalized log-area size share in `[0, 1]`.
    pub great: f64,
}

impl Inputs for GlacierSetting {
    fn typical() -> Self {
        Self {
            active_ice: 0.55,
            relict_ice: 0.65,
            relief_slope: 0.45,
            great: 0.45,
        }
    }
}

impl Weighed<GlacierSetting> for GlacierFormFacts {
    fn weight(&self, at: &GlacierSetting) -> f64 {
        match self.entry.key {
            GlacierForm::IceCapDome => 0.0,
            GlacierForm::ValleyGlacier => {
                if at.active_ice < 0.12 {
                    0.0
                } else {
                    (at.great - 0.18).max(0.)
                        * 3.2
                        * at.active_ice
                        * (0.35 + 1.15 * at.relief_slope)
                }
            }
            GlacierForm::CirqueAmphitheatre => {
                let ice = at.active_ice.max(at.relict_ice);
                (1.0 - 0.70 * at.great).max(0.08) * ice * (0.30 + 1.45 * at.relief_slope)
            }
            GlacierForm::TerminalMoraine => {
                let ice = at.active_ice.max(at.relict_ice);
                (1.0 - 0.75 * at.great).max(0.08) * ice * (1.20 - 0.65 * at.relief_slope).max(0.2)
            }
        }
    }
}

pub static GLACIER_FORMS: Catalogue<GlacierFormFacts> = Catalogue {
    id: "glacierForms",
    name: "Glacier and alpine ice forms",
    about: "Highland ice caps, flowing valley glacier tongues, headwall cirque bowls, and terminal moraine arcs.",
    items: &[
        GlacierFormFacts {
            entry: Entry::new(GlacierForm::IceCapDome, "Highland ice cap").about(
                "A broad dome of perennial highland ice feeding radiating valley outlet tongues.",
            ),
            layer: "ice",
            published_kind: "ice-cap",
            landmark: true,
            decomposes: false,
            elongation: 1.35,
            incision_share: 0.04,
            deposition_share: 0.0,
        },
        GlacierFormFacts {
            entry: Entry::new(GlacierForm::ValleyGlacier, "Valley glacier").about(
                "A river of alpine ice descending a U-shaped trough to an ablating meltwater snout.",
            ),
            layer: "ice",
            published_kind: "glacier",
            landmark: true,
            decomposes: true,
            elongation: 3.8,
            incision_share: 0.14,
            deposition_share: 0.0,
        },
        GlacierFormFacts {
            entry: Entry::new(GlacierForm::CirqueAmphitheatre, "Cirque amphitheatre").about(
                "A steep-backed armchair rock basin scooped into a mountain headwall by rotational ice plucking.",
            ),
            layer: "geology",
            published_kind: "cirque",
            landmark: true,
            decomposes: false,
            elongation: 1.25,
            incision_share: 0.18,
            deposition_share: 0.0,
        },
        GlacierFormFacts {
            entry: Entry::new(GlacierForm::TerminalMoraine, "Moraine ridge").about(
                "An arcuate embankment of unsorted glacial till pushed up across a valley snout or flank.",
            ),
            layer: "geology",
            published_kind: "moraine",
            landmark: false,
            decomposes: false,
            elongation: 2.6,
            incision_share: 0.0,
            deposition_share: 0.09,
        },
    ],
};

// ---------------------------------------------------------------------------
// 2. Persisted Domain Payload (`GlacierDomain`) & Articulated Ground
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlacierDomain {
    pub form: GlacierForm,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub active: bool,
    pub spine: Vec<Point>,
    pub annual_melt_m3: f64,
}

impl GlacierDomain {
    fn tract(active: bool) -> Self {
        Self {
            form: GlacierForm::CirqueAmphitheatre,
            half_length_m: 0.,
            half_width_m: 0.,
            bearing_rad: 0.,
            active,
            spine: Vec::new(),
            annual_melt_m3: 0.,
        }
    }

    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }
}

/// Physical earthwork & hydro-record payload returned once upon `Glaciers::articulate`.
pub struct GlacierGround {
    pub place_id: Id,
    pub feature: HydroFeature,
    pub earthworks: Vec<(Earthwork, EarthworkPiece)>,
    pub meltwater: Option<Meltwater>,
}

/// One glaciated massif or relict mountain zone offering aggregate glacial budget.
pub struct GlacierZoneSpec {
    pub id: Id,
    pub support: Geometry,
    pub active: bool,
    pub intensity: f64,
}

/// Known macro ice cap or valley glacier stem already traced on the mass-balance mesh.
pub struct KnownGlacierSpec {
    pub id: Id,
    pub form: GlacierForm,
    pub geometry: Geometry,
    pub half_width_m: f64,
    pub spine: Vec<Point>,
    pub active: bool,
    pub annual_melt_m3: f64,
    pub pinned: bool,
}

pub struct GlacierContext<'a, 'd> {
    pub domain: &'a Domain<'d>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub density: f64,
    pub freezing_c: f64,
    pub glacial_cooling_c: f64,
    pub zones: Vec<GlacierZoneSpec>,
    pub known: Vec<KnownGlacierSpec>,
    pub parent: Option<&'a SubjectSet<GlacierDomain>>,
}

// ---------------------------------------------------------------------------
// 3. The `Glaciers` Family
// ---------------------------------------------------------------------------

const GLACIAL_TRACT: &str = "glacial-tract";
const GLACIER_GROUND_SHARE: f64 = 0.085;
const GLACIER_CONCENTRATION: f64 = 0.68;
const GLACIER_CLUSTERING: f64 = 0.44;
const GLACIER_SPACING_SHARE: f64 = 0.075;
const MIN_GLACIER_SPACING_M: f64 = 90.;
const GLACIER_SEARCH_SHARE: f64 = 0.16;
const MIN_GLACIER_LN_KM2: f64 = -5.5;
const MAX_GLACIER_LN_KM2: f64 = 7.8;
const GLACIER_CONSTITUENT_SHARE: f64 = 0.24;
const SITE_CANDIDATES: usize = 8;

fn glacier_axes(ground_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let hw = (ground_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(12.);
    (hw * e, hw)
}

fn oval_reach(dir: Point, strike_rad: f64, along_m: f64, across_m: f64) -> f64 {
    let (sin, cos) = strike_rad.sin_cos();
    let (on, off) = (dir[0] * cos + dir[1] * sin, dir[1] * cos - dir[0] * sin);
    along_m * across_m / (across_m * on).hypot(along_m * off).max(f64::MIN_POSITIVE)
}

fn moraine_arc(center: Point, bearing_rad: f64, half_span_m: f64) -> Vec<Point> {
    let (s, c) = bearing_rad.sin_cos();
    (-4..=4)
        .map(|i| {
            let t = f64::from(i) / 4.;
            let cross = t * half_span_m;
            let along = half_span_m * (0.18 - 0.42 * t * t);
            [
                center[0] + c * along - s * cross,
                center[1] + s * along + c * cross,
            ]
        })
        .collect()
}

struct Glaciers<'a, 'd> {
    domain: &'a Domain<'d>,
    scale: ScaleContext,
    seed: u64,
    density: f64,
    freezing_c: f64,
    glacial_cooling_c: f64,
    zones: &'a [GlacierZoneSpec],
}

impl<'a, 'd> Glaciers<'a, 'd> {
    fn kernel(&self) -> &'d dyn SpatialKernel {
        self.domain.kernel
    }

    fn downhill_bearing(&self, p: Point, step_m: f64) -> Result<(f64, f64), String> {
        let probe = step_m;
        let h0 = self.domain.height_at(p, self.scale.detail_m)?;
        let hx_pos = self
            .domain
            .height_at([p[0] + probe, p[1]], self.scale.detail_m)?;
        let hx_neg = self
            .domain
            .height_at([p[0] - probe, p[1]], self.scale.detail_m)?;
        let hy_pos = self
            .domain
            .height_at([p[0], p[1] + probe], self.scale.detail_m)?;
        let hy_neg = self
            .domain
            .height_at([p[0], p[1] - probe], self.scale.detail_m)?;
        let gx = (hx_pos - hx_neg) / (2. * probe);
        let gy = (hy_pos - hy_neg) / (2. * probe);
        let slope = gx.hypot(gy);
        let bearing = if slope > 1e-5 {
            (-gy).atan2(-gx)
        } else {
            (h0 * 0.01).sin()
        };
        Ok((bearing, (slope / 0.18).clamp(0., 1.)))
    }

    fn setting_at(&self, p: Point, ground_km2: f64) -> Result<GlacierSetting, String> {
        let site = (self.domain.sample)(p)?;
        let active_ice = ((self.freezing_c + 3.5 - site.climate.temperature_c) / 10.).clamp(0., 1.)
            * (site.climate.rainfall_mm_year / 750.).clamp(0.15, 1.);
        let relict_ice =
            ((self.freezing_c + self.glacial_cooling_c + 4.0 - site.climate.temperature_c) / 12.)
                .clamp(0., 1.);
        let (_, relief_slope) =
            self.downhill_bearing(p, (ground_km2.max(1e-3) * 1e6).sqrt() * 0.3)?;
        let ln_area = ground_km2.max(1e-5).ln();
        let great = ((ln_area - MIN_GLACIER_LN_KM2) / (MAX_GLACIER_LN_KM2 - MIN_GLACIER_LN_KM2))
            .clamp(0., 1.);
        Ok(GlacierSetting {
            active_ice,
            relict_ice,
            relief_slope,
            great,
        })
    }

    fn trace_downhill_spine(
        &self,
        head: Point,
        bearing_rad: f64,
        half_len_m: f64,
    ) -> Result<Vec<Point>, String> {
        let steps = 5usize;
        let step_m = (2. * half_len_m / steps as f64).max(16.);
        let mut pts = Vec::with_capacity(steps + 1);
        let mut cur = head;
        let mut dir = bearing_rad;
        pts.push(cur);
        for _ in 0..steps {
            let (down, slope) = self.downhill_bearing(cur, step_m * 0.5)?;
            if slope > 0.03 {
                let delta = (down - dir).sin().atan2((down - dir).cos());
                dir += 0.55 * delta;
            }
            let next = [cur[0] + step_m * dir.cos(), cur[1] + step_m * dir.sin()];
            if !self.domain.holds(next) || self.domain.coast(next)? < 0. {
                break;
            }
            pts.push(next);
            cur = next;
        }
        Ok(pts)
    }

    fn build_occurrence(
        &self,
        facts: &GlacierFormFacts,
        _id: Id,
        (at, anchor): (Point, CarrierAnchor),
        (half_len_m, half_wid_m, bearing_rad): (f64, f64, f64),
        active: bool,
    ) -> Result<Occurrence<GlacierDomain>, String> {
        let spine = match facts.entry.key {
            GlacierForm::ValleyGlacier => self.trace_downhill_spine(at, bearing_rad, half_len_m)?,
            GlacierForm::TerminalMoraine => moraine_arc(at, bearing_rad, half_len_m),
            _ => Vec::new(),
        };
        let geom = if spine.len() >= 2 {
            trace(&spine)
        } else {
            point(at)
        };
        let extent_m = 2. * half_wid_m;
        let localize_m = (2. * half_len_m).max(extent_m);
        let mut radii = Radii::of_extent(extent_m).with_localize(localize_m);
        if facts.decomposes {
            radii = radii.with_constituents(GLACIER_CONSTITUENT_SHARE * extent_m);
        }
        let site = (self.domain.sample)(at)?;
        let snow_m = (site.climate.rainfall_mm_year / 1000.).clamp(0.15, 2.5);
        let annual_melt_m3 = if active && facts.entry.key == GlacierForm::ValleyGlacier {
            PI * half_len_m * half_wid_m * snow_m * 0.55
        } else {
            0.
        };
        Ok(Occurrence {
            kind: facts.published_kind.into(),
            at,
            geometry: geom,
            anchor,
            stretch: None,
            radii,
            salience: if facts.landmark {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            domain: GlacierDomain {
                form: facts.entry.key,
                half_length_m: half_len_m,
                half_width_m: half_wid_m,
                bearing_rad,
                active,
                spine,
                annual_melt_m3,
            },
        })
    }

    fn known_subject(&self, spec: &KnownGlacierSpec) -> Result<Subject<GlacierDomain>, String> {
        let facts = spec.form.item();
        let b = self.kernel().bounds(&spec.geometry)?;
        let span = (b.2 - b.0).hypot(b.3 - b.1).max(2. * spec.half_width_m);
        let half_len = (0.5 * span).max(spec.half_width_m);
        let center = spec
            .spine
            .first()
            .copied()
            .unwrap_or([0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)]);
        let bearing = if spec.spine.len() >= 2 {
            let last = *spec.spine.last().unwrap();
            (last[1] - center[1]).atan2(last[0] - center[0])
        } else {
            0.
        };
        let extent_m = 2. * spec.half_width_m.max(20.);
        let mut radii = Radii::of_extent(extent_m);
        if facts.decomposes {
            radii = radii.with_constituents(GLACIER_CONSTITUENT_SHARE * extent_m);
        }
        let articulated = matches!(
            spec.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        );
        let mut roles = RoleSet::default().with_locus(center, 0.);
        if articulated {
            roles = roles.with_body(Body::new(spec.geometry.clone(), spec.half_width_m));
        }
        Ok(Subject::new(
            spec.id,
            facts.published_kind,
            spec.geometry.clone(),
            GlacierDomain {
                form: spec.form,
                half_length_m: half_len,
                half_width_m: spec.half_width_m.max(20.),
                bearing_rad: bearing,
                active: spec.active,
                spine: spec.spine.clone(),
                annual_melt_m3: spec.annual_melt_m3,
            },
        )
        .with_roles(roles)
        .with_radii(radii)
        .with_articulated(articulated)
        .with_authority(if spec.pinned {
            Authority::Pinned
        } else {
            Authority::Generated
        })
        .with_salience(Salience::Landmark))
    }
}

impl Family for Glaciers<'_, '_> {
    type Domain = GlacierDomain;
    type Ground = GlacierGround;
    const KEY: FamilyKey = FamilyKey::Glaciers;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<GlacierDomain>>, String> {
        if self.density <= 0. {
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
            let spacing_m = (GLACIER_SPACING_SHARE * span_m).max(MIN_GLACIER_SPACING_M);
            let budget_km2 = GLACIER_GROUND_SHARE
                * (0.45 + 0.9 * self.density)
                * z.intensity.clamp(0.15, 1.5)
                * (area_m2 / 1e6);
            if budget_km2 <= 0. {
                continue;
            }
            out.push(DistributionSpec {
                id: Id::v5(z.id, b"glacial-tract"),
                kind: GLACIAL_TRACT.into(),
                distribution: Distribution::new(z.support.clone(), budget_km2, spacing_m)
                    .with_uncertainty(GLACIER_SEARCH_SHARE * span_m)
                    .with_character(GLACIER_CONCENTRATION, GLACIER_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: GlacierDomain::tract(z.active),
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<GlacierDomain>, magnitude: f64) -> Radii {
        let (hl, hw) = glacier_axes(magnitude, 3.2);
        Radii::of_extent(2. * hw).with_localize(2. * hl)
    }

    fn sites(&self, search: &Search<'_, GlacierDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let scatter = Chance::for_seed(self.seed, "glaciers.sites")
            .about(&at[0].to_bits().to_le_bytes())
            .about(&at[1].to_bits().to_le_bytes());
        let spread = within_m.min(self.scale.span_m * 0.35);
        let mut out = Vec::new();
        for k in 0..SITE_CANDIDATES {
            let draw = scatter.nth(k as i32);
            let a = draw.angle([0., 0.]);
            let r = spread * draw.unit([1., 0.]).sqrt();
            let pt = [at[0] + r * a.cos(), at[1] + r * a.sin()];
            if !self.domain.holds(pt) || self.domain.coast(pt)? <= self.scale.detail_m {
                continue;
            }
            let (bearing, slope) = self.downhill_bearing(pt, search.own_span_m())?;
            if slope < 0.05 {
                continue;
            }
            let site = (self.domain.sample)(pt)?;
            let active = ((self.freezing_c + 3.5 - site.climate.temperature_c) / 10.).clamp(0., 1.);
            let cold = ((self.freezing_c + self.glacial_cooling_c + 5.
                - site.climate.temperature_c)
                / 14.)
                .clamp(0., 1.);
            if cold <= 0.02 {
                continue;
            }
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight: (0.15 + 2.6 * active + 0.45 * cold) * (0.4 + 0.9 * slope),
                bearing_rad: bearing,
            });
        }
        Ok(out)
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<GlacierDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<GlacierDomain>, String> {
        let mut setting = self.setting_at(site.point, magnitude)?;
        if !distribution.domain.active {
            setting.active_ice = 0.;
            setting.relict_ice = setting.relict_ice.max(0.55);
        }
        let facts = draw_weighed(&GLACIER_FORMS, self.seed, "glacier.form", id, &setting)
            .unwrap_or(GlacierForm::CirqueAmphitheatre.item());
        let (half_len_m, half_wid_m) = glacier_axes(magnitude, facts.elongation);
        self.build_occurrence(
            facts,
            id,
            (site.point, CarrierAnchor::Free),
            (half_len_m, half_wid_m, site.bearing_rad),
            distribution.domain.active && setting.active_ice >= 0.12,
        )
    }

    fn settle(&self, subject: &mut Subject<GlacierDomain>, site: &Site) -> Result<(), String> {
        let prev = subject.locus_point();
        let (dx, dy) = (site.point[0] - prev[0], site.point[1] - prev[1]);
        for pt in &mut subject.domain.spine {
            pt[0] += dx;
            pt[1] += dy;
        }
        subject.domain.bearing_rad = site.bearing_rad;
        subject.geometry = if subject.domain.spine.len() >= 2 {
            trace(&subject.domain.spine)
        } else {
            point(site.point)
        };
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<GlacierDomain>,
    ) -> Result<Articulation<GlacierGround>, String> {
        let d = &subject.domain;
        let facts = d.form.item();
        let center = subject.locus_point();
        if !self.domain.holds(center) || self.domain.coast(center)? < 0. {
            return Ok(Articulation::default());
        }
        let edge = Edge::of_body(
            self.seed ^ 0x61ac_1e75,
            "glacial landform",
            d.half_width_m,
            self.scale.grain_m(d.half_width_m),
        );
        let mut earthworks = Vec::new();
        let mut meltwater = None;

        let shaped_geom = match d.form {
            GlacierForm::ValleyGlacier => {
                let spine = if d.spine.len() >= 2 {
                    d.spine.clone()
                } else {
                    self.trace_downhill_spine(center, d.bearing_rad, d.half_length_m)?
                };
                if spine.len() < 2 {
                    return Ok(Articulation::default());
                }
                let line = trace(&spine);
                let trough = carve_valley_corridor(
                    line.clone(),
                    ValleyProfile {
                        channel_width_m: (1.2 * d.half_width_m).max(16.),
                        valley_half_width_m: (2.1 * d.half_width_m).max(28.),
                        incision_depth_m: (d.half_width_m * facts.incision_share).clamp(6., 220.),
                        floor_flat_share: 0.58,
                        wall_steepness: 0.78,
                    },
                );
                for piece in trough.earthwork_pieces(self.kernel(), &edge)? {
                    earthworks.push((Earthwork::ChannelBed, piece));
                }
                if d.active && d.annual_melt_m3 > 0. {
                    if let Some(&snout) = spine.last() {
                        meltwater = Some(Meltwater {
                            cause: subject.place_id,
                            point: snout,
                            volume_m3_year: d.annual_melt_m3,
                        });
                    }
                }
                let poly = corridor_by_share(
                    self.kernel(),
                    &line,
                    &|share| d.half_width_m * mix(0.75, 1.05, 1. - 0.5 * (share - 0.4).abs()),
                    &edge,
                )?;
                poly.and_then(|g| self.domain.clip(&g).ok().flatten())
                    .or_else(|| self.domain.clip(&line).ok().flatten())
            }
            GlacierForm::TerminalMoraine => {
                let arc = if d.spine.len() >= 2 {
                    d.spine.clone()
                } else {
                    moraine_arc(center, d.bearing_rad, d.half_length_m)
                };
                let line = trace(&arc);
                let ridge_h = (d.half_width_m * facts.deposition_share).clamp(3., 48.);
                earthworks.push((
                    Earthwork::Alluvium,
                    EarthworkPiece {
                        axis: line.clone(),
                        radius_m: (1.35 * d.half_width_m).max(14.),
                        displacement_m: ridge_h,
                    },
                ));
                let poly = corridor(self.kernel(), &line, &|_, _| d.half_width_m * 0.65, &edge)?;
                poly.and_then(|g| self.domain.clip(&g).ok().flatten())
                    .or_else(|| self.domain.clip(&line).ok().flatten())
            }
            GlacierForm::CirqueAmphitheatre | GlacierForm::IceCapDome => {
                let reach =
                    |dir: Point| oval_reach(dir, d.bearing_rad, d.half_length_m, d.half_width_m);
                let poly = halo(self.kernel(), center, &reach, &edge)?
                    .and_then(|g| self.domain.clip(&g).ok().flatten());
                if d.form == GlacierForm::CirqueAmphitheatre {
                    let bowl_depth = (d.half_width_m * facts.incision_share).clamp(8., 160.);
                    if let Some(ref g) = poly {
                        earthworks.push((
                            Earthwork::ChannelBed,
                            EarthworkPiece {
                                axis: g.clone(),
                                radius_m: (0.65 * d.half_width_m).max(16.),
                                displacement_m: -bowl_depth,
                            },
                        ));
                    }
                }
                poly
            }
        };

        let Some(geom) = shaped_geom else {
            return Ok(Articulation::default());
        };
        subject.geometry = geom.clone();
        let body = matches!(
            geom,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        )
        .then(|| Body::new(geom.clone(), d.half_width_m));
        let mut feature = HydroFeature::new(
            subject.place_id,
            facts.layer,
            facts.published_kind,
            geom,
            subject.place_id,
        );
        feature
            .attributes
            .insert("widthM".into(), json!(2. * d.half_width_m));
        if matches!(d.form, GlacierForm::ValleyGlacier | GlacierForm::IceCapDome) {
            feature.attributes.insert(
                "thicknessM".into(),
                json!((2. * d.half_width_m).sqrt() * 3.),
            );
        }
        feature.subject = subject.to_meta();
        Ok(Articulation {
            body,
            ground: vec![GlacierGround {
                place_id: subject.place_id,
                feature,
                earthworks,
                meltwater,
            }],
        })
    }

    fn decompose(
        &self,
        whole: &Subject<GlacierDomain>,
    ) -> Result<Vec<Occurrence<GlacierDomain>>, String> {
        let already_part = whole
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if !whole.domain.form.item().decomposes || already_part {
            return Ok(Vec::new());
        }
        let hw = whole.domain.half_width_m;
        let center = whole.locus_point();
        let mut parts = Vec::new();

        if whole.domain.form == GlacierForm::ValleyGlacier {
            let head = whole.domain.spine.first().copied().unwrap_or(center);
            let snout = whole.domain.spine.last().copied().unwrap_or(center);
            let cirque_hw = (0.42 * hw).max(18.);
            let cirque_id = Id::v5(whole.place_id, b"headwall-cirque");
            parts.push(self.build_occurrence(
                GlacierForm::CirqueAmphitheatre.item(),
                cirque_id,
                (
                    head,
                    CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone: BodyZone::Interior,
                        azimuth_rad: whole.domain.bearing_rad + PI,
                        radial_share: 0.85,
                    },
                ),
                (cirque_hw * 1.25, cirque_hw, whole.domain.bearing_rad),
                whole.domain.active,
            )?);
            if (snout[0] - head[0]).hypot(snout[1] - head[1]) > 1.2 * hw {
                let moraine_hw = (0.32 * hw).max(14.);
                let moraine_id = Id::v5(whole.place_id, b"terminal-moraine");
                parts.push(self.build_occurrence(
                    GlacierForm::TerminalMoraine.item(),
                    moraine_id,
                    (
                        snout,
                        CarrierAnchor::OnBody {
                            host_id: whole.place_id,
                            zone: BodyZone::Rim,
                            azimuth_rad: whole.domain.bearing_rad,
                            radial_share: 1.0,
                        },
                    ),
                    (hw * 0.95, moraine_hw, whole.domain.bearing_rad),
                    whole.domain.active,
                )?);
            }
        }
        Ok(parts)
    }

    fn effects(&self, _: &Subject<GlacierDomain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<GlacierDomain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<GlacierDomain>) -> f64 {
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

pub(super) struct ResolvedGlaciers {
    pub set: SubjectSet<GlacierDomain>,
    pub ground: Vec<GlacierGround>,
}

pub(super) fn resolve_glaciers(ctx: GlacierContext<'_, '_>) -> Result<ResolvedGlaciers, String> {
    let family = Glaciers {
        domain: ctx.domain,
        scale: ctx.scale,
        seed: ctx.seed,
        density: ctx.density,
        freezing_c: ctx.freezing_c,
        glacial_cooling_c: ctx.glacial_cooling_c,
        zones: &ctx.zones,
    };
    let mut known = Vec::new();
    for k in &ctx.known {
        let held = match ctx.parent {
            Some(set) => set.get(k.id)?.is_some(),
            None => false,
        };
        if !held {
            known.push(family.known_subject(k)?);
        }
    }
    let resolved = resolve(&family, ctx.domain.kernel, ctx.scale, ctx.parent, known)?;
    Ok(ResolvedGlaciers {
        set: resolved.set,
        ground: resolved.ground,
    })
}

pub(super) fn published_glacier_features(
    domain: &Domain<'_>,
    set: &SubjectSet<GlacierDomain>,
    articulated_records: &[HydroFeature],
) -> Result<Vec<HydroFeature>, String> {
    let by_id: std::collections::BTreeMap<Id, &HydroFeature> =
        articulated_records.iter().map(|f| (f.id, f)).collect();
    let mut out = Vec::new();
    for subj in set.all()? {
        if subj.is_distribution() {
            continue;
        }
        if let Some(&existing) = by_id.get(&subj.place_id) {
            if let Some(mut clipped) = existing.capture(domain)? {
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
        f.attributes
            .insert("widthM".into(), json!(2. * subj.domain.half_width_m));
        f.subject = subj.to_meta();
        out.push(f);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hydrology::{Detail, HydroClimate, Site as HydroSite};
    use atlas_map::{regions::rectangle, Bounds};
    use atlas_publication::identity::Lineage;
    use atlas_spatial::geometry::NativeGeos;

    #[test]
    fn cold_massifs_localize_glaciers_and_decompose_cirques_and_moraines() {
        let k = NativeGeos::new(0.01).unwrap();
        let bounds = Bounds(0., 0., 60_000., 60_000.);
        let make_domain = |spacing: f64| Domain {
            kernel: &k,
            bounds,
            outline: rectangle(bounds),
            spacing,
            adaptive: 1,
            scale: crate::scale::ScaleContext::from_lengths(bounds, spacing, 1, false, true),
            lineage: Lineage::of_world(19),
            detail: Detail::Region,
            wrap: None,
            protected: vec![],
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            presences: Default::default(),
            sample: Box::new(|p| {
                let r = (p[0] - 12_000.).hypot(p[1] - 30_000.);
                let h = (2_900. - p[0] * 0.032 - (p[1] - 30_000.).abs() * 0.015).max(300.);
                Ok(HydroSite {
                    height: h,
                    coast: 80_000.,
                    climate: HydroClimate {
                        temperature_c: -9. + r / 4_500.,
                        seasonal_range_c: 10.,
                        rainfall_mm_year: 1_500.,
                        ..Default::default()
                    },
                    ..Default::default()
                })
            }),
        };

        let coarse_dom = make_domain(1_500.);
        let zone = GlacierZoneSpec {
            id: Id::from_name("alpine-crest"),
            support: rectangle(Bounds(4_000., 8_000., 52_000., 52_000.)),
            active: true,
            intensity: 1.15,
        };
        let parent = resolve_glaciers(GlacierContext {
            domain: &coarse_dom,
            scale: ScaleContext::from_lengths(bounds, 1_500., 1, false, true),
            seed: 41,
            density: 0.75,
            freezing_c: 1.0,
            glacial_cooling_c: 5.0,
            zones: vec![zone],
            known: vec![],
            parent: None,
        })
        .unwrap();
        let parent_glaciers: Vec<_> = parent
            .set
            .all()
            .unwrap()
            .into_iter()
            .filter(|s| s.kind == "glacier")
            .collect();
        assert!(
            !parent_glaciers.is_empty(),
            "cold mountain massif must localize valley glaciers"
        );

        let fine_dom = make_domain(120.);
        let child = resolve_glaciers(GlacierContext {
            domain: &fine_dom,
            scale: ScaleContext::from_lengths(bounds, 120., 1, false, true),
            seed: 41,
            density: 0.75,
            freezing_c: 1.0,
            glacial_cooling_c: 5.0,
            zones: vec![GlacierZoneSpec {
                id: Id::from_name("alpine-crest"),
                support: rectangle(Bounds(4_000., 8_000., 52_000., 52_000.)),
                active: true,
                intensity: 1.15,
            }],
            known: vec![],
            parent: Some(&parent.set),
        })
        .unwrap();
        let decomposed: Vec<_> = child
            .set
            .all()
            .unwrap()
            .into_iter()
            .filter(|s| {
                matches!(s.kind.as_str(), "cirque" | "moraine")
                    && s.relations
                        .iter()
                        .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
            })
            .collect();
        assert!(
            !decomposed.is_empty(),
            "finer scale must decompose valley glaciers into PartOf headwall cirques and terminal moraines"
        );
        // A valley glacier is a body of ice along its valley, not a line.
        let drawn: Vec<_> = child
            .set
            .all()
            .unwrap()
            .into_iter()
            .filter(|s| {
                s.domain.form == GlacierForm::ValleyGlacier
                    && !matches!(s.geometry, Geometry::Point { .. })
            })
            .collect();
        assert!(!drawn.is_empty(), "a fine map draws its valley glaciers");
        for s in drawn {
            let line_m = k.length(&trace(&s.domain.spine)).unwrap();
            let least_m2 = line_m * s.domain.half_width_m;
            let area_m2 = k.area(&s.geometry).unwrap();
            assert!(
                area_m2 > least_m2,
                "glacier {line_m:.0} m long covers {:.2} km2",
                area_m2 / 1e6
            );
        }
        assert!(
            child.ground.iter().any(|g| !g.earthworks.is_empty()),
            "articulated glacial landforms must emit physical trough/cirque/moraine earthworks"
        );
    }
}
