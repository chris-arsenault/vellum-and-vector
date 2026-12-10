use super::*;
use atlas_hpc::{Direction, KeyedHeap};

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

#[allow(clippy::too_many_arguments)]
pub(super) fn connect(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    ds: &[&DistrictProgram],
    destinations: &[&Destination],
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
    assign_traffic(&stations, terminals, &adj, &mut links, c, draw)?;
    publish_links(s, &stations, links, c, out);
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
    fn approaches(&self, out: &mut Vec<CityWork>) -> Result<Vec<(Point, f64, Id)>, String> {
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
        for w in input.ways.segments.iter().filter(|w| w.mode.overland()) {
            let Some(inside) = k.clip_trace(&w.geometry, body)? else {
                continue;
            };
            for (i, path) in crate::spatial::trace_paths(&inside).into_iter().enumerate() {
                let id = child(w.id, &format!("approach {} {i}", s.id));
                let g = Geometry::LineString {
                    coordinates: path.clone(),
                };
                // Retain the accepted alignment and segment identity as its source.
                if !out.iter().any(|x| x.id == id) {
                    out.push(CityWork {
                        id,
                        settlement: s.id,
                        kind: WorkKind::PrincipalWay,
                        geometry: g,
                        width_m: 5. + w.use_weight.min(8.),
                        related: vec![w.id],
                    });
                }
                for (j, p) in [path[0], *path.last().unwrap()].into_iter().enumerate() {
                    anchors.push((xy(p), 1. + w.use_weight, child(id, &format!("end {j}"))));
                }
            }
        }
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
            ds,
            c,
            water,
        } = *self;
        let k = input.kernel;
        let mut anchors = self.approaches(out)?;
        let reserves: Vec<_> = out
            .iter()
            .filter(|w| {
                w.settlement == s.id && matches!(w.kind, WorkKind::Park | WorkKind::Reservation)
            })
            .collect();
        for d in destinations {
            if let Some(w) = reserves.iter().find(|w| w.id == d.id) {
                anchors.push((d.center, 1.2, w.id));
            } else if let Some(weight) = unreserved_anchor_weight(d) {
                anchors.push((d.center, weight, d.id));
            }
        }
        let origin = ds
            .iter()
            .max_by(|a, b| {
                (a.demand.access + a.demand.civic).total_cmp(&(b.demand.access + b.demand.civic))
            })
            .unwrap()
            .center;
        let mut stations = Vec::new();
        for (mut p, attract, id) in anchors {
            for reserve in &reserves {
                if k.relation(&reserve.geometry, &point(p), Predicate::Covers)? {
                    let boundary = k
                        .boundary(&reserve.geometry)?
                        .ok_or("A principal reservation needs an edge")?;
                    p = xy(k.nearest_points(&boundary, &point(origin))?[0]);
                }
            }
            station(input, &mut stations, p, attract, Some(id))?;
        }
        let terminals = stations.len();
        if terminals < 2 {
            return Ok((stations, terminals));
        }
        let grain = c
            .road_grain_m
            .max((k.area(body)? / terminals as f64).sqrt() * 0.16);
        let count = (k.area(body)? / grain.powi(2)).ceil().max(16.) as usize;
        let excluded: Vec<_> = water
            .iter()
            .map(|(_, v)| v.clone())
            .chain(reserves.iter().map(|w| w.geometry.clone()))
            .collect();
        let excluded = union(k, &excluded)?;
        let dry = if let Some(e) = &excluded {
            k.overlay(body, e, Overlay::Difference)?
        } else {
            Some(body.clone())
        };
        if let Some(dry) = dry {
            for p in survey(input, &dry, count, draw)? {
                station(input, &mut stations, p, 0., None)?;
            }
        }
        Ok((stations, terminals))
    }
    fn links(
        &self,
        stations: &[Station],
        out: &[CityWork],
    ) -> Result<(Vec<Link>, Adjacency), String> {
        let Self {
            input,
            s,
            body,
            water,
            ..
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
        // Use accepted roads as journeys in the survey, including approaches whose
        // established crossing is a ford. Their geometry and crossing type are fixed.
        for road in out.iter().filter(|w| {
            w.settlement == s.id && matches!(w.kind, WorkKind::PrincipalWay | WorkKind::Bridge)
        }) {
            for path in crate::spatial::trace_paths(&road.geometry) {
                let find = |p: Position| stations.iter().position(|s| distance(s.p, xy(p)) < 0.01);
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
                    cost: length * 0.32,
                    traffic: 0.,
                    retained: true,
                    bridges: vec![],
                });
                adj[a].push((b, edge));
                adj[b].push((a, edge));
            }
        }
        let mask = k.prepare_area(body)?;
        let reservations = union(
            k,
            &out.iter()
                .filter(|w| {
                    w.settlement == s.id && matches!(w.kind, WorkKind::Park | WorkKind::Reservation)
                })
                .map(|w| w.geometry.clone())
                .collect::<Vec<_>>(),
        )?;
        let water_index = k.index(&water.iter().map(|(_, g)| g.clone()).collect::<Vec<_>>())?;
        for [a, b] in pairs {
            let u = &stations[a];
            let v = &stations[b];
            let g = line(&[u.p, v.p]);
            if !mask.covers(&g)? {
                continue;
            }
            if crosses_reservation(k, reservations.as_ref(), &g)? {
                continue;
            }
            if let Some(link) = self.price_link([a, b], stations, &g, water_index.as_ref())? {
                let ix = links.len();
                links.push(link);
                adj[a].push((b, ix));
                adj[b].push((a, ix));
            }
        }
        Ok((links, adj))
    }
    fn price_link(
        &self,
        [a, b]: [usize; 2],
        stations: &[Station],
        g: &Geometry,
        water_index: &dyn atlas_map::spatial::SpatialIndex,
    ) -> Result<Option<Link>, String> {
        let Self {
            input,
            ds,
            water,
            c,
            ..
        } = *self;
        let k = input.kernel;
        let (u, v) = (&stations[a], &stations[b]);
        let span = distance(u.p, v.p);
        let mid = [(u.p[0] + v.p[0]) * 0.5, (u.p[1] + v.p[1]) * 0.5];
        let h = (input.height)(mid)?;
        let grade = ((h - u.height).abs() + (h - v.height).abs()) / span.max(0.01);
        let mut bridges = Vec::new();
        let mut crossing_cost = 0.;
        for w in water_index.query(k.bounds(g)?)? {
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
        let near = ds
            .iter()
            .min_by(|l, r| distance(l.center, mid).total_cmp(&distance(r.center, mid)))
            .unwrap();
        let cost = span * (1. + 18. * grade + 50. * grade.powi(2))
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
fn assign_traffic(
    stations: &[Station],
    terminals: usize,
    adj: &Adjacency,
    links: &mut [Link],
    c: &LayoutControls,
    draw: Chance,
) -> Result<(), String> {
    let mut order: Vec<_> = (0..terminals).collect();
    order.sort_by(|a, b| stations[*b].attract.total_cmp(&stations[*a].attract));
    let mut reached = vec![order[0]];
    for &target in &order[1..] {
        let access = stations[target].attract;
        let route = shortest(target, &reached, adj, links);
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
            // Islands and isolated enclaves may have their own principal system.
            reached.push(target);
        }
    }
    for (j, &a) in order.iter().enumerate().skip(2) {
        if draw.unit([j as f64, 3.]) >= c.road_density {
            continue;
        }
        let b = order[..j]
            .iter()
            .copied()
            .max_by(|&u, &v| {
                distance(stations[a].p, stations[u].p)
                    .total_cmp(&distance(stations[a].p, stations[v].p))
            })
            .unwrap();
        for i in shortest(a, &[b], adj, links) {
            links[i].traffic += stations[a].attract * 0.6;
        }
    }
    Ok(())
}
fn publish_links(
    s: &Settlement,
    stations: &[Station],
    links: Vec<Link>,
    c: &LayoutControls,
    out: &mut Vec<CityWork>,
) {
    for e in links.into_iter().filter(|e| e.traffic > 0. && !e.retained) {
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
        for (water, geometry) in e.bridges {
            let bridge = Id::v5(id, &water.to_bytes());
            if !out.iter().any(|w| w.id == bridge) {
                out.push(CityWork {
                    id: bridge,
                    settlement: s.id,
                    kind: WorkKind::Bridge,
                    geometry,
                    width_m: width,
                    related: vec![id, water],
                });
            }
        }
    }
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
fn shortest(
    start: usize,
    targets: &[usize],
    adj: &[Vec<(usize, usize)>],
    links: &[Link],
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
            let candidate = cost + e.cost / (1. + 0.55 * e.traffic.min(2.));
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
