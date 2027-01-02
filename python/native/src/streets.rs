//! Batched planar turtle street-network grower kernel.
//!
//! Python owns style selection, tensor field assembly, seed selection, and tier catalogues;
//! Rust owns the batched O(1)-indexed planar street growth, atomic edge splitting, curved
//! corridor tracing, terrain/water/collar validation, and deep-block back-lane subdivision.

use crate::science::{dimensions, optional_vector, records, vector};
use atlas_chance::chance::{Chance, Noise};
use pyo3::{
    buffer::PyBuffer,
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyTuple},
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const FLAG_FIXED: i32 = 1 << 0;
const FLAG_STAIRS: i32 = 1 << 1;
const FLAG_BRIDGE: i32 = 1 << 2;
const FLAG_FORD: i32 = 1 << 3;
const FLAG_NEEDS_GRADING: i32 = 1 << 4;
const FLAG_BACK_LANE: i32 = 1 << 5;
const FLAG_IN_COLLAR: i32 = 1 << 6;
const STRUCTURAL_FLAGS: i32 = FLAG_FIXED | FLAG_BACK_LANE;

const MASK_BLOCKED: u8 = 0;
const MASK_DRY: u8 = 1;
const MASK_WATER_BRIDGEABLE: u8 = 2;
const MASK_WATER_FORDABLE: u8 = 3;
const MASK_COLLAR_DRY: u8 = 4;

const TIER_COUNT: usize = 5;
const TIER_STREET: u8 = 1;
const TIER_LANE: u8 = 2;
const TIER_ALLEY: u8 = 3;

const MIN_ANGLE_RAD: f64 = 28.0 * PI / 180.0;
const MAX_STAIRS_LEN_M: f64 = 68.0;
const GRADE_CREST_TRIGGER_M: f64 = 0.45;
const ENDPOINT_EPS: f64 = 1e-4;
const INTERSECT_EPS: f64 = 1e-9;
const QUERY_PAD_EPS: f64 = 1e-6;
const VERTEX_DEDUP_EPS: f64 = 1e-6;
const BACK_LANE_INTENSITY_MIN: f64 = 0.48;
const MAX_CELL_COORD: f64 = 1_000_000_000.0;

type Point = [f64; 2];
type CellKey = (i32, i32);
type SegRef = (usize, usize);
type SplitTarget = (usize, usize, Point);

struct ResolvedCrossing {
    split_target: Option<SplitTarget>,
    target_node: Option<usize>,
    target_pt: Point,
    path: Vec<Point>,
}

struct PackedNetwork {
    nodes_xy: Vec<Point>,
    edges_topology: Vec<[i32; 5]>,
    polyline_offsets: Vec<i32>,
    polyline_xy: Vec<Point>,
    edge_metrics: Vec<[f64; 4]>,
}

struct AdvanceAttempt {
    tip: GrowTip,
    p: Point,
    heading: f64,
    step_m: f64,
    loc_int: f64,
    cramped_mode: bool,
}

type GrowOutput<'py> = (
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
);

#[derive(Clone, Copy)]
struct GrowParams {
    block_span_m: f64,
    cross_span_m: f64,
    cramped_min_m: f64,
    effective_order: f64,
    loop_share: f64,
    dead_end_share: f64,
    stagger_share: f64,
    branch_jitter_rad: f64,
    meander_mult: f64,
    stairs_grade: f64,
    max_stairs_grade: f64,
    max_grade_cut_m: f64,
    bridge_max_span_m: f64,
    ford_max_width_m: f64,
    alley_cut_depth_m: f64,
    collar_reach_m: f64,
    max_links: usize,
    max_depth: usize,
}

impl GrowParams {
    fn from_py_tuple(t: &Bound<'_, PyTuple>) -> PyResult<Self> {
        if t.len() != 18 {
            return Err(PyValueError::new_err("Expected params tuple of length 18"));
        }
        let f = |i: usize| -> PyResult<f64> { t.get_item(i)?.extract() };
        let u = |i: usize| -> PyResult<usize> { t.get_item(i)?.extract() };
        let p = Self {
            block_span_m: f(0)?,
            cross_span_m: f(1)?,
            cramped_min_m: f(2)?,
            effective_order: f(3)?,
            loop_share: f(4)?,
            dead_end_share: f(5)?,
            stagger_share: f(6)?,
            branch_jitter_rad: f(7)?,
            meander_mult: f(8)?,
            stairs_grade: f(9)?,
            max_stairs_grade: f(10)?,
            max_grade_cut_m: f(11)?,
            bridge_max_span_m: f(12)?,
            ford_max_width_m: f(13)?,
            alley_cut_depth_m: f(14)?,
            collar_reach_m: f(15)?,
            max_links: u(16)?,
            max_depth: u(17)?,
        };
        if !p.is_valid() {
            return Err(PyValueError::new_err("Invalid street grower parameters"));
        }
        Ok(p)
    }

    fn is_valid(&self) -> bool {
        let all = [
            self.block_span_m,
            self.cross_span_m,
            self.cramped_min_m,
            self.effective_order,
            self.loop_share,
            self.dead_end_share,
            self.stagger_share,
            self.branch_jitter_rad,
            self.meander_mult,
            self.stairs_grade,
            self.max_stairs_grade,
            self.max_grade_cut_m,
            self.bridge_max_span_m,
            self.ford_max_width_m,
            self.alley_cut_depth_m,
            self.collar_reach_m,
        ];
        if !all.iter().all(|v| v.is_finite()) {
            return false;
        }
        let shares = [
            self.effective_order,
            self.loop_share,
            self.dead_end_share,
            self.stagger_share,
        ];
        if !shares.iter().all(|s| (0.0..=1.0).contains(s)) {
            return false;
        }
        let positive = [self.block_span_m, self.cross_span_m, self.cramped_min_m];
        if !positive.iter().all(|&v| v > 0.0) {
            return false;
        }
        let nonneg = [
            self.branch_jitter_rad,
            self.meander_mult,
            self.stairs_grade,
            self.max_grade_cut_m,
            self.bridge_max_span_m,
            self.ford_max_width_m,
            self.alley_cut_depth_m,
            self.collar_reach_m,
        ];
        nonneg.iter().all(|&v| v >= 0.0) && self.max_stairs_grade >= self.stairs_grade
    }

    fn min_link_length(&self) -> f64 {
        (self.cramped_min_m * 0.45).max(1e-3)
    }

    fn end_snap_tol(&self) -> f64 {
        (self.cramped_min_m * 0.35).clamp(1e-3, 8.5)
    }
}

#[derive(Clone, Copy)]
struct TierRule {
    width_m: f64,
    max_grade: f64,
    curve_share: f64,
    bridge_eligible: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AxisRole {
    Major,
    Minor,
}

impl AxisRole {
    fn flip(self) -> Self {
        match self {
            Self::Major => Self::Minor,
            Self::Minor => Self::Major,
        }
    }
}

#[derive(Clone, Copy)]
struct GrowTip {
    node: usize,
    heading: f64,
    axis: AxisRole,
    tier: u8,
    depth: usize,
    stagger_side: f64,
    steps_since_branch: u8,
    collar_dist_m: f64,
    back_lane: bool,
}

struct FixedRoadInput {
    pts: Vec<Point>,
    tier: u8,
    width_m: f64,
    bridge_eligible: bool,
}

struct SeedInput {
    pt: Point,
    heading: f64,
    axis: AxisRole,
    tier: u8,
    stagger_side: f64,
}

/// Unclamped terrain, orientation tensor, intensity, drag, and walkability grid.
struct GridField {
    west: f64,
    south: f64,
    east: f64,
    north: f64,
    rows: usize,
    cols: usize,
    dx: f64,
    dy: f64,
    heights: Vec<f64>,
    major_angle: Vec<f64>,
    minor_angle: Vec<f64>,
    major_cos2: Vec<f64>,
    major_sin2: Vec<f64>,
    minor_cos2: Vec<f64>,
    minor_sin2: Vec<f64>,
    intensity: Vec<f64>,
    drag: Vec<f64>,
    allowed_mask: Vec<u8>,
}

impl GridField {
    #[expect(
        clippy::too_many_arguments,
        reason = "GridField bundles all caller-owned terrain, tensor, and mask rasters"
    )]
    fn new(
        bounds: [f64; 4],
        shape: [usize; 2],
        heights: Vec<f64>,
        major_angle: Vec<f64>,
        minor_angle: Vec<f64>,
        intensity: Vec<f64>,
        drag: Vec<f64>,
        allowed_mask: Vec<u8>,
    ) -> PyResult<Self> {
        let [west, south, east, north] = bounds;
        let [rows, cols] = shape;
        if !bounds.iter().all(|v| v.is_finite()) || east <= west || north <= south {
            return Err(PyValueError::new_err("Invalid grid bounds"));
        }
        dimensions(shape, heights.len())?;
        let n = heights.len();
        let lengths = [
            major_angle.len(),
            minor_angle.len(),
            intensity.len(),
            drag.len(),
            allowed_mask.len(),
        ];
        if !lengths.iter().all(|&len| len == n) {
            return Err(PyValueError::new_err("Grid field length mismatch"));
        }
        if allowed_mask.iter().any(|&m| m > MASK_COLLAR_DRY) {
            return Err(PyValueError::new_err(
                "allowed_mask values must be in 0..=4",
            ));
        }
        let dx = (east - west) / (cols - 1) as f64;
        let dy = (north - south) / (rows - 1) as f64;
        if !dx.is_finite() || !dy.is_finite() || dx <= 0.0 || dy <= 0.0 {
            return Err(PyValueError::new_err("Invalid grid spacing"));
        }
        let major_cos2 = major_angle.iter().map(|&a| (2.0 * a).cos()).collect();
        let major_sin2 = major_angle.iter().map(|&a| (2.0 * a).sin()).collect();
        let minor_cos2 = minor_angle.iter().map(|&a| (2.0 * a).cos()).collect();
        let minor_sin2 = minor_angle.iter().map(|&a| (2.0 * a).sin()).collect();
        Ok(Self {
            west,
            south,
            east,
            north,
            rows,
            cols,
            dx,
            dy,
            heights,
            major_angle,
            minor_angle,
            major_cos2,
            major_sin2,
            minor_cos2,
            minor_sin2,
            intensity,
            drag,
            allowed_mask,
        })
    }

    fn min_cell_m(&self) -> f64 {
        self.dx.min(self.dy)
    }

    fn sample_step_m(&self) -> f64 {
        (self.min_cell_m() * 0.5).clamp(1e-3, 5.0)
    }

    fn diagonal_m(&self) -> f64 {
        (self.east - self.west).hypot(self.north - self.south)
    }

    fn in_bounds(&self, p: Point) -> bool {
        p[0] >= self.west && p[0] <= self.east && p[1] >= self.south && p[1] <= self.north
    }

    fn bilinear_coords(&self, p: Point) -> (usize, usize, usize, usize, f64, f64, f64, f64) {
        let fx = ((p[0] - self.west) / self.dx).clamp(0.0, (self.cols - 1) as f64);
        let fy = ((p[1] - self.south) / self.dy).clamp(0.0, (self.rows - 1) as f64);
        let c0 = (fx.floor() as usize).min(self.cols - 2);
        let r0 = (fy.floor() as usize).min(self.rows - 2);
        let tx = fx - c0 as f64;
        let ty = fy - r0 as f64;
        let i00 = r0 * self.cols + c0;
        let i10 = i00 + 1;
        let i01 = i00 + self.cols;
        let i11 = i01 + 1;
        let w00 = (1.0 - tx) * (1.0 - ty);
        let w10 = tx * (1.0 - ty);
        let w01 = (1.0 - tx) * ty;
        let w11 = tx * ty;
        (i00, i10, i01, i11, w00, w10, w01, w11)
    }

    fn sample_bilinear(&self, field: &[f64], p: Point) -> f64 {
        let (i00, i10, i01, i11, w00, w10, w01, w11) = self.bilinear_coords(p);
        w00 * field[i00] + w10 * field[i10] + w01 * field[i01] + w11 * field[i11]
    }

    fn height_at(&self, p: Point) -> f64 {
        self.sample_bilinear(&self.heights, p)
    }

    fn intensity_at(&self, p: Point) -> f64 {
        self.sample_bilinear(&self.intensity, p).clamp(0.0, 1.0)
    }

    fn drag_at(&self, p: Point) -> f64 {
        self.sample_bilinear(&self.drag, p).max(0.0)
    }

    fn gradient_at(&self, p: Point) -> Point {
        let h = self.min_cell_m().max(1e-3);
        let gx = (self.height_at([p[0] + h, p[1]]) - self.height_at([p[0] - h, p[1]])) / (2.0 * h);
        let gy = (self.height_at([p[0], p[1] + h]) - self.height_at([p[0], p[1] - h])) / (2.0 * h);
        [gx, gy]
    }

    /// 2-fold nematic bilinear interpolation of `(major_angle, minor_angle)` so angles wrap
    /// cleanly across `±π/2`.
    fn axes_at(&self, p: Point) -> (f64, f64) {
        let (i00, i10, i01, i11, w00, w10, w01, w11) = self.bilinear_coords(p);
        let maj_x = w00 * self.major_cos2[i00]
            + w10 * self.major_cos2[i10]
            + w01 * self.major_cos2[i01]
            + w11 * self.major_cos2[i11];
        let maj_y = w00 * self.major_sin2[i00]
            + w10 * self.major_sin2[i10]
            + w01 * self.major_sin2[i01]
            + w11 * self.major_sin2[i11];
        let min_x = w00 * self.minor_cos2[i00]
            + w10 * self.minor_cos2[i10]
            + w01 * self.minor_cos2[i01]
            + w11 * self.minor_cos2[i11];
        let min_y = w00 * self.minor_sin2[i00]
            + w10 * self.minor_sin2[i10]
            + w01 * self.minor_sin2[i01]
            + w11 * self.minor_sin2[i11];
        let nearest = self.nearest_idx(p);
        let major = if maj_x.hypot(maj_y) > 1e-9 {
            0.5 * maj_y.atan2(maj_x)
        } else {
            self.major_angle[nearest]
        };
        let minor = if min_x.hypot(min_y) > 1e-9 {
            0.5 * min_y.atan2(min_x)
        } else {
            self.minor_angle[nearest]
        };
        (major, minor)
    }

    fn nearest_idx(&self, p: Point) -> usize {
        let col = (((p[0] - self.west) / self.dx).round() as isize)
            .clamp(0, (self.cols - 1) as isize) as usize;
        let row = (((p[1] - self.south) / self.dy).round() as isize)
            .clamp(0, (self.rows - 1) as isize) as usize;
        row * self.cols + col
    }

    fn mask_at(&self, p: Point) -> u8 {
        if !self.in_bounds(p) {
            return MASK_BLOCKED;
        }
        self.allowed_mask[self.nearest_idx(p)]
    }
}

fn safe_cell_coord(v: f64, cell_size: f64) -> i32 {
    let scaled = (v / cell_size).floor();
    if !scaled.is_finite() {
        return 0;
    }
    scaled.clamp(-MAX_CELL_COORD, MAX_CELL_COORD) as i32
}

/// O(1) spatial hash for graph nodes. Queries iterate deterministic cell ranges.
struct NodeGrid {
    cell_size: f64,
    buckets: HashMap<CellKey, Vec<usize>>,
}

impl NodeGrid {
    fn new(cell_size: f64) -> Self {
        Self {
            cell_size: cell_size.max(1e-3),
            buckets: HashMap::new(),
        }
    }

    fn cell(&self, p: Point) -> CellKey {
        (
            safe_cell_coord(p[0], self.cell_size),
            safe_cell_coord(p[1], self.cell_size),
        )
    }

    fn insert(&mut self, id: usize, p: Point) {
        self.buckets.entry(self.cell(p)).or_default().push(id);
    }

    fn query_nearest(
        &self,
        nodes: &[Point],
        p: Point,
        radius: f64,
        filter: impl Fn(usize) -> bool,
    ) -> Option<(usize, f64)> {
        let c0 = self.cell([p[0] - radius, p[1] - radius]);
        let c1 = self.cell([p[0] + radius, p[1] + radius]);
        let r2 = radius * radius;
        let mut best: Option<(usize, f64)> = None;
        for cy in c0.1..=c1.1 {
            for cx in c0.0..=c1.0 {
                if let Some(bucket) = self.buckets.get(&(cx, cy)) {
                    Self::scan_bucket_nearest(bucket, nodes, p, r2, &filter, &mut best);
                }
            }
        }
        best.map(|(id, d2)| (id, d2.sqrt()))
    }

    fn scan_bucket_nearest(
        bucket: &[usize],
        nodes: &[Point],
        p: Point,
        r2: f64,
        filter: &impl Fn(usize) -> bool,
        best: &mut Option<(usize, f64)>,
    ) {
        for &id in bucket {
            if !filter(id) {
                continue;
            }
            let d2 = dist2(nodes[id], p);
            if d2 >= r2 {
                continue;
            }
            let better = best.is_none_or(|(bid, bd2)| d2 < bd2 || (d2 == bd2 && id < bid));
            if better {
                *best = Some((id, d2));
            }
        }
    }

    fn any_within(
        &self,
        nodes: &[Point],
        p: Point,
        radius: f64,
        filter: impl Fn(usize) -> bool,
    ) -> bool {
        let c0 = self.cell([p[0] - radius, p[1] - radius]);
        let c1 = self.cell([p[0] + radius, p[1] + radius]);
        let r2 = radius * radius;
        for cy in c0.1..=c1.1 {
            for cx in c0.0..=c1.0 {
                let Some(bucket) = self.buckets.get(&(cx, cy)) else {
                    continue;
                };
                for &id in bucket {
                    if filter(id) && dist2(nodes[id], p) < r2 {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// O(L)-traversal spatial hash for active edge sub-segments `(edge_id, seg_idx)` using
/// 2D Amanatides–Woo grid-ray DDA.
struct SegmentGrid {
    cell_size: f64,
    buckets: HashMap<CellKey, Vec<SegRef>>,
}

impl SegmentGrid {
    fn new(cell_size: f64) -> Self {
        Self {
            cell_size: cell_size.max(1e-3),
            buckets: HashMap::new(),
        }
    }

    fn box_cell_range(&self, min_pt: Point, max_pt: Point) -> (i32, i32, i32, i32) {
        (
            safe_cell_coord(min_pt[0], self.cell_size),
            safe_cell_coord(max_pt[0], self.cell_size),
            safe_cell_coord(min_pt[1], self.cell_size),
            safe_cell_coord(max_pt[1], self.cell_size),
        )
    }

    /// 2D Amanatides–Woo DDA visiting `O(L)` grid cells traversed by segment `a -> b`.
    fn visit_segment_cells(cell_size: f64, a: Point, b: Point, mut visit: impl FnMut(CellKey)) {
        let (mut cx, mut cy) = (
            safe_cell_coord(a[0], cell_size),
            safe_cell_coord(a[1], cell_size),
        );
        let (ex, ey) = (
            safe_cell_coord(b[0], cell_size),
            safe_cell_coord(b[1], cell_size),
        );
        visit((cx, cy));
        if cx == ex && cy == ey {
            return;
        }
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let step_x = (ex - cx).signum();
        let step_y = (ey - cy).signum();
        let t_delta_x = if step_x != 0 && dx.abs() > 1e-18 {
            (cell_size / dx).abs()
        } else {
            f64::INFINITY
        };
        let t_delta_y = if step_y != 0 && dy.abs() > 1e-18 {
            (cell_size / dy).abs()
        } else {
            f64::INFINITY
        };
        let next_x = if step_x > 0 {
            (cx as f64 + 1.0) * cell_size
        } else {
            cx as f64 * cell_size
        };
        let next_y = if step_y > 0 {
            (cy as f64 + 1.0) * cell_size
        } else {
            cy as f64 * cell_size
        };
        let mut t_max_x = if step_x != 0 && dx.abs() > 1e-18 {
            ((next_x - a[0]) / dx).max(0.0)
        } else {
            f64::INFINITY
        };
        let mut t_max_y = if step_y != 0 && dy.abs() > 1e-18 {
            ((next_y - a[1]) / dy).max(0.0)
        } else {
            f64::INFINITY
        };

        let max_steps = (ex - cx)
            .unsigned_abs()
            .saturating_add((ey - cy).unsigned_abs());
        for _ in 0..max_steps {
            if cx == ex && cy == ey {
                break;
            }
            if cx == ex || (cy != ey && t_max_y < t_max_x - 1e-12) {
                cy += step_y;
                t_max_y += t_delta_y;
                visit((cx, cy));
            } else if cy == ey || t_max_x < t_max_y - 1e-12 {
                cx += step_x;
                t_max_x += t_delta_x;
                visit((cx, cy));
            } else {
                // Near-exact grid corner: visit both adjacent cells to avoid tunneling.
                visit((cx + step_x, cy));
                visit((cx, cy + step_y));
                cx += step_x;
                cy += step_y;
                t_max_x += t_delta_x;
                t_max_y += t_delta_y;
                visit((cx, cy));
            }
        }
    }

    /// Query DDA cells for `a -> b`, including neighboring cells within `QUERY_PAD_EPS`
    /// of cell boundaries so grazing/boundary-aligned segments are never missed.
    fn query_segment_cells(&self, a: Point, b: Point, mut visit: impl FnMut(CellKey)) {
        let min_x = a[0].min(b[0]) - QUERY_PAD_EPS;
        let max_x = a[0].max(b[0]) + QUERY_PAD_EPS;
        let min_y = a[1].min(b[1]) - QUERY_PAD_EPS;
        let max_y = a[1].max(b[1]) + QUERY_PAD_EPS;
        let cs = self.cell_size;
        Self::visit_segment_cells(cs, a, b, |(cx, cy)| {
            visit((cx, cy));
            let x_lo = cx as f64 * cs;
            let x_hi = (cx as f64 + 1.0) * cs;
            let y_lo = cy as f64 * cs;
            let y_hi = (cy as f64 + 1.0) * cs;
            let near_l = min_x < x_lo && (x_lo - min_x) <= QUERY_PAD_EPS * 2.0 + cs;
            let near_r = max_x > x_hi && (max_x - x_hi) <= QUERY_PAD_EPS * 2.0 + cs;
            let near_b = min_y < y_lo && (y_lo - min_y) <= QUERY_PAD_EPS * 2.0 + cs;
            let near_t = max_y > y_hi && (max_y - y_hi) <= QUERY_PAD_EPS * 2.0 + cs;
            if near_l && min_x <= x_lo {
                visit((cx - 1, cy));
            }
            if near_r && max_x >= x_hi {
                visit((cx + 1, cy));
            }
            if near_b && min_y <= y_lo {
                visit((cx, cy - 1));
            }
            if near_t && max_y >= y_hi {
                visit((cx, cy + 1));
            }
        });
    }

    fn insert_edge(&mut self, edge_id: usize, pts: &[Point]) {
        let cs = self.cell_size;
        let buckets = &mut self.buckets;
        for (seg_idx, w) in pts.windows(2).enumerate() {
            Self::visit_segment_cells(cs, w[0], w[1], |cell| {
                buckets.entry(cell).or_default().push((edge_id, seg_idx));
            });
        }
    }

    fn remove_edge(&mut self, edge_id: usize, pts: &[Point]) {
        let cs = self.cell_size;
        let buckets = &mut self.buckets;
        for w in pts.windows(2) {
            Self::visit_segment_cells(cs, w[0], w[1], |cell| {
                if let Some(bucket) = buckets.get_mut(&cell) {
                    bucket.retain(|&(eid, _)| eid != edge_id);
                }
            });
        }
    }

    /// Distance from `p` to nearest active edge segment within `max_r`, or `None` if none.
    fn nearest_dist(&self, edges: &[EdgeRecord], p: Point, max_r: f64) -> Option<f64> {
        let pad = max_r + QUERY_PAD_EPS;
        let (x0, x1, y0, y1) =
            self.box_cell_range([p[0] - pad, p[1] - pad], [p[0] + pad, p[1] + pad]);
        let max_r2 = max_r * max_r;
        let mut best_d2 = max_r2;
        let mut found = false;
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                let Some(bucket) = self.buckets.get(&(cx, cy)) else {
                    continue;
                };
                for &(eid, sidx) in bucket {
                    let e = &edges[eid];
                    if !e.active {
                        continue;
                    }
                    let d2 = point_to_seg_dist2(p, e.pts[sidx], e.pts[sidx + 1]);
                    if d2 <= best_d2 {
                        best_d2 = d2;
                        found = true;
                    }
                }
            }
        }
        found.then(|| best_d2.sqrt())
    }
}

#[derive(Clone)]
struct EdgeRecord {
    u: usize,
    v: usize,
    tier: u8,
    parent_fixed_idx: i32,
    flags: i32,
    pts: Vec<Point>,
    width_m: f64,
    length_m: f64,
    max_grade: f64,
    crest_cut_m: f64,
    active: bool,
}

#[derive(Clone, Copy)]
struct CrossingHit {
    edge_id: usize,
    edge_seg: usize,
    cand_seg: usize,
    s_along: f64,
    pt: Point,
    collinear: bool,
}

#[derive(Clone, Copy)]
struct ProfileEval {
    length_m: f64,
    max_grade: f64,
    crest_cut_m: f64,
    has_blocked: bool,
    endpoints_dry: bool,
    water_span_m: f64,
    has_bridgeable_water: bool,
    collar_span_m: f64,
    ends_in_collar: bool,
}

impl ProfileEval {
    fn qualifies_for_stairs(&self, tier: u8, params: &GrowParams) -> bool {
        if self.water_span_m > 0.0 || !matches!(tier, TIER_LANE | TIER_ALLEY) {
            return false;
        }
        let in_grade_band =
            self.max_grade > params.stairs_grade && self.max_grade <= params.max_stairs_grade;
        in_grade_band && self.length_m <= MAX_STAIRS_LEN_M
    }
}

struct StepValidation {
    final_tier: u8,
    width_m: f64,
    length_m: f64,
    max_grade: f64,
    crest_cut_m: f64,
    flags: i32,
    new_collar_dist_m: f64,
}

struct PlanarGraph<'a> {
    grid: &'a GridField,
    params: GrowParams,
    tier_rules: [TierRule; TIER_COUNT],
    radial_focal: Option<Point>,
    draw: Chance,
    step_noise: Noise,
    bend_noise: Noise,
    nodes: Vec<Point>,
    edges: Vec<EdgeRecord>,
    adj: Vec<Vec<usize>>,
    edge_pairs: HashSet<(usize, usize)>,
    node_grid: NodeGrid,
    seg_grid: SegmentGrid,
    bridge_sites: Vec<Point>,
    grown_links: usize,
}

impl<'a> PlanarGraph<'a> {
    fn new(
        grid: &'a GridField,
        params: GrowParams,
        tier_rules: [TierRule; TIER_COUNT],
        radial_focal: Option<Point>,
        seed: u64,
        stream: &str,
    ) -> Self {
        let base_draw = Chance::for_seed(seed, stream);
        let node_cell = (params.block_span_m * 0.5).clamp(1e-2, 48.0);
        let seg_cell = (params.block_span_m * 0.6).clamp(1e-2, 56.0);
        let step_scale = (params.block_span_m * 1.8).max(1e-2);
        let bend_scale = (params.block_span_m * 1.6).max(1e-2);
        Self {
            grid,
            params,
            tier_rules,
            radial_focal,
            draw: base_draw.about(b"street.grower"),
            step_noise: base_draw.about(b"street.step").noise(step_scale, 2),
            bend_noise: base_draw.about(b"street.bend").noise(bend_scale, 3),
            nodes: Vec::new(),
            edges: Vec::new(),
            adj: Vec::new(),
            edge_pairs: HashSet::new(),
            node_grid: NodeGrid::new(node_cell),
            seg_grid: SegmentGrid::new(seg_cell),
            bridge_sites: Vec::new(),
            grown_links: 0,
        }
    }

    fn add_node(&mut self, p: Point) -> usize {
        let id = self.nodes.len();
        self.nodes.push(p);
        self.adj.push(Vec::new());
        self.node_grid.insert(id, p);
        id
    }

    fn pair_key(u: usize, v: usize) -> (usize, usize) {
        (u.min(v), u.max(v))
    }

    fn insert_edge_record(&mut self, record: EdgeRecord) -> usize {
        let eid = self.edges.len();
        self.edge_pairs.insert(Self::pair_key(record.u, record.v));
        self.adj[record.u].push(eid);
        self.adj[record.v].push(eid);
        self.seg_grid.insert_edge(eid, &record.pts);
        self.edges.push(record);
        eid
    }

    fn recompute_split_flags(&self, old: &EdgeRecord, eval: &ProfileEval) -> i32 {
        let mut flags = old.flags & STRUCTURAL_FLAGS;
        let crossed_water = eval.water_span_m > 0.0;
        if crossed_water {
            if eval.has_bridgeable_water || eval.water_span_m > self.params.ford_max_width_m {
                if (old.flags & FLAG_BRIDGE) != 0 {
                    flags |= FLAG_BRIDGE;
                }
            } else if (old.flags & FLAG_FORD) != 0 {
                flags |= FLAG_FORD;
            } else if (old.flags & FLAG_BRIDGE) != 0 {
                flags |= FLAG_BRIDGE;
            }
        }
        if eval.collar_span_m > 0.0 {
            flags |= FLAG_IN_COLLAR;
        }
        let keep_stairs = !crossed_water
            && (old.flags & FLAG_STAIRS) != 0
            && eval.max_grade > self.params.stairs_grade;
        if keep_stairs {
            flags |= FLAG_STAIRS;
        } else if !crossed_water && eval.crest_cut_m > GRADE_CREST_TRIGGER_M {
            flags |= FLAG_NEEDS_GRADING;
        }
        flags
    }

    /// Atomically split active edge `edge_id` at `(edge_seg, split_pt)`, returning the
    /// junction node ID. Preserves structural metadata (`parent_fixed_idx`, `tier`, `width_m`,
    /// `FLAG_FIXED | FLAG_BACK_LANE`) while independently recomputing `length_m`, `max_grade`,
    /// `crest_cut_m`, and spatially-local flags (`FLAG_BRIDGE`, `FLAG_FORD`, `FLAG_IN_COLLAR`,
    /// `FLAG_NEEDS_GRADING`, `FLAG_STAIRS`) on each half.
    fn split_edge_at(&mut self, edge_id: usize, edge_seg: usize, split_pt: Point) -> usize {
        let old = self.edges[edge_id].clone();
        debug_assert!(old.active);
        let u = old.u;
        let v = old.v;
        let mid = self.add_node(split_pt);
        let (pts_a, pts_b) = split_polyline_at_seg(&old.pts, edge_seg, split_pt);

        self.edges[edge_id].active = false;
        self.seg_grid.remove_edge(edge_id, &old.pts);
        self.edge_pairs.remove(&Self::pair_key(u, v));
        self.adj[u].retain(|&e| e != edge_id);
        self.adj[v].retain(|&e| e != edge_id);

        let eval_a = self.evaluate_profile(&pts_a);
        let eval_b = self.evaluate_profile(&pts_b);
        let flags_a = self.recompute_split_flags(&old, &eval_a);
        let flags_b = self.recompute_split_flags(&old, &eval_b);
        self.insert_edge_record(EdgeRecord {
            u,
            v: mid,
            tier: old.tier,
            parent_fixed_idx: old.parent_fixed_idx,
            flags: flags_a,
            pts: pts_a,
            width_m: old.width_m,
            length_m: eval_a.length_m,
            max_grade: eval_a.max_grade,
            crest_cut_m: eval_a.crest_cut_m,
            active: true,
        });
        self.insert_edge_record(EdgeRecord {
            u: mid,
            v,
            tier: old.tier,
            parent_fixed_idx: old.parent_fixed_idx,
            flags: flags_b,
            pts: pts_b,
            width_m: old.width_m,
            length_m: eval_b.length_m,
            max_grade: eval_b.max_grade,
            crest_cut_m: eval_b.crest_cut_m,
            active: true,
        });
        mid
    }

    /// Resolve a fixed-road endpoint onto an existing node, split an existing edge if it lands
    /// on an edge interior within `snap_tol`, or create a new node.
    fn resolve_fixed_endpoint(
        &mut self,
        p: Point,
        exclude_node: Option<usize>,
        snap_tol: f64,
    ) -> usize {
        if let Some((existing, _)) = self
            .node_grid
            .query_nearest(&self.nodes, p, snap_tol, |id| Some(id) != exclude_node)
        {
            return existing;
        }
        if let Some((eid, sidx, proj)) = self.nearest_edge_point(p, snap_tol) {
            let e = &self.edges[eid];
            if dist(proj, self.nodes[e.u]) <= snap_tol && Some(e.u) != exclude_node {
                return e.u;
            }
            if dist(proj, self.nodes[e.v]) <= snap_tol && Some(e.v) != exclude_node {
                return e.v;
            }
            if dist(proj, self.nodes[e.u]) > ENDPOINT_EPS
                && dist(proj, self.nodes[e.v]) > ENDPOINT_EPS
            {
                return self.split_edge_at(eid, sidx, proj);
            }
        }
        self.add_node(p)
    }

    fn ingest_fixed_roads(&mut self, fixed_roads: &[FixedRoadInput]) {
        for (fixed_idx, road) in fixed_roads.iter().enumerate() {
            let pieces = decompose_fixed_road(&road.pts);
            for piece in pieces {
                self.ingest_fixed_piece(fixed_idx as i32, road, piece);
            }
        }
    }

    fn ingest_fixed_piece(&mut self, fixed_idx: i32, road: &FixedRoadInput, piece: Vec<Point>) {
        let snap_tol = (self.params.end_snap_tol() * 0.25).clamp(1e-3, 0.25);
        let mut queue: VecDeque<(Option<usize>, Vec<Point>)> = VecDeque::new();
        queue.push_back((None, piece));
        let mut guard = 0usize;
        while let Some((known_u, mut pts)) = queue.pop_front() {
            guard += 1;
            if guard > 512 || pts.len() < 2 {
                break;
            }
            pts = clean_polyline(&pts);
            if pts.len() < 2 || polyline_length(&pts) <= 1e-3 {
                continue;
            }
            let u = match known_u {
                Some(id) => id,
                None => self.resolve_fixed_endpoint(pts[0], None, snap_tol),
            };
            pts[0] = self.nodes[u];
            if polyline_length(&pts) <= 1e-3 {
                continue;
            }

            let end_pt = *pts.last().unwrap();
            let exact_v = self
                .node_grid
                .query_nearest(&self.nodes, end_pt, ENDPOINT_EPS, |id| id != u)
                .map(|(id, _)| id);

            if let Some(hit) = self.first_crossing(&pts, Some(u), exact_v) {
                if hit.collinear {
                    self.handle_fixed_collinear(
                        fixed_idx, road, u, &pts, hit, snap_tol, &mut queue,
                    );
                } else {
                    self.handle_fixed_crossing(fixed_idx, road, u, &pts, hit, snap_tol, &mut queue);
                }
                continue;
            }

            let v = match exact_v {
                Some(ev) => ev,
                None => self.resolve_fixed_endpoint(end_pt, Some(u), snap_tol),
            };
            *pts.last_mut().unwrap() = self.nodes[v];
            pts = clean_polyline(&pts);
            if u == v || pts.len() < 2 || self.edge_pairs.contains(&Self::pair_key(u, v)) {
                continue;
            }
            if polyline_self_intersects(&pts) {
                continue;
            }
            if !self.verify_strictly_planar(&pts, u, Some(v), None) {
                if exact_v.is_none() {
                    queue.push_front((Some(u), pts));
                }
                continue;
            }
            self.push_fixed_edge(u, v, fixed_idx, road, pts);
        }
    }

    fn can_commit_fixed_edge(&self, u: usize, v: usize, pts: &[Point]) -> bool {
        if pts.len() < 2 || u == v {
            return false;
        }
        if self.edge_pairs.contains(&Self::pair_key(u, v)) || polyline_self_intersects(pts) {
            return false;
        }
        self.verify_strictly_planar(pts, u, Some(v), None)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Handling a fixed-road crossing splits the hit edge, verifies snapped prefix planarity, and enqueues the trailing suffix"
    )]
    fn handle_fixed_crossing(
        &mut self,
        fixed_idx: i32,
        road: &FixedRoadInput,
        u: usize,
        pts: &[Point],
        hit: CrossingHit,
        snap_tol: f64,
        queue: &mut VecDeque<(Option<usize>, Vec<Point>)>,
    ) {
        let hit_u = self.edges[hit.edge_id].u;
        let hit_v = self.edges[hit.edge_id].v;
        let (mut pfx, mut sfx) = split_polyline_at_seg(pts, hit.cand_seg, hit.pt);

        let near_u = dist(hit.pt, self.nodes[hit_u]) <= snap_tol;
        let near_v = dist(hit.pt, self.nodes[hit_v]) <= snap_tol;
        let mut hit_node = if near_u {
            hit_u
        } else if near_v {
            hit_v
        } else {
            self.split_edge_at(hit.edge_id, hit.edge_seg, hit.pt)
        };

        if hit_node != u {
            pfx[0] = self.nodes[u];
            *pfx.last_mut().unwrap() = self.nodes[hit_node];
            pfx = clean_polyline(&pfx);
            let snapped_dirty = pfx.len() >= 2
                && (near_u || near_v)
                && !self.verify_strictly_planar(&pfx, u, Some(hit_node), None);
            if snapped_dirty {
                let can_exact_split = dist(hit.pt, self.nodes[hit_u]) > ENDPOINT_EPS
                    && dist(hit.pt, self.nodes[hit_v]) > ENDPOINT_EPS
                    && self.edges[hit.edge_id].active;
                if can_exact_split {
                    hit_node = self.split_edge_at(hit.edge_id, hit.edge_seg, hit.pt);
                    let (p2, s2) = split_polyline_at_seg(pts, hit.cand_seg, hit.pt);
                    pfx = clean_polyline(&p2);
                    sfx = s2;
                } else if polyline_length(&pfx) > 1e-3 {
                    queue.push_front((Some(u), pfx));
                    pfx = Vec::new();
                }
            }
            if self.can_commit_fixed_edge(u, hit_node, &pfx) {
                self.push_fixed_edge(u, hit_node, fixed_idx, road, pfx);
            }
        }
        sfx[0] = self.nodes[hit_node];
        sfx = clean_polyline(&sfx);
        if sfx.len() >= 2 && polyline_length(&sfx) > 1e-3 {
            queue.push_front((Some(hit_node), sfx));
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Collinear fixed-road overlap splits any pre-overlap prefix and advances past the overlap to preserve trailing suffix"
    )]
    fn handle_fixed_collinear(
        &mut self,
        fixed_idx: i32,
        road: &FixedRoadInput,
        u: usize,
        pts: &[Point],
        hit: CrossingHit,
        snap_tol: f64,
        queue: &mut VecDeque<(Option<usize>, Vec<Point>)>,
    ) {
        let e = &self.edges[hit.edge_id];
        let a = pts[hit.cand_seg];
        let b = pts[hit.cand_seg + 1];
        let c = e.pts[hit.edge_seg];
        let d = e.pts[hit.edge_seg + 1];
        let seg_len = dist(a, b);
        let (lo, hi) = seg_intersect_interval(a, b, c, d);

        if hit.cand_seg > 0 || lo * seg_len > ENDPOINT_EPS {
            let start_pt = lerp(a, b, lo);
            let k = self.resolve_fixed_endpoint(start_pt, Some(u), snap_tol);
            let (mut pfx, _) = split_polyline_at_seg(pts, hit.cand_seg, self.nodes[k]);
            pfx[0] = self.nodes[u];
            *pfx.last_mut().unwrap() = self.nodes[k];
            pfx = clean_polyline(&pfx);
            if self.can_commit_fixed_edge(u, k, &pfx) {
                self.push_fixed_edge(u, k, fixed_idx, road, pfx);
            }
        }

        let end_pt = lerp(a, b, hi);
        let (_, mut sfx) = split_polyline_at_seg(pts, hit.cand_seg, end_pt);
        sfx = clean_polyline(&sfx);
        if sfx.len() >= 2 && polyline_length(&sfx) > ENDPOINT_EPS {
            let resume_u = self.resolve_fixed_endpoint(end_pt, None, snap_tol);
            sfx[0] = self.nodes[resume_u];
            sfx = clean_polyline(&sfx);
            if sfx.len() >= 2 && polyline_length(&sfx) > 1e-3 {
                queue.push_front((Some(resume_u), sfx));
            }
        }
    }

    fn push_fixed_edge(
        &mut self,
        u: usize,
        v: usize,
        fixed_idx: i32,
        road: &FixedRoadInput,
        pts: Vec<Point>,
    ) {
        let eval = self.evaluate_profile(&pts);
        let mut flags = FLAG_FIXED;
        if eval.water_span_m > 0.0 {
            if eval.has_bridgeable_water || eval.water_span_m > self.params.ford_max_width_m {
                if road.bridge_eligible {
                    flags |= FLAG_BRIDGE;
                }
            } else {
                flags |= FLAG_FORD;
            }
        }
        if eval.collar_span_m > 0.0 {
            flags |= FLAG_IN_COLLAR;
        }
        if eval.crest_cut_m > GRADE_CREST_TRIGGER_M && eval.water_span_m <= 0.0 {
            flags |= FLAG_NEEDS_GRADING;
        }
        if (flags & (FLAG_BRIDGE | FLAG_FORD)) != 0 {
            if let Some(mid) = self.water_crossing_midpoint(&pts) {
                self.bridge_sites.push(mid);
            }
        }
        self.insert_edge_record(EdgeRecord {
            u,
            v,
            tier: road.tier,
            parent_fixed_idx: fixed_idx,
            flags,
            pts,
            width_m: road.width_m,
            length_m: eval.length_m,
            max_grade: eval.max_grade,
            crest_cut_m: eval.crest_cut_m,
            active: true,
        });
    }

    fn attach_seed_node(&mut self, p: Point) -> Option<usize> {
        let mask = self.grid.mask_at(p);
        let allowed =
            mask == MASK_DRY || (mask == MASK_COLLAR_DRY && self.params.collar_reach_m > 0.0);
        if !allowed {
            return None;
        }
        let snap_r = self.params.end_snap_tol().min(2.0);
        if let Some((existing, _)) = self
            .node_grid
            .query_nearest(&self.nodes, p, snap_r, |_| true)
        {
            return Some(existing);
        }
        // If a seed falls almost directly on an existing fixed edge interior, split cleanly.
        let edge_snap = snap_r.min(0.75);
        if let Some((eid, sidx, proj)) = self.nearest_edge_point(p, edge_snap) {
            let e = &self.edges[eid];
            if dist(proj, self.nodes[e.u]) < snap_r.min(1.0) {
                return Some(e.u);
            }
            if dist(proj, self.nodes[e.v]) < snap_r.min(1.0) {
                return Some(e.v);
            }
            return Some(self.split_edge_at(eid, sidx, proj));
        }
        Some(self.add_node(p))
    }

    fn nearest_edge_point(&self, p: Point, max_r: f64) -> Option<(usize, usize, Point)> {
        let pad = max_r + QUERY_PAD_EPS;
        let (x0, x1, y0, y1) = self
            .seg_grid
            .box_cell_range([p[0] - pad, p[1] - pad], [p[0] + pad, p[1] + pad]);
        let mut best: Option<(f64, usize, usize, Point)> = None;
        let max_r2 = max_r * max_r;
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                if let Some(bucket) = self.seg_grid.buckets.get(&(cx, cy)) {
                    self.scan_edge_bucket_nearest(bucket, p, max_r2, &mut best);
                }
            }
        }
        best.map(|(_, eid, sidx, proj)| (eid, sidx, proj))
    }

    fn scan_edge_bucket_nearest(
        &self,
        bucket: &[SegRef],
        p: Point,
        max_r2: f64,
        best: &mut Option<(f64, usize, usize, Point)>,
    ) {
        for &(eid, sidx) in bucket {
            let e = &self.edges[eid];
            if !e.active {
                continue;
            }
            let (proj, d2) = project_point_on_seg(p, e.pts[sidx], e.pts[sidx + 1]);
            if d2 > max_r2 {
                continue;
            }
            let better = best.is_none_or(|(bd2, beid, bsidx, _)| {
                d2 < bd2 || (d2 == bd2 && (eid, sidx) < (beid, bsidx))
            });
            if better {
                *best = Some((d2, eid, sidx, proj));
            }
        }
    }

    fn run(&mut self, seeds: &[SeedInput]) {
        let mut spine_queue = VecDeque::new();
        let mut local_queue = VecDeque::new();
        for s in seeds {
            let Some(node) = self.attach_seed_node(s.pt) else {
                continue;
            };
            let tip = GrowTip {
                node,
                heading: s.heading,
                axis: s.axis,
                tier: s.tier,
                depth: 0,
                stagger_side: s.stagger_side,
                steps_since_branch: 0,
                collar_dist_m: 0.0,
                back_lane: false,
            };
            push_tip(tip, &mut spine_queue, &mut local_queue);
        }

        let max_iters = self.params.max_links.saturating_mul(10).saturating_add(128);
        let mut iters = 0usize;
        while self.grown_links < self.params.max_links && iters < max_iters {
            let Some(tip) = spine_queue.pop_front().or_else(|| local_queue.pop_front()) else {
                break;
            };
            iters += 1;
            self.step_tip(tip, &mut spine_queue, &mut local_queue);
        }

        if self.params.alley_cut_depth_m > 0.0 && self.grown_links < self.params.max_links {
            self.run_back_lane_subdivision();
        }
        self.prune_water_dead_ends();
    }

    fn is_isolated_water_rock(&self, p: Point) -> bool {
        let probe_r = self.params.cramped_min_m.max(12.0);
        let mut dry_hits = 0usize;
        for k in 0..8 {
            let ang = (k as f64) * (PI * 0.25);
            let cand = [p[0] + probe_r * ang.cos(), p[1] + probe_r * ang.sin()];
            if self.is_dry_land_mask(self.grid.mask_at(cand)) {
                dry_hits += 1;
            }
        }
        dry_hits <= 1
    }

    fn prune_water_dead_ends(&mut self) {
        loop {
            let mut to_remove: Vec<usize> = Vec::new();
            for (eid, e) in self.edges.iter().enumerate() {
                if !e.active || (e.flags & FLAG_FIXED) != 0 {
                    continue;
                }
                let crossed_water = (e.flags & (FLAG_BRIDGE | FLAG_FORD)) != 0;
                let bad = [e.u, e.v].into_iter().any(|end_node| {
                    if self.adj[end_node].len() != 1 {
                        return false;
                    }
                    let pt = self.nodes[end_node];
                    !self.is_dry_land_mask(self.grid.mask_at(pt))
                        || (crossed_water && self.is_isolated_water_rock(pt))
                });
                if bad {
                    to_remove.push(eid);
                }
            }
            if to_remove.is_empty() {
                break;
            }
            for eid in to_remove {
                if !self.edges[eid].active {
                    continue;
                }
                let u = self.edges[eid].u;
                let v = self.edges[eid].v;
                let pts = self.edges[eid].pts.clone();
                self.edges[eid].active = false;
                self.seg_grid.remove_edge(eid, &pts);
                self.edge_pairs.remove(&Self::pair_key(u, v));
                self.adj[u].retain(|&id| id != eid);
                self.adj[v].retain(|&id| id != eid);
            }
        }
    }

    /// Subdivide deep enclosed blocks (`> alley_cut_depth_m` from all active streets) by
    /// launching planar `Alley` tips directly from the bounding street inward through the
    /// deep pocket so every back-lane connects cleanly to the existing street graph.
    fn run_back_lane_subdivision(&mut self) {
        if !self.edges.iter().any(|e| e.active) {
            return;
        }
        let depth_m = self.params.alley_cut_depth_m;
        let broad_r = self.grid.diagonal_m().min(depth_m * 4.0);
        if broad_r <= depth_m {
            return;
        }
        let probe_step = (depth_m * 0.75).max(self.grid.min_cell_m());
        let cols = (((self.grid.east - self.grid.west) / probe_step).floor() as usize).max(1);
        let rows = (((self.grid.north - self.grid.south) / probe_step).floor() as usize).max(1);
        let mut candidates: Vec<(f64, Point)> = Vec::new();
        for r in 0..rows {
            let y = self.grid.south
                + (r as f64 + 0.5) * (self.grid.north - self.grid.south) / rows as f64;
            for c in 0..cols {
                let x = self.grid.west
                    + (c as f64 + 0.5) * (self.grid.east - self.grid.west) / cols as f64;
                let p = [x, y];
                if self.grid.mask_at(p) != MASK_DRY
                    || self.grid.intensity_at(p) < BACK_LANE_INTENSITY_MIN
                {
                    continue;
                }
                if self
                    .seg_grid
                    .nearest_dist(&self.edges, p, depth_m)
                    .is_some()
                {
                    continue;
                }
                if let Some(d_near) = self.seg_grid.nearest_dist(&self.edges, p, broad_r) {
                    candidates.push((d_near, p));
                }
            }
        }
        candidates.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1[1].total_cmp(&b.1[1]))
                .then_with(|| a.1[0].total_cmp(&b.1[0]))
        });

        let mut spine_queue = VecDeque::new();
        let mut local_queue = VecDeque::new();
        let mut sub_iters = 0usize;
        let max_sub_iters = self.params.max_links.saturating_mul(6).saturating_add(128);

        for (_, probe) in candidates {
            if self.grown_links >= self.params.max_links || sub_iters >= max_sub_iters {
                break;
            }
            if self
                .seg_grid
                .nearest_dist(&self.edges, probe, depth_m)
                .is_some()
            {
                continue;
            }
            let Some((hit, axis)) = self.find_enclosed_back_lane_launch(probe, broad_r) else {
                continue;
            };
            let launch_heading = heading_between(hit.pt, probe);
            let Some(launch_node) = self.attach_back_lane_launch(hit, probe, launch_heading) else {
                continue;
            };
            local_queue.push_back(GrowTip {
                node: launch_node,
                heading: launch_heading,
                axis,
                tier: TIER_ALLEY,
                depth: 0,
                stagger_side: 1.0,
                steps_since_branch: 0,
                collar_dist_m: 0.0,
                back_lane: true,
            });
            while self.grown_links < self.params.max_links && sub_iters < max_sub_iters {
                let Some(tip) = local_queue.pop_front() else {
                    break;
                };
                sub_iters += 1;
                self.step_tip(tip, &mut spine_queue, &mut local_queue);
            }
        }
    }

    /// Verify that `probe` is enclosed on opposite sides along either its minor or major
    /// local tensor axis within `broad_r`, returning the closer bounding-street hit to launch from.
    fn find_enclosed_back_lane_launch(
        &self,
        probe: Point,
        broad_r: f64,
    ) -> Option<(CrossingHit, AxisRole)> {
        let (major, minor) = self.grid.axes_at(probe);
        for (ang, axis) in [(minor, AxisRole::Minor), (major, AxisRole::Major)] {
            let p_pos = [
                probe[0] + broad_r * ang.cos(),
                probe[1] + broad_r * ang.sin(),
            ];
            let p_neg = [
                probe[0] - broad_r * ang.cos(),
                probe[1] - broad_r * ang.sin(),
            ];
            let h_pos = self.first_crossing(&[probe, p_pos], None, None);
            let h_neg = self.first_crossing(&[probe, p_neg], None, None);
            if let (Some(hp), Some(hn)) = (h_pos, h_neg) {
                if !hp.collinear && !hn.collinear && hp.edge_id != hn.edge_id {
                    let chosen = if hp.s_along <= hn.s_along { hp } else { hn };
                    return Some((chosen, axis));
                }
            }
        }
        None
    }

    fn attach_back_lane_launch(
        &mut self,
        hit: CrossingHit,
        probe: Point,
        launch_heading: f64,
    ) -> Option<usize> {
        if self.grid.mask_at(hit.pt) != MASK_DRY {
            return None;
        }
        // Quick dry-ground probe right inside the block before splitting the bounding street.
        let step_probe = lerp(hit.pt, probe, 0.25);
        if self.grid.mask_at(step_probe) != MASK_DRY {
            return None;
        }
        let e = &self.edges[hit.edge_id];
        if !e.active {
            return None;
        }
        let end_tol = self.params.end_snap_tol();
        if dist(hit.pt, self.nodes[e.u]) <= end_tol {
            let node = e.u;
            if self.adj[node].len() < 4 && !self.has_acute_incident(node, launch_heading) {
                return Some(node);
            }
            return None;
        }
        if dist(hit.pt, self.nodes[e.v]) <= end_tol {
            let node = e.v;
            if self.adj[node].len() < 4 && !self.has_acute_incident(node, launch_heading) {
                return Some(node);
            }
            return None;
        }
        let seg_ang = heading_between(e.pts[hit.edge_seg], e.pts[hit.edge_seg + 1]);
        let cross = angle_diff(launch_heading, seg_ang).abs();
        if cross.min((PI - cross).abs()) < MIN_ANGLE_RAD {
            return None;
        }
        Some(self.split_edge_at(hit.edge_id, hit.edge_seg, hit.pt))
    }

    fn steered_heading(&self, tip: GrowTip, p: Point, step_m: f64, base_heading: f64) -> f64 {
        if tip.back_lane {
            return base_heading;
        }
        let Some(focal) = self.radial_focal else {
            return base_heading;
        };
        match tip.axis {
            AxisRole::Major => {
                let r = dist(p, focal).max(16.0);
                let tang = (p[1] - focal[1]).atan2(p[0] - focal[0]) + FRAC_PI_2;
                let ring_dir = align_heading_to_axis(tip.heading, tang);
                let sign = if angle_diff(tang, ring_dir).abs() < FRAC_PI_2 {
                    1.0
                } else {
                    -1.0
                };
                let arc_corr = (step_m / (2.0 * r)).clamp(0.0, 0.45).asin();
                ring_dir + sign * arc_corr
            }
            AxisRole::Minor => {
                if dist(p, focal) <= 4.0 {
                    tip.heading
                } else {
                    let rad = (p[1] - focal[1]).atan2(p[0] - focal[0]);
                    let spoke_dir = align_heading_to_axis(tip.heading, rad);
                    blend_directed(tip.heading, spoke_dir, 0.88)
                }
            }
        }
    }

    fn step_tip(
        &mut self,
        tip: GrowTip,
        spine_queue: &mut VecDeque<GrowTip>,
        local_queue: &mut VecDeque<GrowTip>,
    ) -> bool {
        if self.adj[tip.node].len() >= 4 || tip.depth >= self.params.max_depth {
            return false;
        }
        let p = self.nodes[tip.node];
        let loc_int = self.grid.intensity_at(p);
        if !tip.back_lane && tip.depth >= 2 && loc_int < 0.05 {
            return false;
        }
        let (major, minor) = self.grid.axes_at(p);
        let desired_axis = match tip.axis {
            AxisRole::Major => major,
            AxisRole::Minor => minor,
        };
        let aligned = align_heading_to_axis(tip.heading, desired_axis);
        let steer = (0.45 + 0.48 * self.params.effective_order).clamp(0.35, 0.94);
        let heading = blend_directed(tip.heading, aligned, steer);

        let base_span = if tip.back_lane {
            self.params
                .cross_span_m
                .min(self.params.alley_cut_depth_m * 1.45)
                .max(self.params.cramped_min_m)
        } else {
            match tip.axis {
                AxisRole::Major => self.params.block_span_m,
                AxisRole::Minor => self.params.cross_span_m,
            }
        };
        let n_mod =
            1.0 + 0.25 * (1.0 - 0.65 * self.params.effective_order) * self.step_noise.signed(p);
        let diffuse_stretch = 1.0 + 0.25 * (1.0 - loc_int);
        let nominal_step = (base_span * n_mod * diffuse_stretch).max(self.params.cramped_min_m);

        // Adaptive cramped-terrain spacing: try nominal step first, then fall back to cramped_min_m.
        let mut step_lengths = [nominal_step, 0.0, 0.0];
        let mut step_count = 1usize;
        if nominal_step > self.params.cramped_min_m * 1.8 {
            step_lengths[step_count] = 0.5 * (nominal_step + self.params.cramped_min_m);
            step_count += 1;
        }
        if nominal_step > self.params.cramped_min_m * 1.05 {
            step_lengths[step_count] = self.params.cramped_min_m;
            step_count += 1;
        }

        let candidate_angles: [f64; 5] = [0.0, 0.24, -0.24, 0.48, -0.48];
        for &step_m in &step_lengths[..step_count] {
            let cramped_mode = step_m <= self.params.cramped_min_m * 1.05;
            let step_heading = self.steered_heading(tip, p, step_m, heading);
            for &delta in &candidate_angles {
                let try_h = step_heading + delta;
                if let Some((next_node, closed_loop, end_heading, new_collar_dist, in_collar)) =
                    self.try_advance_segment(AdvanceAttempt {
                        tip,
                        p,
                        heading: try_h,
                        step_m,
                        loc_int,
                        cramped_mode,
                    })
                {
                    if !closed_loop && self.adj[next_node].len() < 4 {
                        self.enqueue_children(
                            tip,
                            next_node,
                            end_heading,
                            new_collar_dist,
                            in_collar,
                            spine_queue,
                            local_queue,
                        );
                    }
                    return true;
                }
            }
        }
        false
    }

    fn try_advance_segment(
        &mut self,
        attempt: AdvanceAttempt,
    ) -> Option<(usize, bool, f64, f64, bool)> {
        let AdvanceAttempt {
            tip,
            p,
            heading,
            step_m,
            loc_int,
            cramped_mode,
        } = attempt;
        let min_link = self.params.min_link_length();
        let q_raw = [p[0] + step_m * heading.cos(), p[1] + step_m * heading.sin()];
        let roll = self.draw.unit([
            q_raw[0] * 0.13 + tip.node as f64 * 0.017,
            q_raw[1] * 0.13 + tip.depth as f64,
        ]);
        let dead_roll = self.draw.unit([
            q_raw[0] * 0.29 + 3.1,
            q_raw[1] * 0.29 + tip.depth as f64 * 1.3,
        ]);
        let eff_loop = if tip.back_lane {
            1.0
        } else {
            (self.params.loop_share * (0.35 + 0.75 * loc_int)).clamp(0.0, 1.0)
        };
        let eff_dead = if tip.back_lane {
            0.0
        } else {
            self.params.dead_end_share.clamp(0.0, 1.0)
        };

        let (mut target_node, mut target_pt, mut closed_loop) = self.resolve_step_target(
            tip, p, q_raw, heading, step_m, eff_loop, eff_dead, roll, dead_roll,
        )?;
        if dist(p, target_pt) < min_link {
            return None;
        }
        if self.has_acute_incident(tip.node, heading_between(p, target_pt)) {
            return None;
        }

        let tier_rule = self.tier_rules[usize::from(tip.tier)];
        let crossing_water = self.segment_touches_water(p, target_pt);
        let curve_share = if crossing_water {
            tier_rule.curve_share * 0.12
        } else {
            tier_rule.curve_share
        };
        let mut path = self.trace_path(tip, p, target_pt, curve_share, crossing_water);

        let mut split_target: Option<SplitTarget> = None;
        let allow_loop = tip.back_lane || (roll <= eff_loop && dead_roll >= eff_dead);

        if let Some(hit) = self.first_crossing(&path, Some(tip.node), target_node) {
            let resolved = self.resolve_crossing(
                tip,
                p,
                heading,
                &path,
                hit,
                allow_loop,
                eff_dead,
                dead_roll,
                curve_share,
            )?;
            split_target = resolved.split_target;
            target_node = resolved.target_node;
            target_pt = resolved.target_pt;
            path = resolved.path;
            closed_loop = true;
        } else if target_node.is_none() && !closed_loop && allow_loop {
            if let Some(ext_hit) = self.probe_near_edge_snap(tip.node, p, target_pt, heading) {
                let ext_water = self.segment_touches_water(p, ext_hit.pt);
                let ext_path = self.trace_path(tip, p, ext_hit.pt, curve_share * 0.4, ext_water);
                if let Some(hit) = self.first_crossing(&ext_path, Some(tip.node), None) {
                    if let Some(resolved) = self.resolve_crossing(
                        tip,
                        p,
                        heading,
                        &ext_path,
                        hit,
                        true,
                        0.0,
                        1.0,
                        curve_share,
                    ) {
                        split_target = resolved.split_target;
                        target_node = resolved.target_node;
                        target_pt = resolved.target_pt;
                        path = resolved.path;
                        closed_loop = true;
                    }
                }
            }
        }

        if path.len() < 2 || dist(p, target_pt) < min_link {
            return None;
        }
        if polyline_self_intersects(&path) {
            return None;
        }

        if target_node.is_none() && split_target.is_none() {
            let min_clear = if cramped_mode {
                self.params.cramped_min_m * 0.50
            } else {
                self.params.cramped_min_m * 0.65
            };
            if self
                .node_grid
                .any_within(&self.nodes, target_pt, min_clear, |id| id != tip.node)
            {
                return None;
            }
        }

        // Validate departure angle, arrival angle, split angle, and duplicate edge BEFORE mutation.
        let start_ang = heading_between(path[0], path[1]);
        if self.has_acute_incident(tip.node, start_ang) {
            return None;
        }
        let end_rev_ang = heading_between(path[path.len() - 1], path[path.len() - 2]);
        if let Some(m) = target_node {
            if m == tip.node
                || self.adj[m].len() >= 4
                || self.edge_pairs.contains(&Self::pair_key(tip.node, m))
                || self.has_acute_incident(m, end_rev_ang)
            {
                return None;
            }
        }
        if let Some((hit_eid, hit_seg, _)) = split_target {
            let hit_edge = &self.edges[hit_eid];
            if !hit_edge.active || hit_edge.u == tip.node || hit_edge.v == tip.node {
                return None;
            }
            let seg_ang = heading_between(hit_edge.pts[hit_seg], hit_edge.pts[hit_seg + 1]);
            let cross = angle_diff(end_rev_ang, seg_ang).abs();
            if cross.min((PI - cross).abs()) < MIN_ANGLE_RAD {
                return None;
            }
        }

        // Final strict planarity verification before ANY graph mutation.
        if !self.verify_strictly_planar(&path, tip.node, target_node, split_target) {
            return None;
        }

        // Validate terrain grade, stairs, grading, water crossing, and collar BEFORE mutation.
        let validation = self.validate_step_physics(tip, &path)?;

        // ALL checks passed — perform atomic commit.
        let end_node = if let Some((hit_eid, hit_seg, hit_pt)) = split_target {
            let mid = self.split_edge_at(hit_eid, hit_seg, hit_pt);
            *path.last_mut().unwrap() = self.nodes[mid];
            mid
        } else if let Some(m) = target_node {
            *path.last_mut().unwrap() = self.nodes[m];
            m
        } else {
            let n = self.add_node(target_pt);
            *path.last_mut().unwrap() = self.nodes[n];
            n
        };
        path[0] = self.nodes[tip.node];

        let end_heading = if !tip.back_lane
            && tip.axis == AxisRole::Major
            && self.radial_focal.is_some()
            && path.len() >= 2
        {
            heading_between(path[path.len() - 2], path[path.len() - 1])
        } else {
            heading_between(p, self.nodes[end_node])
        };

        if (validation.flags & (FLAG_BRIDGE | FLAG_FORD)) != 0 {
            if let Some(mid) = self.water_crossing_midpoint(&path) {
                self.bridge_sites.push(mid);
            }
        }
        self.insert_edge_record(EdgeRecord {
            u: tip.node,
            v: end_node,
            tier: validation.final_tier,
            parent_fixed_idx: -1,
            flags: validation.flags,
            pts: path,
            width_m: validation.width_m,
            length_m: validation.length_m,
            max_grade: validation.max_grade,
            crest_cut_m: validation.crest_cut_m,
            active: true,
        });
        self.grown_links += 1;

        let in_collar = (validation.flags & FLAG_IN_COLLAR) != 0
            && self.grid.mask_at(self.nodes[end_node]) == MASK_COLLAR_DRY;
        Some((
            end_node,
            closed_loop,
            end_heading,
            validation.new_collar_dist_m,
            in_collar,
        ))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Target resolution balances snapping, cul-de-sacs, water spanning, and collar/boundary trimming"
    )]
    fn resolve_step_target(
        &self,
        tip: GrowTip,
        p: Point,
        q_raw: Point,
        heading: f64,
        step_m: f64,
        eff_loop: f64,
        eff_dead: f64,
        roll: f64,
        dead_roll: f64,
    ) -> Option<(Option<usize>, Point, bool)> {
        let min_link = self.params.min_link_length();
        let snap_r = (step_m * 0.45).max(self.params.cramped_min_m * 0.65);

        let near = self
            .node_grid
            .query_nearest(&self.nodes, q_raw, snap_r, |m| {
                m != tip.node && !self.edge_pairs.contains(&Self::pair_key(tip.node, m))
            });

        if let Some((m, _)) = near {
            let d_pm = dist(p, self.nodes[m]);
            let want_dead_end = dead_roll < eff_dead;
            let can_snap = !want_dead_end
                && self.adj[m].len() < 4
                && roll <= eff_loop
                && !self.has_acute_incident(tip.node, heading_between(p, self.nodes[m]));
            if can_snap {
                return Some((Some(m), self.nodes[m], true));
            }
            let short = (d_pm - self.params.cramped_min_m * 0.55)
                .clamp(min_link, (step_m * 0.68).max(min_link));
            let cul_pt = [p[0] + short * heading.cos(), p[1] + short * heading.sin()];
            let trimmed = self.fit_target_to_ground(tip, p, cul_pt, heading, short)?;
            return Some((None, trimmed, true));
        }

        if !tip.back_lane && tip.depth >= 2 && tip.tier >= TIER_LANE && dead_roll < eff_dead * 0.35
        {
            let short = (step_m * 0.65).max(min_link);
            let cul_pt = [p[0] + short * heading.cos(), p[1] + short * heading.sin()];
            let trimmed = self.fit_target_to_ground(tip, p, cul_pt, heading, short)?;
            return Some((None, trimmed, true));
        }

        let trimmed = self.fit_target_to_ground(tip, p, q_raw, heading, step_m)?;
        let hit_hard_barrier =
            self.grid.mask_at(q_raw) == MASK_BLOCKED && dist(p, trimmed) < step_m * 0.72;
        Some((None, trimmed, hit_hard_barrier))
    }

    /// Adapt `target_pt` to land on dry ground (extending across bridgeable/fordable water
    /// bands to the far dry bank, or trimming back from blocked cells / collar limit).
    fn fit_target_to_ground(
        &self,
        tip: GrowTip,
        p: Point,
        target_pt: Point,
        heading: f64,
        step_m: f64,
    ) -> Option<Point> {
        let min_link = self.params.min_link_length();
        let mask = self.grid.mask_at(target_pt);
        if mask == MASK_DRY {
            return Some(target_pt);
        }
        if mask == MASK_COLLAR_DRY {
            if self.params.collar_reach_m <= 0.0 {
                return self.trim_back_to_dry(tip, p, heading, step_m, min_link);
            }
            let remaining = self.params.collar_reach_m - tip.collar_dist_m;
            if remaining <= 1e-3 {
                return None;
            }
            let collar_in_step = self.estimate_collar_length(p, target_pt);
            if collar_in_step <= remaining + 1e-6 {
                return Some(target_pt);
            }
            let frac = (remaining / collar_in_step.max(1e-6)).clamp(0.1, 0.99);
            let len = (step_m * frac).max(min_link);
            let cand = [p[0] + len * heading.cos(), p[1] + len * heading.sin()];
            let cm = self.grid.mask_at(cand);
            if (cm == MASK_DRY || cm == MASK_COLLAR_DRY)
                && self.estimate_collar_length(p, cand) <= remaining + 1e-6
            {
                return Some(cand);
            }
            return self.trim_back_to_dry(tip, p, heading, step_m, min_link);
        }
        if mask == MASK_WATER_BRIDGEABLE || mask == MASK_WATER_FORDABLE {
            if let Some(bank) = self.extend_across_water(p, heading, step_m) {
                return Some(bank);
            }
        }
        self.trim_back_to_dry(tip, p, heading, step_m, min_link)
    }

    fn is_dry_land_mask(&self, mask: u8) -> bool {
        mask == MASK_DRY || (mask == MASK_COLLAR_DRY && self.params.collar_reach_m > 0.0)
    }

    fn extend_across_water(&self, p: Point, heading: f64, step_m: f64) -> Option<Point> {
        let max_water = self
            .params
            .bridge_max_span_m
            .max(self.params.ford_max_width_m);
        if max_water <= 0.0 {
            return None;
        }
        let probe_step = self.grid.sample_step_m().min(4.0);
        let max_ext = step_m + max_water + self.params.cramped_min_m.min(12.0);
        let mut d = step_m + probe_step;
        while d <= max_ext {
            let cand = [p[0] + d * heading.cos(), p[1] + d * heading.sin()];
            let cm = self.grid.mask_at(cand);
            if cm == MASK_BLOCKED {
                return None;
            }
            if self.is_dry_land_mask(cm) {
                let land_d = d + probe_step;
                let land_pt = [p[0] + land_d * heading.cos(), p[1] + land_d * heading.sin()];
                return Some(if self.is_dry_land_mask(self.grid.mask_at(land_pt)) {
                    land_pt
                } else {
                    cand
                });
            }
            d += probe_step;
        }
        None
    }

    fn trim_back_to_dry(
        &self,
        tip: GrowTip,
        p: Point,
        heading: f64,
        step_m: f64,
        min_link: f64,
    ) -> Option<Point> {
        let remaining_collar = (self.params.collar_reach_m - tip.collar_dist_m).max(0.0);
        for frac in [0.75, 0.55, 0.38] {
            let len = step_m * frac;
            if len < min_link {
                continue;
            }
            let cand = [p[0] + len * heading.cos(), p[1] + len * heading.sin()];
            let cm = self.grid.mask_at(cand);
            if cm == MASK_DRY
                || (cm == MASK_COLLAR_DRY
                    && self.params.collar_reach_m > 0.0
                    && self.estimate_collar_length(p, cand) <= remaining_collar + 1e-6)
            {
                return Some(cand);
            }
        }
        None
    }

    fn estimate_collar_length(&self, a: Point, b: Point) -> f64 {
        let len = dist(a, b);
        if len < 1e-6 {
            return 0.0;
        }
        let step = self.grid.sample_step_m().min(4.0);
        let samples = ((len / step).ceil() as usize).max(2);
        let seg = len / samples as f64;
        let mut collar = 0.0;
        for i in 0..samples {
            let t = (i as f64 + 0.5) / samples as f64;
            let pt = lerp(a, b, t);
            if self.grid.mask_at(pt) == MASK_COLLAR_DRY {
                collar += seg;
            }
        }
        collar
    }

    fn segment_touches_water(&self, a: Point, b: Point) -> bool {
        let len = dist(a, b);
        let step = self.grid.sample_step_m();
        let samples = ((len / step).ceil() as usize).max(2);
        for i in 0..=samples {
            let m = self.grid.mask_at(lerp(a, b, i as f64 / samples as f64));
            if m == MASK_WATER_BRIDGEABLE || m == MASK_WATER_FORDABLE {
                return true;
            }
        }
        false
    }

    fn probe_near_edge_snap(
        &self,
        from_node: usize,
        p: Point,
        target_pt: Point,
        heading: f64,
    ) -> Option<CrossingHit> {
        let ext = (self.params.cramped_min_m * 0.65).clamp(1e-2, 14.0);
        let far = [
            target_pt[0] + ext * heading.cos(),
            target_pt[1] + ext * heading.sin(),
        ];
        self.first_crossing(&[p, far], Some(from_node), None)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Crossing resolution handles endpoint snap, T-junction split, or cul-de-sac backoff"
    )]
    fn resolve_crossing(
        &self,
        tip: GrowTip,
        p: Point,
        heading: f64,
        orig_path: &[Point],
        hit: CrossingHit,
        allow_loop: bool,
        eff_dead: f64,
        dead_roll: f64,
        curve_share: f64,
    ) -> Option<ResolvedCrossing> {
        let min_link = self.params.min_link_length();
        if hit.collinear {
            return None;
        }
        let hit_dist = dist(p, hit.pt);
        if !allow_loop {
            if dead_roll < eff_dead && hit_dist > min_link + self.params.cramped_min_m * 0.35 {
                let backoff = (hit_dist - self.params.cramped_min_m * 0.35).max(min_link);
                let cul_pt = [
                    p[0] + backoff * heading.cos(),
                    p[1] + backoff * heading.sin(),
                ];
                let cm = self.grid.mask_at(cul_pt);
                if cm == MASK_DRY || (cm == MASK_COLLAR_DRY && self.params.collar_reach_m > 0.0) {
                    let cul_path = self.curve_trace(p, cul_pt, curve_share * 0.5);
                    if self
                        .first_crossing(&cul_path, Some(tip.node), None)
                        .is_none()
                    {
                        return Some(ResolvedCrossing {
                            split_target: None,
                            target_node: None,
                            target_pt: cul_pt,
                            path: cul_path,
                        });
                    }
                    let straight = vec![p, cul_pt];
                    if self
                        .first_crossing(&straight, Some(tip.node), None)
                        .is_none()
                    {
                        return Some(ResolvedCrossing {
                            split_target: None,
                            target_node: None,
                            target_pt: cul_pt,
                            path: straight,
                        });
                    }
                }
            }
            return None;
        }

        if hit_dist < min_link {
            return None;
        }
        let hit_edge = &self.edges[hit.edge_id];
        let end_tol = self.params.end_snap_tol();

        // Case A: snap to an endpoint of the hit edge if close.
        let snap_node = if dist(hit.pt, self.nodes[hit_edge.u]) < end_tol {
            Some(hit_edge.u)
        } else if dist(hit.pt, self.nodes[hit_edge.v]) < end_tol {
            Some(hit_edge.v)
        } else {
            None
        };

        if let Some(end_n) = snap_node {
            if end_n == tip.node || self.adj[end_n].len() >= 4 {
                return None;
            }
            let target_pt = self.nodes[end_n];
            let snap_water = self.segment_touches_water(p, target_pt);
            let curved = self.trace_path(tip, p, target_pt, curve_share * 0.6, snap_water);
            if self
                .first_crossing(&curved, Some(tip.node), Some(end_n))
                .is_none()
            {
                return Some(ResolvedCrossing {
                    split_target: None,
                    target_node: Some(end_n),
                    target_pt,
                    path: curved,
                });
            }
            let straight = vec![p, target_pt];
            if self
                .first_crossing(&straight, Some(tip.node), Some(end_n))
                .is_none()
            {
                return Some(ResolvedCrossing {
                    split_target: None,
                    target_node: Some(end_n),
                    target_pt,
                    path: straight,
                });
            }
            return None;
        }

        // Case B: split the hit edge cleanly at `hit.pt` by trimming `orig_path` directly at `hit.pt`.
        if hit_edge.u == tip.node || hit_edge.v == tip.node {
            return None;
        }
        let mask_hit = self.grid.mask_at(hit.pt);
        if mask_hit != MASK_DRY
            && !(mask_hit == MASK_COLLAR_DRY && self.params.collar_reach_m > 0.0)
        {
            return None;
        }
        let (trimmed, _) = split_polyline_at_seg(orig_path, hit.cand_seg, hit.pt);
        let trimmed = clean_polyline(&trimmed);
        if trimmed.len() < 2 {
            return None;
        }
        Some(ResolvedCrossing {
            split_target: Some((hit.edge_id, hit.edge_seg, hit.pt)),
            target_node: None,
            target_pt: hit.pt,
            path: trimmed,
        })
    }

    /// Strict planarity check on `path` prior to commit, excluding only shared endpoint touches
    /// at `from_node`, `target_node`, and the single planned split point on `split_target`.
    fn verify_strictly_planar(
        &self,
        path: &[Point],
        from_node: usize,
        target_node: Option<usize>,
        split_target: Option<SplitTarget>,
    ) -> bool {
        let total_len = polyline_length(path);
        let mut s_prefix = 0.0;
        let mut ok = true;
        for w in path.windows(2) {
            let seg_len = dist(w[0], w[1]);
            if seg_len < 1e-9 {
                continue;
            }
            self.seg_grid.query_segment_cells(w[0], w[1], |cell| {
                if !ok {
                    return;
                }
                let Some(bucket) = self.seg_grid.buckets.get(&cell) else {
                    return;
                };
                for &(eid, sidx) in bucket {
                    let e = &self.edges[eid];
                    if !e.active {
                        continue;
                    }
                    let Some((t, hit_pt, collinear)) =
                        seg_intersect(w[0], w[1], e.pts[sidx], e.pts[sidx + 1])
                    else {
                        continue;
                    };
                    let s_along = s_prefix + t * seg_len;
                    if collinear {
                        ok = false;
                        return;
                    }
                    if (e.u == from_node || e.v == from_node) && s_along <= ENDPOINT_EPS {
                        continue;
                    }
                    if let Some(tn) = target_node {
                        if (e.u == tn || e.v == tn) && (total_len - s_along) <= ENDPOINT_EPS {
                            continue;
                        }
                    }
                    if let Some((split_eid, _, split_pt)) = split_target {
                        if eid == split_eid
                            && (total_len - s_along) <= ENDPOINT_EPS
                            && dist(hit_pt, split_pt) <= ENDPOINT_EPS
                        {
                            continue;
                        }
                    }
                    ok = false;
                    return;
                }
            });
            if !ok {
                return false;
            }
            s_prefix += seg_len;
        }
        ok
    }

    /// Exact earliest crossing along `cand` against all active edges in `SegmentGrid`.
    fn first_crossing(
        &self,
        cand: &[Point],
        from_node: Option<usize>,
        to_node: Option<usize>,
    ) -> Option<CrossingHit> {
        let total_len = polyline_length(cand);
        let mut best: Option<CrossingHit> = None;
        let mut s_prefix = 0.0;
        for (cand_seg, w) in cand.windows(2).enumerate() {
            let seg_len = dist(w[0], w[1]);
            if seg_len < 1e-9 {
                continue;
            }
            if let Some(b) = best {
                if s_prefix > b.s_along + 1e-9 {
                    break;
                }
            }
            self.seg_grid.query_segment_cells(w[0], w[1], |cell| {
                if let Some(bucket) = self.seg_grid.buckets.get(&cell) {
                    self.scan_crossing_bucket(
                        bucket, w[0], w[1], cand_seg, s_prefix, seg_len, total_len, from_node,
                        to_node, &mut best,
                    );
                }
            });
            s_prefix += seg_len;
        }
        best
    }

    fn is_shared_endpoint_touch(
        edge: &EdgeRecord,
        from_node: Option<usize>,
        to_node: Option<usize>,
        s_along: f64,
        total_len: f64,
    ) -> bool {
        let at_start = from_node
            .is_some_and(|fn_id| (edge.u == fn_id || edge.v == fn_id) && s_along <= ENDPOINT_EPS);
        let at_end = to_node.is_some_and(|tn_id| {
            (edge.u == tn_id || edge.v == tn_id) && (total_len - s_along) <= ENDPOINT_EPS
        });
        at_start || at_end
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Scanning one spatial bucket checks segment intersection against candidate sub-segment arc-length bounds"
    )]
    fn scan_crossing_bucket(
        &self,
        bucket: &[SegRef],
        a: Point,
        b: Point,
        cand_seg: usize,
        s_prefix: f64,
        seg_len: f64,
        total_len: f64,
        from_node: Option<usize>,
        to_node: Option<usize>,
        best: &mut Option<CrossingHit>,
    ) {
        for &(eid, sidx) in bucket {
            let e = &self.edges[eid];
            if !e.active {
                continue;
            }
            let Some((t, hit_pt, collinear)) = seg_intersect(a, b, e.pts[sidx], e.pts[sidx + 1])
            else {
                continue;
            };
            let s_along = s_prefix + t * seg_len;
            if !collinear
                && Self::is_shared_endpoint_touch(e, from_node, to_node, s_along, total_len)
            {
                continue;
            }
            let hit = CrossingHit {
                edge_id: eid,
                edge_seg: sidx,
                cand_seg,
                s_along,
                pt: hit_pt,
                collinear,
            };
            let better = best.is_none_or(|b| {
                s_along < b.s_along
                    || (s_along == b.s_along && (eid, sidx) < (b.edge_id, b.edge_seg))
            });
            if better {
                *best = Some(hit);
            }
        }
    }

    fn has_acute_incident(&self, node: usize, cand_out_angle: f64) -> bool {
        for &eid in &self.adj[node] {
            let e = &self.edges[eid];
            if !e.active || e.pts.len() < 2 {
                continue;
            }
            let out_ang = if e.u == node {
                heading_between(e.pts[0], e.pts[1])
            } else {
                heading_between(e.pts[e.pts.len() - 1], e.pts[e.pts.len() - 2])
            };
            if angle_diff(cand_out_angle, out_ang).abs() < MIN_ANGLE_RAD {
                return true;
            }
        }
        false
    }

    fn trace_path(
        &self,
        tip: GrowTip,
        a: Point,
        b: Point,
        curve_share: f64,
        crossing_water: bool,
    ) -> Vec<Point> {
        if !tip.back_lane && !crossing_water && tip.axis == AxisRole::Major {
            if let Some(focal) = self.radial_focal {
                return self.circular_arc_trace(a, b, focal);
            }
        }
        self.curve_trace(a, b, curve_share)
    }

    fn circular_arc_trace(&self, a: Point, b: Point, focal: Point) -> Vec<Point> {
        let len = dist(a, b);
        let ra = dist(a, focal);
        let rb = dist(b, focal);
        let min_arc_len = (self.params.cramped_min_m * 0.65).max(1e-2);
        if len < min_arc_len || ra < 8.0 || rb < 8.0 {
            return vec![a, b];
        }
        let ang_a = (a[1] - focal[1]).atan2(a[0] - focal[0]);
        let ang_b = (b[1] - focal[1]).atan2(b[0] - focal[0]);
        let d_ang = angle_diff(ang_a, ang_b);
        if d_ang.abs() < 0.04 || d_ang.abs() > 1.8 {
            return vec![a, b];
        }
        let steps = (len / 12.0).round().clamp(3.0, 5.0) as usize;
        let mut pts = Vec::with_capacity(steps + 1);
        pts.push(a);
        for s in 1..steps {
            let t = s as f64 / steps as f64;
            let ang = ang_a + d_ang * t;
            let r = ra + (rb - ra) * t;
            let cand = [focal[0] + r * ang.cos(), focal[1] + r * ang.sin()];
            if self.is_dry_land_mask(self.grid.mask_at(cand)) {
                pts.push(cand);
            } else {
                pts.push(lerp(a, b, t));
            }
        }
        pts.push(b);
        pts
    }

    fn curve_trace(&self, a: Point, b: Point, curve_share: f64) -> Vec<Point> {
        let len = dist(a, b);
        let min_curve_len = (self.params.cramped_min_m * 0.85).max(1e-2);
        if len < min_curve_len || curve_share <= 1e-4 {
            return vec![a, b];
        }
        let seg_target = (self.params.cramped_min_m * 0.65).clamp(1e-2, 16.0);
        let steps = (len / seg_target).round().clamp(2.0, 7.0) as usize;
        let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let perp = [-dir[1], dir[0]];
        let organic = (1.0 - 1.12 * self.params.effective_order).clamp(0.0, 1.0);
        let lat_cap = if self.params.meander_mult >= 1.05 && self.params.effective_order < 0.48 {
            len * 0.24
        } else {
            len * 0.18
        };
        let max_lat = (len * curve_share * 1.65 * self.params.meander_mult * organic)
            .min(lat_cap)
            .clamp(0.0, lat_cap);
        if max_lat < 1e-2 {
            return vec![a, b];
        }
        let mid = lerp(a, b, 0.5);
        let raw_bow = (self.bend_noise.signed(mid) * 3.2).clamp(-1.0, 1.0);
        let min_arch = if self.params.meander_mult > 1.0 && self.params.effective_order < 0.5 {
            0.28 * (1.0 - 2.0 * self.params.effective_order)
        } else {
            0.0
        };
        let mid_bow = if raw_bow.abs() < min_arch {
            if raw_bow >= 0.0 {
                min_arch
            } else {
                -min_arch
            }
        } else {
            raw_bow
        };

        let probe_off = self.grid.min_cell_m().clamp(1e-2, 12.0);
        let mut pts = Vec::with_capacity(steps + 1);
        pts.push(a);
        for s in 1..steps {
            let t = s as f64 / steps as f64;
            let base = lerp(a, b, t);
            let env = (t * PI).sin();
            let grad = self.grid.gradient_at(base);
            let along_grade = (grad[0] * dir[0] + grad[1] * dir[1]).abs();
            let cross_grade = grad[0] * perp[0] + grad[1] * perp[1];
            let switchback = if along_grade > 0.095 {
                let side = if cross_grade >= 0.0 { -1.0 } else { 1.0 };
                side * ((along_grade - 0.095) * 32.0).min(max_lat * 0.9)
            } else {
                0.0
            };
            let drag_p = self
                .grid
                .drag_at([base[0] + perp[0] * probe_off, base[1] + perp[1] * probe_off]);
            let drag_m = self
                .grid
                .drag_at([base[0] - perp[0] * probe_off, base[1] - perp[1] * probe_off]);
            let eco_push = ((drag_m - drag_p) * 3.5).clamp(-max_lat * 0.6, max_lat * 0.6);
            let local_wave = (self.bend_noise.signed(base) * 2.8).clamp(-1.0, 1.0);
            let n_push = (0.64 * mid_bow + 0.36 * local_wave) * max_lat;
            let offset = (n_push + switchback + eco_push).clamp(-max_lat, max_lat) * env;
            let cand = [base[0] + perp[0] * offset, base[1] + perp[1] * offset];
            let cm = self.grid.mask_at(cand);
            if cm == MASK_DRY || (cm == MASK_COLLAR_DRY && self.params.collar_reach_m > 0.0) {
                pts.push(cand);
            } else {
                pts.push(base);
            }
        }
        pts.push(b);
        pts
    }

    fn evaluate_profile(&self, pts: &[Point]) -> ProfileEval {
        let length_m = polyline_length(pts);
        if pts.len() < 2 || length_m <= 1e-9 {
            return ProfileEval {
                length_m: 0.0,
                max_grade: 0.0,
                crest_cut_m: 0.0,
                has_blocked: true,
                endpoints_dry: false,
                water_span_m: 0.0,
                has_bridgeable_water: false,
                collar_span_m: 0.0,
                ends_in_collar: false,
            };
        }

        let sample_step = self.grid.sample_step_m();
        let h_start = self.grid.height_at(pts[0]);
        let h_end = self.grid.height_at(*pts.last().unwrap());
        let m_start = self.grid.mask_at(pts[0]);
        let m_end = self.grid.mask_at(*pts.last().unwrap());
        let endpoints_dry = matches!(m_start, MASK_DRY | MASK_COLLAR_DRY)
            && matches!(m_end, MASK_DRY | MASK_COLLAR_DRY);
        let ends_in_collar = m_end == MASK_COLLAR_DRY;

        let mut max_grade = (h_end - h_start).abs() / length_m;
        let mut crest_cut_m = 0.0_f64;
        let mut has_blocked = m_start == MASK_BLOCKED
            || m_end == MASK_BLOCKED
            || m_start > MASK_COLLAR_DRY
            || m_end > MASK_COLLAR_DRY;
        let mut water_span_m = 0.0_f64;
        let mut has_bridgeable_water = false;
        let mut collar_span_m = 0.0_f64;

        let mut s_acc = 0.0_f64;
        let mut prev_h = h_start;
        let mut prev_s = 0.0_f64;

        for w in pts.windows(2) {
            let seg_len = dist(w[0], w[1]);
            if seg_len <= 1e-9 {
                continue;
            }
            let subs = ((seg_len / sample_step).ceil() as usize).max(1);
            let sub_len = seg_len / subs as f64;
            for k in 0..subs {
                let mid_pt = lerp(w[0], w[1], (k as f64 + 0.5) / subs as f64);
                let mm = self.grid.mask_at(mid_pt);
                match mm {
                    MASK_DRY => {}
                    MASK_WATER_BRIDGEABLE => {
                        water_span_m += sub_len;
                        has_bridgeable_water = true;
                    }
                    MASK_WATER_FORDABLE => {
                        water_span_m += sub_len;
                    }
                    MASK_COLLAR_DRY => {
                        collar_span_m += sub_len;
                    }
                    _ => has_blocked = true,
                }

                let end_pt = lerp(w[0], w[1], (k + 1) as f64 / subs as f64);
                let em = self.grid.mask_at(end_pt);
                if em == MASK_BLOCKED || em > MASK_COLLAR_DRY {
                    has_blocked = true;
                }
                let s_cur = s_acc + (k + 1) as f64 * sub_len;
                let h_cur = self.grid.height_at(end_pt);
                let ds = (s_cur - prev_s).max(1e-6);
                let local_grade = (h_cur - prev_h).abs() / ds;
                if local_grade > max_grade {
                    max_grade = local_grade;
                }
                let t_lin = (s_cur / length_m).clamp(0.0, 1.0);
                let h_lin = h_start + t_lin * (h_end - h_start);
                let dev = (h_cur - h_lin).abs();
                if dev > crest_cut_m {
                    crest_cut_m = dev;
                }
                prev_h = h_cur;
                prev_s = s_cur;
            }
            s_acc += seg_len;
        }

        ProfileEval {
            length_m,
            max_grade,
            crest_cut_m,
            has_blocked,
            endpoints_dry,
            water_span_m,
            has_bridgeable_water,
            collar_span_m,
            ends_in_collar,
        }
    }

    fn water_crossing_midpoint(&self, path: &[Point]) -> Option<Point> {
        let sub_step = self.grid.sample_step_m();
        let mut sx = 0.0;
        let mut sy = 0.0;
        let mut count = 0usize;
        for w in path.windows(2) {
            let seg_len = dist(w[0], w[1]);
            if seg_len <= 1e-9 {
                continue;
            }
            let subs = ((seg_len / sub_step).ceil() as usize).max(1);
            for k in 0..subs {
                let mid = lerp(w[0], w[1], (k as f64 + 0.5) / subs as f64);
                let m = self.grid.mask_at(mid);
                if m == MASK_WATER_BRIDGEABLE || m == MASK_WATER_FORDABLE {
                    sx += mid[0];
                    sy += mid[1];
                    count += 1;
                }
            }
        }
        if count > 0 {
            Some([sx / count as f64, sy / count as f64])
        } else if !path.is_empty() {
            let first = path[0];
            let last = *path.last().unwrap();
            Some([0.5 * (first[0] + last[0]), 0.5 * (first[1] + last[1])])
        } else {
            None
        }
    }

    fn validate_step_physics(&self, tip: GrowTip, path: &[Point]) -> Option<StepValidation> {
        let eval = self.evaluate_profile(path);
        if eval.has_blocked || !eval.endpoints_dry || eval.length_m < self.params.min_link_length()
        {
            return None;
        }

        let mut flags = 0i32;
        if tip.back_lane {
            flags |= FLAG_BACK_LANE;
        }

        // Collar continuation rules.
        let new_collar_dist_m = if eval.collar_span_m > 0.0 || eval.ends_in_collar {
            if self.params.collar_reach_m <= 0.0 {
                return None;
            }
            let next_dist = tip.collar_dist_m + eval.collar_span_m;
            if next_dist > self.params.collar_reach_m + 1e-6 {
                return None;
            }
            flags |= FLAG_IN_COLLAR;
            if eval.ends_in_collar {
                next_dist
            } else {
                0.0
            }
        } else {
            0.0
        };

        let tier_rule = self.tier_rules[usize::from(tip.tier)];
        let crossed_water = eval.water_span_m > 0.0;

        // Water crossing rules: respect bridge_eligible, ford_max_width_m, bridge_max_span_m,
        // never throw dead-end local bridges across boundary canals into the outer collar, and
        // enforce continuous spacing (~2 block spans) between adjacent water crossings.
        if crossed_water {
            if eval.ends_in_collar {
                return None;
            }
            let min_bridge_spacing = (self.params.block_span_m * 1.95).max(85.0);
            if let Some(cross_mid) = self.water_crossing_midpoint(path) {
                if self
                    .bridge_sites
                    .iter()
                    .any(|&other| dist(cross_mid, other) < min_bridge_spacing)
                {
                    return None;
                }
            }
            if eval.has_bridgeable_water {
                if tier_rule.bridge_eligible && eval.water_span_m <= self.params.bridge_max_span_m {
                    flags |= FLAG_BRIDGE;
                } else {
                    return None;
                }
            } else if eval.water_span_m <= self.params.ford_max_width_m {
                flags |= FLAG_FORD;
            } else if tier_rule.bridge_eligible
                && eval.water_span_m <= self.params.bridge_max_span_m
            {
                flags |= FLAG_BRIDGE;
            } else {
                return None;
            }
        }

        // Tier-accurate grade & stairs rules, with steep-slope step-down from street to lane/stairs.
        let is_stairs = eval.qualifies_for_stairs(tip.tier, &self.params);

        let final_tier = if is_stairs {
            flags |= FLAG_STAIRS;
            TIER_ALLEY
        } else if eval.max_grade <= tier_rule.max_grade {
            tip.tier
        } else if tip.tier == TIER_STREET
            && eval.max_grade <= self.tier_rules[usize::from(TIER_LANE)].max_grade
        {
            TIER_LANE
        } else if tip.tier == TIER_STREET && eval.qualifies_for_stairs(TIER_LANE, &self.params) {
            flags |= FLAG_STAIRS;
            TIER_ALLEY
        } else {
            return None;
        };

        // Intermediate crest grading rules.
        if !is_stairs && !crossed_water {
            if eval.crest_cut_m > self.params.max_grade_cut_m {
                return None;
            }
            if eval.crest_cut_m > GRADE_CREST_TRIGGER_M {
                flags |= FLAG_NEEDS_GRADING;
            }
        }

        let width_m = self.tier_rules[usize::from(final_tier)].width_m;
        Some(StepValidation {
            final_tier,
            width_m,
            length_m: eval.length_m,
            max_grade: eval.max_grade,
            crest_cut_m: eval.crest_cut_m,
            flags,
            new_collar_dist_m,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Enqueuing child tips tracks parent state, collar progress, and dual priority queues"
    )]
    fn enqueue_children(
        &self,
        parent: GrowTip,
        node: usize,
        end_heading: f64,
        new_collar_dist: f64,
        in_collar: bool,
        spine_queue: &mut VecDeque<GrowTip>,
        local_queue: &mut VecDeque<GrowTip>,
    ) {
        let p = self.nodes[node];
        let loc_int = self.grid.intensity_at(p);

        if in_collar {
            if new_collar_dist < self.params.collar_reach_m - self.params.min_link_length() {
                let forward = GrowTip {
                    node,
                    heading: end_heading,
                    axis: parent.axis,
                    tier: parent.tier,
                    depth: parent.depth + 1,
                    stagger_side: -parent.stagger_side,
                    steps_since_branch: parent.steps_since_branch.saturating_add(1),
                    collar_dist_m: new_collar_dist,
                    back_lane: parent.back_lane,
                };
                push_tip(forward, spine_queue, local_queue);
            }
            return;
        }

        if parent.back_lane {
            let forward = GrowTip {
                node,
                heading: end_heading,
                axis: parent.axis,
                tier: TIER_ALLEY,
                depth: parent.depth + 1,
                stagger_side: -parent.stagger_side,
                steps_since_branch: parent.steps_since_branch.saturating_add(1),
                collar_dist_m: 0.0,
                back_lane: true,
            };
            local_queue.push_back(forward);
            return;
        }

        let r_cont = self.draw.unit([p[0] * 0.17, p[1] * 0.17 + 1.0]);
        let cont_odds = match parent.tier {
            0 | 1 => (0.58 + 0.39 * loc_int).clamp(0.45, 0.97),
            2 => (0.48 + 0.48 * loc_int).clamp(0.35, 0.96),
            3 => (0.28 + 0.48 * loc_int).clamp(0.18, 0.78),
            _ => (0.22 + 0.44 * loc_int).clamp(0.14, 0.68),
        };
        if r_cont < cont_odds {
            let next_tier = if parent.tier == 1 && parent.depth >= 6 && loc_int < 0.42 {
                TIER_LANE
            } else {
                parent.tier
            };
            let forward = GrowTip {
                node,
                heading: end_heading,
                axis: parent.axis,
                tier: next_tier,
                depth: parent.depth + 1,
                stagger_side: -parent.stagger_side,
                steps_since_branch: parent.steps_since_branch.saturating_add(1),
                collar_dist_m: 0.0,
                back_lane: false,
            };
            push_tip(forward, spine_queue, local_queue);
        }

        if self.adj[node].len() >= 3 {
            return;
        }
        let r_br = self.draw.unit([p[0] * 0.19, p[1] * 0.19 + 5.0]);
        let r_stag = self.draw.unit([p[0] * 0.23, p[1] * 0.23 + 9.0]);
        let first_boost = if parent.depth == 0 { 0.20 } else { 0.0 };
        let branch_odds = match parent.tier {
            0 | 1 => (0.34 + 0.72 * loc_int + first_boost).clamp(0.20, 0.96),
            2 => (0.26 + 0.74 * loc_int + first_boost).clamp(0.14, 0.90),
            _ => (0.08 + 0.34 * loc_int).clamp(0.05, 0.44),
        };
        if r_br >= branch_odds {
            return;
        }
        let other_axis = parent.axis.flip();
        let (major, minor) = match self.radial_focal {
            Some(focal) if dist(p, focal) > 4.0 => {
                let rad = (p[1] - focal[1]).atan2(p[0] - focal[0]);
                (rad + FRAC_PI_2, rad)
            }
            _ => self.grid.axes_at(p),
        };
        let branch_axis_ang = match other_axis {
            AxisRole::Major => major,
            AxisRole::Minor => minor,
        };
        let stagger = r_stag < self.params.stagger_share || loc_int < 0.36;
        let sides: &[f64] = if stagger {
            &[parent.stagger_side]
        } else {
            &[1.0, -1.0]
        };
        let child_tier = match parent.tier {
            0 => 1,
            1 => {
                if parent.steps_since_branch >= 2 && loc_int >= 0.65 {
                    1
                } else {
                    TIER_LANE
                }
            }
            2 => {
                if loc_int >= 0.32 {
                    TIER_LANE
                } else {
                    TIER_ALLEY
                }
            }
            t => t,
        };
        let axis_pull = (0.28 + 0.56 * self.params.effective_order).clamp(0.28, 0.84);
        for &side in sides {
            let perp = end_heading + side * FRAC_PI_2;
            let aligned = align_heading_to_axis(perp, branch_axis_ang);
            let jitter = self.params.branch_jitter_rad
                * (1.15 - 0.82 * self.params.effective_order)
                * self
                    .draw
                    .signed([p[0] + side * 11.0, p[1] + parent.depth as f64]);
            let child = GrowTip {
                node,
                heading: blend_directed(perp, aligned, axis_pull) + jitter,
                axis: other_axis,
                tier: child_tier,
                depth: parent.depth + 1,
                stagger_side: side,
                steps_since_branch: 0,
                collar_dist_m: 0.0,
                back_lane: false,
            };
            push_tip(child, spine_queue, local_queue);
        }
    }

    /// Pack output buffers, pruning unused degree-0 orphan nodes and guarding i32/f64 bounds.
    fn pack_output(&self) -> Result<PackedNetwork, &'static str> {
        let mut remap: Vec<Option<i32>> = vec![None; self.nodes.len()];
        let mut nodes_xy: Vec<Point> = Vec::new();
        for (old_id, adj_list) in self.adj.iter().enumerate() {
            if adj_list.is_empty() {
                continue;
            }
            let p = self.nodes[old_id];
            if !p[0].is_finite() || !p[1].is_finite() {
                return Err("Non-finite node coordinate");
            }
            let new_id = i32::try_from(nodes_xy.len()).map_err(|_| "Node count exceeds i32")?;
            remap[old_id] = Some(new_id);
            nodes_xy.push(p);
        }

        let active_count = self.edges.iter().filter(|e| e.active).count();
        let mut topology = Vec::with_capacity(active_count);
        let mut offsets = Vec::with_capacity(active_count + 1);
        let mut poly_xy = Vec::new();
        let mut metrics = Vec::with_capacity(active_count);
        offsets.push(0i32);

        for e in &self.edges {
            if !e.active {
                continue;
            }
            let u = remap[e.u].ok_or("Missing remapped start node")?;
            let v = remap[e.v].ok_or("Missing remapped end node")?;
            for &pt in &e.pts {
                if !pt[0].is_finite() || !pt[1].is_finite() {
                    return Err("Non-finite polyline coordinate");
                }
            }
            let metric = [e.width_m, e.length_m, e.max_grade, e.crest_cut_m];
            if metric.iter().any(|m| !m.is_finite()) {
                return Err("Non-finite edge metric");
            }
            topology.push([u, v, i32::from(e.tier), e.parent_fixed_idx, e.flags]);
            poly_xy.extend_from_slice(&e.pts);
            let off =
                i32::try_from(poly_xy.len()).map_err(|_| "Polyline vertex count exceeds i32")?;
            offsets.push(off);
            metrics.push(metric);
        }

        Ok(PackedNetwork {
            nodes_xy,
            edges_topology: topology,
            polyline_offsets: offsets,
            polyline_xy: poly_xy,
            edge_metrics: metrics,
        })
    }
}

fn push_tip(
    tip: GrowTip,
    spine_queue: &mut VecDeque<GrowTip>,
    local_queue: &mut VecDeque<GrowTip>,
) {
    if tip.tier <= 1 {
        spine_queue.push_back(tip);
    } else {
        local_queue.push_back(tip);
    }
}

fn dist2(a: Point, b: Point) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    dx * dx + dy * dy
}

fn dist(a: Point, b: Point) -> f64 {
    dist2(a, b).sqrt()
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn heading_between(a: Point, b: Point) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0])
}

fn angle_diff(a: f64, b: f64) -> f64 {
    let mut d = (b - a) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

fn align_heading_to_axis(heading: f64, axis_angle: f64) -> f64 {
    let d1 = angle_diff(heading, axis_angle).abs();
    let d2 = angle_diff(heading, axis_angle + PI).abs();
    if d1 <= d2 {
        axis_angle
    } else {
        axis_angle + PI
    }
}

fn blend_directed(a: f64, b: f64, t: f64) -> f64 {
    a + t * angle_diff(a, b)
}

fn cross2(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn polyline_length(pts: &[Point]) -> f64 {
    pts.windows(2).map(|w| dist(w[0], w[1])).sum()
}

fn clean_polyline(pts: &[Point]) -> Vec<Point> {
    let mut out = Vec::with_capacity(pts.len());
    for &p in pts {
        if out
            .last()
            .is_none_or(|&prev| dist(prev, p) > VERTEX_DEDUP_EPS)
        {
            out.push(p);
        }
    }
    out
}

fn polyline_has_fold_back(pts: &[Point]) -> bool {
    if pts.len() < 3 {
        return false;
    }
    for w in pts.windows(3) {
        let d1 = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let d2 = [w[2][0] - w[1][0], w[2][1] - w[1][1]];
        let l1 = d1[0].hypot(d1[1]);
        let l2 = d2[0].hypot(d2[1]);
        if l1 > 1e-9 && l2 > 1e-9 {
            let cos_a = (d1[0] * d2[0] + d1[1] * d2[1]) / (l1 * l2);
            if cos_a < -1.0 + 1e-5 {
                return true;
            }
        }
    }
    false
}

/// Decompose a fixed road polyline into open, simple pieces so closed rings (including
/// 3-point folded rings) and self-intersecting polylines ingest with strict planarity.
fn decompose_fixed_road(pts: &[Point]) -> Vec<Vec<Point>> {
    let cleaned = clean_polyline(pts);
    if cleaned.len() < 2 {
        return Vec::new();
    }
    let closed = dist(cleaned[0], *cleaned.last().unwrap()) <= 0.25;
    if polyline_has_fold_back(&cleaned) || polyline_self_intersects(&cleaned) {
        return cleaned.windows(2).map(|w| vec![w[0], w[1]]).collect();
    }
    if !closed {
        return vec![cleaned];
    }
    if cleaned.len() == 3 {
        return vec![vec![cleaned[0], cleaned[1]]];
    }
    let n = cleaned.len() - 1;
    let i1 = (n / 3).max(1);
    let i2 = ((2 * n) / 3).max(i1 + 1).min(n - 1);
    if i1 >= i2 || i2 >= n {
        return cleaned.windows(2).map(|w| vec![w[0], w[1]]).collect();
    }
    vec![
        cleaned[0..=i1].to_vec(),
        cleaned[i1..=i2].to_vec(),
        cleaned[i2..].to_vec(),
    ]
}

fn project_point_on_seg(p: Point, a: Point, b: Point) -> (Point, f64) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 1e-12 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let proj = [a[0] + t * dx, a[1] + t * dy];
    (proj, dist2(p, proj))
}

fn point_to_seg_dist2(p: Point, a: Point, b: Point) -> f64 {
    project_point_on_seg(p, a, b).1
}

/// Parametric `[lo, hi]` overlap interval of segment `c -> d` projected onto `a -> b`.
fn seg_intersect_interval(a: Point, b: Point, c: Point, d: Point) -> (f64, f64) {
    let r = [b[0] - a[0], b[1] - a[1]];
    let r_len2 = r[0] * r[0] + r[1] * r[1];
    if r_len2 < 1e-18 {
        return (0.0, 0.0);
    }
    let t0 = ((c[0] - a[0]) * r[0] + (c[1] - a[1]) * r[1]) / r_len2;
    let t1 = ((d[0] - a[0]) * r[0] + (d[1] - a[1]) * r[1]) / r_len2;
    (t0.min(t1).clamp(0.0, 1.0), t0.max(t1).clamp(0.0, 1.0))
}

/// Exact 2D segment-segment intersection returning `(t_along_ab, intersection_pt, is_collinear_overlap)`.
fn seg_intersect(a: Point, b: Point, c: Point, d: Point) -> Option<(f64, Point, bool)> {
    if a[0].max(b[0]) + INTERSECT_EPS < c[0].min(d[0])
        || c[0].max(d[0]) + INTERSECT_EPS < a[0].min(b[0])
        || a[1].max(b[1]) + INTERSECT_EPS < c[1].min(d[1])
        || c[1].max(d[1]) + INTERSECT_EPS < a[1].min(b[1])
    {
        return None;
    }
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let r_len2 = r[0] * r[0] + r[1] * r[1];
    if r_len2 < 1e-18 {
        return None;
    }
    let denom = cross2(r, s);
    let qp = [c[0] - a[0], c[1] - a[1]];
    let scale = r_len2.sqrt() * (s[0] * s[0] + s[1] * s[1]).sqrt();
    if denom.abs() > 1e-12 * scale.max(1.0) {
        let t = cross2(qp, s) / denom;
        let u = cross2(qp, r) / denom;
        if (-INTERSECT_EPS..=1.0 + INTERSECT_EPS).contains(&t)
            && (-INTERSECT_EPS..=1.0 + INTERSECT_EPS).contains(&u)
        {
            let tc = t.clamp(0.0, 1.0);
            return Some((tc, [a[0] + tc * r[0], a[1] + tc * r[1]], false));
        }
        return None;
    }
    // Nearly parallel / collinear case.
    let perp_dist = cross2(qp, r).abs() / r_len2.sqrt();
    if perp_dist > 1e-6 {
        return None;
    }
    let t0 = ((c[0] - a[0]) * r[0] + (c[1] - a[1]) * r[1]) / r_len2;
    let t1 = ((d[0] - a[0]) * r[0] + (d[1] - a[1]) * r[1]) / r_len2;
    let lo = t0.min(t1).max(0.0);
    let hi = t0.max(t1).min(1.0);
    if hi + INTERSECT_EPS < lo {
        return None;
    }
    let overlap_len = (hi - lo) * r_len2.sqrt();
    let collinear_overlap = overlap_len > ENDPOINT_EPS;
    Some((lo, [a[0] + lo * r[0], a[1] + lo * r[1]], collinear_overlap))
}

fn polyline_self_intersects(pts: &[Point]) -> bool {
    if pts.len() < 4 {
        return false;
    }
    for i in 0..pts.len() - 1 {
        for j in (i + 2)..pts.len() - 1 {
            if seg_intersect(pts[i], pts[i + 1], pts[j], pts[j + 1]).is_some() {
                return true;
            }
        }
    }
    false
}

/// Split polyline `pts` at sub-segment `seg_idx` inserting `split_pt`.
fn split_polyline_at_seg(
    pts: &[Point],
    seg_idx: usize,
    split_pt: Point,
) -> (Vec<Point>, Vec<Point>) {
    let idx = seg_idx.min(pts.len().saturating_sub(2));
    let mut a = pts[..=idx].to_vec();
    if dist(*a.last().unwrap(), split_pt) > VERTEX_DEDUP_EPS {
        a.push(split_pt);
    } else if a.len() >= 2 {
        *a.last_mut().unwrap() = split_pt;
    } else {
        a.push(split_pt);
    }

    let mut b = vec![split_pt];
    for &pt in &pts[idx + 1..] {
        if dist(*b.last().unwrap(), pt) > VERTEX_DEDUP_EPS {
            b.push(pt);
        }
    }
    if b.len() < 2 {
        b.push(*pts.last().unwrap());
    }
    (a, b)
}

fn buf_u8(py: Python<'_>, data: PyBuffer<u8>) -> PyResult<Vec<u8>> {
    if data.dimensions() != 1 || !data.is_c_contiguous() {
        return Err(PyValueError::new_err("Expected a contiguous 1D u8 buffer"));
    }
    data.to_vec(py)
}

fn buf_i32_optional(py: Python<'_>, data: PyBuffer<i32>) -> PyResult<Vec<i32>> {
    if data.dimensions() != 1 || !data.is_c_contiguous() {
        return Err(PyValueError::new_err("Expected a contiguous 1D i32 buffer"));
    }
    if data.item_count() == 0 {
        return Ok(Vec::new());
    }
    data.to_vec(py)
}

fn parse_fixed_roads(
    offsets: &[i32],
    coords: &[f64],
    meta: &[f64],
) -> PyResult<Vec<FixedRoadInput>> {
    let pts = records::<2>(coords)?;
    let metas = records::<4>(meta)?;
    if offsets.is_empty() {
        if !pts.is_empty() || !metas.is_empty() {
            return Err(PyValueError::new_err(
                "fixed_offsets is empty but fixed_coords or fixed_meta is non-empty",
            ));
        }
        return Ok(Vec::new());
    }
    let count = offsets.len() - 1;
    if offsets[0] != 0 || metas.len() != count {
        return Err(PyValueError::new_err(
            "fixed_offsets must start at 0 and match fixed_meta row count",
        ));
    }
    let mut roads = Vec::with_capacity(count);
    for i in 0..count {
        let start = offsets[i];
        let end = offsets[i + 1];
        if start < 0 || end < start || (end as usize) > pts.len() {
            return Err(PyValueError::new_err("Invalid fixed_offsets range"));
        }
        let [tier_f, width_m, max_grade, bridge_f] = metas[i];
        if width_m <= 0.0 || max_grade < 0.0 {
            return Err(PyValueError::new_err(
                "Fixed road width_m must be positive and max_grade nonnegative",
            ));
        }
        let tier = (tier_f.round() as i32).clamp(0, 4) as u8;
        roads.push(FixedRoadInput {
            pts: pts[start as usize..end as usize].to_vec(),
            tier,
            width_m,
            bridge_eligible: bridge_f > 0.5,
        });
    }
    if offsets[count] as usize != pts.len() {
        return Err(PyValueError::new_err(
            "Final fixed_offsets entry must equal fixed_coords vertex count",
        ));
    }
    Ok(roads)
}

fn parse_seeds(raw: &[f64]) -> PyResult<Vec<SeedInput>> {
    let rows = records::<6>(raw)?;
    Ok(rows
        .iter()
        .map(|&[x, y, heading, axis_f, tier_f, stagger]| SeedInput {
            pt: [x, y],
            heading,
            axis: if axis_f < 0.5 {
                AxisRole::Major
            } else {
                AxisRole::Minor
            },
            tier: (tier_f.round() as i32).clamp(0, 4) as u8,
            stagger_side: if stagger >= 0.0 { 1.0 } else { -1.0 },
        })
        .collect())
}

fn parse_tier_rules(raw: &[f64]) -> PyResult<[TierRule; TIER_COUNT]> {
    let rows = records::<4>(raw)?;
    if rows.len() != TIER_COUNT {
        return Err(PyValueError::new_err(
            "Expected 5 tier_rules rows of 4 values each",
        ));
    }
    let mut rules = [TierRule {
        width_m: 1.0,
        max_grade: 0.15,
        curve_share: 0.0,
        bridge_eligible: false,
    }; TIER_COUNT];
    for (i, &[width_m, max_grade, curve_share, bridge_f]) in rows.iter().enumerate() {
        if width_m <= 0.0 || max_grade < 0.0 || curve_share < 0.0 {
            return Err(PyValueError::new_err("Invalid tier_rules values"));
        }
        rules[i] = TierRule {
            width_m,
            max_grade,
            curve_share,
            bridge_eligible: bridge_f > 0.5,
        };
    }
    Ok(rules)
}

/// Batched planar turtle street network growth.
#[pyfunction]
#[pyo3(signature = (
    seed,
    stream,
    grid_bounds,
    grid_shape,
    heights,
    major_angle,
    minor_angle,
    intensity,
    drag,
    allowed_mask,
    fixed_offsets,
    fixed_coords,
    fixed_meta,
    seeds,
    params,
    tier_rules,
    radial_focal = None,
))]
#[expect(
    clippy::too_many_arguments,
    reason = "Batched planar street grower accepts terrain/tensor grids, fixed roads, seeds, parameters, tier rules, and optional radial focal point in one FFI call"
)]
fn grow_street_network<'py>(
    py: Python<'py>,
    seed: u64,
    stream: &str,
    grid_bounds: [f64; 4],
    grid_shape: [usize; 2],
    heights: PyBuffer<f64>,
    major_angle: PyBuffer<f64>,
    minor_angle: PyBuffer<f64>,
    intensity: PyBuffer<f64>,
    drag: PyBuffer<f64>,
    allowed_mask: PyBuffer<u8>,
    fixed_offsets: PyBuffer<i32>,
    fixed_coords: PyBuffer<f64>,
    fixed_meta: PyBuffer<f64>,
    seeds: PyBuffer<f64>,
    params: &Bound<'py, PyTuple>,
    tier_rules: PyBuffer<f64>,
    radial_focal: Option<(f64, f64)>,
) -> PyResult<GrowOutput<'py>> {
    if stream.is_empty() {
        return Err(PyValueError::new_err("stream must not be empty"));
    }
    let focal_pt = match radial_focal {
        Some((fx, fy)) if fx.is_finite() && fy.is_finite() => Some([fx, fy]),
        Some(_) => {
            return Err(PyValueError::new_err(
                "radial_focal coordinates must be finite",
            ));
        }
        None => None,
    };
    let heights = vector(py, heights)?;
    let major_angle = vector(py, major_angle)?;
    let minor_angle = vector(py, minor_angle)?;
    let intensity = vector(py, intensity)?;
    let drag = vector(py, drag)?;
    let allowed_mask = buf_u8(py, allowed_mask)?;
    let fixed_offsets = buf_i32_optional(py, fixed_offsets)?;
    let fixed_coords = optional_vector(py, fixed_coords)?;
    let fixed_meta = optional_vector(py, fixed_meta)?;
    let seeds_raw = optional_vector(py, seeds)?;
    let tier_rules_raw = vector(py, tier_rules)?;

    let grid = GridField::new(
        grid_bounds,
        grid_shape,
        heights,
        major_angle,
        minor_angle,
        intensity,
        drag,
        allowed_mask,
    )?;
    let params = GrowParams::from_py_tuple(params)?;
    let fixed_roads = parse_fixed_roads(&fixed_offsets, &fixed_coords, &fixed_meta)?;
    let seed_inputs = parse_seeds(&seeds_raw)?;
    let tier_rules = parse_tier_rules(&tier_rules_raw)?;

    let packed = py
        .detach(|| {
            let mut graph = PlanarGraph::new(&grid, params, tier_rules, focal_pt, seed, stream);
            graph.ingest_fixed_roads(&fixed_roads);
            graph.run(&seed_inputs);
            graph.pack_output()
        })
        .map_err(PyValueError::new_err)?;

    Ok((
        PyBytes::new(py, bytemuck::cast_slice(&packed.nodes_xy)),
        PyBytes::new(py, bytemuck::cast_slice(&packed.edges_topology)),
        PyBytes::new(py, bytemuck::cast_slice(&packed.polyline_offsets)),
        PyBytes::new(py, bytemuck::cast_slice(&packed.polyline_xy)),
        PyBytes::new(py, bytemuck::cast_slice(&packed.edge_metrics)),
    ))
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(grow_street_network, m)?)?;
    Ok(())
}
