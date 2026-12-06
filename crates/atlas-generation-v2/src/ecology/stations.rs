//! The stations of a landscape as an owner works on them: who neighbours whom, which
//! stations a shape holds or a line crosses, the air over each, and the outline of a
//! group of them.
use super::*;
use crate::chance::SpreadMesh;
use std::sync::Arc;

pub(crate) struct Stations<'a> {
    pub land: Arc<Landscape>,
    pub m: Mesh,
    pub d: crate::hydrology::Domain<'a>,
    links: Vec<Vec<(usize, f64)>>,
}
impl SpreadMesh for Stations<'_> {
    fn cell_count(&self) -> usize {
        self.links.len()
    }
    fn slots(&self, cell: usize) -> usize {
        self.links[cell].len()
    }
    fn edge(&self, cell: usize, slot: usize) -> Option<(usize, f64)> {
        self.links[cell].get(slot).copied()
    }
}
impl<'a> Stations<'a> {
    pub fn over(
        k: &'a dyn SpatialKernel,
        land: Arc<Landscape>,
        lineage: Lineage,
        outline: Geometry,
    ) -> Result<Self, String> {
        let m = land.mesh()?;
        let d = crate::hydrology::Domain {
            kernel: k,
            bounds: land.grid.bounds,
            outline,
            spacing: land.spacing(),
            lineage,
            detail: crate::hydrology::Detail::Region,
            wrap: land.world_width(),
            protected: vec![],
            coast_distance: None,
            bed_height: None,
            sample: Box::new(|_| Err("Ecology stations are sampled once by soils".into())),
        };
        let mut s = Self {
            land,
            m,
            d,
            links: vec![],
        };
        s.links = (0..s.m.points.len())
            .map(|i| {
                if !s.m.active.has(i) {
                    return vec![];
                }
                s.m.neighbors(i).map(|j| (j, s.distance(i, j))).collect()
            })
            .collect();
        Ok(s)
    }
    pub fn len(&self) -> usize {
        self.links.len()
    }
    pub fn links(&self, i: usize) -> &[(usize, f64)] {
        &self.links[i]
    }
    pub fn point(&self, i: usize) -> Point {
        self.m.points[i]
    }
    /// Metres between two stations, across the seam of a wrapping world.
    pub fn distance(&self, i: usize, j: usize) -> f64 {
        let [a, b] = [self.m.points[i], self.m.points[j]];
        let mut dx = b[0] - a[0];
        if let Some(w) = self.land.grid.wrap {
            dx -= (dx / w).round() * w;
        }
        dx.hypot(b[1] - a[1])
    }
    /// Stations whose ground lies inside `g`: a polygon's interior, or the stations a
    /// line or point falls on.
    pub fn covered(&self, g: &Geometry) -> Result<Vec<usize>, String> {
        match g {
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => {}
            Geometry::Point { coordinates } => {
                return Ok(self.land.station(xy(*coordinates)).into_iter().collect())
            }
            _ => return Ok(self.along(g)),
        }
        let k = self.d.kernel;
        let b = k.bounds(g)?;
        let grid = &self.land.grid;
        let [sx, sy] = grid.step();
        let c0 = ((b.0 - grid.bounds.0) / sx).floor() as isize - 1;
        let c1 = ((b.2 - grid.bounds.0) / sx).ceil() as isize + 1;
        let r0 = (((b.1 - grid.bounds.1) / sy).floor() as isize - 1).max(0);
        let r1 = (((b.3 - grid.bounds.1) / sy).ceil() as isize + 1).min(grid.rows as isize);
        let mut candidates = vec![];
        let mut probes = vec![];
        for r in r0..r1 {
            for c in c0..c1 {
                let col = if grid.wrap.is_some() {
                    c.rem_euclid(grid.cols as isize)
                } else if c < 0 || c >= grid.cols as isize {
                    continue;
                } else {
                    c
                };
                let i = r as usize * grid.cols + col as usize;
                if !self.land.active[i] {
                    continue;
                }
                let mut p = self.m.points[i];
                // A shape drawn across the seam is met by the station's copy beside it.
                if let Some(w) = grid.wrap {
                    p[0] += (c - col) as f64 / grid.cols as f64 * w;
                }
                candidates.push(i);
                probes.push(Position::XY(p));
            }
        }
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let inside = k.covers_points(g, &probes)?;
        let mut out: Vec<usize> = candidates
            .into_iter()
            .zip(inside)
            .filter_map(|(i, on)| on.then_some(i))
            .collect();
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }
    /// Every station a line crosses, each once, in the order the line reaches them.
    pub fn along(&self, line: &Geometry) -> Vec<usize> {
        let step = self.land.spacing() / 3.;
        let mut seen = std::collections::BTreeSet::new();
        let mut out = vec![];
        for path in crate::spatial::trace_paths(line) {
            let course: Vec<Point> = path.into_iter().map(xy).collect();
            for w in course.windows(2) {
                let length = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                let n = (length / step).ceil().max(1.) as usize;
                for s in 0..=n {
                    let t = s as f64 / n as f64;
                    let p = [
                        w[0][0] + t * (w[1][0] - w[0][0]),
                        w[0][1] + t * (w[1][1] - w[0][1]),
                    ];
                    if let Some(i) = self.m.station(p).filter(|&i| seen.insert(i)) {
                        out.push(i);
                    }
                }
            }
        }
        out
    }
    /// The air over every active station.
    pub fn air(
        &self,
        climate: &dyn Fn(Point) -> Result<Atmosphere, String>,
    ) -> Result<Vec<Atmosphere>, String> {
        let mut out = vec![Atmosphere::default(); self.len()];
        for (i, a) in out.iter_mut().enumerate() {
            if self.land.active[i] {
                *a = climate(self.m.points[i])?;
            }
        }
        Ok(out)
    }
    /// The outline of the stations of `cells` where `node` is above nought, the edge
    /// passing between stations where the field crosses it.
    pub fn outline(
        &self,
        cells: &[usize],
        node: &dyn Fn(usize) -> f64,
    ) -> Result<Option<Geometry>, String> {
        self.m.field_outline(&self.d, cells, node, None)
    }
}
