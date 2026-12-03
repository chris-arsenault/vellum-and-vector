//! The drainage station lattice as the crafts work on it: who neighbours whom and how
//! far apart they stand, which station holds a point, and the outline of the ground a
//! field reaches.
use super::*;
use crate::chance::SpreadMesh;

pub(crate) struct Lattice<'a, 'g> {
    pub g: &'a Ground<'g>,
    /// Each active station's active neighbours and the distance to each.
    links: Vec<Vec<(usize, f64)>>,
}
impl SpreadMesh for Lattice<'_, '_> {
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
impl<'a, 'g> Lattice<'a, 'g> {
    pub fn new(g: &'a Ground<'g>) -> Self {
        let m = g.m;
        let mut lattice = Self {
            g,
            links: vec![vec![]; m.points.len()],
        };
        for i in (0..m.points.len()).filter(|&i| m.active.has(i)) {
            lattice.links[i] = m
                .neighbors(i)
                .map(|j| (j, lattice.distance(i, j)))
                .collect();
        }
        lattice
    }
    pub fn len(&self) -> usize {
        self.links.len()
    }
    /// Metres between two stations, across the seam of a wrapping world.
    pub fn distance(&self, i: usize, j: usize) -> f64 {
        let [a, b] = [self.g.m.points[i], self.g.m.points[j]];
        let mut dx = b[0] - a[0];
        if let Some(w) = self.g.d.wrap.filter(|_| self.g.m.wrap) {
            dx -= (dx / w).round() * w;
        }
        dx.hypot(b[1] - a[1])
    }
    pub fn neighbors(&self, i: usize) -> impl Iterator<Item = (usize, f64)> + '_ {
        self.links[i].iter().copied()
    }
    /// Whether a station is active ground above the sea.
    pub fn land(&self, i: usize) -> bool {
        self.g.m.active.has(i) && self.g.m.sites[i].coast >= 0.
    }
    pub fn station(&self, p: Point) -> Option<usize> {
        self.g.m.station(p)
    }
    /// Every station a line crosses, each once, in the order the line reaches them.
    pub fn along(&self, line: &Geometry) -> Vec<usize> {
        let step = self.spacing() / 3.;
        let mut seen = std::collections::BTreeSet::new();
        let mut out = vec![];
        for path in crate::spatial::trace_paths(line) {
            let course: Vec<Point> = path.into_iter().map(crate::spatial::xy).collect();
            for w in course.windows(2) {
                let length = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                let n = (length / step).ceil().max(1.) as usize;
                for s in 0..=n {
                    let t = s as f64 / n as f64;
                    let p = [
                        w[0][0] + t * (w[1][0] - w[0][0]),
                        w[0][1] + t * (w[1][1] - w[0][1]),
                    ];
                    if let Some(i) = self.station(p).filter(|&i| seen.insert(i)) {
                        out.push(i);
                    }
                }
            }
        }
        out
    }
    /// Station spacing in metres.
    pub fn spacing(&self) -> f64 {
        self.g.m.step[0].min(self.g.m.step[1])
    }
    /// Rounds or steps from one station to the next that carry something `reach` metres,
    /// so a process reaches as far on a fine map as on a coarse one. Nothing is carried
    /// farther than across the map itself: beyond that it has left it.
    pub fn rounds(&self, reach: f64) -> usize {
        let b = self.g.d.bounds;
        let across = (b.2 - b.0).hypot(b.3 - b.1);
        (reach.min(across) / self.spacing()).ceil().max(1.) as usize
    }
    /// A stock on these stations as a field later readers interpolate.
    pub fn field(&self, values: &[f64]) -> CraftField {
        CraftField {
            grid: self.g.m.grid(self.g.d.wrap),
            stock: values.iter().map(|&v| v as f32).collect(),
        }
    }
    /// How a craft changes the air over these stations.
    pub fn air(&self, warming_c: &[f64], wetting_mm: &[f64]) -> AirChange {
        let narrow = |v: &[f64]| v.iter().map(|&x| x as f32).collect();
        AirChange {
            grid: self.g.m.grid(self.g.d.wrap),
            warming_c: narrow(warming_c),
            wetting_mm: narrow(wetting_mm),
        }
    }
    /// The ground where `values` is positive, a group of stations at a time, outlined
    /// where the field crosses nought. The edge is resampled at terrain resolution, and
    /// on a land craft it stops at the coast.
    pub fn regions(&self, values: &[f64], ashore: bool) -> Result<Vec<Region>, String> {
        let d = self.g.d;
        let coast = |p: Point, value: f64| -> Result<f64, String> {
            Ok(if d.coast(p)? < 0. {
                -value.abs().max(1.)
            } else {
                value
            })
        };
        self.regions_with(values, ashore.then_some(&coast))
    }
    /// As `regions`, with the edge resampled by `at`: the field at a point given the
    /// value interpolated there between stations.
    pub fn regions_with(
        &self,
        values: &[f64],
        at: Option<&crate::hydrology::FieldAt<'_>>,
    ) -> Result<Vec<Region>, String> {
        let labels: Vec<u8> = values.iter().map(|&v| u8::from(v > 0.)).collect();
        let mut out = vec![];
        for (_, cells) in self.g.m.groups(&labels) {
            if let Some(geometry) = self
                .g
                .m
                .field_outline(self.g.d, &cells, &|j| values[j], at)?
            {
                out.push(Region { cells, geometry });
            }
        }
        Ok(out)
    }
    /// Whether a station is active sea.
    pub fn sea(&self, i: usize) -> bool {
        self.g.m.active.has(i) && self.g.m.sites[i].coast < 0.
    }
}
/// A group of stations a field reaches, and the outline of the ground it holds.
pub(crate) struct Region {
    pub cells: Vec<usize>,
    pub geometry: Geometry,
}
