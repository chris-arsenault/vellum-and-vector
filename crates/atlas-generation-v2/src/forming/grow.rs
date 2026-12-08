//! Fronts from every seed advancing at once by least travel time. Each point keeps the
//! earliest few arrivals at it, so a place's edge can be found where its arrival time
//! meets its neighbour's.
use super::lattice::Lattice;
use super::*;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, VecDeque};

/// Arrivals a point keeps: its owner's and the runners-up its edges are drawn against.
const KEPT: usize = 4;
pub(super) const NONE: u32 = u32::MAX;
/// What a barrier counts as in a shared edge's mean toll, in metres: more than any toll.
const CLOSED_M: f64 = 1e9;

pub(super) struct Source {
    pub cell: usize,
    pub at: Point,
    pub cause: Option<Id>,
    pub seed_index: Option<usize>,
    pub key: u64,
    /// Points it takes before it stops; infinite in a partition.
    pub budget: f64,
    /// Travel beyond which it takes nothing.
    pub reach: f64,
}
/// Two places that meet: the mesh steps between their ground and the toll summed over
/// those steps.
#[derive(Clone, Copy, Debug)]
pub(super) struct Meeting {
    pub a: u32,
    pub b: u32,
    pub steps: u32,
    pub toll_m: f64,
}
pub(super) struct Grown {
    pub sources: Vec<Source>,
    /// The place each source belongs to after small places joined their neighbours.
    pub place_of: Vec<u32>,
    /// The source holding each point.
    pub owner: Vec<u32>,
    /// The earliest arrivals at each point: time and source.
    pub arrivals: Vec<Vec<(f64, u32)>>,
    /// When each budgeted source stopped; infinite in a partition.
    pub stop: Vec<f64>,
    pub meetings: Vec<Meeting>,
}
impl Grown {
    /// The owner's place at point `i`, if any holds it.
    pub fn place_at(&self, i: usize) -> Option<u32> {
        (self.owner[i] != NONE).then(|| self.place_of[self.owner[i] as usize])
    }
}

pub(super) fn grow<S>(
    mesh: &Lattice,
    style: &Style<'_, S>,
    fields: &Fields,
    seed_favour: Option<SeedFavour<'_, S>>,
) -> Result<(Grown, Vec<Option<S>>), String> {
    let readings = Readings::read(mesh, style, fields, seed_favour)?;
    let mut sources = given(mesh, style, &readings);
    let more = scattered(mesh, style, fields, &readings.favour, &sources);
    sources.extend(more);
    if matches!(style.extent, Extent::Partition { .. }) {
        for s in sources.iter_mut() {
            s.budget = f64::INFINITY;
        }
    }
    let mut flood = Flood::new(mesh.len());
    flood.spread(mesh, &readings, &sources, 0);
    if matches!(style.extent, Extent::Partition { .. }) {
        // Ground no front reached — an island — grows a place of its own from its first
        // point by the world's rows and columns.
        for i in 0..mesh.len() {
            if mesh.inside[i] && readings.favour[i] > 0. && flood.owner[i] == NONE {
                sources.push(Source {
                    cell: i,
                    at: mesh.points[i],
                    cause: None,
                    seed_index: None,
                    key: mesh.key(i),
                    budget: f64::INFINITY,
                    reach: f64::INFINITY,
                });
                flood.spread(mesh, &readings, &sources, sources.len() - 1);
            }
        }
    }
    let mut grown = Grown {
        place_of: (0..sources.len() as u32).collect(),
        sources,
        owner: flood.owner,
        arrivals: flood.arrivals,
        stop: flood.stop,
        meetings: vec![],
    };
    if let Extent::Partition { least_km2 } = style.extent {
        unreached(mesh, &mut grown);
        grown.meetings = meetings(mesh, &grown, &readings);
        join_small(mesh, &mut grown, least_km2);
    } else {
        grown.meetings = meetings(mesh, &grown, &readings);
    }
    Ok((grown, readings.samples))
}

/// The process's readings at every mesh point, and what a step between two costs.
struct Readings<'a, S> {
    style: &'a Style<'a, S>,
    seed_favour: Option<SeedFavour<'a, S>>,
    mesh: &'a Lattice,
    samples: Vec<Option<S>>,
    favour: Vec<f64>,
    pace: Vec<f64>,
}
impl<'a, S> Readings<'a, S> {
    fn read(
        mesh: &'a Lattice,
        style: &'a Style<'a, S>,
        fields: &Fields,
        seed_favour: Option<SeedFavour<'a, S>>,
    ) -> Result<Self, String> {
        let mut samples: Vec<Option<S>> = Vec::with_capacity(mesh.len());
        for i in 0..mesh.len() {
            samples.push(if mesh.inside[i] {
                Some((style.sample)(mesh.points[i])?)
            } else {
                None
            });
        }
        // The rim is open ground a front may end on.
        let favour = samples
            .iter()
            .map(|s| s.as_ref().map_or(1., |s| (style.favour)(s).clamp(0., 1.)))
            .collect();
        let pace = mesh.points.iter().map(|&p| fields.pace(style, p)).collect();
        Ok(Self {
            style,
            seed_favour,
            mesh,
            samples,
            favour,
            pace,
        })
    }
    fn favour_for(&self, cell: usize, seed_index: Option<usize>) -> f64 {
        let base = self.favour[cell];
        if base <= 0. {
            return 0.;
        }
        match (self.seed_favour, seed_index, &self.samples[cell]) {
            (Some(sf), Some(si), Some(sample)) => {
                let f = sf(si, sample);
                if f.is_finite() && f > 0. {
                    base * f
                } else {
                    0.
                }
            }
            _ => base,
        }
    }
    /// What a front pays to step from `a` to `b`: the step's length, dragged for its
    /// direction, over how readily `b` is taken and the world's pace there, plus the
    /// toll; none where it cannot step.
    fn step(&self, a: usize, b: usize, seed_index: Option<usize>) -> Option<f64> {
        let mesh = self.mesh;
        let fav = self.favour_for(b, seed_index);
        if !mesh.active[b] || !mesh.inside[a] || fav <= 0. {
            return None;
        }
        // Travel is measured on the lattice's own grid: its points' jitter shapes the
        // outline's sampling, not a step's length or direction.
        let along = mesh.offset(a, b);
        let (drag, toll) = match (&self.samples[a], &self.samples[b]) {
            (Some(sa), Some(sb)) => (
                self.style.drag.map_or(1., |d| d(sa, along).max(1.)),
                (self.style.toll)(sa, sb),
            ),
            _ => (1., 0.),
        };
        (toll.is_finite() && toll >= 0. && drag.is_finite())
            .then(|| along[0].hypot(along[1]) * drag / (fav * self.pace[b]) + toll)
    }
    /// The toll between two points' readings, a barrier counting as more than any.
    fn toll(&self, a: usize, b: usize) -> Option<f64> {
        let (Some(sa), Some(sb)) = (&self.samples[a], &self.samples[b]) else {
            return None;
        };
        let t = (self.style.toll)(sa, sb);
        Some(if t.is_finite() { t } else { CLOSED_M })
    }
}

/// The fronts' advance: who holds each point, the earliest arrivals there, and when each
/// budgeted front stopped.
struct Flood {
    owner: Vec<u32>,
    arrivals: Vec<Vec<(f64, u32)>>,
    /// Points each source may take, infinite in a partition, and has taken.
    budget: Vec<f64>,
    taken: Vec<f64>,
    /// Whether a source stops short of the whole ground, by its budget or its reach; such
    /// a front's edge is drawn at the time it stopped.
    limited: Vec<bool>,
    stop: Vec<f64>,
    spent: Vec<bool>,
}
impl Flood {
    fn new(n: usize) -> Self {
        Self {
            owner: vec![NONE; n],
            arrivals: vec![vec![]; n],
            budget: vec![],
            taken: vec![],
            limited: vec![],
            stop: vec![],
            spent: vec![],
        }
    }
    /// The fronts of `sources` from the `from`th on, advanced over ground no earlier front
    /// holds.
    fn spread<S>(
        &mut self,
        mesh: &Lattice,
        readings: &Readings<'_, S>,
        sources: &[Source],
        from: usize,
    ) {
        let mut heap = BinaryHeap::new();
        for (s, src) in sources.iter().enumerate().skip(from) {
            self.budget.push(src.budget);
            self.limited
                .push(src.budget.is_finite() || src.reach.is_finite());
            self.taken.push(0.);
            self.stop.push(f64::INFINITY);
            self.spent.push(false);
            if record(&mut self.arrivals[src.cell], 0., s as u32) {
                heap.push(Reverse((0f64.to_bits(), src.key, src.cell, s as u32)));
            }
        }
        while let Some(Reverse((bits, _, cell, s))) = heap.pop() {
            let t = f64::from_bits(bits);
            if !self.take(mesh.inside[cell], cell, s, t) {
                continue;
            }
            let seed_index = sources[s as usize].seed_index;
            for next in mesh.steps(cell) {
                let Some(cost) = readings.step(cell, next, seed_index) else {
                    continue;
                };
                // Beyond its reach a front takes nothing, and keeps no arrival that could
                // crowd out a front that will.
                if t + cost > sources[s as usize].reach {
                    continue;
                }
                // A held point keeps the arrival too, so the edge against its holder is
                // drawn where they meet.
                let improved = record(&mut self.arrivals[next], t + cost, s);
                if improved && self.owner[next] == NONE {
                    heap.push(Reverse((
                        (t + cost).to_bits(),
                        sources[s as usize].key,
                        next,
                        s,
                    )));
                }
            }
        }
    }
    /// Source `s` takes `cell` at time `t` if the point is free, the source not yet
    /// stopped and the arrival still its earliest there; true when it goes on from it, a
    /// point `inside` the part.
    fn take(&mut self, inside: bool, cell: usize, s: u32, t: f64) -> bool {
        let si = s as usize;
        if self.owner[cell] != NONE || self.spent[si] || !self.arrivals[cell].contains(&(t, s)) {
            return false;
        }
        self.owner[cell] = s;
        // A front may end on the rim but never go on from it.
        if !inside {
            return false;
        }
        self.taken[si] += 1.;
        if self.limited[si] {
            self.stop[si] = t;
        }
        if self.taken[si] >= self.budget[si] {
            self.spent[si] = true;
            return false;
        }
        true
    }
}

/// Keeps `t` for source `s` among a point's earliest arrivals; true when it improved
/// what the point held for `s`.
fn record(kept: &mut Vec<(f64, u32)>, t: f64, s: u32) -> bool {
    if let Some(at) = kept.iter().position(|e| e.1 == s) {
        if kept[at].0 <= t {
            return false;
        }
        kept.remove(at);
    }
    let at = kept.partition_point(|e| e.0 < t || (e.0 == t && e.1 < s));
    if at >= KEPT {
        return false;
    }
    kept.insert(at, (t, s));
    kept.truncate(KEPT);
    true
}

/// The given seeds standing on favoured ground of the part, one to a point.
fn given<S>(mesh: &Lattice, style: &Style<'_, S>, readings: &Readings<'_, S>) -> Vec<Source> {
    let cell_km2 = mesh.step * mesh.step / 1e6;
    let mut out: Vec<Source> = vec![];
    for (si, seed) in style.seeds.iter().enumerate() {
        let Some(cell) = mesh.nearest_inside(seed.at) else {
            continue;
        };
        if readings.favour_for(cell, Some(si)) <= 0. || out.iter().any(|s| s.cell == cell) {
            continue;
        }
        let key = seed.cause.map_or_else(
            || mesh.key(cell),
            |c| u64::from_le_bytes(c.to_bytes()[..8].try_into().unwrap_or([0; 8])),
        );
        out.push(Source {
            cell,
            at: seed.at,
            cause: seed.cause,
            seed_index: Some(si),
            key,
            budget: seed.km2 / cell_km2,
            reach: seed.reach_m,
        });
    }
    out
}

/// The scattered seeds of the part: one for each `km2` of its ground, and one at least
/// in a partition's part no given seed stands in.
fn scattered<S>(
    mesh: &Lattice,
    style: &Style<'_, S>,
    fields: &Fields,
    favour: &[f64],
    given: &[Source],
) -> Vec<Source> {
    let cell_km2 = mesh.step * mesh.step / 1e6;
    let ground_km2 = mesh.inside.iter().filter(|&&i| i).count() as f64 * cell_km2;
    let km2 = style.scattered.map_or(ground_km2, |s| s.km2);
    let mut count = style
        .scattered
        .map_or(0, |s| (ground_km2 / s.km2).round() as usize);
    if matches!(style.extent, Extent::Partition { .. }) && given.is_empty() {
        count = count.max(1);
    }
    if count == 0 {
        return vec![];
    }
    scatter(mesh, fields, favour, km2, count)
        .into_iter()
        .filter(|&cell| given.iter().all(|s| s.cell != cell))
        .map(|cell| Source {
            cell,
            at: mesh.points[cell],
            cause: None,
            seed_index: None,
            key: mesh.key(cell),
            budget: km2 / cell_km2,
            reach: f64::INFINITY,
        })
        .collect()
}

/// `count` points of favoured ground, scattered over a world-fixed grid of candidates a
/// quarter of `km2` each, the highest ranked kept at least half the side of `km2` apart.
fn scatter(mesh: &Lattice, fields: &Fields, favour: &[f64], km2: f64, count: usize) -> Vec<usize> {
    let side = (km2 * 1e6).sqrt();
    let cell = side / 2.;
    let span = |from: i64, n: usize| {
        let lo = (from as f64 * mesh.step / cell).floor() as i64;
        let hi = ((from + n as i64) as f64 * mesh.step / cell).ceil() as i64;
        lo..hi
    };
    let mut candidates: Vec<(f64, u64, usize)> = vec![];
    for cy in span(mesh.origin.1, mesh.ny) {
        for cx in span(mesh.origin.0, mesh.nx) {
            let key = [cx as f64, cy as f64];
            let p = [
                (cx as f64 + fields.scatter.unit(key)) * cell,
                (cy as f64 + fields.scatter.unit([key[0] + 0.5, key[1] + 0.25])) * cell,
            ];
            if let Some(i) = mesh.nearest_inside(p).filter(|&i| favour[i] > 0.) {
                let rank = fields.scatter.unit([key[0] + 0.25, key[1] + 0.5]);
                candidates.push((rank, mesh.key(i), i));
            }
        }
    }
    // hpc-exempt: the few candidate seeds, ranked once by their drawn rank.
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut kept: Vec<usize> = vec![];
    for (_, _, i) in candidates {
        if kept.len() >= count {
            break;
        }
        let p = mesh.points[i];
        let apart = |&j: &usize| {
            let q = mesh.points[j];
            (q[0] - p[0]).hypot(q[1] - p[1]) >= side / 2.
        };
        if kept.iter().all(apart) {
            kept.push(i);
        }
    }
    kept
}

/// Ground no front reached joins the nearest place, over the lattice whatever parts it.
fn unreached(mesh: &Lattice, grown: &mut Grown) {
    let mut queue = VecDeque::new();
    let mut by = grown.owner.clone();
    for (i, &o) in by.iter().enumerate() {
        if o != NONE {
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        for j in mesh.around(i) {
            if by[j] == NONE {
                by[j] = by[i];
                queue.push_back(j);
            }
        }
    }
    for ((owner, &near), &active) in grown.owner.iter_mut().zip(&by).zip(&mesh.active) {
        if *owner == NONE && active {
            *owner = near;
        }
    }
}

/// The places that meet on ground, with the steps between them and their tolls.
fn meetings<S>(mesh: &Lattice, grown: &Grown, readings: &Readings<'_, S>) -> Vec<Meeting> {
    // hpc-exempt: one entry for each pair of places that meet, a few hundred at most.
    let mut out: BTreeMap<(u32, u32), Meeting> = BTreeMap::new();
    for i in 0..mesh.len() {
        let Some(a) = grown.place_at(i) else { continue };
        for j in mesh.around(i).filter(|&j| j > i) {
            let Some(b) = grown.place_at(j).filter(|&b| b != a) else {
                continue;
            };
            let Some(toll) = readings.toll(i, j) else {
                continue;
            };
            add(&mut out, a, b, 1, toll);
        }
    }
    out.into_values().collect()
}
/// Adds `steps` steps tolled `toll_m` in all to the meeting of `a` and `b`.
fn add(meetings: &mut BTreeMap<(u32, u32), Meeting>, a: u32, b: u32, steps: u32, toll_m: f64) {
    let m = meetings.entry((a.min(b), a.max(b))).or_insert(Meeting {
        a: a.min(b),
        b: a.max(b),
        steps: 0,
        toll_m: 0.,
    });
    m.steps += steps;
    m.toll_m += toll_m;
}

/// Places below `least_km2` join a neighbour, the smallest first: the one across the
/// weakest edge they share (the lowest mean toll), then the longest. A place that meets
/// none — an island — is a land of its own and stays.
fn join_small(mesh: &Lattice, grown: &mut Grown, least_km2: f64) {
    let cell_km2 = mesh.step * mesh.step / 1e6;
    let mut km2 = vec![0f64; grown.sources.len()];
    for (i, &inside) in mesh.inside.iter().enumerate() {
        if let Some(p) = grown.place_at(i).filter(|_| inside) {
            km2[p as usize] += cell_km2;
        }
    }
    let mut live: Vec<u32> = grown.place_of.clone();
    live.sort_unstable();
    live.dedup();
    loop {
        let Some((small, into)) = live
            .iter()
            .filter(|&&p| km2[p as usize] < least_km2)
            .filter_map(|&p| weakest(&grown.meetings, p).map(|q| (p, q)))
            .min_by(|a, b| {
                km2[a.0 as usize]
                    .total_cmp(&km2[b.0 as usize])
                    .then(a.0.cmp(&b.0))
            })
        else {
            return;
        };
        for p in grown.place_of.iter_mut().filter(|p| **p == small) {
            *p = into;
        }
        km2[into as usize] += km2[small as usize];
        live.retain(|&p| p != small);
        grown.meetings = folded(&grown.meetings, small, into);
    }
}
/// The neighbour of `p` across the edge of least mean toll, the longer edge on a tie.
fn weakest(meetings: &[Meeting], p: u32) -> Option<u32> {
    meetings
        .iter()
        .filter(|m| m.a == p || m.b == p)
        .map(|m| {
            (
                if m.a == p { m.b } else { m.a },
                m.toll_m / f64::from(m.steps),
                m.steps,
            )
        })
        .min_by(|x, y| x.1.total_cmp(&y.1).then(y.2.cmp(&x.2)).then(x.0.cmp(&y.0)))
        .map(|x| x.0)
}
/// The meetings once place `from` has joined `into`: its edges are its new place's, and
/// the edge between them goes.
fn folded(meetings: &[Meeting], from: u32, into: u32) -> Vec<Meeting> {
    // hpc-exempt: one entry for each pair of places that meet.
    let mut out: BTreeMap<(u32, u32), Meeting> = BTreeMap::new();
    let moved = |p: u32| if p == from { into } else { p };
    for m in meetings {
        let (a, b) = (moved(m.a), moved(m.b));
        if a != b {
            add(&mut out, a, b, m.steps, m.toll_m);
        }
    }
    out.into_values().collect()
}
