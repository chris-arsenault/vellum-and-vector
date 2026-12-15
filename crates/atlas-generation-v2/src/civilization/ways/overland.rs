//! Continuous-terrain local-corridor A\* for overland ways, incorporating world-fixed
//! [`crate::chance::Noise`], polity builder [`WayStyle`], trunk-first sharing,
//! [`Wildlife`] lair/danger & `protected` repulsion, herd/spring/ruin/valley magnets,
//! exact [`WaterNetwork`] river crossings, and terrain-crest mountain passes.
use super::affiliation::geometry_bounds;
use super::demand::DemandCorridor;
use super::*;
use crate::civilization::settlements::occupation::{geometry_contains, in_bounds};
use crate::crafts::LandscapeKind;
use crate::ecology::{Kingdom, RangeKind, ResourceKind, Wetness};
use crate::elevation::Evaluator;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Minimum river discharge (m³/s) that creates a mapped river `Crossing`.
const CROSSING_MIN_M3_S: f64 = 40.;
/// Discharge (m³/s) above which an unbridged river requires a ferry rather than a ford.
const FERRY_CROSSING_M3_S: f64 = 250.;
/// Maximum discharge (m³/s) spanned by an ordinary Road bridge (Highways span wider rivers).
const ROAD_BRIDGE_MAX_M3_S: f64 = 900.;
const HIGHWAY_BRIDGE_MAX_M3_S: f64 = 1_600.;
/// Minimum elevation (m) and flank prominence (m) for a road crest to record a `Pass`.
const PASS_MIN_HEIGHT_M: f64 = 700.;
const PASS_MIN_PROMINENCE_M: f64 = 80.;
/// Transverse half-width (in corridor steps) explored by the local A\* patch.
const HALF_WIDTH_STEPS: i32 = 10;

const FLAG_HERD: u8 = 1 << 0;
const FLAG_SPRING: u8 = 1 << 1;
const FLAG_RUIN: u8 = 1 << 2;
const FLAG_VALLEY: u8 = 1 << 3;

struct ReachPoly {
    id: Id,
    bounds: Bounds,
    discharge: f64,
    pts: Vec<Point>,
}

/// Spatial grid recording cells already occupied by heavier routed trunks so later
/// feeder roads merge into them instead of running parallel.
pub(super) struct TrunkGrid {
    cell_m: f64,
    used: BTreeSet<(i64, i64)>,
}

impl TrunkGrid {
    pub(super) fn new(mesh_m: f64) -> Self {
        Self {
            cell_m: mesh_m.clamp(3_000., 28_000.),
            used: BTreeSet::new(),
        }
    }

    fn key(&self, p: Point) -> (i64, i64) {
        (
            (p[0] / self.cell_m).floor() as i64,
            (p[1] / self.cell_m).floor() as i64,
        )
    }

    pub(super) fn contains(&self, p: Point) -> bool {
        self.used.contains(&self.key(p))
    }

    pub(super) fn mark_points(&mut self, pts: &[Point]) {
        for &p in pts {
            self.used.insert(self.key(p));
        }
    }

    pub(super) fn mark_geometry(&mut self, g: &Geometry) {
        for run in crate::spatial::trace_paths(g) {
            let pts: Vec<Point> = run.into_iter().map(xy).collect();
            self.mark_points(&pts);
        }
    }
}

/// Pre-indexed continuous terrain, water, hazard, lair, herd, spring, ruin, and noise
/// context shared across all overland A\* corridors on a map.
pub(super) struct OverlandSurface<'a> {
    evaluator: Option<Evaluator<'a>>,
    land: Vec<(Bounds, &'a Geometry)>,
    lakes: Vec<(Bounds, &'a Geometry)>,
    reaches: Vec<ReachPoly>,
    lairs: Vec<(Point, f64)>,
    danger: Vec<(Bounds, &'a Geometry)>,
    protected: Vec<(Bounds, &'a Geometry)>,
    herds: Vec<(Bounds, &'a Geometry)>,
    springs: Vec<Point>,
    ruins: Vec<Point>,
    arid: Vec<(Bounds, &'a Geometry)>,
    noise: &'a Noise,
    detail: Detail,
    detail_map: crate::detail::DetailMap,
    mesh_m: f64,
    wrap: Option<f64>,
}

impl<'a> OverlandSurface<'a> {
    pub(super) fn new(
        inputs: &'a WaysInputs<'a>,
        controls: &'a WayControls,
        noise: &'a Noise,
    ) -> Result<Self, String> {
        let evaluator = inputs.terrain.evaluator(inputs.kernel).ok();
        let land = inputs
            .continents
            .land
            .iter()
            .filter_map(|l| geometry_bounds(&l.geometry).map(|b| (b, &l.geometry)))
            .collect();
        let lakes = inputs
            .water
            .lakes
            .iter()
            .filter_map(|l| geometry_bounds(&l.geometry).map(|b| (b, &l.geometry)))
            .collect();
        let mut reaches = Vec::new();
        for r in inputs
            .water
            .reaches
            .iter()
            .filter(|r| r.runoff_m3_s >= CROSSING_MIN_M3_S && r.width_m >= 4.)
        {
            for run in crate::spatial::trace_paths(&r.geometry) {
                let pts: Vec<Point> = run.into_iter().map(xy).collect();
                if pts.len() < 2 {
                    continue;
                }
                if let Some(b) = points_bounds(&pts) {
                    reaches.push(ReachPoly {
                        id: r.id,
                        bounds: b,
                        discharge: r.runoff_m3_s,
                        pts,
                    });
                }
            }
        }

        let WildlifeIndex {
            lairs,
            mut danger,
            herds,
        } = index_wildlife(inputs.wildlife);
        for (_, craft) in inputs.magic.crafts() {
            for ls in &craft.landscapes {
                if matches!(ls.kind, LandscapeKind::WildZone | LandscapeKind::SaltPan) {
                    if let Some(b) = geometry_bounds(&ls.geometry) {
                        danger.push((b, &ls.geometry));
                    }
                }
            }
        }
        let protected = controls
            .protected
            .iter()
            .filter_map(|g| geometry_bounds(g).map(|b| (b, g)))
            .collect();
        let springs = inputs
            .resources
            .map(|res| {
                res.sites
                    .iter()
                    .filter(|s| s.kind == ResourceKind::Spring)
                    .filter_map(|s| inputs.kernel.interior_position(&s.geometry).ok().map(xy))
                    .collect()
            })
            .unwrap_or_default();
        let ruins = inputs
            .settlements
            .centers
            .iter()
            .filter(|s| s.status == PlaceStatus::Ruined)
            .map(|s| s.center)
            .collect();
        let arid = inputs
            .natural
            .regions
            .iter()
            .filter(|r| matches!(r.character.wetness, Wetness::Arid | Wetness::SemiArid))
            .filter_map(|r| geometry_bounds(&r.geometry).map(|b| (b, &r.geometry)))
            .collect();

        let detail_map = inputs.terrain.detail();
        let mesh_m = detail_map.base_m();
        Ok(Self {
            evaluator,
            land,
            lakes,
            reaches,
            lairs,
            danger,
            protected,
            herds,
            springs,
            ruins,
            arid,
            noise,
            detail: inputs.detail,
            detail_map,
            mesh_m,
            wrap: inputs.wrap,
        })
    }

    fn height(&self, p: Point, fidelity: f64) -> f64 {
        self.evaluator
            .as_ref()
            .and_then(|ev| ev.height(p, fidelity).ok())
            .unwrap_or(100.)
    }

    fn on_dry_land(&self, p: Point, height_m: f64) -> bool {
        if in_any(&self.lakes, p) {
            return false;
        }
        if !self.land.is_empty() {
            return in_any(&self.land, p);
        }
        height_m >= -5.
    }

    fn nearest_river_dist(&self, p: Point, max_d: f64) -> Option<f64> {
        let mut best = max_d;
        let mut hit = false;
        for r in &self.reaches {
            if !in_padded(p, r.bounds, max_d) {
                continue;
            }
            for w in r.pts.windows(2) {
                let d = point_seg_dist(p, w[0], w[1]);
                if d < best {
                    best = d;
                    hit = true;
                }
            }
        }
        hit.then_some(best)
    }

    fn crossing_discharge(&self, a: Point, b: Point) -> f64 {
        let seg_b = seg_bounds(a, b);
        let mut max_q = 0.0_f64;
        for r in &self.reaches {
            if !boxes_overlap(seg_b, r.bounds) {
                continue;
            }
            if r.pts
                .windows(2)
                .any(|w| segments_intersect(a, b, w[0], w[1]).is_some())
            {
                max_q = max_q.max(r.discharge);
            }
        }
        max_q
    }
}

struct WildlifeIndex<'a> {
    lairs: Vec<(Point, f64)>,
    danger: Vec<(Bounds, &'a Geometry)>,
    herds: Vec<(Bounds, &'a Geometry)>,
}

fn index_wildlife<'a>(wildlife: Option<&'a Wildlife>) -> WildlifeIndex<'a> {
    let Some(w) = wildlife else {
        return WildlifeIndex {
            lairs: vec![],
            danger: vec![],
            herds: vec![],
        };
    };
    let lairs = w
        .lairs
        .iter()
        .filter(|l| l.holder == Kingdom::Animal)
        .map(|l| {
            let r = (30_000. + 22_000. * l.salience.clamp(0., 2.)).clamp(28_000., 90_000.);
            (l.at, r)
        })
        .collect();
    let danger = w
        .dangerous
        .iter()
        .filter_map(|d| geometry_bounds(&d.geometry).map(|b| (b, &d.geometry)))
        .collect();
    let herds = w
        .ranges
        .iter()
        .filter(|r| matches!(r.kind, RangeKind::HerdRange | RangeKind::MigrationRoute))
        .filter_map(|r| geometry_bounds(&r.geometry).map(|b| (b, &r.geometry)))
        .collect();
    WildlifeIndex {
        lairs,
        danger,
        herds,
    }
}

/// Realize one overland `DemandCorridor` into a curved terrain-steered `Way` plus its
/// mountain `Pass`es.
pub(super) fn realize_overland(
    inputs: &WaysInputs<'_>,
    surface: &OverlandSurface<'_>,
    trunks: &mut TrunkGrid,
    id: Id,
    corr: &DemandCorridor,
    style: WayStyle,
) -> Result<RealizedWay, String> {
    let (pts, causes) = route_overland_path(
        surface,
        trunks,
        corr.from_pt,
        corr.to_pt,
        style,
        corr.required,
    );
    if pts.len() < 2 {
        return Ok(None);
    }
    trunks.mark_points(&pts);
    let crossings = detect_crossings(surface, &pts, corr.mode);
    let passes = detect_passes(inputs, surface, id, corr.mode, &pts);
    let way = Way {
        id,
        from: corr.from,
        to: corr.to,
        geometry: line(&pts),
        mode: corr.mode,
        use_weight: corr.use_weight,
        crossings,
        causes,
    };
    Ok(Some((way, passes)))
}

/// Refine a clipped parent World overland way onto finer Region terrain while preserving
/// exact clipped boundary entry/exit endpoints and co-locking inherited river crossings and
/// mountain passes.
#[expect(
    clippy::too_many_arguments,
    reason = "Inherited overland corridor refinement reads ways inputs, terrain/water surface, trunk sharing grid, parent way, parent mountain passes, clipped geometry, and corridor style"
)]
pub(super) fn refine_inherited_overland(
    inputs: &WaysInputs<'_>,
    surface: &OverlandSurface<'_>,
    trunks: &mut TrunkGrid,
    parent: &Way,
    parent_passes: &[Pass],
    clipped: &Geometry,
    style: WayStyle,
) -> Result<RefinedOverland, String> {
    let (id, mode) = (parent.id, parent.mode);
    let pinned_waypoints = collect_way_waypoints(surface, parent, parent_passes);
    let runs = crate::spatial::trace_paths(clipped);
    let mut refined_runs: Vec<Vec<Position>> = vec![];
    let mut all_crossings = vec![];
    let mut all_passes = vec![];
    for run in runs {
        let raw: Vec<Point> = run.into_iter().map(xy).collect();
        if raw.len() < 2 {
            continue;
        }
        let anchors = anchors_with_waypoints(&raw, 180_000., &pinned_waypoints, 28_000.);
        let mut combined: Vec<Point> = vec![];
        for pair in anchors.windows(2) {
            let (seg, _) = route_overland_path(surface, trunks, pair[0], pair[1], style, true);
            if combined.is_empty() {
                combined.extend(seg);
            } else {
                combined.extend(seg.into_iter().skip(1));
            }
        }
        if combined.len() >= 2 {
            trunks.mark_points(&combined);
            let mut crossings = detect_crossings(surface, &combined, mode);
            retain_pinned_crossings(&mut crossings, &parent.crossings, &combined);
            all_crossings.extend(crossings);
            let mut passes = detect_passes(inputs, surface, id, mode, &combined);
            retain_pinned_passes(surface, &mut passes, parent_passes, id, &combined);
            all_passes.extend(passes);
            refined_runs.push(combined.into_iter().map(Position::XY).collect());
        }
    }
    let geom = match refined_runs.len() {
        0 => clipped.clone(),
        1 => Geometry::LineString {
            coordinates: refined_runs.pop().unwrap(),
        },
        _ => Geometry::MultiLineString {
            coordinates: refined_runs,
        },
    };
    Ok((geom, all_crossings, all_passes))
}

#[derive(Clone, Copy)]
struct PatchCell {
    pt: Point,
    height_m: f64,
    passable: bool,
    mult: f64,
    flags: u8,
}

struct PatchFrame {
    origin: Point,
    u: Point,
    v: Point,
    step: f64,
    nx: usize,
    ny: usize,
    half_w: i32,
}

impl PatchFrame {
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

fn route_overland_path(
    surface: &OverlandSurface<'_>,
    trunks: &TrunkGrid,
    start: Point,
    goal: Point,
    style: WayStyle,
    required: bool,
) -> (Vec<Point>, Vec<String>) {
    let dx = goal[0] - start[0];
    let dy = goal[1] - start[1];
    let dist = dx.hypot(dy);
    if dist < 1_500. {
        return (vec![start, goal], style_causes(style, false, 0));
    }

    let min_step = if surface.detail == Detail::World {
        surface.mesh_m.clamp(6_000., 20_000.)
    } else {
        surface.mesh_m.clamp(1_200., 6_000.)
    };
    let nx = ((dist / min_step).round() as usize).clamp(10, 34);
    let step = dist / nx as f64;
    let half_w = HALF_WIDTH_STEPS;
    let ny = (2 * half_w + 1) as usize;
    let frame = PatchFrame {
        origin: start,
        u: [dx / dist, dy / dist],
        v: [-dy / dist, dx / dist],
        step,
        nx,
        ny,
        half_w,
    };

    let mut cells = sample_patch_cells(&frame, surface, trunks, style, required);
    let start_idx = frame.index(0, half_w as usize);
    let goal_idx = frame.index(nx, half_w as usize);
    let mut path_indices = astar_patch(&frame, &cells, surface, style, start_idx, goal_idx);
    // If a narrow isthmus or fjord fell between mesh samples, retry with steep water
    // penalty so the route still hugs land and bends organically instead of collapsing
    // into a 2-point straight chord.
    if path_indices.len() <= 2 && nx > 2 {
        for cell in &mut cells {
            if !cell.passable {
                cell.passable = true;
                cell.mult = 14.0;
            }
        }
        path_indices = astar_patch(&frame, &cells, surface, style, start_idx, goal_idx);
    }

    let lair_near_chord = surface
        .lairs
        .iter()
        .any(|&(lp, r)| point_seg_dist(lp, start, goal) < r * 0.9);
    let mut flags = 0u8;
    let mut raw_pts = Vec::with_capacity(path_indices.len());
    for (k, &idx) in path_indices.iter().enumerate() {
        flags |= cells[idx].flags;
        let pt = if k == 0 {
            start
        } else if k + 1 == path_indices.len() {
            goal
        } else {
            cells[idx].pt
        };
        raw_pts.push(pt);
    }
    let smoothed = chaikin(&raw_pts, 1);
    let lair_detour = lair_near_chord && path_deviates(&smoothed, start, goal, step * 1.4);
    (smoothed, style_causes(style, lair_detour, flags))
}

fn sample_patch_cells(
    frame: &PatchFrame,
    surface: &OverlandSurface<'_>,
    trunks: &TrunkGrid,
    style: WayStyle,
    required: bool,
) -> Vec<PatchCell> {
    let total = (frame.nx + 1) * frame.ny;
    let mut cells = Vec::with_capacity(total);
    let fidelity = frame.step.max(surface.mesh_m);
    for iy in 0..frame.ny {
        let lateral = (iy as i32 - frame.half_w).abs() as f64;
        for ix in 0..=frame.nx {
            let pt = frame.world_point(ix, iy);
            let is_end = (ix == 0 || ix == frame.nx) && iy == frame.half_w as usize;
            let height_m = surface.height(pt, fidelity.min(surface.detail_map.at(pt)));
            let passable = is_end || surface.on_dry_land(pt, height_m);
            let (mult, flags) = if passable {
                cell_multiplier(surface, trunks, pt, style, required, (lateral, frame.step))
            } else {
                (f64::INFINITY, 0)
            };
            cells.push(PatchCell {
                pt,
                height_m,
                passable,
                mult,
                flags,
            });
        }
    }
    cells
}

fn cell_multiplier(
    surface: &OverlandSurface<'_>,
    trunks: &TrunkGrid,
    pt: Point,
    style: WayStyle,
    required: bool,
    geom_ctx: (f64, f64),
) -> (f64, u8) {
    let (lateral_steps, step) = geom_ctx;
    let mut mult = (1.0 + style.wander * surface.noise.signed(pt)).clamp(0.42, 2.2);
    mult *= hazard_multiplier(surface, pt, required);
    let (mag_mult, flags) = magnet_multiplier(surface, pt, style, step);
    mult *= mag_mult;
    if trunks.contains(pt) {
        mult *= 0.72;
    }
    if style.surveyed_straight && lateral_steps > 0. {
        mult *= 1.0 + 0.45 * lateral_steps.min(5.);
    }
    (mult, flags)
}

fn hazard_multiplier(surface: &OverlandSurface<'_>, pt: Point, required: bool) -> f64 {
    let mut mult = 1.0;
    for &(lp, radius) in &surface.lairs {
        let d = (pt[0] - lp[0]).hypot(pt[1] - lp[1]);
        if d < radius {
            let t = 1.0 - d / radius;
            mult *= 1.0 + 8.0 * t * t;
        }
    }
    if in_any(&surface.danger, pt) {
        mult *= 4.5;
    }
    if in_any(&surface.protected, pt) {
        mult *= if required { 3.5 } else { 9.5 };
    }
    mult
}

fn magnet_multiplier(
    surface: &OverlandSurface<'_>,
    pt: Point,
    style: WayStyle,
    step: f64,
) -> (f64, u8) {
    let mut mult = 1.0;
    let mut flags = 0u8;
    let river_d = surface.nearest_river_dist(pt, step * 2.4);
    if river_d.is_some_and(|d| d > step * 0.25) {
        mult *= style.valley_bonus;
        flags |= FLAG_VALLEY;
    }
    if style.herd_bonus < 0.99 && in_any(&surface.herds, pt) {
        mult *= style.herd_bonus;
        flags |= FLAG_HERD;
    }
    if in_any(&surface.arid, pt) {
        let near_spring = surface
            .springs
            .iter()
            .any(|&sp| (pt[0] - sp[0]).hypot(pt[1] - sp[1]) < 32_000.);
        if near_spring {
            mult *= 0.72;
            flags |= FLAG_SPRING;
        } else if river_d.is_none() {
            mult *= 1.55;
        }
    }
    if surface
        .ruins
        .iter()
        .any(|&rp| (pt[0] - rp[0]).hypot(pt[1] - rp[1]) < 32_000.)
    {
        mult *= 0.80;
        flags |= FLAG_RUIN;
    }
    (mult, flags)
}

fn astar_patch(
    frame: &PatchFrame,
    cells: &[PatchCell],
    surface: &OverlandSurface<'_>,
    style: WayStyle,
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

    let cols = frame.nx + 1;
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
            if vx < 0 || vx > frame.nx as i32 || vy < 0 || vy >= frame.ny as i32 {
                continue;
            }
            let v = frame.index(vx as usize, vy as usize);
            if !cells[v].passable {
                continue;
            }
            let step_cost = overland_step_cost(&cells[u], &cells[v], surface, style);
            let cand = g[u] + step_cost;
            if cand < g[v] {
                g[v] = cand;
                prev[v] = u;
                let h = (cells[v].pt[0] - goal_pt[0]).hypot(cells[v].pt[1] - goal_pt[1]) * 0.40;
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

fn overland_step_cost(
    a: &PatchCell,
    b: &PatchCell,
    surface: &OverlandSurface<'_>,
    style: WayStyle,
) -> f64 {
    let dist = (b.pt[0] - a.pt[0]).hypot(b.pt[1] - a.pt[1]).max(1.);
    let grade = ((b.height_m - a.height_m).abs() / dist).min(1.5);
    let slope_mult = (style.slope_factor * grade).exp().clamp(1., 18.);
    let q = surface.crossing_discharge(a.pt, b.pt);
    let cross_mult = if q > 0. { 1.0 + 0.045 * q.sqrt() } else { 1.0 };
    dist * 0.5 * (a.mult + b.mult) * slope_mult * cross_mult
}

fn detect_crossings(surface: &OverlandSurface<'_>, pts: &[Point], mode: Passage) -> Vec<Crossing> {
    if !mode.overland() {
        return vec![];
    }
    let mut out: Vec<Crossing> = vec![];
    let mut seen_reaches: BTreeSet<Id> = BTreeSet::new();
    let max_seg_span = surface.wrap.map_or(500_000., |w| w * 0.45);
    for seg in pts.windows(2) {
        if (seg[1][0] - seg[0][0]).abs() > max_seg_span {
            continue;
        }
        let sb = seg_bounds(seg[0], seg[1]);
        for r in &surface.reaches {
            if seen_reaches.contains(&r.id) || !boxes_overlap(sb, r.bounds) {
                continue;
            }
            let hit = r.pts.windows(2).find_map(|rw| {
                if (rw[1][0] - rw[0][0]).abs() > max_seg_span {
                    None
                } else {
                    segments_intersect(seg[0], seg[1], rw[0], rw[1])
                }
            });
            let Some(pt) = hit else { continue };
            seen_reaches.insert(r.id);
            let bridge = match mode {
                Passage::Highway => r.discharge < HIGHWAY_BRIDGE_MAX_M3_S,
                Passage::Road => r.discharge < ROAD_BRIDGE_MAX_M3_S,
                _ => false,
            };
            let ferry = !bridge && r.discharge >= FERRY_CROSSING_M3_S;
            out.push(Crossing {
                water: r.id,
                point: pt,
                ferry,
                bridge,
            });
        }
    }
    out
}

fn detect_passes(
    inputs: &WaysInputs<'_>,
    surface: &OverlandSurface<'_>,
    way_id: Id,
    mode: Passage,
    pts: &[Point],
) -> Vec<Pass> {
    if !matches!(mode, Passage::Highway | Passage::Road | Passage::Track) || pts.len() < 3 {
        return vec![];
    }
    let heights: Vec<f64> = pts
        .iter()
        .map(|&p| surface.height(p, surface.detail_map.at(p).max(500.)))
        .collect();
    let mut out = vec![];
    let mut last_pass: Option<Point> = None;
    for k in 1..(pts.len() - 1) {
        let h = heights[k];
        let local_peak = h >= PASS_MIN_HEIGHT_M
            && h > heights[k - 1] + PASS_MIN_PROMINENCE_M
            && h > heights[k + 1] + PASS_MIN_PROMINENCE_M;
        let near_col = inputs.natural.links.iter().any(|l| {
            l.pass_m >= PASS_MIN_HEIGHT_M
                && (pts[k][0] - l.pass[0]).hypot(pts[k][1] - l.pass[1]) < 22_000.
        });
        if !(local_peak || (near_col && h >= PASS_MIN_HEIGHT_M)) {
            continue;
        }
        if last_pass.is_some_and(|lp| (pts[k][0] - lp[0]).hypot(pts[k][1] - lp[1]) < 40_000.) {
            continue;
        }
        last_pass = Some(pts[k]);
        out.push(Pass {
            id: child(way_id, &format!("pass {k}")),
            point: pts[k],
            height_m: h,
            way: way_id,
        });
    }
    out
}

fn style_causes(style: WayStyle, lair_detour: bool, flags: u8) -> Vec<String> {
    let mut out = vec![];
    if style.surveyed_straight {
        out.push("surveyed-causeway".into());
    }
    if lair_detour {
        out.push("lair-detour".into());
    }
    if flags & FLAG_HERD != 0 {
        out.push("herd-track".into());
    }
    if flags & FLAG_SPRING != 0 {
        out.push("spring-caravan".into());
    }
    if flags & FLAG_RUIN != 0 {
        out.push("ruin-roadbed".into());
    }
    if flags & FLAG_VALLEY != 0 && !style.surveyed_straight {
        out.push("valley-route".into());
    }
    out
}

fn path_deviates(pts: &[Point], a: Point, b: Point, threshold: f64) -> bool {
    pts.iter().any(|&p| point_seg_dist(p, a, b) > threshold)
}

fn subsample_anchors(pts: &[Point], max_span_m: f64) -> Vec<Point> {
    let mut out = vec![pts[0]];
    let mut accum = 0.;
    for w in pts.windows(2) {
        accum += (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if accum >= max_span_m {
            out.push(w[1]);
            accum = 0.;
        }
    }
    let last = *pts.last().unwrap();
    if (out.last().unwrap()[0] - last[0]).hypot(out.last().unwrap()[1] - last[1]) > 1. {
        out.push(last);
    }
    out
}

fn collect_way_waypoints(
    surface: &OverlandSurface<'_>,
    parent: &Way,
    parent_passes: &[Pass],
) -> Vec<Point> {
    let mut out = Vec::new();
    for c in &parent.crossings {
        let mut best_on_river: Option<(f64, Point)> = None;
        for r in surface.reaches.iter().filter(|r| r.id == c.water) {
            for rw in r.pts.windows(2) {
                let q = closest_point_on_seg(c.point, rw[0], rw[1]);
                let d = (q[0] - c.point[0]).hypot(q[1] - c.point[1]);
                if best_on_river.is_none_or(|(bd, _)| d < bd) {
                    best_on_river = Some((d, q));
                }
            }
        }
        let target = match best_on_river {
            // Keep already-articulated fine crossing sites exact; snap coarse unarticulated
            // crossings onto the refined river throat so bridge and river stay co-located.
            Some((d, _)) if d <= 120. => c.point,
            Some((d, q)) if d <= 18_000. => q,
            _ => c.point,
        };
        out.push(target);
    }
    for p in parent_passes.iter().filter(|p| p.way == parent.id) {
        out.push(p.point);
    }
    out
}

fn anchors_with_waypoints(
    raw: &[Point],
    max_span_m: f64,
    waypoints: &[Point],
    max_snap_m: f64,
) -> Vec<Point> {
    if waypoints.is_empty() || raw.len() < 2 {
        return subsample_anchors(raw, max_span_m);
    }
    let mut cum = Vec::with_capacity(raw.len());
    cum.push(0.0_f64);
    for w in raw.windows(2) {
        cum.push(cum.last().copied().unwrap_or(0.) + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let total = cum.last().copied().unwrap_or(0.);
    if total <= 50. {
        return subsample_anchors(raw, max_span_m);
    }
    let mut pins: Vec<(f64, Point)> = Vec::new();
    for &wp in waypoints {
        let mut best: Option<(f64, f64)> = None;
        for (i, w) in raw.windows(2).enumerate() {
            let q = closest_point_on_seg(wp, w[0], w[1]);
            let d = (wp[0] - q[0]).hypot(wp[1] - q[1]);
            let seg_len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let t = if seg_len > 1e-6 {
                ((q[0] - w[0][0]).hypot(q[1] - w[0][1]) / seg_len).clamp(0., 1.)
            } else {
                0.
            };
            let s = cum[i] + t * seg_len;
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, s));
            }
        }
        if let Some((d, s)) = best {
            if d <= max_snap_m && s > 25. && s < total - 25. {
                pins.push((s, wp));
            }
        }
    }
    if pins.is_empty() {
        return subsample_anchors(raw, max_span_m);
    }
    // hpc-exempt: tiny list of crossings/passes (0..12) along a single inherited road corridor.
    pins.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut anchors = vec![raw[0]];
    let mut prev_s = 0.0;
    for (pin_s, pin_pt) in pins {
        if pin_s - prev_s < 25. {
            continue;
        }
        let mut step_s = prev_s + max_span_m;
        while step_s < pin_s - max_span_m * 0.35 {
            anchors.push(point_at_arc_s(raw, &cum, step_s));
            step_s += max_span_m;
        }
        anchors.push(pin_pt);
        prev_s = pin_s;
    }
    let mut step_s = prev_s + max_span_m;
    while step_s < total - max_span_m * 0.35 {
        anchors.push(point_at_arc_s(raw, &cum, step_s));
        step_s += max_span_m;
    }
    let last = *raw.last().unwrap();
    if (anchors.last().unwrap()[0] - last[0]).hypot(anchors.last().unwrap()[1] - last[1]) > 1. {
        anchors.push(last);
    }
    anchors
}

fn point_at_arc_s(pts: &[Point], cum: &[f64], s: f64) -> Point {
    let idx = cum
        .partition_point(|&c| c < s)
        .saturating_sub(1)
        .min(pts.len().saturating_sub(2));
    let seg_len = (cum[idx + 1] - cum[idx]).max(1e-9);
    let t = ((s - cum[idx]) / seg_len).clamp(0., 1.);
    [
        pts[idx][0] + t * (pts[idx + 1][0] - pts[idx][0]),
        pts[idx][1] + t * (pts[idx + 1][1] - pts[idx][1]),
    ]
}

fn closest_point_on_seg(p: Point, a: Point, b: Point) -> Point {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0. {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    } else {
        0.
    };
    [a[0] + t * dx, a[1] + t * dy]
}

fn dist_to_polyline(p: Point, pts: &[Point]) -> f64 {
    pts.windows(2)
        .map(|w| point_seg_dist(p, w[0], w[1]))
        .fold(f64::INFINITY, f64::min)
}

fn retain_pinned_crossings(
    detected: &mut Vec<Crossing>,
    inherited: &[Crossing],
    polyline: &[Point],
) {
    for pc in inherited {
        if dist_to_polyline(pc.point, polyline) <= 35.
            && !detected.iter().any(|c| c.water == pc.water)
        {
            detected.push(pc.clone());
        }
    }
}

fn retain_pinned_passes(
    surface: &OverlandSurface<'_>,
    detected: &mut Vec<Pass>,
    parent_passes: &[Pass],
    way_id: Id,
    polyline: &[Point],
) {
    for pp in parent_passes.iter().filter(|p| p.way == way_id) {
        if dist_to_polyline(pp.point, polyline) > 500. {
            continue;
        }
        if let Some(existing) = detected
            .iter_mut()
            .find(|dp| (dp.point[0] - pp.point[0]).hypot(dp.point[1] - pp.point[1]) <= 15_000.)
        {
            existing.id = pp.id;
            existing.point = pp.point;
        } else {
            let h = surface.height(pp.point, surface.detail_map.at(pp.point).max(250.));
            detected.push(Pass {
                id: pp.id,
                point: pp.point,
                height_m: h.max(pp.height_m),
                way: way_id,
            });
        }
    }
}

fn in_any(list: &[(Bounds, &Geometry)], p: Point) -> bool {
    list.iter()
        .any(|&(b, g)| in_bounds(p, b) && geometry_contains(g, p))
}

fn in_padded(p: Point, b: Bounds, pad: f64) -> bool {
    p[0] >= b.0 - pad && p[0] <= b.2 + pad && p[1] >= b.1 - pad && p[1] <= b.3 + pad
}

fn seg_bounds(a: Point, b: Point) -> Bounds {
    Bounds(
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[0].max(b[0]),
        a[1].max(b[1]),
    )
}

fn points_bounds(pts: &[Point]) -> Option<Bounds> {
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

fn boxes_overlap(a: Bounds, b: Bounds) -> bool {
    a.0 <= b.2 && a.2 >= b.0 && a.1 <= b.3 && a.3 >= b.1
}

pub(super) fn point_seg_dist(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0. {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    } else {
        0.
    };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

fn segments_intersect(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let denom = r[0] * s[1] - r[1] * s[0];
    if denom.abs() < 1e-9 {
        return None;
    }
    let qmp = [c[0] - a[0], c[1] - a[1]];
    let t = (qmp[0] * s[1] - qmp[1] * s[0]) / denom;
    let u = (qmp[0] * r[1] - qmp[1] * r[0]) / denom;
    ((0. ..=1.).contains(&t) && (0. ..=1.).contains(&u))
        .then_some([a[0] + t * r[0], a[1] + t * r[1]])
}
