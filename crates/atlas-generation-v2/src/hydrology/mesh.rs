use super::*;
use atlas_hpc::{BitSet, CellQueue};

/// The drainage station lattice: jittered stations on a regular grid, each with the
/// ground and climate sampled there. Hydrology and the magical crafts run on it.
pub(crate) struct Mesh {
    pub points: Vec<Point>,
    pub sites: Vec<Site>,
    pub active: BitSet,
    pub nx: usize,
    pub ny: usize,
    pub step: Point,
    pub wrap: bool,
    bounds: Bounds,
}
impl Mesh {
    pub fn sample(domain: &Domain<'_>, seed: u64) -> Result<Self, String> {
        let b = domain.bounds;
        if !crate::spatial::valid(b) || !domain.spacing.is_finite() || domain.spacing <= 0. {
            return Err("Invalid drainage support extent or spacing".into());
        }
        let nx = ((b.2 - b.0) / domain.spacing).ceil().max(2.) as usize;
        let ny = ((b.3 - b.1) / domain.spacing).ceil().max(2.) as usize;
        let n = nx
            .checked_mul(ny)
            .filter(|&n| n <= u32::MAX as usize)
            .ok_or("Drainage support exceeds the addressable cell count")?;
        let step = [(b.2 - b.0) / nx as f64, (b.3 - b.1) / ny as f64];
        let draw = crate::chance::Chance::for_seed(seed, "watershed stations");
        let points: Vec<_> = (0..n)
            .map(|i| {
                let key = [(i % nx) as f64, (i / nx) as f64];
                [
                    b.0 + (key[0] + 0.5 + 0.2 * draw.signed(key)) * step[0],
                    b.1 + (key[1] + 0.5 + 0.2 * draw.signed([key[0] + 0.5, key[1]])) * step[1],
                ]
            })
            .collect();
        let mut active = BitSet::new(n);
        let inside = domain.kernel.covers_points(
            &domain.outline,
            &points.iter().copied().map(Position::XY).collect::<Vec<_>>(),
        )?;
        let mut sites = Vec::new();
        let unused = Site {
            height: 0.,
            coast: 0.,
            inland_sea: false,
            permeability: 0.,
            crater: false,
            climate: Default::default(),
        };
        atlas_hpc::try_collect_into(
            &mut sites,
            points.iter().enumerate().map(|(i, &p)| {
                if !inside[i] {
                    return Ok(unused);
                }
                active.add(i);
                let s = (domain.sample)(p)?;
                if ![
                    s.height,
                    s.permeability,
                    s.climate.temperature_c,
                    s.climate.seasonal_range_c,
                    s.climate.rainfall_mm_year,
                    s.climate.marine_exposure,
                    s.climate.aurora_potential,
                ]
                .iter()
                .all(|x| x.is_finite())
                    || s.coast.is_nan()
                {
                    return Err("Non-finite hydrology forcing".to_owned());
                }
                Ok(s)
            }),
        )?;
        Ok(Self {
            points,
            sites,
            active,
            nx,
            ny,
            step,
            wrap: domain.wrap.is_some() && domain.detail == Detail::World,
            bounds: b,
        })
    }
    pub fn area(&self) -> f64 {
        self.step[0] * self.step[1]
    }
    /// The grid a field over these stations reads by; `width` is the world's when its
    /// longitude wraps.
    pub fn grid(&self, width: Option<f64>) -> StationGrid {
        StationGrid {
            bounds: self.bounds,
            cols: self.nx,
            rows: self.ny,
            wrap: width.filter(|_| self.wrap),
        }
    }
    /// The station whose cell holds `p`, if that station is active.
    pub fn station(&self, p: Point) -> Option<usize> {
        let b = self.bounds;
        let mut col = ((p[0] - b.0) / self.step[0]).floor() as isize;
        let row = ((p[1] - b.1) / self.step[1]).floor() as isize;
        if self.wrap {
            col = col.rem_euclid(self.nx as isize);
        }
        if col < 0 || row < 0 || col >= self.nx as isize || row >= self.ny as isize {
            return None;
        }
        let i = row as usize * self.nx + col as usize;
        self.active.has(i).then_some(i)
    }
    pub fn edge(&self, i: usize) -> bool {
        i / self.nx == 0
            || i / self.nx + 1 == self.ny
            || (!self.wrap && (i.is_multiple_of(self.nx) || i % self.nx + 1 == self.nx))
    }
    pub fn boundary_point(&self, i: usize) -> Point {
        let p = self.points[i];
        if i / self.nx == 0 {
            [p[0], self.bounds.1]
        } else if i / self.nx + 1 == self.ny {
            [p[0], self.bounds.3]
        } else if i.is_multiple_of(self.nx) {
            [self.bounds.0, p[1]]
        } else {
            [self.bounds.2, p[1]]
        }
    }
    pub fn neighbors(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let x = (i % self.nx) as isize;
        let y = (i / self.nx) as isize;
        [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ]
        .into_iter()
        .filter_map(move |(dx, dy)| {
            let mut xx = x + dx;
            let yy = y + dy;
            if self.wrap {
                xx = xx.rem_euclid(self.nx as isize);
            }
            if xx < 0 || yy < 0 || xx >= self.nx as isize || yy >= self.ny as isize {
                return None;
            }
            let j = yy as usize * self.nx + xx as usize;
            self.active.has(j).then_some(j)
        })
    }
    pub fn groups(&self, labels: &[u8]) -> Vec<(u8, Vec<usize>)> {
        let mut visited = BitSet::new(labels.len());
        let mut groups = Vec::new();
        let mut queue = CellQueue::new();
        for (i, &label) in labels.iter().enumerate() {
            if label == 0 || !visited.add(i) {
                continue;
            }
            let mut cells = vec![i];
            queue.push_back(i as u32);
            while let Some(q) = queue.pop_front() {
                for j in self.neighbors(q as usize) {
                    if labels[j] == label && visited.add(j) {
                        cells.push(j);
                        queue.push_back(j as u32);
                    }
                }
            }
            groups.push((label, cells));
        }
        groups
    }
    pub fn trace(&self, domain: &Domain<'_>, pts: &[Point]) -> Result<Option<Geometry>, String> {
        domain.clip(&trace(&self.unwrapped(domain, pts)))
    }
    /// A station path made continuous across the world's seam.
    pub fn unwrapped(&self, domain: &Domain<'_>, pts: &[Point]) -> Vec<Point> {
        let mut pts = pts.to_vec();
        if let Some(w) = domain.wrap.filter(|_| self.wrap) {
            for i in 1..pts.len() {
                let dx = pts[i][0] - pts[i - 1][0];
                pts[i][0] -= (dx / w).round() * w;
            }
        }
        pts
    }
}
