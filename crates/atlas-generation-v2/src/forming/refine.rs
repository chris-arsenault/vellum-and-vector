//! Dyadic sub-cell refinement for `forming::level` contours and `forming::form` place
//! borders inside [`DetailMap`] trigger bands.
//!
//! Coarse interior squares emit a single quad with zero sub-sampling. Interface squares
//! inside a fine `DetailMap` band subdivide onto a power-of-two bilinear sub-grid whose
//! four outer sides coalesce to canonical 1D knot profiles keyed solely by `(lo, hi)`
//! coarse endpoint indices, so neighbouring squares of any resolution (including `1x` and
//! triple-junction squares) share bit-for-bit identical half-edges with zero T-vertices,
//! slits, or overlaps.
use super::grow::Grown;
use super::lattice::Lattice;
use super::outline::square;
use super::{SeedFavour, Style};
use crate::detail::DetailMap;
use crate::hydrology::Outline;
use crate::spatial::{mix, smooth, Point};
use atlas_map::Bounds;
use std::collections::BTreeMap;

const MAX_LEVEL_SUB: usize = 8;
const MAX_PLACE_SUB: usize = 4;

type PointKey = (u64, u64);

fn point_key(p: Point) -> PointKey {
    ((p[0] + 0.).to_bits(), (p[1] + 0.).to_bits())
}

fn next_pow2_sub(raw: f64, cap: usize) -> usize {
    if raw <= 1.15 {
        return 1;
    }
    (raw.round().max(2.) as usize).next_power_of_two().min(cap)
}

fn seg_bounds(a: Point, b: Point) -> Bounds {
    Bounds(
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[0].max(b[0]),
        a[1].max(b[1]),
    )
}

fn quad_bounds(c: [Point; 4]) -> Bounds {
    let mut b = Bounds(c[0][0], c[0][1], c[0][0], c[0][1]);
    for p in &c[1..] {
        b.0 = b.0.min(p[0]);
        b.1 = b.1.min(p[1]);
        b.2 = b.2.max(p[0]);
        b.3 = b.3.max(p[1]);
    }
    b
}

fn edge_intervals(detail: &DetailMap, a: Point, b: Point, base_step: f64, cap: usize) -> usize {
    let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(base_step * 0.5);
    let finest = detail.finest_in(seg_bounds(a, b)).max(1e-3);
    if finest >= base_step * 0.85 {
        return 1;
    }
    next_pow2_sub(len / finest, cap)
}

fn quad_intervals(detail: &DetailMap, corners: [Point; 4], base_step: f64, cap: usize) -> usize {
    let finest = detail.finest_in(quad_bounds(corners)).max(1e-3);
    let mut n = if finest >= base_step * 0.85 {
        1
    } else {
        next_pow2_sub(base_step / finest, cap)
    };
    for k in 0..4 {
        n = n.max(edge_intervals(
            detail,
            corners[k],
            corners[(k + 1) % 4],
            base_step,
            cap,
        ));
    }
    n
}

fn canonical_edge_pt(pa: Point, pb: Point, a: usize, b: usize, u: f64) -> Point {
    if u <= 0. {
        return pa;
    }
    if u >= 1. {
        return pb;
    }
    let (p, q, t) = if a < b { (pa, pb, u) } else { (pb, pa, 1. - u) };
    [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]
}

fn sub_grid_points(corners: [Point; 4], ids: [usize; 4], n_q: usize) -> Vec<Point> {
    let stride = n_q + 1;
    let mut pts = vec![[0., 0.]; stride * stride];
    for iy in 1..n_q {
        let v = iy as f64 / n_q as f64;
        let left = canonical_edge_pt(corners[0], corners[3], ids[0], ids[3], v);
        let right = canonical_edge_pt(corners[1], corners[2], ids[1], ids[2], v);
        for ix in 1..n_q {
            let u = ix as f64 / n_q as f64;
            pts[iy * stride + ix] = [mix(left[0], right[0], u), mix(left[1], right[1], u)];
        }
    }
    for k in 0..=n_q {
        let t = k as f64 / n_q as f64;
        pts[k] = canonical_edge_pt(corners[0], corners[1], ids[0], ids[1], t);
        pts[n_q * stride + k] = canonical_edge_pt(corners[3], corners[2], ids[3], ids[2], t);
        pts[k * stride] = canonical_edge_pt(corners[0], corners[3], ids[0], ids[3], t);
        pts[k * stride + n_q] = canonical_edge_pt(corners[1], corners[2], ids[1], ids[2], t);
    }
    pts
}

fn nonzero(v: f64, scale: f64) -> f64 {
    let eps = 1e-12 * scale.max(1.);
    if v.abs() < eps {
        -eps
    } else {
        v
    }
}

/// Canonical linear interpolation along coarse edge `(a, b)` that yields identical values
/// regardless of traversal direction and never lands on exact `0.0`.
fn canonical_linear_edge(a: usize, b: usize, va: f64, vb: f64, n_q: usize) -> Vec<f64> {
    let (v_lo, v_hi, rev) = if a < b {
        (va, vb, false)
    } else {
        (vb, va, true)
    };
    let scale = v_lo.abs().max(v_hi.abs());
    (0..=n_q)
        .map(|k| {
            let kf = if rev { n_q - k } else { k };
            if kf == 0 {
                return v_lo;
            }
            if kf == n_q {
                return v_hi;
            }
            nonzero(mix(v_lo, v_hi, kf as f64 / n_q as f64), scale)
        })
        .collect()
}

fn upsample_1d(knots: &[f64], target_n: usize, reverse: bool) -> Vec<f64> {
    let base_n = (knots.len() - 1).max(1);
    let step = (target_n / base_n).max(1);
    let scale = knots.iter().fold(0.0_f64, |m, &v| m.max(v.abs()));
    (0..=target_n)
        .map(|k| {
            let kf = if reverse { target_n - k } else { k };
            if target_n.is_multiple_of(base_n) && kf.is_multiple_of(step) {
                return knots[(kf / step).min(base_n)];
            }
            let u = kf as f64 / target_n as f64;
            let pos = (u * base_n as f64).clamp(0., base_n as f64);
            let idx = (pos.floor() as usize).min(base_n.saturating_sub(1));
            let frac = pos - idx as f64;
            nonzero(mix(knots[idx], knots[idx + 1], frac), scale)
        })
        .collect()
}

struct SubGrid<'a> {
    ids: [usize; 4],
    n_q: usize,
    /// Canonical knot counts on `[bottom (0->1), right (1->2), top (3->2), left (0->3)]`.
    side_n: [usize; 4],
    pts: &'a [Point],
    vals: &'a [f64],
    owners: &'a [Option<u32>],
}

struct LevelEdge {
    crosses: bool,
    knots: Vec<f64>,
}

pub(super) struct AdaptiveLevel<'a> {
    mesh: &'a Lattice,
    values: &'a [f64],
    detail: &'a DetailMap,
    field: &'a dyn Fn(Point) -> Result<f64, String>,
    level: f64,
    sign: f64,
    active_quads: Vec<bool>,
    edge_n: BTreeMap<(usize, usize), usize>,
    edges: BTreeMap<(usize, usize), LevelEdge>,
}

impl<'a> AdaptiveLevel<'a> {
    pub fn new(
        mesh: &'a Lattice,
        values: &'a [f64],
        detail: &'a DetailMap,
        field: &'a dyn Fn(Point) -> Result<f64, String>,
        (level, sign): (f64, f64),
    ) -> Self {
        let topo = classify_level_topology(mesh, detail);
        Self {
            mesh,
            values,
            detail,
            field,
            level,
            sign,
            active_quads: topo.active_quads,
            edge_n: topo.edge_n,
            edges: BTreeMap::new(),
        }
    }

    fn eval(&self, p: Point) -> Result<f64, String> {
        let v = self.sign * ((self.field)(p)? - self.level);
        Ok(if v == 0. { -f64::EPSILON } else { v })
    }

    fn raw_edge_n(&self, a: usize, b: usize) -> usize {
        let key = if a < b { (a, b) } else { (b, a) };
        self.edge_n.get(&key).copied().unwrap_or(1)
    }

    pub fn emit_square(&mut self, q: usize, outline: &mut Outline) -> Result<(), String> {
        let Some(ids) = square_corners(self.mesh, q) else {
            return Ok(());
        };
        let corners = ids.map(|i| self.mesh.points[i]);
        let count = ids.iter().filter(|&&i| self.values[i] > 0.).count();
        if !self.active_quads[q] {
            if count == 0 {
                return Ok(());
            }
            if count == 4 {
                outline.face(&corners);
                return Ok(());
            }
            let owner = |i: usize| (self.values[i] > 0.).then_some(0u32);
            square(self.mesh, self.values, &owner, q, outline);
            return Ok(());
        }
        let n_q = quad_intervals(self.detail, corners, self.mesh.step, MAX_LEVEL_SUB);
        let (n0, bot) = self.edge_vals(ids[0], ids[1], n_q)?;
        let (n1, right) = self.edge_vals(ids[1], ids[2], n_q)?;
        let (n2, top) = self.edge_vals(ids[3], ids[2], n_q)?;
        let (n3, left) = self.edge_vals(ids[0], ids[3], n_q)?;
        let side_n = [n0, n1, n2, n3];
        if side_n == [1, 1, 1, 1] {
            if count == 0 {
                return Ok(());
            }
            if count == 4 {
                outline.face(&corners);
                return Ok(());
            }
        }
        let grid = self.build_level_grid(ids, corners, n_q, side_n, [bot, right, top, left])?;
        if grid.vals.iter().all(|&v| v <= 0.) {
            return Ok(());
        }
        emit_coalesced_quad(
            &SubGrid {
                ids,
                n_q,
                side_n: grid.side_n,
                pts: &grid.pts,
                vals: &grid.vals,
                owners: &grid.owners,
            },
            outline,
        )?;
        Ok(())
    }

    fn build_level_grid(
        &mut self,
        ids: [usize; 4],
        corners: [Point; 4],
        n_q: usize,
        side_n: [usize; 4],
        sides: [Vec<f64>; 4],
    ) -> Result<LevelGrid, String> {
        let [bot, right, top, left] = sides;
        let stride = n_q + 1;
        let pts = sub_grid_points(corners, ids, n_q);
        let mut vals = vec![0.; stride * stride];
        for k in 0..=n_q {
            vals[k] = bot[k];
            vals[n_q * stride + k] = top[k];
            vals[k * stride] = left[k];
            vals[k * stride + n_q] = right[k];
        }
        for iy in 1..n_q {
            for ix in 1..n_q {
                let idx = iy * stride + ix;
                vals[idx] = self.eval(pts[idx])?;
            }
        }
        let owners = vals.iter().map(|&v| (v > 0.).then_some(0u32)).collect();
        Ok(LevelGrid {
            side_n,
            pts,
            vals,
            owners,
        })
    }

    fn edge_vals(&mut self, a: usize, b: usize, n_q: usize) -> Result<(usize, Vec<f64>), String> {
        let n_e = self.raw_edge_n(a, b);
        if n_e <= 1 {
            return Ok((
                1,
                canonical_linear_edge(a, b, self.values[a], self.values[b], n_q),
            ));
        }
        let (lo, hi, rev) = if a < b { (a, b, false) } else { (b, a, true) };
        if !self.edges.contains_key(&(lo, hi)) {
            let (pa, pb) = (self.mesh.points[lo], self.mesh.points[hi]);
            let mut knots = Vec::with_capacity(n_e + 1);
            knots.push(self.values[lo]);
            for k in 1..n_e {
                let t = k as f64 / n_e as f64;
                knots.push(self.eval([pa[0] + t * (pb[0] - pa[0]), pa[1] + t * (pb[1] - pa[1])])?);
            }
            knots.push(self.values[hi]);
            let first = knots[0] > 0.;
            let crosses = knots.iter().any(|&v| (v > 0.) != first);
            self.edges.insert((lo, hi), LevelEdge { crosses, knots });
        }
        let edge = &self.edges[&(lo, hi)];
        if !edge.crosses {
            return Ok((
                1,
                canonical_linear_edge(a, b, self.values[a], self.values[b], n_q),
            ));
        }
        Ok((n_e, upsample_1d(&edge.knots, n_q, rev)))
    }
}

struct LevelTopology {
    active_quads: Vec<bool>,
    edge_n: BTreeMap<(usize, usize), usize>,
}

fn classify_level_topology(mesh: &Lattice, detail: &DetailMap) -> LevelTopology {
    let mut active_quads = vec![false; mesh.len()];
    for (q, slot) in active_quads.iter_mut().enumerate() {
        let Some(ids) = square_corners(mesh, q) else {
            continue;
        };
        if !ids.iter().all(|&i| mesh.active[i]) {
            continue;
        }
        let corners = ids.map(|i| mesh.points[i]);
        *slot = quad_intervals(detail, corners, mesh.step, MAX_LEVEL_SUB) > 1;
    }

    let mut edge_n = BTreeMap::new();
    for y in 0..mesh.ny as i64 {
        for x in 0..mesh.nx as i64 {
            if let (Some(a), Some(b)) = (mesh.at(x, y), mesh.at(x + 1, y)) {
                record_level_edge(
                    mesh,
                    detail,
                    &active_quads,
                    (a, b),
                    [mesh.at(x, y), (y > 0).then(|| mesh.at(x, y - 1)).flatten()],
                    &mut edge_n,
                );
            }
            if let (Some(a), Some(b)) = (mesh.at(x, y), mesh.at(x, y + 1)) {
                record_level_edge(
                    mesh,
                    detail,
                    &active_quads,
                    (a, b),
                    [mesh.at(x, y), (x > 0).then(|| mesh.at(x - 1, y)).flatten()],
                    &mut edge_n,
                );
            }
        }
    }
    LevelTopology {
        active_quads,
        edge_n,
    }
}

fn record_level_edge(
    mesh: &Lattice,
    detail: &DetailMap,
    active_quads: &[bool],
    (a, b): (usize, usize),
    incident: [Option<usize>; 2],
    edge_n: &mut BTreeMap<(usize, usize), usize>,
) {
    let valid_quads: Vec<usize> = incident
        .into_iter()
        .flatten()
        .filter(|&q| square_corners(mesh, q).is_some())
        .collect();
    if valid_quads.is_empty() || !valid_quads.iter().all(|&q| active_quads[q]) {
        return;
    }
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let n = edge_intervals(
        detail,
        mesh.points[lo],
        mesh.points[hi],
        mesh.step,
        MAX_LEVEL_SUB,
    );
    if n > 1 {
        edge_n.insert((lo, hi), n);
    }
}

struct LevelGrid {
    side_n: [usize; 4],
    pts: Vec<Point>,
    vals: Vec<f64>,
    owners: Vec<Option<u32>>,
}

struct PairQuad {
    n_q: usize,
    side_n: [usize; 4],
    h0: Option<u32>,
    h1: Option<u32>,
    pts: Vec<Point>,
    /// Antisymmetric difference `> 0` where `h1` holds the point, `< 0` where `h0` does.
    diff: Vec<f64>,
    winners: Vec<Option<u32>>,
}

struct PairBuild {
    ids: [usize; 4],
    corners: [Point; 4],
    pair: [Option<u32>; 2],
    n_q: usize,
    side_n: [usize; 4],
}

pub(super) struct AdaptivePlaces<'a, S> {
    mesh: &'a Lattice,
    grown: &'a Grown,
    samples: &'a [Option<S>],
    style: &'a Style<'a, S>,
    seed_favour: Option<SeedFavour<'a, S>>,
    detail: &'a DetailMap,
    margins: &'a [f64],
    stops: &'a [f64],
    pair_quads: Vec<bool>,
    edge_n: BTreeMap<(usize, usize), usize>,
    edges: BTreeMap<(usize, usize), Vec<f64>>,
    quads: BTreeMap<usize, PairQuad>,
}

impl<'a, S> AdaptivePlaces<'a, S> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mesh: &'a Lattice,
        grown: &'a Grown,
        samples: &'a [Option<S>],
        style: &'a Style<'a, S>,
        seed_favour: Option<SeedFavour<'a, S>>,
        detail: &'a DetailMap,
        margins: &'a [f64],
        stops: &'a [f64],
    ) -> Self {
        let topo = classify_place_topology(mesh, grown, detail);
        Self {
            mesh,
            grown,
            samples,
            style,
            seed_favour,
            detail,
            margins,
            stops,
            pair_quads: topo.pair_quads,
            edge_n: topo.edge_n,
            edges: BTreeMap::new(),
            quads: BTreeMap::new(),
        }
    }

    fn side_intervals(&self, a: usize, b: usize) -> usize {
        let key = if a < b { (a, b) } else { (b, a) };
        self.edge_n.get(&key).copied().unwrap_or(1)
    }

    pub fn emit_square(
        &mut self,
        p: u32,
        q: usize,
        values: &[f64],
        outline: &mut Outline,
    ) -> Result<(), String> {
        let Some(ids) = square_corners(self.mesh, q) else {
            return Ok(());
        };
        let count = ids.iter().filter(|&&i| values[i] > 0.).count();
        if count == 0 {
            return Ok(());
        }
        let corners = ids.map(|i| self.mesh.points[i]);
        if count == 4 {
            outline.face(&corners);
            return Ok(());
        }
        if !self.pair_quads[q] {
            let owner = |i: usize| self.grown.place_at(i);
            square(self.mesh, values, &owner, q, outline);
            return Ok(());
        }
        if !self.quads.contains_key(&q) {
            let mut holders: Vec<Option<u32>> =
                ids.iter().map(|&i| self.grown.place_at(i)).collect();
            holders.sort();
            holders.dedup();
            let n_q = quad_intervals(self.detail, corners, self.mesh.step, MAX_PLACE_SUB);
            let side_n = [
                self.side_intervals(ids[0], ids[1]),
                self.side_intervals(ids[1], ids[2]),
                self.side_intervals(ids[3], ids[2]),
                self.side_intervals(ids[0], ids[3]),
            ];
            let built = self.build_pair_quad(PairBuild {
                ids,
                corners,
                pair: [holders[0], holders[1]],
                n_q,
                side_n,
            })?;
            self.quads.insert(q, built);
        }
        let grid = &self.quads[&q];
        let sign = if grid.h1 == Some(p) {
            1.
        } else if grid.h0 == Some(p) {
            -1.
        } else {
            return Ok(());
        };
        let sub_vals: Vec<f64> = grid.diff.iter().map(|&d| sign * d).collect();
        emit_coalesced_quad(
            &SubGrid {
                ids,
                n_q: grid.n_q,
                side_n: grid.side_n,
                pts: &grid.pts,
                vals: &sub_vals,
                owners: &grid.winners,
            },
            outline,
        )?;
        Ok(())
    }

    fn corner_strength(&self, cell: usize, pair: [Option<u32>; 2]) -> f64 {
        if self.grown.place_at(cell).is_some() {
            return self.margins[cell].max(1e-3 * self.mesh.step);
        }
        pair.into_iter()
            .flatten()
            .map(|pid| {
                -super::outline::place_value(
                    self.mesh,
                    self.grown,
                    self.stops[pid as usize],
                    pid,
                    cell,
                )
            })
            .fold(f64::INFINITY, f64::min)
            .max(1e-3 * self.mesh.step)
    }

    fn raw_penalty(&self, h: Option<u32>, ref_cell: Option<usize>, sample: &S) -> f64 {
        let Some(pid) = h else {
            return 0.;
        };
        if (self.style.favour)(sample).clamp(0., 1.) <= 0. {
            return 3.0 * self.mesh.step;
        }
        if let Some(sf) = self.seed_favour {
            let allowed = self
                .grown
                .sources
                .iter()
                .enumerate()
                .filter(|&(si, _)| self.grown.place_of[si] == pid)
                .any(|(_, src)| src.seed_index.is_none_or(|idx| sf(idx, sample) > 0.));
            if !allowed {
                return 3.0 * self.mesh.step;
            }
        }
        let Some(s_ref) = ref_cell.and_then(|c| self.samples[c].as_ref()) else {
            return 0.;
        };
        let toll = (self.style.toll)(s_ref, sample);
        if !toll.is_finite() {
            3.0 * self.mesh.step
        } else {
            toll.max(0.)
        }
    }

    fn differential_shift(
        &self,
        (h_neg, ref_neg): (Option<u32>, Option<usize>),
        (h_pos, ref_pos): (Option<u32>, Option<usize>),
        sample: &S,
        cap: f64,
    ) -> f64 {
        let p_neg = self.raw_penalty(h_neg, ref_neg, sample);
        let p_pos = self.raw_penalty(h_pos, ref_pos, sample);
        let home_tol = 0.20 * self.mesh.step;
        if p_neg > home_tol && p_pos > home_tol {
            return 0.;
        }
        ((p_neg - p_pos) * 0.45).clamp(-cap, cap)
    }

    fn crossed_edge_diff(
        &mut self,
        a: usize,
        b: usize,
        pair: [Option<u32>; 2],
        n_e: usize,
        n_q: usize,
    ) -> Result<Vec<f64>, String> {
        let [_, h1] = pair;
        let sign_at = |cell: usize| {
            let s = self.corner_strength(cell, pair);
            if self.grown.place_at(cell) == h1 {
                s
            } else {
                -s
            }
        };
        if n_e <= 1 || self.grown.place_at(a) == self.grown.place_at(b) {
            let (va, vb) = (sign_at(a), sign_at(b));
            return Ok(canonical_linear_edge(a, b, va, vb, n_q));
        }
        let (lo, hi, rev) = if a < b { (a, b, false) } else { (b, a, true) };
        if !self.edges.contains_key(&(lo, hi)) {
            let (h_lo, h_hi) = (self.grown.place_at(lo), self.grown.place_at(hi));
            let (s_lo, s_hi) = (
                self.corner_strength(lo, [h_lo, h_hi]),
                self.corner_strength(hi, [h_lo, h_hi]),
            );
            let (pa, pb) = (self.mesh.points[lo], self.mesh.points[hi]);
            let cap = 0.85 * (s_lo + s_hi);
            let floor = 1e-4 * self.mesh.step;
            let mut knots = Vec::with_capacity(n_e + 1);
            knots.push(-s_lo);
            for k in 1..n_e {
                let t = k as f64 / n_e as f64;
                let base = mix(-s_lo, s_hi, t);
                let fade = 4. * t * (1. - t);
                let pt = [pa[0] + t * (pb[0] - pa[0]), pa[1] + t * (pb[1] - pa[1])];
                let sample = (self.style.sample)(pt)?;
                let shift =
                    self.differential_shift((h_lo, Some(lo)), (h_hi, Some(hi)), &sample, cap);
                let mut val = base + fade * shift;
                if val.abs() < floor {
                    val = if val >= 0. { floor } else { -floor };
                }
                knots.push(val);
            }
            knots.push(s_hi);
            self.edges.insert((lo, hi), knots);
        }
        let orient = if self.grown.place_at(hi) == h1 {
            1.
        } else {
            -1.
        };
        Ok(upsample_1d(&self.edges[&(lo, hi)], n_q, rev)
            .into_iter()
            .map(|v| orient * v)
            .collect())
    }

    fn build_pair_quad(&mut self, spec: PairBuild) -> Result<PairQuad, String> {
        let [h0, h1] = spec.pair;
        let ref_0 = best_holder_corner(spec.ids, h0, self.grown, self.margins);
        let ref_1 = best_holder_corner(spec.ids, h1, self.grown, self.margins);
        let avg_s = spec
            .ids
            .iter()
            .map(|&c| self.corner_strength(c, spec.pair))
            .sum::<f64>()
            * 0.25;
        let pts = sub_grid_points(spec.corners, spec.ids, spec.n_q);
        let mut diff = self.coons_pair_diff(spec.ids, spec.pair, spec.side_n, spec.n_q)?;
        self.apply_pair_interior(&spec, (ref_0, ref_1), avg_s, &pts, &mut diff)?;
        let floor = 1e-4 * self.mesh.step;
        let stride = spec.n_q + 1;
        for iy in 1..spec.n_q {
            for ix in 1..spec.n_q {
                let v = &mut diff[iy * stride + ix];
                if v.abs() < floor {
                    *v = if *v >= 0. { floor } else { -floor };
                }
            }
        }
        let winners = diff.iter().map(|&d| if d > 0. { h1 } else { h0 }).collect();
        Ok(PairQuad {
            n_q: spec.n_q,
            side_n: spec.side_n,
            h0,
            h1,
            pts,
            diff,
            winners,
        })
    }

    fn coons_pair_diff(
        &mut self,
        ids: [usize; 4],
        pair: [Option<u32>; 2],
        side_n: [usize; 4],
        n_q: usize,
    ) -> Result<Vec<f64>, String> {
        let [_, h1] = pair;
        let c_vals = ids.map(|cell| {
            let s = self.corner_strength(cell, pair);
            if self.grown.place_at(cell) == h1 {
                s
            } else {
                -s
            }
        });
        let bot = self.crossed_edge_diff(ids[0], ids[1], pair, side_n[0], n_q)?;
        let right = self.crossed_edge_diff(ids[1], ids[2], pair, side_n[1], n_q)?;
        let top = self.crossed_edge_diff(ids[3], ids[2], pair, side_n[2], n_q)?;
        let left = self.crossed_edge_diff(ids[0], ids[3], pair, side_n[3], n_q)?;
        let stride = n_q + 1;
        let mut out = vec![0.; stride * stride];
        for k in 0..=n_q {
            out[k] = bot[k];
            out[n_q * stride + k] = top[k];
            out[k * stride] = left[k];
            out[k * stride + n_q] = right[k];
        }
        out[0] = c_vals[0];
        out[n_q] = c_vals[1];
        out[n_q * stride + n_q] = c_vals[2];
        out[n_q * stride] = c_vals[3];
        for iy in 1..n_q {
            let v = iy as f64 / n_q as f64;
            for ix in 1..n_q {
                let u = ix as f64 / n_q as f64;
                let bil = mix(
                    mix(c_vals[0], c_vals[1], u),
                    mix(c_vals[3], c_vals[2], u),
                    v,
                );
                out[iy * stride + ix] =
                    (1. - v) * bot[ix] + v * top[ix] + (1. - u) * left[iy] + u * right[iy] - bil;
            }
        }
        Ok(out)
    }

    fn apply_pair_interior(
        &self,
        spec: &PairBuild,
        (ref_0, ref_1): (Option<usize>, Option<usize>),
        avg_s: f64,
        pts: &[Point],
        diff: &mut [f64],
    ) -> Result<(), String> {
        let [h0, h1] = spec.pair;
        let n_q = spec.n_q;
        let stride = n_q + 1;
        let locked = spec.side_n.map(|n| n <= 1);
        let cap = 0.85 * avg_s;

        for iy in 1..n_q {
            let v = iy as f64 / n_q as f64;
            let wy = interior_weight(v, locked[0], locked[2]);
            for ix in 1..n_q {
                let u = ix as f64 / n_q as f64;
                let fade = interior_weight(u, locked[3], locked[1]) * wy;
                if fade <= 1e-3 {
                    continue;
                }
                let idx = iy * stride + ix;
                let sample = (self.style.sample)(pts[idx])?;
                diff[idx] += fade * self.differential_shift((h0, ref_0), (h1, ref_1), &sample, cap);
            }
        }
        Ok(())
    }
}

fn interior_weight(u: f64, lock_lo: bool, lock_hi: bool) -> f64 {
    let mut w = (std::f64::consts::PI * u).sin();
    if lock_lo {
        w *= smooth(u / 0.45);
    }
    if lock_hi {
        w *= smooth((1. - u) / 0.45);
    }
    w
}

struct PlaceTopology {
    pair_quads: Vec<bool>,
    edge_n: BTreeMap<(usize, usize), usize>,
}

fn classify_place_topology(mesh: &Lattice, grown: &Grown, detail: &DetailMap) -> PlaceTopology {
    let mut pair_quads = vec![false; mesh.len()];
    for (q, slot) in pair_quads.iter_mut().enumerate() {
        let Some(ids) = square_corners(mesh, q) else {
            continue;
        };
        if !ids.iter().all(|&i| mesh.inside[i]) {
            continue;
        }
        let mut holders: Vec<Option<u32>> = ids.iter().map(|&i| grown.place_at(i)).collect();
        holders.sort();
        holders.dedup();
        if holders.len() != 2 {
            continue;
        }
        let corners = ids.map(|i| mesh.points[i]);
        *slot = quad_intervals(detail, corners, mesh.step, MAX_PLACE_SUB) > 1;
    }

    let mut edge_n = BTreeMap::new();
    for y in 0..mesh.ny as i64 {
        for x in 0..mesh.nx as i64 {
            if let (Some(a), Some(b)) = (mesh.at(x, y), mesh.at(x + 1, y)) {
                record_shared_edge(
                    mesh,
                    grown,
                    detail,
                    &pair_quads,
                    (a, b),
                    [mesh.at(x, y), (y > 0).then(|| mesh.at(x, y - 1)).flatten()],
                    &mut edge_n,
                );
            }
            if let (Some(a), Some(b)) = (mesh.at(x, y), mesh.at(x, y + 1)) {
                record_shared_edge(
                    mesh,
                    grown,
                    detail,
                    &pair_quads,
                    (a, b),
                    [mesh.at(x, y), (x > 0).then(|| mesh.at(x - 1, y)).flatten()],
                    &mut edge_n,
                );
            }
        }
    }
    PlaceTopology { pair_quads, edge_n }
}

#[allow(clippy::too_many_arguments)]
fn record_shared_edge(
    mesh: &Lattice,
    grown: &Grown,
    detail: &DetailMap,
    pair_quads: &[bool],
    (a, b): (usize, usize),
    incident: [Option<usize>; 2],
    edge_n: &mut BTreeMap<(usize, usize), usize>,
) {
    if grown.place_at(a) == grown.place_at(b) {
        return;
    }
    let valid_quads: Vec<usize> = incident
        .into_iter()
        .flatten()
        .filter(|&q| square_corners(mesh, q).is_some())
        .collect();
    if valid_quads.is_empty() || !valid_quads.iter().all(|&q| pair_quads[q]) {
        return;
    }
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let n = edge_intervals(
        detail,
        mesh.points[lo],
        mesh.points[hi],
        mesh.step,
        MAX_PLACE_SUB,
    );
    if n > 1 {
        edge_n.insert((lo, hi), n);
    }
}

fn best_holder_corner(
    ids: [usize; 4],
    h: Option<u32>,
    grown: &Grown,
    margins: &[f64],
) -> Option<usize> {
    ids.into_iter()
        .filter(|&c| grown.place_at(c) == h)
        .max_by(|&a, &b| margins[a].total_cmp(&margins[b]))
}

fn square_corners(mesh: &Lattice, q: usize) -> Option<[usize; 4]> {
    let (x, y) = ((q % mesh.nx) as i64, (q / mesh.nx) as i64);
    Some([
        mesh.at(x, y)?,
        mesh.at(x + 1, y)?,
        mesh.at(x + 1, y + 1)?,
        mesh.at(x, y + 1)?,
    ])
}

fn side_grid_index(n_q: usize, side: usize, k: usize) -> usize {
    let stride = n_q + 1;
    match side {
        0 => k,
        1 => k * stride + n_q,
        2 => n_q * stride + k,
        _ => k * stride,
    }
}

fn side_coarse_endpoints(ids: [usize; 4], side: usize) -> (usize, usize) {
    match side {
        0 => (ids[0], ids[1]),
        1 => (ids[1], ids[2]),
        2 => (ids[3], ids[2]),
        _ => (ids[0], ids[3]),
    }
}

fn outer_side_of_edge(n_q: usize, a: usize, b: usize) -> Option<(usize, usize)> {
    let stride = n_q + 1;
    let (ax, ay) = (a % stride, a / stride);
    let (bx, by) = (b % stride, b / stride);
    if ay == 0 && by == 0 {
        Some((0, ax.min(bx)))
    } else if ax == n_q && bx == n_q {
        Some((1, ay.min(by)))
    } else if ay == n_q && by == n_q {
        Some((2, ax.min(bx)))
    } else if ax == 0 && bx == 0 {
        Some((3, ay.min(by)))
    } else {
        None
    }
}

fn canonical_side_crossing(grid: &SubGrid<'_>, side: usize, k_lo: usize) -> Point {
    let step = (grid.n_q / grid.side_n[side].max(1)).max(1);
    let k0 = (k_lo / step) * step;
    let k1 = (k0 + step).min(grid.n_q);
    let idx0 = side_grid_index(grid.n_q, side, k0);
    let idx1 = side_grid_index(grid.n_q, side, k1);
    let (ca, cb) = side_coarse_endpoints(grid.ids, side);
    let (lo, hi) = if ca < cb { (idx0, idx1) } else { (idx1, idx0) };
    let (vl, vh) = (grid.vals[lo], grid.vals[hi]);
    let t = (vl / (vl - vh)).clamp(1e-5, 1. - 1e-5);
    let (p, q) = (grid.pts[lo], grid.pts[hi]);
    [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]
}

struct SideFilter {
    drop: Vec<PointKey>,
    on_side: Vec<PointKey>,
}

impl SideFilter {
    fn of_side(grid: &SubGrid<'_>, side: usize) -> Option<Self> {
        let n_e = grid.side_n[side].max(1);
        let step = (grid.n_q / n_e).max(1);
        if step <= 1 {
            return None;
        }
        let mut drop = Vec::with_capacity(grid.n_q);
        let mut on_side = Vec::with_capacity(grid.n_q + 1 + n_e);
        for k in 0..=grid.n_q {
            let key = point_key(grid.pts[side_grid_index(grid.n_q, side, k)]);
            on_side.push(key);
            if k > 0 && k < grid.n_q && k % step != 0 {
                drop.push(key);
            }
        }
        let mut crossings = Vec::with_capacity(n_e);
        for j in 0..n_e {
            let k0 = j * step;
            let k1 = (k0 + step).min(grid.n_q);
            let v0 = grid.vals[side_grid_index(grid.n_q, side, k0)];
            let v1 = grid.vals[side_grid_index(grid.n_q, side, k1)];
            if (v0 > 0.) != (v1 > 0.) {
                let ck = point_key(canonical_side_crossing(grid, side, k0));
                on_side.push(ck);
                crossings.push(ck);
            }
        }
        crossings.sort_unstable();
        crossings.dedup();
        drop.sort_unstable();
        drop.dedup();
        // Never drop a real canonical side crossing that happens to coincide with a sub-knot.
        drop.retain(|k| crossings.binary_search(k).is_err());
        on_side.sort_unstable();
        on_side.dedup();
        Some(Self { drop, on_side })
    }

    fn drops(&self, prev: PointKey, curr: PointKey, next: PointKey) -> bool {
        self.drop.binary_search(&curr).is_ok()
            && self.on_side.binary_search(&prev).is_ok()
            && self.on_side.binary_search(&next).is_ok()
    }
}

fn open_signed_area(open: &[Point]) -> f64 {
    let n = open.len();
    if n < 3 {
        return 0.;
    }
    (0..n)
        .map(|i| {
            let a = open[i];
            let b = open[(i + 1) % n];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

fn simplify_ring_sides(open: &[Point], filters: &[SideFilter]) -> Vec<Point> {
    let mut ring = open.to_vec();
    loop {
        let n = ring.len();
        if n < 3 {
            break;
        }
        let mut next_ring = Vec::with_capacity(n);
        let mut dropped = 0usize;
        for i in 0..n {
            let prev = point_key(ring[(i + n - 1) % n]);
            let curr = point_key(ring[i]);
            let next = point_key(ring[(i + 1) % n]);
            if filters.iter().any(|f| f.drops(prev, curr, next)) {
                dropped += 1;
            } else {
                next_ring.push(ring[i]);
            }
        }
        ring = next_ring;
        if dropped == 0 {
            break;
        }
    }
    ring
}

fn emit_coalesced_quad(grid: &SubGrid<'_>, outline: &mut Outline) -> Result<(), String> {
    let mut local = Outline::default();
    let stride = grid.n_q + 1;
    for iy in 0..grid.n_q {
        for ix in 0..grid.n_q {
            let cell = [
                iy * stride + ix,
                iy * stride + ix + 1,
                (iy + 1) * stride + ix + 1,
                (iy + 1) * stride + ix,
            ];
            emit_sub_cell(grid, cell, &mut local);
        }
    }
    let filters: Vec<SideFilter> = (0..4)
        .filter_map(|side| SideFilter::of_side(grid, side))
        .collect();
    for walk in local.rings()? {
        for ring in crate::hydrology::simple(walk) {
            if ring.len() <= 3 {
                continue;
            }
            let open = &ring[..ring.len() - 1];
            if filters.is_empty() {
                if open_signed_area(open).abs() > 1e-12 {
                    outline.face(open);
                }
                continue;
            }
            let kept = simplify_ring_sides(open, &filters);
            if kept.len() >= 3 && open_signed_area(&kept).abs() > 1e-12 {
                outline.face(&kept);
            }
        }
    }
    Ok(())
}

fn emit_sub_cell(grid: &SubGrid<'_>, ids: [usize; 4], outline: &mut Outline) {
    let v = ids.map(|i| grid.vals[i]);
    let inside = v.map(|val| val > 0.);
    let count = inside.iter().filter(|&&b| b).count();
    if count == 0 {
        return;
    }
    let corner = |k: usize| grid.pts[ids[k]];
    if count == 4 {
        outline.face(&[corner(0), corner(1), corner(2), corner(3)]);
        return;
    }
    let cross = |k: usize| sub_crossing(grid, ids[k], ids[(k + 1) % 4]);
    let mut holders = ids.map(|i| grid.owners[i]);
    holders.sort();
    let meeting = holders.windows(2).filter(|w| w[0] != w[1]).count() >= 2;
    if meeting {
        outline.face(&sub_middle(inside, &corner, &cross));
        return;
    }
    if count == 2 && inside[0] == inside[2] && v.iter().sum::<f64>() <= 0. {
        for k in (0..4).filter(|&k| inside[k]) {
            outline.face(&[corner(k), cross(k), cross((k + 3) % 4)]);
        }
        return;
    }
    let mut ring = Vec::with_capacity(6);
    for k in 0..4 {
        if inside[k] {
            ring.push(corner(k));
        }
        if inside[k] != inside[(k + 1) % 4] {
            ring.push(cross(k));
        }
    }
    if ring.len() >= 3 {
        outline.face(&ring);
    }
}

fn sub_middle(
    inside: [bool; 4],
    corner: &dyn Fn(usize) -> Point,
    cross: &dyn Fn(usize) -> Point,
) -> Vec<Point> {
    let middle = (0..4)
        .map(corner)
        .fold([0., 0.], |m, p| [m[0] + p[0] / 4., m[1] + p[1] / 4.]);
    let mut ring = Vec::with_capacity(8);
    for k in 0..4 {
        if inside[k] {
            ring.push(corner(k));
        }
        if inside[k] != inside[(k + 1) % 4] {
            ring.push(cross(k));
            if inside[k] {
                ring.push(middle);
            }
        }
    }
    ring
}

fn sub_crossing(grid: &SubGrid<'_>, a: usize, b: usize) -> Point {
    if let Some((side, k_lo)) = outer_side_of_edge(grid.n_q, a, b) {
        return canonical_side_crossing(grid, side, k_lo);
    }
    let (lo, hi) = if (grid.pts[a][0], grid.pts[a][1]) <= (grid.pts[b][0], grid.pts[b][1]) {
        (a, b)
    } else {
        (b, a)
    };
    let (vl, vh) = (grid.vals[lo], grid.vals[hi]);
    let t = (vl / (vl - vh)).clamp(1e-5, 1. - 1e-5);
    let (p, q) = (grid.pts[lo], grid.pts[hi]);
    [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]
}
