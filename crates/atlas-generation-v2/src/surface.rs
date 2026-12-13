//! Requested terrain windows, with independent interior and shared boundary sampling,
//! plus dyadic quadtree subdivision inside [`DetailMap`] bands.
use crate::detail::DetailMap;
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
    edges: [Vec<f64>; 4],
    #[serde(default)]
    children: Option<Box<[Tile; 4]>>,
}

fn linear(values: &[f64], t: f64) -> f64 {
    if values.len() < 2 {
        return values.first().copied().unwrap_or(0.);
    }
    let u = t.clamp(0., 1.) * (values.len() - 1) as f64;
    let i = (u as usize).min(values.len() - 2);
    mix(values[i], values[i + 1], u - i as f64)
}

fn edge_bounds(b: Bounds, side: usize) -> Bounds {
    match side {
        0 => Bounds(b.0, b.1, b.2, b.1),
        1 => Bounds(b.0, b.3, b.2, b.3),
        2 => Bounds(b.0, b.1, b.0, b.3),
        _ => Bounds(b.2, b.1, b.2, b.3),
    }
}

fn sample_edge(
    bounds: Bounds,
    side: usize,
    count: usize,
    fidelity: f64,
    sample: &dyn Fn(Point, f64) -> f64,
) -> Vec<f64> {
    let n = count.max(1);
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let (u, v) = [(t, 0.), (t, 1.), (0., t), (1., t)][side];
            sample(at(bounds, u, v), fidelity)
        })
        .collect()
}

fn split_edge_vec(edge: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let mid = edge.len() / 2;
    (edge[..=mid].to_vec(), edge[mid..].to_vec())
}

impl Tile {
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }
    pub(crate) fn write_binary(&self, w: &mut crate::store::pack::BinWriter) -> Result<(), String> {
        w.write_bounds(self.bounds);
        w.write_u32(u32::try_from(self.intervals).map_err(|_| "Tile intervals overflow")?);
        w.write_f64_slice(&self.heights)?;
        for edge in &self.edges {
            w.write_f64_slice(edge)?;
        }
        match &self.children {
            Some(children) => {
                w.write_u8(1);
                for child in children.iter() {
                    child.write_binary(w)?;
                }
            }
            None => w.write_u8(0),
        }
        Ok(())
    }
    pub(crate) fn read_binary(r: &mut crate::store::pack::BinReader<'_>) -> Result<Self, String> {
        let bounds = r.read_bounds()?;
        let intervals = r.read_u32()? as usize;
        let heights = r.read_f64_slice()?;
        let edges = [
            r.read_f64_slice()?,
            r.read_f64_slice()?,
            r.read_f64_slice()?,
            r.read_f64_slice()?,
        ];
        let children = match r.read_u8()? {
            0 => None,
            1 => Some(Box::new([
                Self::read_binary(r)?,
                Self::read_binary(r)?,
                Self::read_binary(r)?,
                Self::read_binary(r)?,
            ])),
            tag => return Err(format!("Unknown tile children tag {tag}")),
        };
        Ok(Self {
            bounds,
            intervals,
            heights,
            edges,
            children,
        })
    }
    fn new(bounds: Bounds, tolerance: f64, sample: &impl Fn(Point) -> f64) -> Self {
        let base_step =
            ((bounds.2 - bounds.0).min(bounds.3 - bounds.1) / INTERVALS as f64).max(1e-6);
        let adapt = |p: Point, _: f64| sample(p);
        let edges =
            std::array::from_fn(|side| sample_edge(bounds, side, INTERVALS, base_step, &adapt));
        Self::build_node(
            bounds, edges, tolerance, base_step, base_step, 0, None, &adapt,
        )
    }

    fn new_adaptive(
        bounds: Bounds,
        base_fidelity: f64,
        target_fidelity: f64,
        tolerance: f64,
        detail: &DetailMap,
        sample: &dyn Fn(Point, f64) -> f64,
    ) -> Self {
        let floor = target_fidelity.max(1e-6);
        let finest_tile = detail.finest_in(bounds).max(floor);
        let tile_mult = ((base_fidelity / finest_tile).round() as usize)
            .next_power_of_two()
            .clamp(1, 32);
        let max_depth = tile_mult.ilog2() as usize;
        let edges = std::array::from_fn(|side| {
            let eb = edge_bounds(bounds, side);
            let finest_e = detail.finest_in(eb).max(floor);
            let mult = ((base_fidelity / finest_e).round() as usize)
                .next_power_of_two()
                .clamp(1, 32);
            sample_edge(bounds, side, INTERVALS * mult, finest_e, sample)
        });
        Self::build_node(
            bounds,
            edges,
            tolerance,
            base_fidelity,
            floor,
            max_depth,
            Some(detail),
            sample,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build_node(
        bounds: Bounds,
        edges: [Vec<f64>; 4],
        tolerance: f64,
        node_fidelity: f64,
        target_fidelity: f64,
        remaining_depth: usize,
        detail: Option<&DetailMap>,
        sample: &dyn Fn(Point, f64) -> f64,
    ) -> Self {
        let floor = target_fidelity.max(1e-6);
        let local_fid = detail
            .map_or(node_fidelity, |d| {
                d.finest_in(bounds).max(floor).min(node_fidelity)
            })
            .max(1e-6);
        let mut tile = Self {
            bounds,
            intervals: 1,
            heights: vec![],
            edges,
            children: None,
        };
        let needs_sub = remaining_depth > 0
            && detail.is_some_and(|d| d.finest_in(bounds).max(floor) < node_fidelity * 0.85);
        if needs_sub {
            tile.subdivide(
                tolerance,
                node_fidelity,
                floor,
                remaining_depth,
                detail,
                sample,
            );
            return tile;
        }
        let min_step = detail.map_or(node_fidelity, |d| d.finest_in(bounds).max(floor));
        let mut prev_n: usize = 0;
        let mut prev_heights: Vec<f64> = Vec::new();
        loop {
            let n = tile.intervals;
            let stride = n + 1;
            let mut next_heights = Vec::with_capacity(stride * stride);
            let prev_stride = prev_n + 1;
            for j in 0..=n {
                let v = j as f64 / n as f64;
                for i in 0..=n {
                    if prev_n > 0 && (i & 1) == 0 && (j & 1) == 0 {
                        next_heights.push(prev_heights[(j / 2) * prev_stride + (i / 2)]);
                    } else if j == 0 {
                        next_heights.push(linear(&tile.edges[0], i as f64 / n as f64));
                    } else if j == n {
                        next_heights.push(linear(&tile.edges[1], i as f64 / n as f64));
                    } else if i == 0 {
                        next_heights.push(linear(&tile.edges[2], v));
                    } else if i == n {
                        next_heights.push(linear(&tile.edges[3], v));
                    } else {
                        next_heights.push(sample(at(bounds, i as f64 / n as f64, v), local_fid));
                    }
                }
            }
            tile.heights = next_heights;
            let cell_step = (bounds.2 - bounds.0).min(bounds.3 - bounds.1) / n as f64;
            // Allow smooth leaves to stop once cell centers are dense enough (n >= 4 on
            // triggered leaves, n >= 2 on coarse leaves) instead of forcing every leaf to
            // n = INTERVALS, and short-circuit before within_error when n == INTERVALS.
            let can_converge = detail.is_none()
                || cell_step <= min_step * 4.05
                || (n >= 2 && min_step >= node_fidelity * 0.99);
            if n == INTERVALS || (can_converge && tile.within_error(tolerance, local_fid, sample)) {
                return tile;
            }
            prev_n = n;
            prev_heights = std::mem::take(&mut tile.heights);
            tile.intervals *= 2;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn subdivide(
        &mut self,
        tolerance: f64,
        node_fidelity: f64,
        target_fidelity: f64,
        remaining_depth: usize,
        detail: Option<&DetailMap>,
        sample: &dyn Fn(Point, f64) -> f64,
    ) {
        let b = self.bounds;
        let mx = 0.5 * (b.0 + b.2);
        let my = 0.5 * (b.1 + b.3);
        let child_fid = node_fidelity * 0.5;
        let h_fid = detail
            .map_or(child_fid, |d| {
                d.finest_in(Bounds(b.0, my, b.2, my))
                    .max(target_fidelity)
                    .min(child_fid)
            })
            .max(1e-6);
        let v_fid = detail
            .map_or(child_fid, |d| {
                d.finest_in(Bounds(mx, b.1, mx, b.3))
                    .max(target_fidelity)
                    .min(child_fid)
            })
            .max(1e-6);
        let h_mult = ((node_fidelity / h_fid).round() as usize)
            .next_power_of_two()
            .clamp(2, 64);
        let v_mult = ((node_fidelity / v_fid).round() as usize)
            .next_power_of_two()
            .clamp(2, 64);
        let mid_h = (0..=INTERVALS * h_mult)
            .map(|i| {
                let t = i as f64 / (INTERVALS * h_mult) as f64;
                sample([mix(b.0, b.2, t), my], h_fid)
            })
            .collect::<Vec<_>>();
        let mid_v = (0..=INTERVALS * v_mult)
            .map(|i| {
                let t = i as f64 / (INTERVALS * v_mult) as f64;
                sample([mx, mix(b.1, b.3, t)], v_fid)
            })
            .collect::<Vec<_>>();
        let (s0, s1) = split_edge_vec(&self.edges[0]);
        let (n0, n1) = split_edge_vec(&self.edges[1]);
        let (w0, w1) = split_edge_vec(&self.edges[2]);
        let (e0, e1) = split_edge_vec(&self.edges[3]);
        let (mh0, mh1) = split_edge_vec(&mid_h);
        let (mv0, mv1) = split_edge_vec(&mid_v);
        let next_d = remaining_depth - 1;
        let sw = Self::build_node(
            Bounds(b.0, b.1, mx, my),
            [s0, mh0.clone(), w0, mv0.clone()],
            tolerance,
            child_fid,
            target_fidelity,
            next_d,
            detail,
            sample,
        );
        let se = Self::build_node(
            Bounds(mx, b.1, b.2, my),
            [s1, mh1.clone(), mv0, e0],
            tolerance,
            child_fid,
            target_fidelity,
            next_d,
            detail,
            sample,
        );
        let nw = Self::build_node(
            Bounds(b.0, my, mx, b.3),
            [mh0, n0, w1, mv1.clone()],
            tolerance,
            child_fid,
            target_fidelity,
            next_d,
            detail,
            sample,
        );
        let ne = Self::build_node(
            Bounds(mx, my, b.2, b.3),
            [mh1, n1, mv1, e1],
            tolerance,
            child_fid,
            target_fidelity,
            next_d,
            detail,
            sample,
        );
        self.heights.clear();
        self.children = Some(Box::new([sw, se, nw, ne]));
    }

    fn within_error(
        &self,
        tolerance: f64,
        local_fid: f64,
        sample: &dyn Fn(Point, f64) -> f64,
    ) -> bool {
        let n = self.intervals;
        let check = |i: usize, dx: f64, dy: f64| -> bool {
            let (u, v) = (
                ((i % n) as f64 + dx) / n as f64,
                ((i / n) as f64 + dy) / n as f64,
            );
            (self.height(u, v) - sample(at(self.bounds, u, v), local_fid)).abs() <= tolerance
        };
        // Check cell centers to verify smoothness without burning 4x extra quarter-probes
        // per cell (at n=8, 5*n^2 = 320 probes exceeded the 208 samples of simply refining).
        (0..n * n).all(|i| check(i, 0.5, 0.5))
    }

    fn sample_at(&self, p: Point) -> f64 {
        if let Some(children) = &self.children {
            let mx = 0.5 * (self.bounds.0 + self.bounds.2);
            let my = 0.5 * (self.bounds.1 + self.bounds.3);
            let idx = usize::from(p[0] >= mx) + 2 * usize::from(p[1] >= my);
            return children[idx].sample_at(p);
        }
        let b = self.bounds;
        self.height((p[0] - b.0) / (b.2 - b.0), (p[1] - b.1) / (b.3 - b.1))
    }

    fn sample_count(&self) -> usize {
        let own = self.heights.len() + self.edges.iter().map(Vec::len).sum::<usize>();
        own + self
            .children
            .as_ref()
            .map_or(0, |ch| ch.iter().map(Self::sample_count).sum())
    }

    #[cfg(test)]
    fn leaf_count(&self) -> usize {
        self.children
            .as_ref()
            .map_or(1, |ch| ch.iter().map(Self::leaf_count).sum())
    }

    fn finest_step(&self) -> f64 {
        if let Some(children) = &self.children {
            return children
                .iter()
                .map(Self::finest_step)
                .fold(f64::INFINITY, f64::min);
        }
        let span = (self.bounds.2 - self.bounds.0).min(self.bounds.3 - self.bounds.1);
        span / INTERVALS as f64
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
    min_fidelity: f64,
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
            min_fidelity: fidelity,
            tolerance,
            tiles: Default::default(),
        })
    }
    pub fn fidelity(&self) -> f64 {
        self.fidelity
    }
    pub fn domain(&self) -> Bounds {
        self.domain
    }
    pub fn tolerance(&self) -> f64 {
        self.tolerance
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
    pub fn materialize_adaptive(
        &mut self,
        window: Bounds,
        detail: &DetailMap,
        target_fidelity: f64,
        sample: &dyn Fn(Point, f64) -> f64,
    ) {
        if !intersects(self.domain, window) {
            return;
        }
        self.min_fidelity = self
            .min_fidelity
            .min(detail.finest_m())
            .min(target_fidelity);
        let (west, south) = self.key([self.domain.0.max(window.0), self.domain.1.max(window.1)]);
        let (east, north) = self.key([window.2, window.3]);
        for j in south..=north {
            for i in west..=east {
                let bounds = self.bounds((i, j));
                let fid = self.fidelity;
                let tol = self.tolerance;
                self.tiles.entry((i, j)).or_insert_with(|| {
                    Arc::new(Tile::new_adaptive(
                        bounds,
                        fid,
                        target_fidelity,
                        tol,
                        detail,
                        sample,
                    ))
                });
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
        self.min_fidelity = self.min_fidelity.min(tile.finest_step());
        self.tiles.insert(key, tile);
        Ok(())
    }
    pub fn tiles(&self) -> impl Iterator<Item = (&Key, &Arc<Tile>)> {
        self.tiles.iter()
    }
    pub fn storage(&self) -> (usize, usize, usize) {
        let samples = self.tiles.values().map(|t| t.sample_count()).sum::<usize>();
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
        if fidelity < self.min_fidelity * 0.999 || !contains(self.domain, p) {
            return Ok(None);
        }
        Ok(self.tiles.get(&self.key(p)).map(|tile| tile.sample_at(p)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::detail::DetailTrigger;
    use crate::scale::WorldFrame;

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

    #[test]
    fn adaptive_quadtree_tiles_resolve_sub_cell_crater_rim_with_c0_shared_edges() {
        let domain = Bounds(0., 0., 32_000., 16_000.);
        let world = WorldFrame {
            bounds: domain,
            geography: None,
        };
        let crater_c = [16_000., 8_000.];
        let crater_r = 900.;
        let detail = DetailMap::build(
            world,
            domain,
            1_000.,
            8,
            vec![DetailTrigger::crater(crater_c, crater_r)],
        );
        // Sub-kilometre crater ring crossing the x = 16 km tile boundary.
        let field = |p: Point, _fid: f64| {
            let d = (p[0] - crater_c[0]).hypot(p[1] - crater_c[1]);
            let rim = (-((d - crater_r) / 220.).powi(2)).exp() * 450.;
            let bowl = if d < crater_r {
                -280. * (1. - (d / crater_r).powi(2))
            } else {
                0.
            };
            100. + rim + bowl
        };
        let mut coarse = Surface::new(domain, 1_000., 2.0).unwrap();
        coarse.materialize(domain, &|p| field(p, 1_000.));
        let mut adaptive = Surface::new(domain, 1_000., 2.0).unwrap();
        adaptive.materialize_adaptive(domain, &detail, detail.finest_m(), &field);

        // Adaptive tiles subdivide around the crater while leaving distant corners unsplit.
        assert!(adaptive.tiles[&(0, 0)].leaf_count() > 1);
        assert!(adaptive.tiles[&(1, 0)].leaf_count() > 1);
        let rim_pt = [crater_c[0] + crater_r, crater_c[1]];
        let h_true = field(rim_pt, 125.);
        let h_coarse = coarse.sample(rim_pt, 1_000.).unwrap().unwrap();
        let h_adapt = adaptive.sample(rim_pt, 125.).unwrap().unwrap();
        assert!(
            (h_adapt - h_true).abs() < 40. && (h_coarse - h_true).abs() > 400.,
            "adaptive surface ({h_adapt:.1} m vs true {h_true:.1} m) must resolve 900 m crater rim missed by 1x ({h_coarse:.1} m)"
        );
        // C0 continuity across the x = 16 km tile seam and y = 8 km quadrant seam.
        for y in [3_100., 7_250., 8_000., 8_900., 12_400.] {
            let left = adaptive.sample([16_000. - 1e-3, y], 125.).unwrap().unwrap();
            let right = adaptive.sample([16_000. + 1e-3, y], 125.).unwrap().unwrap();
            assert!(
                (left - right).abs() < 0.5,
                "C0 crack across x=16 km seam at y={y}: {left} vs {right}"
            );
        }
    }

    #[test]
    fn adaptive_surface_stays_coarse_on_quiet_domain_and_respects_target_fidelity_floor() {
        let domain = Bounds(0., 0., 32_000., 16_000.);
        let world = WorldFrame {
            bounds: domain,
            geography: None,
        };
        let flat = |[x, y]: Point, _fid: f64| 50. + 1e-4 * x + 5e-5 * y;

        // Zero triggers: tiles remain unsplit 1x while still answering queries at 8x fidelity.
        let empty = DetailMap::build(world, domain, 1_000., 8, Vec::new());
        let mut quiet = Surface::new(domain, 1_000., 2.0).unwrap();
        quiet.materialize_adaptive(domain, &empty, 125., &flat);
        assert_eq!(quiet.tiles[&(0, 0)].leaf_count(), 1);
        assert_eq!(quiet.tiles[&(1, 0)].leaf_count(), 1);
        assert!(quiet.sample([8_000., 8_000.], 125.).unwrap().is_some());

        // Trigger wants 8x (125 m), but target_fidelity requests 4x (250 m): subdivision stops
        // at 4x rather than wasting 8x sub-pixel work.
        let detail = DetailMap::build(
            world,
            domain,
            1_000.,
            8,
            vec![DetailTrigger::crater([16_000., 8_000.], 900.)],
        );
        let mut capped = Surface::new(domain, 1_000., 2.0).unwrap();
        capped.materialize_adaptive(domain, &detail, 250., &flat);
        let mut full = Surface::new(domain, 1_000., 2.0).unwrap();
        full.materialize_adaptive(domain, &detail, 125., &flat);
        let capped_samples = capped.storage().2;
        let full_samples = full.storage().2;
        assert!(
            capped_samples < full_samples,
            "target_fidelity 250 m ({capped_samples} B) should use fewer samples than 125 m ({full_samples} B)"
        );
        assert!(capped.sample([16_000., 8_000.], 250.).unwrap().is_some());
    }
}
