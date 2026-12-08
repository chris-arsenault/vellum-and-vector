//! River polyline tracing along published [`WaterNetwork::reaches`] and wrap-aware
//! open-water A\* for `SeaLane` and `Ferry` steered by [`Wind`], [`Ocean`] surface
//! currents, world-fixed [`crate::chance::Noise`], coastal cabotage, sea-ice, and
//! [`Ocean::storms`] avoidance.
use super::affiliation::geometry_bounds;
use super::demand::{distance_along_line, DemandCorridor};
use super::overland::point_seg_dist;
use super::*;
use crate::civilization::settlements::occupation::{geometry_contains, in_bounds, normalize_point};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

/// Transverse half-width (in corridor steps) explored by open-water sea A\*.
const SEA_HALF_WIDTH: i32 = 12;
/// Coastal cabotage band (m) outside landmasses that gently attracts regional shipping.
const CABOTAGE_BAND_M: f64 = 120_000.;
/// Maximum distance (m) from a navigable river reach for snapping river-route endpoints.
const RIVER_SNAP_MAX_M: f64 = 40_000.;

struct StormBox {
    bounds: Bounds,
    width_m: f64,
    pts: Vec<Point>,
}

/// Pre-indexed marine routing environment shared across all sea lanes on a map.
pub(super) struct WaterEnv<'a> {
    land: Vec<(Bounds, &'a Geometry)>,
    sea_ice: Vec<(Bounds, &'a Geometry)>,
    storms: Vec<StormBox>,
    wind: Option<&'a Wind>,
    ocean: Option<&'a Ocean>,
    noise: &'a Noise,
    frame: Bounds,
    wrap: Option<f64>,
    mesh_m: f64,
}

impl<'a> WaterEnv<'a> {
    pub(super) fn new(inputs: &'a WaysInputs<'a>, noise: &'a Noise) -> Self {
        let land = inputs
            .continents
            .land
            .iter()
            .filter_map(|l| geometry_bounds(&l.geometry).map(|b| (b, &l.geometry)))
            .collect();
        let sea_ice = inputs
            .ice
            .map(|ice| {
                ice.records
                    .iter()
                    .filter(|r| r.kind.contains("ice"))
                    .filter_map(|r| geometry_bounds(&r.geometry).map(|b| (b, &r.geometry)))
                    .collect()
            })
            .unwrap_or_default();
        let storms = inputs
            .ocean
            .map(|oc| {
                oc.storms
                    .iter()
                    .filter_map(|s| {
                        let b = pts_bounds(&s.points)?;
                        Some(StormBox {
                            bounds: b,
                            width_m: s.width_metres.max(40_000.),
                            pts: s.points.clone(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            land,
            sea_ice,
            storms,
            wind: inputs.wind,
            ocean: inputs.ocean,
            noise,
            frame: inputs.frame,
            wrap: inputs.wrap,
            mesh_m: inputs.terrain.reading_m(),
        }
    }

    fn is_land(&self, p: Point) -> bool {
        let q = normalize_point(p, Some(self.frame), self.wrap);
        self.land
            .iter()
            .any(|&(b, g)| in_bounds(q, b) && geometry_contains(g, q))
    }

    fn near_coast(&self, p: Point) -> bool {
        let q = normalize_point(p, Some(self.frame), self.wrap);
        self.land.iter().any(|&(b, _)| {
            q[0] >= b.0 - CABOTAGE_BAND_M
                && q[0] <= b.2 + CABOTAGE_BAND_M
                && q[1] >= b.1 - CABOTAGE_BAND_M
                && q[1] <= b.3 + CABOTAGE_BAND_M
        })
    }

    fn in_sea_ice(&self, p: Point) -> bool {
        let q = normalize_point(p, Some(self.frame), self.wrap);
        self.sea_ice
            .iter()
            .any(|&(b, g)| in_bounds(q, b) && geometry_contains(g, q))
    }

    fn in_storm(&self, p: Point) -> bool {
        let q = normalize_point(p, Some(self.frame), self.wrap);
        for st in &self.storms {
            if q[0] < st.bounds.0 - st.width_m
                || q[0] > st.bounds.2 + st.width_m
                || q[1] < st.bounds.1 - st.width_m
                || q[1] > st.bounds.3 + st.width_m
            {
                continue;
            }
            if st
                .pts
                .windows(2)
                .any(|w| point_seg_dist(q, w[0], w[1]) <= st.width_m)
            {
                return true;
            }
        }
        false
    }
}

/// Trace a `Passage::RiverRoute` directly along published [`WaterNetwork::reaches`]
/// polylines between the corridor's river ports.
pub(super) fn realize_river(
    inputs: &WaysInputs<'_>,
    id: Id,
    corr: &DemandCorridor,
) -> Result<RealizedWay, String> {
    let raw = trace_river_chain(inputs, corr.from_pt, corr.to_pt)
        .unwrap_or_else(|| vec![corr.from_pt, corr.to_pt]);
    let mut pts: Vec<Point> = Vec::with_capacity(raw.len());
    for p in raw {
        if pts
            .last()
            .is_none_or(|&q| (p[0] - q[0]).hypot(p[1] - q[1]) > 0.05)
        {
            pts.push(p);
        }
    }
    if pts.len() < 2 {
        return Ok(None);
    }
    let geom = split_wrapped_line(&pts, inputs.frame, inputs.wrap);
    Ok(Some((
        Way {
            id,
            from: corr.from,
            to: corr.to,
            geometry: geom,
            mode: Passage::RiverRoute,
            use_weight: corr.use_weight,
            crossings: vec![],
            causes: vec!["navigable-river".into()],
        },
        vec![],
    )))
}

fn trace_river_chain(inputs: &WaysInputs<'_>, start: Point, goal: Point) -> Option<Vec<Point>> {
    let reaches = &inputs.water.reaches;
    if reaches.is_empty() {
        return None;
    }
    let id_to_idx: BTreeMap<Id, usize> =
        reaches.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
    let r_start = nearest_reach(reaches, start)?;
    let r_goal = nearest_reach(reaches, goal)?;

    // Build undirected adjacency over reaches for shortest reach-chain BFS.
    let mut adj = vec![vec![]; reaches.len()];
    for (i, r) in reaches.iter().enumerate() {
        if let Some(next_id) = r.downstream {
            if let Some(&j) = id_to_idx.get(&next_id) {
                adj[i].push(j);
                adj[j].push(i);
            }
        }
    }
    let chain = bfs_reach_chain(&adj, r_start, r_goal)?;
    let stitched = stitch_reach_chain(reaches, &chain, start, goal);
    (stitched.len() >= 2).then_some(stitched)
}

fn stitch_reach_chain(
    reaches: &[crate::hydrology::Reach],
    chain: &[usize],
    start: Point,
    goal: Point,
) -> Vec<Point> {
    let mut stitched: Vec<Point> = vec![start];
    if chain.len() == 1 {
        let rpts = reach_points(&reaches[chain[0]].geometry);
        stitched.extend(slice_polyline(&rpts, start, goal));
    } else {
        for (ci, &ri) in chain.iter().enumerate() {
            append_chain_reach(reaches, chain, ci, ri, start, goal, &mut stitched);
        }
    }
    stitched.push(goal);
    dedup_close(&mut stitched, 50.);
    stitched
}

#[allow(clippy::too_many_arguments)]
fn append_chain_reach(
    reaches: &[crate::hydrology::Reach],
    chain: &[usize],
    ci: usize,
    ri: usize,
    start: Point,
    goal: Point,
    out: &mut Vec<Point>,
) {
    let mut rpts = reach_points(&reaches[ri].geometry);
    if rpts.len() < 2 {
        return;
    }
    let target = if ci + 1 < chain.len() {
        reach_points(&reaches[chain[ci + 1]].geometry)
            .first()
            .copied()
            .unwrap_or(goal)
    } else {
        goal
    };
    if sq_dist(*rpts.first().unwrap(), target) < sq_dist(*rpts.last().unwrap(), target) {
        rpts.reverse();
    }
    if ci == 0 {
        let end_pt = *rpts.last().unwrap();
        out.extend(slice_polyline(&rpts, start, end_pt));
    } else if ci + 1 == chain.len() {
        let beg_pt = *rpts.first().unwrap();
        out.extend(slice_polyline(&rpts, beg_pt, goal));
    } else {
        out.extend(rpts);
    }
}

fn nearest_reach(reaches: &[crate::hydrology::Reach], p: Point) -> Option<usize> {
    reaches
        .iter()
        .enumerate()
        .map(|(i, r)| (i, distance_along_line(&r.geometry, p).0))
        .filter(|&(_, d)| d <= RIVER_SNAP_MAX_M)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn bfs_reach_chain(adj: &[Vec<usize>], start: usize, goal: usize) -> Option<Vec<usize>> {
    let mut prev = vec![usize::MAX; adj.len()];
    let mut seen = vec![false; adj.len()];
    let mut queue = VecDeque::from([start]);
    seen[start] = true;
    while let Some(u) = queue.pop_front() {
        if u == goal {
            let mut out = vec![goal];
            let mut cur = goal;
            while cur != start {
                cur = prev[cur];
                out.push(cur);
            }
            out.reverse();
            return Some(out);
        }
        for &v in &adj[u] {
            if !seen[v] {
                seen[v] = true;
                prev[v] = u;
                queue.push_back(v);
            }
        }
    }
    None
}

fn slice_polyline(pts: &[Point], a: Point, b: Point) -> Vec<Point> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let ia = nearest_vertex(pts, a);
    let ib = nearest_vertex(pts, b);
    if ia <= ib {
        pts[ia..=ib].to_vec()
    } else {
        let mut rev = pts[ib..=ia].to_vec();
        rev.reverse();
        rev
    }
}

fn nearest_vertex(pts: &[Point], p: Point) -> usize {
    pts.iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| sq_dist(**a, p).total_cmp(&sq_dist(**b, p)))
        .map_or(0, |(i, _)| i)
}

/// Realize one marine corridor (`SeaLane` or `Ferry`) via wrap-aware wind/current/coast/
/// noise-steered open-water A\*.
pub(super) fn realize_sea(
    inputs: &WaysInputs<'_>,
    env: &WaterEnv<'_>,
    id: Id,
    corr: &DemandCorridor,
) -> Result<RealizedWay, String> {
    let start = corr.from_pt;
    let target = unwrap_target(start, corr.to_pt, env.wrap);
    let raw = route_sea_patch(env, start, target);
    if raw.len() < 2 {
        return Ok(None);
    }
    let total_m: f64 = raw
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let mode = if total_m <= FERRY_MAX_M {
        Passage::Ferry
    } else {
        Passage::SeaLane
    };
    let mut causes = vec![];
    if mode == Passage::Ferry {
        causes.push("strait-ferry".into());
    } else if env.wind.is_some() || env.ocean.is_some() {
        causes.push("wind-and-current".into());
    }
    let geom = split_wrapped_line(&raw, env.frame, env.wrap);
    let _ = inputs;
    Ok(Some((
        Way {
            id,
            from: corr.from,
            to: corr.to,
            geometry: geom,
            mode,
            use_weight: corr.use_weight,
            crossings: vec![],
            causes,
        },
        vec![],
    )))
}

struct SeaPatch {
    origin: Point,
    u: Point,
    v: Point,
    step: f64,
    nx: usize,
    ny: usize,
    half_w: i32,
}

impl SeaPatch {
    fn index(&self, ix: usize, iy: usize) -> usize {
        iy * (self.nx + 1) + ix
    }
    fn world_point(&self, ix: usize, iy: usize) -> Point {
        let along = ix as f64 * self.step;
        let across = (iy as i32 - self.half_w) as f64 * self.step;
        [
            self.origin[0] + along * self.u[0] + across * self.v[0],
            self.origin[1] + along * self.u[1] + across * self.v[1],
        ]
    }
}

#[derive(Clone, Copy)]
struct SeaCell {
    pt: Point,
    passable: bool,
    base_mult: f64,
}

fn route_sea_patch(env: &WaterEnv<'_>, start: Point, goal: Point) -> Vec<Point> {
    let dx = goal[0] - start[0];
    let dy = goal[1] - start[1];
    let dist = dx.hypot(dy);
    if dist < 2_000. {
        return vec![start, goal];
    }

    let min_step = env.mesh_m.clamp(8_000., 28_000.);
    let nx = ((dist / min_step).round() as usize).clamp(12, 32);
    let step = dist / nx as f64;
    let half_w = SEA_HALF_WIDTH;
    let ny = (2 * half_w + 1) as usize;
    let patch = SeaPatch {
        origin: start,
        u: [dx / dist, dy / dist],
        v: [-dy / dist, dx / dist],
        step,
        nx,
        ny,
        half_w,
    };

    let harbour_r = (step * 1.45).max(24_000.);
    let cells = sample_sea_cells(&patch, env, start, goal, harbour_r);
    let start_idx = patch.index(0, half_w as usize);
    let goal_idx = patch.index(nx, half_w as usize);
    let indices = astar_sea(&patch, &cells, env, start_idx, goal_idx);

    let mut pts = Vec::with_capacity(indices.len());
    for (k, &idx) in indices.iter().enumerate() {
        let p = if k == 0 {
            start
        } else if k + 1 == indices.len() {
            goal
        } else {
            cells[idx].pt
        };
        pts.push(p);
    }
    chaikin(&pts, 1)
}

fn sample_sea_cells(
    patch: &SeaPatch,
    env: &WaterEnv<'_>,
    start: Point,
    goal: Point,
    harbour_r: f64,
) -> Vec<SeaCell> {
    let mut cells = Vec::with_capacity((patch.nx + 1) * patch.ny);
    for iy in 0..patch.ny {
        for ix in 0..=patch.nx {
            let pt = patch.world_point(ix, iy);
            let is_end = (ix == 0 || ix == patch.nx) && iy == patch.half_w as usize;
            let near_port = (pt[0] - start[0]).hypot(pt[1] - start[1]) <= harbour_r
                || (pt[0] - goal[0]).hypot(pt[1] - goal[1]) <= harbour_r;
            let in_y = pt[1] >= env.frame.1 && pt[1] <= env.frame.3;
            let land = env.is_land(pt);
            let passable = is_end || (in_y && (!land || near_port));
            let base_mult = if !passable {
                f64::INFINITY
            } else {
                let mut m = (1.0 + 0.30 * env.noise.signed(pt)).clamp(0.55, 1.75);
                if land && near_port && !is_end {
                    m *= 1.9;
                } else if env.near_coast(pt) {
                    m *= 0.88;
                }
                if env.in_sea_ice(pt) {
                    m *= 3.8;
                }
                if env.in_storm(pt) {
                    m *= 2.8;
                }
                m
            };
            cells.push(SeaCell {
                pt,
                passable,
                base_mult,
            });
        }
    }
    cells
}

fn astar_sea(
    patch: &SeaPatch,
    cells: &[SeaCell],
    env: &WaterEnv<'_>,
    start: usize,
    goal: usize,
) -> Vec<usize> {
    let n = cells.len();
    let mut g = vec![f64::INFINITY; n];
    let mut prev = vec![usize::MAX; n];
    let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
    let goal_pt = cells[goal].pt;
    g[start] = 0.;
    heap.push(Reverse((0f64.to_bits(), start)));

    let cols = patch.nx + 1;
    let dirs: [(i32, i32); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];

    while let Some(Reverse((_, u))) = heap.pop() {
        if u == goal {
            break;
        }
        let ux = (u % cols) as i32;
        let uy = (u / cols) as i32;
        for (dx, dy) in dirs {
            let vx = ux + dx;
            let vy = uy + dy;
            if vx < 0 || vx > patch.nx as i32 || vy < 0 || vy >= patch.ny as i32 {
                continue;
            }
            let v = patch.index(vx as usize, vy as usize);
            if !cells[v].passable {
                continue;
            }
            let cost = sea_step_cost(&cells[u], &cells[v], env);
            let cand = g[u] + cost;
            if cand < g[v] {
                g[v] = cand;
                prev[v] = u;
                let h = (cells[v].pt[0] - goal_pt[0]).hypot(cells[v].pt[1] - goal_pt[1]) * 0.35;
                heap.push(Reverse(((cand + h).to_bits(), v)));
            }
        }
    }

    if !g[goal].is_finite() {
        return vec![start, goal];
    }
    let mut out = vec![];
    let mut cur = goal;
    while cur != usize::MAX {
        out.push(cur);
        if cur == start {
            break;
        }
        cur = prev[cur];
    }
    out.reverse();
    out
}

fn sea_step_cost(a: &SeaCell, b: &SeaCell, env: &WaterEnv<'_>) -> f64 {
    let dx = b.pt[0] - a.pt[0];
    let dy = b.pt[1] - a.pt[1];
    let len = dx.hypot(dy).max(1.);
    let dir = [dx / len, dy / len];
    let mid = normalize_point(
        [0.5 * (a.pt[0] + b.pt[0]), 0.5 * (a.pt[1] + b.pt[1])],
        Some(env.frame),
        env.wrap,
    );

    let wind_mult = env.wind.map_or(1.0, |wind| {
        let w = wind.near(mid).vector;
        let speed = w[0].hypot(w[1]);
        if speed <= 1e-4 {
            return 1.0;
        }
        let dot = (dir[0] * w[0] + dir[1] * w[1]) / speed;
        let s = speed.min(1.5);
        if dot >= -0.2 {
            (1.0 - 0.32 * (dot + 0.2).min(1.2) * s).clamp(0.60, 1.0)
        } else {
            1.0 + 1.25 * (-dot - 0.2) * s
        }
    });

    let curr_mult = env
        .ocean
        .and_then(|oc| oc.sample(mid))
        .map_or(1.0, |marine| {
            let c = marine.vector;
            let speed = c[0].hypot(c[1]);
            if speed <= 1e-4 {
                return 1.0;
            }
            let dot = (dir[0] * c[0] + dir[1] * c[1]) / speed;
            let s = speed.min(1.5);
            if dot >= 0. {
                (1.0 - 0.36 * dot * s).clamp(0.58, 1.0)
            } else {
                1.0 + 1.05 * (-dot) * s
            }
        });

    len * 0.5 * (a.base_mult + b.base_mult) * wind_mult * curr_mult
}

fn unwrap_target(start: Point, goal: Point, wrap: Option<f64>) -> Point {
    let Some(w) = wrap.filter(|&w| w > 0.) else {
        return goal;
    };
    let mut best = goal[0];
    let mut best_dx = (goal[0] - start[0]).abs();
    for shift in [-w, w] {
        let cand = goal[0] + shift;
        let dx = (cand - start[0]).abs();
        if dx < best_dx {
            best_dx = dx;
            best = cand;
        }
    }
    [best, goal[1]]
}

fn split_wrapped_line(pts: &[Point], frame: Bounds, wrap: Option<f64>) -> Geometry {
    let Some(w) = wrap.filter(|&w| w > 0.) else {
        return line(pts);
    };
    let mut runs: Vec<Vec<Position>> = vec![vec![]];
    let mut prev_norm: Option<Point> = None;
    for &raw in pts {
        let p = normalize_point(raw, Some(frame), Some(w));
        if let Some(prev) = prev_norm {
            if (p[0] - prev[0]).abs() > w * 0.45 {
                runs.push(vec![]);
            }
        }
        runs.last_mut().unwrap().push(Position::XY(p));
        prev_norm = Some(p);
    }
    runs.retain(|r| r.len() >= 2);
    match runs.len() {
        0 => line(pts),
        1 => Geometry::LineString {
            coordinates: runs.pop().unwrap(),
        },
        _ => Geometry::MultiLineString { coordinates: runs },
    }
}

fn reach_points(g: &Geometry) -> Vec<Point> {
    crate::spatial::trace_paths(g)
        .into_iter()
        .max_by_key(|run| run.len())
        .into_iter()
        .flatten()
        .map(xy)
        .collect()
}

fn pts_bounds(pts: &[Point]) -> Option<Bounds> {
    if pts.is_empty() {
        return None;
    }
    let mut b = Bounds(
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for &p in pts {
        b.0 = b.0.min(p[0]);
        b.1 = b.1.min(p[1]);
        b.2 = b.2.max(p[0]);
        b.3 = b.3.max(p[1]);
    }
    Some(b)
}

fn sq_dist(a: Point, b: Point) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    dx * dx + dy * dy
}

fn dedup_close(pts: &mut Vec<Point>, tol: f64) {
    let tol2 = tol * tol;
    let mut out: Vec<Point> = Vec::with_capacity(pts.len());
    for &p in pts.iter() {
        if out.last().is_none_or(|&prev| sq_dist(prev, p) > tol2) {
            out.push(p);
        }
    }
    *pts = out;
}
