//! The stations of a landscape as an owner works on them: who neighbours whom, which
//! stations a shape holds or a line crosses, the air over each, and the outline of a
//! group of them.
use super::*;
use crate::chance::SpreadMesh;

/// A connected group of stations sharing a label, and its outline.
pub(crate) struct Group {
    pub label: u8,
    pub cells: Vec<usize>,
    pub geometry: Geometry,
}
pub(crate) struct Stations<'a> {
    pub land: &'a Landscape,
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
        land: &'a Landscape,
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
    /// Each connected group of stations that share a label, with its outline. Label
    /// nought is no group.
    pub fn regions(&self, labels: &[u8]) -> Result<Vec<Group>, String> {
        let mut out = vec![];
        for (label, cells) in self.m.groups(labels) {
            if let Some(geometry) =
                self.outline(&cells, &|j| if labels[j] == label { 1. } else { -1. })?
            {
                out.push(Group {
                    label,
                    cells,
                    geometry,
                });
            }
        }
        Ok(out)
    }
    /// Fronts of several labels growing at once. Each sets out from its seeds and
    /// spreads into neighbours where it can grow, as fast as `options` says it grows
    /// there; a station goes to the first front to reach it, and `fixed` stations keep
    /// their label. Ground no front reached is seeded again from its fittest station, so
    /// every station with an option ends with a label. At `roughness` nought fronts keep
    /// even edges; toward one they run ahead in tongues and leave islands.
    pub fn compete(
        &self,
        options: &[Vec<(u8, f64)>],
        seeds: &[(usize, u8)],
        fixed: &[u8],
        chance: Chance,
        roughness: f64,
    ) -> Vec<u8> {
        use atlas_hpc::{Direction, MultiKeyHeap};
        let mut claimed = fixed.to_vec();
        let mut heap = MultiKeyHeap::new([Direction::Ascending], Direction::Ascending);
        let pace = |j: usize, label: u8| {
            options[j]
                .iter()
                .find(|(l, _)| *l == label)
                .map_or(0., |(_, f)| *f)
        };
        let stretch = |j: usize, label: u8| {
            (1. - roughness) + roughness * chance.wait([j as f64, f64::from(label)], 1.)
        };
        let item = |i: usize, label: u8| ((i as u32) << 8) | u32::from(label);
        let grow = |heap: &mut MultiKeyHeap<1>, claimed: &mut [u8]| {
            while let Some((code, [t])) = heap.pop() {
                let (i, label) = ((code >> 8) as usize, (code & 0xff) as u8);
                if claimed[i] != 0 {
                    continue;
                }
                claimed[i] = label;
                for &(j, step) in &self.links[i] {
                    if claimed[j] != 0 {
                        continue;
                    }
                    let f = pace(j, label);
                    if f > 0. {
                        heap.push(item(j, label), [t + step / f * stretch(j, label)]);
                    }
                }
            }
        };
        for &(i, label) in seeds {
            if claimed[i] == 0 && pace(i, label) > 0. {
                heap.push(item(i, label), [0.]);
            }
        }
        grow(&mut heap, &mut claimed);
        let mut rest: Vec<(usize, u8, f64)> = (0..options.len())
            .filter(|&i| claimed[i] == 0)
            .filter_map(|i| {
                options[i]
                    .iter()
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|&(l, f)| (i, l, f))
            })
            .collect();
        rest.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
        for (i, label, _) in rest {
            if claimed[i] == 0 {
                heap.push(item(i, label), [0.]);
                grow(&mut heap, &mut claimed);
            }
        }
        claimed
    }
    /// Labels with every group smaller than `least` stations given to the label most of
    /// its neighbours hold, so a map shows places rather than specks.
    /// A speck goes only to a label `allowed` on every station of it; one no neighbour's
    /// label can take keeps its own.
    pub fn absorb(&self, labels: &mut [u8], least: usize, allowed: &dyn Fn(usize, u8) -> bool) {
        for (label, cells) in self.m.groups(labels) {
            if cells.len() >= least {
                continue;
            }
            let mut counts = [0usize; 256];
            for &i in &cells {
                for &(j, _) in &self.links[i] {
                    if labels[j] != label && labels[j] != 0 {
                        counts[labels[j] as usize] += 1;
                    }
                }
            }
            if let Some((best, _)) = counts
                .iter()
                .enumerate()
                .filter(|(l, &c)| c > 0 && cells.iter().all(|&i| allowed(i, *l as u8)))
                .max_by_key(|(l, &c)| (c, std::cmp::Reverse(*l)))
            {
                for &i in &cells {
                    labels[i] = best as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_gis::geometry::NativeGeos;

    /// Where two regimes are both possible, fronts of each claim connected ground, and
    /// another roll arranges the same ground differently. A station only one admits
    /// goes to that one.
    #[test]
    fn competing_fronts_claim_connected_ground_and_rearrange_under_another_roll() {
        let k = NativeGeos::new(0.02).unwrap();
        let land = Landscape::flat(40, 40, 1_000.);
        let s =
            Stations::over(&k, &land, Lineage::of_world(3), rectangle(land.grid.bounds)).unwrap();
        let mut options = vec![vec![(1u8, 1.), (2u8, 1.)]; land.len()];
        options[0] = vec![(2, 1.)];
        let run = |roll: u64| {
            let draw = Chance::for_seed(roll, "seeds");
            let seeds: Vec<(usize, u8)> = (0..land.len())
                .flat_map(|i| [1u8, 2].map(|l| (i, l)))
                .filter(|&(i, l)| draw.unit([i as f64, f64::from(l)]) < 0.01)
                .collect();
            s.compete(
                &options,
                &seeds,
                &vec![0; land.len()],
                Chance::for_seed(roll, "fronts"),
                0.5,
            )
        };
        let (a, b) = (run(1), run(2));
        assert_eq!(a[0], 2);
        assert!(a.iter().all(|&l| l == 1 || l == 2));
        // Connected: few groups for the stations each label holds.
        let groups = s.m.groups(&a);
        assert!(groups.len() < 40, "{} groups", groups.len());
        assert!(groups.iter().any(|(l, _)| *l == 1) && groups.iter().any(|(l, _)| *l == 2));
        let differ = a.iter().zip(&b).filter(|(x, y)| x != y).count();
        assert!(differ > land.len() / 5, "{differ} of {} differ", land.len());
    }
}
