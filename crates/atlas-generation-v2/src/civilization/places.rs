//! The places that make a country worth travelling: each kept for a purpose by those
//! who need it, realized off `Country::survey` and `StationGrid`.
//!
//! Landmark facts (footprint sizing, World vs Region qualification, surface impacts,
//! death-site brine weights, craft halls, and great-work geographic anchors) live in
//! [`super::catalogues::places`]. This module handles placement, inheritance, and
//! WorldChronicle integration.
use super::catalogues::places::{
    place_title, Archetype, WorkAnchor, WorkSite, WorldScope, BATTLEFIELD_BRINE,
    BURIAL_SALT_RITE_BRINE, CATASTROPHE_RUIN_BRINE, GREAT_WORKS, PLACE_KINDS,
};
use super::chronicle::{EventKind, PlaceStatus, WorldChronicle};
use super::peoples::{Cultures, Rite};
use super::*;
use crate::{
    crafts::{LandscapeKind, Magic},
    ecology::{Commodity, CoverChange, ResourceKind, Resources},
    hydrology::WaterNetwork,
};
use atlas_catalogue::{CatalogueItem, Closed};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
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
    pub const ALL: [Self; 22] = [
        Self::Harbor,
        Self::Quarry,
        Self::Mine,
        Self::Sanctuary,
        Self::Temple,
        Self::Waystation,
        Self::MarketHall,
        Self::FerryLanding,
        Self::BurialGround,
        Self::Academy,
        Self::ForgeHall,
        Self::IceArchive,
        Self::SoundingStation,
        Self::OathCourt,
        Self::HealingSpring,
        Self::DoorHouse,
        Self::Palace,
        Self::Fortress,
        Self::Battlefield,
        Self::Ruin,
        Self::GreatWork,
        Self::Dam,
    ];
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
    /// The great work, palace form or burial rite the place was raised as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archetype: Option<Archetype>,
    pub evidence: Vec<Id>,
    pub access: Option<Id>,
    pub condition: f64,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RegionalPlaces {
    pub sites: Vec<Place>,
    #[serde(default)]
    pub crossings_works: crate::resolution::SubjectSet<super::crossings_works::CrossingWorkDomain>,
    #[serde(default)]
    pub landmarks: crate::resolution::SubjectSet<super::landmarks_family::LandmarkDomain>,
    #[serde(default)]
    pub dams: Vec<DamWork>,
    #[serde(default)]
    pub earthworks: Vec<crate::hydrology::Amendment>,
    #[serde(default)]
    pub clearings: Vec<CoverChange>,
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

/// Off-lattice upstream inputs for [`RegionalPlaces::generate`]. Zero `Country::survey` or
/// `StationGrid` reads.
pub struct PlacesInputs<'a> {
    pub water: &'a WaterNetwork,
    pub resources: &'a Resources,
    pub magic: &'a Magic<'a>,
    pub cultures: &'a Cultures,
    pub chronicle: Option<&'a WorldChronicle>,
    pub settlements: &'a Settlements,
    pub economy: &'a Economy,
    pub realms: &'a Realms,
    pub ways: &'a RegionalWays,
}

/// Metres of road between waystations: a day's travel.
const DAY_M: f64 = 35_000.;
/// Minimum clearance between an overrun ruin and a living town or another overrun ruin.
const RUIN_TOWN_CLEARANCE_M: f64 = 25_000.;
const RUIN_SPACING_M: f64 = 80_000.;
/// Minimum spacing between a mountain-pass fortress and any existing fortress.
const PASS_FORTRESS_CLEARANCE_M: f64 = 25_000.;
/// Minimum deposit score (`grade * access`) for World-scale vs Region-scale workings.
const WORLD_DEPOSIT_THRESHOLD: f64 = 0.35;
const REGION_DEPOSIT_THRESHOLD: f64 = 0.15;

impl RegionalPlaces {
    pub fn features(&self) -> Vec<ProcessFeature> {
        if !self.crossings_works.is_empty() || !self.landmarks.is_empty() {
            let mut out = super::crossings_works::crossing_work_features(&self.crossings_works);
            out.extend(super::landmarks_family::landmark_features(&self.landmarks));
            return out;
        }
        self.sites
            .iter()
            .map(|p| {
                feature(
                    p.id,
                    p.kind.item().layer,
                    p.kind.item().feature_kind,
                    p.geometry.clone(),
                    json!({
                        "placeKind": p.kind,
                        "settlement": p.settlement,
                        "sponsor": p.sponsor,
                        "purpose": p.purpose,
                        "access": p.access,
                        "evidence": p.evidence,
                        "condition": (p.condition * 100.).round() / 100.,
                        "name": p.name,
                        "title": place_title(p),
                    }),
                )
            })
            .collect()
    }

    /// Places eligible to stand out as named individuals in [`crate::notables::Notables`].
    ///
    /// Salience distinguishes works in the same city via catalogue prestige and gives
    /// pass fortresses, rival battlefields, and fallen cities meaningful weights even when
    /// their nearest living settlement is small.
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
                        | PlaceKind::Fortress
                        | PlaceKind::Battlefield
                        | PlaceKind::Ruin
                )
            })
            .map(|p| {
                let census = settlements
                    .centers
                    .iter()
                    .find(|s| s.id == p.settlement)
                    .and_then(|s| s.census)
                    .unwrap_or(0) as f64;
                let base = census.max(2_500.);
                let salience = match p.kind {
                    PlaceKind::GreatWork => {
                        let prestige = match p.archetype {
                            Some(Archetype::GreatWork(w)) => w.item().prestige,
                            _ => 1.0,
                        };
                        base * prestige
                    }
                    PlaceKind::Fortress => {
                        if p.purpose.contains("col") || p.purpose.contains("pass") {
                            base * 1.45
                        } else {
                            base
                        }
                    }
                    PlaceKind::Battlefield => {
                        let fallen_bonus = self
                            .mass_burials
                            .iter()
                            .find(|m| p.evidence.contains(&m.id))
                            .map_or(1.0, |m| 1.0 + m.strength);
                        base.max(10_000.) * fallen_bonus
                    }
                    PlaceKind::Ruin => {
                        if p.purpose.contains("catastrophe")
                            || self.mass_burials.iter().any(|m| p.evidence.contains(&m.id))
                        {
                            base.max(20_000.) * 1.35
                        } else {
                            base.max(5_000.)
                        }
                    }
                    _ => census,
                };
                crate::prominence::Instance {
                    id: p.id,
                    layer: p.kind.item().layer.into(),
                    kind: p.kind.item().feature_kind.into(),
                    class: None,
                    at: p.center,
                    salience,
                }
            })
            .collect()
    }

    pub fn generate(
        d: &Domain<'_>,
        inputs: &PlacesInputs<'_>,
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
            if !inputs
                .settlements
                .centers
                .iter()
                .any(|s| s.id == request.settlement)
            {
                return Err("A regional work needs an existing sponsoring settlement".into());
            }
        }
        let cultures_ix = inputs.cultures.lookup(d.kernel)?;
        let lake_bounds = inputs
            .water
            .lakes
            .iter()
            .map(|l| d.kernel.bounds(&l.geometry))
            .collect::<Result<Vec<_>, _>>()?;
        let river_bounds = inputs
            .water
            .reaches
            .iter()
            .map(|r| {
                (r.runoff_m3_s >= 40.)
                    .then(|| d.kernel.bounds(&r.geometry))
                    .transpose()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let magic_bounds = inputs
            .magic
            .landscapes()
            .map(|s| Ok((s.kind, d.kernel.bounds(&s.geometry)?, &s.geometry)))
            .collect::<Result<Vec<_>, String>>()?;
        let mut b = Founding {
            d,
            inputs,
            cultures_ix,
            lake_bounds,
            river_bounds,
            magic_bounds,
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
        for town in &inputs.settlements.centers {
            b.town(town)?;
        }
        b.pass_fortresses()?;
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
        result.bind_burials(d, inputs.settlements, &controls.mass_burials)?;
        let scale = d.scale();
        let (cw_set, cw_ground) = super::crossings_works::resolve_crossings_and_works(
            d,
            scale,
            inputs.water,
            inputs.settlements,
            inputs.ways,
            &result.sites,
            seed,
            parent
                .map(|p| &p.crossings_works)
                .filter(|s| !s.is_empty()),
        )?;
        let (lm_set, lm_ground) = super::landmarks_family::resolve_landmarks(
            d,
            scale,
            inputs.water,
            inputs.resources,
            inputs.settlements,
            inputs.ways,
            &result.sites,
            controls,
            seed,
            parent.map(|p| &p.landmarks).filter(|s| !s.is_empty()),
        )?;
        result.crossings_works = cw_set;
        result.landmarks = lm_set;
        for op in cw_ground.into_iter().chain(lm_ground) {
            if !result.earthworks.iter().any(|e| e.cause == op.cause) {
                result.earthworks.push(op);
            }
        }
        Ok(result)
    }
}

/// The working state of a map's places as they are founded.
struct Founding<'a, 'b> {
    d: &'a Domain<'b>,
    inputs: &'a PlacesInputs<'a>,
    cultures_ix: super::peoples::CultureLookup<'a>,
    lake_bounds: Vec<Bounds>,
    river_bounds: Vec<Option<Bounds>>,
    magic_bounds: Vec<(LandscapeKind, Bounds, &'a Geometry)>,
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
    archetype: Option<Archetype>,
    evidence: Vec<Id>,
}

struct WorkedDeposit {
    id: Id,
    kind: ResourceKind,
    commodity: Option<Commodity>,
    value: f64,
    at: Point,
}

struct ChronicleRuin {
    id: Id,
    at: Point,
    sponsor: Id,
    purpose: String,
    name: Option<String>,
}

fn kept(sponsor: Id, purpose: &str, evidence: Vec<Id>) -> Keeper<'_> {
    Keeper {
        sponsor,
        purpose,
        archetype: None,
        evidence,
    }
}
/// A place kept as a catalogue archetype, its purpose the archetype's own.
fn kept_as(sponsor: Id, archetype: Archetype, evidence: Vec<Id>) -> Keeper<'static> {
    Keeper {
        sponsor,
        purpose: archetype.purpose(),
        archetype: Some(archetype),
        evidence,
    }
}

impl Founding<'_, '_> {
    fn is_world(&self) -> bool {
        self.d.detail == Detail::World
    }

    fn is_capital(&self, town_id: Id) -> bool {
        self.inputs
            .realms
            .polities
            .iter()
            .any(|r| r.capital == town_id)
    }

    /// Whether a town qualifies for `WorldScope::MajorSeat` civic/craft infrastructure.
    fn qualifies_major_seat(&self, town: &Settlement) -> bool {
        if !self.is_world() {
            return town.order >= Order::Town;
        }
        town.order >= Order::City || self.is_capital(town.id)
    }

    /// Deterministic identity derived from town, kind, and *every* evidence ID so sibling
    /// waystations, multiple great works, and multiple ruins never collide.
    fn place_id(town_id: Id, kind: PlaceKind, evidence: &[Id]) -> Id {
        let mut key = format!("place {kind:?}");
        for id in evidence {
            key.push(' ');
            key.push_str(&id.to_string());
        }
        child(town_id, &key)
    }

    /// Pull `p` back toward `fallback` if `p` landed in water, keeping anchors ashore.
    fn pull_ashore(&self, p: Point, fallback: Point) -> Result<Point, String> {
        if self.d.contains(p)? {
            return Ok(p);
        }
        for step in 1..=8 {
            let t = step as f64 / 8.;
            let q = [
                p[0] * (1. - t) + fallback[0] * t,
                p[1] * (1. - t) + fallback[1] * t,
            ];
            if self.d.contains(q)? {
                return Ok(q);
            }
        }
        Ok(fallback)
    }

    /// Add a place of `kind` at `p` for `town`, returning its index in `self.sites` if
    /// added. Always clips to dry land (`d.dry`), never just the rectangular outline.
    fn add(
        &mut self,
        kind: PlaceKind,
        town: &Settlement,
        p: Point,
        keeper: Keeper<'_>,
    ) -> Result<Option<usize>, String> {
        let Keeper {
            sponsor,
            purpose,
            archetype,
            evidence,
        } = keeper;
        let id = Self::place_id(town.id, kind, &evidence);
        if !self.seen.insert(id) {
            return Ok(None);
        }
        let anchor = self.pull_ashore(p, town.center)?;
        let local = self.draw.about(&id.to_bytes());
        let size = kind.item().extent_m(town) * (0.5 + self.controls.scale);
        let shape = crate::continents::lobe(
            anchor,
            [size, size * 0.6],
            local.unit([0., 5.]) * std::f64::consts::TAU,
            self.seed,
            0.16,
        );
        let Some(geometry) = self.d.dry(&shape)? else {
            self.seen.remove(&id);
            return Ok(None);
        };
        let center = xy(self.d.kernel.interior_position(&geometry)?);
        let access = self
            .inputs
            .ways
            .segments
            .iter()
            .filter(|w| w.from == town.id || w.to == town.id)
            .max_by(|a, b| a.use_weight.total_cmp(&b.use_weight))
            .map(|w| w.id);
        let idx = self.sites.len();
        self.sites.push(Place {
            id,
            kind,
            center,
            geometry,
            sponsor,
            settlement: town.id,
            purpose: purpose.into(),
            archetype,
            evidence,
            access,
            condition: (self.controls.condition + 0.3 * local.signed([0., 8.])).clamp(0.05, 1.),
            name: None,
        });
        Ok(Some(idx))
    }

    fn realm_of(&self, town: &Settlement) -> Option<&Polity> {
        self.inputs
            .realms
            .polities
            .iter()
            .find(|r| r.controlled.contains(&town.id))
    }

    /// The places a living town keeps for what it does. Ruined settlements are handled in
    /// `ruins()` and never spawn active halls or academies.
    fn town(&mut self, town: &Settlement) -> Result<(), String> {
        if town.status == PlaceStatus::Ruined {
            return Ok(());
        }
        if !self.d.contains(town.center)? {
            return Ok(());
        }
        let major = self.qualifies_major_seat(town);
        let livelihood = self.inputs.economy.livelihood(town.id);
        if major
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
        self.burial(town, major)?;
        self.passage(town, major)?;
        self.worked(town)?;
        self.crafts(town, major)?;
        self.faith(town)?;
        let capital = self.is_capital(town.id);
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
        self.great_works(town)
    }

    /// The places a town keeps for those passing through and by: its harbour, a ferry
    /// landing on a crossing nearby (Region), and a stronghold over approaches.
    fn passage(&mut self, town: &Settlement, major: bool) -> Result<(), String> {
        let sponsor = self.realm_of(town).map_or(town.id, |r| r.id);
        if town.functions.contains(&SettlementRole::Port) && major {
            let shore = self.shore_anchor(town)?;
            self.add(
                PlaceKind::Harbor,
                town,
                shore,
                kept(sponsor, "harbour and quays", vec![town.id]),
            )?;
        }
        if !self.is_world() {
            let ferry = self
                .inputs
                .ways
                .segments
                .iter()
                .flat_map(|w| &w.crossings)
                .find(|x| x.ferry && dist(x.point, town.center) < town.reach_m * 0.35)
                .map(|x| (x.point, x.water));
            if let Some((p, water)) = ferry {
                self.add(
                    PlaceKind::FerryLanding,
                    town,
                    p,
                    kept(sponsor, "ferry landing and waiting ground", vec![water]),
                )?;
            }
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

    /// Fortresses guarding mountain cols from [`RegionalWays::passes`].
    fn pass_fortresses(&mut self) -> Result<(), String> {
        let passes = self.inputs.ways.passes.clone();
        for pass in passes {
            if !self.d.contains(pass.point)? {
                continue;
            }
            if self.sites.iter().any(|s| {
                s.kind == PlaceKind::Fortress
                    && dist(s.center, pass.point) < PASS_FORTRESS_CLEARANCE_M
            }) {
                continue;
            }
            let Some(town) = self.nearest_living_town(pass.point).cloned() else {
                continue;
            };
            let sponsor = self
                .inputs
                .realms
                .holder(pass.point)
                .map_or(town.id, |r| r.id);
            self.add(
                PlaceKind::Fortress,
                &town,
                pass.point,
                kept(
                    sponsor,
                    "a pass fortress guarding the col",
                    vec![pass.way, pass.id],
                ),
            )?;
        }
        Ok(())
    }

    /// A faith keeps a sanctuary where pilgrims come and its first temple at its greatest
    /// living seat.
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
            .inputs
            .settlements
            .centers
            .iter()
            .filter(|s| {
                s.status != PlaceStatus::Ruined
                    && s.community.faiths.first().is_some_and(|g| g.0 == f)
            })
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
    ///
    /// At World scale, only major seats or Salt-rite towns (which feed `magic-barrows`)
    /// publish a burial ground; Region scale populates `MarketTown` and larger.
    fn burial(&mut self, town: &Settlement, major: bool) -> Result<(), String> {
        let Some(here) = self.cultures_ix.at(town.center)? else {
            return Ok(());
        };
        let rite = here.people.ways.rite;
        if self.is_world() {
            if !major && !(rite == Rite::Salt && town.order >= Order::Town) {
                return Ok(());
            }
        } else if town.order < Order::MarketTown {
            return Ok(());
        }
        let edge = match self.d.kernel.boundary(&town.envelope)? {
            Some(b) => xy(self.d.kernel.nearest_points(&point(town.center), &b)?[1]),
            None => town.center,
        };
        let faith = town.community.faiths.first().map_or(town.id, |f| f.0);
        let Some(idx) = self.add(
            PlaceKind::BurialGround,
            town,
            edge,
            kept_as(faith, Archetype::Burial(rite), vec![faith]),
        )?
        else {
            return Ok(());
        };
        if rite == Rite::Salt {
            let site_id = self.sites[idx].id;
            let id = child(site_id, "salt barrows");
            let geometry = self.sites[idx].geometry.clone();
            self.burials.push(MassBurial {
                id,
                settlement: town.id,
                name: None,
                geometry,
                strength: BURIAL_SALT_RITE_BRINE,
            });
            self.sites[idx].evidence.push(id);
        }
        Ok(())
    }

    /// The veins, placers, and stone faces a town works, read directly from `Resources`.
    fn worked(&mut self, town: &Settlement) -> Result<(), String> {
        let Some(threshold) = self.deposit_threshold(town) else {
            return Ok(());
        };
        let reach = town.reach_m.max(20_000.);
        let mut found = self.qualifying_deposits(town, reach, threshold)?;
        found.sort_by(|a, b| b.value.total_cmp(&a.value));
        let take_n = if self.is_world() {
            1 + usize::from(self.controls.density >= 0.7)
        } else {
            1 + (self.controls.density * 3.) as usize
        };
        let sponsor = self.realm_of(town).map_or(town.id, |r| r.id);
        for dep in found.into_iter().take(take_n) {
            let Some((kind, purpose)) = Self::worked_kind(dep.kind, dep.commodity) else {
                continue;
            };
            self.add(kind, town, dep.at, kept(sponsor, purpose, vec![dep.id]))?;
        }
        Ok(())
    }

    fn deposit_threshold(&self, town: &Settlement) -> Option<f64> {
        if !self.is_world() {
            return Some(REGION_DEPOSIT_THRESHOLD);
        }
        (town.functions.contains(&SettlementRole::Mining) || town.order >= Order::City)
            .then_some(WORLD_DEPOSIT_THRESHOLD)
    }

    fn qualifying_deposits(
        &self,
        town: &Settlement,
        reach: f64,
        threshold: f64,
    ) -> Result<Vec<WorkedDeposit>, String> {
        let mut found = vec![];
        for site in &self.inputs.resources.sites {
            if !matches!(
                site.kind,
                ResourceKind::MineralVein
                    | ResourceKind::Placer
                    | ResourceKind::Quarry
                    | ResourceKind::Clay
                    | ResourceKind::Evaporite
            ) {
                continue;
            }
            let value = site.grade * site.access;
            if value < threshold {
                continue;
            }
            let at = xy(self.d.kernel.interior_position(&site.geometry)?);
            if dist(at, town.center) > reach
                || self
                    .inputs
                    .settlements
                    .market_at(at)
                    .is_some_and(|s| s.id != town.id)
            {
                continue;
            }
            found.push(WorkedDeposit {
                id: site.id,
                kind: site.kind,
                commodity: site.commodity,
                value,
                at,
            });
        }
        Ok(found)
    }

    fn worked_kind(
        res_kind: ResourceKind,
        commodity: Option<Commodity>,
    ) -> Option<(PlaceKind, &'static str)> {
        match (res_kind, commodity) {
            (ResourceKind::Placer, _) => {
                Some((PlaceKind::Mine, "placer workings and spoil ground"))
            }
            (
                _,
                Some(
                    Commodity::Iron
                    | Commodity::BaseMetal
                    | Commodity::PreciousMetal
                    | Commodity::Gems,
                ),
            )
            | (ResourceKind::MineralVein, _) => Some((PlaceKind::Mine, "mine and spoil ground")),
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
                Some((PlaceKind::Quarry, "extraction face and loading ground"))
            }
            _ => None,
        }
    }

    /// The hall a craft's town keeps at the nearest matching `Magic` medium.
    fn crafts(&mut self, town: &Settlement, major: bool) -> Result<(), String> {
        for (kind, hall) in PLACE_KINDS
            .iter()
            .filter_map(|k| k.hall.as_ref().map(|h| (k, h)))
            .filter(|(_, h)| town.functions.contains(&h.role))
        {
            if self.is_world()
                && kind.world_scope == WorldScope::MajorSeat
                && !major
                && town.role != hall.role
            {
                continue;
            }
            let p = self
                .nearest_magic_point(town.center, town.reach_m.max(25_000.), hall.media)?
                .unwrap_or(town.center);
            self.add(
                kind.key(),
                town,
                p,
                kept(town.id, hall.purpose, vec![town.id]),
            )?;
        }
        Ok(())
    }

    /// Great works anchored to real cliffs, coastlines, lakes, floodplains, or magic media.
    fn great_works(&mut self, town: &Settlement) -> Result<(), String> {
        let census = town.census.unwrap_or(0) as f64;
        let expected = (census / 250_000.).powf(0.8) * (1.3 - self.controls.rarity);
        let local = self.draw.about(&town.id.to_bytes());
        let count = (expected + local.unit([9., 0.]) - 0.5).round().max(0.) as usize;
        if count == 0 {
            return Ok(());
        }
        let site = self.work_site(town)?;
        let works = local.items(&GREAT_WORKS, [10., 0.], &site, count);
        for (n, work) in works.into_iter().enumerate() {
            let p = self.anchor_great_work(town, work.anchor, &local, n)?;
            self.add(
                PlaceKind::GreatWork,
                town,
                p,
                kept_as(
                    town.id,
                    Archetype::GreatWork(work.key()),
                    vec![town.id, Id::v5(town.id, work.id().as_bytes())],
                ),
            )?;
        }
        Ok(())
    }

    /// What `town` offers the great works it may raise.
    fn work_site(&self, town: &Settlement) -> Result<WorkSite, String> {
        let stone = self.cultures_ix.at(town.center)?.is_some_and(|h| {
            matches!(
                h.people.ways.building,
                super::peoples::Building::Stone | super::peoples::Building::Earth
            )
        });
        let capital = self.is_capital(town.id);
        let relief_m = self.local_relief_m(town)?;
        let lake = self
            .nearest_lake_point(town.center, town.reach_m.max(15_000.))?
            .is_some();
        let floodplain = self
            .nearest_large_river_point(town.center, town.reach_m.max(15_000.))?
            .is_some();
        Ok(WorkSite::new(
            town, capital, stone, relief_m, lake, floodplain,
        ))
    }

    fn anchor_great_work(
        &self,
        town: &Settlement,
        anchor: WorkAnchor,
        local: &Chance,
        n: usize,
    ) -> Result<Point, String> {
        let max_offset = town.reach_m.min(3_000.) * 0.35;
        match anchor {
            WorkAnchor::SteepestCliff => {
                if let Some(p) = self.steepest_cliff_point(town)? {
                    return Ok(p);
                }
            }
            WorkAnchor::CoastOrWater => return self.shore_anchor(town),
            WorkAnchor::LakeShore => {
                if let Some(p) = self.nearest_lake_point(town.center, town.reach_m.max(15_000.))? {
                    return self.pull_ashore(p, town.center);
                }
            }
            WorkAnchor::RiverFloodplain => {
                if let Some(p) =
                    self.nearest_large_river_point(town.center, town.reach_m.max(15_000.))?
                {
                    return self.pull_ashore(p, town.center);
                }
            }
            WorkAnchor::CraftMedia { media: kinds, .. } => {
                if let Some(p) =
                    self.nearest_magic_point(town.center, town.reach_m.max(25_000.), kinds)?
                {
                    return self.pull_ashore(p, town.center);
                }
            }
            WorkAnchor::Seat => {}
        }
        Ok(offset(
            town.center,
            local.unit([11., n as f64]) * std::f64::consts::TAU,
            max_offset,
        ))
    }

    fn local_relief_m(&self, town: &Settlement) -> Result<f64, String> {
        let base = (self.d.height)(town.center)?;
        let radius = town.reach_m.clamp(2_000., 8_000.) * 0.5;
        let mut best = 0.0_f64;
        for step in 0..12 {
            let angle = (step as f64 / 12.) * std::f64::consts::TAU;
            let q = offset(town.center, angle, radius);
            if self.d.contains(q)? {
                best = best.max((self.d.height)(q)? - base);
            }
        }
        Ok(best)
    }

    fn steepest_cliff_point(&self, town: &Settlement) -> Result<Option<Point>, String> {
        let base = (self.d.height)(town.center)?;
        let radius = town.reach_m.clamp(1_500., 6_000.) * 0.45;
        let mut best: Option<(f64, Point)> = None;
        for step in 0..12 {
            let angle = (step as f64 / 12.) * std::f64::consts::TAU;
            let q = offset(town.center, angle, radius);
            if !self.d.contains(q)? {
                continue;
            }
            let rise = (self.d.height)(q)? - base;
            if best.is_none_or(|(b, _)| rise > b) {
                best = Some((rise, q));
            }
        }
        Ok(best.filter(|(rise, _)| *rise > 30.).map(|(_, p)| p))
    }

    /// Find the dry-land edge nearest open water around a coastal/port town.
    fn shore_anchor(&self, town: &Settlement) -> Result<Point, String> {
        let step_r = town.reach_m.clamp(1_000., 12_000.) * 0.5;
        for ring in [0.25, 0.5, 1.0] {
            let r = step_r * ring;
            for step in 0..16 {
                let angle = (step as f64 / 16.) * std::f64::consts::TAU;
                let q = offset(town.center, angle, r);
                if !self.d.contains(q)? {
                    return self.pull_ashore(q, town.center);
                }
            }
        }
        if let Some(p) = self.nearest_large_river_point(town.center, step_r)? {
            return self.pull_ashore(p, town.center);
        }
        Ok(town.center)
    }

    fn nearest_lake_point(&self, from: Point, max_m: f64) -> Result<Option<Point>, String> {
        let mut best: Option<(f64, Point)> = None;
        let query = point(from);
        for (lake, &b) in self.inputs.water.lakes.iter().zip(&self.lake_bounds) {
            let limit = best.map_or(max_m, |(d, _)| d);
            if point_bounds_dist(from, b) > limit {
                continue;
            }
            let [_, q] = self.d.kernel.nearest_points(&query, &lake.geometry)?;
            let pt = xy(q);
            let d = dist(from, pt);
            if d <= max_m && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, pt));
            }
        }
        Ok(best.map(|(_, p)| p))
    }

    fn nearest_large_river_point(&self, from: Point, max_m: f64) -> Result<Option<Point>, String> {
        let mut best: Option<(f64, Point)> = None;
        let query = point(from);
        for (reach, &bounds) in self.inputs.water.reaches.iter().zip(&self.river_bounds) {
            let Some(b) = bounds else { continue };
            let limit = best.map_or(max_m, |(d, _)| d);
            if point_bounds_dist(from, b) > limit {
                continue;
            }
            let [_, q] = self.d.kernel.nearest_points(&query, &reach.geometry)?;
            let pt = xy(q);
            let d = dist(from, pt);
            if d <= max_m && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, pt));
            }
        }
        Ok(best.map(|(_, p)| p))
    }

    fn nearest_magic_point(
        &self,
        from: Point,
        max_m: f64,
        kinds: &[LandscapeKind],
    ) -> Result<Option<Point>, String> {
        let mut best: Option<(f64, Point)> = None;
        let query = point(from);
        for &(kind, b, geom) in &self.magic_bounds {
            if !kinds.contains(&kind) {
                continue;
            }
            let limit = best.map_or(max_m, |(d, _)| d);
            if point_bounds_dist(from, b) > limit {
                continue;
            }
            let [_, q] = self.d.kernel.nearest_points(&query, geom)?;
            let pt = xy(q);
            let d = dist(from, pt);
            if d <= max_m && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, pt));
            }
        }
        Ok(best.map(|(_, p)| p))
    }

    fn nearest_living_town(&self, p: Point) -> Option<&Settlement> {
        self.inputs
            .settlements
            .centers
            .iter()
            .filter(|s| s.status != PlaceStatus::Ruined)
            .min_by(|a, b| dist(a.center, p).total_cmp(&dist(b.center, p)))
    }

    /// Every Veil door on ground whose people practise Veil gets its door house directly
    /// from `Magic` (`LandscapeKind::Door`).
    fn doors(&mut self) -> Result<(), String> {
        let doors: Vec<(Id, Point)> = self
            .inputs
            .magic
            .landscapes()
            .filter(|s| s.kind == LandscapeKind::Door)
            .filter_map(|s| {
                self.d
                    .kernel
                    .interior_position(&s.geometry)
                    .ok()
                    .map(|pos| (s.id, xy(pos)))
            })
            .collect();
        for (door_id, p) in doors {
            if !self.d.contains(p)? {
                continue;
            }
            let keepers = self
                .cultures_ix
                .at(p)?
                .is_some_and(|h| h.people.ways.practises(crate::crafts::Craft::Veil) > 0.);
            if !keepers {
                continue;
            }
            let Some(town) = self
                .inputs
                .settlements
                .market_at(p)
                .filter(|s| s.status != PlaceStatus::Ruined)
                .or_else(|| self.nearest_living_town(p))
                .cloned()
            else {
                continue;
            };
            let sponsor = self.inputs.realms.holder(p).map_or(town.id, |r| r.id);
            self.add(
                PlaceKind::DoorHouse,
                &town,
                p,
                kept(
                    sponsor,
                    "the door house its keepers guard, with hostels on both approaches",
                    vec![door_id],
                ),
            )?;
        }
        Ok(())
    }

    /// Waystations a day apart along busy overland roads, populated during Region refinement
    /// (catalogued as `WorldScope::RegionOnly`).
    fn waystations(&mut self) -> Result<(), String> {
        if self.is_world() {
            return Ok(());
        }
        let ways: Vec<Way> = self
            .inputs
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
            let step_m = DAY_M * (1.5 - self.controls.density);
            let mut next = step_m;
            for seg in pts.windows(2) {
                let step = dist(seg[0], seg[1]);
                walked += step;
                if walked < next {
                    continue;
                }
                next = walked + step_m;
                let p = seg[1];
                let Some(town) = self.nearest_living_town(p).cloned() else {
                    continue;
                };
                if dist(town.center, p) < DAY_M * 0.4 {
                    continue;
                }
                let sponsor = self.inputs.realms.holder(p).map_or(town.id, |r| r.id);
                let station_id = Id::v5(w.id, &walked.round().to_le_bytes());
                self.add(
                    PlaceKind::Waystation,
                    &town,
                    p,
                    kept(
                        sponsor,
                        "travellers' shelter and stabling",
                        vec![w.id, station_id],
                    ),
                )?;
            }
        }
        Ok(())
    }

    /// A power's seat keeps its court; its form's item names it.
    fn powers(&mut self) -> Result<(), String> {
        for r in self.inputs.realms.polities.clone() {
            let Some(town) = self
                .inputs
                .settlements
                .centers
                .iter()
                .find(|s| s.id == r.capital && s.status != PlaceStatus::Ruined)
                .cloned()
            else {
                continue;
            };
            self.add(
                PlaceKind::Palace,
                &town,
                town.center,
                kept_as(r.id, Archetype::Palace(r.form), vec![r.id]),
            )?;
        }
        Ok(())
    }

    /// Where rivals' ground meets — along the overland way between them or the border seam
    /// connecting their nearest contested seats — a battle was fought and its dead lie.
    fn battles(&mut self) -> Result<(), String> {
        let realms = self.inputs.realms.polities.clone();
        for a in &realms {
            for (b_id, rel) in &a.relations {
                if *rel != Relation::Rival || a.id > *b_id {
                    continue;
                }
                let Some(other) = realms.iter().find(|r| r.id == *b_id) else {
                    continue;
                };
                let Some((town, p)) = self.battlefield_site(a, other)? else {
                    continue;
                };
                if !self.d.habitable(p)? {
                    continue;
                }
                let Some(idx) = self.add(
                    PlaceKind::Battlefield,
                    &town,
                    p,
                    kept(
                        a.id,
                        "the field where the rivals' hosts met",
                        vec![a.id, *b_id],
                    ),
                )?
                else {
                    continue;
                };
                let site_id = self.sites[idx].id;
                let id = child(site_id, "the fallen");
                let geometry = self.sites[idx].geometry.clone();
                self.burials.push(MassBurial {
                    id,
                    settlement: town.id,
                    name: None,
                    geometry,
                    strength: BATTLEFIELD_BRINE,
                });
                self.sites[idx].evidence.push(id);
            }
        }
        Ok(())
    }

    /// Choose a rival battlefield along the busiest overland road joining the two realms,
    /// falling back to the midpoint between their closest contested/border seats.
    fn battlefield_site(
        &self,
        a: &Polity,
        b: &Polity,
    ) -> Result<Option<(Settlement, Point)>, String> {
        let in_a = |id: Id| a.controlled.contains(&id) || a.contested.contains(&id);
        let in_b = |id: Id| b.controlled.contains(&id) || b.contested.contains(&id);
        // Prefer the busiest overland road directly connecting a town of `a` to a town of `b`.
        let connecting = self
            .inputs
            .ways
            .segments
            .iter()
            .filter(|w| {
                matches!(
                    w.mode,
                    Passage::Highway | Passage::Road | Passage::Track | Passage::Trail
                ) && ((in_a(w.from) && in_b(w.to)) || (in_b(w.from) && in_a(w.to)))
            })
            .max_by(|x, y| x.use_weight.total_cmp(&y.use_weight));
        if let Some(way) = connecting {
            let mid = xy(self.d.kernel.line_at(&way.geometry, 0.5)?);
            if let Some(town) = self.nearest_living_town(mid).cloned() {
                if self.d.habitable(mid)? {
                    return Ok(Some((town, mid)));
                }
            }
        }
        // Fallback: closest pair of seats (one from `a`, one from `b`), anchored near their seam.
        let towns_a: Vec<&Settlement> = self
            .inputs
            .settlements
            .centers
            .iter()
            .filter(|s| s.status != PlaceStatus::Ruined && in_a(s.id))
            .collect();
        let towns_b: Vec<&Settlement> = self
            .inputs
            .settlements
            .centers
            .iter()
            .filter(|s| s.status != PlaceStatus::Ruined && in_b(s.id))
            .collect();
        let mut best: Option<(f64, &Settlement, &Settlement)> = None;
        for sa in &towns_a {
            for sb in &towns_b {
                if sa.id == sb.id {
                    continue;
                }
                let d = dist(sa.center, sb.center);
                if best.is_none_or(|(bd, _, _)| d < bd) {
                    best = Some((d, sa, sb));
                }
            }
        }
        if let Some((_, sa, sb)) = best {
            let mid = [
                0.5 * (sa.center[0] + sb.center[0]),
                0.5 * (sa.center[1] + sb.center[1]),
            ];
            let anchor = self.pull_ashore(mid, sa.center)?;
            let sponsor_town = if sa.census.unwrap_or(0) >= sb.census.unwrap_or(0) {
                (*sa).clone()
            } else {
                (*sb).clone()
            };
            return Ok(Some((sponsor_town, anchor)));
        }
        Ok(None)
    }

    /// Ruins from two grounded sources:
    /// 1. Fallen seats in [`WorldChronicle`] (`PlaceStatus::Ruined`), carrying their real
    ///    catastrophe cause and death-site brine into `magic-barrows`.
    /// 2. Overrun peoples' substrate ranges (`RangeKind::Substrate`), sampled off-lattice on
    ///    dry ground proportional to overrun area (km²), never mutating prior sites on drop.
    fn ruins(&mut self) -> Result<(), String> {
        let mut placed = self.chronicle_ruins()?;
        self.overrun_ruins(&mut placed)
    }

    fn collect_chronicle_ruins(&self) -> Vec<ChronicleRuin> {
        let mut out = vec![];
        if let Some(chronicle) = self.inputs.chronicle {
            for ap in chronicle
                .places
                .iter()
                .filter(|p| p.status == PlaceStatus::Ruined)
            {
                let cause = ap
                    .events
                    .iter()
                    .rev()
                    .find_map(|ev| match &ev.kind {
                        EventKind::Ruined { cause, .. } => Some(cause.as_str()),
                        _ => None,
                    })
                    .unwrap_or("catastrophe");
                let sponsor = ap.primary_people.or(ap.realm).unwrap_or(ap.id);
                let purpose = format!(
                    "ruined seat of {} ({cause})",
                    ap.founded_era.label().to_lowercase()
                );
                out.push(ChronicleRuin {
                    id: ap.id,
                    at: ap.at,
                    sponsor,
                    purpose,
                    name: ap.name.clone(),
                });
            }
        }
        for s in self
            .inputs
            .settlements
            .centers
            .iter()
            .filter(|s| s.status == PlaceStatus::Ruined)
        {
            if out.iter().any(|r| r.id == s.id) {
                continue;
            }
            let sponsor = s.community.peoples.first().map_or(s.id, |(p, _)| *p);
            out.push(ChronicleRuin {
                id: s.id,
                at: s.center,
                sponsor,
                purpose: "ruined settlement lost to catastrophe".into(),
                name: s.name.clone(),
            });
        }
        out
    }

    fn chronicle_ruins(&mut self) -> Result<Vec<Point>, String> {
        let mut placed = vec![];
        for ruin in self.collect_chronicle_ruins() {
            let p = self.d.point_in_chart(ruin.at);
            if !self.d.contains(p)? {
                continue;
            }
            let Some(town) = self
                .inputs
                .settlements
                .centers
                .iter()
                .find(|s| s.id == ruin.id)
                .or_else(|| self.nearest_living_town(p))
                .cloned()
            else {
                continue;
            };
            let Some(idx) = self.add(
                PlaceKind::Ruin,
                &town,
                p,
                kept(ruin.sponsor, &ruin.purpose, vec![ruin.sponsor, ruin.id]),
            )?
            else {
                continue;
            };
            self.sites[idx].condition = 0.;
            if self.sites[idx].name.is_none() {
                self.sites[idx].name = ruin.name;
            }
            placed.push(self.sites[idx].center);
            let site_id = self.sites[idx].id;
            let burial_id = child(site_id, "catastrophe dead");
            let geometry = self.sites[idx].geometry.clone();
            self.burials.push(MassBurial {
                id: burial_id,
                settlement: town.id,
                name: None,
                geometry,
                strength: CATASTROPHE_RUIN_BRINE,
            });
            self.sites[idx].evidence.push(burial_id);
        }
        Ok(placed)
    }

    fn overrun_ruins(&mut self, placed: &mut Vec<Point>) -> Result<(), String> {
        for range in self
            .inputs
            .cultures
            .ranges
            .iter()
            .filter(|r| r.kind == super::peoples::RangeKind::Substrate)
        {
            let former_people = range.culture;
            let Some(clipped) = self.d.dry(&range.geometry)? else {
                continue;
            };
            let area_km2 = self.d.kernel.area(&clipped)? / 1e6;
            if area_km2 < 1_000. {
                continue;
            }
            let wanted = ((area_km2 / 80_000.).round() as usize).clamp(1, 3);
            let bounds = self.d.kernel.bounds(&clipped)?;
            let local = self.draw.about(&former_people.to_bytes());
            let mut made = 0usize;
            for attempt in 0..36 {
                if made >= wanted {
                    break;
                }
                let p = [
                    bounds.0 + local.unit([attempt as f64, 71.]) * (bounds.2 - bounds.0),
                    bounds.1 + local.unit([attempt as f64, 72.]) * (bounds.3 - bounds.1),
                ];
                if !self
                    .d
                    .kernel
                    .relation(&clipped, &point(p), Predicate::Covers)?
                    || !self.d.habitable(p)?
                    || placed.iter().any(|q| dist(*q, p) < RUIN_SPACING_M)
                {
                    continue;
                }
                let Some(town) = self.nearest_living_town(p).cloned() else {
                    continue;
                };
                if dist(town.center, p) < RUIN_TOWN_CLEARANCE_M {
                    continue;
                }
                let ruin_id = Id::v5(former_people, &(attempt as u64).to_le_bytes());
                let Some(idx) = self.add(
                    PlaceKind::Ruin,
                    &town,
                    p,
                    kept(
                        former_people,
                        "the ruins of a town of an overrun people",
                        vec![former_people, ruin_id],
                    ),
                )?
                else {
                    continue;
                };
                self.sites[idx].condition = 0.;
                placed.push(self.sites[idx].center);
                made += 1;
            }
        }
        Ok(())
    }

    fn requests(&mut self) -> Result<(), String> {
        for r in &self.controls.requests {
            let Some(town) = self
                .inputs
                .settlements
                .centers
                .iter()
                .find(|s| s.id == r.settlement)
                .cloned()
            else {
                return Err("A regional work needs an existing sponsoring settlement".into());
            };
            let p = r.near.unwrap_or(town.center);
            let Some(idx) = self.add(
                r.kind,
                &town,
                p,
                kept(
                    town.id,
                    "a work its people asked for",
                    vec![Id::v5(town.id, r.name.as_bytes())],
                ),
            )?
            else {
                return Err(format!(
                    "{} has no eligible site, medium or approach at this settlement",
                    r.name
                ));
            };
            self.sites[idx].name = Some(r.name.clone());
        }
        Ok(())
    }
}

fn point_bounds_dist(p: Point, b: Bounds) -> f64 {
    let dx = (b.0 - p[0]).max(0.).max(p[0] - b.2);
    let dy = (b.1 - p[1]).max(0.).max(p[1] - b.3);
    dx.hypot(dy)
}
