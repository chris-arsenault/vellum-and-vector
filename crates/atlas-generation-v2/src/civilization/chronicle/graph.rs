//! Sparse multimodal [`LocusGraph`] over [`CandidateLocus`] nodes and shortest-path
//! queries.
use super::*;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// Build the sparse multimodal graph joining candidate loci over land (via
/// `NaturalRegions::links`), navigable rivers, coastal/strait sea legs, and paired Veil
/// doors.
pub(crate) fn build(
    inputs: &ChronicleInputs<'_>,
    loci: &[CandidateLocus],
) -> Result<LocusGraph, String> {
    let mut adj: Vec<Vec<GraphEdge>> = vec![vec![]; loci.len()];
    if loci.is_empty() {
        return Ok(LocusGraph { adjacency: adj });
    }
    let penalties = compute_region_penalties(inputs)?;
    add_land_edges(inputs, loci, &penalties, &mut adj);
    add_river_edges(inputs, loci, &mut adj);
    add_sea_and_door_edges(inputs, loci, &mut adj);
    Ok(LocusGraph { adjacency: adj })
}

fn compute_region_penalties(inputs: &ChronicleInputs<'_>) -> Result<Vec<f64>, String> {
    let k = inputs.kernel;
    let region_geoms: Vec<Geometry> = inputs
        .natural
        .regions
        .iter()
        .map(|r| r.geometry.clone())
        .collect();
    let danger_geoms: Vec<Geometry> = inputs
        .wildlife
        .dangerous
        .iter()
        .map(|d| d.geometry.clone())
        .collect();
    let danger = if !danger_geoms.is_empty() && !region_geoms.is_empty() {
        match k.union_all(&danger_geoms)? {
            Some(du) => k
                .intersection_areas(&du, &region_geoms)?
                .into_iter()
                .zip(&inputs.natural.regions)
                .map(|(area_m2, r)| (area_m2 / (r.area_km2 * 1e6).max(1.)).clamp(0., 1.))
                .collect(),
            None => vec![0.; inputs.natural.regions.len()],
        }
    } else {
        vec![0.; inputs.natural.regions.len()]
    };
    Ok(inputs
        .natural
        .regions
        .iter()
        .enumerate()
        .map(|(i, r)| {
            if r.character.relief == Relief::Ice {
                return f64::INFINITY;
            }
            let slope_factor = (TOBLER_SLOPE * r.conditions.slope.abs()).exp();
            slope_factor * (1. + DANGER_COST_MULTIPLIER * danger[i])
        })
        .collect())
}

fn add_land_edges(
    inputs: &ChronicleInputs<'_>,
    loci: &[CandidateLocus],
    penalties: &[f64],
    adj: &mut [Vec<GraphEdge>],
) {
    let mut by_region: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, l) in loci.iter().enumerate() {
        if let Some(r) = l.region {
            by_region.entry(r).or_default().push(i);
        }
    }
    for (&r, members) in &by_region {
        let mult = penalties.get(r as usize).copied().unwrap_or(1.);
        if !mult.is_finite() {
            continue;
        }
        connect_region_members(loci, members, mult, inputs.wrap, adj);
    }
    for link in &inputs.natural.links {
        connect_link_sides(link, &by_region, loci, penalties, inputs.wrap, adj);
    }
}

fn connect_region_members(
    loci: &[CandidateLocus],
    members: &[usize],
    mult: f64,
    wrap: Option<f64>,
    adj: &mut [Vec<GraphEdge>],
) {
    for a in 0..members.len() {
        for b in (a + 1)..members.len() {
            let (i, j) = (members[a], members[b]);
            if loci[i].landmass == loci[j].landmass {
                let cost = dist_m(loci[i].at, loci[j].at, wrap) * mult;
                push_undirected(adj, i, j, cost, EdgeMode::Land);
            }
        }
    }
}

fn connect_link_sides(
    link: &crate::ecology::Link,
    by_region: &BTreeMap<u32, Vec<usize>>,
    loci: &[CandidateLocus],
    penalties: &[f64],
    wrap: Option<f64>,
    adj: &mut [Vec<GraphEdge>],
) {
    let mult_a = penalties.get(link.a as usize).copied().unwrap_or(1.);
    let mult_b = penalties.get(link.b as usize).copied().unwrap_or(1.);
    if !mult_a.is_finite() || !mult_b.is_finite() {
        return;
    }
    let (Some(la), Some(lb)) = (by_region.get(&link.a), by_region.get(&link.b)) else {
        return;
    };
    let (best_a, da) = closest_to(la, loci, link.pass, wrap);
    let (best_b, db) = closest_to(lb, loci, link.pass, wrap);
    if loci[best_a].landmass == loci[best_b].landmass {
        push_undirected(
            adj,
            best_a,
            best_b,
            da * mult_a + db * mult_b,
            EdgeMode::Land,
        );
    }
}

fn closest_to(
    members: &[usize],
    loci: &[CandidateLocus],
    target: Point,
    wrap: Option<f64>,
) -> (usize, f64) {
    members
        .iter()
        .map(|&i| (i, dist_m(loci[i].at, target, wrap)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((members[0], 0.))
}

fn add_river_edges(
    inputs: &ChronicleInputs<'_>,
    loci: &[CandidateLocus],
    adj: &mut [Vec<GraphEdge>],
) {
    let reach_map: BTreeMap<Id, usize> = inputs
        .water
        .reaches
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id, i))
        .collect();
    let reach_loci: BTreeMap<Id, usize> = loci
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.reach.map(|r| (r, i)))
        .collect();
    for (i, locus) in loci.iter().enumerate() {
        let Some(start) = locus.reach else { continue };
        if let Some(j) = next_downstream_locus(start, i, inputs, &reach_map, &reach_loci) {
            let d = dist_m(loci[i].at, loci[j].at, inputs.wrap);
            push_directed(
                adj,
                i,
                j,
                d * RIVER_DOWN_RATIO + LANDING_TRANSFER_M,
                EdgeMode::River,
            );
            push_directed(
                adj,
                j,
                i,
                d * RIVER_UP_RATIO + LANDING_TRANSFER_M,
                EdgeMode::River,
            );
        }
    }
}

fn next_downstream_locus(
    mut cur: Id,
    origin: usize,
    inputs: &ChronicleInputs<'_>,
    reach_map: &BTreeMap<Id, usize>,
    reach_loci: &BTreeMap<Id, usize>,
) -> Option<usize> {
    let mut seen = BTreeSet::new();
    for _ in 0..64 {
        let &ridx = reach_map.get(&cur)?;
        if !seen.insert(cur) {
            return None;
        }
        let next = inputs.water.reaches[ridx].downstream?;
        if let Some(&j) = reach_loci.get(&next) {
            return (j != origin).then_some(j);
        }
        cur = next;
    }
    None
}

fn add_sea_and_door_edges(
    inputs: &ChronicleInputs<'_>,
    loci: &[CandidateLocus],
    adj: &mut [Vec<GraphEdge>],
) {
    let coastal: Vec<usize> = loci
        .iter()
        .enumerate()
        .filter(|(_, l)| l.tags.iter().any(|t| t.coastal()))
        .map(|(i, _)| i)
        .collect();
    for a in 0..coastal.len() {
        for b in (a + 1)..coastal.len() {
            let (i, j) = (coastal[a], coastal[b]);
            let d = dist_m(loci[i].at, loci[j].at, inputs.wrap);
            if d <= COASTAL_HOP_M {
                push_undirected(
                    adj,
                    i,
                    j,
                    d * SEA_COST_RATIO + HARBOUR_TRANSFER_M,
                    EdgeMode::Sea,
                );
            }
        }
    }
    let by_id: BTreeMap<Id, usize> = loci.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
    for (i, locus) in loci.iter().enumerate() {
        let Some(&j) = locus.partner.and_then(|pid| by_id.get(&pid)) else {
            continue;
        };
        if i == j {
            continue;
        }
        if locus.tags.contains(&LocusKind::VeilDoor) {
            push_undirected(adj, i, j, DOOR_PASSAGE_M, EdgeMode::Door);
        } else if locus.tags.contains(&LocusKind::Strait) {
            let d = dist_m(locus.at, loci[j].at, inputs.wrap);
            push_undirected(
                adj,
                i,
                j,
                d * SEA_COST_RATIO + LANDING_TRANSFER_M,
                EdgeMode::Sea,
            );
        }
    }
}

fn push_directed(adj: &mut [Vec<GraphEdge>], from: usize, to: usize, cost_m: f64, mode: EdgeMode) {
    if !cost_m.is_finite() {
        return;
    }
    if let Some(existing) = adj[from].iter_mut().find(|e| e.to == to as u32) {
        if cost_m < existing.cost_m {
            existing.cost_m = cost_m;
            existing.mode = mode;
        }
    } else {
        adj[from].push(GraphEdge {
            to: to as u32,
            cost_m,
            mode,
        });
    }
}

fn push_undirected(adj: &mut [Vec<GraphEdge>], a: usize, b: usize, cost_m: f64, mode: EdgeMode) {
    push_directed(adj, a, b, cost_m, mode);
    push_directed(adj, b, a, cost_m, mode);
}

#[derive(Clone, Copy)]
struct HeapNode {
    cost: f64,
    node: usize,
    hops: usize,
}
impl PartialEq for HeapNode {
    fn eq(&self, other: &Self) -> bool {
        self.cost.to_bits() == other.cost.to_bits() && self.node == other.node
    }
}
impl Eq for HeapNode {}
impl Ord for HeapNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.node.cmp(&self.node))
    }
}
impl PartialOrd for HeapNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Shortest-path tree from a single locus up to `max_cost` and optional `max_hops`.
pub(crate) struct ShortestPaths {
    pub dist: Vec<f64>,
    pub prev: Vec<Option<(usize, EdgeMode)>>,
}
impl ShortestPaths {
    /// Reconstruct node indices from source to `target` (inclusive), if reachable.
    pub fn path_to(&self, target: usize) -> Option<Vec<(usize, Option<EdgeMode>)>> {
        if !self
            .dist
            .get(target)
            .copied()
            .unwrap_or(f64::INFINITY)
            .is_finite()
        {
            return None;
        }
        let mut rev = vec![];
        let mut cur = target;
        while let Some((p, mode)) = self.prev[cur] {
            rev.push((cur, Some(mode)));
            cur = p;
        }
        rev.push((cur, None));
        rev.reverse();
        Some(rev)
    }
}

impl LocusGraph {
    /// Run Dijkstra from `start`, stopping beyond `max_cost` or `max_hops`.
    pub(crate) fn shortest_from(
        &self,
        start: usize,
        max_cost: f64,
        max_hops: Option<usize>,
    ) -> ShortestPaths {
        let n = self.adjacency.len();
        let mut dist = vec![f64::INFINITY; n];
        let mut prev = vec![None; n];
        if start >= n {
            return ShortestPaths { dist, prev };
        }
        dist[start] = 0.;
        let mut heap = BinaryHeap::new();
        heap.push(HeapNode {
            cost: 0.,
            node: start,
            hops: 0,
        });
        while let Some(HeapNode {
            cost,
            node,
            hops: h,
        }) = heap.pop()
        {
            if cost > dist[node] || cost > max_cost || max_hops.is_some_and(|lim| h >= lim) {
                continue;
            }
            for edge in &self.adjacency[node] {
                let next = edge.to as usize;
                let next_cost = cost + edge.cost_m;
                if next_cost <= max_cost && next_cost < dist[next] {
                    dist[next] = next_cost;
                    prev[next] = Some((node, edge.mode));
                    heap.push(HeapNode {
                        cost: next_cost,
                        node: next,
                        hops: h + 1,
                    });
                }
            }
        }
        ShortestPaths { dist, prev }
    }
}
