//! Caprock tablelands, retreating escarpment rims, detached mesas, and exposed bedrock outcrops:
//! the `Escarpments` [`Family`] of [`crate::resolution`].
//!
//! Terrestrial provinces with competent or bedded rock open an aggregate [`Distribution`] measured
//! in square kilometres of caprock, scarp, and outcrop ground. Macro tablelands and scarps claim
//! their footprint first; [`resolve`] localizes escarpment rims, mesas, and walking-scale rock
//! outcrops continuously across scales, articulates asymmetric cliff-and-talus [`Form`] relief
//! **once**, and decomposes tableland and mesa rims into `PartOf` outlier buttes and outcrops.
use super::edifice_form::oval;
use super::rim_form::{Platform as RimPlatform, RimForm, RimGround, RIM_FORMS};
use super::rims::{corridor_ring, shape_closed_ring};
use super::*;
use crate::{
    chance::Chance,
    continents::CoastIndex,
    figures::Figured,
    resolution::{
        draw_weighed, organize_on_network, project_onto_line, resolve, sample_line_fraction,
        Articulation, Authority, Body, BodyZone, CarrierAnchor, Distribution, DistributionSpec,
        Effect, Family, FamilyKey, NetworkOrganizeSpec, NetworkSegment, Occupied, Occurrence,
        Radii, RoleSet, Salience, Search, SemanticRelation, Site, Subject, SubjectSet,
    },
    scale::{ScaleContext, WorldFrame},
    spatial::{edge_distance, intersects, mix, Boundary, Graph, Point},
    store::geometry_bounds,
    structure::{Corridor, Lithology, Province, Structure},
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};

// ---------------------------------------------------------------------------
// 1. Catalogue of Escarpment & Caprock Forms (`ESCARPMENT_FORMS`)
// ---------------------------------------------------------------------------

/// Morphological habit of a tableland, escarpment rim, mesa outlier, or rock outcrop.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum EscarpmentForm {
    Tableland,
    RimScarp,
    MesaButte,
    RockOutcrop,
}

/// Catalogue properties of one [`EscarpmentForm`] in [`ESCARPMENT_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EscarpmentFormFacts {
    #[serde(flatten)]
    pub entry: Entry<EscarpmentForm>,
    #[serde(skip)]
    pub shape: Shape,
    pub stands_alone: bool,
    pub landmark: bool,
    pub linear_rim: bool,
    pub decomposes_rim: bool,
    pub relief: f64,
    pub elongation: f64,
    pub wall_steepness: f64,
    pub flat_share: f64,
}

impl EscarpmentForm {
    pub const ALL: [Self; 4] = [
        Self::Tableland,
        Self::RimScarp,
        Self::MesaButte,
        Self::RockOutcrop,
    ];
}

impl CatalogueKey for EscarpmentForm {
    type Item = EscarpmentFormFacts;
    fn catalogue() -> &'static Catalogue<EscarpmentFormFacts> {
        &ESCARPMENT_FORMS
    }
}
impl Closed for EscarpmentForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for EscarpmentFormFacts {
    type Key = EscarpmentForm;
    fn entry(&self) -> &Entry<EscarpmentForm> {
        &self.entry
    }
}

/// Physical bedrock and structural readings weighed when drawing an [`EscarpmentForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaprockSetting {
    /// Horizontal or gently dipping strata bedding in `[0, 1]`.
    pub bedding: f64,
    /// Normalized rock resistance and joint competence in `[0, 1]`.
    pub competence: f64,
    /// Lithologic resistance contrast across a nearby rock contact in `[0, 1]`.
    pub contact: f64,
    /// Fault or rift displacement proximity in `[0, 1]`.
    pub faulted: f64,
    /// Normalized ground share `ground / (ground + GREAT_CAPROCK_KM2)` in `[0, 1]`.
    pub great: f64,
}

impl Inputs for CaprockSetting {
    fn typical() -> Self {
        Self {
            bedding: 0.55,
            competence: 0.65,
            contact: 0.4,
            faulted: 0.3,
            great: 0.45,
        }
    }
}

impl Weighed<CaprockSetting> for EscarpmentFormFacts {
    fn weight(&self, at: &CaprockSetting) -> f64 {
        match self.entry.key {
            EscarpmentForm::Tableland => {
                at.great.powi(3) * (0.35 + 1.15 * at.bedding) * (1.0 - 0.35 * at.faulted)
            }
            EscarpmentForm::RimScarp => {
                at.great.powi(2)
                    * (0.25 + 1.25 * at.contact + 1.15 * at.faulted + 0.45 * at.bedding)
            }
            EscarpmentForm::MesaButte => {
                (at.great - 0.14).max(0.)
                    * 4.2
                    * (1. - 0.65 * at.great)
                    * (0.40 + 0.95 * at.bedding + 0.55 * at.competence)
            }
            EscarpmentForm::RockOutcrop => {
                (1. - 5.4 * at.great).max(0.) * 2.2 * (0.45 + 0.95 * at.competence)
            }
        }
    }
}

pub static ESCARPMENT_FORMS: Catalogue<EscarpmentFormFacts> = Catalogue {
    id: "escarpmentForms",
    name: "Escarpment and caprock forms",
    about: "Caprock tablelands, retreating cliff escarpments, detached mesas and buttes, and exposed bedrock outcrops.",
    items: &[
        EscarpmentFormFacts {
            entry: Entry::new(EscarpmentForm::Tableland, "Caprock plateau").about(
                "An uplifted flat-topped tableland held up by resistant strata or flood basalt.",
            ),
            shape: Shape::Plateau,
            stands_alone: true,
            landmark: true,
            linear_rim: false,
            decomposes_rim: true,
            relief: 0.86,
            elongation: 1.45,
            wall_steepness: 0.78,
            flat_share: 0.68,
        },
        EscarpmentFormFacts {
            entry: Entry::new(EscarpmentForm::RimScarp, "Escarpment rim").about(
                "An asymmetric retreating cliff face and dip slope along a fault line or caprock contact.",
            ),
            shape: Shape::Escarpment,
            stands_alone: true,
            landmark: true,
            linear_rim: true,
            decomposes_rim: true,
            relief: 0.96,
            elongation: 3.1,
            wall_steepness: 0.88,
            flat_share: 0.22,
        },
        EscarpmentFormFacts {
            entry: Entry::new(EscarpmentForm::MesaButte, "Mesa and butte").about(
                "A steep-walled caprock outlier or residual monolith surrounded by a talus apron.",
            ),
            shape: Shape::Mesa,
            stands_alone: true,
            landmark: true,
            linear_rim: false,
            decomposes_rim: false,
            relief: 0.92,
            elongation: 1.45,
            wall_steepness: 0.88,
            flat_share: 0.52,
        },
        EscarpmentFormFacts {
            entry: Entry::new(EscarpmentForm::RockOutcrop, "Rock outcrop").about(
                "An exposed bedrock crag, tor, or jointed strike ledge emerging through thin soil.",
            ),
            shape: Shape::Outcrop,
            stands_alone: true,
            landmark: false,
            linear_rim: false,
            decomposes_rim: false,
            relief: 0.78,
            elongation: 1.75,
            wall_steepness: 0.84,
            flat_share: 0.20,
        },
    ],
};

fn escarpment_of_shape(shape: Shape) -> Option<&'static EscarpmentFormFacts> {
    match shape {
        Shape::Plateau | Shape::LavaPlateau => Some(EscarpmentForm::Tableland.item()),
        Shape::Escarpment | Shape::Cuesta => Some(EscarpmentForm::RimScarp.item()),
        Shape::Mesa | Shape::Inselberg => Some(EscarpmentForm::MesaButte.item()),
        Shape::Outcrop | Shape::Ledge => Some(EscarpmentForm::RockOutcrop.item()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// 2. Persisted Domain Payload (`EscarpmentDomain`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EscarpmentDomain {
    pub form: EscarpmentForm,
    pub rim_form: RimForm,
    pub shape: Shape,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub height_m: f64,
    pub bearing_rad: f64,
    pub asymmetry: f64,
    pub wall_steepness: f64,
    pub flat_share: f64,
    pub tilt: f64,
    pub steps: u8,
    pub rim_points: Vec<Point>,
}

impl EscarpmentDomain {
    fn tract(bearing_rad: f64) -> Self {
        Self {
            form: EscarpmentForm::RockOutcrop,
            rim_form: RimForm::MesaAndButte,
            shape: Shape::Outcrop,
            half_length_m: 0.,
            half_width_m: 0.,
            height_m: 0.,
            bearing_rad,
            asymmetry: 0.,
            wall_steepness: 0.8,
            flat_share: 0.3,
            tilt: 0.,
            steps: 0,
            rim_points: Vec::new(),
        }
    }

    fn from_form(f: &Form, facts: &EscarpmentFormFacts) -> Self {
        let rim_points: Vec<Point> = f.ridges.nodes.values().copied().collect();
        let rim_form = match &f.framework {
            Some(Framework::Platform { rim: Some(r), .. }) => r.form,
            _ => match f.kind {
                Shape::LavaPlateau => RimForm::LobateFlowFront,
                Shape::Plateau => RimForm::CanyonCut,
                _ => RimForm::MesaAndButte,
            },
        };
        Self {
            form: facts.entry.key,
            rim_form,
            shape: f.kind,
            half_length_m: f.length.max(2.),
            half_width_m: f.width.max(2.),
            height_m: f.height,
            bearing_rad: f.bearing,
            asymmetry: f.asymmetry,
            wall_steepness: facts.wall_steepness,
            flat_share: facts.flat_share,
            tilt: if facts.linear_rim { 0.72 } else { 0.15 },
            steps: 2,
            rim_points,
        }
    }

    fn published_kind(&self) -> &'static str {
        self.shape.published_kind().unwrap_or("outcrop")
    }
}

pub struct EscarpmentContext<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub structure: &'a Structure,
    pub world: WorldFrame,
    pub coasts: Option<&'a CoastIndex>,
    pub boundary: Option<&'a Boundary>,
    pub parent: Option<&'a SubjectSet<EscarpmentDomain>>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub controls: FormControls,
    pub reference_prominence: f64,
    pub protected_points: &'a [(Point, f64)],
    pub has_parent: bool,
}

// ---------------------------------------------------------------------------
// 3. The `Escarpments` Family
// ---------------------------------------------------------------------------

const CAPROCK_TRACT: &str = "caprock-tract";
const CAPROCK_GROUND_SHARE: f64 = 0.018;
const CAPROCK_CONCENTRATION: f64 = 0.66;
const CAPROCK_CLUSTERING: f64 = 0.42;
const CAPROCK_SPACING_SHARE: f64 = 0.036;
const MIN_CAPROCK_SPACING_M: f64 = 48.;
const CAPROCK_SEARCH_SHARE: f64 = 0.15;
const MIN_CAPROCK_LN_KM2: f64 = -9.5;
const MAX_CAPROCK_LN_KM2: f64 = 3.2;
const RIM_CONSTITUENT_SHARE: f64 = 0.20;
const OUTLIER_WIDTH_SHARES: [f64; 2] = [0.20, 0.34];
const FAULT_FAVOUR: f64 = 1.45;
const CONTACT_FAVOUR: f64 = 1.35;
const EXPOSURE_FAVOUR: f64 = 0.65;
const SITE_CANDIDATES: usize = 9;

struct FaultLine {
    line: Geometry,
    length_m: f64,
    bounds: Bounds,
}

fn caprock_axes(ground_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let hw = (ground_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(1.5);
    (hw * e, hw)
}

fn arc_rim(center: Point, half_len_m: f64, bearing_rad: f64, bow_sign: f64) -> Vec<Point> {
    let (s, c) = bearing_rad.sin_cos();
    let bow = 0.22 * half_len_m * bow_sign;
    (-2..=2)
        .map(|k| {
            let u = k as f64 / 2.;
            let along = u * half_len_m;
            let across = bow * (1. - u * u);
            [
                center[0] + along * c - across * s,
                center[1] + along * s + across * c,
            ]
        })
        .collect()
}

fn oval_reach(dir: Point, strike_rad: f64, along_m: f64, across_m: f64) -> f64 {
    let (sin, cos) = strike_rad.sin_cos();
    let (on, off) = (dir[0] * cos + dir[1] * sin, dir[1] * cos - dir[0] * sin);
    along_m * across_m / (across_m * on).hypot(along_m * off).max(f64::MIN_POSITIVE)
}

struct Escarpments<'a> {
    kernel: &'a dyn SpatialKernel,
    structure: &'a Structure,
    lithology: Lithology<'a>,
    coasts: Option<&'a CoastIndex>,
    boundary: Option<&'a Boundary>,
    scale: ScaleContext,
    seed: u64,
    prominence: f64,
    density: f64,
    width_bias: f64,
    asymmetry: f64,
    rarity: f64,
    protected_points: &'a [(Point, f64)],
    has_parent: bool,
    faults: Vec<FaultLine>,
}

impl<'a> Escarpments<'a> {
    fn new(ctx: &EscarpmentContext<'a>) -> Result<Self, String> {
        let usual = FormControls::default();
        let lithology = Lithology::new(ctx.kernel, ctx.structure, ctx.seed, ctx.world)?;
        let mut faults = Vec::new();
        for p in &ctx.structure.provinces {
            if p.crust.item().marine {
                continue;
            }
            for edge in &p.corridors.edges {
                if !matches!(edge.attribute, Corridor::Fault | Corridor::Rift) {
                    continue;
                }
                let (Some(&a), Some(&b)) = (
                    p.corridors.nodes.get(&edge.from),
                    p.corridors.nodes.get(&edge.to),
                ) else {
                    continue;
                };
                let length_m = (b[0] - a[0]).hypot(b[1] - a[1]);
                if length_m > 0. {
                    let line = Geometry::LineString {
                        coordinates: vec![Position::XY(a), Position::XY(b)],
                    };
                    faults.push(FaultLine {
                        bounds: geometry_bounds(&line),
                        line,
                        length_m,
                    });
                }
            }
        }
        Ok(Self {
            kernel: ctx.kernel,
            structure: ctx.structure,
            lithology,
            coasts: ctx.coasts,
            boundary: ctx.boundary,
            scale: ctx.scale,
            seed: ctx.seed,
            prominence: (ctx.controls.prominence / ctx.reference_prominence.max(1e-3))
                .max(0.)
                .sqrt(),
            density: ctx.controls.density / usual.density.max(1e-3),
            width_bias: (0.68 + ctx.controls.width) / (0.68 + usual.width),
            asymmetry: ctx.controls.asymmetry,
            rarity: ctx.controls.rarity,
            protected_points: ctx.protected_points,
            has_parent: ctx.has_parent,
            faults,
        })
    }

    fn open_ground(&self, p: Point, clear_m: f64) -> Result<bool, String> {
        if let Some(edge) = self.boundary {
            if edge.inside_distance(p)? <= clear_m {
                return Ok(false);
            }
        } else if self.has_parent && edge_distance(self.scale.frame, p) <= clear_m {
            return Ok(false);
        }
        if let Some(coasts) = self.coasts {
            if coasts.distance(p)? <= clear_m {
                return Ok(false);
            }
        }
        Ok(!self
            .protected_points
            .iter()
            .any(|&(q, r)| (p[0] - q[0]).hypot(p[1] - q[1]) <= r + clear_m))
    }

    fn province_exposure(&self, p: &Province) -> f64 {
        let raw = p.crust.item().exposure().unwrap_or(0.0);
        let crust_scale = match p.crust {
            crate::structure::Crust::Sedimentary => 1.15,
            crate::structure::Crust::Shield => 0.95,
            crate::structure::Crust::Metamorphic => 0.45,
            crate::structure::Crust::Volcanic => 0.20,
            _ => 0.50,
        };
        let base = raw * crust_scale;
        let faulted = p
            .corridors
            .edges
            .iter()
            .any(|e| matches!(e.attribute, Corridor::Fault));
        if faulted {
            base.max(0.38)
        } else {
            base
        }
    }

    fn setting_at(&self, p: Point, ground_km2: f64) -> Result<CaprockSetting, String> {
        let probe_m = (ground_km2.max(1e-4) * 1e6)
            .sqrt()
            .max(self.scale.detail_m * 3.);
        let (bedding, competence, base_res, base_rock) = match self.lithology.at(p)? {
            Some((_, rock)) => {
                let facts = rock.item();
                let comp = (((facts.resistance - 400.) / 2_200.).clamp(0., 1.) * 0.6
                    + facts.jointing * 0.4)
                    .clamp(0.1, 1.);
                (facts.bedding, comp, facts.resistance, Some(rock))
            }
            None => (0.4, 0.55, 1_100., None),
        };
        let mut max_diff = 0.0_f64;
        for off in [[probe_m, 0.], [-probe_m, 0.], [0., probe_m], [0., -probe_m]] {
            if let Some((_, other)) = self.lithology.at([p[0] + off[0], p[1] + off[1]])? {
                if Some(other) != base_rock {
                    max_diff = max_diff.max((other.item().resistance - base_res).abs());
                }
            }
        }
        let contact = (max_diff / 1_200.).clamp(0., 1.);
        let window = Bounds(
            p[0] - probe_m,
            p[1] - probe_m,
            p[0] + probe_m,
            p[1] + probe_m,
        );
        let mut faulted = 0.0_f64;
        for f in &self.faults {
            if intersects(f.bounds, window) {
                if let Some((_, _, d)) = project_onto_line(&f.line, p) {
                    if d <= probe_m {
                        faulted = faulted.max(1. - d / probe_m);
                    }
                }
            }
        }
        let ln_area = ground_km2.max(1e-6).ln();
        let great = ((ln_area - MIN_CAPROCK_LN_KM2) / (MAX_CAPROCK_LN_KM2 - MIN_CAPROCK_LN_KM2))
            .clamp(0., 1.);
        Ok(CaprockSetting {
            bedding,
            competence,
            contact,
            faulted,
            great,
        })
    }

    fn build_occurrence(
        &self,
        facts: &EscarpmentFormFacts,
        id: Id,
        (at, anchor): (Point, CarrierAnchor),
        (half_len_m, half_wid_m, height_m): (f64, f64, f64),
        (bearing_rad, bedding): (f64, f64),
    ) -> Occurrence<EscarpmentDomain> {
        let roll = Chance::for_seed(self.seed, "escarpment.occurrence").about(&id.to_bytes());
        let sign = if roll.unit([0., 0.]) < 0.5 { 1. } else { -1. };
        let rim_points = if facts.linear_rim {
            arc_rim(at, half_len_m, bearing_rad, sign)
        } else {
            Vec::new()
        };
        let extent_m = 2. * half_wid_m;
        let mut radii = Radii::of_extent(extent_m);
        if facts.decomposes_rim {
            radii = radii.with_constituents(RIM_CONSTITUENT_SHARE * extent_m);
        }
        let (steps, tilt) = match self.lithology.at(at).ok().flatten() {
            Some((crate::structure::Crust::Volcanic | crate::structure::Crust::Shield, _)) => (
                1u8,
                if facts.linear_rim {
                    sign * mix(0.38, 0.78, self.asymmetry)
                } else {
                    sign * 0.12 * self.asymmetry
                },
            ),
            _ => {
                let st = if bedding >= 0.72 {
                    4u8
                } else if bedding >= 0.35 {
                    3u8
                } else if roll.unit([4., 0.]) < 0.35 + 0.35 * self.rarity {
                    6u8
                } else {
                    1u8
                };
                let tl = if facts.linear_rim {
                    let hogback_boost = if roll.unit([3., 0.]) < 0.25 + 0.55 * self.rarity {
                        0.18
                    } else {
                        0.0
                    };
                    sign * (mix(0.36, 0.78, self.asymmetry) + hogback_boost).min(0.92)
                } else {
                    sign * 0.18 * self.asymmetry
                };
                (st, tl)
            }
        };
        let geom = if rim_points.len() >= 2 {
            Geometry::LineString {
                coordinates: rim_points.iter().copied().map(Position::XY).collect(),
            }
        } else {
            Geometry::Point {
                coordinates: Position::XY(at),
            }
        };
        let platform = match self.lithology.at(at).ok().flatten() {
            Some((crate::structure::Crust::Volcanic, _)) => RimPlatform::LavaPlateau,
            _ => RimPlatform::Plateau,
        };
        let rim_ground = RimGround {
            platform,
            relief_m: height_m,
        };
        let rim_form = draw_weighed(
            &RIM_FORMS,
            self.seed,
            "escarpment.rim.form",
            id,
            &rim_ground,
        )
        .map_or(RimForm::MesaAndButte, |item| item.entry.key);
        let domain = EscarpmentDomain {
            form: facts.entry.key,
            rim_form,
            shape: facts.shape,
            half_length_m: half_len_m,
            half_width_m: half_wid_m,
            height_m,
            bearing_rad,
            asymmetry: self.asymmetry,
            wall_steepness: facts.wall_steepness,
            flat_share: facts.flat_share,
            tilt,
            steps,
            rim_points,
        };
        Occurrence {
            kind: domain.published_kind().into(),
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
            domain,
        }
    }

    fn known(&self, f: &Form) -> Option<Subject<EscarpmentDomain>> {
        let facts = escarpment_of_shape(f.kind)?;
        let domain = EscarpmentDomain::from_form(f, facts);
        let extent_m = 2. * domain.half_width_m;
        let mut radii = Radii::of_extent(extent_m);
        if facts.decomposes_rim {
            radii = radii.with_constituents(RIM_CONSTITUENT_SHARE * extent_m);
        }
        let geom = f.geometry();
        let roles = RoleSet::default()
            .with_locus(f.center, 0.)
            .with_body(Body::new(geom.clone(), domain.half_width_m));
        Some(
            Subject::new(f.id, domain.published_kind(), geom, domain)
                .with_roles(roles)
                .with_radii(radii)
                .with_articulated(true)
                .with_authority(if f.pinned {
                    Authority::Pinned
                } else {
                    Authority::Generated
                })
                .with_salience(if facts.landmark {
                    Salience::Landmark
                } else {
                    Salience::Subordinate
                }),
        )
    }
}

impl Family for Escarpments<'_> {
    type Domain = EscarpmentDomain;
    type Ground = Arc<Form>;
    const KEY: FamilyKey = FamilyKey::Escarpments;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<EscarpmentDomain>>, String> {
        if self.density <= 0. {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for p in &self.structure.provinces {
            if p.crust.item().marine || !intersects(geometry_bounds(&p.geometry), scale.frame) {
                continue;
            }
            let exposure = self.province_exposure(p);
            if exposure <= 0. {
                continue;
            }
            let area_m2 = self.kernel.area(&p.geometry)?;
            if area_m2 <= 0. {
                continue;
            }
            let span_m = area_m2.sqrt();
            let spacing_m = (CAPROCK_SPACING_SHARE * span_m).max(MIN_CAPROCK_SPACING_M);
            let budget_km2 =
                CAPROCK_GROUND_SHARE * exposure * self.density * self.width_bias * (area_m2 / 1e6);
            if budget_km2 <= 0. {
                continue;
            }
            out.push(DistributionSpec {
                id: Id::v5(p.id, b"caprock-tract"),
                kind: CAPROCK_TRACT.into(),
                distribution: Distribution::new(p.geometry.clone(), budget_km2, spacing_m)
                    .with_uncertainty(CAPROCK_SEARCH_SHARE * span_m)
                    .with_character(CAPROCK_CONCENTRATION, CAPROCK_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: EscarpmentDomain::tract(p.bearing),
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<EscarpmentDomain>, magnitude: f64) -> Radii {
        let (_, hw) = caprock_axes(magnitude, 1.5);
        Radii::of_extent(2. * hw)
    }

    fn sites(&self, search: &Search<'_, EscarpmentDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let clear_m = (self.scale.detail_m * 1.6).max(2.);
        let window = Bounds(
            at[0] - within_m,
            at[1] - within_m,
            at[0] + within_m,
            at[1] + within_m,
        );
        let mut sites = Vec::new();
        for fault in &self.faults {
            if !intersects(fault.bounds, window) {
                continue;
            }
            let Some((_, nearest, off_m)) = project_onto_line(&fault.line, at) else {
                continue;
            };
            if off_m > within_m {
                continue;
            }
            for step in -2..=2 {
                let frac = (nearest + (step as f64 * 0.25 * within_m) / fault.length_m.max(1.))
                    .clamp(0., 1.);
                let Some((pt, strike)) = sample_line_fraction(&fault.line, frac) else {
                    continue;
                };
                if (pt[0] - at[0]).hypot(pt[1] - at[1]) <= within_m
                    && self.open_ground(pt, clear_m)?
                {
                    sites.push(Site {
                        point: pt,
                        anchor: CarrierAnchor::Free,
                        weight: FAULT_FAVOUR,
                        bearing_rad: strike[1].atan2(strike[0]),
                    });
                }
            }
        }
        let base_strike = search
            .established
            .or(search.distribution)
            .map_or(0., |s| s.domain.bearing_rad);
        let scatter = Chance::for_seed(self.seed, "caprock.sites")
            .about(&at[0].to_bits().to_le_bytes())
            .about(&at[1].to_bits().to_le_bytes());
        let spread = within_m.min(self.scale.span_m * 0.35);
        for k in 0..SITE_CANDIDATES {
            let draw = scatter.nth(k as i32);
            let a = draw.angle([0., 0.]);
            let r = spread * draw.unit([1., 0.]).sqrt();
            let pt = [at[0] + r * a.cos(), at[1] + r * a.sin()];
            if !self.open_ground(pt, clear_m)? {
                continue;
            }
            let setting = self.setting_at(pt, 0.01)?;
            let weight =
                EXPOSURE_FAVOUR * (0.45 + setting.competence) + CONTACT_FAVOUR * setting.contact;
            let jitter = draw.signed([2., 0.]) * 0.42;
            sites.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight,
                bearing_rad: base_strike + jitter,
            });
        }
        Ok(sites)
    }

    fn localize(
        &self,
        id: Id,
        _: &Subject<EscarpmentDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<EscarpmentDomain>, String> {
        let setting = self.setting_at(site.point, magnitude)?;
        let facts = draw_weighed(
            &ESCARPMENT_FORMS,
            self.seed,
            "escarpment.form",
            id,
            &setting,
        )
        .unwrap_or(EscarpmentForm::RockOutcrop.item());
        let (half_len_m, half_wid_m) = caprock_axes(magnitude * self.width_bias, facts.elongation);
        let height_m =
            generative::physical_relief(half_wid_m, facts.wall_steepness, self.prominence)
                * facts.relief;
        Ok(self.build_occurrence(
            facts,
            id,
            (site.point, CarrierAnchor::Free),
            (half_len_m, half_wid_m, height_m),
            (site.bearing_rad, setting.bedding),
        ))
    }

    fn settle(&self, subject: &mut Subject<EscarpmentDomain>, site: &Site) -> Result<(), String> {
        let prev = subject.locus_point();
        let (dx, dy) = (site.point[0] - prev[0], site.point[1] - prev[1]);
        for pt in &mut subject.domain.rim_points {
            pt[0] += dx;
            pt[1] += dy;
        }
        subject.domain.bearing_rad = site.bearing_rad;
        subject.geometry = if subject.domain.rim_points.len() >= 2 {
            Geometry::LineString {
                coordinates: subject
                    .domain
                    .rim_points
                    .iter()
                    .copied()
                    .map(Position::XY)
                    .collect(),
            }
        } else {
            Geometry::Point {
                coordinates: Position::XY(site.point),
            }
        };
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<EscarpmentDomain>,
    ) -> Result<Articulation<Arc<Form>>, String> {
        let d = &subject.domain;
        let facts = d.form.item();
        let center = subject.locus_point();
        let support_r = d.half_length_m.max(d.half_width_m) * (1.35 + 0.45 * d.tilt.abs());
        if !self.open_ground(center, support_r.min(self.scale.span_m * 0.14))? {
            return Ok(Articulation::default());
        }
        let finest_m = self.scale.detail_m.max(d.half_width_m / 48.).max(2.);
        let step_m = (finest_m * 0.5).max(2.);
        let base_ring = if facts.linear_rim && d.rim_points.len() >= 2 {
            corridor_ring(self.kernel, &d.rim_points, d.half_width_m, step_m)?.unwrap_or_else(
                || {
                    oval(
                        center,
                        (d.half_length_m, d.half_width_m),
                        d.bearing_rad,
                        step_m,
                    )
                },
            )
        } else {
            oval(
                center,
                (d.half_length_m, d.half_width_m),
                d.bearing_rad,
                step_m,
            )
        };
        let coarsest_m = d.half_width_m * 0.85;
        let character = d.rim_form.item().character(1.);
        let outline = shape_closed_ring(
            &base_ring,
            &character,
            self.seed,
            subject.place_id,
            d.bearing_rad,
            (finest_m, coarsest_m),
            "landform.rim",
        );
        let bounds = self.kernel.bounds(&outline)?;
        let body = Some(Body::new(outline.clone(), d.half_width_m));
        let ridges = if facts.linear_rim && d.rim_points.len() >= 2 {
            Graph::drawn(subject.place_id, &d.rim_points, 1.)?
        } else {
            Graph::default()
        };
        let shoulder = (d.half_width_m * (1. - d.flat_share.clamp(0.15, 0.78))).max(4.);
        let form = Form {
            framework: Some(Framework::Platform {
                outline: outline.clone(),
                bounds,
                shoulder,
                tilt: d.tilt,
                steps: f64::from(d.steps.max(1)),
                fill_metres: 0.,
                rim: Some(Rim {
                    form: d.rim_form,
                    coarsest_m,
                }),
            }),
            id: subject.place_id,
            kind: d.shape,
            center,
            bearing: d.bearing_rad,
            length: d.half_length_m,
            width: d.half_width_m,
            asymmetry: d.asymmetry.max(0.52),
            height: d.height_m,
            ridges,
            pinned: subject.authority.locks_position(),
        };
        if !facts.linear_rim {
            subject.geometry = outline;
        }
        Ok(Articulation {
            body,
            ground: vec![Arc::new(form)],
        })
    }

    fn decompose(
        &self,
        whole: &Subject<EscarpmentDomain>,
    ) -> Result<Vec<Occurrence<EscarpmentDomain>>, String> {
        let facts = whole.domain.form.item();
        let already_part = whole
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if !facts.decomposes_rim || already_part {
            return Ok(Vec::new());
        }
        let center = whole.locus_point();
        let hw = whole.domain.half_width_m;
        let hl = whole.domain.half_length_m;
        let roll =
            Chance::for_seed(self.seed, "escarpment.outliers").about(&whole.place_id.to_bytes());
        let mut rim_segments = Vec::new();
        if whole.domain.rim_points.len() >= 2 {
            let normal_sign = if whole.domain.tilt >= 0. { 1. } else { -1. };
            let shifted: Vec<Point> = whole
                .domain
                .rim_points
                .iter()
                .enumerate()
                .map(|(i, &pt)| {
                    let a = whole.domain.bearing_rad + normal_sign * PI * 0.5;
                    let off = hw * (0.95 + 0.45 * roll.unit([i as f64, 5.]));
                    [pt[0] + off * a.cos(), pt[1] + off * a.sin()]
                })
                .collect();
            rim_segments.push(NetworkSegment {
                id: Id::v5(whole.place_id, b"scarp-toe"),
                points: shifted,
                weight: 1.15,
            });
        } else {
            // Caprock tablelands retreat asymmetrically along one exposed scarp sector
            // (60–110 degrees), leaving 1–3 detached outlier buttes/tors rather than a 360° ring.
            let face_center = whole.domain.bearing_rad + PI * 0.5 + roll.signed([0., 0.]) * 0.75;
            let sweep = roll.between([0., 1.], [0.95, 1.75]);
            let samples = 5usize;
            let mut sector = Vec::with_capacity(samples);
            for i in 0..samples {
                let u = i as f64 / (samples - 1) as f64 - 0.5;
                let a = face_center + u * sweep;
                let radial_jitter = 1.18 + 0.36 * roll.unit([i as f64, 3.]);
                let dir = [a.cos(), a.sin()];
                let r = radial_jitter * oval_reach(dir, whole.domain.bearing_rad, hl, hw);
                sector.push([center[0] + r * dir[0], center[1] + r * dir[1]]);
            }
            rim_segments.push(NetworkSegment {
                id: Id::v5(whole.place_id, b"table-retreat-sector"),
                points: sector,
                weight: 1.0,
            });
        }
        let mut core = Occupied::new();
        if !facts.linear_rim {
            core.insert_disc(center, 0.92 * hw.min(hl));
        }
        let spacing_m = (1.55 * hw).max(24.);
        let organized = organize_on_network(
            &rim_segments,
            &core,
            &NetworkOrganizeSpec {
                seed: self.seed ^ (whole.place_id.0 as u64),
                purpose: "escarpment rim outliers",
                sample_step_m: 0.35 * spacing_m,
                along_strike_spacing_m: spacing_m,
                cross_strike_spacing_m: 1.5 * spacing_m,
                junction_boost: 0.2,
                min_score: 0.36,
            },
            &|pt, _| {
                let clear = OUTLIER_WIDTH_SHARES[1] * hw * 1.8;
                if !self.open_ground(pt, clear)? {
                    return Ok(0.);
                }
                Ok(0.85)
            },
        )?;
        let mut parts = Vec::new();
        for (n, site) in organized.sites.into_iter().enumerate() {
            let or = roll.nth(40 + n as i32);
            let out_hw = hw * or.between([0., 0.], OUTLIER_WIDTH_SHARES);
            let out_ground_km2 = PI * out_hw * out_hw * 1.5 / 1e6;
            let part_id = Id::v5(whole.place_id, &(n as u64).to_le_bytes());
            let setting = self.setting_at(site.point, out_ground_km2)?;
            let part_facts = draw_weighed(
                &ESCARPMENT_FORMS,
                self.seed,
                "escarpment.outlier",
                part_id,
                &setting,
            )
            .unwrap_or(EscarpmentForm::RockOutcrop.item());
            let out_hl = out_hw * part_facts.elongation;
            let out_h =
                generative::physical_relief(out_hw, part_facts.wall_steepness, self.prominence)
                    .min(0.82 * whole.domain.height_m);
            let (dx, dy) = (site.point[0] - center[0], site.point[1] - center[1]);
            parts.push(self.build_occurrence(
                part_facts,
                part_id,
                (
                    site.point,
                    CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone: BodyZone::Rim,
                        azimuth_rad: dy.atan2(dx),
                        radial_share: dx.hypot(dy) / hw.max(1.),
                    },
                ),
                (out_hl, out_hw, out_h),
                (site.strike[1].atan2(site.strike[0]), setting.bedding),
            ));
        }
        Ok(parts)
    }

    fn effects(&self, _: &Subject<EscarpmentDomain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<EscarpmentDomain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<EscarpmentDomain>) -> f64 {
        if subject
            .relations
            .iter()
            .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
        {
            return 0.;
        }
        let d = &subject.domain;
        PI * d.half_length_m * d.half_width_m / 1e6
    }
}

impl Landforms {
    pub fn escarpment_subject(&self, id: Id) -> Option<Subject<EscarpmentDomain>> {
        self.escarpments.get(id).ok().flatten()
    }

    pub fn escarpment_subjects(&self) -> Vec<Subject<EscarpmentDomain>> {
        self.escarpments.all().unwrap_or_default()
    }

    pub fn resolve_escarpments(&mut self, ctx: EscarpmentContext<'_>) -> Result<(), String> {
        if ctx.controls.density <= 0. {
            self.escarpments = SubjectSet::default();
            return Ok(());
        }
        let family = Escarpments::new(&ctx)?;
        let mut known = Vec::new();
        for f in &self.forms {
            let held = match ctx.parent {
                Some(set) => set.get(f.id)?.is_some(),
                None => false,
            };
            if !held {
                known.extend(family.known(f));
            }
        }
        let resolved = resolve(&family, ctx.kernel, ctx.scale, ctx.parent, known)?;
        self.forms.extend(resolved.ground);
        self.escarpments = resolved.set;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::Crust;
    use atlas_spatial::geometry::NativeGeos;

    fn map_of(frame: Bounds, finest_m: f64) -> ScaleContext {
        ScaleContext::from_lengths(frame, finest_m, 1, false, true)
    }

    fn bedded_province(frame: Bounds) -> Structure {
        let mut corridors = Graph::default();
        corridors.connect(
            crate::spatial::Node {
                id: Id::from_name("fault-a"),
                position: [frame.0 + 8_000., 0.5 * (frame.1 + frame.3)],
            },
            crate::spatial::Node {
                id: Id::from_name("fault-b"),
                position: [frame.2 - 8_000., 0.5 * (frame.1 + frame.3)],
            },
            Corridor::Fault,
        );
        Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("caprock-prov"),
                parent: Id::NIL,
                geometry: atlas_map::regions::rectangle(frame),
                center: [0.5 * (frame.0 + frame.2), 0.5 * (frame.1 + frame.3)],
                crust: Crust::Sedimentary,
                bearing: 0.15,
                length: frame.2 - frame.0,
                corridors,
            })],
            belts: vec![],
        }
    }

    #[test]
    fn caprock_provinces_localize_scarps_and_decompose_rim_mesas_and_outcrops() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 80_000., 80_000.);
        let structure = bedded_province(frame);
        let world_frame = WorldFrame {
            bounds: frame,
            geography: None,
        };
        let coarse = map_of(frame, 1_200.);
        let mut parent = Landforms::default();
        parent
            .resolve_escarpments(EscarpmentContext {
                kernel: &k,
                structure: &structure,
                world: world_frame,
                coasts: None,
                boundary: None,
                parent: None,
                scale: coarse,
                seed: 31,
                controls: FormControls::default(),
                reference_prominence: FormControls::default().prominence,
                protected_points: &[],
                has_parent: false,
            })
            .unwrap();
        let established: Vec<_> = parent
            .escarpment_subjects()
            .into_iter()
            .filter(|s| !s.is_distribution())
            .collect();
        assert!(
            !established.is_empty(),
            "expected localized caprock formations"
        );

        let fine = map_of(frame, 80.);
        let mut child = Landforms {
            forms: parent.forms.clone(),
            ..Default::default()
        };
        child
            .resolve_escarpments(EscarpmentContext {
                kernel: &k,
                structure: &structure,
                world: world_frame,
                coasts: None,
                boundary: None,
                parent: Some(&parent.escarpments),
                scale: fine,
                seed: 31,
                controls: FormControls::default(),
                reference_prominence: FormControls::default().prominence,
                protected_points: &[],
                has_parent: true,
            })
            .unwrap();
        let outliers: Vec<_> = child
            .escarpment_subjects()
            .into_iter()
            .filter(|s| {
                matches!(s.kind.as_str(), "mesa" | "outcrop")
                    && s.relations
                        .iter()
                        .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
            })
            .collect();
        assert!(
            !outliers.is_empty(),
            "finer scale decomposes caprock rims into PartOf mesa and outcrop outliers"
        );
        assert!(child.forms.len() > parent.forms.len());
    }
}
