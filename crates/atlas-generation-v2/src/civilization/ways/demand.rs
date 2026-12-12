//! Sparse off-lattice multimodal settlement demand graph and absolute load classification.
//!
//! Accumulates `Trade`, `Rule`, `Pilgrimage`, `Market`, and authored `required` trips
//! over a Gabriel-pruned overland + navigable river + wind/current sea + Veil door graph,
//! then classifies corridors by absolute `density`-scaled load thresholds (no quantiles).
use super::*;
use crate::civilization::chronicle::{
    DOOR_PASSAGE_M, HARBOUR_TRANSFER_M, LANDING_TRANSFER_M, NAVIGABLE_DEPTH_M,
    REGION_NAVIGABLE_DEPTH_M, RIVER_DOWN_RATIO, RIVER_UP_RATIO, SEA_COST_RATIO, TOBLER_SLOPE,
};
use crate::civilization::settlements::occupation::geometry_contains;
use atlas_catalogue::Closed;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Absolute overland load thresholds (annual load units at `density = 0.56`).
const HIGHWAY_LOAD: f64 = 2_600.;
const ROAD_LOAD: f64 = 650.;
const TRACK_LOAD: f64 = 160.;
/// Faintest non-required overland trail drawn at World scale (`Region` keeps all trails).
const WORLD_MIN_TRAIL_LOAD: f64 = 45.;
/// Guaranteed load applied to authored `controls.required` pairs.
const REQUIRED_LOAD: f64 = 50_000.;
/// Maximum overland chord distance (m) for candidate inter-settlement links.
const WORLD_OVERLAND_MAX_M: f64 = 950_000.;
const REGION_OVERLAND_MAX_M: f64 = 240_000.;
/// Maximum sea-hop distance (m) between ports.
const WORLD_SEA_MAX_M: f64 = 1_500_000.;
const REGION_SEA_MAX_M: f64 = 450_000.;
/// Maximum distance (m) from a navigable river reach or Veil tear for port access.
const RIVER_PORT_ACCESS_M: f64 = 32_000.;
const DOOR_ACCESS_M: f64 = 38_000.;
/// Pilgrimage travel-cost horizon (m of level road equivalent).
const PILGRIMAGE_HORIZON_M: f64 = 700_000.;
/// Customs / border friction multiplier crossing between `Relation::Rival` polities.
const RIVAL_BORDER_MULT: f64 = 1.45;
/// Avoidance multiplier when an overland link crosses `controls.protected` geometry.
const PROTECTED_EDGE_MULT: f64 = 4.5;

type EdgeMap = BTreeMap<(usize, usize, Mode), (f64, f64)>;

/// One used inter-settlement corridor ready for physical path realization.
#[derive(Clone, Debug)]
pub(super) struct DemandCorridor {
    pub from: Id,
    pub to: Id,
    pub from_pt: Point,
    pub to_pt: Point,
    pub mode: Passage,
    pub load: f64,
    pub use_weight: f64,
    pub required: bool,
}

pub(super) struct DemandPlan {
    pub corridors: Vec<DemandCorridor>,
    pub journeys: Vec<Journey>,
}

#[derive(Clone, Debug)]
struct DemandEdge {
    a: usize,
    b: usize,
    cost_ab: f64,
    cost_ba: f64,
    mode: Mode,
}

impl DemandEdge {
    fn other(&self, u: usize) -> usize {
        if self.a == u {
            self.b
        } else {
            self.a
        }
    }
    fn cost_from(&self, u: usize) -> f64 {
        if self.a == u {
            self.cost_ab
        } else {
            self.cost_ba
        }
    }
}

struct DemandGraph<'a> {
    places: Vec<&'a Settlement>,
    index: BTreeMap<Id, usize>,
    edges: Vec<DemandEdge>,
    around: Vec<Vec<usize>>,
    load: Vec<f64>,
    required_edge: Vec<bool>,
    journeys: Vec<Journey>,
}

/// Build the sparse multimodal demand graph, accumulate all societal journeys, and return
/// classified corridors sorted from heaviest trunk to lightest feeder.
pub(super) fn build_demand(
    inputs: &WaysInputs<'_>,
    controls: &WayControls,
) -> Result<DemandPlan, String> {
    let places: Vec<&Settlement> = inputs
        .settlements
        .centers
        .iter()
        .filter(|s| s.status != PlaceStatus::Ruined)
        .collect();
    let index: BTreeMap<Id, usize> = places.iter().enumerate().map(|(i, s)| (s.id, i)).collect();

    let mut graph = DemandGraph::build(inputs, controls, places, index)?;
    graph.add_trade(inputs, controls);
    graph.add_markets();
    graph.add_rule(inputs, controls);
    graph.add_pilgrims(controls);
    graph.add_required(inputs, controls)?;

    let corridors = graph.classify(inputs, controls);
    Ok(DemandPlan {
        corridors,
        journeys: graph.journeys,
    })
}

impl<'a> DemandGraph<'a> {
    fn build(
        inputs: &WaysInputs<'_>,
        controls: &WayControls,
        places: Vec<&'a Settlement>,
        index: BTreeMap<Id, usize>,
    ) -> Result<Self, String> {
        let n = places.len();
        let mut edge_map: EdgeMap = BTreeMap::new();
        let regions = place_regions(inputs, &places);
        let landmasses = place_landmasses(inputs, &places);

        add_overland_edges(
            inputs,
            controls,
            &places,
            &regions,
            &landmasses,
            &mut edge_map,
        )?;
        add_river_edges(inputs, &places, &mut edge_map);
        add_sea_edges(inputs, &places, &mut edge_map)?;
        add_door_edges(inputs, &places, &mut edge_map);
        apply_chronicle_corridors(inputs, &index, &mut edge_map);

        let mut edges = Vec::with_capacity(edge_map.len());
        let mut around = vec![vec![]; n];
        for ((a, b, mode), (cost_ab, cost_ba)) in edge_map {
            let e = edges.len();
            around[a].push(e);
            around[b].push(e);
            edges.push(DemandEdge {
                a,
                b,
                cost_ab,
                cost_ba,
                mode,
            });
        }
        let m = edges.len();
        Ok(Self {
            places,
            index,
            edges,
            around,
            load: vec![0.; m],
            required_edge: vec![false; m],
            journeys: vec![],
        })
    }

    fn shortest(
        &self,
        from: usize,
        allowed: &dyn Fn(&DemandEdge) -> bool,
    ) -> (Vec<f64>, Vec<usize>) {
        let n = self.places.len();
        let mut cost = vec![f64::INFINITY; n];
        let mut via = vec![usize::MAX; n];
        let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
        cost[from] = 0.;
        heap.push(Reverse((0f64.to_bits(), from)));
        while let Some(Reverse((bits, u))) = heap.pop() {
            let d = f64::from_bits(bits);
            if d > cost[u] {
                continue;
            }
            for &ei in &self.around[u] {
                let edge = &self.edges[ei];
                if !allowed(edge) {
                    continue;
                }
                let v = edge.other(u);
                let next = d + edge.cost_from(u);
                if next < cost[v] {
                    cost[v] = next;
                    via[v] = ei;
                    heap.push(Reverse((next.to_bits(), v)));
                }
            }
        }
        (cost, via)
    }

    fn lay(
        &mut self,
        endpoints: (usize, usize),
        weight: f64,
        purpose: Purpose,
        allowed: &dyn Fn(&DemandEdge) -> bool,
        required: bool,
    ) -> bool {
        let (from, to) = endpoints;
        if from == to || weight <= 0. {
            return false;
        }
        let (cost, via) = self.shortest(from, allowed);
        if !cost[to].is_finite() {
            return false;
        }
        let mut cur = to;
        while via[cur] != usize::MAX {
            let e = via[cur];
            self.load[e] += weight;
            if required {
                self.required_edge[e] = true;
            }
            cur = self.edges[e].other(cur);
        }
        self.journeys.push(Journey {
            from: self.places[from].id,
            to: self.places[to].id,
            purpose,
            cost: cost[to].round(),
        });
        true
    }

    fn add_trade(&mut self, inputs: &WaysInputs<'_>, controls: &WayControls) {
        if controls.trade <= 0. {
            return;
        }
        let mut routed_pairs: BTreeSet<(Id, Id)> = BTreeSet::new();
        for ex in &inputs.economy.exchanges {
            let (Some(&u), Some(&v)) = (self.index.get(&ex.from), self.index.get(&ex.to)) else {
                continue;
            };
            let w = ex.volume * ex.cargo.item().value * controls.trade;
            let preferred = ex.mode;
            let ok = self.lay((u, v), w, Purpose::Trade, &|e| e.mode == preferred, false)
                || self.lay((u, v), w, Purpose::Trade, &|_| true, false);
            if ok {
                let key = if ex.from <= ex.to {
                    (ex.from, ex.to)
                } else {
                    (ex.to, ex.from)
                };
                routed_pairs.insert(key);
            }
        }
        // Carry any explicit economy traffic links not already represented by exchanges.
        for &(a, b, t) in &inputs.economy.traffic {
            let key = if a <= b { (a, b) } else { (b, a) };
            if routed_pairs.contains(&key) {
                continue;
            }
            if let (Some(&u), Some(&v)) = (self.index.get(&a), self.index.get(&b)) {
                self.lay((u, v), t * controls.trade, Purpose::Trade, &|_| true, false);
            }
        }
    }

    fn add_markets(&mut self) {
        let trips: Vec<(usize, usize, f64)> = self
            .places
            .iter()
            .enumerate()
            .filter_map(|(k, s)| {
                let m = s.satellite_of.and_then(|id| self.index.get(&id).copied())?;
                let w = s.census.unwrap_or(200) as f64 * 0.05 + 50.;
                Some((k, m, w))
            })
            .collect();
        for (u, v, w) in trips {
            self.lay((u, v), w, Purpose::Market, &|_| true, false);
        }
    }

    fn add_rule(&mut self, inputs: &WaysInputs<'_>, controls: &WayControls) {
        if controls.travel <= 0. {
            return;
        }
        let frontier_forts: BTreeSet<Id> = inputs
            .chronicle
            .map(|c| {
                c.places
                    .iter()
                    .filter(|p| p.primary_role.is_fortified())
                    .map(|p| p.id)
                    .collect()
            })
            .unwrap_or_default();

        for polity in &inputs.realms.polities {
            let Some(&cap) = self.index.get(&polity.capital) else {
                continue;
            };
            let mut targets: BTreeSet<Id> = polity.seats.iter().copied().collect();
            for &sid in &polity.controlled {
                if frontier_forts.contains(&sid) || polity.contested.contains(&sid) {
                    targets.insert(sid);
                }
            }
            for sid in targets {
                if sid == polity.capital {
                    continue;
                }
                if let Some(&k) = self.index.get(&sid) {
                    let census = self.places[k].census.unwrap_or(1_500) as f64;
                    let w = (census * 0.08 + 180.) * controls.travel;
                    self.lay((cap, k), w, Purpose::Rule, &|_| true, false);
                }
            }
        }
    }

    fn add_pilgrims(&mut self, controls: &WayControls) {
        if controls.travel <= 0. {
            return;
        }
        let faith_of = |s: &Settlement| s.community.faiths.first().map(|f| f.0);
        let holy: Vec<(usize, Id)> = self
            .places
            .iter()
            .enumerate()
            .filter(|(_, s)| s.functions.contains(&SettlementRole::Sanctuary))
            .filter_map(|(k, s)| faith_of(s).map(|f| (k, f)))
            .collect();

        for (k, faith) in holy {
            let (dist, _) = self.shortest(k, &|_| true);
            let mut pilgrims: Vec<(usize, f64)> = (0..self.places.len())
                .filter(|&m| {
                    m != k
                        && faith_of(self.places[m]) == Some(faith)
                        && dist[m] <= PILGRIMAGE_HORIZON_M
                })
                .map(|m| (m, self.places[m].census.unwrap_or(500) as f64))
                .collect();
            pilgrims.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (m, pop) in pilgrims.into_iter().take(6) {
                self.lay(
                    (m, k),
                    (pop * 0.02 + 80.) * controls.travel,
                    Purpose::Pilgrimage,
                    &|_| true,
                    false,
                );
            }
        }
    }

    fn add_required(
        &mut self,
        inputs: &WaysInputs<'_>,
        controls: &WayControls,
    ) -> Result<(), String> {
        for &(a, b) in &controls.required {
            let (Some(&u), Some(&v)) = (self.index.get(&a), self.index.get(&b)) else {
                return Err("A required route needs two settlements on this map".into());
            };
            if !self.lay((u, v), REQUIRED_LOAD, Purpose::Trade, &|_| true, true) {
                // Guarantee direct connectivity for an explicitly authored required route.
                let d =
                    dist_m(self.places[u].center, self.places[v].center, inputs.wrap).max(1_000.);
                let idx = self.edges.len();
                self.edges.push(DemandEdge {
                    a: u,
                    b: v,
                    cost_ab: d,
                    cost_ba: d,
                    mode: Mode::Land,
                });
                self.around[u].push(idx);
                self.around[v].push(idx);
                self.load.push(REQUIRED_LOAD);
                self.required_edge.push(true);
                self.journeys.push(Journey {
                    from: a,
                    to: b,
                    purpose: Purpose::Trade,
                    cost: d.round(),
                });
            }
        }
        Ok(())
    }

    fn classify(&self, inputs: &WaysInputs<'_>, controls: &WayControls) -> Vec<DemandCorridor> {
        let scale = (1.65 - 1.15 * controls.density).max(0.25);
        let hw = HIGHWAY_LOAD * scale;
        let rd = ROAD_LOAD * scale;
        let tr = TRACK_LOAD * scale;
        let world_floor = WORLD_MIN_TRAIL_LOAD * scale;

        let mut out = vec![];
        for (ei, edge) in self.edges.iter().enumerate() {
            let load = self.load[ei];
            if load <= 0. {
                continue;
            }
            let req = self.required_edge[ei];
            let from = self.places[edge.a];
            let to = self.places[edge.b];
            let span = dist_m(from.center, to.center, inputs.wrap);
            let mode = match edge.mode {
                Mode::River => Passage::RiverRoute,
                Mode::Door => Passage::DoorPassage,
                Mode::Sea => {
                    if span <= FERRY_MAX_M {
                        Passage::Ferry
                    } else {
                        Passage::SeaLane
                    }
                }
                Mode::Land => {
                    if load >= hw {
                        Passage::Highway
                    } else if load >= rd {
                        Passage::Road
                    } else if load >= tr {
                        Passage::Track
                    } else if inputs.detail == Detail::World && !req && load < world_floor {
                        continue;
                    } else {
                        Passage::Trail
                    }
                }
            };
            let use_weight = (load / ROAD_LOAD).ln_1p() * 2.;
            out.push(DemandCorridor {
                from: from.id,
                to: to.id,
                from_pt: from.center,
                to_pt: to.center,
                mode,
                load,
                use_weight,
                required: req,
            });
        }
        out.sort_by(|a, b| {
            b.load
                .total_cmp(&a.load)
                .then_with(|| a.from.cmp(&b.from))
                .then_with(|| a.to.cmp(&b.to))
        });
        out
    }
}

fn place_regions(inputs: &WaysInputs<'_>, places: &[&Settlement]) -> Vec<Option<usize>> {
    places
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

fn place_landmasses(inputs: &WaysInputs<'_>, places: &[&Settlement]) -> Vec<Option<usize>> {
    if inputs.continents.land.is_empty() {
        return vec![Some(0); places.len()];
    }
    places
        .iter()
        .map(|s| {
            inputs
                .continents
                .land
                .iter()
                .position(|l| geometry_contains(&l.geometry, s.center))
        })
        .collect()
}

fn add_overland_edges(
    inputs: &WaysInputs<'_>,
    controls: &WayControls,
    places: &[&Settlement],
    regions: &[Option<usize>],
    landmasses: &[Option<usize>],
    map: &mut EdgeMap,
) -> Result<(), String> {
    let n = places.len();
    let max_d = if inputs.detail == Detail::World {
        WORLD_OVERLAND_MAX_M
    } else {
        REGION_OVERLAND_MAX_M
    };
    let adj: BTreeMap<(usize, usize), f64> = inputs
        .natural
        .links
        .iter()
        .map(|l| ((l.a.min(l.b) as usize, l.a.max(l.b) as usize), l.pass_m))
        .collect();

    let mut raw = vec![];
    for i in 0..n {
        for j in (i + 1)..n {
            if landmasses[i].is_some() && landmasses[j].is_some() && landmasses[i] != landmasses[j]
            {
                continue;
            }
            let d = dist_m(places[i].center, places[j].center, inputs.wrap);
            if d > max_d {
                continue;
            }
            let pass_m = match (regions[i], regions[j]) {
                (Some(ri), Some(rj)) if ri == rj => {
                    Some(inputs.natural.regions[ri].conditions.height_m)
                }
                (Some(ri), Some(rj)) => adj.get(&(ri.min(rj), ri.max(rj))).copied().or_else(|| {
                    (d < max_d * 0.45).then_some(
                        0.5 * (inputs.natural.regions[ri].conditions.height_m
                            + inputs.natural.regions[rj].conditions.height_m),
                    )
                }),
                _ => Some(150.),
            };
            let Some(pass_m) = pass_m else { continue };
            let cost = overland_edge_cost(
                inputs, controls, places[i], places[j], regions[i], regions[j], pass_m, d,
            )?;
            raw.push((i, j, cost));
        }
    }

    // Gabriel-style pruning: drop redundant long chords shadowed by an intermediate town.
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

#[allow(clippy::too_many_arguments)]
fn overland_edge_cost(
    inputs: &WaysInputs<'_>,
    controls: &WayControls,
    a: &Settlement,
    b: &Settlement,
    ra: Option<usize>,
    rb: Option<usize>,
    pass_m: f64,
    d: f64,
) -> Result<f64, String> {
    let ha = ra.map_or(150., |r| inputs.natural.regions[r].conditions.height_m);
    let hb = rb.map_or(150., |r| inputs.natural.regions[r].conditions.height_m);
    let rise = (pass_m - ha).abs() + (pass_m - hb).abs();
    let slope = (rise / d.max(10_000.)).clamp(0., 1.);
    let mut cost = d * (1. + TOBLER_SLOPE * slope).clamp(1., 4.2);

    if are_rivals(inputs.realms, a.center, b.center) {
        cost *= RIVAL_BORDER_MULT;
    }
    if !controls.protected.is_empty()
        && (b.center[0] - a.center[0]).hypot(b.center[1] - a.center[1]) > 0.5
    {
        let seg = line(&[a.center, b.center]);
        let hits = controls.protected.iter().any(|g| {
            inputs
                .kernel
                .relation(&seg, g, Predicate::Intersects)
                .ok()
                .unwrap_or(false)
        });
        if hits {
            cost *= PROTECTED_EDGE_MULT;
        }
    }
    Ok(cost)
}

fn are_rivals(realms: &Realms, a: Point, b: Point) -> bool {
    let (Some(pa), Some(pb)) = (realms.holder(a), realms.holder(b)) else {
        return false;
    };
    pa.id != pb.id
        && pa
            .relations
            .iter()
            .any(|&(t, r)| t == pb.id && r == Relation::Rival)
}

fn add_river_edges(inputs: &WaysInputs<'_>, places: &[&Settlement], map: &mut EdgeMap) {
    let min_depth = if inputs.detail == Detail::World {
        NAVIGABLE_DEPTH_M
    } else {
        REGION_NAVIGABLE_DEPTH_M
    };
    let nav: BTreeMap<Id, usize> = inputs
        .water
        .reaches
        .iter()
        .enumerate()
        .filter(|(_, r)| r.depth_m >= min_depth || r.runoff_m3_s >= 120.)
        .map(|(i, r)| (r.id, i))
        .collect();
    if nav.is_empty() {
        return;
    }
    let mut on_reach: BTreeMap<Id, Vec<(usize, f64)>> = BTreeMap::new();
    for (pi, s) in places.iter().enumerate() {
        if let Some((rid, along)) = nearest_nav_reach(inputs, &nav, s.center) {
            on_reach.entry(rid).or_default().push((pi, along));
        }
    }
    for (rid, mut list) in on_reach.clone() {
        list.sort_by(|a, b| a.1.total_cmp(&b.1));
        for w in list.windows(2) {
            let d = (w[1].1 - w[0].1).abs().max(5_000.);
            let down = LANDING_TRANSFER_M + d * RIVER_DOWN_RATIO;
            let up = LANDING_TRANSFER_M + d * RIVER_UP_RATIO;
            upsert_edge(map, w[0].0, w[1].0, Mode::River, down, up);
        }
        link_downstream_reach(inputs, &nav, &on_reach, rid, &list, map);
    }
}

fn link_downstream_reach(
    inputs: &WaysInputs<'_>,
    nav: &BTreeMap<Id, usize>,
    on_reach: &BTreeMap<Id, Vec<(usize, f64)>>,
    rid: Id,
    list: &[(usize, f64)],
    map: &mut EdgeMap,
) {
    let Some(&(last_p, last_along)) = list.last() else {
        return;
    };
    let reach_len = reach_length(&inputs.water.reaches[nav[&rid]].geometry);
    let mut accum = (reach_len - last_along).max(0.);
    let mut cur = inputs.water.reaches[nav[&rid]].downstream;
    for _ in 0..20 {
        let Some(next_id) = cur else { break };
        let Some(&nidx) = nav.get(&next_id) else {
            break;
        };
        if let Some(next_list) = on_reach.get(&next_id) {
            if let Some(&(first_p, first_along)) =
                next_list.iter().min_by(|a, b| a.1.total_cmp(&b.1))
            {
                let d = (accum + first_along).max(5_000.);
                let down = LANDING_TRANSFER_M + d * RIVER_DOWN_RATIO;
                let up = LANDING_TRANSFER_M + d * RIVER_UP_RATIO;
                upsert_edge(map, last_p, first_p, Mode::River, down, up);
            }
            break;
        }
        accum += reach_length(&inputs.water.reaches[nidx].geometry);
        cur = inputs.water.reaches[nidx].downstream;
    }
}

fn nearest_nav_reach(
    inputs: &WaysInputs<'_>,
    nav: &BTreeMap<Id, usize>,
    p: Point,
) -> Option<(Id, f64)> {
    let mut best: Option<(Id, f64, f64)> = None;
    for (&rid, &idx) in nav {
        let r = &inputs.water.reaches[idx];
        let (d, along) = distance_along_line(&r.geometry, p);
        if d <= RIVER_PORT_ACCESS_M && best.is_none_or(|b| d < b.1) {
            best = Some((rid, d, along));
        }
    }
    best.map(|(rid, _, along)| (rid, along))
}

/// Maximum distance (m) from a published coastline for a coastal fishing/market town to
/// qualify as a sea port when it does not already carry `SettlementRole::Port`.
const COAST_PORT_MAX_M: f64 = 15_000.;

fn add_sea_edges(
    inputs: &WaysInputs<'_>,
    places: &[&Settlement],
    map: &mut EdgeMap,
) -> Result<(), String> {
    let max_d = if inputs.detail == Detail::World {
        WORLD_SEA_MAX_M
    } else {
        REGION_SEA_MAX_M
    };
    let coast_lines: Vec<Geometry> = inputs
        .continents
        .land
        .iter()
        .filter_map(|l| inputs.kernel.boundary(&l.geometry).ok().flatten())
        .collect();
    let ports: Vec<usize> = places
        .iter()
        .enumerate()
        .filter(|&(_, s)| is_sea_port(inputs, s, &coast_lines))
        .map(|(i, _)| i)
        .collect();

    let mut raw: Vec<(usize, usize, f64, f64)> = vec![];
    for i in 0..ports.len() {
        for j in (i + 1)..ports.len() {
            let (u, v) = (ports[i], ports[j]);
            let d = dist_m(places[u].center, places[v].center, inputs.wrap);
            if d > max_d {
                continue;
            }
            let (ab_mult, ba_mult) =
                sea_direction_factors(inputs, places[u].center, places[v].center);
            let base = HARBOUR_TRANSFER_M + d * SEA_COST_RATIO;
            raw.push((u, v, base * ab_mult, base * ba_mult));
        }
    }

    // Gabriel-style pruning over coastal ports so shipping chains port-to-port along the
    // coast rather than forming an all-pairs spiderweb.
    let pair_min: BTreeMap<(usize, usize), f64> = raw
        .iter()
        .map(|&(u, v, ab, ba)| ((u.min(v), u.max(v)), ab.min(ba)))
        .collect();
    for (u, v, ab, ba) in raw {
        let best = ab.min(ba);
        let shadowed = ports.iter().any(|&m| {
            m != u
                && m != v
                && pair_min
                    .get(&(u.min(m), u.max(m)))
                    .zip(pair_min.get(&(v.min(m), v.max(m))))
                    .is_some_and(|(&ca, &cb)| ca + cb < best * 1.15)
        });
        if !shadowed {
            upsert_edge(map, u, v, Mode::Sea, ab, ba);
        }
    }
    Ok(())
}

fn is_sea_port(inputs: &WaysInputs<'_>, s: &Settlement, coast_lines: &[Geometry]) -> bool {
    if s.role == SettlementRole::Port || s.functions.contains(&SettlementRole::Port) {
        return true;
    }
    if !(s.order >= Order::MarketTown || s.functions.contains(&SettlementRole::Fishing)) {
        return false;
    }
    if coast_lines.is_empty() {
        return false;
    }
    let pt = point(s.center);
    coast_lines.iter().any(|c| {
        inputs
            .kernel
            .distance(&pt, c)
            .is_ok_and(|d| d <= COAST_PORT_MAX_M)
    })
}

fn sea_direction_factors(inputs: &WaysInputs<'_>, a: Point, b: Point) -> (f64, f64) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = dx.hypot(dy).max(1.);
    let dir = [dx / len, dy / len];
    let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
    let mut push = 0.;
    if let Some(wind) = inputs.wind {
        let w = wind.near(mid).vector;
        let wm = w[0].hypot(w[1]);
        if wm > 1e-4 {
            push += 0.25 * (dir[0] * w[0] + dir[1] * w[1]) / wm;
        }
    }
    if let Some(ocean) = inputs.ocean {
        if let Some(m) = ocean.sample(mid) {
            let cm = m.vector[0].hypot(m.vector[1]);
            if cm > 1e-4 {
                push += 0.25 * (dir[0] * m.vector[0] + dir[1] * m.vector[1]) / cm;
            }
        }
    }
    ((1. - push).clamp(0.65, 1.55), (1. + push).clamp(0.65, 1.55))
}

fn add_door_edges(inputs: &WaysInputs<'_>, places: &[&Settlement], map: &mut EdgeMap) {
    let tears: BTreeMap<Id, Point> = inputs
        .magic
        .crafts()
        .flat_map(|(_, c)| &c.tears)
        .map(|t| (t.id, t.point))
        .collect();
    let nearest = |p: Point| {
        places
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
            if u != v {
                upsert_edge(map, u, v, Mode::Door, DOOR_PASSAGE_M, DOOR_PASSAGE_M);
            }
        }
    }
}

fn apply_chronicle_corridors(
    inputs: &WaysInputs<'_>,
    index: &BTreeMap<Id, usize>,
    map: &mut EdgeMap,
) {
    let Some(chron) = inputs.chronicle else {
        return;
    };
    for corr in &chron.corridors {
        if !matches!(
            corr.kind,
            CorridorKind::Trade | CorridorKind::Imperial | CorridorKind::Contested
        ) {
            continue;
        }
        let (Some(&u), Some(&v)) = (index.get(&corr.from), index.get(&corr.to)) else {
            continue;
        };
        let mode = match corr.mode {
            crate::civilization::chronicle::EdgeMode::Land => Mode::Land,
            crate::civilization::chronicle::EdgeMode::River => Mode::River,
            crate::civilization::chronicle::EdgeMode::Sea => Mode::Sea,
            crate::civilization::chronicle::EdgeMode::Door => Mode::Door,
        };
        let key = if u < v { (u, v, mode) } else { (v, u, mode) };
        if let Some(entry) = map.get_mut(&key) {
            entry.0 *= 0.82;
            entry.1 *= 0.82;
        }
    }
}

fn upsert_edge(map: &mut EdgeMap, u: usize, v: usize, mode: Mode, cost_uv: f64, cost_vu: f64) {
    if u == v {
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

pub(super) fn reach_length(g: &Geometry) -> f64 {
    crate::spatial::trace_paths(g)
        .into_iter()
        .map(|run| {
            let pts: Vec<Point> = run.into_iter().map(xy).collect();
            pts.windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum::<f64>()
        })
        .sum()
}

pub(super) fn distance_along_line(g: &Geometry, p: Point) -> (f64, f64) {
    let mut along = 0.;
    let mut best_d = f64::INFINITY;
    let mut best_along = 0.;
    for run in crate::spatial::trace_paths(g) {
        let pts: Vec<Point> = run.into_iter().map(xy).collect();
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
            let proj = [a[0] + t * dx, a[1] + t * dy];
            let d = (p[0] - proj[0]).hypot(p[1] - proj[1]);
            if d < best_d {
                best_d = d;
                best_along = along + t * len;
            }
            along += len;
        }
    }
    (best_d, best_along)
}
