//! The places that make a country worth travelling: each kept for a purpose by those
//! who need it. A market town keeps a market hall and a port a harbour; country folk lay
//! their dead by their people's rite; a worked vein or face is a mine or a quarry;
//! roads have waystations a day apart; a faith keeps a temple at its greatest seat and
//! sanctuaries where pilgrims go; great towns keep academies; each craft's town keeps
//! its hall: a forge-hall, an ice archive, a sounding station, an oath court, a healing
//! spring, a door house. Powers keep palaces at their seats and fortresses where their
//! ground is contested or a road tops a col, and where rivals' claims meet, battles were
//! fought and their dead lie. Where a people was overrun, the ruins of its towns remain.
//! The greatest places hold great works whose ground allows them.
use super::country::{Country, Mode};
use super::peoples::{Cultures, Rite};
use super::*;
use crate::crafts::LandscapeKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceKind {
    Harbor,
    Quarry,
    Mine,
    Sanctuary,
    Temple,
    Waystation,
    MarketHall,
    FerryLanding,
    BurialGround,
    Academy,
    ForgeHall,
    IceArchive,
    SoundingStation,
    OathCourt,
    HealingSpring,
    DoorHouse,
    Palace,
    Fortress,
    Battlefield,
    Ruin,
    GreatWork,
    Dam,
}
impl PlaceKind {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Harbor => "harbor",
            Self::Quarry => "quarry",
            Self::Mine => "mine",
            Self::Sanctuary => "sanctuary",
            Self::Temple => "temple",
            Self::Waystation => "waystation",
            Self::MarketHall => "market-hall",
            Self::FerryLanding => "ferry-landing",
            Self::BurialGround => "burial-ground",
            Self::Academy => "academy",
            Self::ForgeHall => "forge-hall",
            Self::IceArchive => "ice-archive",
            Self::SoundingStation => "sounding-station",
            Self::OathCourt => "oath-court",
            Self::HealingSpring => "healing-spring",
            Self::DoorHouse => "door-house",
            Self::Palace => "palace",
            Self::Fortress => "fortress",
            Self::Battlefield => "battlefield",
            Self::Ruin => "ruin",
            Self::GreatWork => "great-work",
            Self::Dam => "dam",
        }
    }
    /// The layer the place is shown on: a ruin is a settlement that was.
    fn layer(self) -> &'static str {
        if self == Self::Ruin {
            "settlements"
        } else {
            "landmarks"
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Place {
    pub id: Id,
    pub kind: PlaceKind,
    pub center: Point,
    pub geometry: Geometry,
    pub sponsor: Id,
    pub settlement: Id,
    pub purpose: String,
    pub evidence: Vec<Id>,
    pub access: Option<Id>,
    pub condition: f64,
    pub name: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RegionalPlaces {
    pub sites: Vec<Place>,
    #[serde(default)]
    pub dams: Vec<DamWork>,
    #[serde(default)]
    pub earthworks: Vec<crate::hydrology::Amendment>,
    #[serde(default)]
    pub mass_burials: Vec<MassBurial>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlaceRequest {
    pub settlement: Id,
    pub kind: PlaceKind,
    pub name: String,
    pub near: Option<Point>,
    pub within_m: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlaceControls {
    /// More of the places their purposes allow toward one.
    pub density: f64,
    /// Fewer great works toward one.
    pub rarity: f64,
    /// Larger grounds toward one.
    pub scale: f64,
    /// Better kept toward one.
    pub condition: f64,
    pub requests: Vec<PlaceRequest>,
    pub pins: Vec<Place>,
    pub works: WorksControls,
    pub mass_burials: Vec<MassBurial>,
}
impl Default for PlaceControls {
    fn default() -> Self {
        Self {
            density: 0.5,
            rarity: 0.5,
            scale: 0.4,
            condition: 0.7,
            requests: vec![],
            pins: vec![],
            works: WorksControls::default(),
            mass_burials: vec![],
        }
    }
}
/// What a place is called after its word, where its kind's own word would not say:
/// a great work by what it is, a seat of power by its form.
fn title(p: &Place) -> Option<&'static str> {
    let purpose = p.purpose.as_str();
    let by = |pairs: &[(&str, &'static str)]| {
        pairs
            .iter()
            .find(|(k, _)| purpose.contains(k))
            .map(|(_, t)| *t)
    };
    match p.kind {
        PlaceKind::GreatWork => by(&[
            ("palace", "Palace"),
            ("carved", "Face"),
            ("shipyard", "Fleet Cradle"),
            ("mole", "Mole"),
            ("ice library", "Ice Library"),
            ("oath court", "Oath Court"),
            ("root parliament", "Root Parliament"),
            ("two doors", "House of Two Doors"),
            ("sounding", "Soundings"),
            ("lake sanctuary", "Lake Sanctuary"),
            ("flood-court", "Flood Stair"),
            ("great temple", "Great Temple"),
            ("walls", "Walls"),
        ]),
        PlaceKind::Palace => by(&[
            ("royal", "Palace"),
            ("council", "Council Hall"),
            ("merchants", "Merchants' Hall"),
            ("temple", "Temple Court"),
            ("khan", "Court"),
            ("chief", "Hall"),
        ]),
        PlaceKind::BurialGround => by(&[
            ("burning", "Burning Ground"),
            ("salt", "Barrows"),
            ("ice tombs", "Ice Tombs"),
            ("high ground", "Sky Field"),
        ]),
        _ => None,
    }
}
/// The hall a craft's town keeps at the site of its medium.
struct Hall {
    role: SettlementRole,
    kind: PlaceKind,
    media: &'static [LandscapeKind],
    craft: crate::crafts::Craft,
    purpose: &'static str,
}
const HALLS: [Hall; 6] = [
    Hall {
        role: SettlementRole::Forge,
        kind: PlaceKind::ForgeHall,
        media: &[LandscapeKind::ActiveVein, LandscapeKind::CoreGravel],
        craft: crate::crafts::Craft::Fire,
        purpose: "forges banked on live cores",
    },
    Hall {
        role: SettlementRole::Archive,
        kind: PlaceKind::IceArchive,
        media: &[LandscapeKind::ChargedIce, LandscapeKind::MeltLine],
        craft: crate::crafts::Craft::Aurora,
        purpose: "an archive of the past held in charged ice, and its copyists",
    },
    Hall {
        role: SettlementRole::Sounding,
        kind: PlaceKind::SoundingStation,
        media: &[LandscapeKind::FogCoast, LandscapeKind::ShelteredWake],
        craft: crate::crafts::Craft::Pressure,
        purpose: "divers' sounding station and its news exchange",
    },
    Hall {
        role: SettlementRole::OathCourt,
        kind: PlaceKind::OathCourt,
        media: &[LandscapeKind::SaltPan, LandscapeKind::Sabkha],
        craft: crate::crafts::Craft::Salt,
        purpose: "an oath court on tended pans, and its witnesses",
    },
    Hall {
        role: SettlementRole::Grove,
        kind: PlaceKind::HealingSpring,
        media: &[LandscapeKind::WellMeadow, LandscapeKind::OasisChain],
        craft: crate::crafts::Craft::Greenwood,
        purpose: "a healing spring its tenders keep",
    },
    Hall {
        role: SettlementRole::DoorPort,
        kind: PlaceKind::DoorHouse,
        media: &[LandscapeKind::Door],
        craft: crate::crafts::Craft::Veil,
        purpose: "the door house its keepers guard, with hostels on both approaches",
    },
];
/// The great works a town's functions call for, and how readily each is built.
const WORKS: [(SettlementRole, &str, f64); 7] = [
    (
        SettlementRole::Port,
        "the fleet cradle, a shipyard on protected water",
        1.2,
    ),
    (
        SettlementRole::Port,
        "a great mole and lighthouse guarding the harbour",
        1.,
    ),
    (SettlementRole::Archive, "the great ice library", 2.),
    (
        SettlementRole::OathCourt,
        "the salt oath court of the realm",
        2.,
    ),
    (
        SettlementRole::Grove,
        "a root parliament over linked springs",
        2.,
    ),
    (SettlementRole::DoorPort, "the guest house of two doors", 2.),
    (
        SettlementRole::Sounding,
        "sounding stations along the deep channel",
        1.5,
    ),
];
/// Metres of road between waystations: a day's travel.
const DAY_M: f64 = 35_000.;
impl RegionalPlaces {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.sites
            .iter()
            .map(|p| {
                feature(p.id, p.kind.layer(), p.kind.kind(), p.geometry.clone(), json!({
                    "settlement": p.settlement, "sponsor": p.sponsor, "purpose": p.purpose, "access": p.access,
                    "evidence": p.evidence, "condition": (p.condition * 100.).round() / 100., "name": p.name,
                    "title": title(p),
                }))
            })
            .collect()
    }
    /// The places that may stand out from their kind: weighed by the place they serve.
    pub fn instances(&self, settlements: &Settlements) -> Vec<crate::prominence::Instance> {
        self.sites
            .iter()
            .filter(|p| {
                matches!(
                    p.kind,
                    PlaceKind::GreatWork
                        | PlaceKind::Temple
                        | PlaceKind::Palace
                        | PlaceKind::Academy
                )
            })
            .map(|p| crate::prominence::Instance {
                id: p.id,
                layer: p.kind.layer().into(),
                kind: p.kind.kind().into(),
                class: None,
                at: p.center,
                salience: settlements
                    .centers
                    .iter()
                    .find(|s| s.id == p.settlement)
                    .and_then(|s| s.census)
                    .unwrap_or(0) as f64,
            })
            .collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        c: &Country<'_>,
        up: &Upstream<'_>,
        seed: u64,
        controls: &PlaceControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.density,
            controls.rarity,
            controls.scale,
            controls.condition,
        ])?;
        for request in &controls.requests {
            if !up
                .get::<Settlements>()?
                .centers
                .iter()
                .any(|s| s.id == request.settlement)
            {
                return Err("A regional work needs an existing sponsoring settlement".into());
            }
        }
        let cultures: &Cultures = up.get()?;
        let cultures_ix = cultures.lookup(d.kernel)?;
        let mut b = Founding {
            d,
            c,
            s: up.get()?,
            e: up.get()?,
            cultures_ix,
            realms: up.get()?,
            ways: up.get()?,
            controls,
            draw: Chance::for_seed(seed, "regional places"),
            seed,
            sites: vec![],
            seen: BTreeSet::new(),
            burials: vec![],
        };
        for site in controls
            .pins
            .iter()
            .chain(parent.into_iter().flat_map(|p| &p.sites))
        {
            if !b.seen.insert(site.id) {
                continue;
            }
            if let Some(geometry) = d.capture(&site.geometry)? {
                b.sites.push(Place {
                    geometry,
                    center: d.point_in_chart(site.center),
                    ..site.clone()
                });
            }
        }
        for town in &b.s.centers {
            b.town(town)?;
        }
        b.doors()?;
        b.waystations()?;
        b.powers()?;
        b.battles()?;
        b.ruins()?;
        b.requests()?;
        let burials = std::mem::take(&mut b.burials);
        let mut result = Self {
            sites: b.sites,
            ..Self::default()
        };
        if let Some(parent) = parent {
            result.inherit_works(d, parent)?;
        }
        result.mass_burials.extend(burials);
        result.bind_burials(d, b.s, &controls.mass_burials)?;
        Ok(result)
    }
}
/// The working state of a map's places as they are founded.
struct Founding<'a, 'b> {
    d: &'a Domain<'b>,
    c: &'a Country<'b>,
    s: &'a Settlements,
    e: &'a Economy,
    cultures_ix: super::peoples::CultureLookup<'a>,
    realms: &'a Realms,
    ways: &'a RegionalWays,
    controls: &'a PlaceControls,
    draw: Chance,
    seed: u64,
    sites: Vec<Place>,
    seen: BTreeSet<Id>,
    burials: Vec<MassBurial>,
}
/// Who keeps a place, why, and what shows it belongs where it stands.
struct Keeper<'p> {
    sponsor: Id,
    purpose: &'p str,
    evidence: Vec<Id>,
}
fn kept(sponsor: Id, purpose: &str, evidence: Vec<Id>) -> Keeper<'_> {
    Keeper {
        sponsor,
        purpose,
        evidence,
    }
}
impl PlaceKind {
    /// Metres across the ground of a place of this kind serving `town`: halls and courts
    /// grow with the town they serve, works and fields of battle by their own measure.
    fn extent(self, town: &Settlement) -> f64 {
        let size = (town.census.unwrap_or(500) as f64).sqrt();
        match self {
            Self::Harbor => 5. * size,
            Self::Sanctuary => 6. * size,
            Self::MarketHall | Self::GreatWork => 4. * size,
            Self::Temple | Self::Palace => 3. * size,
            Self::Fortress => 2.5 * size,
            Self::Academy | Self::FerryLanding | Self::BurialGround => 2. * size,
            Self::ForgeHall
            | Self::IceArchive
            | Self::SoundingStation
            | Self::OathCourt
            | Self::HealingSpring => 2. * size,
            Self::Quarry | Self::Mine | Self::Dam => 400.,
            Self::DoorHouse => 300.,
            Self::Waystation => 150.,
            Self::Battlefield => 2_500.,
            Self::Ruin => 1_200.,
        }
    }
}
impl Founding<'_, '_> {
    /// Add a place of `kind` at `p` for `town`, unless one of the same identity is
    /// already there.
    fn add(
        &mut self,
        kind: PlaceKind,
        town: &Settlement,
        p: Point,
        keeper: Keeper<'_>,
    ) -> Result<(), String> {
        let Keeper {
            sponsor,
            purpose,
            evidence,
        } = keeper;
        let id = child(town.id, &format!("place {kind:?} {:?}", evidence.first()));
        if !self.seen.insert(id) {
            return Ok(());
        }
        let local = self.draw.about(&id.to_bytes());
        let size = kind.extent(town) * (0.5 + self.controls.scale);
        let shape = crate::continents::lobe(
            p,
            [size, size * 0.6],
            local.unit([0., 5.]) * std::f64::consts::TAU,
            self.seed,
            0.16,
        );
        let Some(geometry) = self.d.clip_area(&shape)? else {
            self.seen.remove(&id);
            return Ok(());
        };
        let access = self
            .ways
            .segments
            .iter()
            .filter(|w| w.from == town.id || w.to == town.id)
            .max_by(|a, b| a.use_weight.total_cmp(&b.use_weight))
            .map(|w| w.id);
        self.sites.push(Place {
            id,
            kind,
            center: p,
            geometry,
            sponsor,
            settlement: town.id,
            purpose: purpose.into(),
            evidence,
            access,
            condition: (self.controls.condition + 0.3 * local.signed([0., 8.])).clamp(0.05, 1.),
            name: None,
        });
        Ok(())
    }
    fn realm_of(&self, town: &Settlement) -> Option<&Polity> {
        self.realms
            .polities
            .iter()
            .find(|r| r.controlled.contains(&town.id))
    }
    /// The places a town keeps for what it does.
    fn town(&mut self, town: &Settlement) -> Result<(), String> {
        let c = self.c;
        let Some(i) = c.station(town.center) else {
            return Ok(());
        };
        // A world map shows a city's everyday places, a region's a town's.
        let shown = if self.d.detail == Detail::World {
            Order::City
        } else {
            Order::Town
        };
        let big = town.order >= shown.max(Order::Town);
        let livelihood = self.e.livelihood(town.id);
        if big
            && town.functions.contains(&SettlementRole::Market)
            && livelihood.is_some_and(|l| !l.exports.is_empty() || !l.imports.is_empty())
        {
            self.add(
                PlaceKind::MarketHall,
                town,
                town.center,
                kept(town.id, "market hall and warehouses", vec![town.id]),
            )?;
        }
        if town.order >= shown {
            self.burial(town)?;
        }
        self.passage(town, i)?;
        self.worked(town)?;
        self.crafts(town, i)?;
        self.faith(town)?;
        let capital = self.realms.polities.iter().any(|r| r.capital == town.id);
        if town.order >= Order::City
            && (town.functions.contains(&SettlementRole::Archive)
                || capital
                || town.census.unwrap_or(0) > 60_000)
        {
            self.add(
                PlaceKind::Academy,
                town,
                town.center,
                kept(town.id, "an academy of learning", vec![town.id]),
            )?;
        }
        self.great_works(town, i)
    }
    /// The places a town keeps for those passing through and by: its harbour, a ferry
    /// landing on a crossing nearby, and a stronghold over a col or a mixed frontier.
    fn passage(&mut self, town: &Settlement, i: usize) -> Result<(), String> {
        let c = self.c;
        let sponsor = self.realm_of(town).map_or(town.id, |r| r.id);
        if town.functions.contains(&SettlementRole::Port) {
            let shore = c
                .links(i)
                .iter()
                .map(|l| l.to as usize)
                .find(|&j| c.sea(j))
                .map_or(town.center, |j| {
                    let (a, b) = (town.center, c.point(j));
                    [0.6 * a[0] + 0.4 * b[0], 0.6 * a[1] + 0.4 * b[1]]
                });
            self.add(
                PlaceKind::Harbor,
                town,
                shore,
                kept(sponsor, "harbour and quays", vec![town.id]),
            )?;
        }
        let ferry = self
            .ways
            .segments
            .iter()
            .flat_map(|w| &w.crossings)
            .find(|x| x.ferry && dist(x.point, town.center) < town.reach_m * 0.3)
            .map(|x| (x.point, x.water));
        if let Some((p, water)) = ferry {
            self.add(
                PlaceKind::FerryLanding,
                town,
                p,
                kept(sponsor, "ferry landing and waiting ground", vec![water]),
            )?;
        }
        if town.functions.contains(&SettlementRole::Stronghold)
            || town.functions.contains(&SettlementRole::Pass)
        {
            self.add(
                PlaceKind::Fortress,
                town,
                town.center,
                kept(sponsor, "a stronghold over the approaches", vec![town.id]),
            )?;
        }
        Ok(())
    }
    /// A faith keeps a sanctuary where pilgrims come and its first temple at its
    /// greatest seat.
    fn faith(&mut self, town: &Settlement) -> Result<(), String> {
        let Some(f) = town.community.faiths.first().map(|f| f.0) else {
            return Ok(());
        };
        if town.functions.contains(&SettlementRole::Sanctuary) {
            self.add(
                PlaceKind::Sanctuary,
                town,
                town.center,
                kept(f, "a holy place pilgrims come to", vec![f]),
            )?;
        }
        let greatest = self
            .s
            .centers
            .iter()
            .filter(|s| s.community.faiths.first().is_some_and(|g| g.0 == f))
            .max_by_key(|s| s.census.unwrap_or(0))
            .map(|s| s.id);
        if greatest == Some(town.id) {
            self.add(
                PlaceKind::Temple,
                town,
                town.center,
                kept(f, "the first temple of its faith", vec![f]),
            )?;
        }
        Ok(())
    }
    /// A town's dead, laid by its people's rite at the edge of its ground.
    fn burial(&mut self, town: &Settlement) -> Result<(), String> {
        if town.order < Order::MarketTown {
            return Ok(());
        }
        let Some(here) = self.cultures_ix.at(town.center)? else {
            return Ok(());
        };
        let rite = here.people.ways.rite;
        let purpose = match rite {
            Rite::Burial => "burial ground",
            Rite::Pyre => "burning ground",
            Rite::Salt => "salt barrows tended by rakers",
            Rite::Ice => "ice tombs the readers keep",
            Rite::Exposure => "high ground where the dead are laid out",
        };
        let edge = match self.d.kernel.boundary(&town.envelope)? {
            Some(b) => xy(self.d.kernel.nearest_points(&point(town.center), &b)?[1]),
            None => town.center,
        };
        let faith = town.community.faiths.first().map_or(town.id, |f| f.0);
        self.add(
            PlaceKind::BurialGround,
            town,
            edge,
            kept(faith, purpose, vec![faith]),
        )?;
        // Salt rites keep brine on their barrows: the dead there feed the Salt.
        if rite == Rite::Salt {
            if let Some(site) = self
                .sites
                .last()
                .filter(|s| s.kind == PlaceKind::BurialGround)
            {
                let id = child(site.id, "salt barrows");
                self.burials.push(MassBurial {
                    id,
                    settlement: town.id,
                    name: None,
                    geometry: site.geometry.clone(),
                    strength: 0.3,
                });
                let n = self.sites.len() - 1;
                self.sites[n].evidence.push(id);
            }
        }
        Ok(())
    }
    /// The veins and faces a town works for the goods it sends out or uses.
    fn worked(&mut self, town: &Settlement) -> Result<(), String> {
        let c = self.c;
        let reach = town.reach_m.max(c.spacing());
        let mut found: Vec<(super::country::Deposit, Point)> = vec![];
        for d in &c.deposits {
            let p = c.point(d.station);
            if dist(p, town.center) > reach || d.value < 0.15 {
                continue;
            }
            if self.s.market_at(p).is_some_and(|s| s.id != town.id) {
                continue;
            }
            found.push((d.clone(), p));
        }
        found.sort_by(|a, b| b.0.value.total_cmp(&a.0.value));
        for (dep, p) in found
            .into_iter()
            .take(1 + (self.controls.density * 3.) as usize)
        {
            use crate::ecology::{Commodity, ResourceKind};
            let (kind, purpose) = match (dep.kind, dep.commodity) {
                (
                    _,
                    Some(
                        Commodity::Iron
                        | Commodity::BaseMetal
                        | Commodity::PreciousMetal
                        | Commodity::Gems,
                    ),
                )
                | (ResourceKind::MineralVein | ResourceKind::Placer, _) => {
                    (PlaceKind::Mine, "mine and spoil ground")
                }
                (
                    _,
                    Some(
                        Commodity::BuildingStone
                        | Commodity::Clay
                        | Commodity::SandGravel
                        | Commodity::Salt,
                    ),
                )
                | (ResourceKind::Quarry | ResourceKind::Clay | ResourceKind::Evaporite, _) => {
                    (PlaceKind::Quarry, "extraction face and loading ground")
                }
                _ => continue,
            };
            let sponsor = self.realm_of(town).map_or(town.id, |r| r.id);
            self.add(kind, town, p, kept(sponsor, purpose, vec![dep.id]))?;
        }
        Ok(())
    }
    /// The hall a craft's town keeps at the site of its medium.
    fn crafts(&mut self, town: &Settlement, i: usize) -> Result<(), String> {
        let c = self.c;
        for hall in HALLS.iter().filter(|h| town.functions.contains(&h.role)) {
            let slot = super::country::craft_slot(hall.craft);
            let site = std::iter::once(i)
                .chain(c.links(i).iter().map(|l| l.to as usize))
                .find(|&j| c.landscape[j][slot].is_some_and(|k| hall.media.contains(&k)))
                .unwrap_or(i);
            let p = if site == i {
                town.center
            } else {
                c.point(site)
            };
            self.add(
                hall.kind,
                town,
                p,
                kept(town.id, hall.purpose, vec![town.id]),
            )?;
        }
        Ok(())
    }
    /// The great works of a great place: as many as its size bears, each of a kind its
    /// ground, its people and its powers allow.
    fn great_works(&mut self, town: &Settlement, i: usize) -> Result<(), String> {
        let census = town.census.unwrap_or(0) as f64;
        let expected = (census / 250_000.).powf(0.8) * (1.3 - self.controls.rarity);
        let local = self.draw.about(&town.id.to_bytes());
        let count = (expected + local.unit([9., 0.]) - 0.5).round().max(0.) as usize;
        if count == 0 {
            return Ok(());
        }
        let mut options = self.works_for(town, i);
        for n in 0..count.min(options.len()) {
            let weights: Vec<f64> = options.iter().map(|o| o.1).collect();
            let Some(k) = crate::chance::ticket(local.unit([10., n as f64]), &weights) else {
                break;
            };
            let (purpose, _) = options.remove(k);
            let p = offset(
                town.center,
                local.unit([11., n as f64]) * std::f64::consts::TAU,
                town.reach_m.min(3_000.) * 0.3,
            );
            self.add(
                PlaceKind::GreatWork,
                town,
                p,
                kept(
                    town.id,
                    purpose,
                    vec![town.id, Id::v5(town.id, purpose.as_bytes())],
                ),
            )?;
        }
        Ok(())
    }
    /// The great works a town's ground, functions, people and power allow, each with
    /// how readily it is built there.
    fn works_for(&self, town: &Settlement, i: usize) -> Vec<(&'static str, f64)> {
        let c = self.c;
        let capital = self.realms.polities.iter().any(|r| r.capital == town.id);
        let stone = self
            .cultures_ix
            .at(town.center)
            .ok()
            .flatten()
            .is_some_and(|h| {
                matches!(
                    h.people.ways.building,
                    super::peoples::Building::Stone | super::peoples::Building::Earth
                )
            });
        let relief = c
            .links(i)
            .iter()
            .map(|l| c.height(l.to as usize) - c.height(i))
            .fold(0., f64::max);
        let lake = c
            .links(i)
            .iter()
            .any(|l| l.mode == Mode::River && !c.land(l.to as usize));
        let mut options: Vec<(&'static str, f64)> = WORKS
            .iter()
            .filter(|w| town.functions.contains(&w.0))
            .map(|w| (w.1, w.2))
            .collect();
        let conditions = [
            (capital, "a palace of the court", 2.),
            (
                stone && relief > 150.,
                "a face carved into the cliffs above the city",
                1.,
            ),
            (
                lake && town.community.faiths.len() >= 2,
                "a lake sanctuary shared by several congregations",
                1.5,
            ),
            (
                c.s.land.floodplain[i],
                "a flood-court stair over the river's plain",
                1.,
            ),
            (true, "a great temple", 0.8),
            (true, "city walls of renown", 0.6),
        ];
        options.extend(conditions.into_iter().filter(|w| w.0).map(|w| (w.1, w.2)));
        options
    }
    /// Every Veil door on ground whose people keep doors has its door house, town or no
    /// town: a door crossed without its keepers' rite is death.
    fn doors(&mut self) -> Result<(), String> {
        let c = self.c;
        for pair in c.doors.clone() {
            for (end, id) in pair.ends.into_iter().zip(pair.ids) {
                let p = c.point(end);
                let keepers = self
                    .cultures_ix
                    .at(p)?
                    .is_some_and(|h| h.people.ways.practises(crate::crafts::Craft::Veil) > 0.);
                let Some(town) = self.s.market_at(p).cloned() else {
                    continue;
                };
                if !keepers {
                    continue;
                }
                let sponsor = self.realms.holder(p).map_or(town.id, |r| r.id);
                self.add(
                    PlaceKind::DoorHouse,
                    &town,
                    p,
                    kept(
                        sponsor,
                        "the door house its keepers guard, with hostels on both approaches",
                        vec![id],
                    ),
                )?;
            }
        }
        Ok(())
    }
    /// Waystations a day apart along the busy roads, away from towns.
    fn waystations(&mut self) -> Result<(), String> {
        let ways: Vec<Way> = self
            .ways
            .segments
            .iter()
            .filter(|w| matches!(w.mode, Passage::Highway | Passage::Road))
            .cloned()
            .collect();
        for w in ways {
            let pts: Vec<Point> = crate::spatial::trace_paths(&w.geometry)
                .into_iter()
                .flatten()
                .map(xy)
                .collect();
            let mut walked = 0.;
            let mut next = DAY_M * (1.5 - self.controls.density);
            for seg in pts.windows(2) {
                let step = dist(seg[0], seg[1]);
                walked += step;
                if walked < next {
                    continue;
                }
                next = walked + DAY_M * (1.5 - self.controls.density);
                let p = seg[1];
                let Some(town) = self
                    .s
                    .centers
                    .iter()
                    .min_by(|a, b| dist(a.center, p).total_cmp(&dist(b.center, p)))
                else {
                    continue;
                };
                if dist(town.center, p) < DAY_M * 0.4 {
                    continue;
                }
                let sponsor = self.realms.holder(p).map_or(town.id, |r| r.id);
                let town = town.clone();
                let id = Id::v5(w.id, &walked.round().to_le_bytes());
                self.add(
                    PlaceKind::Waystation,
                    &town,
                    p,
                    kept(sponsor, "travellers' shelter and stabling", vec![w.id, id]),
                )?;
            }
        }
        Ok(())
    }
    /// A power's seat keeps its court; its form names it.
    fn powers(&mut self) -> Result<(), String> {
        for r in self.realms.polities.clone() {
            let Some(town) = self.s.centers.iter().find(|s| s.id == r.capital).cloned() else {
                continue;
            };
            let purpose = match r.form {
                Form::Kingdom => "the royal palace",
                Form::Confederacy => "the council hall where the towns' delegates meet",
                Form::CityState | Form::League => "the merchants' hall of the city's rulers",
                Form::TempleDomain => "the temple from which the domain is ruled",
                Form::Khanate => "the khan's winter court",
                Form::Chiefdom => "the chief's hall",
            };
            self.add(
                PlaceKind::Palace,
                &town,
                town.center,
                kept(r.id, purpose, vec![r.id]),
            )?;
        }
        Ok(())
    }
    /// Where rivals' ground meets, on the busiest way between them, a battle was fought:
    /// its dead lie there.
    fn battles(&mut self) -> Result<(), String> {
        let realms = self.realms.polities.clone();
        for a in &realms {
            for (b, rel) in &a.relations {
                if *rel != Relation::Rival || a.id > *b {
                    continue;
                }
                let Some(other) = realms.iter().find(|r| r.id == *b) else {
                    continue;
                };
                let contested: Vec<&Settlement> = self
                    .s
                    .centers
                    .iter()
                    .filter(|s| a.contested.contains(&s.id) || other.contested.contains(&s.id))
                    .collect();
                let Some(town) = contested
                    .into_iter()
                    .max_by_key(|s| s.census.unwrap_or(0))
                    .cloned()
                else {
                    continue;
                };
                let local = self.draw.about(&a.id.to_bytes());
                let p = offset(
                    town.center,
                    local.unit([0., 1.]) * std::f64::consts::TAU,
                    town.reach_m.min(20_000.) * 0.5,
                );
                if !self.d.habitable(p)? {
                    continue;
                }
                let n = self.sites.len();
                self.add(
                    PlaceKind::Battlefield,
                    &town,
                    p,
                    kept(
                        a.id,
                        "the field where the rivals' hosts met",
                        vec![a.id, *b],
                    ),
                )?;
                if self.sites.len() > n {
                    let site = &self.sites[n];
                    let id = child(site.id, "the fallen");
                    self.burials.push(MassBurial {
                        id,
                        settlement: town.id,
                        name: None,
                        geometry: site.geometry.clone(),
                        strength: 0.7,
                    });
                    self.sites[n].evidence.push(id);
                }
            }
        }
        Ok(())
    }
    /// Where a people was overrun, the ruins of its towns remain on the best ground it
    /// held, away from the towns that took their place.
    fn ruins(&mut self) -> Result<(), String> {
        let c = self.c;
        let mut lost: BTreeMap<Id, Vec<usize>> = BTreeMap::new();
        for i in 0..c.len() {
            if let Some(f) = c
                .land(i)
                .then(|| self.cultures_ix.at(c.point(i)).ok().flatten())
                .flatten()
                .and_then(|h| h.former)
            {
                lost.entry(f.id).or_default().push(i);
            }
        }
        for (people, cells) in lost {
            let mut ranked: Vec<(usize, f64)> = cells
                .iter()
                .map(|&i| {
                    let ground: f64 = c.capacity[i].iter().map(|v| f64::from(*v)).sum();
                    (
                        i,
                        crate::chance::order(ground, self.draw.unit([i as f64, 70.])),
                    )
                })
                .collect();
            ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
            let wanted = (cells.len() / 40).clamp(1, 4);
            let mut made: Vec<Point> = vec![];
            for (i, _) in ranked {
                if made.len() >= wanted {
                    break;
                }
                let p = c.point(i);
                if made.iter().any(|q| dist(*q, p) < 8. * c.spacing()) {
                    continue;
                }
                let Some(town) = self.s.market_at(p).cloned() else {
                    continue;
                };
                if dist(town.center, p) < 2. * c.spacing().min(20_000.) {
                    continue;
                }
                made.push(p);
                self.add(
                    PlaceKind::Ruin,
                    &town,
                    p,
                    kept(
                        people,
                        "the ruins of a town of an overrun people",
                        vec![people, Id::v5(people, &(i as u64).to_le_bytes())],
                    ),
                )?;
                let n = self.sites.len() - 1;
                self.sites[n].condition = 0.;
            }
        }
        Ok(())
    }
    fn requests(&mut self) -> Result<(), String> {
        for r in &self.controls.requests {
            let Some(town) = self
                .s
                .centers
                .iter()
                .find(|s| s.id == r.settlement)
                .cloned()
            else {
                return Err("A regional work needs an existing sponsoring settlement".into());
            };
            let p = r.near.unwrap_or(town.center);
            let n = self.sites.len();
            self.add(
                r.kind,
                &town,
                p,
                kept(
                    town.id,
                    "a work its people asked for",
                    vec![Id::v5(town.id, r.name.as_bytes())],
                ),
            )?;
            if self.sites.len() == n {
                return Err(format!(
                    "{} has no eligible site, medium or approach at this settlement",
                    r.name
                ));
            }
            self.sites[n].name = Some(r.name.clone());
        }
        Ok(())
    }
}
