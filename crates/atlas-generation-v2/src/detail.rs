//! Spatial resolution field (`DetailMap`) concentrating dyadic `2×..=32×` refinement
//! inside telescoping bands around narrow, high-curvature physical triggers while keeping
//! broad ocean and plain interiors at `1×` base spacing.
//!
//! Because triggers (jagged coasts, straits, terrane contacts, fault/suture belts,
//! escarpments, crater rims, and river channels) are 1D curves or rings, each dyadic
//! octave `k` (`h_k = base_m / 2^k`) narrows its physical half-width proportionally to
//! `h_k` (`w_k = BAND_CELLS * h_k`). Since `0.5 * BAND_CELLS > sqrt(2)`, the 1-Lipschitz
//! distance bound guarantees `2:1` quadtree balance across all cardinal, diagonal, and
//! cylindrical-seam neighbours in a single top-down pass, and keeps total refined cell
//! count `O(M)` linear in the adaptive multiplier `M = 2^L` rather than `O(M²)`.
pub(crate) mod leaves;

use crate::scale::WorldFrame;
use crate::spatial::{trace_paths, xy, Point};
use atlas_map::{spatial::BoundsIndex, Bounds, Geometry};
use serde::{Deserialize, Serialize};

/// Half-width of each dyadic octave's band in units of that octave's own cell size `h_k`.
/// Chosen `> 2 * sqrt(2) ≈ 2.828` so `R_k - R_{k+1} >= 0.5 * BAND_CELLS * h_k > sqrt(2) * h_k`,
/// guaranteeing `2:1` balance across 8-connected neighbours by the triangle inequality.
const BAND_CELLS: f64 = 3.1;

/// Highest adaptive octave depth (`2^5 = 32×`).
pub const MAX_ADAPTIVE_OCTAVES: u8 = 5;

const INTERNAL_BIT: u32 = 1 << 31;

/// A physical feature requesting localized dyadic resolution refinement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DetailTrigger {
    /// Filled radial feature (volcanic cone, small crater, Veil tear, authored height anchor).
    Disc {
        center: Point,
        radius_m: f64,
        max_octaves: u8,
    },
    /// Impact crater or large caldera: refines the full bowl + ejecta apron up to `4×`
    /// (`octave <= 2`), then telescopes onto the steep crater rim and central peak at
    /// `8×..=32×` so large craters never fill tens of thousands of km² with sub-km cells.
    Crater {
        center: Point,
        radius_m: f64,
        max_octaves: u8,
    },
    /// 1D curve or polyline (coastline, strait, terrane contact, fault/suture trace,
    /// escarpment crest, river reach, lake shore, glacial trough).
    Path {
        points: Vec<Point>,
        extra_half_width_m: f64,
        max_octaves: u8,
    },
}

impl DetailTrigger {
    pub fn disc(center: Point, radius_m: f64) -> Self {
        Self::Disc {
            center,
            radius_m: radius_m.max(0.),
            max_octaves: MAX_ADAPTIVE_OCTAVES,
        }
    }

    pub fn crater(center: Point, radius_m: f64) -> Self {
        Self::Crater {
            center,
            radius_m: radius_m.max(0.),
            max_octaves: MAX_ADAPTIVE_OCTAVES,
        }
    }

    pub fn path(points: Vec<Point>, extra_half_width_m: f64) -> Self {
        Self::Path {
            points,
            extra_half_width_m: extra_half_width_m.max(0.),
            max_octaves: MAX_ADAPTIVE_OCTAVES,
        }
    }

    /// Extract 1D polyline/boundary path triggers from any line or polygon `Geometry`.
    pub fn from_geometry(
        geometry: &Geometry,
        extra_half_width_m: f64,
        max_octaves: u8,
    ) -> Vec<Self> {
        let mut out = Vec::new();
        match geometry {
            Geometry::Polygon { coordinates } => {
                for ring in coordinates {
                    let pts: Vec<Point> = ring.iter().copied().map(xy).collect();
                    if pts.len() >= 2 {
                        out.push(Self::Path {
                            points: pts,
                            extra_half_width_m: extra_half_width_m.max(0.),
                            max_octaves,
                        });
                    }
                }
            }
            Geometry::MultiPolygon { coordinates } => {
                for poly in coordinates {
                    for ring in poly {
                        let pts: Vec<Point> = ring.iter().copied().map(xy).collect();
                        if pts.len() >= 2 {
                            out.push(Self::Path {
                                points: pts,
                                extra_half_width_m: extra_half_width_m.max(0.),
                                max_octaves,
                            });
                        }
                    }
                }
            }
            other => {
                for path in trace_paths(other) {
                    let pts: Vec<Point> = path.into_iter().map(xy).collect();
                    if pts.len() >= 2 {
                        out.push(Self::Path {
                            points: pts,
                            extra_half_width_m: extra_half_width_m.max(0.),
                            max_octaves,
                        });
                    }
                }
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug)]
struct QuadNode {
    children: [u32; 4],
    max_level: u8,
}

#[derive(Clone, Copy)]
enum Prim {
    Disc {
        center: Point,
        radius_m: f64,
        max_octaves: u8,
    },
    Crater {
        center: Point,
        radius_m: f64,
        max_octaves: u8,
    },
    Seg {
        a: Point,
        b: Point,
        extra_m: f64,
        max_octaves: u8,
    },
}

impl Prim {
    fn max_octaves(self, cap: u8) -> u8 {
        match self {
            Self::Disc { max_octaves, .. }
            | Self::Crater { max_octaves, .. }
            | Self::Seg { max_octaves, .. } => max_octaves.min(cap),
        }
    }

    fn outer_bounds(self, base_m: f64, cap: u8) -> Option<Bounds> {
        if self.max_octaves(cap) == 0 {
            return None;
        }
        let h1 = 0.5 * base_m;
        let pad = BAND_CELLS * h1 + base_m;
        Some(match self {
            Self::Disc {
                center, radius_m, ..
            } => Bounds(
                center[0] - radius_m - pad,
                center[1] - radius_m - pad,
                center[0] + radius_m + pad,
                center[1] + radius_m + pad,
            ),
            Self::Crater {
                center, radius_m, ..
            } => {
                let r = 1.35 * radius_m + pad;
                Bounds(center[0] - r, center[1] - r, center[0] + r, center[1] + r)
            }
            Self::Seg { a, b, extra_m, .. } => {
                let r = extra_m + pad;
                Bounds(
                    a[0].min(b[0]) - r,
                    a[1].min(b[1]) - r,
                    a[0].max(b[0]) + r,
                    a[1].max(b[1]) + r,
                )
            }
        })
    }

    /// True if a cell centred at `c` with circumradius `circum_m` reaches octave `target`
    /// (`1..=5`), where `h_target = base_m / 2^target`.
    fn reaches(self, c: Point, circum_m: f64, target: u8, base_m: f64, cap: u8) -> bool {
        if target == 0 || target > self.max_octaves(cap) {
            return false;
        }
        let h_k = base_m / f64::from(1_u32 << target);
        let band = BAND_CELLS * h_k + circum_m;
        let decay = 0.5_f64.powi(i32::from(target) - 1);
        match self {
            Self::Disc {
                center, radius_m, ..
            } => {
                let r = radius_m * 0.5_f64.powi((i32::from(target) - 2).max(0)) + band;
                dist2(c, center) <= r * r
            }
            Self::Crater {
                center, radius_m, ..
            } => {
                let d = dist2(c, center).sqrt();
                if target <= 2 {
                    d <= 1.35 * radius_m + band
                } else {
                    let rim = (d - radius_m).abs() <= 0.16 * radius_m * decay * 2. + band;
                    let peak = d <= 0.22 * radius_m + band;
                    rim || peak
                }
            }
            Self::Seg { a, b, extra_m, .. } => {
                let r = extra_m * decay + band;
                point_seg_dist2(c, a, b) <= r * r
            }
        }
    }
}

/// World-coordinate `2:1`-balanced dyadic resolution field (`h(p) ∈ [base_m / M, base_m]`).
#[derive(Clone, Debug)]
pub struct DetailMap {
    world: WorldFrame,
    frame: Bounds,
    base_m: f64,
    max_octaves: u8,
    cols: usize,
    rows: usize,
    step: Point,
    roots: Vec<u32>,
    nodes: Vec<QuadNode>,
    triggers: Vec<DetailTrigger>,
}

fn decimate_triggers(triggers: Vec<DetailTrigger>, min_seg: f64) -> Vec<DetailTrigger> {
    let min_d2 = min_seg * min_seg;
    triggers
        .into_iter()
        .map(|t| match t {
            DetailTrigger::Path {
                points,
                extra_half_width_m,
                max_octaves,
            } if points.len() > 3 => {
                let mut kept = Vec::with_capacity(points.len());
                kept.push(points[0]);
                for &pt in &points[1..points.len() - 1] {
                    let prev = *kept.last().expect("non-empty");
                    let (dx, dy) = (pt[0] - prev[0], pt[1] - prev[1]);
                    if dx * dx + dy * dy >= min_d2 {
                        kept.push(pt);
                    }
                }
                kept.push(*points.last().expect("non-empty"));
                DetailTrigger::Path {
                    points: kept,
                    extra_half_width_m,
                    max_octaves,
                }
            }
            other => other,
        })
        .collect()
}

impl DetailMap {
    /// Uniform `1×` detail map with no localized triggers.
    pub fn uniform(frame: Bounds, base_m: f64) -> Self {
        Self::build(
            WorldFrame {
                bounds: frame,
                geography: None,
            },
            frame,
            base_m,
            1,
            vec![],
        )
    }

    /// Build a `2:1`-balanced quadtree resolution field for `multiplier` (`1, 2, 4, 8, 16, 32`).
    pub fn build(
        world: WorldFrame,
        frame: Bounds,
        base_m: f64,
        multiplier: u8,
        triggers: Vec<DetailTrigger>,
    ) -> Self {
        let base_m = base_m.max(0.1);
        let m = multiplier.clamp(1, 32).next_power_of_two().min(32);
        let max_octaves = (m.ilog2() as u8).min(MAX_ADAPTIVE_OCTAVES);
        let w = (frame.2 - frame.0).max(base_m);
        let h = (frame.3 - frame.1).max(base_m);
        let cols = (w / base_m).ceil().max(1.) as usize;
        let rows = (h / base_m).ceil().max(1.) as usize;
        let step = [w / cols as f64, h / rows as f64];
        let min_seg = (base_m / f64::from(m) * 0.65).max(1.);
        let triggers = decimate_triggers(triggers, min_seg);
        let mut map = Self {
            world,
            frame,
            base_m,
            max_octaves,
            cols,
            rows,
            step,
            roots: vec![0; cols * rows],
            nodes: Vec::new(),
            triggers,
        };
        if max_octaves > 0 && !map.triggers.is_empty() {
            map.populate();
        }
        map
    }

    /// Return a new `DetailMap` incorporating additional downstream triggers (e.g. from
    /// `Ice` or `WaterNetwork` via `SurfaceChange::Detail`).
    pub fn with_triggers(&self, extra: &[DetailTrigger]) -> Self {
        if extra.is_empty() || self.max_octaves == 0 {
            return self.clone();
        }
        let mut all = self.triggers.clone();
        all.extend_from_slice(extra);
        Self::build(self.world, self.frame, self.base_m, self.multiplier(), all)
    }

    pub fn frame(&self) -> Bounds {
        self.frame
    }

    pub fn base_m(&self) -> f64 {
        self.base_m
    }

    pub fn multiplier(&self) -> u8 {
        1_u8 << self.max_octaves
    }

    pub fn max_octaves(&self) -> u8 {
        self.max_octaves
    }

    pub fn finest_m(&self) -> f64 {
        self.base_m / f64::from(self.multiplier())
    }

    pub fn triggers(&self) -> &[DetailTrigger] {
        &self.triggers
    }

    /// Discrete dyadic octave (`0..=max_octaves`) of the quadtree leaf containing `p`.
    pub fn octave_at(&self, p: Point) -> u8 {
        if self.max_octaves == 0 {
            return 0;
        }
        let q = self.normalize_point(p);
        let cx = (((q[0] - self.frame.0) / self.step[0]).floor() as isize)
            .clamp(0, self.cols as isize - 1) as usize;
        let cy = (((q[1] - self.frame.1) / self.step[1]).floor() as isize)
            .clamp(0, self.rows as isize - 1) as usize;
        let mut entry = self.roots[cy * self.cols + cx];
        let mut b = self.root_bounds(cx, cy);
        while (entry & INTERNAL_BIT) != 0 {
            let idx = (entry & !INTERNAL_BIT) as usize;
            let mx = 0.5 * (b.0 + b.2);
            let my = 0.5 * (b.1 + b.3);
            let qx = usize::from(q[0] >= mx);
            let qy = usize::from(q[1] >= my);
            b = child_bounds(b, mx, my, qx, qy);
            entry = self.nodes[idx].children[qy * 2 + qx];
        }
        entry as u8
    }

    /// Smoothly graded local reading spacing in metres (`finest_m..=base_m`) at `p`.
    pub fn at(&self, p: Point) -> f64 {
        if self.max_octaves == 0 || self.nodes.is_empty() {
            return self.base_m;
        }
        let oct = self.octave_at(p);
        let h_local = self.base_m / f64::from(1_u32 << oct);
        let d = 0.45 * h_local;
        let mut sum_oct = f64::from(oct) * 2.0;
        for offset in [[-d, -d], [d, -d], [-d, d], [d, d]] {
            sum_oct += 0.5 * f64::from(self.octave_at([p[0] + offset[0], p[1] + offset[1]]));
        }
        let blended = (sum_oct / 4.0).clamp(0., f64::from(self.max_octaves));
        self.base_m * 2.0_f64.powf(-blended)
    }

    /// Finest spacing (`finest_m..=base_m`) present anywhere inside `window`.
    pub fn finest_in(&self, window: Bounds) -> f64 {
        if self.max_octaves == 0 || self.nodes.is_empty() {
            return self.base_m;
        }
        let x0 = (((window.0 - self.frame.0) / self.step[0]).floor() as isize)
            .clamp(0, self.cols as isize - 1) as usize;
        let x1 = (((window.2 - self.frame.0) / self.step[0]).floor() as isize)
            .clamp(0, self.cols as isize - 1) as usize;
        let y0 = (((window.1 - self.frame.1) / self.step[1]).floor() as isize)
            .clamp(0, self.rows as isize - 1) as usize;
        let y1 = (((window.3 - self.frame.1) / self.step[1]).floor() as isize)
            .clamp(0, self.rows as isize - 1) as usize;
        let mut best = 0_u8;
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                let entry = self.roots[cy * self.cols + cx];
                best = best.max(self.max_octave_in(entry, self.root_bounds(cx, cy), window, best));
                if best == self.max_octaves {
                    return self.finest_m();
                }
            }
        }
        self.base_m / f64::from(1_u32 << best)
    }

    /// Total leaf count in the quadtree (for diagnostics and `O(M)` scaling checks).
    pub fn leaf_count(&self) -> usize {
        self.cols * self.rows + self.nodes.len() * 3
    }

    fn normalize_point(&self, mut p: Point) -> Point {
        if let Some(w) = self.world.width() {
            if w > 0. {
                p[0] = self.world.bounds.0 + (p[0] - self.world.bounds.0).rem_euclid(w);
            }
        }
        p
    }

    fn root_bounds(&self, cx: usize, cy: usize) -> Bounds {
        let x0 = self.frame.0 + cx as f64 * self.step[0];
        let y0 = self.frame.1 + cy as f64 * self.step[1];
        Bounds(x0, y0, x0 + self.step[0], y0 + self.step[1])
    }

    fn max_octave_in(&self, entry: u32, b: Bounds, window: Bounds, current_best: u8) -> u8 {
        if b.2 < window.0 || window.2 < b.0 || b.3 < window.1 || window.3 < b.1 {
            return 0;
        }
        if (entry & INTERNAL_BIT) == 0 {
            return entry as u8;
        }
        let node = self.nodes[(entry & !INTERNAL_BIT) as usize];
        if node.max_level <= current_best {
            return current_best;
        }
        let mx = 0.5 * (b.0 + b.2);
        let my = 0.5 * (b.1 + b.3);
        let mut best = current_best;
        for qy in 0..2 {
            for qx in 0..2 {
                let cb = child_bounds(b, mx, my, qx, qy);
                best = best.max(self.max_octave_in(node.children[qy * 2 + qx], cb, window, best));
            }
        }
        best
    }

    fn populate(&mut self) {
        let (prims, index) = collect_primitives(
            &self.triggers,
            self.world,
            self.frame,
            self.base_m,
            self.max_octaves,
        );
        if prims.is_empty() {
            return;
        }
        let mut hits = Vec::new();
        let mut nodes = Vec::new();
        for cy in 0..self.rows {
            for cx in 0..self.cols {
                let b = self.root_bounds(cx, cy);
                index.query_into(b, &mut hits);
                if hits.is_empty() {
                    continue;
                }
                let local: Vec<usize> = hits.clone();
                let (entry, _) = build_cell(
                    b,
                    0,
                    self.max_octaves,
                    self.base_m,
                    &prims,
                    &local,
                    &mut nodes,
                );
                self.roots[cy * self.cols + cx] = entry;
            }
        }
        self.nodes = nodes;
    }
}

fn child_bounds(b: Bounds, mx: f64, my: f64, qx: usize, qy: usize) -> Bounds {
    let (x0, x1) = if qx == 0 { (b.0, mx) } else { (mx, b.2) };
    let (y0, y1) = if qy == 0 { (b.1, my) } else { (my, b.3) };
    Bounds(x0, y0, x1, y1)
}

#[allow(clippy::too_many_arguments)]
fn build_cell(
    b: Bounds,
    level: u8,
    cap: u8,
    base_m: f64,
    prims: &[Prim],
    candidates: &[usize],
    nodes: &mut Vec<QuadNode>,
) -> (u32, u8) {
    if level >= cap {
        return (u32::from(level), level);
    }
    let next = level + 1;
    let c = [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)];
    let circum = 0.5 * (b.2 - b.0).hypot(b.3 - b.1);
    let active: Vec<usize> = candidates
        .iter()
        .copied()
        .filter(|&i| prims[i].reaches(c, circum, next, base_m, cap))
        .collect();
    if active.is_empty() {
        return (u32::from(level), level);
    }
    let mx = c[0];
    let my = c[1];
    let mut children = [0_u32; 4];
    let mut max_level = next;
    for qy in 0..2 {
        for qx in 0..2 {
            let cb = child_bounds(b, mx, my, qx, qy);
            let (ce, cm) = build_cell(cb, next, cap, base_m, prims, &active, nodes);
            children[qy * 2 + qx] = ce;
            max_level = max_level.max(cm);
        }
    }
    let idx = nodes.len() as u32;
    nodes.push(QuadNode {
        children,
        max_level,
    });
    (INTERNAL_BIT | idx, max_level)
}

fn collect_primitives(
    triggers: &[DetailTrigger],
    world: WorldFrame,
    frame: Bounds,
    base_m: f64,
    cap: u8,
) -> (Vec<Prim>, BoundsIndex) {
    let mut prims = Vec::new();
    let mut index = BoundsIndex::default();
    let shifts: &[f64] = match world.width() {
        Some(w) if w > 0. => &[-w, 0., w],
        _ => &[0.],
    };
    let mut push_prim = |prim: Prim| {
        let Some(ob) = prim.outer_bounds(base_m, cap) else {
            return;
        };
        if ob.2 >= frame.0 && frame.2 >= ob.0 && ob.3 >= frame.1 && frame.3 >= ob.1 {
            index.push(ob);
            prims.push(prim);
        }
    };
    for t in triggers {
        match t {
            DetailTrigger::Disc {
                center,
                radius_m,
                max_octaves,
            } => {
                for &dx in shifts {
                    push_prim(Prim::Disc {
                        center: [center[0] + dx, center[1]],
                        radius_m: *radius_m,
                        max_octaves: *max_octaves,
                    });
                }
            }
            DetailTrigger::Crater {
                center,
                radius_m,
                max_octaves,
            } => {
                for &dx in shifts {
                    push_prim(Prim::Crater {
                        center: [center[0] + dx, center[1]],
                        radius_m: *radius_m,
                        max_octaves: *max_octaves,
                    });
                }
            }
            DetailTrigger::Path {
                points,
                extra_half_width_m,
                max_octaves,
            } => {
                emit_path_segments(
                    points,
                    *extra_half_width_m,
                    *max_octaves,
                    world,
                    shifts,
                    &mut push_prim,
                );
            }
        }
    }
    (prims, index)
}

fn emit_path_segments(
    points: &[Point],
    extra_m: f64,
    max_octaves: u8,
    world: WorldFrame,
    shifts: &[f64],
    push_prim: &mut impl FnMut(Prim),
) {
    let wrap_jump = world.width().map_or(f64::INFINITY, |w| 0.5 * w);
    for w in points.windows(2) {
        let (a, mut b) = (w[0], w[1]);
        if (b[0] - a[0]).abs() > wrap_jump {
            b[0] = a[0] + world.dx(b[0] - a[0]);
        }
        if a == b {
            continue;
        }
        for &dx in shifts {
            push_prim(Prim::Seg {
                a: [a[0] + dx, a[1]],
                b: [b[0] + dx, b[1]],
                extra_m,
                max_octaves,
            });
        }
    }
}

fn dist2(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

fn point_seg_dist2(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0. {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    } else {
        0.
    };
    (p[0] - (a[0] + t * dx)).powi(2) + (p[1] - (a[1] + t * dy)).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scale::Geography;

    #[test]
    fn quadtree_reaches_configured_multiplier_remains_balanced_across_seam_and_scales_linearly() {
        let frame = Bounds(0., 0., 1_600_000., 800_000.);
        let world = WorldFrame {
            bounds: frame,
            geography: Some(Geography::default()),
        };
        let base_m = 20_000.;
        // A river crossing the cylindrical seam and an impact crater in the interior.
        let triggers = vec![
            DetailTrigger::path(
                vec![
                    [1_560_000., 400_000.],
                    [40_000., 420_000.],
                    [500_000., 360_000.],
                ],
                0.,
            ),
            DetailTrigger::crater([950_000., 450_000.], 80_000.),
        ];

        let d4 = DetailMap::build(world, frame, base_m, 4, triggers.clone());
        let d8 = DetailMap::build(world, frame, base_m, 8, triggers.clone());
        let d16 = DetailMap::build(world, frame, base_m, 16, triggers.clone());
        let d32 = DetailMap::build(world, frame, base_m, 32, triggers);

        // Quiet ocean/plain far from triggers stays at 1x base_m.
        assert!((d16.at([900_000., 100_000.]) - base_m).abs() < 1e-6);
        // Right on the river channel and crater rim, resolution reaches base_m / M.
        assert!((d4.at([250_000., 392_000.]) - base_m / 4.).abs() < 1_000.);
        assert!((d8.at([250_000., 392_000.]) - base_m / 8.).abs() < 600.);
        assert!((d16.at([250_000., 392_000.]) - base_m / 16.).abs() < 350.);
        assert!((d32.at([1_030_000., 450_000.]) - base_m / 32.).abs() < 250.);

        // Telescoping bands scale O(M) linearly rather than O(M^2) quadratically:
        // going 4x -> 16x (4x multiplier ratio, 16x area density ratio) grows leaves < 4.5x.
        let ratio = d16.leaf_count() as f64 / d4.leaf_count() as f64;
        assert!(
            ratio < 4.5,
            "telescoping dyadic leaves should scale O(M), got 16x/4x leaf ratio = {ratio:.2}"
        );

        // Verify strict 2:1 octave balance across adjacent fine probes, including the x=0/1600km seam.
        let step = d16.finest_m();
        for iy in 0..80 {
            let y = 320_000. + iy as f64 * step * 2.;
            for ix in -12..=12_i32 {
                let x = ix as f64 * step;
                let a = d16.octave_at([x, y]);
                let b = d16.octave_at([x + step, y]);
                let c = d16.octave_at([x, y + step]);
                assert!(
                    a.abs_diff(b) <= 1 && a.abs_diff(c) <= 1,
                    "2:1 balance violated near ({x}, {y}): a={a} b={b} c={c}"
                );
            }
        }
    }
}
