//! The working mesh: a jittered lattice aligned to the world, laid over one part for one
//! call. A point inside the part is ground; a point within a step and a half outside it
//! is the part's rim, which fronts may enter but never leave, so a place reaches the
//! part's edge and is then cut to it exactly.
use super::*;
use atlas_map::{Bounds, Position};
use std::collections::VecDeque;

/// How far beyond a part its rim reaches, in mesh steps.
const RIM_STEPS: f64 = 1.5;
/// How far a lattice point strays from its place, as a share of a step either way.
const JITTER: f64 = 0.3;
const AROUND: [(i64, i64); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];
const KNIGHT: [(i64, i64); 8] = [
    (1, 2),
    (2, 1),
    (2, -1),
    (1, -2),
    (-1, -2),
    (-2, -1),
    (-2, 1),
    (-1, 2),
];

pub(super) struct Lattice {
    pub nx: usize,
    pub ny: usize,
    /// The world column and row of the first point.
    pub origin: (i64, i64),
    pub points: Vec<Point>,
    /// Ground of the part.
    pub inside: Vec<bool>,
    /// Ground or rim: points fronts may enter.
    pub active: Vec<bool>,
    /// Steps from each point to the nearest point outside the part.
    pub depth: Vec<u32>,
    pub step: f64,
}
impl Lattice {
    pub fn over<S>(
        k: &dyn SpatialKernel,
        part: &Geometry,
        style: &Style<'_, S>,
        fields: &Fields,
    ) -> Result<Self, String> {
        Self::laid(k, part, style.base_mesh_m(), fields.jitter)
    }
    /// The lattice over `part` at `step` metres, jittered by `jitter` at world positions.
    pub fn laid(
        k: &dyn SpatialKernel,
        part: &Geometry,
        step: f64,
        jitter: Chance,
    ) -> Result<Self, String> {
        let Bounds(w, s, e, n) = k.bounds(part)?;
        let margin = 2. * step;
        let origin = (
            ((w - margin) / step).floor() as i64,
            ((s - margin) / step).floor() as i64,
        );
        let nx = (((e + margin) / step).ceil() as i64 - origin.0).max(2) as usize;
        let ny = (((n + margin) / step).ceil() as i64 - origin.1).max(2) as usize;
        if nx.checked_mul(ny).is_none_or(|c| c > u32::MAX as usize) {
            return Err("A working mesh exceeds the addressable point count".into());
        }
        let points: Vec<Point> = (0..nx * ny)
            .map(|i| {
                let (gx, gy) = (origin.0 + (i % nx) as i64, origin.1 + (i / nx) as i64);
                let key = [gx as f64, gy as f64];
                [
                    (gx as f64 + 0.5 + JITTER * jitter.signed(key)) * step,
                    (gy as f64 + 0.5 + JITTER * jitter.signed([key[0] + 0.5, key[1]])) * step,
                ]
            })
            .collect();
        let probes: Vec<Position> = points.iter().map(|&p| Position::XY(p)).collect();
        let inside = k.covers_points(part, &probes)?;
        let active = match k.buffer(part, RIM_STEPS * step)? {
            Some(rim) => k.covers_points(&rim, &probes)?,
            None => inside.clone(),
        };
        let mut lattice = Self {
            nx,
            ny,
            origin,
            points,
            inside,
            active,
            depth: vec![],
            step,
        };
        lattice.depth = lattice.depths();
        Ok(lattice)
    }
    pub fn len(&self) -> usize {
        self.points.len()
    }
    /// The point at column `x`, row `y` of this lattice, if it has one.
    pub fn at(&self, x: i64, y: i64) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as usize) < self.nx && (y as usize) < self.ny)
            .then(|| y as usize * self.nx + x as usize)
    }
    /// The eight points around `i`.
    pub fn around(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.offsets(i, &AROUND)
    }
    /// The sixteen points a front steps to from `i`: the eight around it and the eight a
    /// knight's move away. With these a front's distance differs from the straight
    /// distance by under three in a hundred in any direction, where eight steps leave
    /// eight in a hundred and draw octagons.
    pub fn steps(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.offsets(i, &AROUND).chain(self.offsets(i, &KNIGHT))
    }
    fn offsets<'a>(&'a self, i: usize, by: &'a [(i64, i64)]) -> impl Iterator<Item = usize> + 'a {
        let (x, y) = ((i % self.nx) as i64, (i / self.nx) as i64);
        by.iter()
            .filter_map(move |&(dx, dy)| self.at(x + dx, y + dy))
    }
    /// A key for point `i` fixed to the world: its column and row.
    pub fn key(&self, i: usize) -> u64 {
        let gx = self.origin.0 + (i % self.nx) as i64;
        let gy = self.origin.1 + (i / self.nx) as i64;
        ((gy as u64 & 0xffff_ffff) << 32) | (gx as u64 & 0xffff_ffff)
    }
    /// The ground point nearest `p`, if one lies within two steps of it.
    pub fn nearest_inside(&self, p: Point) -> Option<usize> {
        let x = (p[0] / self.step).floor() as i64 - self.origin.0;
        let y = (p[1] / self.step).floor() as i64 - self.origin.1;
        let mut best: Option<(f64, usize)> = None;
        for dy in -2..=2 {
            for dx in -2..=2 {
                let Some(i) = self.at(x + dx, y + dy).filter(|&i| self.inside[i]) else {
                    continue;
                };
                let q = self.points[i];
                let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, i));
                }
            }
        }
        best.map(|b| b.1)
    }
    /// The step from point `a` to point `b` on the lattice's own grid, in metres east and
    /// north, their jitter left out.
    pub fn offset(&self, a: usize, b: usize) -> Point {
        let (ax, ay) = ((a % self.nx) as f64, (a / self.nx) as f64);
        let (bx, by) = ((b % self.nx) as f64, (b / self.nx) as f64);
        [(bx - ax) * self.step, (by - ay) * self.step]
    }
    /// Steps from each point to the nearest point outside the part.
    fn depths(&self) -> Vec<u32> {
        let mut depth = vec![u32::MAX; self.len()];
        let mut queue = VecDeque::new();
        for i in 0..self.len() {
            if !self.inside[i] {
                depth[i] = 0;
                queue.push_back(i);
            }
        }
        while let Some(i) = queue.pop_front() {
            for j in self.around(i) {
                if depth[j] == u32::MAX {
                    depth[j] = depth[i] + 1;
                    queue.push_back(j);
                }
            }
        }
        depth
    }
    /// How far the edge warp may move a vertex at `p`, from nought within a step and a
    /// half of the part's edge to one a reach further in: read between the four points
    /// around `p`, so every place reads the same.
    pub fn hold(&self, p: Point, reach: f64) -> f64 {
        let fx = p[0] / self.step - 0.5 - self.origin.0 as f64;
        let fy = p[1] / self.step - 0.5 - self.origin.1 as f64;
        let (x, y) = (fx.floor() as i64, fy.floor() as i64);
        let (tx, ty) = (fx - x as f64, fy - y as f64);
        let d = |dx: i64, dy: i64| {
            self.at(x + dx, y + dy)
                .map_or(0., |i| f64::from(self.depth[i].min(1 << 20)))
        };
        let steps = (1. - ty) * ((1. - tx) * d(0, 0) + tx * d(1, 0))
            + ty * ((1. - tx) * d(0, 1) + tx * d(1, 1));
        ((steps - RIM_STEPS) * self.step / reach.max(self.step)).clamp(0., 1.)
    }
}
