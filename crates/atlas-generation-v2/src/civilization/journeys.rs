use super::*;
use atlas_hpc::{Direction, KeyedHeap, UnionFind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Passage {
    Road,
    Trail,
    SeaLane,
    Ferry,
}
impl Passage {
    pub fn ground_width_m(self) -> Option<f64> {
        match self {
            Self::Road => Some(5.),
            Self::Trail => Some(1.6),
            Self::SeaLane | Self::Ferry => None,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Crossing {
    pub water: Id,
    pub point: Point,
    pub ferry: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Way {
    pub id: Id,
    pub from: Id,
    pub to: Id,
    pub geometry: Geometry,
    pub mode: Passage,
    pub use_weight: f64,
    pub crossings: Vec<Crossing>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Journey {
    pub from: Id,
    pub to: Id,
    pub segments: Vec<Id>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RegionalWays {
    pub segments: Vec<Way>,
    pub journeys: Vec<Journey>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WayControls {
    pub density: f64,
    pub terrain_adaptation: f64,
    pub trade: f64,
    pub required: Vec<(Id, Id)>,
    pub protected: Vec<Geometry>,
    pub pins: Vec<Way>,
}
impl Default for WayControls {
    fn default() -> Self {
        Self {
            density: 0.4,
            terrain_adaptation: 0.65,
            trade: 0.7,
            required: vec![],
            protected: vec![],
            pins: vec![],
        }
    }
}
struct Station {
    id: Id,
    p: Point,
    height: f64,
    water: bool,
}
struct Link {
    a: usize,
    b: usize,
    cost: f64,
    way: Way,
}
impl RegionalWays {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out = Vec::new();
        for w in &self.segments {
            out.push(feature(
                w.id,
                "routes",
                match w.mode {
                    Passage::Road => "road",
                    Passage::Trail => "trail",
                    Passage::SeaLane => "sea-lane",
                    Passage::Ferry => "ferry",
                },
                w.geometry.clone(),
                json!({"from":w.from,"to":w.to,"use":w.use_weight,"crossings":w.crossings,"widthM":w.mode.ground_width_m()}),
            ));
            for (i, crossing) in w.crossings.iter().enumerate() {
                out.push(feature(
                    child(w.id, &format!("crossing {i}")),
                    "routes",
                    if crossing.ferry {
                        "ferry-crossing"
                    } else {
                        "ford"
                    },
                    point(crossing.point),
                    json!({"water":crossing.water,"segment":w.id}),
                ));
            }
        }
        out
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "The process takes its three distinct upstream products and the common candidate inputs"
    )]
    pub fn generate(
        d: &Domain<'_>,
        s: &Settlements,
        e: &Economy,
        r: &Realms,
        seed: u64,
        c: &WayControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[c.density, c.terrain_adaptation, c.trade])?;
        let mut result = Self::default();
        let mut seen = BTreeSet::new();
        let linked = capture_ways(d, c, parent, &mut seen, &mut result)?;
        let centers = &s.centers;
        check_destinations(centers, c)?;
        if centers.len() < 2 {
            return Ok(result);
        }
        let draw = Chance::for_seed(seed, "regional travel stations");
        let (edges, links) = passages(d, centers, c, draw)?;
        let (demand, rank) = journey_demand(centers, e, r, c);

        let mut graph = UnionFind::new(centers.len());
        for i in 0..centers.len() {
            graph.make(i);
        }
        let mut use_weight = vec![0.; links.len()];
        for index in ordered(&rank, Direction::Ascending)? {
            let (a, b, required, exchange) = demand[index];
            let key = (centers[a].id, centers[b].id);
            if linked.contains(&key) {
                graph.union(a, b);
                continue;
            }
            if !required
                && graph.find(a) == graph.find(b)
                && (exchange <= 0. || draw.unit([a as f64, b as f64]) > c.density)
            {
                continue;
            }
            let route = shortest(a, b, &edges, &links, &use_weight);
            if route.is_empty() {
                if required {
                    return Err("The required centres have no passable route".into());
                }
                continue;
            }
            graph.union(a, b);
            for &link in &route {
                use_weight[link] += 1. + exchange;
            }
            result.journeys.push(Journey {
                from: key.0,
                to: key.1,
                segments: route.iter().map(|i| links[*i].way.id).collect(),
            });
        }
        for (link, weight) in links.into_iter().zip(use_weight) {
            if weight > 0. && seen.insert(link.way.id) {
                let mode = if weight < 1.5 && link.way.mode == Passage::Road {
                    Passage::Trail
                } else {
                    link.way.mode
                };
                result.segments.push(Way {
                    use_weight: weight,
                    mode,
                    ..link.way
                });
            }
        }
        Ok(result)
    }
}
fn link(
    d: &Domain<'_>,
    nodes: &[Station],
    a: usize,
    b: usize,
    c: &WayControls,
) -> Result<Option<Link>, String> {
    let (from, to) = (&nodes[a], &nodes[b]);
    let geometry = line(&[from.p, to.p]);
    let distance = dist(from.p, to.p);
    if distance <= 0.
        || !d
            .kernel
            .relation(&d.outline, &geometry, Predicate::Covers)?
    {
        return Ok(None);
    }
    for g in &c.protected {
        if d.kernel.relation(g, &geometry, Predicate::Intersects)? {
            return Ok(None);
        }
    }
    let mid = midpoint(from.p, to.p);
    let coastal = from.water != to.water;
    let dry = d
        .land
        .as_ref()
        .map_or(Ok(false), |land| land.covers(&geometry))?;
    let mode = if dry {
        Passage::Road
    } else if from.water && to.water {
        if d.contains(mid)? {
            return Ok(None);
        }
        Passage::SeaLane
    } else if coastal {
        let land = if from.water { to.p } else { from.p };
        if (d.shore)(land)?.abs() > distance * 0.25 {
            return Ok(None);
        }
        Passage::Ferry
    } else {
        return Ok(None);
    };
    let mut crossings = Vec::new();
    if dry {
        for i in d.water.query(d.kernel.bounds(&geometry)?)? {
            let r = &d.inputs.rivers[i];
            let Some(g) = d
                .kernel
                .overlay(&r.geometry, &geometry, Overlay::Intersection)?
            else {
                continue;
            };
            crossings.push(Crossing {
                water: r.id,
                point: xy(d.kernel.interior_position(&g)?),
                ferry: r.discharge > 45.,
            });
        }
    }
    let cost = match mode {
        Passage::SeaLane => distance * 0.84,
        Passage::Ferry => distance * 3.,
        _ => {
            let rise =
                ((d.height)(mid)? - from.height).abs() + ((d.height)(mid)? - to.height).abs();
            distance
                + rise * (2. + 55. * c.terrain_adaptation)
                + crossings
                    .iter()
                    .map(|x| {
                        if x.ferry {
                            distance * 0.4
                        } else {
                            distance * 0.1
                        }
                    })
                    .sum::<f64>()
        }
    };
    let (one, two) = if from.id < to.id {
        (from.id, to.id)
    } else {
        (to.id, from.id)
    };
    Ok(Some(Link {
        a,
        b,
        cost,
        way: Way {
            id: Id::v5(child(one, "way"), &two.to_bytes()),
            from: from.id,
            to: to.id,
            geometry,
            mode,
            use_weight: 0.,
            crossings,
        },
    }))
}
fn shortest(
    start: usize,
    end: usize,
    edges: &[Vec<(usize, usize)>],
    links: &[Link],
    traffic: &[f64],
) -> Vec<usize> {
    let mut cost = vec![f64::INFINITY; edges.len()];
    let mut previous = vec![usize::MAX; edges.len()];
    let mut queue = KeyedHeap::new([Direction::Ascending], Direction::Ascending);
    queue.push(start as u32, [0.]);
    cost[start] = 0.;
    while let Some((i, [total])) = queue.pop() {
        let i = i as usize;
        if total != cost[i] {
            continue;
        }
        if i == end {
            break;
        }
        for &(j, idx) in &edges[i] {
            let value = total + links[idx].cost * if traffic[idx] > 0. { 0.72 } else { 1. };
            if value < cost[j] {
                cost[j] = value;
                previous[j] = idx;
                queue.push(j as u32, [value]);
            }
        }
    }
    if !cost[end].is_finite() {
        return vec![];
    }
    let mut path = Vec::new();
    let mut i = end;
    while i != start {
        let idx = previous[i];
        path.push(idx);
        let l = &links[idx];
        i = if i == l.a { l.b } else { l.a };
    }
    path.reverse();
    path
}
fn capture_ways(
    d: &Domain<'_>,
    c: &WayControls,
    parent: Option<&RegionalWays>,
    seen: &mut BTreeSet<Id>,
    result: &mut RegionalWays,
) -> Result<BTreeSet<(Id, Id)>, String> {
    for way in c
        .pins
        .iter()
        .chain(parent.into_iter().flat_map(|p| &p.segments))
    {
        if !seen.insert(way.id) {
            continue;
        }
        if let Some(g) = d.capture(&way.geometry)? {
            if crate::spatial::trace_paths(&g).is_empty() {
                continue;
            }
            result.segments.push(Way {
                geometry: g,
                crossings: way
                    .crossings
                    .iter()
                    .filter(|x| crate::spatial::contains(d.frame, x.point))
                    .cloned()
                    .collect(),
                ..way.clone()
            });
        }
    }
    let mut linked = BTreeSet::new();
    for j in parent.into_iter().flat_map(|p| &p.journeys) {
        if j.segments
            .iter()
            .any(|id| result.segments.iter().any(|s| s.id == *id))
        {
            result.journeys.push(j.clone());
            linked.insert((j.from, j.to));
            linked.insert((j.to, j.from));
        }
    }
    Ok(linked)
}
type Adjacency = Vec<Vec<(usize, usize)>>;
fn passages(
    d: &Domain<'_>,
    centers: &[Settlement],
    c: &WayControls,
    draw: Chance,
) -> Result<(Adjacency, Vec<Link>), String> {
    let mut nodes = Vec::new();
    for site in centers {
        nodes.push(Station {
            id: site.id,
            p: site.center,
            height: (d.height)(site.center)?,
            water: false,
        });
    }
    let side = (centers.len() as f64).sqrt().ceil() as usize + 4;
    for y in 0..side {
        for x in 0..side {
            let key = [x as f64, y as f64];
            let p = at(
                d.frame,
                (key[0] + draw.unit(key)) / side as f64,
                (key[1] + draw.nth(1).unit(key)) / side as f64,
            );
            if !d
                .kernel
                .relation(&d.outline, &point(p), Predicate::Covers)?
            {
                continue;
            }
            nodes.push(Station {
                id: d.id("travel station", y * side + x),
                p,
                height: (d.height)(p)?,
                water: !d.contains(p)?,
            });
        }
    }
    let positions = nodes.iter().map(|n| Position::XY(n.p)).collect::<Vec<_>>();
    let mut links = Vec::new();
    let mut edges = vec![Vec::new(); nodes.len()];
    for [a, b] in d.kernel.delaunay_edges(&positions)? {
        if let Some(link) = link(d, &nodes, a, b, c)? {
            let index = links.len();
            edges[a].push((b, index));
            edges[b].push((a, index));
            links.push(link);
        }
    }
    Ok((edges, links))
}
type Demand = (usize, usize, bool, f64);
fn journey_demand(
    centers: &[Settlement],
    e: &Economy,
    r: &Realms,
    c: &WayControls,
) -> (Vec<Demand>, Vec<f64>) {
    let mut demand = Vec::new();
    let mut rank = Vec::new();
    for i in 0..centers.len() {
        for j in i + 1..centers.len() {
            let (a, b) = (&centers[i], &centers[j]);
            let exchange = e
                .exchanges
                .iter()
                .filter(|t| (t.from == a.id && t.to == b.id) || (t.to == a.id && t.from == b.id))
                .map(|t| t.demand)
                .sum::<f64>();
            let same_realm = r
                .polities
                .iter()
                .any(|r| r.controlled.contains(&a.id) && r.controlled.contains(&b.id));
            let required = c.required.contains(&(a.id, b.id)) || c.required.contains(&(b.id, a.id));
            rank.push(if required {
                0.
            } else {
                dist(a.center, b.center) / (1. + c.trade * exchange + 0.3 * f64::from(same_realm))
            });
            demand.push((i, j, required, exchange));
        }
    }
    (demand, rank)
}
fn check_destinations(centers: &[Settlement], c: &WayControls) -> Result<(), String> {
    for (a, b) in &c.required {
        if a == b || !centers.iter().any(|s| s.id == *a) || !centers.iter().any(|s| s.id == *b) {
            return Err("A required route needs two distinct existing centres".into());
        }
    }
    Ok(())
}
