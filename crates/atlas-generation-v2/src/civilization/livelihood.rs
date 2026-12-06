//! What places make, need and trade. Each place's country grows staples beyond its
//! folk's needs or falls short; its ground holds stone, timber, fuel, salt and ore; its
//! people's crafts turn their media into goods only they can make; its size makes
//! wares and draws luxuries. Goods go from where they are made to where they are wanted
//! in proportion to both and falling away with the cost of the journey, each kind of
//! good its own distance: bread travels a few days by road but far by sea, luxuries
//! cross the world. Each journey follows the network's links, so a place on many
//! journeys prospers by the trade passing through it, and the links carry the traffic
//! the routes are built for. Pressure's charges cannot pass a Veil door.
use super::country::{Country, Living, Mode};
use super::network::{Edge, Network};
use super::peoples::Cultures;
use super::*;
use crate::{
    crafts::Craft,
    ecology::{Commodity, Habitat, ResourceKind},
};

/// The broad trade a place lives by, as its local maps read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Trade {
    Grain,
    Livestock,
    Timber,
    Ore,
    Fish,
    Hunting,
    Peat,
    Water,
    Transport,
    Craft,
    Service,
}
/// A kind of good, in a compact set chosen for what places and routes do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Good {
    Grain,
    Livestock,
    Fish,
    Fruit,
    Caps,
    Timber,
    Stone,
    Fuel,
    Salt,
    Metal,
    Gems,
    Cloth,
    Tools,
    Furs,
    Dyes,
    Wine,
    /// Banked Fire cores.
    Cores,
    /// Aurora's crystals.
    Crystals,
    /// Raked brine for oaths and the preserving of the dead.
    Brine,
    /// Greenwood's healing water and sap.
    Sap,
    /// Pressure's charges, carried by divers.
    Charges,
}
impl Good {
    pub const ALL: [Self; 21] = [
        Self::Grain,
        Self::Livestock,
        Self::Fish,
        Self::Fruit,
        Self::Caps,
        Self::Timber,
        Self::Stone,
        Self::Fuel,
        Self::Salt,
        Self::Metal,
        Self::Gems,
        Self::Cloth,
        Self::Tools,
        Self::Furs,
        Self::Dyes,
        Self::Wine,
        Self::Cores,
        Self::Crystals,
        Self::Brine,
        Self::Sap,
        Self::Charges,
    ];
    /// Metres of journey cost over which demand for the good falls by a factor of e.
    fn reach_m(self) -> f64 {
        match self {
            Self::Grain | Self::Livestock | Self::Fish | Self::Fruit | Self::Caps => 180_000.,
            Self::Timber | Self::Stone | Self::Fuel => 90_000.,
            Self::Salt | Self::Metal | Self::Cloth | Self::Tools => 450_000.,
            _ => 1_400_000.,
        }
    }
    /// What a load is worth beside a load of grain.
    fn value(self) -> f64 {
        match self {
            Self::Grain | Self::Fish | Self::Caps => 1.,
            Self::Livestock | Self::Fruit => 1.5,
            Self::Timber | Self::Stone | Self::Fuel => 0.6,
            Self::Salt => 2.,
            Self::Metal | Self::Cloth | Self::Tools => 4.,
            Self::Furs | Self::Dyes | Self::Wine => 8.,
            Self::Gems => 20.,
            _ => 12.,
        }
    }
    pub fn sector(self) -> Trade {
        match self {
            Self::Grain | Self::Fruit | Self::Caps => Trade::Grain,
            Self::Livestock => Trade::Livestock,
            Self::Fish => Trade::Fish,
            Self::Timber => Trade::Timber,
            Self::Stone | Self::Metal | Self::Gems | Self::Salt => Trade::Ore,
            Self::Fuel => Trade::Peat,
            Self::Furs => Trade::Hunting,
            Self::Sap => Trade::Water,
            _ => Trade::Craft,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Livelihood {
    pub settlement: Id,
    pub center: Point,
    /// The trade it lives by most.
    pub trade: Trade,
    pub secondary: Trade,
    pub prosperity: f64,
    /// The crafts practised there, and what each works on.
    pub practices: Vec<(OpportunityKind, Id)>,
    /// What it sends out and brings in, most first.
    #[serde(default)]
    pub exports: Vec<Good>,
    #[serde(default)]
    pub imports: Vec<Good>,
    /// The goods worth passing through it on others' journeys.
    #[serde(default)]
    pub transit: f64,
}
/// Goods going from one place to another.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exchange {
    pub id: Id,
    pub from: Id,
    pub to: Id,
    pub cargo: Good,
    /// Loads a year, in people's worth of grain.
    pub volume: f64,
    pub mode: Mode,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Economy {
    pub livelihoods: Vec<Livelihood>,
    pub exchanges: Vec<Exchange>,
    /// The worth of goods each link between neighbouring places carries.
    #[serde(default)]
    pub traffic: Vec<(Id, Id, f64)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EconomyControls {
    /// How sharply places specialise in what they make best, toward one.
    pub specialization: f64,
    /// How far goods travel, toward one.
    pub exchange_reach: f64,
    pub prosperity: f64,
    pub inequality: f64,
    /// How much the crafts' goods matter beside ordinary ones, toward one.
    pub magical_craft: f64,
    pub roles: BTreeMap<Id, Trade>,
    pub partners: Vec<(Id, Id)>,
}
impl Default for EconomyControls {
    fn default() -> Self {
        Self {
            specialization: 0.6,
            exchange_reach: 0.5,
            prosperity: 0.5,
            inequality: 0.45,
            magical_craft: 0.6,
            roles: Default::default(),
            partners: vec![],
        }
    }
}
/// The least share of a place's want of a good one source must meet to be its supplier.
const LEAST_SHARE: f64 = 0.12;
type Ledger = Vec<[f64; 21]>;
impl Economy {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.livelihoods
            .iter()
            .map(|s| {
                let partners = |out: bool| -> Vec<Value> {
                    let mut list: Vec<&Exchange> = self
                        .exchanges
                        .iter()
                        .filter(|e| if out { e.from == s.settlement } else { e.to == s.settlement })
                        .collect();
                    list.sort_by(|a, b| b.volume.total_cmp(&a.volume));
                    list.iter()
                        .take(5)
                        .map(|e| json!({"place": if out { e.to } else { e.from }, "good": e.cargo, "by": e.mode}))
                        .collect()
                };
                feature(child(s.settlement, "livelihood"), "economy", "specialization", point(s.center), json!({
                    "describes": s.settlement,
                    "facts": {
                        "trade": s.trade, "prosperity": (s.prosperity * 100.).round() / 100.,
                        "exports": s.exports, "imports": s.imports,
                        "suppliers": partners(false), "buyers": partners(true),
                    },
                }))
            })
            .collect()
    }
    pub fn livelihood(&self, settlement: Id) -> Option<&Livelihood> {
        self.livelihoods.iter().find(|l| l.settlement == settlement)
    }
    pub fn generate(
        c: &Country<'_>,
        up: &Upstream<'_>,
        seed: u64,
        controls: &EconomyControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.specialization,
            controls.exchange_reach,
            controls.prosperity,
            controls.inequality,
            controls.magical_craft,
        ])?;
        let settlements = up.get::<Settlements>()?;
        let mut m = Market::new(c, settlements, up.get()?, up.get()?, controls);
        for good in Good::ALL {
            m.trade(good, controls);
        }
        m.required(controls)?;
        // Trade a parent map carried to places beyond this one goes on.
        let here: BTreeSet<Id> = m.places.iter().map(|p| p.1.id).collect();
        for e in parent.into_iter().flat_map(|p| &p.exchanges) {
            if here.contains(&e.from) != here.contains(&e.to) {
                m.exchanges.push(e.clone());
            }
        }
        let draw = Chance::for_seed(seed, "regional specialization");
        let livelihoods = (0..m.places.len())
            .map(|k| livelihood(c, &m, k, controls, draw, parent))
            .collect();
        Ok(Self {
            livelihoods,
            traffic: m
                .net
                .edges
                .iter()
                .zip(&m.traffic)
                .filter(|(_, t)| **t > 0.)
                .map(|(e, t)| (m.places[e.a].1.id, m.places[e.b].1.id, t.round()))
                .collect(),
            exchanges: m.exchanges,
        })
    }
}
/// The goods of a map's places: what each makes and wants, the network they travel,
/// and what has gone where.
struct Market<'a> {
    places: Vec<(usize, &'a Settlement)>,
    net: Network,
    supply: Ledger,
    demand: Ledger,
    traffic: Vec<f64>,
    /// The worth of others' goods passing through each place.
    through: Vec<f64>,
    sent: Ledger,
    brought: Ledger,
    exchanges: Vec<Exchange>,
}
impl<'a> Market<'a> {
    fn new(
        c: &Country<'_>,
        settlements: &'a Settlements,
        land: &WorkingLand,
        cultures: &Cultures,
        controls: &EconomyControls,
    ) -> Self {
        let places: Vec<(usize, &Settlement)> = settlements
            .centers
            .iter()
            .filter_map(|s| c.station(s.center).filter(|&i| c.land(i)).map(|i| (i, s)))
            .collect();
        let net = Network::build(c, places.iter().map(|p| p.0).collect(), &|_| true);
        let (supply, demand) = ledgers(c, &places, settlements, land, cultures, controls);
        let n = places.len();
        Self {
            traffic: vec![0.; net.edges.len()],
            through: vec![0.; n],
            sent: vec![[0.; 21]; n],
            brought: vec![[0.; 21]; n],
            exchanges: vec![],
            places,
            net,
            supply,
            demand,
        }
    }
    /// Every buyer of `good` takes it from the few makers that offer most once the
    /// journey's cost is counted. Pressure's charges cannot pass a door.
    fn trade(&mut self, good: Good, controls: &EconomyControls) {
        let g = good as usize;
        let sources: Vec<usize> = (0..self.places.len())
            .filter(|&k| self.supply[k][g] > 0.)
            .collect();
        if sources.is_empty() {
            return;
        }
        let reach = good.reach_m() * (0.5 + controls.exchange_reach);
        let open = |e: &Edge| good != Good::Charges || e.mode() != Mode::Door;
        let trips: Vec<_> = sources
            .iter()
            .map(|&k| self.net.journeys(k, &open))
            .collect();
        for m in 0..self.places.len() {
            if self.demand[m][g] <= 0. {
                continue;
            }
            let mut offers: Vec<(usize, f64)> = sources
                .iter()
                .enumerate()
                .filter(|(n, &k)| k != m && trips[*n].cost[m].is_finite())
                .map(|(n, &k)| (n, self.supply[k][g] * (-trips[n].cost[m] / reach).exp()))
                .filter(|o| o.1 > 0.)
                .collect();
            offers.sort_by(|a, b| b.1.total_cmp(&a.1));
            offers.truncate(3);
            let total: f64 = offers.iter().map(|o| o.1).sum();
            for (n, w) in offers {
                if total > 0. && w / total >= LEAST_SHARE {
                    let route = trips[n].route(&self.net, m);
                    self.ship(sources[n], m, good, self.demand[m][g] * w / total, &route);
                }
            }
        }
    }
    /// Send `volume` of `good` from place `k` to place `m` along `route`.
    fn ship(&mut self, k: usize, m: usize, good: Good, volume: f64, route: &[usize]) {
        let worth = volume * good.value();
        let mut mode = Mode::Land;
        let mut longest = 0.;
        let mut at = k;
        for &e in route {
            self.traffic[e] += worth;
            let edge = &self.net.edges[e];
            if edge.cost > longest {
                longest = edge.cost;
                mode = edge.mode();
            }
            at = edge.other(at);
            if at != m {
                self.through[at] += worth;
            }
        }
        self.sent[k][good as usize] += worth;
        self.brought[m][good as usize] += worth;
        let (from, to) = (self.places[k].1.id, self.places[m].1.id);
        self.exchanges.push(Exchange {
            id: Id::v5(child(from, &format!("{good:?} trade")), &to.to_bytes()),
            from,
            to,
            cargo: good,
            volume: volume.round(),
            mode,
        });
    }
    /// Partners an author requires trade the first's chief export.
    fn required(&mut self, controls: &EconomyControls) -> Result<(), String> {
        for (from, to) in &controls.partners {
            let (Some(k), Some(m)) = (
                self.places.iter().position(|p| p.1.id == *from),
                self.places.iter().position(|p| p.1.id == *to),
            ) else {
                return Err("A required trading partner is not on this map".into());
            };
            let cargo = Good::ALL
                .into_iter()
                .max_by(|a, b| self.supply[k][*a as usize].total_cmp(&self.supply[k][*b as usize]))
                .unwrap_or(Good::Cloth);
            self.exchanges.push(Exchange {
                id: Id::v5(child(*from, "required trade"), &to.to_bytes()),
                from: *from,
                to: *to,
                cargo,
                volume: self.demand[m][cargo as usize].max(1.).round(),
                mode: Mode::Land,
            });
        }
        Ok(())
    }
}
/// What each place makes of each good beyond its own use, and what it wants brought.
fn ledgers(
    c: &Country<'_>,
    places: &[(usize, &Settlement)],
    settlements: &Settlements,
    land: &WorkingLand,
    cultures: &Cultures,
    controls: &EconomyControls,
) -> (Ledger, Ledger) {
    let n = places.len();
    let index: BTreeMap<Id, usize> = places
        .iter()
        .enumerate()
        .map(|(k, p)| (p.1.id, k))
        .collect();
    let mut supply = vec![[0f64; 21]; n];
    let mut demand = vec![[0f64; 21]; n];
    // The country: what each station's folk grow beyond their needs, and what its
    // ground holds, go to the place they market at.
    let area = c.area_km2();
    for i in (0..c.len()).filter(|&i| c.land(i)) {
        let p = c.point(i);
        let Some(k) = settlements
            .market_at(p)
            .and_then(|s| index.get(&s.id))
            .copied()
        else {
            continue;
        };
        country_goods(
            c,
            i,
            settlements.rural_at(p) * area,
            land.use_at(p),
            &mut supply[k],
        );
    }
    let lookup = cultures.lookup(c.s.d.kernel).ok();
    for (k, (i, s)) in places.iter().enumerate() {
        let ways = lookup
            .as_ref()
            .and_then(|lk| lk.at(s.center).ok().flatten())
            .map(|h| h.people.ways.clone());
        let town = Town {
            people: s.census.unwrap_or(0) as f64,
            wealth: s.development,
            cold: (5. - c.air[*i].winter_c()).max(0.) / 10.,
        };
        town.eat(&mut supply[k], &mut demand[k]);
        town.wares(&mut supply[k], &mut demand[k]);
        town.crafts(s, ways.as_ref(), controls, &mut supply[k], &mut demand[k]);
        for g in Good::ALL {
            let own = supply[k][g as usize].min(demand[k][g as usize]);
            supply[k][g as usize] -= own;
            demand[k][g as usize] -= own;
        }
    }
    (supply, demand)
}
/// What station `i`'s `folk` grow beyond their needs on its use, and what its ground
/// holds, added to their market's supply.
fn country_goods(
    c: &Country<'_>,
    i: usize,
    folk: f64,
    use_kind: Option<LandUse>,
    supply: &mut [f64; 21],
) {
    if let Some(u) = use_kind {
        let (good, over) = match u {
            LandUse::Orchard if c.air[i].moisture() < 1. && c.air[i].winter_c() > 2. => {
                (Good::Wine, 0.5)
            }
            LandUse::Orchard => (Good::Fruit, 0.5),
            LandUse::FungalBeds => (Good::Caps, 0.5),
            LandUse::ManagedWood => (Good::Timber, 0.6),
            LandUse::Pasture | LandUse::Transhumance | LandUse::Range => (Good::Livestock, 0.25),
            LandUse::Foraging => (fur_or_dye(c, i), 0.08),
            _ => (Good::Grain, 0.5),
        };
        supply[good as usize] += folk * over;
        if good == Good::Livestock {
            supply[Good::Cloth as usize] += folk * 0.05;
        }
    }
    if c.shore(i) || c.discharge[i] > 200. {
        supply[Good::Fish as usize] += folk * 0.2 * c.supports_living(i, Living::Fishing);
    }
    for good in c
        .deposits_at(i)
        .filter_map(|d| deposit_good(d.kind, d.commodity).map(|g| (g, d.value)))
    {
        supply[good.0 as usize] += 2_000. * good.1.max(0.1);
    }
    if f64::from(c.woodland[i]) > 0.5 {
        supply[Good::Timber as usize] += folk * 0.05;
    }
}
/// A town as its wants see it: its people, its wealth and how cold its winters are.
struct Town {
    people: f64,
    wealth: f64,
    cold: f64,
}
impl Town {
    /// Its own people eat first from its country's surplus; the rest is wanted, with
    /// what any town needs to build, burn and season.
    fn eat(&self, supply: &mut [f64; 21], demand: &mut [f64; 21]) {
        let people = self.people;
        let staples = [
            Good::Grain,
            Good::Livestock,
            Good::Fish,
            Good::Fruit,
            Good::Caps,
        ];
        let grown: f64 = staples.iter().map(|g| supply[*g as usize]).sum();
        let eaten = people.min(grown);
        for g in staples {
            let part = if grown > 0. {
                supply[g as usize] / grown
            } else {
                0.
            };
            supply[g as usize] -= eaten * part;
        }
        let hunger = (people - grown).max(0.);
        demand[Good::Grain as usize] += hunger * 0.7;
        demand[Good::Livestock as usize] += hunger * 0.15 + people * 0.02;
        demand[Good::Fish as usize] += hunger * 0.15;
        demand[Good::Timber as usize] += people * 0.05;
        demand[Good::Stone as usize] += people * 0.03;
        demand[Good::Fuel as usize] += people * 0.03 * (1. + self.cold);
        demand[Good::Salt as usize] += people * 0.01;
        demand[Good::Metal as usize] += people * 0.01;
    }
    /// Wares come from towns, the larger the more and more than in step; luxuries are
    /// wanted where there is wealth to spend on them.
    fn wares(&self, supply: &mut [f64; 21], demand: &mut [f64; 21]) {
        let people = self.people;
        let works = people.max(1.).powf(1.15) * 0.004;
        supply[Good::Tools as usize] +=
            works * (0.3 + supply[Good::Metal as usize].min(works) / works.max(1.));
        supply[Good::Cloth as usize] += works * 0.6;
        demand[Good::Tools as usize] += people * 0.01;
        demand[Good::Cloth as usize] += people * 0.015;
        let rich = ((self.wealth - 0.55) / 0.3).clamp(0., 1.);
        for g in [Good::Furs, Good::Dyes, Good::Wine, Good::Gems] {
            demand[g as usize] += people * 0.006 * rich;
        }
    }
    /// The crafts' goods are made where their media are worked, and wanted by the
    /// peoples who practise them and the wealthy everywhere.
    fn crafts(
        &self,
        s: &Settlement,
        ways: Option<&super::peoples::Ways>,
        controls: &EconomyControls,
        supply: &mut [f64; 21],
        demand: &mut [f64; 21],
    ) {
        let practises = |cr: Craft| ways.map_or(0., |w| w.practises(cr));
        let magic = 0.3 + controls.magical_craft;
        for (role, good, craft) in [
            (SettlementRole::Forge, Good::Cores, Craft::Fire),
            (SettlementRole::Archive, Good::Crystals, Craft::Aurora),
            (SettlementRole::OathCourt, Good::Brine, Craft::Salt),
            (SettlementRole::Grove, Good::Sap, Craft::Greenwood),
            (SettlementRole::Sounding, Good::Charges, Craft::Pressure),
        ] {
            if s.functions.contains(&role) {
                supply[good as usize] +=
                    magic * 600. * (0.5 + practises(craft)) * (1. + self.people / 20_000.).sqrt();
            }
            demand[good as usize] += magic * self.people * 0.002 * (self.wealth + practises(craft));
        }
    }
}
fn fur_or_dye(c: &Country<'_>, i: usize) -> Good {
    match c.habitat[i] {
        Some(Habitat::RainForest | Habitat::SeasonalForest | Habitat::Deepwood)
            if c.air[i].winter_c() > 5. =>
        {
            Good::Dyes
        }
        _ => Good::Furs,
    }
}
fn deposit_good(kind: ResourceKind, commodity: Option<Commodity>) -> Option<Good> {
    Some(match (kind, commodity) {
        (_, Some(Commodity::Gems)) => Good::Gems,
        (_, Some(Commodity::Iron | Commodity::BaseMetal | Commodity::PreciousMetal)) => Good::Metal,
        (_, Some(Commodity::Coal | Commodity::Peat)) | (ResourceKind::Peat, _) => Good::Fuel,
        (_, Some(Commodity::Salt)) | (ResourceKind::Evaporite, _) => Good::Salt,
        (_, Some(Commodity::BuildingStone | Commodity::Clay | Commodity::SandGravel)) => {
            Good::Stone
        }
        (ResourceKind::Quarry | ResourceKind::Clay | ResourceKind::Gravel, _) => Good::Stone,
        (ResourceKind::MineralVein | ResourceKind::Placer, _) => Good::Metal,
        (ResourceKind::Timber, _) => Good::Timber,
        (ResourceKind::Game, _) => Good::Furs,
        (ResourceKind::Fish, _) => Good::Fish,
        (ResourceKind::FungalHarvest, _) => Good::Caps,
        _ => return None,
    })
}
/// Place `k`'s living: the trade it lives by, what it sends and brings in, and how it
/// prospers from what it sells and what passes through it.
fn livelihood(
    c: &Country<'_>,
    m: &Market<'_>,
    k: usize,
    controls: &EconomyControls,
    draw: Chance,
    parent: Option<&Economy>,
) -> Livelihood {
    let (i, s) = m.places[k];
    let (made, sent, brought, through) = (&m.supply[k], &m.sent[k], &m.brought[k], m.through[k]);
    let mut exports: Vec<(Good, f64)> = Good::ALL
        .iter()
        .map(|g| (*g, sent[*g as usize]))
        .filter(|v| v.1 > 0.)
        .collect();
    exports.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut imports: Vec<(Good, f64)> = Good::ALL
        .iter()
        .map(|g| (*g, brought[*g as usize]))
        .filter(|v| v.1 > 0.)
        .collect();
    imports.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut sectors: BTreeMap<Trade, f64> = BTreeMap::new();
    for g in Good::ALL {
        *sectors.entry(g.sector()).or_default() +=
            (made[g as usize] + sent[g as usize]) * g.value();
    }
    let people = s.census.unwrap_or(1) as f64;
    *sectors.entry(Trade::Transport).or_default() += through * 0.3;
    *sectors.entry(Trade::Service).or_default() += people * 0.02 * s.development;
    let local = draw.about(&s.id.to_bytes());
    let mut ranked: Vec<(Trade, f64)> = sectors
        .into_iter()
        .map(|(t, v)| {
            (
                t,
                v * (1. + (1. - controls.specialization) * local.signed([t as usize as f64, 1.])),
            )
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let inherited = parent.and_then(|p| p.livelihood(s.id));
    let trade = controls
        .roles
        .get(&s.id)
        .copied()
        .or(inherited.map(|r| r.trade))
        .or(ranked.first().map(|r| r.0))
        .unwrap_or(Trade::Service);
    let secondary = ranked
        .iter()
        .map(|r| r.0)
        .find(|t| *t != trade)
        .unwrap_or(Trade::Service);
    let earned: f64 = sent
        .iter()
        .zip(Good::ALL)
        .map(|(v, g)| v * g.value())
        .sum::<f64>()
        + through * 0.3;
    let prosperity = (controls.prosperity
        + 0.35 * ((earned / people).ln_1p() - 0.5)
        + controls.inequality * 0.5 * local.signed([0., 7.]))
    .clamp(0., 1.);
    let practices = c.landscape[i]
        .iter()
        .zip(super::country::CRAFTS)
        .filter_map(|(k, craft)| k.map(|_| craft))
        .filter_map(|craft| {
            let kind = match craft {
                Craft::Fire => OpportunityKind::Fire,
                Craft::Aurora => OpportunityKind::Aurora,
                Craft::Pressure => OpportunityKind::Pressure,
                Craft::Salt => OpportunityKind::Salt,
                Craft::Greenwood => OpportunityKind::Greenwood,
                Craft::Veil => OpportunityKind::Veil,
                Craft::Hallowed => OpportunityKind::Hallowed,
            };
            s.functions
                .iter()
                .any(|f| craft_role(*f) == Some(craft))
                .then_some((kind, s.id))
        })
        .collect();
    Livelihood {
        settlement: s.id,
        center: s.center,
        trade,
        secondary,
        prosperity,
        practices,
        exports: exports.into_iter().take(4).map(|v| v.0).collect(),
        imports: imports.into_iter().take(4).map(|v| v.0).collect(),
        transit: through.round(),
    }
}
fn craft_role(r: SettlementRole) -> Option<Craft> {
    Some(match r {
        SettlementRole::Forge => Craft::Fire,
        SettlementRole::Archive => Craft::Aurora,
        SettlementRole::Sounding => Craft::Pressure,
        SettlementRole::OathCourt => Craft::Salt,
        SettlementRole::Grove => Craft::Greenwood,
        SettlementRole::DoorPort => Craft::Veil,
        _ => return None,
    })
}
