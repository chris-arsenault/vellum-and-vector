use super::ClimateForcing;
use crate::{
    elevation::Terrain,
    geography::{Owned, Upstream},
    magic_foundations::MagicSources,
    scale::{Quality, Scale, WorldFrame},
    spatial::{at, edge_distance, mix, smooth, span, Point},
};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry};
use serde::{Deserialize, Serialize};

/// Owner-selected stations in physical coordinates. All four corners of a query
/// participate in its reconstruction; longitude wraps only on the full world.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Grid {
    pub bounds: Bounds,
    pub cols: usize,
    pub rows: usize,
    pub wrap: Option<f64>,
}
impl Grid {
    fn new(bounds: Bounds, spacing: f64, wrap: Option<f64>) -> Self {
        let count = |extent: f64| (extent / spacing).ceil() as usize + 1;
        Self {
            bounds,
            cols: count(bounds.2 - bounds.0),
            rows: count(bounds.3 - bounds.1),
            wrap,
        }
    }
    pub fn count(&self) -> usize {
        self.cols * self.rows
    }
    pub fn steps(&self) -> Point {
        [
            (self.bounds.2 - self.bounds.0) / (self.cols - 1) as f64,
            (self.bounds.3 - self.bounds.1) / (self.rows - 1) as f64,
        ]
    }
    pub fn point(&self, i: usize) -> Point {
        at(
            self.bounds,
            (i % self.cols) as f64 / (self.cols - 1) as f64,
            (i / self.cols) as f64 / (self.rows - 1) as f64,
        )
    }
    pub fn chart(&self, mut p: Point) -> Option<Point> {
        if let Some(width) = self.wrap {
            p[0] += (((self.bounds.0 + self.bounds.2) * 0.5 - p[0]) / width).round() * width;
        }
        crate::spatial::contains(self.bounds, p).then_some(p)
    }
    /// Whether the first and last columns are the same meridian of a wrapping world.
    pub fn full_wrap(&self) -> bool {
        self.wrap
            .is_some_and(|w| (self.bounds.2 - self.bounds.0 - w).abs() < 1.)
    }
    /// The station `dx` columns and `dy` rows from station `i`, across the seam of a
    /// world that wraps, or none beyond the ground.
    pub fn neighbour(&self, i: usize, dx: isize, dy: isize) -> Option<usize> {
        let (x, y) = ((i % self.cols) as isize, (i / self.cols) as isize);
        let (cols, rows) = (self.cols as isize, self.rows as isize);
        let ny = y + dy;
        let mut nx = x + dx;
        if self.full_wrap() {
            // The last column repeats the first, so the seam skips it.
            nx = (nx + cols - 1).rem_euclid(cols - 1);
        }
        ((0..cols).contains(&nx) && (0..rows).contains(&ny)).then(|| (ny * cols + nx) as usize)
    }
    /// A Gaussian average of station values with `sigma` metres of spread. Weights renormalise
    /// at the edge of the ground so the margin is not pulled toward nothing, and no station
    /// is sought beyond it.
    pub fn blur(&self, values: &[f64], sigma: f64) -> Vec<f64> {
        let [sx, sy] = self.steps();
        let pass = |values: &[f64], step: f64, along: [isize; 2]| {
            let reach =
                ((3. * sigma / step).ceil() as isize).min(self.cols.max(self.rows) as isize);
            let weights: Vec<f64> = (-reach..=reach)
                .map(|k| (-0.5 * (k as f64 * step / sigma).powi(2)).exp())
                .collect();
            (0..values.len())
                .map(|i| {
                    let (mut sum, mut total) = (0., 0.);
                    for (k, w) in (-reach..=reach).zip(&weights) {
                        if let Some(j) = self.neighbour(i, along[0] * k, along[1] * k) {
                            sum += w * values[j];
                            total += w;
                        }
                    }
                    sum / total
                })
                .collect::<Vec<_>>()
        };
        let across = pass(values, sx, [1, 0]);
        pass(&across, sy, [0, 1])
    }
    fn bracket(&self, p: Point) -> (usize, f64, f64) {
        let [sx, sy] = self.steps();
        let x = ((p[0] - self.bounds.0) / sx).clamp(0., (self.cols - 1) as f64);
        let y = ((p[1] - self.bounds.1) / sy).clamp(0., (self.rows - 1) as f64);
        let (i, j) = (
            (x as usize).min(self.cols - 2),
            (y as usize).min(self.rows - 2),
        );
        (j * self.cols + i, x - i as f64, y - j as f64)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(bound(
    serialize = "[f32;N]: Serialize",
    deserialize = "[f32;N]: Deserialize<'de>"
))]
pub(crate) struct Field<const N: usize> {
    pub grid: Grid,
    pub values: Vec<[f32; N]>,
    pub(crate) boundary: Option<Box<(Field<N>, Vec<f32>)>>,
}
impl<const N: usize> Field<N> {
    pub fn from_fn(grid: &Grid, mut f: impl FnMut(usize, Point) -> [f64; N]) -> Self {
        Self {
            grid: grid.clone(),
            values: (0..grid.count())
                .map(|i| f(i, grid.point(i)).map(|v| v as f32))
                .collect(),
            boundary: None,
        }
    }
    /// The field at a point of its ground. A point within half a cell beyond the edge,
    /// as when another product rounds the same frame differently, reads the edge.
    pub fn at(&self, p: Point) -> Option<[f64; N]> {
        let q = self.grid.chart(p).or_else(|| {
            let [sx, sy] = self.grid.steps();
            let b = self.grid.bounds;
            let near = Bounds(b.0 - sx / 2., b.1 - sy / 2., b.2 + sx / 2., b.3 + sy / 2.);
            let wrapped = self.grid.wrap.map_or(p, |w| {
                [p[0] + (((b.0 + b.2) * 0.5 - p[0]) / w).round() * w, p[1]]
            });
            crate::spatial::contains(near, wrapped).then_some(wrapped)
        })?;
        Some(self.clamped(q))
    }
    pub fn clamped(&self, p: Point) -> [f64; N] {
        let p = self.grid.chart(p).unwrap_or(p);
        let (i, x, y) = self.grid.bracket(p);
        let cols = self.grid.cols;
        let local = std::array::from_fn(|n| {
            let get = |k: usize| f64::from(self.values[k][n]);
            mix(
                mix(get(i), get(i + 1), x),
                mix(get(i + cols), get(i + cols + 1), x),
                y,
            )
        });
        if let Some(parent) = &self.boundary {
            let (parent, weights) = parent.as_ref();
            let w = |j| f64::from(weights[j]);
            let weight = mix(
                mix(w(i), w(i + 1), x),
                mix(w(i + cols), w(i + cols + 1), x),
                y,
            );
            if weight < 1. {
                if let Some(old) = parent.at(p) {
                    return std::array::from_fn(|n| mix(old[n], local[n], weight));
                }
            }
        }
        local
    }
    pub fn inherit(mut self, d: &ClimateDomain, parent: Option<&Self>) -> Self {
        if let Some(source) = parent {
            // Crop parent's own station grid to the cells overlapping this child frame and
            // bake any ancestor boundary into those stations: exact edge match with O(1)
            // memory and O(1) lookup depth across arbitrarily deep zooms.
            let step = self.grid.steps();
            let collar = smooth(step[0].hypot(step[1]) / (span(self.grid.bounds) * 0.08));
            let weights: Vec<f32> = d
                .topo
                .values
                .iter()
                .map(|v| {
                    if collar >= 1. {
                        v[2]
                    } else {
                        smooth((f64::from(v[2]) - collar) / (1. - collar)) as f32
                    }
                })
                .collect();
            let flat_parent = source.cropped_flat(self.grid.bounds);
            self.boundary = Some(Box::new((flat_parent, weights)));
        }
        self
    }
    /// Extract the exact sub-grid of this field covering `target` with any ancestor
    /// boundary baked in, preserving bit-accurate bilinear interpolation on `target`.
    pub(crate) fn cropped_flat(&self, target: Bounds) -> Self {
        let [sx, sy] = self.grid.steps();
        let b = self.grid.bounds;
        if self.grid.full_wrap() {
            // For a wrapping world, sample on the exact world grid spacing over the target span.
            let c0 = ((target.0 - b.0) / sx).floor() as isize - 1;
            let c1 = ((target.2 - b.0) / sx).ceil() as isize + 1;
            let r0 = (((target.1 - b.1) / sy).floor() as isize - 1).max(0);
            let r1 =
                (((target.3 - b.1) / sy).ceil() as isize + 1).min((self.grid.rows - 1) as isize);
            let cols = (c1 - c0 + 1).max(2) as usize;
            let rows = (r1 - r0 + 1).max(2) as usize;
            let cropped_grid = Grid {
                bounds: Bounds(
                    b.0 + c0 as f64 * sx,
                    b.1 + r0 as f64 * sy,
                    b.0 + (c0 + cols as isize - 1) as f64 * sx,
                    b.1 + (r0 + rows as isize - 1) as f64 * sy,
                ),
                cols,
                rows,
                wrap: self.grid.wrap,
            };
            return Self::from_fn(&cropped_grid, |_, p| self.clamped(p));
        }
        let c0 = (((target.0 - b.0) / sx).floor() as isize - 1)
            .clamp(0, (self.grid.cols - 2) as isize) as usize;
        let c1 = (((target.2 - b.0) / sx).ceil() as isize + 1)
            .clamp((c0 + 1) as isize, (self.grid.cols - 1) as isize) as usize;
        let r0 = (((target.1 - b.1) / sy).floor() as isize - 1)
            .clamp(0, (self.grid.rows - 2) as isize) as usize;
        let r1 = (((target.3 - b.1) / sy).ceil() as isize + 1)
            .clamp((r0 + 1) as isize, (self.grid.rows - 1) as isize) as usize;
        let cols = c1 - c0 + 1;
        let rows = r1 - r0 + 1;
        let cropped_grid = Grid {
            bounds: Bounds(
                b.0 + c0 as f64 * sx,
                b.1 + r0 as f64 * sy,
                b.0 + c1 as f64 * sx,
                b.1 + r1 as f64 * sy,
            ),
            cols,
            rows,
            wrap: self.grid.wrap,
        };
        Self::from_fn(&cropped_grid, |_, p| self.clamped(p))
    }
}

/// Samples taken across each side of a station's cell when it reads the sources.
const CELL_SAMPLES: usize = 4;

/// A transient terrain and shore cache shared by climate owners in one run.
/// Metres of signed coast distance distinguish marine support from low dry land.
pub struct ClimateDomain {
    pub(super) topo: Field<3>,
    pub(super) world: WorldFrame,
    pub(super) water: Option<Geometry>,
    pub(super) local: bool,
    /// Magical source influence at each station, none until `force` samples it.
    forcing: Vec<ClimateForcing>,
}
impl ClimateDomain {
    pub fn from_terrain(
        k: &dyn SpatialKernel,
        terrain: &Terrain,
        scale: Scale,
    ) -> Result<Self, String> {
        let frame = terrain.frame;
        let world = terrain.coordinates();
        let density = match scale.quality {
            Quality::Draft => 28.,
            Quality::Standard => 48.,
            Quality::Fine => 76.,
        };
        // Scale climate station spacing continuously with frame extent (no hard 1 km
        // floor) so Country, Province, City, and Ground all get crisp microclimate grids
        // within the same ~48x48 station budget.
        let spacing = (span(frame) / density).max(1.);
        let grid = Grid::new(frame, spacing, world.width());
        let heights = terrain.evaluator(k)?;
        let coasts = terrain.continents.index_for(k, world, frame)?;
        let mask = terrain
            .footprint
            .as_ref()
            .map(atlas_map::regions::as_geometry)
            .unwrap_or_else(|| atlas_map::regions::rectangle(frame));
        let boundary = terrain
            .footprint
            .as_ref()
            .map(|f| crate::spatial::Boundary::new(k, f))
            .transpose()?;
        let mut values = Vec::new();
        atlas_hpc::try_collect_into(
            &mut values,
            (0..grid.count()).map(|i| {
                let p = grid.point(i);
                let coast = coasts
                    .distance(p)?
                    .clamp(-span(world.bounds) * 4., span(world.bounds) * 4.);
                let room = match &boundary {
                    None => edge_distance(frame, p),
                    Some(b) => b.inside_distance(p)?,
                };
                Ok::<_, String>([
                    heights.height(p, spacing)? as f32,
                    coast as f32,
                    smooth(room / (span(frame) * 0.08)) as f32,
                ])
            }),
        )?;
        let land = world
            .width()
            .map(|width| terrain.continents.in_chart(k, frame, width, true))
            .transpose()?;
        let water = land
            .as_ref()
            .unwrap_or(&terrain.continents)
            .water(k, &mask)?;
        Ok(Self {
            forcing: vec![ClimateForcing::default(); grid.count()],
            topo: Field {
                grid,
                values,
                boundary: None,
            },
            world,
            water,
            local: terrain.local,
        })
    }
    /// Sample magical source influence once for every station against the ground's height.
    /// A station takes the strongest influence anywhere in its cell, so a vein or a ray
    /// narrower than the spacing between stations registers wherever it runs rather than
    /// only where a station happens to stand on it. Sampling errors propagate before any
    /// product is made.
    pub fn force(
        mut self,
        forcing: &dyn Fn(Point, f64) -> Result<ClimateForcing, String>,
    ) -> Result<Self, String> {
        let steps = self.topo.grid.steps();
        let mut values = vec![];
        atlas_hpc::try_collect_into(
            &mut values,
            (0..self.topo.grid.count()).map(|i| {
                let centre = self.topo.grid.point(i);
                let mut strongest = ClimateForcing::default();
                for n in 0..CELL_SAMPLES * CELL_SAMPLES {
                    let offset =
                        |k: usize, step: f64| ((k as f64 + 0.5) / CELL_SAMPLES as f64 - 0.5) * step;
                    let p = [
                        centre[0] + offset(n % CELL_SAMPLES, steps[0]),
                        centre[1] + offset(n / CELL_SAMPLES, steps[1]),
                    ];
                    let v = forcing(p, self.topo(p)[0])?;
                    if !v.finite() {
                        return Err("A climate source returned a nonfinite influence".to_string());
                    }
                    strongest = strongest.strongest(v);
                }
                Ok(strongest)
            }),
        )?;
        self.forcing = values;
        Ok(self)
    }
    /// Source influence at each station, for an owner that declares it reads the sources.
    pub(super) fn forcing(&self, up: &Upstream<'_>) -> Result<&[ClimateForcing], String> {
        up.declares(MagicSources::ID)?;
        Ok(&self.forcing)
    }
    pub(super) fn lat(&self, p: Point) -> f64 {
        self.world
            .geography
            .unwrap_or_default()
            .latitude(self.world.bounds, p[1])
    }
    /// Metres spanning `degrees` of latitude on this world, on average over its height.
    /// Planetary features scale with the planet; a small world packs its belts close.
    pub(super) fn degrees(&self, degrees: f64) -> f64 {
        let g = self.world.geography.unwrap_or_default();
        (self.world.bounds.3 - self.world.bounds.1) / (g.north - g.south) * degrees
    }
    /// One station step east and north at station `i`, in degrees of arc on the planet. On a
    /// cylindrical chart a step east spans less arc toward the poles, and a step north more
    /// or less as the projection stretches latitude; planetary gradients are taken over arc,
    /// so the chart's stretching does not strengthen high-latitude winds and currents.
    pub(super) fn step_degrees(&self, i: usize) -> Point {
        let grid = &self.topo.grid;
        let [sx, sy] = grid.steps();
        let p = grid.point(i);
        let north = (self.lat([p[0], p[1] + sy * 0.5]) - self.lat([p[0], p[1] - sy * 0.5])).abs();
        let east_metres_per_degree = self.world.width().map_or(self.degrees(1.), |w| w / 360.);
        let east = sx / east_metres_per_degree * self.lat(p).to_radians().cos();
        [east.max(1e-6), north.max(1e-6)]
    }
    pub(super) fn step(&self) -> f64 {
        self.topo
            .grid
            .steps()
            .into_iter()
            .fold(f64::INFINITY, f64::min)
    }
    pub(super) fn topo(&self, p: Point) -> [f64; 3] {
        self.topo.clamped(p)
    }
}

#[cfg(test)]
impl ClimateDomain {
    pub(super) fn fixture(
        b: Bounds,
        step: f64,
        water: Option<Geometry>,
        f: impl Fn(Point) -> [f64; 2],
    ) -> Self {
        let g = Grid::new(b, step, None);
        Self {
            forcing: vec![ClimateForcing::default(); g.count()],
            topo: Field::from_fn(&g, |_, p| {
                let [h, c] = f(p);
                [h, c, smooth(edge_distance(b, p) / (span(b) * 0.08))]
            }),
            world: WorldFrame {
                bounds: b,
                geography: None,
            },
            water,
            local: false,
        }
    }
}
