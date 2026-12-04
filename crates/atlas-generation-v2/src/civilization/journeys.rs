//! The ways people travel. Every journey a map's society makes goes along the network of
//! places: goods from maker to buyer, rule from a capital to its seats and towns,
//! pilgrims to the holy places of their faith, and country folk to their market town.
//! Each journey's load is laid on every link of the ground its way crosses, so the
//! links many journeys share become the trunk roads and the busiest crossings, and a
//! place's own way to market is a track or a trail. Ways follow the cheapest ground: up
//! valleys, over cols, along navigable rivers, across the sea between harbours and
//! through Veil doors where keepers let travellers pass. Where a road meets a river too
//! deep to wade there is a ford, a ferry or, on a busy road, a bridge, and where it
//! tops a col, a pass.
use super::country::{Country, Mode};
use super::network::Network;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Passage {
    Highway,
    Road,
    Track,
    Trail,
    SeaLane,
    RiverRoute,
    Ferry,
    DoorPassage,
}
impl Passage {
    pub fn ground_width_m(self) -> Option<f64> {
        match self {
            Self::Highway => Some(8.),
            Self::Road => Some(5.),
            Self::Track => Some(3.),
            Self::Trail => Some(1.6),
            _ => None,
        }
    }
    /// Whether the way is walked or driven over the ground.
    pub fn overland(self) -> bool {
        self.ground_width_m().is_some()
    }
    fn kind(self) -> &'static str {
        match self {
            Self::Highway => "highway",
            Self::Road => "road",
            Self::Track => "track",
            Self::Trail => "trail",
            Self::SeaLane => "sea-lane",
            Self::RiverRoute => "river-route",
            Self::Ferry => "ferry",
            Self::DoorPassage => "door-passage",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Crossing {
    pub water: Id,
    pub point: Point,
    pub ferry: bool,
    #[serde(default)]
    pub bridge: bool,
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
/// Why people make a journey.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Purpose {
    Trade,
    Rule,
    Pilgrimage,
    Market,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Journey {
    pub from: Id,
    pub to: Id,
    #[serde(default = "trade")]
    pub purpose: Purpose,
    /// Metres of level road the journey costs.
    #[serde(default)]
    pub cost: f64,
}
fn trade() -> Purpose {
    Purpose::Trade
}
/// Where a road tops a col.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pass {
    pub id: Id,
    pub point: Point,
    pub height_m: f64,
    pub way: Id,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RegionalWays {
    pub segments: Vec<Way>,
    pub journeys: Vec<Journey>,
    #[serde(default)]
    pub passes: Vec<Pass>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WayControls {
    /// More of the network kept as roads rather than tracks and trails, toward one.
    pub density: f64,
    /// How much rule and pilgrimage travel weigh beside trade, toward one.
    pub travel: f64,
    /// How much trade weighs, toward one.
    pub trade: f64,
    pub required: Vec<(Id, Id)>,
    pub protected: Vec<Geometry>,
    pub pins: Vec<Way>,
}
impl Default for WayControls {
    fn default() -> Self {
        Self {
            density: 0.45,
            travel: 0.5,
            trade: 0.7,
            required: vec![],
            protected: vec![],
            pins: vec![],
        }
    }
}
/// One link of the travel graph as the ways use it.
#[derive(Clone, Copy, Debug, Default)]
struct Use {
    load: f64,
    mode: Option<Mode>,
    crossing: bool,
}
impl RegionalWays {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out = Vec::new();
        for w in &self.segments {
            out.push(feature(
                w.id,
                "roads",
                w.mode.kind(),
                w.geometry.clone(),
                json!({"from": w.from, "to": w.to, "use": (w.use_weight * 100.).round() / 100., "crossings": w.crossings, "widthM": w.mode.ground_width_m()}),
            ));
            for (i, crossing) in w.crossings.iter().enumerate() {
                let kind = if crossing.bridge {
                    "bridge"
                } else if crossing.ferry {
                    "ferry-crossing"
                } else {
                    "ford"
                };
                out.push(feature(
                    child(w.id, &format!("crossing {i}")),
                    "roads",
                    kind,
                    point(crossing.point),
                    json!({"water": crossing.water, "segment": w.id}),
                ));
            }
        }
        for p in &self.passes {
            out.push(feature(
                p.id,
                "roads",
                "pass",
                point(p.point),
                json!({"heightM": p.height_m.round(), "segment": p.way}),
            ));
        }
        out
    }
    pub fn generate(
        d: &Domain<'_>,
        c: &Country<'_>,
        up: &Upstream<'_>,
        controls: &WayControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[controls.density, controls.travel, controls.trade])?;
        let settlements = up.get::<Settlements>()?;
        let mut out = Self::default();
        let inherited: BTreeSet<Id> = parent
            .into_iter()
            .flat_map(|p| &p.segments)
            .map(|w| w.id)
            .collect();
        for w in controls
            .pins
            .iter()
            .chain(parent.into_iter().flat_map(|p| &p.segments))
        {
            if out.segments.iter().any(|s| s.id == w.id) {
                continue;
            }
            if let Some(g) = d.capture(&w.geometry)? {
                out.segments.push(Way {
                    geometry: g,
                    ..w.clone()
                });
            }
        }
        let mut t = Travel::new(c, settlements);
        t.trade(up.get()?, controls);
        t.markets();
        t.rule(up.get()?, controls);
        t.pilgrims(controls);
        t.required(controls)?;
        out.journeys = std::mem::take(&mut t.journeys);
        let uses = t.uses(c);
        let fresh = chains(c, &uses, &t.towns(), controls);
        for mut w in fresh {
            if inherited.contains(&w.id) {
                continue;
            }
            w.geometry = match d.capture(&w.geometry)? {
                Some(g) => g,
                None => continue,
            };
            out.passes.extend(passes(c, &w));
            out.segments.push(w);
        }
        Ok(out)
    }
}
/// The journeys a map's society makes, laid as loads on the network's links.
struct Travel<'a> {
    places: Vec<(usize, &'a Settlement)>,
    index: BTreeMap<Id, usize>,
    net: Network,
    load: Vec<f64>,
    journeys: Vec<Journey>,
}
impl<'a> Travel<'a> {
    fn new(c: &Country<'_>, settlements: &'a Settlements) -> Self {
        let places: Vec<(usize, &Settlement)> = settlements
            .centers
            .iter()
            .filter_map(|s| c.station(s.center).filter(|&i| c.land(i)).map(|i| (i, s)))
            .collect();
        let index = places
            .iter()
            .enumerate()
            .map(|(k, p)| (p.1.id, k))
            .collect();
        let net = Network::build(c, places.iter().map(|p| p.0).collect(), &|_| true);
        let load = vec![0.; net.edges.len()];
        Self {
            places,
            index,
            net,
            load,
            journeys: vec![],
        }
    }
    fn census(&self, k: usize) -> f64 {
        self.places[k].1.census.unwrap_or(100) as f64
    }
    fn towns(&self) -> BTreeMap<usize, Id> {
        self.places.iter().map(|(i, s)| (*i, s.id)).collect()
    }
    /// Lay a journey's load on its way, and record it unless it is a market trip.
    fn lay(&mut self, from: usize, to: usize, weight: f64, purpose: Purpose) {
        let trip = self.net.journeys(from, &|_| true);
        if !trip.cost[to].is_finite() {
            return;
        }
        for e in trip.route(&self.net, to) {
            self.load[e] += weight;
        }
        if purpose != Purpose::Market {
            self.journeys.push(Journey {
                from: self.places[from].1.id,
                to: self.places[to].1.id,
                purpose,
                cost: trip.cost[to].round(),
            });
        }
    }
    /// The goods the economy carried on each link.
    fn trade(&mut self, economy: &Economy, controls: &WayControls) {
        let edge_of: BTreeMap<(usize, usize), usize> = self
            .net
            .edges
            .iter()
            .enumerate()
            .map(|(e, x)| ((x.a.min(x.b), x.a.max(x.b)), e))
            .collect();
        for (a, b, t) in &economy.traffic {
            let (Some(&x), Some(&y)) = (self.index.get(a), self.index.get(b)) else {
                continue;
            };
            if let Some(&e) = edge_of.get(&(x.min(y), x.max(y))) {
                self.load[e] += t * controls.trade;
            }
        }
    }
    /// Country folk to their market and on up the order of places.
    fn markets(&mut self) {
        let trips: Vec<(usize, usize)> = self
            .places
            .iter()
            .enumerate()
            .filter_map(|(k, p)| {
                p.1.satellite_of
                    .and_then(|m| self.index.get(&m))
                    .map(|&m| (k, m))
            })
            .collect();
        for (k, m) in trips {
            self.lay(k, m, self.census(k) * 0.05 + 50., Purpose::Market);
        }
    }
    /// Rule: a capital to its seats.
    fn rule(&mut self, realms: &Realms, controls: &WayControls) {
        for r in &realms.polities {
            let Some(&cap) = self.index.get(&r.capital) else {
                continue;
            };
            for s in &r.seats {
                if let Some(&k) = self.index.get(s) {
                    self.lay(
                        cap,
                        k,
                        self.census(k) * 0.08 * controls.travel,
                        Purpose::Rule,
                    );
                }
            }
        }
    }
    /// Pilgrims from the greatest places of a faith to its holy places.
    fn pilgrims(&mut self, controls: &WayControls) {
        let faith_of = |s: &Settlement| s.community.faiths.first().map(|f| f.0);
        let holy: Vec<(usize, Id)> = self
            .places
            .iter()
            .enumerate()
            .filter(|(_, p)| p.1.functions.contains(&SettlementRole::Sanctuary))
            .filter_map(|(k, p)| faith_of(p.1).map(|f| (k, f)))
            .collect();
        for (k, faith) in holy {
            let trip = self.net.journeys(k, &|_| true);
            let mut pilgrims: Vec<(usize, f64)> = (0..self.places.len())
                .filter(|&m| {
                    m != k && faith_of(self.places[m].1) == Some(faith) && trip.cost[m] < 700_000.
                })
                .map(|m| (m, self.census(m)))
                .collect();
            pilgrims.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (m, people) in pilgrims.into_iter().take(6) {
                self.lay(m, k, people * 0.02 * controls.travel, Purpose::Pilgrimage);
            }
        }
    }
    fn required(&mut self, controls: &WayControls) -> Result<(), String> {
        for (a, b) in &controls.required {
            let (Some(&x), Some(&y)) = (self.index.get(a), self.index.get(b)) else {
                return Err("A required route needs two settlements on this map".into());
            };
            self.lay(x, y, 1e6, Purpose::Trade);
        }
        Ok(())
    }
    /// Each journey's load on the links of the ground its way crosses.
    fn uses(&self, c: &Country<'_>) -> BTreeMap<(usize, usize), Use> {
        let mut uses: BTreeMap<(usize, usize), Use> = BTreeMap::new();
        for (edge, &load) in self
            .net
            .edges
            .iter()
            .zip(&self.load)
            .filter(|(_, l)| **l > 0.)
        {
            for w in edge.path.windows(2) {
                let l = c
                    .link_between(w[0], w[1])
                    .or_else(|| c.link_between(w[1], w[0]));
                let entry = uses.entry((w[0].min(w[1]), w[0].max(w[1]))).or_default();
                entry.load += load;
                if let Some(l) = l {
                    entry.mode = Some(l.mode);
                    entry.crossing |= l.crossing;
                }
            }
        }
        uses
    }
}
/// The used links strung into ways: each way runs between junctions, places and
/// changes of class, and takes its class from how much it carries beside the rest.
fn chains(
    c: &Country<'_>,
    uses: &BTreeMap<(usize, usize), Use>,
    towns: &BTreeMap<usize, Id>,
    controls: &WayControls,
) -> Vec<Way> {
    let classes = Classes::of(uses, controls);
    let mut around: BTreeMap<usize, Vec<(usize, Passage)>> = BTreeMap::new();
    for (&(a, b), u) in uses {
        let k = classes.class(u);
        around.entry(a).or_default().push((b, k));
        around.entry(b).or_default().push((a, k));
    }
    let strings = Strings {
        towns,
        around: &around,
    };
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut out = vec![];
    for (&(a, b), u) in uses {
        if !seen.insert((a, b)) {
            continue;
        }
        let k = classes.class(u);
        let line = strings.string(a, b, k, &mut seen);
        let load = line
            .windows(2)
            .filter_map(|w| uses.get(&(w[0].min(w[1]), w[0].max(w[1]))))
            .map(|u| u.load)
            .fold(0., f64::max);
        let use_weight = (load / classes.road.max(1.)).ln_1p() * 2.;
        for piece in unwrapped(c, &line, c.spacing()) {
            out.push(way(c, uses, towns, &piece, k, use_weight));
        }
    }
    out
}
/// The classes of overland way by how much they carry beside the rest: the busiest
/// links are highways, then roads, tracks and trails.
struct Classes {
    highway: f64,
    road: f64,
    track: f64,
}
impl Classes {
    fn of(uses: &BTreeMap<(usize, usize), Use>, controls: &WayControls) -> Self {
        let mut loads: Vec<f64> = uses
            .values()
            .filter(|u| u.mode == Some(Mode::Land))
            .map(|u| u.load)
            .collect();
        loads.sort_by(|a, b| b.total_cmp(a));
        let at = |share: f64| {
            loads
                .get(((loads.len() as f64) * share) as usize)
                .copied()
                .unwrap_or(0.)
        };
        let roads = 0.12 + 0.3 * controls.density;
        Self {
            highway: at(roads * 0.2),
            road: at(roads),
            track: at((roads * 2.4).min(0.9)),
        }
    }
    fn class(&self, u: &Use) -> Passage {
        match u.mode {
            Some(Mode::Sea) => Passage::SeaLane,
            Some(Mode::River) => Passage::RiverRoute,
            Some(Mode::Door) => Passage::DoorPassage,
            _ if u.load >= self.highway => Passage::Highway,
            _ if u.load >= self.road => Passage::Road,
            _ if u.load >= self.track => Passage::Track,
            _ => Passage::Trail,
        }
    }
}
/// The used links of each class about each station, for stringing them into ways.
struct Strings<'a> {
    towns: &'a BTreeMap<usize, Id>,
    around: &'a BTreeMap<usize, Vec<(usize, Passage)>>,
}
impl Strings<'_> {
    /// Whether a way of class `k` ends at station `i`: at a place, a junction or a
    /// change of class.
    fn ends(&self, i: usize, k: Passage) -> bool {
        self.towns.contains_key(&i)
            || self
                .around
                .get(&i)
                .is_none_or(|v| v.len() != 2 || v.iter().any(|x| x.1 != k))
    }
    /// The way through link `a`–`b`, walked on from each end while it runs on through
    /// plain stations.
    fn string(
        &self,
        a: usize,
        b: usize,
        k: Passage,
        seen: &mut BTreeSet<(usize, usize)>,
    ) -> Vec<usize> {
        let mut line = std::collections::VecDeque::from([a, b]);
        for forward in [true, false] {
            loop {
                let (end, before) = if forward {
                    (line[line.len() - 1], line[line.len() - 2])
                } else {
                    (line[0], line[1])
                };
                let next = (!self.ends(end, k))
                    .then(|| {
                        self.around
                            .get(&end)
                            .and_then(|v| v.iter().find(|x| x.0 != before))
                    })
                    .flatten()
                    .map(|x| x.0)
                    .filter(|&next| seen.insert((end.min(next), end.max(next))));
                match (next, forward) {
                    (Some(n), true) => line.push_back(n),
                    (Some(n), false) => line.push_front(n),
                    (None, _) => break,
                }
            }
        }
        line.into()
    }
}
/// A way over the stations `piece` of class `k`, its corners cut, with its crossings.
fn way(
    c: &Country<'_>,
    uses: &BTreeMap<(usize, usize), Use>,
    towns: &BTreeMap<usize, Id>,
    piece: &[usize],
    k: Passage,
    use_weight: f64,
) -> Way {
    let pts: Vec<Point> = piece.iter().map(|&i| c.point(i)).collect();
    let smooth = if k.overland() || k == Passage::RiverRoute {
        chaikin(&pts, 2)
    } else {
        pts
    };
    let (first, last) = (piece[0], piece[piece.len() - 1]);
    // A short crossing from one shore to another is a ferry; open water a lane.
    let ferry = k == Passage::SeaLane && piece.len() <= 4 && c.land(first) && c.land(last);
    Way {
        id: c.s.d.lineage.own(
            "way",
            &format!("{}:{}:{:?}", first.min(last), first.max(last), k),
        ),
        from: towns.get(&first).copied().unwrap_or(Id::NIL),
        to: towns.get(&last).copied().unwrap_or(Id::NIL),
        geometry: line_of(&smooth),
        mode: if ferry { Passage::Ferry } else { k },
        use_weight,
        crossings: crossings_on(c, uses, piece, k),
    }
}
/// A run of stations split where it jumps across the seam of a wrapping world.
fn unwrapped(c: &Country<'_>, line: &[usize], spacing: f64) -> Vec<Vec<usize>> {
    let mut out = vec![vec![line[0]]];
    for w in line.windows(2) {
        if dist(c.point(w[0]), c.point(w[1])) > 3. * spacing {
            out.push(vec![]);
        }
        if let Some(last) = out.last_mut() {
            last.push(w[1]);
        }
    }
    out.retain(|p| p.len() >= 2);
    out
}
fn crossings_on(
    c: &Country<'_>,
    uses: &BTreeMap<(usize, usize), Use>,
    line: &[usize],
    k: Passage,
) -> Vec<Crossing> {
    if !k.overland() {
        return vec![];
    }
    let mut out = vec![];
    for w in line.windows(2) {
        let crossing = uses
            .get(&(w[0].min(w[1]), w[0].max(w[1])))
            .is_some_and(|u| u.crossing);
        if !crossing {
            continue;
        }
        let i = if c.discharge[w[1]] > c.discharge[w[0]] {
            w[1]
        } else {
            w[0]
        };
        let q = f64::from(c.discharge[i]);
        let Some(water) = c.river[i] else { continue };
        let busy = matches!(k, Passage::Highway | Passage::Road);
        out.push(Crossing {
            water,
            point: c.point(i),
            ferry: q > 250. && !(busy && q < 900.),
            bridge: busy && q < 900.,
        });
    }
    out
}
/// The cols a road tops: its highest stations, well above the stations either side.
fn passes(c: &Country<'_>, w: &Way) -> Vec<Pass> {
    if !matches!(w.mode, Passage::Highway | Passage::Road | Passage::Track) {
        return vec![];
    }
    let pts: Vec<Point> = crate::spatial::trace_paths(&w.geometry)
        .into_iter()
        .flatten()
        .map(xy)
        .collect();
    let stations: Vec<usize> = pts.iter().filter_map(|p| c.station(*p)).collect();
    let mut out = vec![];
    for k in 1..stations.len().saturating_sub(1) {
        let h = c.height(stations[k]);
        if h > 900. && h > c.height(stations[k - 1]) + 60. && h > c.height(stations[k + 1]) + 60. {
            let p = c.point(stations[k]);
            out.push(Pass {
                id: child(w.id, &format!("pass {k}")),
                point: p,
                height_m: h,
                way: w.id,
            });
        }
    }
    out
}
/// A line cut corner by corner, so a way over the stations' grid bends instead of
/// stepping.
fn chaikin(pts: &[Point], rounds: usize) -> Vec<Point> {
    let mut line = pts.to_vec();
    for _ in 0..rounds {
        if line.len() < 3 {
            break;
        }
        let mut next = vec![line[0]];
        for w in line.windows(2) {
            next.push([
                0.75 * w[0][0] + 0.25 * w[1][0],
                0.75 * w[0][1] + 0.25 * w[1][1],
            ]);
            next.push([
                0.25 * w[0][0] + 0.75 * w[1][0],
                0.25 * w[0][1] + 0.75 * w[1][1],
            ]);
        }
        next.push(line[line.len() - 1]);
        line = next;
    }
    line
}
fn line_of(pts: &[Point]) -> Geometry {
    line(pts)
}
