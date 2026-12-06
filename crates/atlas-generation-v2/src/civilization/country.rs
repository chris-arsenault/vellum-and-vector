//! The country as people use it. Civilization surveys its ground on stations of its own
//! and reads at each what ecology's places hold there — its soil, regime and woods: each
//! station knows what its ground offers each way of living (fields, herds, fish,
//! foraging, fungal beds), which crafts reach it, the river that runs through it, and
//! the resources and hazards on it. One travel graph joins the stations, each link
//! costing what crossing it costs a traveller, in metres of level road: rivers carry
//! boats far cheaper than carts, the sea cheaper still once a cargo is aboard, and
//! slopes, marsh, deep forest and ice slow walkers. Every civilization owner measures
//! nearness in this cost, never in straight lines.
use super::*;
use crate::{
    chance::SpreadMesh,
    crafts::{Craft, LandscapeKind, Magic},
    ecology::{
        Atmosphere, Biomes, Cover, Habitat, Landscape, NaturalRegions, ResourceKind, Resources,
        Soil, Soils, Stations, Water,
    },
    hydrology::{IceGeography, WaterNetwork},
};
use atlas_hpc::{BitSet, Direction, MultiKeyHeap};

/// What one metre costs by each way of travelling, against a metre of level road.
/// Boats downstream, after ORBIS: a cart road costs about ten times a downstream river
/// and five times an upstream one per load carried.
const RIVER_DOWN: f64 = 0.1;
const RIVER_UP: f64 = 0.2;
/// A lake crossed by boat.
const LAKE: f64 = 0.15;
/// The sea, once aboard: a twentieth of a road per load carried.
const SEA: f64 = 0.05;
/// Loading a cargo onto a ship or off it, in metres of road.
const HARBOUR_TRANSFER_M: f64 = 40_000.;
/// Loading a boat at a river or lake landing.
const LANDING_TRANSFER_M: f64 = 10_000.;
/// Passing a Veil door, the keepers' rites and the crossing's disorientation, in metres
/// of road.
const DOOR_PASSAGE_M: f64 = 60_000.;
/// Rivers below this flow are waded or bridged, not sailed.
const NAVIGABLE_M3_S: f64 = 120.;
/// Rivers above this flow need a ferry or a bridge to cross on foot.
const CROSSING_M3_S: f64 = 15.;
/// How steeply a walker slows on a grade: Tobler's hiking function.
const TOBLER: f64 = 3.5;

/// The ways people get their living from the land.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Living {
    Cultivation,
    Herding,
    Fishing,
    Foraging,
    Fungal,
}
impl Living {
    pub const ALL: [Self; 5] = [
        Self::Cultivation,
        Self::Herding,
        Self::Fishing,
        Self::Foraging,
        Self::Fungal,
    ];
    /// People a square kilometre of the best ground for this way of living feeds, in the
    /// atlas's exaggerated realism.
    pub fn density_km2(self) -> f64 {
        match self {
            Self::Cultivation => 70.,
            Self::Herding => 8.,
            Self::Fishing => 15.,
            Self::Foraging => 1.,
            Self::Fungal => 45.,
        }
    }
    fn slot(self) -> usize {
        self as usize
    }
}
/// How a link of the travel graph is crossed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Land,
    River,
    Sea,
    Door,
}
#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub to: u32,
    pub cost: f32,
    pub mode: Mode,
    /// Whether a walker crosses a river too large to wade to take it.
    pub crossing: bool,
}
/// The crafts in the order the country keeps their strengths.
pub const CRAFTS: [Craft; 7] = [
    Craft::Fire,
    Craft::Aurora,
    Craft::Pressure,
    Craft::Salt,
    Craft::Greenwood,
    Craft::Veil,
    Craft::Hallowed,
];
pub fn craft_slot(c: Craft) -> usize {
    CRAFTS.iter().position(|&k| k == c).unwrap_or(0)
}
/// A resource on the country: the station it lies at and what it is.
#[derive(Clone, Debug)]
pub struct Deposit {
    pub id: Id,
    pub station: usize,
    pub kind: ResourceKind,
    pub commodity: Option<crate::ecology::Commodity>,
    pub value: f64,
}
/// A paired Veil door: the stations of its two ends.
#[derive(Clone, Copy, Debug)]
pub struct DoorPair {
    pub ends: [usize; 2],
    pub ids: [Id; 2],
}
/// What the country is built from.
pub struct CountryInputs<'a> {
    /// The country's own survey of the ground: where each station stands, how it drains.
    pub land: std::sync::Arc<Landscape>,
    pub natural: &'a NaturalRegions,
    pub soils: &'a Soils,
    pub biomes: &'a Biomes,
    pub cover: &'a Cover,
    pub water: &'a WaterNetwork,
    pub ice: Option<&'a IceGeography>,
    pub resources: &'a Resources,
    pub magic: &'a Magic<'a>,
    pub climate: &'a dyn Fn(Point) -> Result<Atmosphere, String>,
}
pub struct Country<'a> {
    pub(crate) s: Stations<'a>,
    pub air: Vec<Atmosphere>,
    /// The soil at each station, as ecology holds it there.
    pub soil: Vec<Option<Soil>>,
    pub habitat: Vec<Option<Habitat>>,
    pub woodland: Vec<f32>,
    /// Each craft's strength at each station, in the order of `CRAFTS`.
    pub craft: Vec<[f32; 7]>,
    /// The strongest landscape of each craft at a station, where one lies there.
    pub landscape: Vec<[Option<LandscapeKind>; 7]>,
    /// Flow of the river through a station, cubic metres a second.
    pub discharge: Vec<f32>,
    /// The river reach through a station, where one runs.
    pub river: Vec<Option<Id>>,
    pub ice: BitSet,
    pub deposits: Vec<Deposit>,
    deposit_index: BTreeMap<usize, Vec<usize>>,
    pub doors: Vec<DoorPair>,
    /// What each station's ground supports for each way of living, nought to one.
    pub capacity: Vec<[f32; 5]>,
    links: Vec<Vec<Link>>,
}
impl SpreadMesh for Country<'_> {
    fn cell_count(&self) -> usize {
        self.links.len()
    }
    fn slots(&self, cell: usize) -> usize {
        self.links[cell].len()
    }
    fn edge(&self, cell: usize, slot: usize) -> Option<(usize, f64)> {
        self.links[cell]
            .get(slot)
            .map(|l| (l.to as usize, f64::from(l.cost)))
    }
}
/// The travel cost from a set of sources to every station, which source reached each
/// first, and the station each was reached from.
pub struct Reach {
    pub cost: Vec<f64>,
    pub origin: Vec<u32>,
    pub previous: Vec<u32>,
}
impl Reach {
    pub fn holder(&self, i: usize) -> Option<usize> {
        let o = self.origin[i];
        (o != u32::MAX).then_some(o as usize)
    }
    /// The stations from the source that reached `i` to `i`.
    pub fn path(&self, i: usize) -> Vec<usize> {
        let mut out = vec![i];
        let mut at = i;
        while self.previous[at] != u32::MAX {
            at = self.previous[at] as usize;
            out.push(at);
        }
        out.reverse();
        out
    }
}
impl<'a> Country<'a> {
    pub fn survey(
        k: &'a dyn SpatialKernel,
        lineage: Lineage,
        outline: Geometry,
        i: &CountryInputs<'_>,
    ) -> Result<Self, String> {
        let land = i.land.clone();
        let s = Stations::over(k, land.clone(), lineage, outline)?;
        let air = s.air(i.climate)?;
        let n = land.len();
        // What ecology holds at each station: the soil of the place holding it at its
        // height, the place's regime, and the woods standing there.
        let (soils, biomes, cover) = (
            i.soils.query(k, i.natural)?,
            i.biomes.query(k, i.natural)?,
            i.cover.query(k)?,
        );
        let mut soil = vec![None; n];
        let mut habitat = vec![None; n];
        let mut woodland = vec![0f32; n];
        for j in (0..n).filter(|&j| land.land(j)) {
            let p = s.point(j);
            soil[j] = soils.at_height(p, f64::from(land.height[j]))?;
            habitat[j] = biomes.at(p)?;
            woodland[j] = cover.at(p)?.map_or(0., |v| v.woodland as f32);
        }
        let mut c = Self {
            habitat,
            woodland,
            craft: vec![[0.; 7]; n],
            landscape: vec![[None; 7]; n],
            discharge: vec![0.; n],
            river: vec![None; n],
            ice: BitSet::new(n),
            deposits: vec![],
            deposit_index: BTreeMap::new(),
            doors: vec![],
            capacity: vec![[0.; 5]; n],
            links: vec![],
            s,
            air,
            soil,
        };
        c.lay_crafts(i.magic)?;
        c.lay_water(i.water, i.ice)?;
        c.lay_deposits(i.resources)?;
        c.capacity = (0..n).map(|j| c.supports(j)).collect();
        c.links = (0..n).map(|j| c.links_from(j)).collect();
        c.join_doors();
        Ok(c)
    }
    /// Refresh woodland, carrying capacity and travel links after `WorkingLand` clears
    /// cover, keeping the rest of the country survey intact.
    pub fn reapply_cover(&mut self, k: &dyn SpatialKernel, cover: &Cover) -> Result<(), String> {
        let query = cover.query(k)?;
        let n = self.len();
        for j in (0..n).filter(|&j| self.s.land.land(j)) {
            let p = self.s.point(j);
            self.woodland[j] = query.at(p)?.map_or(0., |v| v.woodland as f32);
        }
        self.capacity = (0..n).map(|j| self.supports(j)).collect();
        self.links = (0..n).map(|j| self.links_from(j)).collect();
        self.join_doors();
        Ok(())
    }
    fn lay_crafts(&mut self, magic: &Magic<'_>) -> Result<(), String> {
        for l in magic.landscapes() {
            let slot = craft_slot(l.craft());
            let strength = l.strength.clamp(0., 1.) as f32;
            for j in self.s.covered(&l.geometry)? {
                if strength > self.craft[j][slot] {
                    self.craft[j][slot] = strength;
                    self.landscape[j][slot] = Some(l.kind);
                }
            }
        }
        for (_, product) in magic.crafts() {
            for t in &product.tears {
                let Some(partner) = t
                    .partner
                    .and_then(|p| product.tears.iter().find(|u| u.id == p))
                else {
                    continue;
                };
                if t.id > partner.id {
                    continue;
                }
                if let (Some(a), Some(b)) = (
                    self.s.land.station(t.point),
                    self.s.land.station(partner.point),
                ) {
                    self.doors.push(DoorPair {
                        ends: [a, b],
                        ids: [t.id, partner.id],
                    });
                }
            }
        }
        Ok(())
    }
    fn lay_water(
        &mut self,
        water: &WaterNetwork,
        ice: Option<&IceGeography>,
    ) -> Result<(), String> {
        for r in water.reaches.iter().filter(|r| r.perennial) {
            for j in self.s.along(&r.geometry) {
                if r.runoff_m3_s as f32 > self.discharge[j] {
                    self.discharge[j] = r.runoff_m3_s as f32;
                    self.river[j] = Some(r.id);
                }
            }
        }
        for f in ice.into_iter().flat_map(|i| &i.records) {
            if matches!(f.kind.as_str(), "glacier" | "ice-cap" | "snowfield") {
                for j in self.s.covered(&f.geometry)? {
                    self.ice.add(j);
                }
            }
        }
        Ok(())
    }
    fn lay_deposits(&mut self, resources: &Resources) -> Result<(), String> {
        for site in &resources.sites {
            let at = match &site.geometry {
                Geometry::Point { coordinates } => self.s.land.station(xy(*coordinates)),
                g => self.s.covered(g)?.first().copied(),
            };
            let Some(station) = at else { continue };
            self.deposit_index
                .entry(station)
                .or_default()
                .push(self.deposits.len());
            self.deposits.push(Deposit {
                id: site.id,
                station,
                kind: site.kind,
                commodity: site.commodity,
                value: if site.kind.hazard() {
                    site.severity
                } else {
                    site.grade * site.access
                },
            });
        }
        Ok(())
    }
    pub fn len(&self) -> usize {
        self.links.len()
    }
    pub fn is_empty(&self) -> bool {
        self.links.is_empty()
    }
    pub fn land(&self, i: usize) -> bool {
        self.s.land.land(i)
    }
    pub fn sea(&self, i: usize) -> bool {
        self.s.land.active[i] && self.s.land.water[i] == Water::Sea
    }
    pub fn point(&self, i: usize) -> Point {
        self.s.point(i)
    }
    pub fn station(&self, p: Point) -> Option<usize> {
        self.s.land.station(p)
    }
    pub fn spacing(&self) -> f64 {
        self.s.land.spacing()
    }
    /// Square kilometres a station stands for.
    pub fn area_km2(&self) -> f64 {
        self.s.m.area() * 1e-6
    }
    pub fn links(&self, i: usize) -> &[Link] {
        &self.links[i]
    }
    pub fn height(&self, i: usize) -> f64 {
        f64::from(self.s.land.height[i])
    }
    pub fn coast_m(&self, i: usize) -> f64 {
        f64::from(self.s.land.coast[i])
    }
    pub fn strength(&self, i: usize, c: Craft) -> f64 {
        f64::from(self.craft[i][craft_slot(c)])
    }
    pub fn supports_living(&self, i: usize, l: Living) -> f64 {
        f64::from(self.capacity[i][l.slot()])
    }
    /// Whether a station lies on the shore: land within reach of the sea.
    pub fn shore(&self, i: usize) -> bool {
        self.land(i) && self.coast_m(i) < 1.5 * self.spacing()
    }
    /// What the ground of station `i` supports for each way of living.
    fn supports(&self, i: usize) -> [f32; 5] {
        if !self.land(i) || self.ice.has(i) {
            return [0.; 5];
        }
        let mut out = [0f32; 5];
        for l in Living::ALL {
            out[l.slot()] = self.living(i, l).clamp(0., 1.) as f32;
        }
        out
    }
    fn living(&self, i: usize, l: Living) -> f64 {
        let air = &self.air[i];
        let season = smooth(0.12, 0.55, air.growing_season());
        let moist = air.moisture();
        let veil = self.strength(i, Craft::Veil);
        let salt = self.strength(i, Craft::Salt);
        let shifting = 1. - 0.7 * veil;
        match l {
            Living::Cultivation => self.cultivation(i, season, moist) * (1. - salt) * shifting,
            Living::Herding => {
                pasture(self.habitat[i])
                    * smooth(0.08, 0.45, moist)
                    * smooth(0.04, 0.25, air.growing_season())
                    * shifting
            }
            Living::Fishing => self.fishery(i),
            Living::Foraging => {
                (0.25 + 0.6 * f64::from(self.woodland[i]) + 0.15 * smooth(0.5, 1.5, moist))
                    * season.max(0.2)
                    * shifting
            }
            Living::Fungal => match self.habitat[i] {
                Some(Habitat::FungalForest | Habitat::FungalMire) => 0.9 * shifting,
                _ => 0.,
            },
        }
    }
    fn cultivation(&self, i: usize, season: f64, moist: f64) -> f64 {
        let Some(soil) = self.soil[i] else {
            return 0.;
        };
        let land = &self.s.land;
        let watered = land.floodplain[i]
            || (f64::from(land.to_water[i]) < 2. * self.spacing()
                && f64::from(land.relief[i]) < 30.);
        let rain = smooth(0.3, 0.85, moist);
        let water =
            rain.max(if watered { 0.85 } else { 0. }) * (1. - 0.6 * smooth(1.8, 3.5, moist));
        let slope = (-f64::from(land.slope[i]) / 0.15).exp();
        let greenwood = 1. + 0.5 * self.strength(i, Craft::Greenwood);
        soil.fertility.max(0.).powf(0.7) * season * water * slope * (1. - soil.salinity) * greenwood
    }
    fn fishery(&self, i: usize) -> f64 {
        let spacing = self.spacing();
        let coast = smooth(1.2 * spacing, 0.2 * spacing, self.coast_m(i));
        let river = smooth(CROSSING_M3_S, 400., f64::from(self.discharge[i]));
        let lake = self
            .s
            .links(i)
            .iter()
            .any(|&(j, _)| self.s.land.water[j] == Water::Lake);
        let pressure = match self.landscape[i][craft_slot(Craft::Pressure)] {
            Some(LandscapeKind::FogCoast | LandscapeKind::ShelteredWake) => 0.5,
            Some(LandscapeKind::CrushShore) => -0.6,
            _ => 0.,
        };
        (coast.max(0.6 * river).max(if lake { 0.5 } else { 0. }) * (1. + pressure)).max(0.)
    }
    /// What crossing from `i` to each neighbour costs, by the cheapest way open there.
    fn links_from(&self, i: usize) -> Vec<Link> {
        let land = &self.s.land;
        if !land.active[i] {
            return vec![];
        }
        let mut out = vec![];
        for &(j, d) in self.s.links(i) {
            if let Some(link) = self.link(i, j, d) {
                out.push(link);
            }
        }
        out
    }
    fn link(&self, i: usize, j: usize, d: f64) -> Option<Link> {
        let land = &self.s.land;
        let (wi, wj) = (land.water[i], land.water[j]);
        let to = j as u32;
        let make = |cost: f64, mode: Mode, crossing: bool| Link {
            to,
            cost: cost as f32,
            mode,
            crossing,
        };
        let on_land = |w: Water| matches!(w, Water::Land | Water::Channel);
        let watery = |w: Water| matches!(w, Water::Lake | Water::SaltLake);
        Some(match (wi, wj) {
            (Water::Sea, Water::Sea) => make(d * SEA * self.sea_risk(j), Mode::Sea, false),
            (Water::Sea, w) | (w, Water::Sea) if on_land(w) => {
                make(d * SEA + HARBOUR_TRANSFER_M, Mode::Sea, false)
            }
            (a, b) if watery(a) && watery(b) => make(d * LAKE, Mode::River, false),
            (a, b) if watery(a) || watery(b) => {
                make(d * LAKE + LANDING_TRANSFER_M, Mode::River, false)
            }
            (Water::Channel, Water::Channel)
                if self.discharge[i].min(self.discharge[j]) as f64 >= NAVIGABLE_M3_S =>
            {
                let downstream = land.height[j] <= land.height[i];
                let boat = d * if downstream { RIVER_DOWN } else { RIVER_UP };
                let walk = self.walk(i, j, d);
                if boat < walk.cost as f64 {
                    make(boat, Mode::River, false)
                } else {
                    walk
                }
            }
            (a, b) if on_land(a) && on_land(b) => self.walk(i, j, d),
            _ => return None,
        })
    }
    /// A walker's or a cart's cost from `i` to `j`: slowed by the grade, by marsh, deep
    /// forest, desert and ice, by the Veil's shifting ground, and by a river too large
    /// to wade at `j`.
    fn walk(&self, i: usize, j: usize, d: f64) -> Link {
        let land = &self.s.land;
        let grade = (f64::from(land.height[j]) - f64::from(land.height[i])).abs() / d.max(1.);
        let ground = self.going(i).max(self.going(j));
        let q = f64::from(self.discharge[j]);
        let crossing = q >= CROSSING_M3_S && f64::from(self.discharge[i]) < CROSSING_M3_S;
        let ford = if crossing {
            self.spacing() * (0.4 + q.sqrt() / 12.).min(6.)
        } else {
            0.
        };
        Link {
            to: j as u32,
            cost: (d * (TOBLER * grade).exp() * ground + ford) as f32,
            mode: Mode::Land,
            crossing,
        }
    }
    /// How much a station's ground slows travel on foot or by cart.
    fn going(&self, i: usize) -> f64 {
        if self.ice.has(i) {
            return 5.;
        }
        let ground = match self.habitat[i] {
            Some(
                Habitat::Swamp
                | Habitat::Marsh
                | Habitat::Fen
                | Habitat::Bog
                | Habitat::SaltMarsh
                | Habitat::WendingFen
                | Habitat::FungalMire,
            ) => 2.5,
            Some(Habitat::RainForest | Habitat::Deepwood | Habitat::FungalForest) => 1.8,
            Some(
                Habitat::SeasonalForest
                | Habitat::NeedleleafForest
                | Habitat::MossForest
                | Habitat::RimeForest,
            ) => 1.3,
            Some(Habitat::Desert | Habitat::GlassFlat | Habitat::SaltPan) => 1.4,
            Some(Habitat::Alpine | Habitat::Tundra | Habitat::GlowLichenBarrens) => 1.3,
            _ => 1.,
        };
        ground * (1. + 1.5 * self.strength(i, Craft::Veil))
    }
    /// How much the sea at a station adds to sailing it: Pressure's crush, open water far
    /// from any shore.
    fn sea_risk(&self, i: usize) -> f64 {
        let crush = match self.landscape[i][craft_slot(Craft::Pressure)] {
            Some(LandscapeKind::CrushShore | LandscapeKind::StormTrack) => {
                3. * self.strength(i, Craft::Pressure)
            }
            _ => 0.,
        };
        let open = smooth(150_000., 600_000., -self.coast_m(i)) * 0.4;
        1. + crush + open
    }
    fn join_doors(&mut self) {
        for d in self.doors.clone() {
            let [a, b] = d.ends;
            for (from, to) in [(a, b), (b, a)] {
                self.links[from].push(Link {
                    to: to as u32,
                    cost: DOOR_PASSAGE_M as f32,
                    mode: Mode::Door,
                    crossing: false,
                });
            }
        }
    }
    /// Travel cost from `sources`, each setting out with its own head start, out to
    /// `limit`. `open` says whether a link may be used.
    pub fn reach(
        &self,
        sources: &[(usize, f64)],
        limit: f64,
        open: &dyn Fn(&Link) -> bool,
    ) -> Reach {
        let n = self.len();
        let mut cost = vec![f64::INFINITY; n];
        let mut origin = vec![u32::MAX; n];
        let mut previous = vec![u32::MAX; n];
        let mut heap = MultiKeyHeap::new([Direction::Ascending], Direction::Ascending);
        for (k, &(s, start)) in sources.iter().enumerate() {
            if start < cost[s] {
                cost[s] = start;
                origin[s] = k as u32;
                previous[s] = u32::MAX;
                heap.push(s as u32, [start]);
            }
        }
        let mut done = BitSet::new(n);
        while let Some((q, [at])) = heap.pop() {
            let i = q as usize;
            if !done.add(i) || at > limit {
                continue;
            }
            for l in &self.links[i] {
                let j = l.to as usize;
                if done.has(j) || !open(l) {
                    continue;
                }
                let then = at + f64::from(l.cost);
                if then < cost[j] {
                    cost[j] = then;
                    origin[j] = origin[i];
                    previous[j] = i as u32;
                    heap.push(l.to, [then]);
                }
            }
        }
        Reach {
            cost,
            origin,
            previous,
        }
    }
    /// The stations within `limit` of travel from `source`, each with its cost, found
    /// without touching the rest of the map: for questions asked of many places.
    pub fn around(
        &self,
        source: usize,
        limit: f64,
        open: &dyn Fn(&Link) -> bool,
        scratch: &mut Scratch,
    ) -> Vec<(usize, f64)> {
        scratch.ready(self.len());
        let mut heap = MultiKeyHeap::new([Direction::Ascending], Direction::Ascending);
        scratch.set(source, 0.);
        heap.push(source as u32, [0.]);
        let mut out = vec![];
        while let Some((q, [at])) = heap.pop() {
            let i = q as usize;
            if at > scratch.cost[i] || at > limit {
                continue;
            }
            out.push((i, at));
            for l in &self.links[i] {
                let j = l.to as usize;
                if !open(l) {
                    continue;
                }
                let then = at + f64::from(l.cost);
                if then < scratch.cost[j] && then <= limit {
                    scratch.set(j, then);
                    heap.push(l.to, [then]);
                }
            }
        }
        scratch.clear();
        out
    }
    /// The resources lying at station `i`.
    pub fn deposits_at(&self, i: usize) -> impl Iterator<Item = &Deposit> {
        self.deposit_index
            .get(&i)
            .into_iter()
            .flatten()
            .map(|&k| &self.deposits[k])
    }
    /// The link from `i` to `j`, if they are joined.
    pub fn link_between(&self, i: usize, j: usize) -> Option<&Link> {
        self.links[i].iter().find(|l| l.to as usize == j)
    }
    /// The outline of a group of stations.
    pub fn outline(&self, cells: &[usize]) -> Result<Option<Geometry>, String> {
        let set: BTreeSet<usize> = cells.iter().copied().collect();
        self.s
            .outline(cells, &|i| if set.contains(&i) { 1. } else { -1. })
    }
}
#[cfg(test)]
impl<'a> Country<'a> {
    /// A country on `land` for a test to shape: mild, watered air everywhere, no
    /// crafts, rivers or resources; set what the test needs, then `relink`.
    pub(crate) fn laid(k: &'a dyn SpatialKernel, land: &'a Landscape) -> Result<Self, String> {
        let outline = atlas_map::regions::rectangle(land.grid.bounds);
        let s = Stations::over(
            k,
            std::sync::Arc::new(land.clone()),
            Lineage::of_world(42),
            outline,
        )?;
        let n = land.len();
        let mut c = Self {
            air: vec![
                Atmosphere {
                    mean_c: 12.,
                    seasonal_range_c: 14.,
                    annual_mm: 800.,
                    demand_mm: 700.,
                    seasonal_contrast: 0.2,
                    ..Default::default()
                };
                n
            ],
            habitat: vec![Some(Habitat::Grassland); n],
            woodland: vec![0.1; n],
            craft: vec![[0.; 7]; n],
            landscape: vec![[None; 7]; n],
            discharge: vec![0.; n],
            river: vec![None; n],
            ice: BitSet::new(n),
            deposits: vec![],
            deposit_index: BTreeMap::new(),
            doors: vec![],
            capacity: vec![[0.; 5]; n],
            links: vec![],
            s,
            soil: vec![None; n],
        };
        c.relink();
        Ok(c)
    }
    /// Lay the travel graph again over what a test changed.
    pub(crate) fn relink(&mut self) {
        self.links = (0..self.len().max(self.s.land.len()))
            .map(|j| self.links_from(j))
            .collect();
        self.join_doors();
    }
}
/// Working costs for many small searches over one country: only the stations a search
/// touched are reset after it.
#[derive(Default)]
pub struct Scratch {
    cost: Vec<f64>,
    touched: Vec<usize>,
}
impl Scratch {
    fn ready(&mut self, n: usize) {
        if self.cost.len() != n {
            self.cost = vec![f64::INFINITY; n];
            self.touched.clear();
        }
    }
    fn set(&mut self, i: usize, v: f64) {
        if self.cost[i].is_infinite() {
            self.touched.push(i);
        }
        self.cost[i] = v;
    }
    fn clear(&mut self) {
        for &i in &self.touched {
            self.cost[i] = f64::INFINITY;
        }
        self.touched.clear();
    }
}
/// Nought below `low`, one above `high`, smooth between; a falling step where
/// `low > high`.
pub fn smooth(low: f64, high: f64, x: f64) -> f64 {
    let t = ((x - low) / (high - low)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
/// How well a regime grazes herds.
fn pasture(h: Option<Habitat>) -> f64 {
    match h {
        Some(Habitat::Grassland | Habitat::ThawMeadow) => 1.,
        Some(Habitat::Scrub | Habitat::WellMeadow) => 0.8,
        Some(Habitat::CoastalHeath | Habitat::FogHeath) => 0.7,
        Some(Habitat::Alpine | Habitat::Woodland) => 0.6,
        Some(Habitat::Tundra) => 0.55,
        Some(Habitat::Marsh | Habitat::SeasonalForest) => 0.35,
        Some(Habitat::NeedleleafForest | Habitat::SaltMarsh | Habitat::BarrowHeath) => 0.3,
        Some(Habitat::Desert) => 0.15,
        Some(_) => 0.1,
        None => 0.,
    }
}
