//! Where people live. Country folk spread over the land by what it offers each people's
//! ways of living: dense on good fields, thin over herding range, scattered through
//! forest. Towns are what they do: each order of central place, from market town to
//! metropolis, stands a day's travel or more from its peers, where enough people live
//! within its reach and the site offers something: a harbour, a river crossing, a
//! pass, a mine, a holy place, a craft's medium. A place's people come from the reach
//! of every order it serves, so a few cities stand far above the towns around them.
//! Its built ground grows more slowly than its people, denser as it grows.
use super::chronicle::{
    self, ActivatedPlace, ChronicleEvent, ChronicleInputs, PlaceCause, PlaceStatus, SiteQuality,
    WorldChronicle,
};
use super::country::{smooth, Country, Link, Living, Mode, Reach};
use super::peoples::{Cultures, FolkRank, Pattern};
use super::*;
use crate::{
    chance::order,
    crafts::{Craft, LandscapeKind},
    ecology::ResourceKind,
    hydrology::StationGrid,
};
use std::f64::consts::TAU;

/// What a settlement does: the first is its role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettlementRole {
    Market,
    Port,
    RiverPort,
    Crossing,
    Pass,
    Mining,
    Fishing,
    Farming,
    Herding,
    Sanctuary,
    Stronghold,
    /// Hearth-keepers' forges on Fire's veins.
    Forge,
    /// Readers' ice archive on charged ice.
    Archive,
    /// Divers' sounding station on a Pressure coast.
    Sounding,
    /// Rakers' oath court on a Salt pan.
    OathCourt,
    /// Tenders' grove town on living Greenwood.
    Grove,
    /// Keepers' door house on a Veil door.
    DoorPort,
    /// A mobile people's seasonal camp.
    Camp,
}
/// A settlement's order among central places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
    Camp,
    Village,
    MarketTown,
    Town,
    City,
    Metropolis,
}
impl Order {
    /// Metres of travel between neighbouring places of this order or above.
    fn spacing_m(self) -> f64 {
        match self {
            Self::Camp => 70_000.,
            Self::Village => 6_000.,
            Self::MarketTown => 22_000.,
            Self::Town => 65_000.,
            Self::City => 190_000.,
            Self::Metropolis => 450_000.,
        }
    }
    /// The country folk a place of this order needs within its reach.
    fn threshold(self) -> f64 {
        match self {
            Self::Camp => 2_000.,
            Self::Village => 300.,
            Self::MarketTown => 4_000.,
            Self::Town => 30_000.,
            Self::City => 250_000.,
            Self::Metropolis => 800_000.,
        }
    }
    /// The share of its reach's people that come to a place of this order for what it
    /// alone offers, against the people's own share in towns.
    fn draw(self) -> f64 {
        match self {
            Self::Camp => 0.6,
            Self::Village => 0.3,
            Self::MarketTown => 0.5,
            Self::Town => 0.45,
            Self::City => 0.3,
            Self::Metropolis => 0.1,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Siting {
    Anywhere,
    Mouth,
    BetweenRivers {
        first: Id,
        second: Id,
        radius_m: f64,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettlementRequest {
    pub id: Id,
    pub name: String,
    pub center: Point,
    pub radius_m: f64,
    pub role: Option<SettlementRole>,
    pub census: Option<u64>,
    pub envelope: Option<Geometry>,
    pub siting: Siting,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettlementControls {
    /// More, closer places toward one.
    pub abundance: f64,
    /// How far the greatest places stand above the rest toward one.
    pub concentration: f64,
    /// How much of the people live in towns, against their own ways, toward one.
    pub urbanization: f64,
    /// How much a site's offers draw towns to it toward one.
    pub interaction: f64,
    /// Tighter built ground toward one.
    pub compactness: f64,
    pub requests: Vec<SettlementRequest>,
}
impl Default for SettlementControls {
    fn default() -> Self {
        Self {
            abundance: 0.5,
            concentration: 0.5,
            urbanization: 0.5,
            interaction: 0.55,
            compactness: 0.65,
            requests: vec![],
        }
    }
}
/// Who lives in a settlement: shares of its peoples and faiths.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Community {
    pub peoples: Vec<(Id, f64)>,
    pub faiths: Vec<(Id, f64)>,
    /// Shares of its people by the language family they speak.
    #[serde(default)]
    pub tongues: Vec<(Id, f64)>,
}
impl Order {
    /// The kind of place it is, as maps sort and label settlements.
    pub fn role(self) -> &'static str {
        match self {
            Self::Metropolis | Self::City => "city",
            Self::Town => "town",
            Self::MarketTown => "marketTown",
            Self::Village => "village",
            Self::Camp => "camp",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settlement {
    pub id: Id,
    pub name: Option<String>,
    pub center: Point,
    pub envelope: Geometry,
    pub role: SettlementRole,
    #[serde(default)]
    pub functions: Vec<SettlementRole>,
    #[serde(default = "default_order")]
    pub order: Order,
    /// Metres across which its people come to it: the radius of its reach.
    pub reach_m: f64,
    pub development: f64,
    pub census: Option<u64>,
    /// The country folk within its reach.
    #[serde(default)]
    pub hinterland: u64,
    /// The place of the next order up whose reach it lies in.
    pub satellite_of: Option<Id>,
    pub evidence: Vec<Id>,
    #[serde(default)]
    pub community: Community,
    /// Why it stands where it does.
    #[serde(default)]
    pub founding: String,
    /// Living, contested, or ruined status from the world chronicle.
    #[serde(default = "default_status")]
    pub status: PlaceStatus,
    /// Local terrain qualities recorded during geometric siting.
    #[serde(default)]
    pub site_qualities: Vec<SiteQuality>,
    /// Ordered historical chronicle beats for this place.
    #[serde(default)]
    pub chronicle: Vec<ChronicleEvent>,
    /// Structured upstream causes with feature IDs.
    #[serde(default)]
    pub causes: Vec<PlaceCause>,
    /// Deep language family substrate (toponymy).
    #[serde(default)]
    pub substrate_language: Option<Id>,
}
fn default_order() -> Order {
    Order::Town
}
fn default_status() -> PlaceStatus {
    PlaceStatus::Living
}
impl Settlement {
    /// A market town at `center` on `envelope`, to be filled in.
    pub fn new(id: Id, center: Point, envelope: Geometry) -> Self {
        Self {
            id,
            name: None,
            center,
            envelope,
            role: SettlementRole::Market,
            functions: vec![SettlementRole::Market],
            order: Order::Town,
            reach_m: 3_000.,
            development: 0.5,
            census: None,
            hinterland: 0,
            satellite_of: None,
            evidence: vec![],
            community: Community::default(),
            founding: String::new(),
            status: PlaceStatus::Living,
            site_qualities: vec![],
            chronicle: vec![],
            causes: vec![],
            substrate_language: None,
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settlements {
    pub centers: Vec<Settlement>,
    grid: Option<StationGrid>,
    /// Country folk a square kilometre at each station.
    rural: Vec<f32>,
    /// The settlement each station's folk go to market at, an index into `centers`.
    market: Vec<u32>,
}
impl Settlements {
    /// Settlements given outright, with no country folk mapped around them.
    pub fn of(centers: Vec<Settlement>) -> Self {
        Self {
            centers,
            ..Self::default()
        }
    }
    fn station(&self, p: Point) -> Option<usize> {
        let c = self.grid.as_ref()?.around(p)?;
        c.iter()
            .copied()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
    /// Country folk a square kilometre at `p`.
    pub fn rural_at(&self, p: Point) -> f64 {
        self.station(p)
            .and_then(|i| self.rural.get(i))
            .map_or(0., |v| f64::from(*v))
    }
    /// The settlement the folk at `p` go to market at.
    pub fn market_at(&self, p: Point) -> Option<&Settlement> {
        let i = self.station(p)?;
        self.centers.get(*self.market.get(i)? as usize)
    }
    /// How lived-in the ground at `p` is, nought to one: country folk, and the pull of
    /// nearby places.
    pub fn intensity(&self, p: Point) -> f64 {
        let rural = (self.rural_at(p) / 80.).min(1.);
        self.centers.iter().fold(rural, |value, s| {
            value + s.development / (1. + (dist(p, s.center) / (s.reach_m * 0.18).max(1.)).powi(2))
        })
    }
    /// Each settlement one by one; historic chronicle places carry a decoupled salience
    /// floor so small contested keeps, ruins and arcane retreats are never buried by census.
    pub fn instances(&self) -> Vec<crate::prominence::Instance> {
        self.centers
            .iter()
            .map(|s| {
                let pop = s.census.unwrap_or(0) as f64;
                let historic_floor = if !s.chronicle.is_empty() {
                    40_000. + 5_000. * s.chronicle.len() as f64
                } else {
                    0.
                };
                crate::prominence::Instance {
                    id: s.id,
                    layer: "settlements".into(),
                    kind: "settlement".into(),
                    class: None,
                    at: s.center,
                    salience: pop.max(historic_floor),
                }
            })
            .collect()
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.centers
            .iter()
            .flat_map(|s| {
                let shares = |v: &[(Id, f64)]| -> BTreeMap<String, f64> { v.iter().map(|(id, x)| (id.to_string(), *x)).collect() };
                let census = s.census.unwrap_or(0);
                let status = match s.status {
                    PlaceStatus::Living => "inhabited",
                    PlaceStatus::Contested => "contested",
                    PlaceStatus::Ruined => "ruined",
                };
                let founded = s.chronicle.first().map(|e| e.era.label());
                let facts = json!({
                    "role": s.role, "functions": s.functions, "order": s.order, "settlementRole": s.order.role(),
                    "status": status, "fortress": s.role == SettlementRole::Stronghold,
                    "founded": founded,
                    "population": census, "communityPopulation": census + s.hinterland, "census": s.census,
                    "hinterlandKm2": (std::f64::consts::PI * s.reach_m * s.reach_m * 1e-6).round(),
                    "name": s.name, "development": s.development,
                    "interactionMetres": s.reach_m, "settlement": s.id, "parentCentre": s.satellite_of,
                    "evidence": s.evidence, "siteReason": s.founding,
                    "siteQualities": s.site_qualities,
                    "chronicle": s.chronicle,
                    "causes": s.causes,
                    "substrateLanguage": s.substrate_language,
                    "peoples": {
                        "custom": shares(&s.community.peoples),
                        "faith": shares(&s.community.faiths),
                        "tongue": shares(&s.community.tongues),
                    },
                });
                [
                    feature(s.id, "settlements", "settlement", point(s.center), facts.clone()),
                    feature(child(s.id, "occupied envelope"), "settlements", "settlement-footprint", s.envelope.clone(), facts),
                ]
            })
            .collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        c: &Country<'_>,
        cultures: &Cultures,
        seed: u64,
        controls: &SettlementControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        Self::generate_with_chronicle(d, c, cultures, None, None, seed, controls, parent)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn generate_with_chronicle(
        d: &Domain<'_>,
        c: &Country<'_>,
        cultures: &Cultures,
        chronicle: Option<&WorldChronicle>,
        chronicle_inputs: Option<&ChronicleInputs<'_>>,
        seed: u64,
        controls: &SettlementControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.abundance,
            controls.concentration,
            controls.urbanization,
            controls.interaction,
            controls.compactness,
        ])?;
        let cultures_ix = cultures.lookup(d.kernel)?;
        let mut b = Placing {
            d,
            c,
            cultures,
            cultures_ix,
            controls,
            draw: Chance::for_seed(seed, "civilization occupation"),
            rural: vec![0.; c.len()],
            blocked: vec![f64::INFINITY; c.len()],
            at: vec![],
            site: vec![],
            out: Settlements {
                grid: Some(c.s.land.grid),
                ..Default::default()
            },
        };
        b.occupy();
        if let Some(chronicle) = chronicle {
            match d.detail {
                Detail::World => {
                    b.place_from_chronicle(&chronicle.places, chronicle)?;
                    b.requests()?;
                }
                Detail::Region => {
                    b.inherit(parent)?;
                    if let Some(inputs) = chronicle_inputs {
                        let refined = chronicle::regional::refine_region_places(
                            inputs, chronicle, d.frame, seed,
                        )?;
                        let existing: BTreeSet<Id> = b.out.centers.iter().map(|s| s.id).collect();
                        let fresh: Vec<ActivatedPlace> = refined
                            .into_iter()
                            .filter(|p| !existing.contains(&p.id))
                            .collect();
                        b.place_from_chronicle(&fresh, chronicle)?;
                    }
                    b.requests()?;
                }
                _ => {
                    b.inherit(parent)?;
                    b.requests()?;
                }
            }
        } else {
            b.inherit(parent)?;
            b.requests()?;
            if d.detail == Detail::World || d.detail == Detail::Region {
                let orders: &[Order] = match (d.detail, parent.is_some()) {
                    (Detail::World, _) | (Detail::Region, false) => {
                        &[Order::Metropolis, Order::City, Order::Town]
                    }
                    _ => &[Order::MarketTown, Order::Camp],
                };
                for &o in orders {
                    b.found(o)?;
                }
                if d.detail == Detail::Region && parent.is_none() {
                    b.found(Order::MarketTown)?;
                    b.found(Order::Camp)?;
                }
            }
        }
        b.populate()?;
        Ok(b.finish())
    }
}
/// The working state of a map's places as they are founded.
struct Placing<'d, 'c, 'a> {
    d: &'d Domain<'a>,
    c: &'c Country<'a>,
    cultures: &'c Cultures,
    cultures_ix: super::peoples::CultureLookup<'c>,
    controls: &'c SettlementControls,
    draw: Chance,
    /// Country folk at each station.
    rural: Vec<f64>,
    /// Travel from each station to the nearest place founded so far, of the order being
    /// founded or above.
    blocked: Vec<f64>,
    /// Each settlement's station.
    at: Vec<usize>,
    /// What each station's site offers a town, summed.
    site: Vec<f64>,
    out: Settlements,
}
impl Placing<'_, '_, '_> {
    /// Country folk over every station: what its ground offers each living, weighed by
    /// the ways of the people there.
    fn occupy(&mut self) {
        let area = self.c.area_km2();
        for i in 0..self.c.len() {
            if !self.c.land(i) {
                continue;
            }
            let Some(here) = self.cultures_ix.at(self.c.point(i)).ok().flatten() else {
                continue;
            };
            let w = &here.people.ways;
            let density: f64 = Living::ALL
                .into_iter()
                .map(|l| w.living(l).max(0.04) * self.c.supports_living(i, l) * l.density_km2())
                .sum::<f64>()
                * (1. - w.urbanism);
            self.rural[i] = density * area;
        }
        self.out.rural = (0..self.c.len())
            .map(|i| (self.rural[i] / area) as f32)
            .collect();
    }
    /// Convert chronicle-activated places directly into settlements, preserving their exact
    /// sited positions, roles, status, decoupled size/order, causes and chronicle events.
    fn place_from_chronicle(
        &mut self,
        places: &[ActivatedPlace],
        chronicle: &WorldChronicle,
    ) -> Result<(), String> {
        for place in places {
            let center = self.d.point_in_chart(place.at);
            let station = self.c.station(center).or_else(|| self.nearest_land(center));
            let Some(station) = station else { continue };
            let (order, census) =
                chronicle::siting::order_and_census(place, &chronicle.peoples, &self.draw);
            let role = place.primary_role.to_settlement_role();
            let mut functions: Vec<SettlementRole> =
                place.roles.iter().map(|r| r.to_settlement_role()).collect();
            functions.sort();
            functions.dedup();
            if functions.is_empty() {
                functions.push(role);
            }
            let evidence: Vec<Id> = place.causes.iter().filter_map(|c| c.feature_id).collect();
            let founding = place
                .events
                .iter()
                .map(|e| e.summary.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            let envelope = place
                .requested_envelope
                .clone()
                .unwrap_or_else(|| point(center));
            self.at.push(station);
            self.out.centers.push(Settlement {
                id: place.id,
                name: place.name.clone(),
                center,
                envelope,
                role,
                functions,
                order,
                reach_m: order.spacing_m() * 0.5,
                development: 0.5,
                census,
                hinterland: 0,
                satellite_of: None,
                evidence,
                community: Community::default(),
                founding,
                status: place.status,
                site_qualities: place.site_qualities.clone(),
                chronicle: place.events.clone(),
                causes: place.causes.clone(),
                substrate_language: place.substrate_language,
            });
        }
        Ok(())
    }
    fn inherit(&mut self, parent: Option<&Settlements>) -> Result<(), String> {
        let Some(parent) = parent else { return Ok(()) };
        for s in &parent.centers {
            if self.controls.requests.iter().any(|r| r.id == s.id) {
                continue;
            }
            let Some(envelope) = self.d.clip_area(&s.envelope)? else {
                continue;
            };
            let mut s = s.clone();
            s.center = self.d.point_in_chart(s.center);
            s.envelope = envelope;
            let station = self
                .c
                .station(s.center)
                .or_else(|| self.nearest_land(s.center));
            let Some(station) = station else { continue };
            self.at.push(station);
            self.out.centers.push(s);
        }
        Ok(())
    }
    fn nearest_land(&self, p: Point) -> Option<usize> {
        (0..self.c.len())
            .filter(|&i| self.c.land(i))
            .min_by(|a, b| dist(self.c.point(*a), p).total_cmp(&dist(self.c.point(*b), p)))
    }
    /// The places of order `o`: drawn in proportion to the folk within a day's reach and
    /// what the site offers, each where no place of its order or above stands within its
    /// spacing and enough folk live within its reach.
    fn found(&mut self, o: Order) -> Result<(), String> {
        let spacing = o.spacing_m() * (1.6 - 1.1 * self.controls.abundance);
        self.block(o, spacing);
        if self.site.is_empty() {
            self.site = (0..self.c.len())
                .map(|i| {
                    if self.c.land(i) && self.rural[i] > 0. {
                        self.offers(i).iter().map(|o| o.1).sum()
                    } else {
                        0.
                    }
                })
                .collect();
        }
        let mobile = |i: usize| {
            self.cultures_ix
                .at(self.c.point(i))
                .ok()
                .flatten()
                .is_some_and(|h| h.people.ways.pattern == Pattern::Mobile)
        };
        // A moving people's land holds camps; a town stands there only on a site with
        // much to offer: an oasis, a harbour, a crossing, a craft's medium.
        let mut candidates: Vec<(usize, f64)> = (0..self.c.len())
            .filter(|&i| self.c.land(i) && self.rural[i] > 0. && self.blocked[i] > spacing)
            .filter(|&i| {
                let moving = mobile(i);
                if o == Order::Camp {
                    moving
                } else {
                    !moving || self.site[i] > 0.6
                }
            })
            .map(|i| {
                let site = 1. + self.controls.interaction * 2. * self.site[i];
                (
                    i,
                    order(
                        self.rural[i] * site,
                        self.draw.unit([i as f64, o as usize as f64]),
                    ),
                )
            })
            .collect();
        candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
        let threshold = o.threshold() * (0.6 + 0.8 * (1. - self.controls.abundance));
        let mut scratch = super::country::Scratch::default();
        for (i, _) in candidates {
            if self.blocked[i] <= spacing {
                continue;
            }
            let near = self
                .c
                .around(i, spacing, &|l: &Link| l.mode != Mode::Door, &mut scratch);
            let folk: f64 = near
                .iter()
                .filter(|&&(j, cost)| self.blocked[j] > cost)
                .map(|&(j, _)| self.rural[j])
                .sum();
            if folk < threshold {
                continue;
            }
            for (j, cost) in near {
                self.blocked[j] = self.blocked[j].min(cost);
            }
            self.settle(i, o);
        }
        Ok(())
    }
    /// Travel from every station to the nearest place founded so far of order `o` or
    /// above; for camps, to every place.
    fn block(&mut self, o: Order, spacing: f64) {
        let sources: Vec<(usize, f64)> = self
            .out
            .centers
            .iter()
            .zip(&self.at)
            .filter(|(s, _)| s.order >= o || o == Order::Camp)
            .map(|(_, &i)| (i, 0.))
            .collect();
        let reach: Reach = self.c.reach(&sources, spacing, &|l| l.mode != Mode::Door);
        self.blocked = reach.cost;
    }
    /// What a site offers, each with its weight: the functions a town there would serve.
    fn offers(&self, i: usize) -> Vec<SiteOffer> {
        let here = self.cultures_ix.at(self.c.point(i)).ok().flatten();
        let ways = here.map(|h| &h.people.ways);
        let mut out = self.water_offers(i, ways);
        self.ground_offers(i, &mut out);
        self.craft_offers(i, ways, &mut out);
        if let Some(h) = here {
            self.faith_offers(i, &h, &mut out);
        }
        out
    }
    /// A harbour, a navigable river, a crossing, fishing grounds.
    fn water_offers(&self, i: usize, ways: Option<&super::peoples::Ways>) -> Vec<SiteOffer> {
        let c = self.c;
        let mut out = vec![];
        let q = f64::from(c.discharge[i]);
        if c.shore(i) {
            let sheltered = c.links(i).iter().filter(|l| c.sea(l.to as usize)).count();
            let bay = if (1..=4).contains(&sheltered) {
                1.
            } else {
                0.4
            };
            let mouth = smooth(15., 300., q);
            let sea = ways.map_or(0.3, |w| w.seafaring);
            out.push((
                SettlementRole::Port,
                bay * (0.4 + mouth) * (0.3 + sea),
                None,
            ));
        }
        if q >= 120. {
            out.push((
                SettlementRole::RiverPort,
                smooth(120., 2_000., q) * 0.8,
                None,
            ));
        } else if q >= 15. {
            out.push((
                SettlementRole::Crossing,
                0.3 + 0.4 * smooth(15., 120., q),
                None,
            ));
        }
        let fish = c.supports_living(i, Living::Fishing);
        if fish > 0.5 && ways.is_some_and(|w| w.living(Living::Fishing) > 0.1) {
            out.push((SettlementRole::Fishing, 0.4 * fish, None));
        }
        out
    }
    /// A col a road climbs over, a vein or face worth working.
    fn ground_offers(&self, i: usize, out: &mut Vec<SiteOffer>) {
        if self.saddle(i) {
            out.push((SettlementRole::Pass, 0.6, None));
        }
        for dep in self.c.deposits_at(i) {
            if matches!(
                dep.kind,
                ResourceKind::MineralVein
                    | ResourceKind::Placer
                    | ResourceKind::Quarry
                    | ResourceKind::Evaporite
            ) {
                out.push((
                    SettlementRole::Mining,
                    0.5 * dep.value.min(1.) + 0.2,
                    Some(dep.id),
                ));
            }
        }
    }
    /// A craft's town stands at a site of its medium a practising people can work: a
    /// live vein, the edge of charged ice, a sounding coast, a tended pan, a spring, a
    /// door; never anywhere its craft's broad ground reaches.
    fn craft_offers(
        &self,
        i: usize,
        ways: Option<&super::peoples::Ways>,
        out: &mut Vec<SiteOffer>,
    ) {
        let c = self.c;
        for (craft, kinds, role) in CRAFT_SITES {
            let practised = ways.map_or(0., |w| w.practises(craft));
            let slot = super::country::craft_slot(craft);
            let near = std::iter::once(i).chain(c.links(i).iter().map(|l| l.to as usize));
            let found = near
                .filter(|&j| c.landscape[j][slot].is_some_and(|k| kinds.contains(&k)))
                .map(|j| f64::from(c.craft[j][slot]))
                .fold(0., f64::max);
            if found > 0.1 && practised > 0. {
                out.push((role, (0.3 + 0.7 * practised) * found, None));
            }
        }
    }
    /// A holy place of the faith kept there, and a height over a mixed frontier.
    fn faith_offers(&self, i: usize, h: &super::peoples::Folkways<'_>, out: &mut Vec<SiteOffer>) {
        let c = self.c;
        if let Some(f) = h.faith {
            let slot = CRAFT_OF_DEVOTION
                .iter()
                .find(|(dv, _)| *dv == f.devotion)
                .map(|(_, k)| super::country::craft_slot(*k));
            let holy = slot.map_or(0., |s| f64::from(c.craft[i][s]));
            let draw = self.draw.unit([i as f64, 77.]);
            if (holy > 0.55 && draw < 0.35) || (f.vow && draw < 0.02) {
                out.push((SettlementRole::Sanctuary, 0.4 + holy, None));
            }
        }
        if h.minority
            .is_some_and(|(m, s)| s > 0.3 && m.id != h.people.id)
            && self.defensible(i)
        {
            out.push((SettlementRole::Stronghold, 0.5, None));
        }
    }
    /// A col: higher ground on two opposite sides, lower on the other two.
    fn saddle(&self, i: usize) -> bool {
        let c = self.c;
        if c.height(i) < 700. {
            return false;
        }
        let h = c.height(i);
        let p = c.point(i);
        let mut higher = [false; 4];
        let mut lower = [false; 4];
        for l in c.links(i) {
            let j = l.to as usize;
            let q = c.point(j);
            let quadrant = (((q[1] - p[1]).atan2(q[0] - p[0]) + TAU + TAU / 8.) % TAU / (TAU / 4.))
                as usize
                % 4;
            if c.height(j) > h + 80. {
                higher[quadrant] = true;
            }
            if c.height(j) < h - 80. {
                lower[quadrant] = true;
            }
        }
        (higher[0] && higher[2] && lower[1] && lower[3])
            || (higher[1] && higher[3] && lower[0] && lower[2])
    }
    /// Ground that stands above its neighbours.
    fn defensible(&self, i: usize) -> bool {
        let h = self.c.height(i);
        let links = self.c.links(i);
        !links.is_empty()
            && links
                .iter()
                .filter(|l| self.c.height(l.to as usize) < h - 30.)
                .count()
                * 3
                >= links.len() * 2
    }
    fn settle(&mut self, i: usize, o: Order) {
        let p = self.c.point(i);
        let id = self.d.id(&format!("settlement {o:?}"), i);
        let mut offers = self.offers(i);
        offers.sort_by(|a, b| b.1.total_cmp(&a.1));
        let ways = self
            .cultures_ix
            .at(p)
            .ok()
            .flatten()
            .map(|h| h.people.ways.clone());
        let fallback = match (o, ways.as_ref().map(|w| w.chief())) {
            (Order::Camp, _) | (_, Some(Living::Herding)) => SettlementRole::Herding,
            (Order::MarketTown | Order::Village, Some(Living::Cultivation)) => {
                SettlementRole::Farming
            }
            (_, Some(Living::Fishing)) if self.c.shore(i) => SettlementRole::Fishing,
            _ => SettlementRole::Market,
        };
        let mut functions: Vec<SettlementRole> =
            offers.iter().filter(|o| o.1 > 0.25).map(|o| o.0).collect();
        functions.dedup();
        // A central place is a market first unless what its site offers stands out.
        let strong = offers.first().filter(|o| o.1 > 0.6).map(|o| o.0);
        if o >= Order::Town && !functions.contains(&SettlementRole::Market) {
            let at = usize::from(strong.is_some()).min(functions.len());
            functions.insert(at, SettlementRole::Market);
        }
        if functions.is_empty() {
            functions.push(fallback);
        }
        let role = if o == Order::Camp {
            SettlementRole::Camp
        } else {
            functions[0]
        };
        let founding = founding(role, o);
        self.at.push(i);
        self.out.centers.push(Settlement {
            id,
            name: None,
            center: p,
            envelope: point(p),
            role,
            functions,
            order: o,
            reach_m: 0.,
            development: 0.,
            census: None,
            hinterland: 0,
            satellite_of: None,
            evidence: offers.iter().filter_map(|o| o.2).collect(),
            community: Community::default(),
            founding,
            status: PlaceStatus::Living,
            site_qualities: vec![],
            chronicle: vec![],
            causes: vec![],
            substrate_language: None,
        });
    }
    fn requests(&mut self) -> Result<(), String> {
        let mut occupied: BTreeSet<_> = self.out.centers.iter().map(|s| s.id).collect();
        let draw = self.draw;
        for request in &self.controls.requests {
            if request.id == Id::NIL
                || !occupied.insert(request.id)
                || !request.radius_m.is_finite()
                || request.radius_m < 0.
                || !request.center.iter().all(|v| v.is_finite())
            {
                return Err("Settlement requests require distinct identities and finite positions and radii".into());
            }
            let mut site = None;
            for k in 0..=72 {
                let local = draw.about(&request.id.to_bytes());
                let p = if k == 0 {
                    request.center
                } else {
                    offset(
                        request.center,
                        local.unit([k as f64, 0.]) * TAU,
                        request.radius_m * local.unit([k as f64, 1.]).sqrt(),
                    )
                };
                if self.d.habitable(p)? && request_ok(self.d, p, &request.siting)? {
                    site = Some(p);
                    break;
                }
            }
            let p = site.ok_or_else(|| {
                format!(
                    "No supported land satisfies the location and water relation for {}",
                    request.name
                )
            })?;
            let i = self
                .c
                .station(p)
                .filter(|&i| self.c.land(i))
                .ok_or_else(|| format!("{} lies off the land", request.name))?;
            self.settle(i, Order::City);
            let s = self.out.centers.last_mut().ok_or("No settlement")?;
            s.id = request.id;
            s.center = p;
            s.name = Some(request.name.clone());
            if let Some(role) = request.role {
                s.role = role;
                if !s.functions.contains(&role) {
                    s.functions.insert(0, role);
                }
            }
            s.census = request.census;
            if let Some(shape) = &request.envelope {
                let covered = self
                    .d
                    .workable(shape)?
                    .ok_or("The requested settlement envelope misses dry land")?;
                if self.d.kernel.area(&covered)? < self.d.kernel.area(shape)? * 0.99999
                    || !self
                        .d
                        .kernel
                        .relation(&covered, &point(p), Predicate::Covers)?
                {
                    return Err("The required settlement envelope must contain its centre and fit on habitable land".into());
                }
                s.envelope = choose_piece(self.d, covered, p)?
                    .ok_or("The required settlement envelope is disconnected")?;
            }
        }
        Ok(())
    }
    /// Each place's people: the share its order draws from the reach of every order it
    /// serves, its peoples and faiths those of the ground it draws on, and its built
    /// ground from its people.
    fn populate(&mut self) -> Result<(), String> {
        let n = self.out.centers.len();
        let mut drawn = Drawn {
            people: vec![0.; n],
            hinterland: vec![0.; n],
            area: vec![0.; n],
            market: vec![u32::MAX; self.c.len()],
        };
        for o in [
            Order::Camp,
            Order::MarketTown,
            Order::Town,
            Order::City,
            Order::Metropolis,
        ] {
            self.serve(o, &mut drawn);
        }
        self.parents();
        for (s, k) in self.out.centers.iter_mut().zip(0..n) {
            if s.status == PlaceStatus::Ruined {
                s.census = None;
                s.hinterland = 0;
                if s.reach_m == 0. {
                    s.reach_m = 4_000.;
                }
                s.development = 0.05;
                continue;
            }
            let offers = s.functions.len() as f64;
            let floor = match s.order {
                Order::Camp => 150.,
                Order::Village => 80.,
                _ => 400.,
            };
            let census = s
                .census
                .map_or(
                    drawn.people[k] * (1. + 0.15 * (offers - 1.).max(0.)),
                    |fixed| fixed as f64,
                )
                .max(floor);
            s.census = Some(census.round() as u64);
            s.hinterland = drawn.hinterland[k].round() as u64;
            if drawn.area[k] > 0. {
                s.reach_m = (drawn.area[k] / std::f64::consts::PI).sqrt();
            } else if s.reach_m == 0. {
                s.reach_m = s.order.spacing_m() * 0.5;
            }
            s.development = (census.log10() / 6.2).clamp(0.05, 1.);
        }
        self.out.market = drawn.market;
        self.communities();
        self.footprints()?;
        Ok(())
    }
    /// The places of order `o` and above divide the land within their order's reach by
    /// travel; each draws its order's share of the folk of its part, its hinterland the
    /// part of the lowest order it serves.
    fn serve(&self, o: Order, drawn: &mut Drawn) {
        let members: Vec<usize> = (0..self.out.centers.len())
            .filter(|&k| {
                let own = self.out.centers[k].order;
                if o == Order::Camp {
                    own == Order::Camp
                } else {
                    own >= o
                }
            })
            .collect();
        if members.is_empty() {
            return;
        }
        let sources: Vec<(usize, f64)> = members.iter().map(|&k| (self.at[k], 0.)).collect();
        // A place serves the folk within its order's reach, never a whole continent.
        let limit = o.spacing_m() * (1.6 - 1.1 * self.controls.abundance) * 1.2;
        let reach = self.c.reach(&sources, limit, &|l| l.mode != Mode::Door);
        let mut folk = vec![0f64; members.len()];
        let mut area = vec![0f64; members.len()];
        for (i, &cost) in reach.cost.iter().enumerate().filter(|(_, c)| **c <= limit) {
            let Some(m) = reach.holder(i) else { continue };
            folk[m] += self.rural[i];
            area[m] += 1.;
            if o != Order::Camp && drawn.market[i] == u32::MAX && cost.is_finite() {
                drawn.market[i] = members[m] as u32;
            }
        }
        let urbanize = 0.4 + 1.2 * self.controls.urbanization;
        let weight = if o >= Order::City {
            0.5 + self.controls.concentration
        } else {
            1.
        };
        for (m, &k) in members.iter().enumerate() {
            let u = self
                .cultures_ix
                .at(self.out.centers[k].center)
                .ok()
                .flatten()
                .map_or(0.1, |h| h.people.ways.urbanism);
            drawn.people[k] += o.draw() * u * urbanize * weight * folk[m];
            if drawn.hinterland[k] == 0. {
                drawn.hinterland[k] = folk[m];
                drawn.area[k] = area[m] * self.c.s.m.area();
            }
        }
    }
    /// Each place lies in the reach of the nearest place of the next order up.
    fn parents(&mut self) {
        let n = self.out.centers.len();
        for k in 0..n {
            let o = self.out.centers[k].order;
            if self.out.centers[k].satellite_of.is_some() {
                continue;
            }
            let above: Vec<usize> = (0..n).filter(|&j| self.out.centers[j].order > o).collect();
            let best = above
                .into_iter()
                .min_by(|&a, &b| {
                    dist(self.out.centers[a].center, self.out.centers[k].center).total_cmp(&dist(
                        self.out.centers[b].center,
                        self.out.centers[k].center,
                    ))
                })
                .map(|j| self.out.centers[j].id);
            self.out.centers[k].satellite_of = best;
        }
    }
    /// The peoples and faiths of a place: those of the ground it draws on, and more
    /// mixed the larger and more open to the sea it is.
    fn communities(&mut self) {
        for (k, s) in self.out.centers.iter_mut().enumerate() {
            let i = self.at[k];
            let mut peoples: BTreeMap<Id, f64> = BTreeMap::new();
            let mut faiths: BTreeMap<Id, f64> = BTreeMap::new();
            let cells = std::iter::once(i).chain(self.c.links(i).iter().map(|l| l.to as usize));
            for j in cells {
                let Some(demo) = self
                    .cultures_ix
                    .demographics_at(self.c.point(j))
                    .ok()
                    .flatten()
                else {
                    continue;
                };
                for (folk, share) in &demo.cultures {
                    *peoples.entry(folk.id).or_default() += *share;
                }
                for (faith, share) in &demo.faiths {
                    *faiths.entry(faith.id).or_default() += *share;
                }
            }
            // A great place draws folk from far off: its own people's ground holds less of it.
            let open = (s.development * 0.25
                + if s.functions.contains(&SettlementRole::Port) {
                    0.1
                } else {
                    0.
                })
            .min(0.4);
            let total: f64 = peoples.values().sum::<f64>().max(1e-9);
            let mut list: Vec<(Id, f64)> = peoples
                .into_iter()
                .map(|(id, v)| (id, v / total * (1. - open)))
                .collect();
            list.sort_by(|a, b| b.1.total_cmp(&a.1));
            list.truncate(4);
            if open > 0.05 {
                if let Some(other) = self
                    .cultures
                    .folk
                    .iter()
                    .filter(|f| {
                        f.rank == FolkRank::People && !list.iter().any(|(id, _)| *id == f.id)
                    })
                    .min_by(|a, b| dist(a.origin, s.center).total_cmp(&dist(b.origin, s.center)))
                {
                    list.push((other.id, open));
                }
            }
            let sum: f64 = list.iter().map(|v| v.1).sum::<f64>().max(1e-9);
            list.iter_mut()
                .for_each(|v| v.1 = (v.1 / sum * 100.).round() / 100.);
            let ftotal: f64 = faiths.values().sum::<f64>().max(1e-9);
            let mut flist: Vec<(Id, f64)> = faiths
                .into_iter()
                .map(|(id, v)| (id, (v / ftotal * 100.).round() / 100.))
                .collect();
            flist.sort_by(|a, b| b.1.total_cmp(&a.1));
            let mut tongues: BTreeMap<Id, f64> = BTreeMap::new();
            for (id, share) in &list {
                if let Some(f) = self.cultures.get_folk(*id) {
                    *tongues.entry(f.family).or_default() += share;
                }
            }
            let mut tongues: Vec<(Id, f64)> = tongues.into_iter().collect();
            tongues.sort_by(|a, b| b.1.total_cmp(&a.1));
            s.community = Community {
                peoples: list,
                faiths: flist,
                tongues,
            };
        }
    }
    /// Built ground from people: the area grows as the people to the three-quarter
    /// power, denser as a place grows, between the amorphous two-thirds of small
    /// places and the networked five-sixths of great ones (Ortman, Lobo).
    fn footprints(&mut self) -> Result<(), String> {
        for k in 0..self.out.centers.len() {
            if !matches!(self.out.centers[k].envelope, Geometry::Point { .. }) {
                continue;
            }
            let s = &self.out.centers[k];
            let census = s.census.unwrap_or(400) as f64;
            let ways = self
                .cultures_ix
                .at(s.center)
                .ok()
                .flatten()
                .map(|h| h.people.ways.clone());
            let build = match ways.as_ref().map(|w| w.building) {
                Some(super::peoples::Building::Stone | super::peoples::Building::Earth) => 1.2,
                Some(super::peoples::Building::Hide) => 0.3,
                Some(super::peoples::Building::Living) => 0.6,
                _ => 0.9,
            };
            let density_ha = (32.
                * (census / 5_000.).powf(0.25)
                * build
                * (0.7 + 0.6 * self.controls.compactness))
                .clamp(6., 260.);
            let radius = (census / density_ha * 1e4 / std::f64::consts::PI)
                .sqrt()
                .max(60.);
            let envelope = envelope(
                self.d,
                self.draw,
                s.id,
                s.center,
                radius,
                self.controls.compactness,
            )?;
            self.out.centers[k].envelope = envelope;
        }
        Ok(())
    }
    fn finish(self) -> Settlements {
        self.out
    }
}
/// What the places draw from the land: each place's people, the folk and the square
/// metres of its hinterland, and the place each station's folk go to market at.
struct Drawn {
    people: Vec<f64>,
    hinterland: Vec<f64>,
    area: Vec<f64>,
    market: Vec<u32>,
}
/// A function a site offers a town, its weight, and the record that shows it.
type SiteOffer = (SettlementRole, f64, Option<Id>);
/// The sites of each craft's medium its town stands at, and the function it serves.
const CRAFT_SITES: [(Craft, &[LandscapeKind], SettlementRole); 6] = [
    (
        Craft::Fire,
        &[LandscapeKind::ActiveVein, LandscapeKind::CoreGravel],
        SettlementRole::Forge,
    ),
    (
        Craft::Aurora,
        &[LandscapeKind::ChargedIce, LandscapeKind::MeltLine],
        SettlementRole::Archive,
    ),
    (
        Craft::Pressure,
        &[LandscapeKind::FogCoast, LandscapeKind::ShelteredWake],
        SettlementRole::Sounding,
    ),
    (
        Craft::Salt,
        &[LandscapeKind::SaltPan, LandscapeKind::Sabkha],
        SettlementRole::OathCourt,
    ),
    (
        Craft::Greenwood,
        &[LandscapeKind::WellMeadow, LandscapeKind::OasisChain],
        SettlementRole::Grove,
    ),
    (
        Craft::Veil,
        &[LandscapeKind::Door],
        SettlementRole::DoorPort,
    ),
];
const CRAFT_OF_DEVOTION: [(super::peoples::Devotion, Craft); 6] = [
    (super::peoples::Devotion::Hearth, Craft::Fire),
    (super::peoples::Devotion::Memory, Craft::Aurora),
    (super::peoples::Devotion::Deep, Craft::Pressure),
    (super::peoples::Devotion::Witness, Craft::Salt),
    (super::peoples::Devotion::Grove, Craft::Greenwood),
    (super::peoples::Devotion::Threshold, Craft::Veil),
];
fn founding(role: SettlementRole, o: Order) -> String {
    let why = match role {
        SettlementRole::Market => "a market for the country around it",
        SettlementRole::Port => "a sheltered harbour",
        SettlementRole::RiverPort => "a landing on a navigable river",
        SettlementRole::Crossing => "a crossing of a river too deep to wade",
        SettlementRole::Pass => "the col a road climbs over",
        SettlementRole::Mining => "a vein or quarry worked nearby",
        SettlementRole::Fishing => "rich fishing grounds",
        SettlementRole::Farming => "good fields",
        SettlementRole::Herding => "water and winter grazing for the herds",
        SettlementRole::Sanctuary => "a holy place of its faith",
        SettlementRole::Stronghold => "high ground over a mixed frontier",
        SettlementRole::Forge => "Fire's veins its hearth-keepers work",
        SettlementRole::Archive => "charged ice its readers keep",
        SettlementRole::Sounding => "a Pressure coast its divers sound",
        SettlementRole::OathCourt => "a Salt pan its rakers tend",
        SettlementRole::Grove => "living Greenwood its tenders keep",
        SettlementRole::DoorPort => "a Veil door its keepers house",
        SettlementRole::Camp => "the seasonal round of a moving people",
    };
    let size = match o {
        Order::Metropolis => "A great city",
        Order::City => "A city",
        Order::Town => "A town",
        Order::MarketTown => "A market town",
        Order::Village => "A village",
        Order::Camp => "A camp",
    };
    format!("{size} grown on {why}")
}
/// A place's built ground: a ragged ring of `radius` about `p`, pressed in by steep
/// ground and kept off rivers and the sea.
fn envelope(
    d: &Domain<'_>,
    draw: Chance,
    id: Id,
    p: Point,
    radius: f64,
    compactness: f64,
) -> Result<Geometry, String> {
    let local = draw.about(&id.to_bytes());
    let orientation = local.unit([0., 4.]) * TAU;
    let base_height = (d.height)(p)?;
    let mut ring = Vec::new();
    for k in 0..20 {
        let angle = TAU * k as f64 / 20.;
        let axis = 1. + (angle - orientation).cos().powi(2) * (1. - compactness);
        let probe = offset(p, angle, radius);
        let grade = (((d.height)(probe)? - base_height).abs() / radius).min(1.);
        let distance =
            radius * local.between([k as f64, 3.], [0.75, 1.2]) * axis / (1. + 4. * grade);
        ring.push(Position::XY(offset(p, angle, distance)));
    }
    ring.push(ring[0]);
    let patch = Geometry::Polygon {
        coordinates: vec![ring],
    };
    let fallback = || {
        let r = radius.min(200.) * 0.5;
        Geometry::Polygon {
            coordinates: vec![(0..=8)
                .map(|k| Position::XY(offset(p, TAU * (k % 8) as f64 / 8., r)))
                .collect()],
        }
    };
    Ok(match d.workable(&patch)? {
        Some(g) => choose_piece(d, g, p)?.unwrap_or_else(fallback),
        None => fallback(),
    })
}
fn request_ok(d: &Domain<'_>, p: Point, condition: &Siting) -> Result<bool, String> {
    match *condition {
        Siting::Anywhere => Ok(true),
        Siting::Mouth => Ok(d
            .inputs
            .rivers
            .iter()
            .filter_map(|r| r.outlet)
            .any(|q| dist(p, q) < (d.reach() * 0.015).clamp(400., 15_000.))),
        Siting::BetweenRivers {
            first,
            second,
            radius_m,
        } => {
            if first == second || radius_m <= 0. {
                return Ok(false);
            }
            let mut vectors = Vec::new();
            for id in [first, second] {
                let Some(r) = d.inputs.rivers.iter().find(|r| r.id == id) else {
                    return Ok(false);
                };
                let q = xy(d.kernel.nearest_points(&point(p), &r.geometry)?[1]);
                if dist(p, q) > radius_m {
                    return Ok(false);
                }
                vectors.push([q[0] - p[0], q[1] - p[1]]);
            }
            Ok(vectors[0][0] * vectors[1][0] + vectors[0][1] * vectors[1][1] < 0.)
        }
    }
}
