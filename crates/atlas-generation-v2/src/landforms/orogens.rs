//! Mountain ranges, structural ridge belts, upland domes, and flanking foothill spurs: the
//! `Orogens` [`Family`] of [`crate::resolution`].
//!
//! Deformed terrestrial provinces open an aggregate [`Distribution`] measured in square kilometres
//! of ground under ranges and hills. Macro ranges raised on coarse maps account for their ground
//! first; [`resolve`] localizes secondary ranges and hills along structural corridors and rock
//! grain, articulates each subject's occupied [`Body`] and 3D [`Form`] relief **once**, and
//! decomposes major ranges into `PartOf` flanking `hill` spurs as `ScaleContext` refines.
use super::*;
use crate::{
    chance::{Chance, Walker},
    continents::CoastIndex,
    forming::{corridor, halo, Edge},
    resolution::{
        draw_weighed, organize_on_network, project_onto_line, resolve, sample_line_fraction,
        Articulation, Authority, Body, BodyZone, CarrierAnchor, Distribution, DistributionSpec,
        Effect, Family, FamilyKey, NetworkOrganizeSpec, NetworkSegment, Occupied, Occurrence,
        Radii, RoleSet, Salience, Search, SemanticRelation, Site, Subject, SubjectSet,
    },
    scale::{ScaleContext, WorldFrame},
    spatial::{edge_distance, intersects, mix, trace_paths, xy, Boundary, Graph, Point},
    store::geometry_bounds,
    structure::{BeltKind, Corridor, Crust, Lithology, Structure},
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, f64::consts::PI, sync::Arc};

// ---------------------------------------------------------------------------
// 1. Catalogue of Orogenic Forms (`OROGEN_FORMS`)
// ---------------------------------------------------------------------------

/// Structural habit of an orogenic range, dome, or flanking foothill spur.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum OrogenForm {
    Cordillera,
    FoldRidge,
    FaultBlock,
    UplandDome,
    FoothillSpur,
}

/// Catalogue properties of one [`OrogenForm`] in [`OROGEN_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OrogenFormFacts {
    #[serde(flatten)]
    pub entry: Entry<OrogenForm>,
    #[serde(skip)]
    pub shape: Shape,
    pub stands_alone: bool,
    pub landmark: bool,
    pub parallel_ribs: bool,
    pub block_tilted: bool,
    pub radial_dome: bool,
    pub decomposes_spurs: bool,
    pub relief: f64,
    pub elongation: f64,
    pub wall_steepness: f64,
    pub flat_share: f64,
}

impl OrogenForm {
    pub const ALL: [Self; 5] = [
        Self::Cordillera,
        Self::FoldRidge,
        Self::FaultBlock,
        Self::UplandDome,
        Self::FoothillSpur,
    ];
}

impl CatalogueKey for OrogenForm {
    type Item = OrogenFormFacts;
    fn catalogue() -> &'static Catalogue<OrogenFormFacts> {
        &OROGEN_FORMS
    }
}
impl Closed for OrogenForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for OrogenFormFacts {
    type Key = OrogenForm;
    fn entry(&self) -> &Entry<OrogenForm> {
        &self.entry
    }
}

/// Physical tectonic and lithologic readings weighed when drawing an [`OrogenForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OrogenSetting {
    /// Compressional margin or suture deformation in `[0, 1]`.
    pub compression: f64,
    /// Extensional rift or normal-fault block deformation in `[0, 1]`.
    pub extension: f64,
    /// Sedimentary bedding expression in `[0, 1]`.
    pub bedding: f64,
    /// Normalized ground share `ground / (ground + GREAT_OROGEN_KM2)` in `[0, 1]`.
    pub great: f64,
}

impl Inputs for OrogenSetting {
    fn typical() -> Self {
        Self {
            compression: 0.65,
            extension: 0.25,
            bedding: 0.4,
            great: 0.5,
        }
    }
}

impl Weighed<OrogenSetting> for OrogenFormFacts {
    fn weight(&self, at: &OrogenSetting) -> f64 {
        match self.entry.key {
            OrogenForm::Cordillera => {
                at.great * (0.35 + 1.25 * at.compression) * (1.15 - 0.55 * at.bedding)
            }
            OrogenForm::FoldRidge => {
                at.great * (0.20 + 1.15 * at.compression) * (0.35 + 1.10 * at.bedding)
            }
            OrogenForm::FaultBlock => {
                at.great * (0.20 + 1.35 * at.extension) * (1.05 - 0.30 * at.compression)
            }
            OrogenForm::UplandDome => {
                at.great
                    * (1. - 0.65 * at.compression)
                    * (1. - 0.65 * at.extension)
                    * (1.1 - 0.7 * at.bedding)
            }
            OrogenForm::FoothillSpur => {
                (1. - at.great) * (0.65 + 0.55 * (at.compression + at.extension))
            }
        }
    }
}

pub static OROGEN_FORMS: Catalogue<OrogenFormFacts> = Catalogue {
    id: "orogenForms",
    name: "Orogenic forms",
    about: "Structural habits of mountain ranges, folded belts, fault-block ridges, upland domes, and foothill spurs.",
    items: &[
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::Cordillera, "Cordillera massif").about(
                "A branching crystalline or metamorphic mountain spine with deep flank valleys and radiating spurs.",
            ),
            shape: Shape::Range,
            stands_alone: true,
            landmark: true,
            parallel_ribs: false,
            block_tilted: false,
            radial_dome: false,
            decomposes_spurs: true,
            relief: 1.15,
            elongation: 2.8,
            wall_steepness: 0.78,
            flat_share: 0.06,
        },
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::FoldRidge, "Folded ridge belt").about(
                "Parallel anticlinal ridges and synclinal valleys formed where bedded strata are compressed.",
            ),
            shape: Shape::FoldBelt,
            stands_alone: true,
            landmark: true,
            parallel_ribs: true,
            block_tilted: false,
            radial_dome: false,
            decomposes_spurs: true,
            relief: 0.92,
            elongation: 2.4,
            wall_steepness: 0.68,
            flat_share: 0.12,
        },
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::FaultBlock, "Fault-block range").about(
                "Tilted horst blocks presenting a steep fault face on one side and a longer back-slope on the other.",
            ),
            shape: Shape::FaultBlocks,
            stands_alone: true,
            landmark: true,
            parallel_ribs: true,
            block_tilted: true,
            radial_dome: false,
            decomposes_spurs: true,
            relief: 0.98,
            elongation: 2.5,
            wall_steepness: 0.82,
            flat_share: 0.14,
        },
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::UplandDome, "Upland dome").about(
                "A broad arched crystalline or shield uplift rising smoothly above quiet interior plains.",
            ),
            shape: Shape::StructuralDome,
            stands_alone: true,
            landmark: true,
            parallel_ribs: false,
            block_tilted: false,
            radial_dome: true,
            decomposes_spurs: false,
            relief: 0.58,
            elongation: 1.28,
            wall_steepness: 0.48,
            flat_share: 0.24,
        },
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::FoothillSpur, "Foothill ridge").about(
                "A subordinate ridge spur, hogback, or upland hill flanking a major mountain spine.",
            ),
            shape: Shape::Hill,
            stands_alone: true,
            landmark: false,
            parallel_ribs: false,
            block_tilted: false,
            radial_dome: false,
            decomposes_spurs: false,
            relief: 0.72,
            elongation: 2.2,
            wall_steepness: 0.58,
            flat_share: 0.14,
        },
    ],
};

fn orogen_of_shape(shape: Shape) -> Option<&'static OrogenFormFacts> {
    match shape {
        Shape::Range => Some(OrogenForm::Cordillera.item()),
        Shape::FoldBelt => Some(OrogenForm::FoldRidge.item()),
        Shape::FaultBlocks => Some(OrogenForm::FaultBlock.item()),
        Shape::StructuralDome => Some(OrogenForm::UplandDome.item()),
        Shape::Hill => Some(OrogenForm::FoothillSpur.item()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// 2. Persisted Domain Payload (`OrogenDomain`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrogenDomain {
    pub form: OrogenForm,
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
    pub spine: Vec<Point>,
}

impl OrogenDomain {
    fn belt(bearing_rad: f64) -> Self {
        Self {
            form: OrogenForm::Cordillera,
            shape: Shape::Range,
            half_length_m: 0.,
            half_width_m: 0.,
            height_m: 0.,
            bearing_rad,
            asymmetry: 0.,
            wall_steepness: 0.7,
            flat_share: 0.1,
            tilt: 0.,
            steps: 0,
            spine: Vec::new(),
        }
    }

    fn from_form(f: &Form, facts: &OrogenFormFacts) -> Self {
        let mut spine: Vec<Point> = f.ridges.nodes.values().copied().collect();
        if spine.len() < 2 {
            let (s, c) = f.bearing.sin_cos();
            let hl = f.length.max(f.width);
            spine = vec![
                [f.center[0] - hl * c, f.center[1] - hl * s],
                [f.center[0] + hl * c, f.center[1] + hl * s],
            ];
        }
        Self {
            form: facts.entry.key,
            shape: f.kind,
            half_length_m: f.length.max(10.),
            half_width_m: f.width.max(10.),
            height_m: f.height,
            bearing_rad: f.bearing,
            asymmetry: f.asymmetry,
            wall_steepness: facts.wall_steepness,
            flat_share: facts.flat_share,
            tilt: if facts.block_tilted { 0.65 } else { 0. },
            steps: 0,
            spine,
        }
    }

    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }

    fn published_kind(&self) -> &'static str {
        self.shape.published_kind().unwrap_or("range")
    }
}

pub struct OrogenContext<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub structure: &'a Structure,
    pub world: WorldFrame,
    pub coasts: Option<&'a CoastIndex>,
    pub boundary: Option<&'a Boundary>,
    pub parent: Option<&'a SubjectSet<OrogenDomain>>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub controls: FormControls,
    pub has_parent: bool,
}

// ---------------------------------------------------------------------------
// 3. The `Orogens` Family
// ---------------------------------------------------------------------------

const OROGENIC_BELT: &str = "orogenic-belt";
const OROGEN_GROUND_SHARE: f64 = 0.085;
const OROGEN_CONCENTRATION: f64 = 0.46;
const OROGEN_CLUSTERING: f64 = 0.55;
const OROGEN_SPACING_SHARE: f64 = 0.045;
const MIN_OROGEN_SPACING_M: f64 = 320.;
const MAX_OROGEN_SPACING_M: f64 = 24_000.;
const OROGEN_SEARCH_SHARE: f64 = 0.16;
const GREAT_OROGEN_KM2: f64 = 18.;
const SPUR_CONSTITUENT_SHARE: f64 = 0.22;
const SPUR_WIDTH_SHARES: [f64; 2] = [0.22, 0.36];
const SPUR_LENGTH_SHARES: [f64; 2] = [0.42, 0.78];
const JUNCTION_BOOST: f64 = 1.35;
const INTERIOR_FAVOUR: f64 = 0.28;
const SEARCH_SAMPLES: f64 = 36.;

struct StructuralAxis {
    line: Geometry,
    points: Vec<Point>,
    length_m: f64,
    bounds: Bounds,
    favour: f64,
    compression: f64,
    extension: f64,
}

fn half_axes_of(ground_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let hw = (ground_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(12.);
    (hw * e, hw)
}

fn trace_spine(center: Point, half_len_m: f64, bearing_rad: f64, roll: Chance) -> Vec<Point> {
    let steps = 3usize;
    let step_m = (half_len_m / steps as f64).max(4.);
    let mut back = Vec::with_capacity(steps);
    let mut w_back = Walker {
        point: center,
        heading: bearing_rad + PI,
    };
    for i in 0..steps {
        w_back.advance(roll.signed([i as f64, 1.]) * 0.28, step_m);
        back.push(w_back.point);
    }
    back.reverse();
    back.push(center);
    let mut w_fwd = Walker {
        point: center,
        heading: bearing_rad,
    };
    for i in 0..steps {
        w_fwd.advance(roll.signed([i as f64, 2.]) * 0.28, step_m);
        back.push(w_fwd.point);
    }
    back
}

fn spine_geometry(points: &[Point], fallback: Point) -> Geometry {
    if points.len() >= 2 {
        Geometry::LineString {
            coordinates: points.iter().copied().map(Position::XY).collect(),
        }
    } else {
        Geometry::Point {
            coordinates: Position::XY(fallback),
        }
    }
}

fn dome_reach(dir: Point, strike_rad: f64, along_m: f64, across_m: f64) -> f64 {
    let (sin, cos) = strike_rad.sin_cos();
    let (on, off) = (dir[0] * cos + dir[1] * sin, dir[1] * cos - dir[0] * sin);
    along_m * across_m / (across_m * on).hypot(along_m * off).max(f64::MIN_POSITIVE)
}

struct Orogens<'a> {
    kernel: &'a dyn SpatialKernel,
    structure: &'a Structure,
    lithology: Lithology<'a>,
    coasts: Option<&'a CoastIndex>,
    boundary: Option<&'a Boundary>,
    scale: ScaleContext,
    seed: u64,
    prominence: f64,
    density: f64,
    asymmetry: f64,
    has_parent: bool,
    axes: Vec<StructuralAxis>,
}

impl<'a> Orogens<'a> {
    fn new(ctx: &OrogenContext<'a>) -> Result<Self, String> {
        let usual = FormControls::default();
        let lithology = Lithology::new(ctx.kernel, ctx.structure, ctx.seed, ctx.world)?;
        let mut axes = Vec::new();
        let mut push_axis = |points: Vec<Point>, favour: f64, compression: f64, extension: f64| {
            let line = Geometry::LineString {
                coordinates: points.iter().copied().map(Position::XY).collect(),
            };
            let length_m: f64 = points
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            if length_m > 0. {
                axes.push(StructuralAxis {
                    bounds: geometry_bounds(&line),
                    line,
                    points,
                    length_m,
                    favour,
                    compression,
                    extension,
                });
            }
        };
        for p in &ctx.structure.provinces {
            if p.crust.item().marine {
                continue;
            }
            for edge in &p.corridors.edges {
                let (Some(&a), Some(&b)) = (
                    p.corridors.nodes.get(&edge.from),
                    p.corridors.nodes.get(&edge.to),
                ) else {
                    continue;
                };
                let (favour, comp, ext) = match edge.attribute {
                    Corridor::Margin => (1.35, 1.0, 0.0),
                    Corridor::Suture => (1.20, 0.88, 0.0),
                    Corridor::Fault => (1.05, 0.30, 0.78),
                    Corridor::Rift => (0.95, 0.0, 0.95),
                };
                push_axis(vec![a, b], favour, comp, ext);
            }
        }
        for belt in &ctx.structure.belts {
            let (favour, comp, ext) = match belt.kind {
                BeltKind::VolcanicArc => (1.15, 0.85, 0.15),
                BeltKind::ContinentalRift => (1.0, 0.0, 0.92),
                _ => continue,
            };
            for path in trace_paths(&belt.geometry()) {
                push_axis(path.into_iter().map(xy).collect(), favour, comp, ext);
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
            prominence: (ctx.controls.prominence / usual.prominence).max(0.).sqrt(),
            density: ctx.controls.density / usual.density.max(1e-3),
            asymmetry: ctx.controls.asymmetry,
            has_parent: ctx.has_parent,
            axes,
        })
    }

    fn province_deformation(&self, p: &Province) -> f64 {
        let base: f64 = match p.crust {
            Crust::Metamorphic => 0.65,
            Crust::Volcanic => 0.45,
            Crust::Shield => 0.28,
            Crust::Sedimentary => 0.14,
            _ => 0.12,
        };
        let corridor_boost = p
            .corridors
            .edges
            .iter()
            .map(|e| match e.attribute {
                Corridor::Margin => 1.0,
                Corridor::Suture => 0.88,
                Corridor::Fault => 0.72,
                Corridor::Rift => 0.68,
            })
            .fold(0.0_f64, f64::max);
        base.max(corridor_boost)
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
        Ok(true)
    }

    fn setting_at(&self, p: Point, ground_km2: f64) -> Result<OrogenSetting, String> {
        let reach_m = (self.scale.finest_m * 4.).max(2_500.);
        let window = Bounds(
            p[0] - reach_m,
            p[1] - reach_m,
            p[0] + reach_m,
            p[1] + reach_m,
        );
        let mut compression = 0.0_f64;
        let mut extension = 0.0_f64;
        for axis in &self.axes {
            if !intersects(axis.bounds, window) {
                continue;
            }
            if let Some((_, _, off_m)) = project_onto_line(&axis.line, p) {
                if off_m <= reach_m {
                    let w = 1. - off_m / reach_m;
                    compression = compression.max(axis.compression * w);
                    extension = extension.max(axis.extension * w);
                }
            }
        }
        let bedding = self
            .lithology
            .at(p)?
            .map_or(0.35, |(_, rock)| rock.item().bedding);
        Ok(OrogenSetting {
            compression,
            extension,
            bedding,
            great: ground_km2 / (ground_km2 + GREAT_OROGEN_KM2),
        })
    }

    fn build_occurrence(
        &self,
        facts: &OrogenFormFacts,
        id: Id,
        (at, anchor): (Point, CarrierAnchor),
        (half_len_m, half_wid_m, height_m): (f64, f64, f64),
        (bearing_rad, bedding): (f64, f64),
    ) -> Occurrence<OrogenDomain> {
        let roll = Chance::for_seed(self.seed, "orogen.occurrence").about(&id.to_bytes());
        let spine = if facts.radial_dome {
            vec![at]
        } else {
            trace_spine(at, half_len_m, bearing_rad, roll)
        };
        let extent_m = 2. * half_wid_m;
        let mut radii = Radii::of_extent(extent_m);
        if facts.decomposes_spurs {
            radii = radii.with_constituents(SPUR_CONSTITUENT_SHARE * extent_m);
        }
        let steps = if bedding >= 0.65 {
            3
        } else if bedding >= 0.35 {
            2
        } else {
            0
        };
        let sign = if roll.unit([4., 0.]) < 0.5 { 1. } else { -1. };
        let tilt = if facts.block_tilted {
            sign * mix(0.48, 0.86, self.asymmetry)
        } else {
            sign * 0.16 * self.asymmetry
        };
        let geom = if facts.radial_dome {
            Geometry::Point {
                coordinates: Position::XY(at),
            }
        } else {
            spine_geometry(&spine, at)
        };
        let domain = OrogenDomain {
            form: facts.entry.key,
            shape: facts.shape,
            half_length_m: half_len_m,
            half_width_m: half_wid_m,
            height_m,
            bearing_rad,
            asymmetry: self.asymmetry * (0.65 + 0.35 * roll.unit([5., 0.])),
            wall_steepness: facts.wall_steepness,
            flat_share: facts.flat_share,
            tilt,
            steps,
            spine,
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

    fn known(&self, f: &Form) -> Option<Subject<OrogenDomain>> {
        let facts = orogen_of_shape(f.kind)?;
        let domain = OrogenDomain::from_form(f, facts);
        let extent_m = 2. * domain.half_width_m;
        let mut radii = Radii::of_extent(extent_m);
        if facts.decomposes_spurs {
            radii = radii.with_constituents(SPUR_CONSTITUENT_SHARE * extent_m);
        }
        let roles = RoleSet::default()
            .with_locus(f.center, 0.)
            .with_body(Body::new(f.geometry(), domain.half_width_m));
        Some(
            Subject::new(f.id, domain.published_kind(), f.geometry(), domain)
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

impl Family for Orogens<'_> {
    type Domain = OrogenDomain;
    type Ground = Arc<Form>;
    const KEY: FamilyKey = FamilyKey::Orogens;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<OrogenDomain>>, String> {
        if self.density <= 0. {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for p in &self.structure.provinces {
            if p.crust.item().marine || !intersects(geometry_bounds(&p.geometry), scale.frame) {
                continue;
            }
            let area_m2 = self.kernel.area(&p.geometry)?;
            if area_m2 <= 0. {
                continue;
            }
            let deformation = self.province_deformation(p);
            let span_m = area_m2.sqrt();
            let spacing_m =
                (OROGEN_SPACING_SHARE * span_m).clamp(MIN_OROGEN_SPACING_M, MAX_OROGEN_SPACING_M);
            let budget_km2 = OROGEN_GROUND_SHARE * deformation * self.density * (area_m2 / 1e6);
            if budget_km2 <= 0. {
                continue;
            }
            out.push(DistributionSpec {
                id: Id::v5(p.id, b"orogenic-belt"),
                kind: OROGENIC_BELT.into(),
                distribution: Distribution::new(p.geometry.clone(), budget_km2, spacing_m)
                    .with_uncertainty(OROGEN_SEARCH_SHARE * span_m)
                    .with_character(OROGEN_CONCENTRATION, OROGEN_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: OrogenDomain::belt(p.bearing),
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<OrogenDomain>, magnitude: f64) -> Radii {
        let (_, hw) = half_axes_of(magnitude, 2.2);
        Radii::of_extent(2. * hw)
    }

    fn sites(&self, search: &Search<'_, OrogenDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let window = Bounds(
            at[0] - within_m,
            at[1] - within_m,
            at[0] + within_m,
            at[1] + within_m,
        );
        let clear_m = self.scale.finest_m * 2.0;
        let step_m = clear_m.max(within_m / SEARCH_SAMPLES);
        let mut sites = Vec::new();
        for axis in &self.axes {
            if !intersects(axis.bounds, window) {
                continue;
            }
            let Some((_, nearest, off_m)) = project_onto_line(&axis.line, at) else {
                continue;
            };
            if off_m > within_m {
                continue;
            }
            let last = (axis.length_m / step_m).ceil().max(1.);
            let mid = nearest * axis.length_m / step_m;
            let span = within_m / step_m;
            let mut n = (mid - span).floor().max(0.);
            let hi = (mid + span).ceil().min(last);
            while n <= hi {
                let frac = (n * step_m / axis.length_m).min(1.);
                n += 1.;
                let Some((pt, strike)) = sample_line_fraction(&axis.line, frac) else {
                    continue;
                };
                if (pt[0] - at[0]).hypot(pt[1] - at[1]) > within_m
                    || !self.open_ground(pt, clear_m)?
                {
                    continue;
                }
                let end_near = axis
                    .points
                    .first()
                    .into_iter()
                    .chain(axis.points.last())
                    .any(|ep| (ep[0] - pt[0]).hypot(ep[1] - pt[1]) <= step_m * 1.5);
                let j_mult = if end_near { JUNCTION_BOOST } else { 1.0 };
                sites.push(Site {
                    point: pt,
                    anchor: CarrierAnchor::Free,
                    weight: axis.favour * j_mult,
                    bearing_rad: strike[1].atan2(strike[0]),
                });
            }
        }
        if self.open_ground(at, clear_m)? {
            let strike = search
                .established
                .or(search.distribution)
                .map_or(0., |s| s.domain.bearing_rad);
            sites.push(Site {
                point: at,
                anchor: CarrierAnchor::Free,
                weight: INTERIOR_FAVOUR,
                bearing_rad: strike,
            });
        }
        Ok(sites)
    }

    fn localize(
        &self,
        id: Id,
        _: &Subject<OrogenDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<OrogenDomain>, String> {
        let setting = self.setting_at(site.point, magnitude)?;
        let facts = draw_weighed(&OROGEN_FORMS, self.seed, "orogen.form", id, &setting)
            .unwrap_or(OrogenForm::FoothillSpur.item());
        let (half_len_m, half_wid_m) = half_axes_of(magnitude, facts.elongation);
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

    fn settle(&self, subject: &mut Subject<OrogenDomain>, site: &Site) -> Result<(), String> {
        let prev = subject.locus_point();
        let (dx, dy) = (site.point[0] - prev[0], site.point[1] - prev[1]);
        for pt in &mut subject.domain.spine {
            pt[0] += dx;
            pt[1] += dy;
        }
        subject.domain.bearing_rad = site.bearing_rad;
        subject.geometry = if subject.domain.form.item().radial_dome {
            Geometry::Point {
                coordinates: Position::XY(site.point),
            }
        } else {
            spine_geometry(&subject.domain.spine, site.point)
        };
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<OrogenDomain>,
    ) -> Result<Articulation<Arc<Form>>, String> {
        let d = &subject.domain;
        let facts = d.form.item();
        let center = subject.locus_point();
        let support_pad = d.half_length_m.max(d.half_width_m) * 1.45;
        if !self.open_ground(center, support_pad.min(self.scale.span_m * 0.12))? {
            return Ok(Articulation::default());
        }
        let edge = Edge::of_map(
            self.seed ^ 0x0706_e401,
            "orogen ground",
            self.scale.finest_m.min(0.25 * d.half_width_m).max(1.),
        );
        let body = if facts.radial_dome || d.spine.len() < 2 {
            let reach =
                |dir: Point| dome_reach(dir, d.bearing_rad, d.half_length_m, d.half_width_m);
            halo(self.kernel, center, &reach, &edge)?.map(|poly| Body::new(poly, d.half_width_m))
        } else {
            let line = spine_geometry(&d.spine, center);
            corridor(self.kernel, &line, &|_, _| d.half_width_m, &edge)?
                .map(|poly| Body::new(poly, d.half_width_m))
        };

        let mut form = Form {
            framework: None,
            id: subject.place_id,
            kind: d.shape,
            center,
            bearing: d.bearing_rad,
            length: d.half_length_m,
            width: d.half_width_m,
            asymmetry: d.asymmetry,
            height: d.height_m,
            ridges: if d.spine.len() >= 2 {
                Graph::drawn(subject.place_id, &d.spine, 1.)?
            } else {
                Graph::default()
            },
            pinned: subject.authority.locks_position(),
        };
        let key = self.seed ^ (subject.place_id.0 as u64);
        if facts.parallel_ribs {
            form.parallels(key, facts.block_tilted);
            let stations: BTreeMap<Id, [f64; 2]> = form
                .ridges
                .edges
                .iter()
                .map(|e| (e.id, [0.92, 0.78]))
                .collect();
            form.framework = Some(Framework::Sculpted {
                polarity: 1.,
                wall: d.wall_steepness,
                flat: d.flat_share,
                steps: d.steps,
                tilt: d.tilt,
                stations,
            });
        } else if facts.radial_dome {
            form.framework = Some(Framework::Sculpted {
                polarity: 1.,
                wall: d.wall_steepness,
                flat: d.flat_share,
                steps: d.steps,
                tilt: d.tilt,
                stations: BTreeMap::new(),
            });
        } else {
            let stations: BTreeMap<Id, [f64; 2]> = form
                .ridges
                .edges
                .iter()
                .enumerate()
                .map(|(idx, e)| {
                    let u = idx as f64 / form.ridges.edges.len().max(1) as f64;
                    let crest = (0.72 + 0.28 * (PI * u).sin()).clamp(0.45, 1.0);
                    (e.id, [crest, crest * 0.92])
                })
                .collect();
            form.framework = Some(Framework::Crests { stations });
        }
        if !facts.radial_dome && !form.ridges.edges.is_empty() {
            subject.geometry = form.ridges.geometry();
        }
        Ok(Articulation {
            body,
            ground: vec![Arc::new(form)],
        })
    }

    fn decompose(
        &self,
        whole: &Subject<OrogenDomain>,
    ) -> Result<Vec<Occurrence<OrogenDomain>>, String> {
        let facts = whole.domain.form.item();
        if !facts.decomposes_spurs || whole.domain.spine.len() < 2 {
            return Ok(Vec::new());
        }
        let roll = Chance::for_seed(self.seed, "orogen.spurs").about(&whole.place_id.to_bytes());
        let hw = whole.domain.half_width_m;
        let spur_facts = OrogenForm::FoothillSpur.item();
        let mut segments = Vec::new();
        for (idx, w) in whole.domain.spine.windows(2).enumerate() {
            let mid = [0.5 * (w[0][0] + w[1][0]), 0.5 * (w[0][1] + w[1][1])];
            let along = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]);
            for (s_idx, side) in [-1.0_f64, 1.0_f64].into_iter().enumerate() {
                let spur_roll = roll.nth((idx * 2 + s_idx) as i32);
                let angle = along + side * spur_roll.between([0., 0.], [1.05, 1.48]);
                let dir = [angle.cos(), angle.sin()];
                let inner = 0.55 * hw;
                let outer = 1.85 * hw;
                segments.push(NetworkSegment {
                    id: Id::v5(whole.place_id, &((idx * 2 + s_idx) as u64).to_le_bytes()),
                    points: vec![
                        [mid[0] + dir[0] * inner, mid[1] + dir[1] * inner],
                        [mid[0] + dir[0] * outer, mid[1] + dir[1] * outer],
                    ],
                    weight: 1.0,
                });
            }
        }
        let mut crest_core = Occupied::new();
        for &pt in &whole.domain.spine {
            crest_core.insert_disc(pt, 0.36 * hw);
        }
        let spacing_m = (0.65 * hw).max(80.);
        let organized = organize_on_network(
            &segments,
            &crest_core,
            &NetworkOrganizeSpec {
                seed: self.seed ^ (whole.place_id.0 as u64),
                purpose: "orogen flank spurs",
                sample_step_m: 0.35 * spacing_m,
                along_strike_spacing_m: spacing_m,
                cross_strike_spacing_m: 1.4 * spacing_m,
                junction_boost: 0.25,
                min_score: 0.35,
            },
            &|pt, _| {
                let clear = SPUR_WIDTH_SHARES[1] * hw;
                if !self.open_ground(pt, clear)? {
                    return Ok(0.);
                }
                Ok(0.85)
            },
        )?;
        let center = whole.locus_point();
        let mut parts = Vec::new();
        for (n, site) in organized.sites.into_iter().enumerate() {
            let sr = roll.nth(100 + n as i32);
            let spur_hw = hw * sr.between([0., 0.], SPUR_WIDTH_SHARES);
            let spur_hl = hw
                * sr.between([1., 0.], SPUR_LENGTH_SHARES)
                    .max(spur_hw / hw * 1.4);
            let spur_h =
                generative::physical_relief(spur_hw, spur_facts.wall_steepness, self.prominence)
                    .min(0.68 * whole.domain.height_m);
            let (dx, dy) = (site.point[0] - center[0], site.point[1] - center[1]);
            let radial_share = dx.hypot(dy) / hw.max(1.);
            let bedding = self
                .lithology
                .at(site.point)?
                .map_or(0.3, |(_, r)| r.item().bedding);
            parts.push(self.build_occurrence(
                spur_facts,
                Id::v5(whole.place_id, &(n as u64).to_le_bytes()),
                (
                    site.point,
                    CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone: BodyZone::Flank,
                        azimuth_rad: dy.atan2(dx),
                        radial_share,
                    },
                ),
                (spur_hl, spur_hw, spur_h),
                (site.strike[1].atan2(site.strike[0]), bedding),
            ));
        }
        Ok(parts)
    }

    fn effects(&self, _: &Subject<OrogenDomain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<OrogenDomain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<OrogenDomain>) -> f64 {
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

impl Landforms {
    pub fn orogen_subject(&self, id: Id) -> Option<Subject<OrogenDomain>> {
        self.orogens.get(id).ok().flatten()
    }

    pub fn orogen_subjects(&self) -> Vec<Subject<OrogenDomain>> {
        self.orogens.all().unwrap_or_default()
    }

    pub fn resolve_orogens(&mut self, ctx: OrogenContext<'_>) -> Result<(), String> {
        if ctx.controls.density <= 0. {
            self.orogens = SubjectSet::default();
            return Ok(());
        }
        let family = Orogens::new(&ctx)?;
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
        self.orogens = resolved.set;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{spatial::Node, structure::Province};
    use atlas_gis::geometry::NativeGeos;

    fn map_of(frame: Bounds, finest_m: f64) -> ScaleContext {
        ScaleContext::from_sampling(frame, finest_m, 1, false, true)
    }

    fn suture_province(frame: Bounds) -> Structure {
        let mut corridors = Graph::default();
        let a = Node {
            id: Id::from_name("suture-a"),
            position: [frame.0 + 15_000., 0.5 * (frame.1 + frame.3)],
        };
        let b = Node {
            id: Id::from_name("suture-b"),
            position: [frame.2 - 15_000., 0.5 * (frame.1 + frame.3)],
        };
        corridors.connect(a, b, Corridor::Suture);
        Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("orogen-prov"),
                parent: Id::NIL,
                geometry: atlas_map::regions::rectangle(frame),
                center: [0.5 * (frame.0 + frame.2), 0.5 * (frame.1 + frame.3)],
                crust: Crust::Metamorphic,
                bearing: 0.,
                length: frame.2 - frame.0,
                corridors,
            })],
            belts: vec![],
        }
    }

    #[test]
    fn deformed_provinces_localize_ranges_and_decompose_flanking_hill_spurs_on_finer_maps() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 160_000., 160_000.);
        let structure = suture_province(frame);
        let world_frame = WorldFrame {
            bounds: frame,
            geography: None,
        };
        let coarse = map_of(frame, 2_500.);
        let mut parent = Landforms::default();
        parent
            .resolve_orogens(OrogenContext {
                kernel: &k,
                structure: &structure,
                world: world_frame,
                coasts: None,
                boundary: None,
                parent: None,
                scale: coarse,
                seed: 23,
                controls: FormControls::default(),
                has_parent: false,
            })
            .unwrap();
        let parent_ranges: Vec<_> = parent
            .orogen_subjects()
            .into_iter()
            .filter(|s| !s.is_distribution())
            .collect();
        assert!(
            !parent_ranges.is_empty(),
            "expected localized mountain ranges"
        );
        assert!(
            !parent.forms.is_empty(),
            "articulated ranges add 3D Form relief"
        );

        let fine = map_of(frame, 250.);
        let mut child = Landforms {
            forms: parent.forms.clone(),
            ..Default::default()
        };
        child
            .resolve_orogens(OrogenContext {
                kernel: &k,
                structure: &structure,
                world: world_frame,
                coasts: None,
                boundary: None,
                parent: Some(&parent.orogens),
                scale: fine,
                seed: 23,
                controls: FormControls::default(),
                has_parent: true,
            })
            .unwrap();
        for range in &parent_ranges {
            assert!(
                child.orogen_subject(range.place_id).is_some(),
                "inherited range place_id stays stable across scales"
            );
        }
        let spurs: Vec<_> = child
            .orogen_subjects()
            .into_iter()
            .filter(|s| {
                s.kind == "hill"
                    && s.relations
                        .iter()
                        .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
            })
            .collect();
        assert!(
            !spurs.is_empty(),
            "finer maps decompose ranges into PartOf flanking hill spurs"
        );
        assert!(
            child.forms.len() > parent.forms.len(),
            "decomposed spurs and finer hills articulate new 3D relief"
        );
    }
}
