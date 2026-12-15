//! Smooth, unwarped field contours traced on `forming`'s own working grid and refined
//! dyadically down to `DetailMap` where the field crosses a level (range feet, climate
//! lines, glacial low-sea shores), keeping `hydrology::Mesh` strictly private to
//! `hydrology`.
use crate::chance::Chance;
use crate::detail::DetailMap;
use crate::hydrology::{polygons_of, Outline};
use crate::spatial::{contains, intersects, Point};
use atlas_hpc::BitSet;
use atlas_map::{
    regions::{polygon, rectangle, translate},
    spatial::{Overlay, SpatialKernel},
    Bounds, Geometry, Position,
};

#[derive(Clone, Copy)]
struct Vertex {
    p: Point,
    value: f64,
}

impl Vertex {
    fn crossing(self, other: Self) -> Point {
        let (a, b) = if self.value >= 0. {
            (self, other)
        } else {
            (other, self)
        };
        let t = a.value / (a.value - b.value);
        [
            a.p[0] + t * (b.p[0] - a.p[0]),
            a.p[1] + t * (b.p[1] - a.p[1]),
        ]
    }
}

fn emit_triangle(tri: [Vertex; 3], outline: &mut Outline) {
    let mut ring = Vec::with_capacity(4);
    let mut prev = tri[2];
    for v in tri {
        if (prev.value > 0.) != (v.value > 0.) {
            ring.push(prev.crossing(v));
        }
        if v.value > 0. {
            ring.push(v.p);
        }
        prev = v;
    }
    ring.dedup();
    if ring.len() > 2 {
        outline.face(&ring);
    }
}

/// Adaptive contour tracer over a map frame and outline, guided by [`DetailMap`].
pub struct FieldTracer<'a> {
    k: &'a dyn SpatialKernel,
    frame: Bounds,
    outline: &'a Geometry,
    wrap: Option<f64>,
    detail: &'a DetailMap,
    points: Vec<Point>,
    active: BitSet,
    nx: usize,
    ny: usize,
    step: Point,
}

impl<'a> FieldTracer<'a> {
    pub fn over(
        k: &'a dyn SpatialKernel,
        frame: Bounds,
        outline: &'a Geometry,
        wrap: Option<f64>,
        detail: &'a DetailMap,
        seed: u64,
    ) -> Result<Self, String> {
        let base_m = detail.base_m().max(1.);
        let coarse_m = 2. * base_m;
        let nx = ((frame.2 - frame.0) / coarse_m).ceil().max(2.) as usize;
        let ny = ((frame.3 - frame.1) / coarse_m).ceil().max(2.) as usize;
        let n = nx
            .checked_mul(ny)
            .filter(|&c| c <= u32::MAX as usize)
            .ok_or("Contour working grid exceeds addressable point count")?;
        let step = [
            (frame.2 - frame.0) / nx as f64,
            (frame.3 - frame.1) / ny as f64,
        ];
        let draw = Chance::for_seed(seed, "watershed stations");
        let points: Vec<Point> = (0..n)
            .map(|i| {
                let key = [(i % nx) as f64, (i / nx) as f64];
                [
                    frame.0 + (key[0] + 0.5 + 0.2 * draw.signed(key)) * step[0],
                    frame.1 + (key[1] + 0.5 + 0.2 * draw.signed([key[0] + 0.5, key[1]])) * step[1],
                ]
            })
            .collect();
        let probes: Vec<Position> = points.iter().copied().map(Position::XY).collect();
        let mut active = BitSet::new(n);
        for (i, inside) in k.covers_points(outline, &probes)?.into_iter().enumerate() {
            if inside {
                active.add(i);
            }
        }
        Ok(Self {
            k,
            frame,
            outline,
            wrap,
            detail,
            points,
            active,
            nx,
            ny,
            step,
        })
    }

    pub fn above(
        &self,
        bounds: Bounds,
        value: &dyn Fn(Point) -> Result<f64, String>,
        level: f64,
    ) -> Result<Option<Geometry>, String> {
        Ok(self.above_each(bounds, value, &[level])?.remove(0))
    }

    pub fn above_each(
        &self,
        bounds: Bounds,
        value: &dyn Fn(Point) -> Result<f64, String>,
        levels: &[f64],
    ) -> Result<Vec<Option<Geometry>>, String> {
        let (cells, read) = self.read_shared(bounds, value)?;
        self.above_from(&cells, &read, value, levels)
    }

    pub fn read_shared<T: Default + Clone>(
        &self,
        bounds: Bounds,
        sample: &dyn Fn(Point) -> Result<T, String>,
    ) -> Result<(Vec<usize>, Vec<T>), String> {
        let mut read = vec![T::default(); self.points.len()];
        for i in self.within(bounds, 2.) {
            read[i] = sample(self.points[i])?;
        }
        Ok((self.within(bounds, 0.), read))
    }

    pub fn above_from(
        &self,
        cells: &[usize],
        read: &[f64],
        value: &dyn Fn(Point) -> Result<f64, String>,
        levels: &[f64],
    ) -> Result<Vec<Option<Geometry>>, String> {
        levels
            .iter()
            .map(|&level| {
                let shifted: Vec<f64> = read.iter().map(|v| v - level).collect();
                self.trace_shifted(cells, &shifted, &|p| Ok(value(p)? - level))
            })
            .collect()
    }

    fn within(&self, bounds: Bounds, margin_steps: f64) -> Vec<usize> {
        let mx = margin_steps * self.step[0];
        let my = margin_steps * self.step[1];
        (0..self.points.len())
            .filter(|&i| self.active.has(i))
            .filter(|&i| {
                let [x, y] = self.points[i];
                x >= bounds.0 - mx && x <= bounds.2 + mx && y >= bounds.1 - my && y <= bounds.3 + my
            })
            .collect()
    }

    fn offset(&self, i: usize, dx: isize, dy: isize) -> Option<usize> {
        let mut x = (i % self.nx) as isize + dx;
        let y = (i / self.nx) as isize + dy;
        if self.wrap.is_some() {
            x = x.rem_euclid(self.nx as isize);
        }
        (x >= 0 && x < self.nx as isize && y >= 0 && y < self.ny as isize)
            .then(|| y as usize * self.nx + x as usize)
    }

    fn quad(&self, i: usize) -> Option<[usize; 4]> {
        Some([
            i,
            self.offset(i, 1, 0)?,
            self.offset(i, 1, 1)?,
            self.offset(i, 0, 1)?,
        ])
    }

    fn trace_shifted(
        &self,
        cells: &[usize],
        shifted: &[f64],
        at: &dyn Fn(Point) -> Result<f64, String>,
    ) -> Result<Option<Geometry>, String> {
        if cells.is_empty() {
            return Ok(None);
        }
        let (origins, member) = self.collect_origins(cells);
        let inside = |j: usize| member.has(j) && self.active.has(j) && shifted[j] > 0.;
        let quad_intervals = |q: Option<usize>| -> usize {
            let Some(ids) = q.and_then(|idx| self.quad(idx)) else {
                return 0;
            };
            let n_in = ids.iter().filter(|&&j| inside(j)).count();
            if n_in == 0 || n_in == 4 {
                return 0;
            }
            let corners = self.quad_corners(ids, shifted, &member);
            let qb = corners_bounds(&corners);
            let finest = self.detail.finest_in(qb).max(1.);
            let coarse_m = 2. * self.detail.base_m();
            let ratio = ((coarse_m / finest).round() as usize).max(2);
            ratio.next_power_of_two().clamp(2, 64)
        };
        let mut outline = Outline::default();
        let mut next = origins.next_set(0);
        while let Some(i) = next {
            next = origins.next_set(i + 1);
            let Some(ids) = self.quad(i) else { continue };
            let corners = self.quad_corners(ids, shifted, &member);
            if !corners.iter().any(|v| v.value > 0.) {
                continue;
            }
            let own = quad_intervals(Some(i));
            let nbrs = [(0, -1), (1, 0), (0, 1), (-1, 0)]
                .map(|(dx, dy)| quad_intervals(self.offset(i, dx, dy)));
            let n_own = own.max(1);
            let edge_n = nbrs.map(|nb| n_own.max(nb));
            let resample_own = own > 0;
            let resample_edges = nbrs.map(|nb| resample_own || nb > 0);
            sample_quad(
                corners,
                n_own,
                edge_n,
                resample_own,
                resample_edges,
                at,
                &mut outline,
            )?;
        }
        match polygons_of(outline.rings()?) {
            Some(g) => self.clip_domain(&g),
            None => Ok(None),
        }
    }

    fn collect_origins(&self, cells: &[usize]) -> (BitSet, BitSet) {
        let mut origins = BitSet::new(self.points.len());
        let mut member = BitSet::new(self.points.len());
        for &cell in cells {
            member.add(cell);
            for dy in [-1, 0] {
                for dx in [-1, 0] {
                    if let Some(i) = self.offset(cell, dx, dy) {
                        origins.add(i);
                    }
                }
            }
        }
        (origins, member)
    }

    fn quad_corners(&self, ids: [usize; 4], shifted: &[f64], member: &BitSet) -> [Vertex; 4] {
        let ref_x = self.points[ids[0]][0];
        ids.map(|j| {
            let mut p = self.points[j];
            if let Some(w) = self.wrap {
                p[0] -= ((p[0] - ref_x) / w).round() * w;
            }
            let raw = if self.active.has(j) { shifted[j] } else { -1. };
            Vertex {
                p,
                value: if member.has(j) { raw } else { -raw.abs() },
            }
        })
    }

    fn clip_domain(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        let b = self.k.bounds(g)?;
        if contains(self.frame, [b.0, b.1])
            && contains(self.frame, [b.2, b.3])
            && *self.outline == rectangle(self.frame)
        {
            return Ok(polygon(g.clone()));
        }
        let shifts: &[f64] = match self.wrap {
            Some(w) if w > 0. => &[0., -w, w],
            _ => &[0.],
        };
        let mut parts = Vec::new();
        for &dx in shifts {
            let moved = if dx == 0. {
                g.clone()
            } else {
                translate(g, dx)
            };
            if intersects(self.frame, self.k.bounds(&moved)?) {
                if let Some(piece) = self
                    .k
                    .overlay(&moved, self.outline, Overlay::Intersection)?
                    .and_then(polygon)
                {
                    parts.push(piece);
                }
            }
        }
        match parts.len() {
            0 => Ok(None),
            1 => Ok(parts.pop()),
            _ => Ok(self.k.union_all(&parts)?.and_then(polygon)),
        }
    }
}

fn corners_bounds(corners: &[Vertex; 4]) -> Bounds {
    let mut b = Bounds(
        corners[0].p[0],
        corners[0].p[1],
        corners[0].p[0],
        corners[0].p[1],
    );
    for c in &corners[1..] {
        b.0 = b.0.min(c.p[0]);
        b.1 = b.1.min(c.p[1]);
        b.2 = b.2.max(c.p[0]);
        b.3 = b.3.max(c.p[1]);
    }
    b
}

#[allow(clippy::too_many_arguments)]
fn sample_quad(
    corners: [Vertex; 4],
    n: usize,
    edge_n: [usize; 4],
    resample_own: bool,
    resample_edges: [bool; 4],
    at: &dyn Fn(Point) -> Result<f64, String>,
    outline: &mut Outline,
) -> Result<(), String> {
    let mut verts = Vec::with_capacity((n + 1) * (n + 1));
    for j in 0..=n {
        for i in 0..=n {
            let u = i as f64 / n as f64;
            let v = j as f64 / n as f64;
            verts.push(eval_uv(
                corners,
                u,
                v,
                i,
                j,
                n,
                resample_own,
                resample_edges,
                at,
            )?);
        }
    }
    let needs_stitch = edge_n.iter().any(|&en| en > n);
    for j in 0..n {
        for i in 0..n {
            let a = verts[j * (n + 1) + i];
            let b = verts[j * (n + 1) + i + 1];
            let c = verts[(j + 1) * (n + 1) + i + 1];
            let e = verts[(j + 1) * (n + 1) + i];
            let on_rim = j == 0 || i + 1 == n || j + 1 == n || i == 0;
            if !needs_stitch || !on_rim {
                emit_triangle([a, b, c], outline);
                emit_triangle([a, c, e], outline);
                continue;
            }
            let uc = (i as f64 + 0.5) / n as f64;
            let vc = (j as f64 + 0.5) / n as f64;
            let mid = eval_uv(corners, uc, vc, 1, 1, 2, resample_own, resample_edges, at)?;
            emit_rim_side(
                corners,
                [a, b],
                mid,
                (j == 0).then_some((0, i, edge_n[0], resample_edges[0])),
                n,
                at,
                outline,
            )?;
            emit_rim_side(
                corners,
                [b, c],
                mid,
                (i + 1 == n).then_some((1, j, edge_n[1], resample_edges[1])),
                n,
                at,
                outline,
            )?;
            emit_rim_side(
                corners,
                [c, e],
                mid,
                (j + 1 == n).then_some((2, i, edge_n[2], resample_edges[2])),
                n,
                at,
                outline,
            )?;
            emit_rim_side(
                corners,
                [e, a],
                mid,
                (i == 0).then_some((3, j, edge_n[3], resample_edges[3])),
                n,
                at,
                outline,
            )?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_rim_side(
    corners: [Vertex; 4],
    seg: [Vertex; 2],
    mid: Vertex,
    outer: Option<(usize, usize, usize, bool)>,
    n: usize,
    at: &dyn Fn(Point) -> Result<f64, String>,
    outline: &mut Outline,
) -> Result<(), String> {
    let Some((side, idx, en, resample)) = outer.filter(|o| o.2 > n) else {
        emit_triangle([seg[0], seg[1], mid], outline);
        return Ok(());
    };
    let ratio = en / n;
    for r in 0..ratio {
        let k0 = idx * ratio + r;
        let k1 = k0 + 1;
        let (v0, v1) = match side {
            0 => (
                eval_edge_1d(corners[0], corners[1], k0, en, resample, at)?,
                eval_edge_1d(corners[0], corners[1], k1, en, resample, at)?,
            ),
            1 => (
                eval_edge_1d(corners[1], corners[2], k0, en, resample, at)?,
                eval_edge_1d(corners[1], corners[2], k1, en, resample, at)?,
            ),
            2 => (
                eval_edge_1d(corners[3], corners[2], k1, en, resample, at)?,
                eval_edge_1d(corners[3], corners[2], k0, en, resample, at)?,
            ),
            _ => (
                eval_edge_1d(corners[0], corners[3], k1, en, resample, at)?,
                eval_edge_1d(corners[0], corners[3], k0, en, resample, at)?,
            ),
        };
        emit_triangle([v0, v1, mid], outline);
    }
    Ok(())
}

fn eval_edge_1d(
    c0: Vertex,
    c1: Vertex,
    k: usize,
    en: usize,
    resample: bool,
    at: &dyn Fn(Point) -> Result<f64, String>,
) -> Result<Vertex, String> {
    if k == 0 {
        return Ok(c0);
    }
    if k == en {
        return Ok(c1);
    }
    let t = k as f64 / en as f64;
    let p = [
        c0.p[0] + t * (c1.p[0] - c0.p[0]),
        c0.p[1] + t * (c1.p[1] - c0.p[1]),
    ];
    let val = if resample {
        at(p)?
    } else {
        c0.value + t * (c1.value - c0.value)
    };
    let assigned = c0.value > 0. || c1.value > 0.;
    Ok(Vertex {
        p,
        value: if assigned { val } else { -val.abs() },
    })
}

#[allow(clippy::too_many_arguments)]
fn eval_uv(
    corners: [Vertex; 4],
    u: f64,
    v: f64,
    i: usize,
    j: usize,
    n: usize,
    resample_own: bool,
    resample_edges: [bool; 4],
    at: &dyn Fn(Point) -> Result<f64, String>,
) -> Result<Vertex, String> {
    if j == 0 {
        return eval_edge_1d(corners[0], corners[1], i, n, resample_edges[0], at);
    }
    if j == n {
        return eval_edge_1d(corners[3], corners[2], i, n, resample_edges[2], at);
    }
    if i == 0 {
        return eval_edge_1d(corners[0], corners[3], j, n, resample_edges[3], at);
    }
    if i == n {
        return eval_edge_1d(corners[1], corners[2], j, n, resample_edges[1], at);
    }
    let weights = [(1. - u) * (1. - v), u * (1. - v), u * v, (1. - u) * v];
    let p = [
        weights.iter().zip(corners).map(|(w, c)| w * c.p[0]).sum(),
        weights.iter().zip(corners).map(|(w, c)| w * c.p[1]).sum(),
    ];
    let val = if resample_own {
        at(p)?
    } else {
        weights.iter().zip(corners).map(|(w, c)| w * c.value).sum()
    };
    let assigned = weights
        .iter()
        .zip(corners)
        .any(|(&w, c)| w > 0. && c.value > 0.);
    Ok(Vertex {
        p,
        value: if assigned { val } else { -val.abs() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detail::DetailTrigger;
    use crate::scale::WorldFrame;
    use atlas_spatial::geometry::NativeGeos;

    #[test]
    fn adaptive_field_tracer_resolves_fine_contour_bends_inside_detail_band_without_cracks() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 200_000., 200_000.);
        let outline = rectangle(frame);
        let world = WorldFrame {
            bounds: frame,
            geography: None,
        };
        let coarse_map = DetailMap::uniform(frame, 10_000.);
        let fine_map = DetailMap::build(
            world,
            frame,
            10_000.,
            8,
            vec![DetailTrigger::path(
                vec![[100_000., 60_000.], [100_000., 140_000.]],
                12_000.,
            )],
        );
        // Sinusoidal ripple of wavelength 6 km (sub-base_m) along x = 100 km.
        let field = |p: Point| -> Result<f64, String> {
            let ripple = if (60_000.0..=140_000.0).contains(&p[1]) {
                4_000. * (p[1] * std::f64::consts::TAU / 6_000.).sin()
            } else {
                0.
            };
            Ok(100_000. + ripple - p[0])
        };
        let trace_len = |dm: &DetailMap| {
            let tracer = FieldTracer::over(&k, frame, &outline, None, dm, 19).unwrap();
            let poly = tracer.above(frame, &field, 0.).unwrap().expect("contour");
            assert!(k.canonical(&poly).is_ok());
            let boundary = k.boundary(&poly).unwrap().unwrap();
            k.length(&boundary).unwrap()
        };
        let coarse_len = trace_len(&coarse_map);
        let fine_len = trace_len(&fine_map);
        assert!(
            fine_len > coarse_len + 40_000.,
            "8x adaptive contour perimeter ({fine_len:.0} m) must capture 6 km ripples missed by 1x ({coarse_len:.0} m)"
        );
    }
}
