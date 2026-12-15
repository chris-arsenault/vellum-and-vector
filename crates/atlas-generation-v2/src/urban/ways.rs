//! Two-stage curved graded principal thoroughfares for `city-layout`.
//!
//! 1. Demand & corridor graph: keeps incoming regional highways continuous across the
//!    surrounding countryside into the city core, connects approaches, district centers,
//!    major works, and hotspot POIs over a terrain- and permeability-weighted graph with
//!    strong corridor sharing and parallel-shortcut suppression.
//! 2. Corridor shaping: chains degree-2 links into continuous thoroughfares and curves
//!    non-bridge corridors with terrain-aware contour deflection (switchbacks on steep
//!    grades) and `atlas-chance` `Noise` scaled by `1 - charter.posture.planned_order`,
//!    preserving water and reservation clearances and tight ADR 0026 `SpatialSet` bounds.
use super::*;
use atlas_chance::chance::Noise;
use atlas_hpc::{Direction, KeyedHeap};
use std::f64::consts::PI;

struct Station {
    p: Point,
    height: f64,
    attract: f64,
    id: Option<Id>,
}
struct Link {
    a: usize,
    b: usize,
    cost: f64,
    traffic: f64,
    retained: bool,
    bridges: Vec<(Id, Geometry)>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "Thoroughfare routing reads body, districts, destinations, charter planned_order, water, layout controls, and seeded chance"
)]
pub(super) fn connect(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    ds: &[&DistrictProgram],
    destinations: &[&Destination],
    charter: Option<&CityCharter>,
    water: &[(Id, Geometry)],
    c: &LayoutControls,
    seed: u64,
    out: &mut Vec<CityWork>,
) -> Result<(), String> {
    let survey = WaySurvey {
        input,
        s,
        body,
        ds,
        water,
        c,
    };
    let draw = Chance::for_seed(seed, "principal way survey").about(&s.id.to_bytes());
    let (stations, terminals) = survey.stations(destinations, draw, out)?;
    if terminals < 2 {
        return Ok(());
    }
    let (mut links, adj) = survey.links(&stations, out)?;
    assign_traffic(&stations, terminals, s.center, &adj, &mut links, c, draw)?;
    let planned = charter.map_or(0.45, |ch| ch.posture.planned_order);
    publish_curved_links(
        input, s, body, water, &stations, links, planned, c, draw, out,
    )?;
    Ok(())
}

struct WaySurvey<'a, 'env> {
    input: &'a UrbanInputs<'env>,
    s: &'a Settlement,
    body: &'a Geometry,
    ds: &'a [&'a DistrictProgram],
    water: &'a [(Id, Geometry)],
    c: &'a LayoutControls,
}
type Adjacency = Vec<Vec<(usize, usize)>>;

impl WaySurvey<'_, '_> {
    fn approaches(
        &self,
        draw: Chance,
        reserves_union: Option<&Geometry>,
        water_union: Option<&Geometry>,
        out: &mut Vec<CityWork>,
    ) -> Result<Vec<(Point, f64, Id)>, String> {
        let Self {
            input,
            s,
            body,
            ds,
            c,
            ..
        } = *self;
        let k = input.kernel;
        let mut anchors: Vec<_> = ds
            .iter()
            .map(|d| (d.center, d.demand.access + d.demand.civic, d.id))
            .collect();
        let approach_noise = draw.about(b"regional approach").noise(620., 2);
        let sel_mask = k.prepare_area(input.selection)?;
        for w in input.ways.segments.iter().filter(|w| w.mode.overland()) {
            // Only keep regional highways that actually serve this city body,
            // curving their coarse regional chords across both countryside and city while
            // pinning exact map-frame boundary entry/exit points for parent agreement.
            let Some(inside) = k.clip_trace(&w.geometry, body)? else {
                continue;
            };
            let full = k
                .clip_trace(&w.geometry, input.selection)?
                .unwrap_or_else(|| inside.clone());
            for (i, path) in crate::spatial::trace_paths(&full).into_iter().enumerate() {
                if path.len() < 2 {
                    continue;
                }
                let raw: Vec<Point> = path.iter().copied().map(xy).collect();
                let crossing_pts: Vec<Point> = w.crossings.iter().map(|cr| cr.point).collect();
                let curved = curve_approach_trace_pinned(
                    input,
                    sel_mask.as_ref(),
                    water_union,
                    reserves_union,
                    &raw,
                    &crossing_pts,
                    approach_noise,
                )?;
                let id = child(w.id, &format!("approach {} {i}", s.id));
                let g = line(&curved);
                if !out.iter().any(|x| x.id == id) {
                    out.push(CityWork {
                        id,
                        settlement: s.id,
                        kind: WorkKind::PrincipalWay,
                        geometry: g.clone(),
                        width_m: 5.5 + w.use_weight.min(7.5),
                        related: vec![w.id],
                    });
                }
                append_approach_anchors(k, body, &g, id, w.use_weight, &mut anchors)?;
            }
        }
        append_pinned_way_anchors(k, s, c, &mut anchors)?;
        Ok(anchors)
    }

    fn stations(
        &self,
        destinations: &[&Destination],
        draw: Chance,
        out: &mut Vec<CityWork>,
    ) -> Result<(Vec<Station>, usize), String> {
        let Self {
            input,
            s,
            body,
            c,
            water,
            ..
        } = *self;
        let k = input.kernel;
        let reserves: Vec<_> = out
            .iter()
            .filter(|w| {
                w.settlement == s.id && matches!(w.kind, WorkKind::Park | WorkKind::Reservation)
            })
            .cloned()
            .collect();
        let reserves_union = union(
            k,
            &reserves
                .iter()
                .map(|w| w.geometry.clone())
                .collect::<Vec<_>>(),
        )?;
        let water_union = union(k, &water.iter().map(|(_, g)| g.clone()).collect::<Vec<_>>())?;
        let mut anchors =
            self.approaches(draw, reserves_union.as_ref(), water_union.as_ref(), out)?;
        for d in destinations {
            if let Some(w) = reserves.iter().find(|w| w.id == d.id) {
                anchors.push((d.center, 1.2, w.id));
            } else if let Some(weight) = unreserved_anchor_weight(d) {
                anchors.push((d.center, weight, d.id));
            }
        }
        let mut stations = self.anchor_stations(anchors, &reserves)?;
        let excluded: Vec<_> = water
            .iter()
            .map(|(_, v)| v.clone())
            .chain(reserves.iter().map(|w| w.geometry.clone()))
            .collect();
        let dry = match union(k, &excluded)? {
            Some(e) => k.overlay(body, &e, Overlay::Difference)?,
            None => Some(body.clone()),
        };
        if let Some(ref dry_geom) = dry {
            self.add_collector_hubs(dry_geom, draw, &mut stations)?;
        }
        let terminals = stations.len();
        if terminals < 2 {
            return Ok((stations, terminals));
        }
        let grain = c
            .road_grain_m
            .max((k.area(body)? / terminals as f64).sqrt() * 0.14);
        let count = (k.area(body)? / grain.powi(2)).ceil().max(24.) as usize;
        if let Some(dry) = dry {
            for p in survey(input, &dry, count, draw)? {
                station(input, &mut stations, p, 0., None)?;
            }
        }
        Ok((stations, terminals))
    }

    fn anchor_stations(
        &self,
        anchors: Vec<(Point, f64, Id)>,
        reserves: &[CityWork],
    ) -> Result<Vec<Station>, String> {
        let k = self.input.kernel;
        let origin = self
            .ds
            .iter()
            .max_by(|a, b| {
                (a.demand.access + a.demand.civic).total_cmp(&(b.demand.access + b.demand.civic))
            })
            .unwrap()
            .center;
        let mut stations = Vec::new();
        for (mut p, attract, id) in anchors {
            for reserve in reserves {
                if k.relation(&reserve.geometry, &point(p), Predicate::Covers)? {
                    let boundary = k
                        .boundary(&reserve.geometry)?
                        .ok_or("A principal reservation needs an edge")?;
                    p = xy(k.nearest_points(&boundary, &point(origin))?[0]);
                }
            }
            station(self.input, &mut stations, p, attract, Some(id))?;
        }
        Ok(stations)
    }

    fn add_collector_hubs(
        &self,
        dry_geom: &Geometry,
        draw: Chance,
        stations: &mut Vec<Station>,
    ) -> Result<(), String> {
        let Self {
            input,
            s,
            body,
            ds,
            c,
            ..
        } = *self;
        if input.kernel.area(body)? <= 1.8e6 || c.road_density <= 0.1 {
            return Ok(());
        }
        let min_hub_sep = (c.road_grain_m * 1.9).max(320.);
        let max_extra = (ds.len() * 3 / 2).clamp(3, 12);
        let mut added = 0usize;
        for cand in survey(input, dry_geom, max_extra * 6, draw.nth(5))? {
            if added >= max_extra {
                break;
            }
            if (input.height)(cand)? <= 0.0
                || stations.iter().any(|st| distance(st.p, cand) < min_hub_sep)
            {
                continue;
            }
            let hub_id = child(s.id, &format!("collector hub {added}"));
            station(input, stations, cand, 0.55, Some(hub_id))?;
            added += 1;
        }
        Ok(())
    }

    fn links(
        &self,
        stations: &[Station],
        out: &[CityWork],
    ) -> Result<(Vec<Link>, Adjacency), String> {
        let Self {
            input, s, water, ..
        } = *self;
        let k = input.kernel;
        let positions: Vec<_> = stations.iter().map(|s| Position::XY(s.p)).collect();
        let pairs = if positions.len() == 2 {
            vec![[0, 1]]
        } else {
            k.delaunay_edges(&positions)?
        };
        let mut links = Vec::new();
        let mut adj = vec![Vec::new(); stations.len()];
        let retained_lines = self.collect_retained_links(stations, out, &mut links, &mut adj)?;
        let link_ground = self.build_link_ground()?;
        let mask = k.prepare_area(&link_ground)?;
        let reservations = union(
            k,
            &out.iter()
                .filter(|w| {
                    w.settlement == s.id && matches!(w.kind, WorkKind::Park | WorkKind::Reservation)
                })
                .map(|w| w.geometry.clone())
                .collect::<Vec<_>>(),
        )?;
        let mut water_index = atlas_map::spatial::BoundsIndex::default();
        for (_, w) in water {
            water_index.push(k.bounds(w)?);
        }
        for [a, b] in pairs {
            if adj[a].iter().any(|(to, _)| *to == b) {
                continue;
            }
            let g = line(&[stations[a].p, stations[b].p]);
            if !mask.covers(&g)? || crosses_reservation(k, reservations.as_ref(), &g)? {
                continue;
            }
            if let Some(link) = self.evaluate_link(
                (a, &stations[a]),
                (b, &stations[b]),
                &g,
                &water_index,
                &retained_lines,
            )? {
                let edge = links.len();
                links.push(link);
                adj[a].push((b, edge));
                adj[b].push((a, edge));
            }
        }
        Ok((links, adj))
    }

    fn collect_retained_links(
        &self,
        stations: &[Station],
        out: &[CityWork],
        links: &mut Vec<Link>,
        adj: &mut Adjacency,
    ) -> Result<Vec<Geometry>, String> {
        let k = self.input.kernel;
        let mut retained_lines = Vec::new();
        for road in out.iter().filter(|w| {
            w.settlement == self.s.id && matches!(w.kind, WorkKind::PrincipalWay | WorkKind::Bridge)
        }) {
            retained_lines.push(road.geometry.clone());
            let clipped = k
                .clip_trace(&road.geometry, self.body)?
                .unwrap_or_else(|| road.geometry.clone());
            for path in crate::spatial::trace_paths(&clipped) {
                let find =
                    |p: Position| stations.iter().position(|st| distance(st.p, xy(p)) < 0.05);
                let (Some(a), Some(b)) = (find(path[0]), find(*path.last().unwrap())) else {
                    continue;
                };
                if a == b {
                    continue;
                }
                let edge = links.len();
                let length = k.length(&Geometry::LineString { coordinates: path })?;
                links.push(Link {
                    a,
                    b,
                    cost: length * 0.28,
                    traffic: 0.,
                    retained: true,
                    bridges: vec![],
                });
                adj[a].push((b, edge));
                adj[b].push((a, edge));
            }
        }
        Ok(retained_lines)
    }

    fn build_link_ground(&self) -> Result<Geometry, String> {
        // Allow candidate links to span water channels between dry banks of `body`;
        // `evaluate_link` validates every crossing against `c.bridge_span_m` and reach data.
        let k = self.input.kernel;
        let mut span_parts = vec![self.body.clone()];
        let near_body = k.buffer(self.body, self.c.bridge_span_m.max(20.) + 10.)?;
        for (_, w) in self.water {
            let near = match &near_body {
                Some(buf) => k.relation(buf, w, Predicate::Intersects)?,
                None => true,
            };
            if near {
                span_parts.push(w.clone());
            }
        }
        Ok(union(k, &span_parts)?.unwrap_or_else(|| self.body.clone()))
    }

    fn evaluate_link(
        &self,
        (a, u): (usize, &Station),
        (b, v): (usize, &Station),
        g: &Geometry,
        water_index: &atlas_map::spatial::BoundsIndex,
        retained_lines: &[Geometry],
    ) -> Result<Option<Link>, String> {
        let Self {
            input,
            ds,
            water,
            c,
            ..
        } = *self;
        let k = input.kernel;
        let span = distance(u.p, v.p);
        let mid = [(u.p[0] + v.p[0]) * 0.5, (u.p[1] + v.p[1]) * 0.5];
        let h = (input.height)(mid)?;
        if h <= 0.0 {
            return Ok(None);
        }
        let ground = (input.ground)(mid)?;
        let grade = ((h - u.height).abs() + (h - v.height).abs()) / span.max(0.01);
        let mut bridges = Vec::new();
        let mut crossing_cost = 0.;
        for w in water_index.query(k.bounds(g)?) {
            let (id, surface) = &water[w];
            let Some(cross) = k.overlay(g, surface, Overlay::Intersection)? else {
                continue;
            };
            let width = k.length(&cross)?;
            if width <= 0.01 {
                continue;
            }
            let waterbody = input.water.reaches.iter().find(|r| r.id == *id);
            if width > c.bridge_span_m
                || waterbody.is_none()
                || k.relation(surface, &point(u.p), Predicate::Covers)?
                || k.relation(surface, &point(v.p), Predicate::Covers)?
            {
                return Ok(None);
            }
            let depth = waterbody.map_or(0., |w| w.depth_m);
            crossing_cost += width * (4. + depth.max(0.) * 0.15) + 30.;
            bridges.push((*id, cross));
        }
        // Suppress redundant parallel links hugging an already-retained highway corridor.
        let parallel_band = c.road_grain_m * WAY_PARALLEL_SUPPRESS_SHARE;
        let mut parallel_penalty: f64 = 1.0;
        let mid_pt = point(mid);
        for ret in retained_lines {
            let d = k.distance(&mid_pt, ret)?;
            if d > 1.0 && d < parallel_band {
                parallel_penalty = parallel_penalty.max(1.0 + 1.6 * (1.0 - d / parallel_band));
            }
        }
        let near = ds
            .iter()
            .min_by(|l, r| distance(l.center, mid).total_cmp(&distance(r.center, mid)))
            .unwrap();
        let ground_drag = 1. + 2.6 * ground.wetness + 2.8 * ground.hazard;
        let cost = span * parallel_penalty * ground_drag * (1. + 18. * grade + 60. * grade.powi(2))
            / (0.8 + 0.35 * near.demand.permeability)
            + crossing_cost;
        Ok(Some(Link {
            a,
            b,
            cost,
            traffic: 0.,
            retained: false,
            bridges,
        }))
    }
}

fn crosses_reservation(
    k: &dyn SpatialKernel,
    reserve: Option<&Geometry>,
    way: &Geometry,
) -> Result<bool, String> {
    let Some(r) = reserve else { return Ok(false) };
    match k.overlay(r, way, Overlay::Intersection)? {
        Some(g) => Ok(k.length(&g)? > 0.05),
        None => Ok(false),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Three-tier traffic routing builds primary arterial backbone, inter-district detour collectors, and outer circumferential beltways"
)]
fn assign_traffic(
    stations: &[Station],
    terminals: usize,
    center: Point,
    adj: &Adjacency,
    links: &mut [Link],
    c: &LayoutControls,
    draw: Chance,
) -> Result<(), String> {
    let mut order: Vec<_> = (0..terminals).collect();
    order.sort_by(|a, b| stations[*b].attract.total_cmp(&stations[*a].attract));
    // Tier 1: Primary arterial backbone connecting every terminal to the network.
    let mut reached = vec![order[0]];
    for &target in &order[1..] {
        let access = stations[target].attract;
        let route = shortest(target, &reached, adj, links, 0.45);
        if !route.is_empty() {
            for i in route {
                links[i].traffic += access;
            }
            reached.push(target);
        } else if c
            .works
            .iter()
            .any(|w| Some(w.id) == stations[target].id && w.kind == WorkKind::Gate)
        {
            return Err(
                "A pinned gate has no viable approach across the supplied terrain and water".into(),
            );
        } else {
            reached.push(target);
        }
    }
    if c.road_density <= 0. {
        return Ok(());
    }
    // Tier 2: Inter-district collector loops whenever neighboring terminals suffer a long detour.
    add_collector_loops(stations, terminals, adj, links, c.road_density, draw);
    // Tier 3: Circumferential / belt connections linking outer wards and gate approaches.
    add_belt_collectors(stations, terminals, center, adj, links, c.road_density);
    Ok(())
}

fn add_collector_loops(
    stations: &[Station],
    terminals: usize,
    adj: &Adjacency,
    links: &mut [Link],
    road_density: f64,
    draw: Chance,
) {
    let loop_prob = (0.35 + 0.90 * road_density).clamp(0.0, 0.95);
    for a in 0..terminals {
        let mut neighbors: Vec<(usize, f64)> = (0..terminals)
            .filter(|&b| b != a)
            .map(|b| (b, distance(stations[a].p, stations[b].p)))
            .collect();
        neighbors.sort_by(|l, r| l.1.total_cmp(&r.1));
        for &(b, direct) in neighbors.iter().take(2) {
            if b < a || direct < 140. || draw.unit([a as f64, b as f64]) >= loop_prob {
                continue;
            }
            let cur_dist = active_path_length(a, b, stations, adj, links);
            if cur_dist > direct * 1.50 {
                // Mild reuse penalty encourages real cross-district collectors instead of retracing the trunk.
                for i in shortest(a, &[b], adj, links, -0.30) {
                    links[i].traffic += (stations[a].attract + stations[b].attract) * 0.22;
                }
            }
        }
    }
}

fn add_belt_collectors(
    stations: &[Station],
    terminals: usize,
    center: Point,
    adj: &Adjacency,
    links: &mut [Link],
    road_density: f64,
) {
    if terminals < 4 || road_density < 0.25 {
        return;
    }
    let mut radii: Vec<(usize, f64, f64)> = (0..terminals)
        .map(|i| {
            let dx = stations[i].p[0] - center[0];
            let dy = stations[i].p[1] - center[1];
            (i, dx.hypot(dy), dy.atan2(dx))
        })
        .collect();
    radii.sort_by(|a, b| a.1.total_cmp(&b.1));
    let median_r = radii[radii.len() / 2].1;
    let mut ring: Vec<(usize, f64)> = radii
        .into_iter()
        .filter(|(_, r, _)| *r >= median_r * 0.85)
        .map(|(i, _, ang)| (i, ang))
        .collect();
    ring.sort_by(|a, b| a.1.total_cmp(&b.1));
    if ring.len() < 3 {
        return;
    }
    for k in 0..ring.len() {
        let a = ring[k].0;
        let b = ring[(k + 1) % ring.len()].0;
        let direct = distance(stations[a].p, stations[b].p);
        if direct < 180. {
            continue;
        }
        let cur_dist = active_path_length(a, b, stations, adj, links);
        if cur_dist > direct * 1.55 {
            for i in shortest(a, &[b], adj, links, -0.25) {
                links[i].traffic += 0.35;
            }
        }
    }
}

fn active_path_length(
    start: usize,
    goal: usize,
    stations: &[Station],
    adj: &[Vec<(usize, usize)>],
    links: &[Link],
) -> f64 {
    let mut dist = vec![f64::INFINITY; adj.len()];
    let mut queue = KeyedHeap::new([Direction::Ascending], Direction::Ascending);
    dist[start] = 0.;
    queue.push(start as u32, [0.]);
    while let Some((i, [d])) = queue.pop() {
        let i = i as usize;
        if d > dist[i] {
            continue;
        }
        if i == goal {
            return d;
        }
        for &(j, edge) in &adj[i] {
            let e = &links[edge];
            if e.traffic <= 0. && !e.retained {
                continue;
            }
            let next = d + distance(stations[i].p, stations[j].p);
            if next < dist[j] {
                dist[j] = next;
                queue.push(j as u32, [next]);
            }
        }
    }
    f64::INFINITY
}

#[expect(
    clippy::too_many_arguments,
    reason = "Publishes merged curved corridors while checking dry body, water, and reservation clearances"
)]
fn publish_curved_links(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    water: &[(Id, Geometry)],
    stations: &[Station],
    links: Vec<Link>,
    planned_order: f64,
    c: &LayoutControls,
    draw: Chance,
    out: &mut Vec<CityWork>,
) -> Result<(), String> {
    let k = input.kernel;
    let body_mask = k.prepare_area(body)?;
    let water_union = union(k, &water.iter().map(|(_, g)| g.clone()).collect::<Vec<_>>())?;
    let reserves_union = union(
        k,
        &out.iter()
            .filter(|w| {
                w.settlement == s.id && matches!(w.kind, WorkKind::Park | WorkKind::Reservation)
            })
            .map(|w| w.geometry.clone())
            .collect::<Vec<_>>(),
    )?;

    // Build active non-retained link adjacency so degree-2 intermediate chains merge cleanly.
    let active: Vec<(usize, &Link)> = links
        .iter()
        .enumerate()
        .filter(|(_, e)| e.traffic > 0. && !e.retained)
        .collect();
    let mut node_edges: Vec<Vec<usize>> = vec![vec![]; stations.len()];
    for (idx, (_, e)) in active.iter().enumerate() {
        node_edges[e.a].push(idx);
        node_edges[e.b].push(idx);
    }

    let is_junction = |node: usize| -> bool {
        stations[node].id.is_some()
            || node_edges[node].len() != 2
            || node_edges[node]
                .iter()
                .any(|&ai| !active[ai].1.bridges.is_empty())
    };

    let mut visited = vec![false; active.len()];
    let curve_noise = draw.about(b"way curve").noise(260., 2);

    for start_ai in 0..active.len() {
        if visited[start_ai] {
            continue;
        }
        let (_, first_link) = active[start_ai];
        // Emit bridge-bearing links directly (bridges stay straight and perpendicular across water).
        if !first_link.bridges.is_empty() {
            visited[start_ai] = true;
            emit_single_bridge_link(s, stations, first_link, c, out);
            continue;
        }

        // Only start a chain from a junction when possible; closed loops are handled in a second pass.
        if !is_junction(first_link.a) && !is_junction(first_link.b) {
            continue;
        }
        let start_node = if is_junction(first_link.a) {
            first_link.a
        } else {
            first_link.b
        };
        let (chain_nodes, max_traffic) = trace_chain(
            start_node,
            start_ai,
            &active,
            &node_edges,
            &is_junction,
            &mut visited,
        );
        emit_curved_chain(
            input,
            s,
            body_mask.as_ref(),
            water_union.as_ref(),
            reserves_union.as_ref(),
            stations,
            &chain_nodes,
            max_traffic,
            planned_order,
            c,
            curve_noise,
            out,
        )?;
    }

    // Handle any remaining closed non-bridge loops.
    for start_ai in 0..active.len() {
        if visited[start_ai] {
            continue;
        }
        let (_, first_link) = active[start_ai];
        let (chain_nodes, max_traffic) = trace_chain(
            first_link.a,
            start_ai,
            &active,
            &node_edges,
            &is_junction,
            &mut visited,
        );
        emit_curved_chain(
            input,
            s,
            body_mask.as_ref(),
            water_union.as_ref(),
            reserves_union.as_ref(),
            stations,
            &chain_nodes,
            max_traffic,
            planned_order,
            c,
            curve_noise,
            out,
        )?;
    }
    Ok(())
}

fn trace_chain(
    start_node: usize,
    first_ai: usize,
    active: &[(usize, &Link)],
    node_edges: &[Vec<usize>],
    is_junction: &impl Fn(usize) -> bool,
    visited: &mut [bool],
) -> (Vec<usize>, f64) {
    let mut nodes = vec![start_node];
    let mut cur_ai = first_ai;
    let mut cur_node = start_node;
    let mut max_traffic = 0.0_f64;
    loop {
        visited[cur_ai] = true;
        let e = active[cur_ai].1;
        max_traffic = max_traffic.max(e.traffic);
        let next = if e.a == cur_node { e.b } else { e.a };
        nodes.push(next);
        if is_junction(next) {
            break;
        }
        let Some(&next_ai) = node_edges[next].iter().find(|&&ai| !visited[ai]) else {
            break;
        };
        cur_ai = next_ai;
        cur_node = next;
    }
    (nodes, max_traffic)
}

fn emit_single_bridge_link(
    s: &Settlement,
    stations: &[Station],
    e: &Link,
    c: &LayoutControls,
    out: &mut Vec<CityWork>,
) {
    let a = &stations[e.a];
    let b = &stations[e.b];
    let node = |p: Point| child(s.id, &format!("road station {} {}", p[0], p[1]));
    let (u, v) = (node(a.p), node(b.p));
    let id = Id::v5(u.min(v), &u.max(v).to_bytes());
    let width = 3.5 + e.traffic.sqrt() * (1. + c.hierarchy * 2.5);
    if !out.iter().any(|w| w.id == id) {
        out.push(CityWork {
            id,
            settlement: s.id,
            kind: WorkKind::PrincipalWay,
            geometry: line(&[a.p, b.p]),
            width_m: width,
            related: a.id.into_iter().chain(b.id).collect(),
        });
    }
    for (water_id, geometry) in &e.bridges {
        let bridge = Id::v5(id, &water_id.to_bytes());
        if !out.iter().any(|w| w.id == bridge) {
            out.push(CityWork {
                id: bridge,
                settlement: s.id,
                kind: WorkKind::Bridge,
                geometry: geometry.clone(),
                width_m: width,
                related: vec![id, *water_id],
            });
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Curves a continuous thoroughfare polyline with terrain contour hugging, Noise drift, Chaikin smoothing, and dry-clearance checks"
)]
fn emit_curved_chain(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body_mask: &dyn atlas_map::spatial::AreaMask,
    water_union: Option<&Geometry>,
    reserves_union: Option<&Geometry>,
    stations: &[Station],
    chain_nodes: &[usize],
    traffic: f64,
    planned_order: f64,
    c: &LayoutControls,
    curve_noise: Noise,
    out: &mut Vec<CityWork>,
) -> Result<(), String> {
    if chain_nodes.len() < 2 {
        return Ok(());
    }
    let first_s = &stations[chain_nodes[0]];
    let last_s = &stations[*chain_nodes.last().unwrap()];
    let node_id = |p: Point| child(s.id, &format!("road station {:.1} {:.1}", p[0], p[1]));
    let (u, v) = (node_id(first_s.p), node_id(last_s.p));
    let id = Id::v5(u.min(v), &u.max(v).to_bytes());
    if out.iter().any(|w| w.id == id) {
        return Ok(());
    }

    let raw_pts: Vec<Point> = chain_nodes.iter().map(|&idx| stations[idx].p).collect();
    let clearance = CorridorClearance {
        body_mask,
        water_union,
        reserves_union,
    };
    let shaped = shape_corridor(input, &clearance, &raw_pts, planned_order, curve_noise)?;
    let width = 3.5 + traffic.sqrt() * (1. + c.hierarchy * 2.5);
    let mut related = Vec::new();
    for &idx in chain_nodes {
        if let Some(rid) = stations[idx].id {
            if !related.contains(&rid) {
                related.push(rid);
            }
        }
    }
    out.push(CityWork {
        id,
        settlement: s.id,
        kind: WorkKind::PrincipalWay,
        geometry: line(&shaped),
        width_m: width,
        related,
    });
    Ok(())
}

struct CorridorClearance<'a> {
    body_mask: &'a dyn atlas_map::spatial::AreaMask,
    water_union: Option<&'a Geometry>,
    reserves_union: Option<&'a Geometry>,
}

/// Subdivide, relax intermediate survey kinks proportionally to `planned_order`, curve
/// smoothly across the full corridor with terrain contour deflection + `Noise` scaled by
/// `1 - planned_order`, and apply a clearance-guarded smoothing pass.
fn shape_corridor(
    input: &UrbanInputs<'_>,
    clearance: &CorridorClearance<'_>,
    raw_pts: &[Point],
    planned_order: f64,
    curve_noise: Noise,
) -> Result<Vec<Point>, String> {
    let spine = relax_spine(input.kernel, clearance, raw_pts, planned_order)?;
    let total_len: f64 = spine.windows(2).map(|w| distance(w[0], w[1])).sum();
    let organic = (1.0 - 0.85 * planned_order).clamp(0.08, 1.0);
    let max_amp = (total_len * WAY_CURVE_AMPLITUDE_SHARE * organic).clamp(1.5, 145.);

    let mut sub: Vec<Point> = Vec::new();
    let mut walked = 0.0;
    for seg in spine.windows(2) {
        let span = distance(seg[0], seg[1]);
        displace_segment(
            input,
            clearance,
            (seg[0], seg[1]),
            (walked, total_len, max_amp),
            curve_noise,
            &mut sub,
        )?;
        walked += span;
    }
    smooth_polyline(input.kernel, clearance, &sub)
}

fn relax_spine(
    k: &dyn SpatialKernel,
    clearance: &CorridorClearance<'_>,
    raw_pts: &[Point],
    planned_order: f64,
) -> Result<Vec<Point>, String> {
    let mut spine = raw_pts.to_vec();
    let relax_passes = ((planned_order - 0.25).max(0.) * 5.).round() as usize;
    let relax_weight = (0.18 + 0.24 * planned_order).min(0.42);
    for _ in 0..relax_passes {
        if spine.len() <= 2 {
            break;
        }
        let mut next_spine = spine.clone();
        for i in 1..spine.len() - 1 {
            let p = [
                relax_weight * spine[i - 1][0]
                    + (1. - 2. * relax_weight) * spine[i][0]
                    + relax_weight * spine[i + 1][0],
                relax_weight * spine[i - 1][1]
                    + (1. - 2. * relax_weight) * spine[i][1]
                    + relax_weight * spine[i + 1][1],
            ];
            if point_clear(k, clearance, p)? {
                next_spine[i] = p;
            }
        }
        spine = next_spine;
    }
    Ok(spine)
}

fn displace_segment(
    input: &UrbanInputs<'_>,
    clearance: &CorridorClearance<'_>,
    (a, b): (Point, Point),
    (walked, total_len, max_amp): (f64, f64, f64),
    curve_noise: Noise,
    sub: &mut Vec<Point>,
) -> Result<(), String> {
    let k = input.kernel;
    let span = distance(a, b);
    let steps = (span / 65.).ceil().clamp(2., 16.) as usize;
    let dir = [(b[0] - a[0]) / span.max(1.), (b[1] - a[1]) / span.max(1.)];
    let perp = [-dir[1], dir[0]];
    let ha = (input.height)(a)?;
    let hb = (input.height)(b)?;
    let seg_grade = (hb - ha).abs() / span.max(1.);

    if sub.is_empty() {
        sub.push(a);
    }
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let u = ((walked + span * t) / total_len.max(1.)).clamp(0., 1.);
        let base = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        let envelope = (PI * u).sin();
        if envelope < 1e-4 {
            sub.push(base);
            continue;
        }
        let wave = (curve_noise.signed(base) * 1.85).clamp(-1., 1.);
        let mut offset = wave * max_amp * envelope;
        if seg_grade > WAY_SWITCHBACK_GRADE {
            offset += switchback_offset(input, (base, perp), (span, ha, hb, t))?;
        }
        sub.push(pick_clear_offset(k, clearance, base, perp, offset)?);
    }
    Ok(())
}

fn switchback_offset(
    input: &UrbanInputs<'_>,
    (base, perp): (Point, Point),
    (span, ha, hb, t): (f64, f64, f64, f64),
) -> Result<f64, String> {
    let probe = (span * 0.14).clamp(18., 55.);
    let h_pos = (input.height)([base[0] + perp[0] * probe, base[1] + perp[1] * probe])?;
    let h_neg = (input.height)([base[0] - perp[0] * probe, base[1] - perp[1] * probe])?;
    let target_h = ha + (hb - ha) * t;
    let contour_sign = if (h_pos - target_h).abs() <= (h_neg - target_h).abs() {
        1.0
    } else {
        -1.0
    };
    let switch_amp = (span * 0.16).clamp(18., 75.) * (2. * PI * t).sin();
    Ok(contour_sign * switch_amp * (PI * t).sin())
}

fn pick_clear_offset(
    k: &dyn SpatialKernel,
    clearance: &CorridorClearance<'_>,
    base: Point,
    perp: Point,
    offset: f64,
) -> Result<Point, String> {
    let cand = [base[0] + perp[0] * offset, base[1] + perp[1] * offset];
    if point_clear(k, clearance, cand)? {
        return Ok(cand);
    }
    let half = [
        base[0] + perp[0] * offset * 0.4,
        base[1] + perp[1] * offset * 0.4,
    ];
    if point_clear(k, clearance, half)? {
        Ok(half)
    } else {
        Ok(base)
    }
}

fn smooth_polyline(
    k: &dyn SpatialKernel,
    clearance: &CorridorClearance<'_>,
    sub: &[Point],
) -> Result<Vec<Point>, String> {
    if sub.len() <= 2 {
        return Ok(sub.to_vec());
    }
    let mut smooth = Vec::with_capacity(sub.len());
    smooth.push(sub[0]);
    for i in 1..sub.len() - 1 {
        let prev = sub[i - 1];
        let cur = sub[i];
        let next = sub[i + 1];
        let avg = [
            0.22 * prev[0] + 0.56 * cur[0] + 0.22 * next[0],
            0.22 * prev[1] + 0.56 * cur[1] + 0.22 * next[1],
        ];
        if point_clear(k, clearance, avg)? {
            smooth.push(avg);
        } else {
            smooth.push(cur);
        }
    }
    smooth.push(*sub.last().unwrap());
    Ok(smooth)
}

fn point_clear(
    k: &dyn SpatialKernel,
    clearance: &CorridorClearance<'_>,
    p: Point,
) -> Result<bool, String> {
    let pt = point(p);
    if !clearance.body_mask.covers(&pt)? {
        return Ok(false);
    }
    if let Some(w) = clearance.water_union {
        if k.relation(w, &pt, Predicate::Covers)? {
            return Ok(false);
        }
    }
    if let Some(r) = clearance.reserves_union {
        if k.relation(r, &pt, Predicate::Covers)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn station(
    input: &UrbanInputs<'_>,
    stations: &mut Vec<Station>,
    p: Point,
    attract: f64,
    id: Option<Id>,
) -> Result<(), String> {
    if !stations.iter().any(|s| distance(s.p, p) < 0.01) {
        stations.push(Station {
            p,
            height: (input.height)(p)?,
            attract,
            id,
        });
    }
    Ok(())
}

fn curve_approach_trace_pinned(
    input: &UrbanInputs<'_>,
    sel_mask: &dyn atlas_map::spatial::AreaMask,
    water_union: Option<&Geometry>,
    reserves_union: Option<&Geometry>,
    raw: &[Point],
    pinned_crossings: &[Point],
    noise: Noise,
) -> Result<Vec<Point>, String> {
    if pinned_crossings.is_empty() || raw.len() < 2 {
        return curve_approach_trace(input, sel_mask, water_union, reserves_union, raw, noise);
    }
    let mut cum = Vec::with_capacity(raw.len());
    cum.push(0.0_f64);
    for w in raw.windows(2) {
        cum.push(cum.last().copied().unwrap_or(0.) + distance(w[0], w[1]));
    }
    let total = cum.last().copied().unwrap_or(0.);
    if total < 120. {
        return Ok(raw.to_vec());
    }
    let mut pins: Vec<(f64, Point)> = Vec::new();
    for &cp in pinned_crossings {
        let mut best: Option<(f64, f64)> = None;
        for (i, w) in raw.windows(2).enumerate() {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0. {
                (((cp[0] - w[0][0]) * dx + (cp[1] - w[0][1]) * dy) / len2).clamp(0., 1.)
            } else {
                0.
            };
            let q = [w[0][0] + t * dx, w[0][1] + t * dy];
            let d = distance(cp, q);
            let s = cum[i] + t * len2.sqrt();
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, s));
            }
        }
        if let Some((d, s)) = best {
            if d <= 120. && s > 20. && s < total - 20. {
                pins.push((s, cp));
            }
        }
    }
    if pins.is_empty() {
        return curve_approach_trace(input, sel_mask, water_union, reserves_union, raw, noise);
    }
    // hpc-exempt: tiny list of regional bridges (0..6) along a single city approach trace.
    pins.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut out: Vec<Point> = Vec::new();
    let mut cur_s = 0.0;
    let mut cur_start = raw[0];
    for (pin_s, pin_pt) in pins {
        if pin_s - cur_s < 20. {
            continue;
        }
        let mut span = vec![cur_start];
        for (i, &p) in raw.iter().enumerate() {
            if cum[i] > cur_s + 1. && cum[i] < pin_s - 1. {
                span.push(p);
            }
        }
        span.push(pin_pt);
        let seg = curve_approach_trace(input, sel_mask, water_union, reserves_union, &span, noise)?;
        if out.is_empty() {
            out.extend(seg);
        } else {
            out.extend(seg.into_iter().skip(1));
        }
        cur_s = pin_s;
        cur_start = pin_pt;
    }
    let mut tail = vec![cur_start];
    for (i, &p) in raw.iter().enumerate() {
        if cum[i] > cur_s + 1. && i + 1 < raw.len() {
            tail.push(p);
        }
    }
    tail.push(*raw.last().unwrap());
    let tail_seg =
        curve_approach_trace(input, sel_mask, water_union, reserves_union, &tail, noise)?;
    if out.is_empty() {
        out.extend(tail_seg);
    } else {
        out.extend(tail_seg.into_iter().skip(1));
    }
    Ok(out)
}

/// Resample and gently curve an inherited regional highway trace across countryside and
/// city while pinning exact frame-boundary endpoints and avoiding water/parks/wetlands.
fn curve_approach_trace(
    input: &UrbanInputs<'_>,
    sel_mask: &dyn atlas_map::spatial::AreaMask,
    water_union: Option<&Geometry>,
    reserves_union: Option<&Geometry>,
    raw: &[Point],
    noise: Noise,
) -> Result<Vec<Point>, String> {
    if raw.len() < 2 {
        return Ok(raw.to_vec());
    }
    let total_len: f64 = raw.windows(2).map(|w| distance(w[0], w[1])).sum();
    if total_len < 120. {
        return Ok(raw.to_vec());
    }
    let clearance = CorridorClearance {
        body_mask: sel_mask,
        water_union,
        reserves_union,
    };
    let max_amp = (total_len * 0.065).clamp(24., 230.);
    let mut sub = Vec::new();
    let mut walked = 0.0;
    for seg in raw.windows(2) {
        let a = seg[0];
        let b = seg[1];
        let span = distance(a, b);
        let steps = (span / 105.).ceil().clamp(2., 40.) as usize;
        let dir = [(b[0] - a[0]) / span.max(1.), (b[1] - a[1]) / span.max(1.)];
        let perp = [-dir[1], dir[0]];
        if sub.is_empty() {
            sub.push(a);
        }
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let u = ((walked + span * t) / total_len.max(1.)).clamp(0., 1.);
            let base = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let env = (PI * u).sin();
            if env < 1e-4 {
                sub.push(base);
                continue;
            }
            let wave = (noise.signed(base) * 1.65).clamp(-1., 1.);
            let contour_bias = approach_terrain_bias(input, base, perp)?;
            let offset = (wave * max_amp + contour_bias) * env;
            sub.push(pick_clear_approach(input, &clearance, base, perp, offset)?);
        }
        walked += span;
    }
    let pass1 = smooth_polyline(input.kernel, &clearance, &sub)?;
    smooth_polyline(input.kernel, &clearance, &pass1)
}

fn approach_terrain_bias(input: &UrbanInputs<'_>, base: Point, perp: Point) -> Result<f64, String> {
    let probe = 65.0;
    let p_pos = [base[0] + perp[0] * probe, base[1] + perp[1] * probe];
    let p_neg = [base[0] - perp[0] * probe, base[1] - perp[1] * probe];
    let h0 = (input.height)(base)?;
    let hp = (input.height)(p_pos)?;
    let hn = (input.height)(p_neg)?;
    let gp = (input.ground)(p_pos)?;
    let gn = (input.ground)(p_neg)?;
    let cost_pos = (hp - h0).abs() * 0.6 + gp.wetness * 40. + gp.hazard * 45.;
    let cost_neg = (hn - h0).abs() * 0.6 + gn.wetness * 40. + gn.hazard * 45.;
    Ok(((cost_neg - cost_pos) * 0.6).clamp(-55., 55.))
}

fn pick_clear_approach(
    input: &UrbanInputs<'_>,
    clearance: &CorridorClearance<'_>,
    base: Point,
    perp: Point,
    offset: f64,
) -> Result<Point, String> {
    let k = input.kernel;
    for scale in [1.0, 0.5, 0.2] {
        let cand = [
            base[0] + perp[0] * offset * scale,
            base[1] + perp[1] * offset * scale,
        ];
        if (input.height)(cand)? > 0.0 && point_clear(k, clearance, cand)? {
            return Ok(cand);
        }
    }
    Ok(base)
}

fn shortest(
    start: usize,
    targets: &[usize],
    adj: &[Vec<(usize, usize)>],
    links: &[Link],
    sharing: f64,
) -> Vec<usize> {
    let mut costs = vec![f64::INFINITY; adj.len()];
    let mut previous = vec![None; adj.len()];
    let mut queue = KeyedHeap::new([Direction::Ascending], Direction::Ascending);
    queue.push(start as u32, [0.]);
    costs[start] = 0.;
    while let Some((i, [cost])) = queue.pop() {
        let i = i as usize;
        if cost > costs[i] {
            continue;
        }
        if targets.contains(&i) {
            let mut path = vec![];
            let mut station = i;
            while let Some((last, link)) = previous[station] {
                path.push(link);
                station = last;
            }
            return path;
        }
        for &(j, edge) in &adj[i] {
            let e = &links[edge];
            let factor = if sharing >= 0. {
                1. / (1. + sharing * e.traffic.min(3.))
            } else if e.traffic > 0. || e.retained {
                1. - sharing
            } else {
                1.
            };
            let candidate = cost + e.cost * factor;
            if candidate < costs[j] {
                costs[j] = candidate;
                previous[j] = Some((i, edge));
                queue.push(j as u32, [candidate]);
            }
        }
    }
    vec![]
}

fn unreserved_anchor_weight(d: &Destination) -> Option<f64> {
    if d.kind == DestinationKind::Hotspot {
        Some(0.85)
    } else if d.area_m2 == 0. {
        Some(1.)
    } else {
        None
    }
}

fn append_approach_anchors(
    k: &dyn SpatialKernel,
    body: &Geometry,
    curved: &Geometry,
    id: Id,
    use_weight: f64,
    anchors: &mut Vec<(Point, f64, Id)>,
) -> Result<(), String> {
    let Some(in_curved) = k.clip_trace(curved, body)? else {
        return Ok(());
    };
    for (sub_i, seg_path) in crate::spatial::trace_paths(&in_curved)
        .into_iter()
        .enumerate()
    {
        if seg_path.len() < 2 {
            continue;
        }
        let sub_id = child(id, &format!("in {sub_i}"));
        let mid = seg_path[seg_path.len() / 2];
        for (j, p) in [seg_path[0], mid, *seg_path.last().unwrap()]
            .into_iter()
            .enumerate()
        {
            anchors.push((xy(p), 1. + use_weight, child(sub_id, &format!("pt {j}"))));
        }
    }
    Ok(())
}

fn append_pinned_way_anchors(
    k: &dyn SpatialKernel,
    s: &Settlement,
    c: &LayoutControls,
    anchors: &mut Vec<(Point, f64, Id)>,
) -> Result<(), String> {
    for w in c.works.iter().filter(|w| w.settlement == s.id) {
        match w.kind {
            WorkKind::Gate => anchors.push((xy(k.interior_position(&w.geometry)?), 2., w.id)),
            WorkKind::PrincipalWay | WorkKind::Bridge => {
                for path in crate::spatial::trace_paths(&w.geometry) {
                    anchors.push((xy(path[0]), 2., w.id));
                    anchors.push((xy(*path.last().unwrap()), 2., w.id));
                }
            }
            _ => (),
        }
    }
    Ok(())
}
