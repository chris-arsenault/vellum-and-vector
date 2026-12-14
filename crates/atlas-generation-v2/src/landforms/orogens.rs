//! Mountain ranges, structural ridge belts, upland domes, submarine spreading ridges, subduction
//! trenches, and flanking foothill spurs: the `Orogens` [`Family`] of [`crate::resolution`].
//!
//! Deformed terrestrial provinces and marine plate-boundary belts open spatial intensity
//! [`Distribution`]s. [`resolve`] localizes terrestrial ranges and hills along structural
//! corridors and submarine ridges/trenches strictly in open ocean water, draws each feature's
//! [`MountainForm`] from [`MOUNTAIN_FORMS`], shapes its occupied [`Body`] and 3D [`Form`]
//! footprint with [`atlas_chance::profile::shape`], and decomposes major ranges and spreading
//! ridges into `PartOf` flanking spurs and axial rift segments as `ScaleContext` refines.
use super::edifice_form::oval;
use super::mountain_form::{
    MountainBelt, MountainForm, MountainGround, MOUNTAIN_FORMS,
};
use super::rims::{corridor_ring, shape_closed_ring};
use super::*;
use crate::{
    chance::{Chance, Walker},
    continents::CoastIndex,
    figures::Figured,
    resolution::{
        draw_weighed, organize_on_network, project_onto_line, resolve, sample_line_fraction,
        Articulation, Authority, Body, BodyZone, CarrierAnchor, Distribution, DistributionSpec,
        Effect, Family, FamilyKey, NetworkOrganizeSpec, NetworkSegment, Occupied, Occurrence,
        Radii, RoleSet, Salience, Search, SemanticRelation, Site, Subject, SubjectSet,
    },
    scale::{ScaleContext, WorldFrame},
    spatial::{edge_distance, intersects, mix, trace_paths, xy, Boundary, Graph, Node, Point},
    store::geometry_bounds,
    structure::{BeltKind, Corridor, Crust, Lithology, Structure},
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{regions::polygon, spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, f64::consts::PI, sync::Arc};

// ---------------------------------------------------------------------------
// 1. Catalogue of Orogenic Forms (`OROGEN_FORMS`)
// ---------------------------------------------------------------------------

/// Structural habit of an orogenic range, dome, submarine plate-boundary belt, or foothill spur.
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
    SpreadingRidge,
    SubductionTrench,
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
    pub marine: bool,
    pub block_tilted: bool,
    pub radial_dome: bool,
    pub decomposes_spurs: bool,
    pub relief: f64,
    pub elongation: f64,
    pub wall_steepness: f64,
    pub flat_share: f64,
}

impl OrogenForm {
    pub const ALL: [Self; 7] = [
        Self::Cordillera,
        Self::FoldRidge,
        Self::FaultBlock,
        Self::UplandDome,
        Self::FoothillSpur,
        Self::SpreadingRidge,
        Self::SubductionTrench,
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
    /// One on a submarine spreading ridge belt, nought elsewhere.
    #[serde(default)]
    pub spreading: f64,
    /// One on a submarine subduction trench belt, nought elsewhere.
    #[serde(default)]
    pub subduction: f64,
}

impl Inputs for OrogenSetting {
    fn typical() -> Self {
        Self {
            compression: 0.65,
            extension: 0.25,
            bedding: 0.4,
            great: 0.5,
            spreading: 0.,
            subduction: 0.,
        }
    }
}

impl Weighed<OrogenSetting> for OrogenFormFacts {
    fn weight(&self, at: &OrogenSetting) -> f64 {
        let dry = (1. - at.spreading.max(at.subduction)).clamp(0., 1.);
        match self.entry.key {
            OrogenForm::Cordillera => {
                dry * at.great * (0.35 + 1.25 * at.compression) * (1.15 - 0.55 * at.bedding)
            }
            OrogenForm::FoldRidge => {
                dry * at.great * (0.20 + 1.15 * at.compression) * (0.35 + 1.10 * at.bedding)
            }
            OrogenForm::FaultBlock => {
                dry * at.great * (0.20 + 1.35 * at.extension) * (1.05 - 0.30 * at.compression)
            }
            OrogenForm::UplandDome => {
                dry * at.great
                    * (1. - 0.65 * at.compression)
                    * (1. - 0.65 * at.extension)
                    * (1.1 - 0.7 * at.bedding)
            }
            OrogenForm::FoothillSpur => {
                dry * (1. - at.great) * (0.65 + 0.55 * (at.compression + at.extension))
            }
            OrogenForm::SpreadingRidge => at.spreading.max(0.) * (0.4 + 1.2 * at.great),
            OrogenForm::SubductionTrench => at.subduction.max(0.) * (0.4 + 1.2 * at.great),
        }
    }
}

pub static OROGEN_FORMS: Catalogue<OrogenFormFacts> = Catalogue {
    id: "orogenForms",
    name: "Orogenic forms",
    about: "Structural habits of mountain ranges, folded belts, fault-block ridges, upland domes, submarine spreading ridges, subduction trenches, and foothill spurs.",
    items: &[
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::Cordillera, "Cordillera massif").about(
                "A branching crystalline or metamorphic mountain spine with deep flank valleys and radiating spurs.",
            ),
            shape: Shape::Range,
            stands_alone: true,
            landmark: true,
            marine: false,
            block_tilted: false,
            radial_dome: false,
            decomposes_spurs: true,
            relief: 1.18,
            elongation: 5.2,
            wall_steepness: 0.78,
            flat_share: 0.06,
        },
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::FoldRidge, "Folded ridge belt").about(
                "Interfering anticlinal ridges and breached synclinal valleys formed where bedded strata are compressed.",
            ),
            shape: Shape::FoldBelt,
            stands_alone: true,
            landmark: true,
            marine: false,
            block_tilted: false,
            radial_dome: false,
            decomposes_spurs: true,
            relief: 0.92,
            elongation: 4.6,
            wall_steepness: 0.68,
            flat_share: 0.12,
        },
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::FaultBlock, "Fault-block range").about(
                "Tilted horst blocks presenting a steep faceted fault face on one side and a longer back-slope on the other.",
            ),
            shape: Shape::FaultBlocks,
            stands_alone: true,
            landmark: true,
            marine: false,
            block_tilted: true,
            radial_dome: false,
            decomposes_spurs: true,
            relief: 0.98,
            elongation: 4.4,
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
            marine: false,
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
            marine: false,
            block_tilted: false,
            radial_dome: false,
            decomposes_spurs: false,
            relief: 0.72,
            elongation: 2.2,
            wall_steepness: 0.58,
            flat_share: 0.14,
        },
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::SpreadingRidge, "Mid-ocean spreading ridge").about(
                "A submarine divergent ridge belt with axial rift valley, abyssal fault blocks, and orthogonal transform offsets.",
            ),
            shape: Shape::SpreadingRidge,
            stands_alone: true,
            landmark: true,
            marine: true,
            block_tilted: false,
            radial_dome: false,
            decomposes_spurs: true,
            relief: 0.95,
            elongation: 4.5,
            wall_steepness: 0.56,
            flat_share: 0.10,
        },
        OrogenFormFacts {
            entry: Entry::new(OrogenForm::SubductionTrench, "Subduction trench").about(
                "A curved abyssal seafloor foredeep with outer flexural rise and steep inner prism wall.",
            ),
            shape: Shape::Trench,
            stands_alone: true,
            landmark: true,
            marine: true,
            block_tilted: true,
            radial_dome: false,
            decomposes_spurs: false,
            relief: 1.45,
            elongation: 5.0,
            wall_steepness: 0.72,
            flat_share: 0.08,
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
        Shape::SpreadingRidge => Some(OrogenForm::SpreadingRidge.item()),
        Shape::Trench => Some(OrogenForm::SubductionTrench.item()),
        _ => None,
    }
}

fn default_profile_for(form: OrogenForm) -> MountainForm {
    match form {
        OrogenForm::Cordillera => MountainForm::CordilleranDissected,
        OrogenForm::FoldRidge => MountainForm::FoldThrustBelt,
        OrogenForm::FaultBlock => MountainForm::FaultBlockFront,
        OrogenForm::UplandDome | OrogenForm::FoothillSpur => MountainForm::WornMassif,
        OrogenForm::SpreadingRidge => MountainForm::SpreadingRidge,
        OrogenForm::SubductionTrench => MountainForm::SubductionTrench,
    }
}

// ---------------------------------------------------------------------------
// 2. Persisted Domain Payload (`OrogenDomain`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrogenDomain {
    pub form: OrogenForm,
    pub profile: MountainForm,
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
            profile: MountainForm::CordilleranDissected,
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

    fn marine_belt(form: OrogenForm, bearing_rad: f64, half_width_m: f64, spine: Vec<Point>) -> Self {
        let facts = form.item();
        Self {
            form,
            profile: default_profile_for(form),
            shape: facts.shape,
            half_length_m: 0.,
            half_width_m,
            height_m: 0.,
            bearing_rad,
            asymmetry: 0.25,
            wall_steepness: facts.wall_steepness,
            flat_share: facts.flat_share,
            tilt: if facts.block_tilted { 0.55 } else { 0. },
            steps: 0,
            spine,
        }
    }

    fn from_form(f: &Form, facts: &OrogenFormFacts) -> Self {
        let mut spine: Vec<Point> = if !f.ridges.edges.is_empty() {
            trace_paths(&f.ridges.geometry())
                .into_iter()
                .max_by_key(|p| p.len())
                .map(|p| p.into_iter().map(xy).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if spine.len() < 2 && !facts.radial_dome {
            let (s, c) = f.bearing.sin_cos();
            let hl = f.length.max(f.width);
            spine = vec![
                [f.center[0] - hl * c, f.center[1] - hl * s],
                [f.center[0] + hl * c, f.center[1] + hl * s],
            ];
        }
        let profile = match &f.framework {
            Some(Framework::Orogen { form, .. }) => *form,
            _ => default_profile_for(facts.entry.key),
        };
        Self {
            form: facts.entry.key,
            profile,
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
const MARINE_OROGEN_BELT: &str = "marine-orogen-belt";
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
    id: Id,
    line: Geometry,
    points: Vec<Point>,
    length_m: f64,
    half_width_m: f64,
    bounds: Bounds,
    favour: f64,
    compression: f64,
    extension: f64,
    marine_kind: Option<OrogenForm>,
}

fn half_axes_of(ground_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let hw = (ground_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(12.);
    (hw * e, hw)
}

fn trace_spine(
    center: Point,
    half_len_m: f64,
    half_wid_m: f64,
    bearing_rad: f64,
    profile: MountainForm,
    tilt: f64,
    roll: Chance,
) -> Vec<Point> {
    let (steps, turn_amp, zig_share, scarp_shift) = match profile {
        MountainForm::AlpineGlaciated => (5usize, 0.30, 0.18, 0.0),
        MountainForm::CordilleranDissected => (6usize, 0.28, 0.04, 0.0),
        MountainForm::FaultBlockFront => {
            let side = if tilt >= 0. { 1. } else { -1. };
            (5usize, 0.09, 0.0, 0.30 * side)
        }
        MountainForm::FoldThrustBelt => (5usize, 0.20, 0.0, 0.0),
        MountainForm::WornMassif => (3usize, 0.18, 0.0, 0.0),
        MountainForm::SpreadingRidge => (5usize, 0.12, 0.0, 0.0),
        MountainForm::SubductionTrench => (5usize, 0.14, 0.0, 0.0),
    };
    let orth = bearing_rad + PI * 0.5;
    let shifted_center = [
        center[0] + scarp_shift * half_wid_m * orth.cos(),
        center[1] + scarp_shift * half_wid_m * orth.sin(),
    ];
    let step_m = (half_len_m / steps as f64).max(4.);
    let mut pts = Vec::with_capacity(steps * 2 + 1);
    let mut w_back = Walker {
        point: shifted_center,
        heading: bearing_rad + PI,
    };
    for i in 0..steps {
        w_back.advance(roll.signed([i as f64, 1.]) * turn_amp, step_m);
        pts.push(w_back.point);
    }
    pts.reverse();
    pts.push(shifted_center);
    let mut w_fwd = Walker {
        point: shifted_center,
        heading: bearing_rad,
    };
    for i in 0..steps {
        w_fwd.advance(roll.signed([i as f64, 2.]) * turn_amp, step_m);
        pts.push(w_fwd.point);
    }
    if zig_share > 0. && pts.len() >= 5 {
        let total = (pts.len() - 1) as f64;
        for (idx, pt) in pts.iter_mut().enumerate() {
            if idx == 0 || idx + 1 == total as usize + 1 {
                continue;
            }
            let env = (PI * idx as f64 / total).sin();
            let sign = if idx % 2 == 0 { 1. } else { -1. };
            let amp = zig_share * half_wid_m * env * (0.72 + 0.56 * roll.unit([idx as f64, 9.]));
            pt[0] += sign * amp * orth.cos();
            pt[1] += sign * amp * orth.sin();
        }
    }
    pts
}

fn sample_spine_point_and_tangent(spine: &[Point], u: f64, fallback_bearing: f64) -> (Point, Point) {
    if spine.is_empty() {
        return ([0., 0.], [fallback_bearing.cos(), fallback_bearing.sin()]);
    }
    if spine.len() == 1 {
        return (spine[0], [fallback_bearing.cos(), fallback_bearing.sin()]);
    }
    let seg_lens: Vec<f64> = spine
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .collect();
    let total: f64 = seg_lens.iter().sum();
    if total <= 1e-6 {
        return (spine[0], [fallback_bearing.cos(), fallback_bearing.sin()]);
    }
    let target = u.clamp(0., 1.) * total;
    let mut acc = 0.0_f64;
    for (w, &len) in spine.windows(2).zip(&seg_lens) {
        if acc + len >= target || len <= 1e-9 {
            let t = if len > 1e-9 {
                ((target - acc) / len).clamp(0., 1.)
            } else {
                0.
            };
            let pt = [w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])];
            let dir = if len > 1e-9 {
                [(w[1][0] - w[0][0]) / len, (w[1][1] - w[0][1]) / len]
            } else {
                [fallback_bearing.cos(), fallback_bearing.sin()]
            };
            return (pt, dir);
        }
        acc += len;
    }
    let last = *spine.last().unwrap();
    let prev = spine[spine.len() - 2];
    let len = (last[0] - prev[0]).hypot(last[1] - prev[1]).max(1e-9);
    (last, [(last[0] - prev[0]) / len, (last[1] - prev[1]) / len])
}

fn connect_polyline_nodes(
    graph: &mut Graph<f64>,
    stations: &mut BTreeMap<Id, [f64; 2]>,
    tag: Id,
    pts: &[Point],
    weights: &[f64],
    attr: f64,
) -> Vec<Node> {
    let mut nodes: Vec<Node> = Vec::with_capacity(pts.len());
    for (i, &pt) in pts.iter().enumerate() {
        if nodes
            .last()
            .is_some_and(|prev| (prev.position[0] - pt[0]).hypot(prev.position[1] - pt[1]) <= 1e-3)
        {
            continue;
        }
        nodes.push(Node {
            id: Id::v5(tag, &(i as u64).to_be_bytes()),
            position: pt,
        });
    }
    for i in 0..nodes.len().saturating_sub(1) {
        let a = nodes[i].clone();
        let b = nodes[i + 1].clone();
        let edge_id = Id::v5(a.id, &b.id.to_bytes());
        let w0 = weights.get(i).copied().unwrap_or(0.75);
        let w1 = weights.get(i + 1).copied().unwrap_or(w0);
        graph.connect(a, b, attr);
        stations.insert(edge_id, [w0, w1]);
    }
    nodes
}

fn connect_spur_from_node(
    graph: &mut Graph<f64>,
    stations: &mut BTreeMap<Id, [f64; 2]>,
    root: Node,
    root_weight: f64,
    tag: Id,
    pts: &[Point],
    weights: &[f64],
    attr: f64,
) -> Vec<Node> {
    let mut branch_nodes = vec![root];
    let mut prev_w = root_weight;
    for (i, &pt) in pts.iter().enumerate() {
        let prev = branch_nodes.last().unwrap().clone();
        if (prev.position[0] - pt[0]).hypot(prev.position[1] - pt[1]) <= 1e-3 {
            continue;
        }
        let next = Node {
            id: Id::v5(tag, &(i as u64).to_be_bytes()),
            position: pt,
        };
        let next_w = weights.get(i).copied().unwrap_or(0.28);
        let edge_id = Id::v5(prev.id, &next.id.to_bytes());
        graph.connect(prev, next.clone(), attr);
        stations.insert(edge_id, [prev_w, next_w]);
        branch_nodes.push(next);
        prev_w = next_w;
    }
    branch_nodes
}

/// Build habit-specific 2D/3D mountain ridge and trench spline networks (`Graph<f64>` + crest
/// station weights) keyed by [`MountainForm`].
pub(crate) fn build_mountain_ridge_splines<F>(
    place_id: Id,
    seed: u64,
    center: Point,
    active_spine: &[Point],
    d: &OrogenDomain,
    marine_ok: F,
) -> Result<(Graph<f64>, BTreeMap<Id, [f64; 2]>), String>
where
    F: Fn(Point) -> Result<bool, String>,
{
    let mut graph = Graph::default();
    let mut stations = BTreeMap::new();
    let hw = d.half_width_m.max(12.);
    let hl = d.half_length_m.max(hw);
    let roll = Chance::for_seed(seed, "orogen.ridge.splines").about(&place_id.to_bytes());
    let crest_noise = Chance::for_seed(seed, "orogen.crest.stations")
        .about(&place_id.to_bytes())
        .noise((hl * 0.55).max(80.), 3);
    // Multi-massif + individual peak-and-pass (saddle/col) modulation along long divides.
    let massif_wave = roll.nth(301).noise((hw * 1.65).max(60.), 2);
    let peak_wave = roll.nth(302).noise((hw * 0.48).max(30.), 3);

    match d.profile {
        MountainForm::AlpineGlaciated => {
            let n = ((2.1 * hl / hw).round() as usize).clamp(11, 27);
            let mut trunk_pts = Vec::with_capacity(n);
            let mut trunk_tan = Vec::with_capacity(n);
            let mut trunk_w = Vec::with_capacity(n);
            for i in 0..n {
                let u = i as f64 / (n - 1) as f64;
                let (mut pt, tan) = sample_spine_point_and_tangent(active_spine, u, d.bearing_rad);
                let orth = [-tan[1], tan[0]];
                let tip_env = (PI * u).sin().powf(0.36);
                if i > 0 && i + 1 < n {
                    let sign = if i % 2 == 0 { 1. } else { -1. };
                    let cusp = sign * hw * (0.09 + 0.12 * roll.unit([i as f64, 0.])) * tip_env;
                    pt[0] += cusp * orth[0];
                    pt[1] += cusp * orth[1];
                }
                let massif = massif_wave.signed(pt);
                let horn = peak_wave.signed(pt);
                let h = (tip_env * (0.74 + 0.28 * massif + 0.26 * horn)).clamp(0.34, 1.24);
                trunk_pts.push(pt);
                trunk_tan.push(tan);
                trunk_w.push(h);
            }
            // Boost summit horns where major arête spurs meet the main divide; leave cols open.
            let mut spur_plan = Vec::new();
            for i in 1..trunk_pts.len().saturating_sub(1) {
                if trunk_w[i] < 0.50 && i % 2 == 1 {
                    continue;
                }
                let both = trunk_w[i] > 0.88 || roll.unit([i as f64, 1.]) < 0.42;
                trunk_w[i] = (trunk_w[i] + if both { 0.14 } else { 0.08 }).min(1.30);
                spur_plan.push((i, both));
            }
            let nodes = connect_polyline_nodes(
                &mut graph,
                &mut stations,
                Id::v5(place_id, b"alpine-divide"),
                &trunk_pts,
                &trunk_w,
                1.0,
            );
            for (i, both) in spur_plan {
                if i >= nodes.len().saturating_sub(1) {
                    continue;
                }
                let tan = trunk_tan[i.min(trunk_tan.len() - 1)];
                let base_ang = tan[1].atan2(tan[0]);
                let primary_side = if i % 2 == 0 { 1. } else { -1. };
                for (s_idx, side) in [primary_side, -primary_side].into_iter().enumerate() {
                    if s_idx == 1 && !both {
                        continue;
                    }
                    let sr = roll.nth((i * 4 + s_idx) as i32);
                    let len = hw * sr.between([0., 0.], [0.62, 0.96]);
                    let mut w = Walker {
                        point: nodes[i].position,
                        heading: base_ang + side * sr.between([1., 0.], [1.20, 1.52]),
                    };
                    let mut spur_pts = Vec::with_capacity(4);
                    for step in 0..4 {
                        w.advance(sr.signed([step as f64, 2.]) * 0.24, len * 0.25);
                        spur_pts.push(w.point);
                    }
                    let hw0 = trunk_w[i];
                    let spur_nodes = connect_spur_from_node(
                        &mut graph,
                        &mut stations,
                        nodes[i].clone(),
                        hw0 * 0.92,
                        Id::v5(place_id, format!("alpine-spur-{i}-{s_idx}").as_bytes()),
                        &spur_pts,
                        &[hw0 * 0.74, hw0 * 0.54, hw0 * 0.34, 0.16],
                        0.56,
                    );
                    if spur_nodes.len() >= 4 && sr.unit([8., 0.]) < 0.72 {
                        let fork_root = spur_nodes[2].clone();
                        let fork_side = if sr.unit([9., 0.]) < 0.5 { 1. } else { -1. };
                        let sub_ang = w.heading + fork_side * sr.between([10., 0.], [0.62, 0.95]);
                        let sub_len = len * sr.between([11., 0.], [0.30, 0.46]);
                        let p1 = [
                            fork_root.position[0] + 0.5 * sub_len * sub_ang.cos(),
                            fork_root.position[1] + 0.5 * sub_len * sub_ang.sin(),
                        ];
                        let p2 = [
                            fork_root.position[0] + sub_len * (sub_ang + 0.14 * fork_side).cos(),
                            fork_root.position[1] + sub_len * (sub_ang + 0.14 * fork_side).sin(),
                        ];
                        connect_spur_from_node(
                            &mut graph,
                            &mut stations,
                            fork_root,
                            hw0 * 0.54,
                            Id::v5(place_id, format!("alpine-sub-{i}-{s_idx}").as_bytes()),
                            &[p1, p2],
                            &[hw0 * 0.34, 0.14],
                            0.34,
                        );
                    }
                }
            }
        }
        MountainForm::CordilleranDissected => {
            let n = ((2.3 * hl / hw).round() as usize).clamp(13, 29);
            let mut trunk_pts = Vec::with_capacity(n);
            let mut trunk_tan = Vec::with_capacity(n);
            let mut trunk_w = Vec::with_capacity(n);
            for i in 0..n {
                let u = i as f64 / (n - 1) as f64;
                let (mut pt, tan) = sample_spine_point_and_tangent(active_spine, u, d.bearing_rad);
                let orth = [-tan[1], tan[0]];
                let tip_env = (PI * u).sin().powf(0.34);
                if i > 0 && i + 1 < n {
                    let sway = hw * 0.08 * roll.signed([i as f64, 15.]) * tip_env;
                    pt[0] += sway * orth[0];
                    pt[1] += sway * orth[1];
                }
                let massif = massif_wave.signed(pt);
                let peak = peak_wave.signed(pt);
                let h = (tip_env * (0.72 + 0.28 * massif + 0.25 * peak)).clamp(0.32, 1.22);
                trunk_pts.push(pt);
                trunk_tan.push(tan);
                trunk_w.push(h);
            }
            let mut spur_plan = Vec::new();
            for i in 1..trunk_pts.len().saturating_sub(1) {
                let sr = roll.nth(20 + i as i32);
                // Keep low passes/cols free of spurs so opposing valleys bite across the saddle.
                if trunk_w[i] < 0.48 && sr.unit([0., 0.]) < 0.65 {
                    continue;
                }
                let both = trunk_w[i] > 0.90 && sr.unit([12., 0.]) < 0.55;
                trunk_w[i] = (trunk_w[i] + if both { 0.14 } else { 0.09 }).min(1.28);
                spur_plan.push((i, both));
            }
            let nodes = connect_polyline_nodes(
                &mut graph,
                &mut stations,
                Id::v5(place_id, b"cordillera-trunk"),
                &trunk_pts,
                &trunk_w,
                1.0,
            );
            for (i, both) in spur_plan {
                if i >= nodes.len().saturating_sub(1) {
                    continue;
                }
                let tan = trunk_tan[i.min(trunk_tan.len() - 1)];
                let base_ang = tan[1].atan2(tan[0]);
                let primary_side = if i % 2 == 0 { 1. } else { -1. };
                for (s_idx, side) in [primary_side, -primary_side].into_iter().enumerate() {
                    if s_idx == 1 && !both {
                        continue;
                    }
                    let sr = roll.nth(20 + (i * 3 + s_idx) as i32);
                    let len = hw * sr.between([1., 0.], [0.74, 1.08]);
                    let mut w = Walker {
                        point: nodes[i].position,
                        heading: base_ang + side * sr.between([2., 0.], [0.82, 1.18]),
                    };
                    let mut spur_pts = Vec::with_capacity(4);
                    let mut spur_headings = Vec::with_capacity(4);
                    for step in 0..4 {
                        w.advance(sr.signed([step as f64, 3.]) * 0.20, len * 0.25);
                        spur_pts.push(w.point);
                        spur_headings.push(w.heading);
                    }
                    let hw0 = trunk_w[i];
                    let spur_nodes = connect_spur_from_node(
                        &mut graph,
                        &mut stations,
                        nodes[i].clone(),
                        hw0 * 0.90,
                        Id::v5(place_id, format!("cord-spur-{i}-{s_idx}").as_bytes()),
                        &spur_pts,
                        &[hw0 * 0.72, hw0 * 0.54, hw0 * 0.34, 0.16],
                        0.58,
                    );
                    // 2nd-order dendritic forks from node 1 and node 2, plus 3rd-order ridgelet.
                    for &(node_idx, fork_flip, w_share) in &[(1usize, 1.0_f64, 0.70_f64), (2usize, -1.0_f64, 0.52_f64)] {
                        if spur_nodes.len() <= node_idx + 1 {
                            continue;
                        }
                        if node_idx == 2 && sr.unit([14., 0.]) > 0.75 {
                            continue;
                        }
                        let fork_root = spur_nodes[node_idx].clone();
                        let base_f = if sr.unit([4., node_idx as f64]) < 0.5 { 1. } else { -1. } * fork_flip;
                        let sub_heading = spur_headings[node_idx - 1]
                            + base_f * sr.between([5., node_idx as f64], [0.54, 0.86]);
                        let sub_len = len * sr.between([6., node_idx as f64], [0.34, 0.50]);
                        let mut sw = Walker {
                            point: fork_root.position,
                            heading: sub_heading,
                        };
                        let mut sub_pts = Vec::with_capacity(2);
                        for step in 0..2 {
                            sw.advance(sr.signed([step as f64, 7. + node_idx as f64]) * 0.18, sub_len * 0.5);
                            sub_pts.push(sw.point);
                        }
                        let sub_nodes = connect_spur_from_node(
                            &mut graph,
                            &mut stations,
                            fork_root,
                            hw0 * w_share,
                            Id::v5(place_id, format!("cord-sub-{i}-{s_idx}-{node_idx}").as_bytes()),
                            &sub_pts,
                            &[hw0 * w_share * 0.62, 0.15],
                            0.36,
                        );
                        if node_idx == 1 && sub_nodes.len() >= 2 && sr.unit([18., 0.]) < 0.68 {
                            let twig_root = sub_nodes[1].clone();
                            let twig_ang = sw.heading - base_f * sr.between([19., 0.], [0.52, 0.80]);
                            let twig_len = sub_len * 0.52;
                            let twig_tip = [
                                twig_root.position[0] + twig_len * twig_ang.cos(),
                                twig_root.position[1] + twig_len * twig_ang.sin(),
                            ];
                            connect_spur_from_node(
                                &mut graph,
                                &mut stations,
                                twig_root,
                                hw0 * w_share * 0.58,
                                Id::v5(place_id, format!("cord-twig-{i}-{s_idx}").as_bytes()),
                                &[twig_tip],
                                &[0.13],
                                0.24,
                            );
                        }
                    }
                }
            }
        }
        MountainForm::FaultBlockFront => {
            let scarp_side = if d.tilt >= 0. { 1. } else { -1. };
            let n = 10usize;
            let mut crest_pts = Vec::with_capacity(n);
            let mut crest_tan = Vec::with_capacity(n);
            let mut crest_w = Vec::with_capacity(n);
            let relay_u = 0.52 + 0.08 * roll.signed([0., 0.]);
            for i in 0..n {
                let u = i as f64 / (n - 1) as f64;
                let (mut pt, tan) = sample_spine_point_and_tangent(active_spine, u, d.bearing_rad);
                let orth = [-tan[1], tan[0]];
                let step_over = if u > relay_u { 0.12 * hw * scarp_side } else { 0. };
                pt[0] += step_over * orth[0];
                pt[1] += step_over * orth[1];
                let h = ((0.70 + 0.30 * (PI * u).sin()) * (1. + 0.14 * crest_noise.signed(pt)))
                    .clamp(0.42, 1.10);
                crest_pts.push(pt);
                crest_tan.push(tan);
                crest_w.push(h);
            }
            let nodes = connect_polyline_nodes(
                &mut graph,
                &mut stations,
                Id::v5(place_id, b"fault-front-crest"),
                &crest_pts,
                &crest_w,
                1.0,
            );
            for i in 1..nodes.len().saturating_sub(1) {
                let sr = roll.nth(40 + i as i32);
                let tan = crest_tan[i.min(crest_tan.len() - 1)];
                let base_ang = tan[1].atan2(tan[0]);
                let dip_dir = base_ang - scarp_side * sr.between([0., 0.], [1.32, 1.56]);
                let dip_len = hw * sr.between([1., 0.], [0.68, 1.06]);
                let mut w = Walker {
                    point: nodes[i].position,
                    heading: dip_dir,
                };
                let mut dip_pts = Vec::with_capacity(3);
                for step in 0..3 {
                    w.advance(sr.signed([step as f64, 2.]) * 0.12, dip_len / 3.);
                    dip_pts.push(w.point);
                }
                let hw0 = crest_w[i];
                connect_spur_from_node(
                    &mut graph,
                    &mut stations,
                    nodes[i].clone(),
                    hw0 * 0.84,
                    Id::v5(place_id, format!("fault-dip-spur-{i}").as_bytes()),
                    &dip_pts,
                    &[hw0 * 0.56, hw0 * 0.34, 0.18],
                    0.52,
                );
                if i % 2 == 1 {
                    let facet_ang = base_ang + scarp_side * (PI * 0.5 + sr.signed([3., 0.]) * 0.12);
                    let facet_len = hw * sr.between([4., 0.], [0.16, 0.25]);
                    let stub = [
                        nodes[i].position[0] + facet_len * facet_ang.cos(),
                        nodes[i].position[1] + facet_len * facet_ang.sin(),
                    ];
                    connect_spur_from_node(
                        &mut graph,
                        &mut stations,
                        nodes[i].clone(),
                        hw0 * 0.72,
                        Id::v5(place_id, format!("fault-facet-{i}").as_bytes()),
                        &[stub],
                        &[0.22],
                        0.34,
                    );
                }
            }
        }
        MountainForm::FoldThrustBelt => {
            // 3 staggered, overlapping en-echelon plunging anticlinal fold splines with a water gap
            // (replacing single centerlines and replacing uniform parallel corduroy bars).
            let fold_specs: [([f64; 2], f64, bool); 3] = [
                ([0.03, 0.74], -0.46, false),
                ([0.14, 0.92], 0.03, hl > 1.25 * hw),
                ([0.26, 0.97], 0.48, false),
            ];
            for (f_idx, &(u_span, base_off, water_gap)) in fold_specs.iter().enumerate() {
                let fr = roll.nth(60 + f_idx as i32);
                let off_share = base_off + fr.signed([0., 0.]) * 0.08;
                let bow_amp = hw * fr.between([1., 0.], [0.10, 0.20]) * if f_idx % 2 == 0 { 1. } else { -1. };
                let sub_spans: Vec<[f64; 2]> = if water_gap {
                    let gap_mid = 0.5 * (u_span[0] + u_span[1]) + fr.signed([2., 0.]) * 0.06;
                    let half_gap = 0.055;
                    vec![[u_span[0], gap_mid - half_gap], [gap_mid + half_gap, u_span[1]]]
                } else {
                    vec![u_span]
                };
                for (part_idx, span) in sub_spans.into_iter().enumerate() {
                    let m = 7usize;
                    let mut pts = Vec::with_capacity(m);
                    let mut wts = Vec::with_capacity(m);
                    for k in 0..m {
                        let t = k as f64 / (m - 1) as f64;
                        let u = span[0] + (span[1] - span[0]) * t;
                        let (base_pt, tan) =
                            sample_spine_point_and_tangent(active_spine, u, d.bearing_rad);
                        let orth = [-tan[1], tan[0]];
                        let s_curve = bow_amp * (PI * (2. * t - 0.5)).sin();
                        let plunge_pinch = 0.72 + 0.28 * (PI * t).sin();
                        let across = off_share * hw * plunge_pinch + s_curve;
                        let pt = [base_pt[0] + across * orth[0], base_pt[1] + across * orth[1]];
                        let plunge_h = (0.20 + 0.78 * (PI * t).sin().powf(0.75))
                            * (1. + 0.16 * crest_noise.signed(pt));
                        pts.push(pt);
                        wts.push(plunge_h.clamp(0.18, 1.08));
                    }
                    connect_polyline_nodes(
                        &mut graph,
                        &mut stations,
                        Id::v5(place_id, format!("fold-anticline-{f_idx}-{part_idx}").as_bytes()),
                        &pts,
                        &wts,
                        0.72,
                    );
                }
            }
        }
        MountainForm::WornMassif => {
            if d.form.item().radial_dome || active_spine.len() < 2 || hl < 1.35 * hw {
                let root = Node {
                    id: Id::v5(place_id, b"dome-summit"),
                    position: center,
                };
                let base_a = d.bearing_rad + roll.signed([0., 0.]) * 0.4;
                for arm in 0..3 {
                    let ar = roll.nth(80 + arm);
                    let ang = base_a + (arm as f64) * (2. * PI / 3.) + ar.signed([1., 0.]) * 0.24;
                    let len = hw * ar.between([2., 0.], [0.52, 0.74]);
                    let mut w = Walker {
                        point: center,
                        heading: ang,
                    };
                    let mut arm_pts = Vec::with_capacity(3);
                    for step in 0..3 {
                        w.advance(ar.signed([step as f64, 3.]) * 0.18, len / 3.);
                        arm_pts.push(w.point);
                    }
                    connect_spur_from_node(
                        &mut graph,
                        &mut stations,
                        root.clone(),
                        0.88,
                        Id::v5(place_id, format!("dome-arm-{arm}").as_bytes()),
                        &arm_pts,
                        &[0.68, 0.46, 0.24],
                        0.75,
                    );
                }
            } else {
                let n = 7usize;
                let mut pts = Vec::with_capacity(n);
                let mut tan_v = Vec::with_capacity(n);
                let mut wts = Vec::with_capacity(n);
                for i in 0..n {
                    let u = i as f64 / (n - 1) as f64;
                    let (pt, tan) = sample_spine_point_and_tangent(active_spine, u, d.bearing_rad);
                    pts.push(pt);
                    tan_v.push(tan);
                    wts.push((0.56 + 0.34 * (PI * u).sin()).clamp(0.35, 0.96));
                }
                let nodes = connect_polyline_nodes(
                    &mut graph,
                    &mut stations,
                    Id::v5(place_id, b"massif-swell"),
                    &pts,
                    &wts,
                    1.0,
                );
                for i in [2usize, 4usize] {
                    if i < nodes.len().saturating_sub(1) {
                        let tan = tan_v[i];
                        let side = if i == 2 { 1. } else { -1. };
                        let ang = tan[1].atan2(tan[0]) + side * 1.25;
                        let lobe_len = hw * 0.44;
                        let p1 = [
                            nodes[i].position[0] + 0.5 * lobe_len * ang.cos(),
                            nodes[i].position[1] + 0.5 * lobe_len * ang.sin(),
                        ];
                        let p2 = [
                            nodes[i].position[0] + lobe_len * (ang + 0.15 * side).cos(),
                            nodes[i].position[1] + lobe_len * (ang + 0.15 * side).sin(),
                        ];
                        connect_spur_from_node(
                            &mut graph,
                            &mut stations,
                            nodes[i].clone(),
                            wts[i] * 0.80,
                            Id::v5(place_id, format!("massif-lobe-{i}").as_bytes()),
                            &[p1, p2],
                            &[wts[i] * 0.52, 0.24],
                            0.65,
                        );
                    }
                }
            }
        }
        MountainForm::SpreadingRidge => {
            // Axial ocean-ridge segments stepped orthogonally across transform-fault offsets.
            let n_segs = 3usize;
            let mut prev_end: Option<Node> = None;
            for s_idx in 0..n_segs {
                let sr = roll.nth(100 + s_idx as i32);
                let u0 = s_idx as f64 / n_segs as f64;
                let u1 = (s_idx + 1) as f64 / n_segs as f64;
                let sign = if s_idx % 2 == 0 { 1. } else { -1. };
                let offset = if s_idx == 1 {
                    sign * hw * sr.between([0., 0.], [0.22, 0.38])
                } else {
                    sign * hw * sr.between([0., 0.], [0.08, 0.22])
                };
                let mut seg_pts = Vec::with_capacity(4);
                let mut seg_w = Vec::with_capacity(4);
                for k in 0..4 {
                    let u = u0 + (u1 - u0) * (k as f64 / 3.);
                    let (base_pt, tan) =
                        sample_spine_point_and_tangent(active_spine, u, d.bearing_rad);
                    let orth = [-tan[1], tan[0]];
                    let candidate = [
                        base_pt[0] + offset * orth[0],
                        base_pt[1] + offset * orth[1],
                    ];
                    let chosen = if marine_ok(candidate)? {
                        candidate
                    } else if marine_ok(base_pt)? {
                        base_pt
                    } else {
                        continue;
                    };
                    seg_pts.push(chosen);
                    seg_w.push((0.72 + 0.22 * (PI * u).sin()).clamp(0.50, 1.02));
                }
                if seg_pts.len() >= 2 {
                    let nodes = connect_polyline_nodes(
                        &mut graph,
                        &mut stations,
                        Id::v5(place_id, format!("spreading-seg-{s_idx}").as_bytes()),
                        &seg_pts,
                        &seg_w,
                        0.90,
                    );
                    if let (Some(pe), Some(first)) = (prev_end.take(), nodes.first().cloned()) {
                        let mid = [
                            0.5 * (pe.position[0] + first.position[0]),
                            0.5 * (pe.position[1] + first.position[1]),
                        ];
                        if marine_ok(mid)? {
                            let eid = Id::v5(pe.id, &first.id.to_bytes());
                            graph.connect(pe, first, 0.30);
                            stations.insert(eid, [0.24, 0.24]);
                        }
                    }
                    prev_end = nodes.last().cloned();
                }
            }
        }
        MountainForm::SubductionTrench => {
            // Smooth sweeping arcuate deep-ocean trench spline strictly in ocean water.
            let n = 11usize;
            let arc_bow = hw * roll.between([0., 0.], [0.12, 0.26])
                * if roll.unit([1., 0.]) < 0.5 { 1. } else { -1. };
            let mut pts = Vec::with_capacity(n);
            let mut wts = Vec::with_capacity(n);
            for i in 0..n {
                let u = i as f64 / (n - 1) as f64;
                let (base_pt, tan) = sample_spine_point_and_tangent(active_spine, u, d.bearing_rad);
                let orth = [-tan[1], tan[0]];
                let bow = arc_bow * (PI * u).sin();
                let candidate = [base_pt[0] + bow * orth[0], base_pt[1] + bow * orth[1]];
                let chosen = if marine_ok(candidate)? {
                    candidate
                } else if marine_ok(base_pt)? {
                    base_pt
                } else {
                    continue;
                };
                pts.push(chosen);
                wts.push((0.62 + 0.42 * (PI * u).sin()).clamp(0.45, 1.08));
            }
            if pts.len() >= 2 {
                connect_polyline_nodes(
                    &mut graph,
                    &mut stations,
                    Id::v5(place_id, b"subduction-trench-arc"),
                    &pts,
                    &wts,
                    1.0,
                );
            }
        }
    }

    Ok((graph, stations))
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

/// Split a tectonic belt axis into strictly submarine sub-runs where `coasts.distance(p) < -clear_m`,
/// guaranteeing trenches and mid-ocean ridges never cross dry land.
pub(super) fn clip_axis_to_ocean(
    axis: &[Point],
    coasts: Option<&CoastIndex>,
    clear_m: f64,
    sample_step_m: f64,
) -> Result<Vec<Vec<Point>>, String> {
    let Some(coasts) = coasts else {
        return Ok(if axis.len() >= 2 {
            vec![axis.to_vec()]
        } else {
            vec![]
        });
    };
    let step_m = sample_step_m.max(500.);
    let mut runs: Vec<Vec<Point>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    for w in axis.windows(2) {
        let (a, b) = (w[0], w[1]);
        let seg_len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = ((seg_len / step_m).ceil() as usize).clamp(1, 256);
        for k in 0..=n {
            if k == 0 && !current.is_empty() {
                continue;
            }
            let t = k as f64 / n as f64;
            let pt = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
            if coasts.distance(pt)? < -clear_m {
                current.push(pt);
            } else if current.len() >= 2 {
                runs.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    if current.len() >= 2 {
        runs.push(current);
    }
    Ok(runs)
}

fn slice_polyline_around(points: &[Point], center: Point, half_len_m: f64) -> Vec<Point> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let line = Geometry::LineString {
        coordinates: points.iter().copied().map(Position::XY).collect(),
    };
    let total: f64 = points
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    if total <= 1. {
        return points.to_vec();
    }
    let Some((_, frac, _)) = project_onto_line(&line, center) else {
        return points.to_vec();
    };
    let df = (half_len_m / total).min(0.5);
    let lo = (frac - df).max(0.);
    let hi = (frac + df).min(1.);
    if hi <= lo + 1e-4 {
        return points.to_vec();
    }
    let samples = 9usize;
    let mut out = Vec::with_capacity(samples);
    for i in 0..samples {
        let f = lo + (hi - lo) * (i as f64 / (samples - 1) as f64);
        if let Some((pt, _)) = sample_line_fraction(&line, f) {
            out.push(pt);
        }
    }
    out
}

struct Orogens<'a> {
    kernel: &'a dyn SpatialKernel,
    structure: &'a Structure,
    lithology: Lithology<'a>,
    world: WorldFrame,
    coasts: Option<&'a CoastIndex>,
    boundary: Option<&'a Boundary>,
    scale: ScaleContext,
    seed: u64,
    prominence: f64,
    raw_prominence_m: f64,
    width_control: f64,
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
        let mut push_axis = |id: Id,
                             points: Vec<Point>,
                             half_width_m: f64,
                             favour: f64,
                             compression: f64,
                             extension: f64,
                             marine_kind: Option<OrogenForm>| {
            if points.len() < 2 {
                return;
            }
            let line = Geometry::LineString {
                coordinates: points.iter().copied().map(Position::XY).collect(),
            };
            let length_m: f64 = points
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            if length_m > 0. {
                axes.push(StructuralAxis {
                    id,
                    bounds: geometry_bounds(&line),
                    line,
                    points,
                    length_m,
                    half_width_m,
                    favour,
                    compression,
                    extension,
                    marine_kind,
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
                push_axis(edge.id, vec![a, b], p.length * 0.12, favour, comp, ext, None);
            }
        }
        for belt in &ctx.structure.belts {
            match belt.kind {
                BeltKind::VolcanicArc => {
                    for (i, path) in trace_paths(&belt.geometry()).into_iter().enumerate() {
                        push_axis(
                            Id::v5(belt.id, &(i as u64).to_le_bytes()),
                            path.into_iter().map(xy).collect(),
                            belt.width * 0.5,
                            1.15,
                            0.85,
                            0.15,
                            None,
                        );
                    }
                }
                BeltKind::ContinentalRift => {
                    for (i, path) in trace_paths(&belt.geometry()).into_iter().enumerate() {
                        push_axis(
                            Id::v5(belt.id, &(i as u64).to_le_bytes()),
                            path.into_iter().map(xy).collect(),
                            belt.width * 0.5,
                            1.0,
                            0.0,
                            0.92,
                            None,
                        );
                    }
                }
                BeltKind::SpreadingRidge | BeltKind::Trench => {
                    let marine_form = if belt.kind == BeltKind::SpreadingRidge {
                        OrogenForm::SpreadingRidge
                    } else {
                        OrogenForm::SubductionTrench
                    };
                    let half_w =
                        (belt.width * (0.48 + ctx.controls.width * 0.95)).max(ctx.scale.finest_m * 3.);
                    // Require ocean clearance of at least 35% of belt half-width so trenches and
                    // mid-ocean ridges stay cleanly in ocean basins and never cut dry land.
                    let ocean_clear = (half_w * 0.35).max(ctx.scale.finest_m * 2.);
                    let runs = clip_axis_to_ocean(
                        &belt.axis,
                        ctx.coasts,
                        ocean_clear,
                        (half_w * 0.25).max(ctx.scale.finest_m * 2.),
                    )?;
                    for (i, run) in runs.into_iter().enumerate() {
                        let run_len: f64 = run
                            .windows(2)
                            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                            .sum();
                        if run_len < half_w * 1.1 {
                            continue;
                        }
                        let (comp, ext) = if marine_form == OrogenForm::SubductionTrench {
                            (1.0, 0.0)
                        } else {
                            (0.0, 1.0)
                        };
                        push_axis(
                            Id::v5(belt.id, &(i as u64).to_le_bytes()),
                            run,
                            half_w,
                            1.5,
                            comp,
                            ext,
                            Some(marine_form),
                        );
                    }
                }
                _ => {}
            }
        }
        Ok(Self {
            kernel: ctx.kernel,
            structure: ctx.structure,
            lithology,
            world: ctx.world,
            coasts: ctx.coasts,
            boundary: ctx.boundary,
            scale: ctx.scale,
            seed: ctx.seed,
            prominence: (ctx.controls.prominence / usual.prominence).max(0.).sqrt(),
            raw_prominence_m: ctx.controls.prominence,
            width_control: ctx.controls.width,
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

    fn open_ground_for(&self, p: Point, clear_m: f64, marine: bool) -> Result<bool, String> {
        if let Some(edge) = self.boundary {
            if edge.inside_distance(p)? <= clear_m {
                return Ok(false);
            }
        } else if self.has_parent && edge_distance(self.scale.frame, p) <= clear_m {
            return Ok(false);
        }
        if let Some(coasts) = self.coasts {
            let d = coasts.distance(p)?;
            if marine {
                if d >= -clear_m {
                    return Ok(false);
                }
            } else if d <= clear_m {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Estimate ambient sea-level coldest-month temperature (°C) from world latitude when
    /// geography is available, so high-latitude and high-relief mountains favour `AlpineGlaciated`.
    fn sea_level_cold_c(&self, p: Point) -> Option<f64> {
        let wb = self.world.bounds;
        let h = (wb.3 - wb.1).abs();
        if h < 500_000. {
            return None;
        }
        let lat_frac = ((p[1] - 0.5 * (wb.1 + wb.3)).abs() / (0.5 * h)).clamp(0., 1.);
        Some(24. - 48. * lat_frac * lat_frac)
    }

    fn draw_profile(
        &self,
        id: Id,
        form: OrogenForm,
        p: Point,
        height_m: f64,
        setting: &OrogenSetting,
    ) -> MountainForm {
        let belt = match form {
            OrogenForm::SpreadingRidge => MountainBelt::SpreadingRidge,
            OrogenForm::SubductionTrench => MountainBelt::SubductionTrench,
            _ => MountainBelt::TerrestrialRange,
        };
        let ground = MountainGround {
            belt,
            relief_m: height_m,
            compression: setting.compression,
            extension: setting.extension,
            bedding: setting.bedding,
            cold_c: self.sea_level_cold_c(p),
        };
        draw_weighed(&MOUNTAIN_FORMS, self.seed, "orogen.mountain.form", id, &ground)
            .map_or_else(|| default_profile_for(form), |f| f.entry.key)
    }

    fn setting_at(
        &self,
        p: Point,
        ground_km2: f64,
        marine_hint: Option<OrogenForm>,
    ) -> Result<OrogenSetting, String> {
        if let Some(mf) = marine_hint {
            return Ok(OrogenSetting {
                compression: if mf == OrogenForm::SubductionTrench {
                    1.0
                } else {
                    0.0
                },
                extension: if mf == OrogenForm::SpreadingRidge {
                    1.0
                } else {
                    0.0
                },
                bedding: 0.1,
                great: 0.92,
                spreading: if mf == OrogenForm::SpreadingRidge {
                    1.0
                } else {
                    0.0
                },
                subduction: if mf == OrogenForm::SubductionTrench {
                    1.0
                } else {
                    0.0
                },
            });
        }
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
            if axis.marine_kind.is_some() || !intersects(axis.bounds, window) {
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
            spreading: 0.,
            subduction: 0.,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Occurrence builder combines catalogue facts, feature identity, site/anchor, dimensions, strike/bedding, tectonic setting, and optional pre-sliced marine spine"
    )]
    fn build_occurrence(
        &self,
        facts: &OrogenFormFacts,
        id: Id,
        (at, anchor): (Point, CarrierAnchor),
        (half_len_m, half_wid_m, height_m): (f64, f64, f64),
        (bearing_rad, bedding): (f64, f64),
        setting: &OrogenSetting,
        preset_spine: Option<Vec<Point>>,
    ) -> Occurrence<OrogenDomain> {
        let roll = Chance::for_seed(self.seed, "orogen.occurrence").about(&id.to_bytes());
        let profile = self.draw_profile(id, facts.entry.key, at, height_m, setting);
        let sign = if roll.unit([4., 0.]) < 0.5 { 1. } else { -1. };
        let tilt = if facts.block_tilted {
            sign * mix(0.48, 0.86, self.asymmetry)
        } else {
            sign * 0.16 * self.asymmetry
        };
        let spine = if let Some(sp) = preset_spine {
            sp
        } else if facts.radial_dome {
            vec![at]
        } else {
            trace_spine(at, half_len_m, half_wid_m, bearing_rad, profile, tilt, roll)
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
        let geom = if facts.radial_dome {
            Geometry::Point {
                coordinates: Position::XY(at),
            }
        } else {
            spine_geometry(&spine, at)
        };
        let domain = OrogenDomain {
            form: facts.entry.key,
            profile,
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
        let body_geom = match &f.framework {
            Some(Framework::Orogen { outline, .. }) => outline.clone(),
            _ => f.geometry(),
        };
        let roles = RoleSet::default()
            .with_locus(f.center, 0.)
            .with_body(Body::new(body_geom, domain.half_width_m));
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

        // Submarine spreading-ridge and subduction-trench distributions strictly over ocean water.
        for axis in &self.axes {
            let Some(marine_form) = axis.marine_kind else {
                continue;
            };
            let padded = Bounds(
                axis.bounds.0 - axis.half_width_m,
                axis.bounds.1 - axis.half_width_m,
                axis.bounds.2 + axis.half_width_m,
                axis.bounds.3 + axis.half_width_m,
            );
            if !intersects(padded, scale.frame) {
                continue;
            }
            let Some(support) = self
                .kernel
                .buffer(&axis.line, axis.half_width_m)?
                .and_then(polygon)
            else {
                continue;
            };
            let area_km2 = (2. * axis.half_width_m * axis.length_m) / 1e6;
            if area_km2 <= 0. {
                continue;
            }
            let (first, last) = (axis.points[0], *axis.points.last().unwrap());
            let bearing = (last[1] - first[1]).atan2(last[0] - first[0]);
            let spacing_m = (axis.half_width_m * 1.6).max(MIN_OROGEN_SPACING_M);
            out.push(DistributionSpec {
                id: Id::v5(axis.id, b"marine-orogen-belt"),
                kind: MARINE_OROGEN_BELT.into(),
                distribution: Distribution::new(support, area_km2 * 1.35, spacing_m)
                    .with_uncertainty(axis.half_width_m * 1.4)
                    .with_character(0.74, 0.35),
                anchor: CarrierAnchor::Free,
                domain: OrogenDomain::marine_belt(
                    marine_form,
                    bearing,
                    axis.half_width_m,
                    axis.points.clone(),
                ),
            });
        }
        Ok(out)
    }

    fn radii(&self, distribution: &Subject<OrogenDomain>, magnitude: f64) -> Radii {
        if distribution.domain.form.item().marine && distribution.domain.half_width_m > 0. {
            return Radii::of_extent(2. * distribution.domain.half_width_m);
        }
        let (_, hw) = half_axes_of(magnitude, 4.0);
        Radii::of_extent(2. * hw)
    }

    fn sites(&self, search: &Search<'_, OrogenDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let host = search.established.or(search.distribution);
        let marine_target = host.and_then(|s| {
            s.domain
                .form
                .item()
                .marine
                .then_some(s.domain.form)
        });
        let window = Bounds(
            at[0] - within_m,
            at[1] - within_m,
            at[0] + within_m,
            at[1] + within_m,
        );
        let clear_m = if marine_target.is_some() {
            (host.map_or(0., |s| s.domain.half_width_m) * 0.25).max(self.scale.finest_m * 2.0)
        } else {
            self.scale.finest_m * 2.0
        };
        let step_m = clear_m.max(within_m / SEARCH_SAMPLES);
        let mut sites = Vec::new();
        for axis in &self.axes {
            if axis.marine_kind != marine_target || !intersects(axis.bounds, window) {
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
                    || !self.open_ground_for(pt, clear_m, marine_target.is_some())?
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
        if marine_target.is_none() && self.open_ground_for(at, clear_m, false)? {
            let strike = host.map_or(0., |s| s.domain.bearing_rad);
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
        distribution: &Subject<OrogenDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<OrogenDomain>, String> {
        let marine_hint = distribution
            .domain
            .form
            .item()
            .marine
            .then_some(distribution.domain.form);
        if let Some(marine_form) = marine_hint {
            let facts = marine_form.item();
            let setting = self.setting_at(site.point, magnitude, Some(marine_form))?;
            let half_wid_m = distribution
                .domain
                .half_width_m
                .max(half_axes_of(magnitude, facts.elongation).1);
            let total_axis_m: f64 = distribution
                .domain
                .spine
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            let half_len_m = ((magnitude * 1e6) / (2. * half_wid_m).max(1.))
                .max(half_wid_m * 1.8)
                .min((0.5 * total_axis_m).max(half_wid_m * 1.8));
            let sliced = slice_polyline_around(&distribution.domain.spine, site.point, half_len_m);
            let factor = if marine_form == OrogenForm::SubductionTrench {
                1.65
            } else {
                1.12
            };
            let height_m = self.raw_prominence_m * factor;
            return Ok(self.build_occurrence(
                facts,
                id,
                (site.point, CarrierAnchor::Free),
                (half_len_m, half_wid_m, height_m),
                (site.bearing_rad, 0.1),
                &setting,
                (sliced.len() >= 2).then_some(sliced),
            ));
        }

        let setting = self.setting_at(site.point, magnitude, None)?;
        let facts = draw_weighed(&OROGEN_FORMS, self.seed, "orogen.form", id, &setting)
            .unwrap_or(OrogenForm::FoothillSpur.item());
        let (half_len_m, half_wid_m) = half_axes_of(magnitude, facts.elongation);
        let height_m =
            generative::physical_relief(half_wid_m, facts.wall_steepness, self.prominence)
                * facts.relief;
        let corridor_spine = (!facts.radial_dome).then(|| {
            self.axes
                .iter()
                .filter(|a| a.marine_kind.is_none() && a.length_m >= half_len_m * 0.9)
                .filter_map(|a| {
                    let (_, _, off_m) = project_onto_line(&a.line, site.point)?;
                    (off_m <= half_wid_m * 1.8).then_some((off_m, a))
                })
                .min_by(|(da, _), (db, _)| da.total_cmp(db))
                .map(|(_, a)| slice_polyline_around(&a.points, site.point, half_len_m))
                .filter(|pts| pts.len() >= 2)
        }).flatten();
        Ok(self.build_occurrence(
            facts,
            id,
            (site.point, CarrierAnchor::Free),
            (half_len_m, half_wid_m, height_m),
            (site.bearing_rad, setting.bedding),
            &setting,
            corridor_spine,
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
        let clear_m = if facts.marine {
            (d.half_width_m * 0.22).min(self.scale.span_m * 0.08)
        } else {
            (d.half_width_m * 0.85).min(self.scale.span_m * 0.12)
        };
        if !self.open_ground_for(center, clear_m, facts.marine)? {
            return Ok(Articulation::default());
        }

        // For submarine belts, re-verify the spine stays strictly in ocean water.
        let active_spine = if facts.marine && d.spine.len() >= 2 {
            let runs = clip_axis_to_ocean(
                &d.spine,
                self.coasts,
                clear_m * 0.75,
                (d.half_width_m * 0.25).max(self.scale.finest_m * 2.),
            )?;
            let Some(best) = runs.into_iter().max_by_key(|r| r.len()) else {
                return Ok(Articulation::default());
            };
            best
        } else {
            d.spine.clone()
        };

        let finest_m = self.scale.finest_m.max(d.half_width_m / 48.).max(6.);
        let step_m = (finest_m * 0.5).max(6.);
        let base_ring = if facts.radial_dome || active_spine.len() < 2 {
            oval(
                center,
                (d.half_length_m, d.half_width_m),
                d.bearing_rad,
                step_m,
            )
        } else {
            corridor_ring(self.kernel, &active_spine, d.half_width_m, step_m)?.unwrap_or_else(
                || {
                    oval(
                        center,
                        (d.half_length_m, d.half_width_m),
                        d.bearing_rad,
                        step_m,
                    )
                },
            )
        };
        let coarsest_m = d.half_width_m * 0.85;
        let character = d.profile.item().character(1.);
        let outline = shape_closed_ring(
            &base_ring,
            &character,
            self.seed,
            subject.place_id,
            d.bearing_rad,
            (finest_m, coarsest_m),
            "orogen.mountain",
        );
        let bounds = self.kernel.bounds(&outline)?;
        let body = Some(Body::new(outline.clone(), d.half_width_m));

        let (ridges, stations) = build_mountain_ridge_splines(
            subject.place_id,
            self.seed,
            center,
            &active_spine,
            d,
            |pt| self.open_ground_for(pt, 0., true),
        )?;
        if facts.marine && ridges.edges.is_empty() {
            return Ok(Articulation::default());
        }

        let form = Form {
            framework: Some(Framework::Orogen {
                outline: outline.clone(),
                bounds,
                form: d.profile,
                coarsest_m,
                tilt: d.tilt,
                stations,
            }),
            id: subject.place_id,
            kind: d.shape,
            center,
            bearing: d.bearing_rad,
            length: d.half_length_m,
            width: d.half_width_m * (0.75 + 0.75 * self.width_control),
            asymmetry: d.asymmetry,
            height: d.height_m,
            ridges,
            pinned: subject.authority.locks_position(),
        };
        if facts.radial_dome || form.ridges.edges.is_empty() {
            subject.geometry = outline;
        } else {
            subject.geometry = form.ridges.geometry();
        }
        subject.domain.spine = active_spine;
        Ok(Articulation {
            body,
            ground: vec![Arc::new(form)],
        })
    }

    fn decompose(
        &self,
        whole: &Subject<OrogenDomain>,
    ) -> Result<Vec<Occurrence<OrogenDomain>>, String> {
        let already_part = whole
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        let facts = whole.domain.form.item();
        if already_part || !facts.decomposes_spurs || whole.domain.spine.len() < 2 {
            return Ok(Vec::new());
        }
        let roll = Chance::for_seed(self.seed, "orogen.spurs").about(&whole.place_id.to_bytes());
        let hw = whole.domain.half_width_m;

        // Submarine spreading ridges decompose into en-echelon transform-offset abyssal ridge spurs.
        if facts.marine {
            let mut parts = Vec::new();
            let ridge_facts = OrogenForm::SpreadingRidge.item();
            let setting = self.setting_at(
                whole.locus_point(),
                100.,
                Some(OrogenForm::SpreadingRidge),
            )?;
            for (idx, w) in whole.domain.spine.windows(2).enumerate() {
                let sr = roll.nth(idx as i32);
                if sr.unit([0., 0.]) > 0.55 {
                    continue;
                }
                let mid = [0.5 * (w[0][0] + w[1][0]), 0.5 * (w[0][1] + w[1][1])];
                let along = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]);
                let side = if idx % 2 == 0 { 1. } else { -1. };
                let orth = along + side * PI * 0.5;
                let offset_m = hw * sr.between([1., 0.], [0.35, 0.72]);
                let at = [mid[0] + offset_m * orth.cos(), mid[1] + offset_m * orth.sin()];
                let seg_hw = hw * sr.between([2., 0.], [0.22, 0.34]);
                if !self.open_ground_for(at, seg_hw * 0.6, true)? {
                    continue;
                }
                let seg_hl = seg_hw * sr.between([3., 0.], [1.8, 2.8]);
                let mut occ = self.build_occurrence(
                    ridge_facts,
                    Id::v5(whole.place_id, &(idx as u64).to_le_bytes()),
                    (
                        at,
                        CarrierAnchor::OnBody {
                            host_id: whole.place_id,
                            zone: BodyZone::Flank,
                            azimuth_rad: orth,
                            radial_share: offset_m / hw.max(1.),
                        },
                    ),
                    (seg_hl, seg_hw, whole.domain.height_m * 0.52),
                    (along, 0.1),
                    &setting,
                    None,
                );
                occ.salience = Salience::Subordinate;
                parts.push(occ);
            }
            return Ok(parts);
        }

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
        let spacing_m = (0.72 * hw).max(80.);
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
                min_score: 0.38,
            },
            &|pt, _| {
                let clear = SPUR_WIDTH_SHARES[1] * hw;
                if !self.open_ground_for(pt, clear, false)? {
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
            let setting = self.setting_at(site.point, PI * spur_hl * spur_hw / 1e6, None)?;
            let mut occ = self.build_occurrence(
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
                &setting,
                None,
            );
            occ.salience = Salience::Subordinate;
            parts.push(occ);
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
    use crate::{
        continents::{Continents, LandOrigin, Landmass},
        spatial::Node,
        structure::{Province, TectonicBelt},
    };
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
    fn deformed_provinces_localize_shaped_ranges_and_decompose_flanking_spurs() {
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
        assert!(!parent_ranges.is_empty(), "expected localized mountain ranges");
        assert!(
            parent
                .forms
                .iter()
                .all(|f| matches!(f.framework, Some(Framework::Orogen { .. }))),
            "every articulated range carries a MOUNTAIN_FORMS-shaped Framework::Orogen footprint"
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
            assert!(child.orogen_subject(range.place_id).is_some());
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
        assert!(!spurs.is_empty());
    }

    #[test]
    fn submarine_trenches_and_spreading_ridges_clip_away_from_dry_land() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 600_000., 400_000.);
        // Continent occupies the left half [0..260 km]; ocean occupies [260..600 km].
        let continent = Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("mainland"),
                origin: LandOrigin::Continental,
                geometry: atlas_map::regions::rectangle(Bounds(0., 0., 260_000., 400_000.)),
                pinned: false,
                reaches: vec![],
            })],
            islands: SubjectSet::default(),
        };
        let coasts = continent.index(&k).unwrap();
        // Trench axis runs straight from x = 80 km (deep inside dry land!) to x = 560 km (open ocean).
        let belt = TectonicBelt {
            id: Id::from_name("cross-coast-trench"),
            system: Id::from_name("sys"),
            kind: BeltKind::Trench,
            axis: vec![[80_000., 200_000.], [560_000., 200_000.]],
            width: 60_000.,
        };
        let structure = Structure {
            provinces: vec![],
            belts: vec![Arc::new(belt)],
        };
        let mut forms = Landforms::default();
        forms
            .resolve_orogens(OrogenContext {
                kernel: &k,
                structure: &structure,
                world: WorldFrame {
                    bounds: frame,
                    geography: None,
                },
                coasts: Some(&coasts),
                boundary: None,
                parent: None,
                scale: map_of(frame, 4_000.),
                seed: 19,
                controls: FormControls::default(),
                has_parent: false,
            })
            .unwrap();
        let trenches: Vec<_> = forms
            .forms
            .iter()
            .filter(|f| f.kind == Shape::Trench)
            .collect();
        assert!(!trenches.is_empty(), "expected marine trench segment in ocean");
        for t in trenches {
            for &pt in t.ridges.nodes.values() {
                let d = coasts.distance(pt).unwrap();
                assert!(
                    d < 0.,
                    "trench spine point {pt:?} crossed onto dry land (coast distance {d:.0} m)"
                );
            }
        }
    }

    #[test]
    fn mountain_forms_build_distinct_ridge_spline_topologies() {
        let spine = vec![
            [-36_000., 0.],
            [-18_000., 2_400.],
            [0., -1_800.],
            [18_000., 2_100.],
            [36_000., 0.],
        ];
        let build = |profile: MountainForm| {
            let mut d = OrogenDomain::belt(0.);
            d.profile = profile;
            d.half_length_m = 36_000.;
            d.half_width_m = 14_000.;
            d.tilt = 0.65;
            d.spine = spine.clone();
            build_mountain_ridge_splines(
                Id::from_name("spline-test"),
                91,
                [0., 0.],
                &spine,
                &d,
                |_| Ok(true),
            )
            .unwrap()
            .0
        };
        let junctions = |g: &Graph<f64>| {
            g.nodes
                .keys()
                .filter(|&&nid| g.incident(nid).count() >= 3)
                .count()
        };

        let alpine = build(MountainForm::AlpineGlaciated);
        let cordillera = build(MountainForm::CordilleranDissected);
        let fault = build(MountainForm::FaultBlockFront);
        let fold = build(MountainForm::FoldThrustBelt);
        let trench = build(MountainForm::SubductionTrench);

        assert!(
            junctions(&alpine) >= 5 && junctions(&cordillera) >= 8,
            "alpine ({}) and dendritic cordillera ({}) must build branching ridge trees",
            junctions(&alpine),
            junctions(&cordillera)
        );
        assert_eq!(
            junctions(&fold),
            0,
            "fold-thrust belt builds staggered plunging anticlinal arcs rather than dendritic branches"
        );
        assert!(
            fold.edges.len() >= 15 && trench.edges.len() <= 12 && junctions(&trench) == 0,
            "fold belt has multi-fold edges ({}) while subduction trench is one smooth arc ({})",
            fold.edges.len(),
            trench.edges.len()
        );
        assert!(junctions(&fault) >= 4);
    }
}
