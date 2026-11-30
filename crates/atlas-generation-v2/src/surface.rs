//! Requested terrain windows, with independent interior and shared boundary sampling.
use crate::spatial::{at, contains, intersects, mix, valid, Point, Sample};
use atlas_map::Bounds;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

const INTERVALS: usize = 16;
type Key = (i64, i64);
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tile {
    bounds: Bounds,
    intervals: usize,
    heights: Vec<f64>,
    // Each neighbour reconstructs this physical edge from the same fine samples.
    edges: [[f64; INTERVALS + 1]; 4],
}
fn linear(values: &[f64], t: f64) -> f64 {
    let u = t.clamp(0., 1.) * (values.len() - 1) as f64;
    let i = (u as usize).min(values.len() - 2);
    mix(values[i], values[i + 1], u - i as f64)
}
impl Tile {
    fn new(bounds: Bounds, tolerance: f64, sample: &impl Fn(Point) -> f64) -> Self {
        let edge = |side: usize| {
            std::array::from_fn(|i| {
                let t = i as f64 / INTERVALS as f64;
                let (u, v) = [(t, 0.), (t, 1.), (0., t), (1., t)][side];
                sample(at(bounds, u, v))
            })
        };
        let mut tile = Self {
            bounds,
            intervals: 1,
            heights: vec![],
            edges: std::array::from_fn(edge),
        };
        loop {
            let n = tile.intervals;
            tile.heights.clear();
            tile.heights.extend((0..(n + 1) * (n + 1)).map(|i| {
                sample(at(
                    bounds,
                    (i % (n + 1)) as f64 / n as f64,
                    (i / (n + 1)) as f64 / n as f64,
                ))
            }));
            if n == INTERVALS || tile.within_error(tolerance, sample) {
                return tile;
            }
            tile.intervals *= 2;
        }
    }
    fn within_error(&self, tolerance: f64, sample: &impl Fn(Point) -> f64) -> bool {
        let n = self.intervals;
        (0..n * n).all(|i| {
            [
                (0.25, 0.25),
                (0.5, 0.5),
                (0.75, 0.75),
                (0.25, 0.75),
                (0.75, 0.25),
            ]
            .into_iter()
            .all(|(dx, dy)| {
                let (u, v) = (
                    ((i % n) as f64 + dx) / n as f64,
                    ((i / n) as f64 + dy) / n as f64,
                );
                (self.height(u, v) - sample(at(self.bounds, u, v))).abs() <= tolerance
            })
        })
    }
    fn height(&self, u: f64, v: f64) -> f64 {
        let n = self.intervals;
        let (x, y) = (u * n as f64, v * n as f64);
        let (i, j) = ((x as usize).min(n - 1), (y as usize).min(n - 1));
        let (a, b) = (x - i as f64, y - j as f64);
        let h = |dx, dy| self.heights[(j + dy) * (n + 1) + i + dx];
        let (south, north) = (mix(h(0, 0), h(1, 0), a), mix(h(0, 1), h(1, 1), a));
        let mut value = mix(south, north, b);
        if j == 0 {
            value += (1. - b) * (linear(&self.edges[0], u) - south);
        }
        if j + 1 == n {
            value += b * (linear(&self.edges[1], u) - north);
        }
        if i == 0 {
            value += (1. - a) * (linear(&self.edges[2], v) - mix(h(0, 0), h(0, 1), b));
        }
        if i + 1 == n {
            value += a * (linear(&self.edges[3], v) - mix(h(1, 0), h(1, 1), b));
        }
        value
    }
}

#[derive(Clone, Debug)]
pub struct Surface {
    domain: Bounds,
    fidelity: f64,
    tolerance: f64,
    tiles: BTreeMap<Key, Arc<Tile>>,
}
impl Surface {
    /// Write north-first publication pixels. Repeated windows can share the same buffer.
    pub fn raster_into(
        &self,
        grid: atlas_publication::raster::RasterGrid,
        fidelity: f64,
        out: &mut Vec<f32>,
    ) -> std::io::Result<()> {
        let count = grid.count()?;
        let width = grid.width as usize;
        atlas_hpc::try_collect_into(
            out,
            (0..count).map(|i| {
                let p = at(
                    grid.bounds,
                    ((i % width) as f64 + 0.5) / f64::from(grid.width),
                    1. - ((i / width) as f64 + 0.5) / f64::from(grid.height),
                );
                self.sample(p, fidelity)
                    .map_err(std::io::Error::other)?
                    .map(|v| v as f32)
                    .ok_or_else(|| std::io::Error::other("Terrain window is missing"))
            }),
        )
    }
    pub fn new(domain: Bounds, fidelity: f64, tolerance: f64) -> Result<Self, String> {
        if !valid(domain)
            || !fidelity.is_finite()
            || fidelity <= 0.
            || !tolerance.is_finite()
            || tolerance < 0.
        {
            return Err("Terrain needs finite bounds, positive sampling distance and a nonnegative height tolerance".into());
        }
        Ok(Self {
            domain,
            fidelity,
            tolerance,
            tiles: Default::default(),
        })
    }
    fn key(&self, p: Point) -> Key {
        let step = self.fidelity * INTERVALS as f64;
        let coord = |v: f64, lo: f64, hi: f64| {
            (((v - lo) / step).floor() as i64).min(((hi - lo) / step).ceil() as i64 - 1)
        };
        (
            coord(p[0], self.domain.0, self.domain.2),
            coord(p[1], self.domain.1, self.domain.3),
        )
    }
    fn bounds(&self, (i, j): Key) -> Bounds {
        let step = self.fidelity * INTERVALS as f64;
        let x = |i: i64| (self.domain.0 + i as f64 * step).min(self.domain.2);
        let y = |j: i64| (self.domain.1 + j as f64 * step).min(self.domain.3);
        Bounds(x(i), y(j), x(i + 1), y(j + 1))
    }
    pub fn materialize(&mut self, window: Bounds, sample: &impl Fn(Point) -> f64) {
        if !intersects(self.domain, window) {
            return;
        }
        let (west, south) = self.key([self.domain.0.max(window.0), self.domain.1.max(window.1)]);
        let (east, north) = self.key([window.2, window.3]);
        for j in south..=north {
            for i in west..=east {
                let bounds = self.bounds((i, j));
                self.tiles
                    .entry((i, j))
                    .or_insert_with(|| Arc::new(Tile::new(bounds, self.tolerance, sample)));
            }
        }
    }
    pub fn invalidate(&mut self, affected: Bounds) {
        self.tiles
            .retain(|_, tile| !intersects(tile.bounds, affected));
    }
    pub fn restore_tile(&mut self, key: (i64, i64), tile: Arc<Tile>) -> Result<(), String> {
        if tile.bounds != self.bounds(key) {
            return Err("Stored tile belongs to another terrain window".into());
        }
        self.tiles.insert(key, tile);
        Ok(())
    }
    pub fn tiles(&self) -> impl Iterator<Item = (&Key, &Arc<Tile>)> {
        self.tiles.iter()
    }
    pub fn storage(&self) -> (usize, usize, usize) {
        let samples = self
            .tiles
            .values()
            .map(|t| t.heights.len() + t.edges.len() * (INTERVALS + 1))
            .sum::<usize>();
        (
            self.tiles.len(),
            self.tiles
                .values()
                .filter(|t| Arc::strong_count(t) > 1)
                .count(),
            samples * size_of::<f64>(),
        )
    }
}
impl Sample for Surface {
    type Value = f64;
    fn sample(&self, p: Point, fidelity: f64) -> Result<Option<f64>, String> {
        if fidelity < self.fidelity || !contains(self.domain, p) {
            return Ok(None);
        }
        Ok(self.tiles.get(&self.key(p)).map(|tile| {
            let b = tile.bounds;
            tile.height((p[0] - b.0) / (b.2 - b.0), (p[1] - b.1) / (b.3 - b.1))
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neighbouring_resolutions_share_a_curved_edge_and_local_edits_share_distant_tiles() {
        let field = |[x, y]: Point| (y * 0.2).sin() + (x - 16.).max(0.).powi(2) * (y * 0.7).cos();
        let mut terrain = Surface::new(Bounds(0., 0., 64., 16.), 1., 0.05).unwrap();
        terrain.materialize(Bounds(0., 0., 31., 16.), &field);
        assert_eq!(terrain.tiles.len(), 2);
        assert!(terrain.tiles[&(0, 0)].intervals < terrain.tiles[&(1, 0)].intervals);
        assert!(
            (terrain.sample([16. - 1e-6, 4.3], 1.).unwrap().unwrap()
                - terrain.sample([16. + 1e-6, 4.3], 1.).unwrap().unwrap())
            .abs()
                < 1e-4
        );
        let mut edited = terrain.clone();
        edited.invalidate(Bounds(18., 3., 19., 5.));
        assert!(Arc::ptr_eq(&edited.tiles[&(0, 0)], &terrain.tiles[&(0, 0)]));
        assert!(edited.sample([18., 4.], 1.).unwrap().is_none());
        assert!(terrain.sample([18., 4.], 1.).unwrap().is_some());
    }
}
