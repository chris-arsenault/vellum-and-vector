//! Sparse off-lattice multimodal trade graph over living settlements: overland region
//! links with Tobler slope and danger, asymmetric downstream/upstream rivers, seafaring-
//! gated coastal sea hops, paired Veil doors, and `WorldChronicle.corridors` discounts.
use super::*;
use crate::civilization::catalogues::GroundReader;
use crate::civilization::chronicle::{
    CorridorKind, EdgeMode, DOOR_PASSAGE_M, HARBOUR_TRANSFER_M, LANDING_TRANSFER_M,
    REGION_NAVIGABLE_DEPTH_M, RIVER_DOWN_RATIO, RIVER_UP_RATIO, SEA_COST_RATIO, TOBLER_SLOPE,
};
use crate::civilization::peoples::CultureLookup;
use crate::civilization::settlements::occupation::geometry_contains;
use crate::civilization::settlements::{dist_m, SettlementRole};
use crate::ecology::Relief;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Maximum open-water distance (m) for a direct coastal sea trade leg.
const SEA_TRADE_HOP_M: f64 = 1_200_000.;
/// Maximum distance (m) from a navigable river reach for a settlement to load/unload boats.
const RIVER_PORT_REACH_M: f64 = 25_000.;
/// Maximum distance (m) from a Veil tear for a settlement to access a door crossing.
const DOOR_ACCESS_M: f64 = 35_000.;
/// Maximum planar distance (m) for direct intra-region or adjacent-region overland edges.
const OVERLAND_PAIR_MAX_M: f64 = 900_000.;
/// Overland danger penalty when crossing dangerous wildlife country.
const DANGER_COST_MULT: f64 = 2.6;

/// Directional edge table keyed by `(min_node, max_node, mode)` storing `(cost_ab, cost_ba)`.
type EdgeMap = BTreeMap<(usize, usize, Mode), (f64, f64)>;

/// One undirected link between settlements `a` and `b` with asymmetric directional costs
/// (`cost_ab` from `a -> b`, `cost_ba` from `b -> a`) so rivers are cheaper downstream.
#[derive(Clone, Debug)]
pub(super) struct TradeEdge {
    pub(super) a: usize,
    pub(super) b: usize,
    pub(super) cost_ab: f64,
    pub(super) cost_ba: f64,
    pub(super) mode: Mode,
}

impl TradeEdge {
    pub(super) fn other(&self, u: usize) -> usize {
        if self.a == u {
            self.b
        } else {
            self.a
        }
    }

    pub(super) fn cost_from(&self, u: usize) -> f64 {
        if self.a == u {
            self.cost_ab
        } else {
            self.cost_ba
        }
    }
}

pub(super) struct TradeGraph {
    pub(super) edges: Vec<TradeEdge>,
    around: Vec<Vec<usize>>,
}

pub(super) struct Journeys {
    pub(super) cost: Vec<f64>,
    via: Vec<usize>,
}

impl Journeys {
    pub(super) fn route(&self, net: &TradeGraph, mut target: usize) -> Vec<usize> {
        let mut out = vec![];
        while self.via[target] != usize::MAX {
            let e = self.via[target];
            out.push(e);
            target = net.edges[e].other(target);
        }
        out.reverse();
        out
    }
}

impl TradeGraph {
    pub(super) fn build(
        inputs: &EconomyInputs<'_>,
        living: &[&Settlement],
        ground: &GroundReader<'_>,
        cultures_ix: &CultureLookup<'_>,
    ) -> Result<Self, String> {
        let n = living.len();
        let mut map: EdgeMap = BTreeMap::new();
        let regions = place_regions(inputs, living);
        add_overland_edges(inputs, living, &regions, ground, &mut map)?;
        add_river_edges(inputs, living, &mut map);
        add_sea_edges(inputs, living, &regions, ground, cultures_ix, &mut map)?;
        add_door_edges(inputs, living, &mut map);
        apply_chronicle_corridors(inputs, living, &mut map);

        let mut edges = Vec::with_capacity(map.len());
        let mut around = vec![vec![]; n];
        for ((a, b, mode), (cost_ab, cost_ba)) in map {
            let idx = edges.len();
            around[a].push(idx);
            around[b].push(idx);
            edges.push(TradeEdge {
                a,
                b,
                cost_ab,
                cost_ba,
                mode,
            });
        }
        Ok(Self { edges, around })
    }

    pub(super) fn journeys(&self, from: usize, open: &dyn Fn(&TradeEdge) -> bool) -> Journeys {
        let n = self.around.len();
        let mut cost = vec![f64::INFINITY; n];
        let mut via = vec![usize::MAX; n];
        let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
        cost[from] = 0.;
        heap.push(Reverse((0, from)));
        while let Some(Reverse((c_bits, u))) = heap.pop() {
            let c = f64::from_bits(c_bits);
            if c > cost[u] {
                continue;
            }
            for &ei in &self.around[u] {
                let edge = &self.edges[ei];
                if !open(edge) {
                    continue;
                }
                let v = edge.other(u);
                let next = c + edge.cost_from(u);
                if next < cost[v] {
                    cost[v] = next;
                    via[v] = ei;
                    heap.push(Reverse((next.to_bits(), v)));
                }
            }
        }
        Journeys { cost, via }
    }
}

fn upsert_edge(map: &mut EdgeMap, u: usize, v: usize, mode: Mode, cost_uv: f64, cost_vu: f64) {
    if u == v || !cost_uv.is_finite() || !cost_vu.is_finite() {
        return;
    }
    let (a, b, cab, cba) = if u < v {
        (u, v, cost_uv, cost_vu)
    } else {
        (v, u, cost_vu, cost_uv)
    };
    map.entry((a, b, mode))
        .and_modify(|e| {
            e.0 = e.0.min(cab);
            e.1 = e.1.min(cba);
        })
        .or_insert((cab, cba));
}

fn place_regions(inputs: &EconomyInputs<'_>, living: &[&Settlement]) -> Vec<Option<usize>> {
    living
        .iter()
        .map(|s| {
            inputs
                .natural
                .regions
                .iter()
                .position(|r| geometry_contains(&r.geometry, s.center))
        })
        .collect()
}

fn add_overland_edges(
    inputs: &EconomyInputs<'_>,
    living: &[&Settlement],
    regions: &[Option<usize>],
    ground: &GroundReader<'_>,
    map: &mut EdgeMap,
) -> Result<(), String> {
    let adj_regions = region_link_map(inputs);
    let n = living.len();
    let mut raw: Vec<(usize, usize, f64)> = vec![];
    for i in 0..n {
        let Some(ri) = regions[i] else { continue };
        for j in (i + 1)..n {
            let Some(rj) = regions[j] else { continue };
            let pass_m = if ri == rj {
                Some(inputs.natural.regions[ri].conditions.height_m)
            } else {
                adj_regions.get(&(ri.min(rj), ri.max(rj))).copied()
            };
            let Some(pass_m) = pass_m else { continue };
            let d = dist_m(living[i].center, living[j].center, inputs.wrap);
            if d > OVERLAND_PAIR_MAX_M {
                continue;
            }
            let cost = overland_cost(
                inputs,
                living[i].center,
                living[j].center,
                ri,
                rj,
                pass_m,
                d,
                ground,
            )?;
            raw.push((i, j, cost));
        }
    }
    // Gabriel-style pruning: drop redundant chords where a nearer intermediate town makes
    // two hops nearly as cheap, so transit traffic flows through crossroads.
    let pair_cost: BTreeMap<(usize, usize), f64> = raw
        .iter()
        .map(|&(a, b, c)| ((a.min(b), a.max(b)), c))
        .collect();
    for (i, j, c) in raw {
        let shadowed = (0..n).any(|m| {
            m != i
                && m != j
                && pair_cost
                    .get(&(i.min(m), i.max(m)))
                    .zip(pair_cost.get(&(j.min(m), j.max(m))))
                    .is_some_and(|(&ca, &cb)| ca + cb < c * 1.12)
        });
        if !shadowed {
            upsert_edge(map, i, j, Mode::Land, c, c);
        }
    }
    Ok(())
}

fn region_link_map(inputs: &EconomyInputs<'_>) -> BTreeMap<(usize, usize), f64> {
    let mut out = BTreeMap::new();
    for l in &inputs.natural.links {
        let a = l.a as usize;
        let b = l.b as usize;
        out.insert((a.min(b), a.max(b)), l.pass_m);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn overland_cost(
    inputs: &EconomyInputs<'_>,
    a: Point,
    b: Point,
    ra: usize,
    rb: usize,
    pass_m: f64,
    d: f64,
    ground: &GroundReader<'_>,
) -> Result<f64, String> {
    let regs = &inputs.natural.regions;
    let rise = (pass_m - regs[ra].conditions.height_m).abs()
        + (pass_m - regs[rb].conditions.height_m).abs();
    let slope = (rise / d.max(10_000.)).clamp(0., 1.);
    let grade = (1. + TOBLER_SLOPE * slope).clamp(1., 4.2);
    let relief_m = |r: Relief| -> f64 {
        match r {
            Relief::Mountain => 1.35,
            Relief::Ice => 2.6,
            _ => 1.,
        }
    };
    let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
    let hazard = if ground.at(mid)?.is_some_and(|g| g.hard_unpeopled) {
        DANGER_COST_MULT
    } else {
        1.
    };
    Ok(d.max(5_000.)
        * grade
        * relief_m(regs[ra].character.relief).max(relief_m(regs[rb].character.relief))
        * hazard)
}

/// Asymmetric river trade links along navigable reaches: downstream costs `RIVER_DOWN_RATIO`,
/// upstream costs `RIVER_UP_RATIO`.
fn add_river_edges(inputs: &EconomyInputs<'_>, living: &[&Settlement], map: &mut EdgeMap) {
    for reach in &inputs.water.reaches {
        if reach.depth_m < REGION_NAVIGABLE_DEPTH_M {
            continue;
        }
        let Some(path) = crate::spatial::trace_paths(&reach.geometry)
            .into_iter()
            .next()
        else {
            continue;
        };
        let pts: Vec<Point> = path.into_iter().map(xy).collect();
        if pts.len() < 2 {
            continue;
        }
        let mut on_river: Vec<(f64, usize)> = vec![];
        for (idx, s) in living.iter().enumerate() {
            if let Some(along) = project_onto_path(&pts, s.center, RIVER_PORT_REACH_M) {
                on_river.push((along, idx));
            }
        }
        on_river.sort_by(|a, b| a.0.total_cmp(&b.0));
        for w in on_river.windows(2) {
            let (d0, up_idx) = w[0];
            let (d1, down_idx) = w[1];
            let seg = (d1 - d0).max(4_000.);
            let down_cost = LANDING_TRANSFER_M + seg * RIVER_DOWN_RATIO;
            let up_cost = LANDING_TRANSFER_M + seg * RIVER_UP_RATIO;
            upsert_edge(map, up_idx, down_idx, Mode::River, down_cost, up_cost);
        }
    }
}

fn project_onto_path(pts: &[Point], p: Point, max_dist: f64) -> Option<f64> {
    let mut best_d2 = max_dist * max_dist;
    let mut best_along = None;
    let mut along = 0.;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let len = len2.sqrt();
        let t = if len2 > 0. {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
        } else {
            0.
        };
        let px = a[0] + t * dx;
        let py = a[1] + t * dy;
        let d2 = (p[0] - px).powi(2) + (p[1] - py).powi(2);
        if d2 <= best_d2 {
            best_d2 = d2;
            best_along = Some(along + t * len);
        }
        along += len;
    }
    best_along
}

fn add_sea_edges(
    inputs: &EconomyInputs<'_>,
    living: &[&Settlement],
    regions: &[Option<usize>],
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    map: &mut EdgeMap,
) -> Result<(), String> {
    let mut coastal: Vec<(usize, f64)> = vec![];
    for (idx, s) in living.iter().enumerate() {
        let is_port = s.role == SettlementRole::Port
            || s.functions.contains(&SettlementRole::Port)
            || ground.at(s.center)?.is_some_and(|g| g.shore > 0.15)
            || regions[idx].is_some_and(|ri| inputs.natural.regions[ri].conditions.coast_km > 0.);
        if !is_port {
            continue;
        }
        let sea = cultures_ix
            .at(s.center)?
            .map_or(0.35, |h| h.people.ways.seafaring);
        coastal.push((idx, sea));
    }
    for i in 0..coastal.len() {
        for j in (i + 1)..coastal.len() {
            let (u, su) = coastal[i];
            let (v, sv) = coastal[j];
            let d = dist_m(living[u].center, living[v].center, inputs.wrap);
            if d > SEA_TRADE_HOP_M {
                continue;
            }
            let skill = (0.5 * (su + sv)).clamp(0.1, 1.0);
            let cost = HARBOUR_TRANSFER_M + d * SEA_COST_RATIO / (0.45 + 0.55 * skill);
            upsert_edge(map, u, v, Mode::Sea, cost, cost);
        }
    }
    Ok(())
}

fn add_door_edges(inputs: &EconomyInputs<'_>, living: &[&Settlement], map: &mut EdgeMap) {
    let tears: BTreeMap<Id, Point> = inputs
        .magic
        .crafts()
        .flat_map(|(_, c)| &c.tears)
        .map(|t| (t.id, t.point))
        .collect();
    let nearest = |p: Point| {
        living
            .iter()
            .enumerate()
            .map(|(i, s)| (i, dist_m(s.center, p, inputs.wrap)))
            .filter(|&(_, d)| d <= DOOR_ACCESS_M)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    for tear in inputs.magic.crafts().flat_map(|(_, c)| &c.tears) {
        let Some(&q) = tear.partner.and_then(|pid| tears.get(&pid)) else {
            continue;
        };
        if let (Some(u), Some(v)) = (nearest(tear.point), nearest(q)) {
            upsert_edge(map, u, v, Mode::Door, DOOR_PASSAGE_M, DOOR_PASSAGE_M);
        }
    }
}

fn apply_chronicle_corridors(
    inputs: &EconomyInputs<'_>,
    living: &[&Settlement],
    map: &mut EdgeMap,
) {
    let Some(chron) = inputs.chronicle else {
        return;
    };
    let by_id: BTreeMap<Id, usize> = living.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    for corr in &chron.corridors {
        if corr.kind == CorridorKind::Contested {
            continue;
        }
        let (Some(&u), Some(&v)) = (by_id.get(&corr.from), by_id.get(&corr.to)) else {
            continue;
        };
        let mode = match corr.mode {
            EdgeMode::Land => Mode::Land,
            EdgeMode::River => Mode::River,
            EdgeMode::Sea => Mode::Sea,
            EdgeMode::Door => Mode::Door,
        };
        let (a, b) = (u.min(v), u.max(v));
        if let Some(e) = map.get_mut(&(a, b, mode)) {
            e.0 *= 0.85;
            e.1 *= 0.85;
        } else {
            let d = dist_m(living[u].center, living[v].center, inputs.wrap);
            let c = match mode {
                Mode::Door => DOOR_PASSAGE_M,
                Mode::Sea => (HARBOUR_TRANSFER_M + d * SEA_COST_RATIO) * 0.85,
                Mode::River => (LANDING_TRANSFER_M + d * RIVER_UP_RATIO) * 0.85,
                Mode::Land => d.max(10_000.) * 0.85,
            };
            upsert_edge(map, u, v, mode, c, c);
        }
    }
}
