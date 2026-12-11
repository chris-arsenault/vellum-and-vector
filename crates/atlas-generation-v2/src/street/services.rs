use super::{
    catalogue::{evidenced_local_craft, service_affinity, service_spec},
    *,
};
use crate::{
    civilization::PlaceKind,
    crafts::Craft,
    urban::{Destination, DestinationKind},
};
use std::collections::BinaryHeap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceKind {
    Well,
    Mill,
    Market,
    Workshop,
    Sanitation,
    Shrine,
    School,
    Common,
    Watchpost,
    CraftWard,
}
impl ServiceKind {
    pub fn label(self) -> &'static str {
        service_spec(self).label
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Facility {
    pub id: Id,
    pub kind: ServiceKind,
    pub lot: Id,
    pub route: Id,
    pub published_way: Id,
    pub geometry: Geometry,
    pub entry: Point,
    pub premises: Option<Id>,
    pub evidence: Option<Id>,
    #[serde(default)]
    pub craft: Option<Craft>,
    pub service_users: Vec<Id>,
    pub walk_m: f64,
    pub condition: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FacilityRequest {
    pub id: Id,
    pub kind: ServiceKind,
    pub near: Point,
    pub radius_m: f64,
    #[serde(default)]
    pub race: Option<MillraceRequest>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServiceControls {
    pub coverage: f64,
    pub civic: f64,
    pub quality: f64,
    pub walk_m: f64,
    pub upkeep: f64,
    pub defenses: f64,
    pub protected: Vec<Geometry>,
    pub requests: Vec<FacilityRequest>,
    pub pins: Vec<Facility>,
}
impl Default for ServiceControls {
    fn default() -> Self {
        Self {
            coverage: 0.6,
            civic: 0.52,
            quality: 0.65,
            walk_m: 170.,
            upkeep: 0.65,
            defenses: 0.24,
            protected: vec![],
            requests: vec![],
            pins: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LocalWorks {
    pub sites: Vec<Facility>,
    #[serde(default)]
    pub millraces: Vec<Millrace>,
}
#[derive(Clone)]
struct Offer {
    kind: ServiceKind,
    lot: usize,
    building: Option<usize>,
    evidence: Option<Id>,
    craft: Option<Craft>,
    score: f64,
}
impl LocalWorks {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.sites
            .iter()
            .map(|s| {
                // Single-authority reuse: when housed inside a Phase 6 `premises` building,
                // publish a point marker referencing `premises` rather than duplicating the
                // building's polygon onto the landmarks layer.
                let published_geom = if s.premises.is_some() {
                    pt(s.entry)
                } else {
                    s.geometry.clone()
                };
                feature(
                    s.id,
                    "landmarks",
                    s.kind.label(),
                    published_geom,
                    json!({
                        "holding": s.lot,
                        "route": s.published_way,
                        "span": s.route,
                        "entrance": s.entry,
                        "premises": s.premises,
                        "evidence": s.evidence,
                        "craft": s.craft.map(craft_label),
                        "serviceUsers": s.service_users,
                        "walkM": s.walk_m,
                        "condition": s.condition,
                    }),
                )
            })
            .collect()
    }

    pub fn generate(
        i: &StreetInputs<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &ServiceControls,
    ) -> Result<Self, String> {
        let (a, h, p) = (
            up.get::<AccessNetwork>()?,
            up.get::<Holdings>()?,
            up.get::<Premises>()?,
        );
        shares(&[c.coverage, c.civic, c.quality, c.upkeep, c.defenses])?;
        positive(&[c.walk_m])?;
        if c.requests
            .iter()
            .any(|r| r.radius_m < 0. || !r.radius_m.is_finite() || r.id == Id::NIL)
        {
            return Err("Facility requests need identity and finite search radius".into());
        }
        for r in c.requests.iter().filter(|r| r.race.is_some()) {
            if r.kind != ServiceKind::Mill {
                return Err("A millrace requires a mill facility request".into());
            }
        }
        let k = i.urban.kernel;
        let mut out = Self::default();
        let roads: BTreeMap<_, _> = a.links.iter().map(|l| (l.id, l)).collect();
        let areas: BTreeMap<_, _> = a.areas.iter().map(|area| (area.id, area)).collect();

        // Index the primary building per lot (preferring main houses/halls over rear Outbuildings).
        let mut buildings: BTreeMap<Id, usize> = BTreeMap::new();
        for (n, b) in p.buildings.iter().enumerate() {
            let is_out = b.premises_kind == Some(PremisesKind::Outbuilding);
            match buildings.get(&b.lot) {
                None => {
                    buildings.insert(b.lot, n);
                }
                Some(&prev)
                    if !is_out
                        && p.buildings[prev].premises_kind == Some(PremisesKind::Outbuilding) =>
                {
                    buildings.insert(b.lot, n);
                }
                _ => (),
            }
        }

        let mut by_route: BTreeMap<Id, Vec<&Building>> = BTreeMap::new();
        for b in &p.buildings {
            by_route.entry(b.street).or_default().push(b);
        }
        let mut incident: BTreeMap<Id, Vec<&Link>> = BTreeMap::new();
        for l in &a.links {
            incident.entry(l.from_node).or_default().push(l);
            incident.entry(l.to_node).or_default().push(l);
        }
        let mut taken = BTreeSet::new();
        let mut served: BTreeSet<(ServiceKind, Id)> = BTreeSet::new();
        for s in &c.pins {
            let Some(lot) = h.lots.iter().find(|l| l.id == s.lot) else {
                return Err("Pinned facility lacks its accepted holding".into());
            };
            if !taken.insert(lot.id)
                || s.route != lot.street
                || !k.relation(&lot.geometry, &s.geometry, Predicate::Covers)?
                || s.premises
                    .is_some_and(|b| !p.buildings.iter().any(|v| v.id == b && v.lot == lot.id))
            {
                return Err("Pinned service conflicts with its access or building".into());
            }
            served.extend(s.service_users.iter().map(|u| (s.kind, *u)));
            out.sites.push(s.clone());
        }

        let draw = Chance::for_seed(seed, "local service siting");
        let mut offers = Vec::new();
        for (lot_n, lot) in h.lots.iter().enumerate() {
            let Some(area) = areas.get(&lot.area).copied() else {
                continue;
            };
            let Some(route) = roads.get(&lot.street).copied() else {
                continue;
            };
            let b = buildings.get(&lot.id).copied();
            let b_ref = b.map(|n| &p.buildings[n]);
            let site = Site {
                i,
                lot,
                area,
                route,
                building: b_ref,
                p,
                c,
            };
            let mut offer = |kind, evidence, craft, base_score: f64| {
                let aff = service_affinity(kind, area, lot, b_ref, c);
                let jitter = 0.85 + 0.30 * draw.nth(kind as i32).unit(lot.entry);
                offers.push(Offer {
                    kind,
                    lot: lot_n,
                    building: b,
                    evidence,
                    craft,
                    score: base_score * aff * jitter,
                });
            };

            site.water(&mut offer)?;
            site.civic(&mut offer);
            site.defense(&mut offer)?;
        }

        let requests = c.requests.clone();
        let requested = |o: &Offer, r: &FacilityRequest| {
            o.kind == r.kind && distance(h.lots[o.lot].entry, r.near) <= r.radius_m
        };
        offers.sort_by(|x, y| {
            let score = |o: &Offer| {
                o.score
                    + if requests.iter().any(|r| requested(o, r)) {
                        100.
                    } else {
                        0.
                    }
            };
            score(y)
                .total_cmp(&score(x))
                .then(x.lot.cmp(&y.lot))
                .then(x.kind.cmp(&y.kind))
        });

        let mut allocation = Allocation {
            i,
            h,
            p,
            c,
            roads,
            areas,
            incident,
            by_route,
            taken,
            served,
            sites: out.sites,
            requests,
            a,
            millraces: vec![],
        };
        for o in offers {
            allocation.accept(o)?;
        }
        let Allocation {
            sites,
            requests,
            millraces,
            ..
        } = allocation;
        out.sites = sites;
        out.millraces = millraces;
        if let Some(r) = requests.first() {
            return Err(format!(
                "Requested {} has no supported site, access and service demand near {:?}",
                r.kind.label(),
                r.near
            ));
        }
        Ok(out)
    }
}

fn craft_label(c: Craft) -> &'static str {
    match c {
        Craft::Fire => "fire",
        Craft::Aurora => "aurora",
        Craft::Pressure => "pressure",
        Craft::Salt => "salt",
        Craft::Greenwood => "greenwood",
        Craft::Veil => "veil",
        Craft::Hallowed => "hallowed",
    }
}

impl Offer {
    fn matches(&self, lot: &Holding, r: &FacilityRequest) -> bool {
        self.kind == r.kind && distance(lot.entry, r.near) <= r.radius_m
    }
}

struct Site<'a, 'b> {
    i: &'b StreetInputs<'a>,
    lot: &'b Holding,
    area: &'b Neighborhood,
    route: &'b Link,
    building: Option<&'b Building>,
    p: &'b Premises,
    c: &'b ServiceControls,
}
type MakeOffer<'a> = dyn FnMut(ServiceKind, Option<Id>, Option<Craft>, f64) + 'a;

impl Site<'_, '_> {
    fn has_request(&self, kind: ServiceKind) -> bool {
        self.c
            .requests
            .iter()
            .any(|r| r.kind == kind && distance(r.near, self.lot.entry) <= r.radius_m)
    }

    fn defense(&self, offer: &mut MakeOffer<'_>) -> Result<(), String> {
        use crate::civilization::SettlementRole;
        if self.c.defenses <= 0.
            || !(self.route.kind == StreetKind::Principal && self.route.inherited)
        {
            return Ok(());
        }
        let public = matches!(
            self.lot.use_kind,
            HoldingUse::Common | HoldingUse::Civic | HoldingUse::Trading
        );
        if !public
            || self
                .building
                .is_some_and(|b| b.use_kind != Occupation::Institution)
        {
            return Ok(());
        }
        let Some(s) = self
            .i
            .urban
            .settlements
            .centers
            .iter()
            .find(|s| s.id == self.area.settlement)
        else {
            return Ok(());
        };
        let k = self.i.urban.kernel;
        let approach_position = xy(k.nearest_points(&pt(self.lot.entry), &self.route.axis())?[1]);
        let approach = self.route.source.unwrap_or(self.route.id);
        let on_external = self
            .i
            .urban
            .ways
            .segments
            .iter()
            .any(|w| w.id == approach && (w.from == s.id || w.to == s.id));

        // Prefer walked city gates/walls/bodies when present; fall back to the local neighborhood
        // boundary on standalone towns instead of raw oversized regional envelopes.
        let gate = self
            .i
            .layout
            .into_iter()
            .flat_map(|l| &l.works)
            .filter(|w| w.kind == WorkKind::Gate && w.related.contains(&approach))
            .map(|w| k.distance(&w.geometry, &pt(self.lot.entry)))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .any(|d| d < 36.);
        let near_wall = self
            .i
            .layout
            .into_iter()
            .flat_map(|l| &l.works)
            .filter(|w| w.kind == WorkKind::Wall)
            .map(|w| k.distance(&w.geometry, &pt(self.lot.entry)))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .any(|d| d < 32.);
        let edge = if let Some(body) = self.i.layout.and_then(|l| l.bodies.get(&s.id)) {
            k.boundary(body)?.map_or(f64::INFINITY, |b| {
                k.distance(&pt(approach_position), &b)
                    .unwrap_or(f64::INFINITY)
            })
        } else {
            k.boundary(&self.area.geometry)?.map_or(f64::INFINITY, |b| {
                k.distance(&pt(approach_position), &b)
                    .unwrap_or(f64::INFINITY)
            })
        };

        if !gate && !near_wall && !(on_external && edge < 42.) {
            return Ok(());
        }
        let role = matches!(
            s.role,
            SettlementRole::Market
                | SettlementRole::Port
                | SettlementRole::Pass
                | SettlementRole::Crossing
        );
        if role
            || self.area.demand.trade > 0.50
            || self.area.posture.fortification >= 0.45
            || gate
            || near_wall
            || self.has_request(ServiceKind::Watchpost)
        {
            offer(
                ServiceKind::Watchpost,
                Some(approach),
                None,
                self.c.defenses
                    * (1.1 + self.area.demand.trade + f64::from(gate) + 0.5 * f64::from(near_wall)),
            );
        }
        Ok(())
    }

    fn water(&self, offer: &mut MakeOffer<'_>) -> Result<(), String> {
        let Self {
            i,
            lot,
            area,
            building,
            ..
        } = self;
        let k = i.urban.kernel;
        let d = area.demand;
        let mut near_water = f64::INFINITY;
        for r in &i.urban.water.reaches {
            let dist = k.distance(&r.geometry, &pt(lot.entry))? - r.width_m * 0.5;
            near_water = near_water.min(dist);
            let race = self.c.requests.iter().any(|request| {
                request.kind == ServiceKind::Mill
                    && request.race.as_ref().is_some_and(|race| race.reach == r.id)
                    && distance(request.near, lot.entry) <= request.radius_m
            });
            let bank = k.distance(&r.geometry, &lot.geometry)? - r.width_m * 0.5;
            if bank < if race { 80. } else { 5. }
                && r.runoff_m3_s > 0.8
                && matches!(lot.use_kind, HoldingUse::WorkYard | HoldingUse::Field)
                && building.is_none_or(|b| b.use_kind == Occupation::Workshop)
            {
                offer(ServiceKind::Mill, Some(r.id), None, 1.0 + d.work);
            }
        }

        // Communal wells/cisterns: highest score near springs, but dug wells work on dry
        // public/court/square-facing ground without requiring a world-scale spring landform.
        let mut supply = f64::INFINITY;
        let mut near_spring = None;
        for spring in i
            .urban
            .water
            .landforms
            .iter()
            .filter(|s| s.kind == "spring")
        {
            let sd = k.distance(&spring.geometry, &lot.geometry)?;
            if sd < supply {
                supply = sd;
                if sd < 28. {
                    near_spring = Some(spring.id);
                }
            }
        }
        let ground = (i.ground)(lot.entry)?;
        let well_eligible = building.is_none()
            && ground.hazard < 0.78
            && (near_spring.is_some()
                || matches!(
                    lot.use_kind,
                    HoldingUse::Common | HoldingUse::Court | HoldingUse::Garden
                )
                || lot.square_facing
                || lot.corner);
        if well_eligible || (self.has_request(ServiceKind::Well) && building.is_none()) {
            let spring_bonus = if near_spring.is_some() { 1.4 } else { 0.0 };
            let public_bonus = if matches!(lot.use_kind, HoldingUse::Common | HoldingUse::Court) {
                0.35
            } else {
                0.0
            };
            offer(
                ServiceKind::Well,
                near_spring,
                None,
                1.05 + 0.55 * d.density + spring_bonus + public_bonus,
            );
        }

        self.sanitation(supply, near_water, ground.hazard, offer)
    }

    fn sanitation(
        &self,
        supply: f64,
        near_water: f64,
        hazard: f64,
        offer: &mut MakeOffer<'_>,
    ) -> Result<(), String> {
        let Self {
            i,
            lot,
            area,
            route,
            building,
            p,
            c,
        } = self;
        let spec = service_spec(ServiceKind::Sanitation);
        let d = area.demand;
        if d.density < spec.min_density && !self.has_request(ServiceKind::Sanitation) {
            return Ok(());
        }
        // Eligible on open Common/Court lots, vacant WorkYards, or back-lane/alley WorkYards
        // so ~95%-occupied dense urban blocks still site drainage/sanitation works.
        let eligible_lot = (building.is_none()
            && matches!(
                lot.use_kind,
                HoldingUse::Common | HoldingUse::Court | HoldingUse::WorkYard
            ))
            || (lot.use_kind == HoldingUse::WorkYard
                && matches!(route.kind, StreetKind::Alley | StreetKind::Lane)
                && building.is_some_and(|b| b.use_kind == Occupation::Warehouse));
        if !eligible_lot || supply <= 28. || near_water <= 12. || hazard >= 0.5 {
            return Ok(());
        }
        let lot_z = (i.urban.height)(lot.entry)?;
        let reach = c.walk_m * spec.reach_mult;
        let mut draining = false;
        for b in p
            .buildings
            .iter()
            .filter(|b| b.occupants() > 0 && distance(b.entrance, lot.entry) < reach)
        {
            if (i.urban.height)(b.entrance)? > lot_z + 0.08 {
                draining = true;
                break;
            }
        }
        if draining || self.has_request(ServiceKind::Sanitation) {
            offer(ServiceKind::Sanitation, None, None, 0.9 + d.density);
        }
        Ok(())
    }

    fn civic(&self, offer: &mut MakeOffer<'_>) {
        let Self {
            lot,
            area,
            building,
            c,
            ..
        } = self;
        let d = area.demand;
        let pkind = building.and_then(|b| b.premises_kind);
        let public = matches!(
            lot.use_kind,
            HoldingUse::Civic | HoldingUse::Court | HoldingUse::Common
        );

        if public && building.is_none() {
            offer(ServiceKind::Common, None, None, 0.85 + d.civic + d.green);
        }

        // Markets anchor on square-facing plazas, unbuilt civic/common grounds, or prime
        // corner merchant houses — never on arbitrary side-street shops.
        let market_site = (public && building.is_none() && (lot.square_facing || d.trade >= 0.35))
            || (lot.square_facing
                && building
                    .is_some_and(|b| matches!(b.use_kind, Occupation::Shop | Occupation::Inn)))
            || (lot.corner
                && matches!(
                    pkind,
                    Some(
                        PremisesKind::CountingHouse
                            | PremisesKind::GrandInn
                            | PremisesKind::TavernInn
                    )
                ))
            || self.has_request(ServiceKind::Market);
        if market_site {
            offer(ServiceKind::Market, None, None, 0.75 + d.trade * 1.4);
        }

        // Public workshops anchor on guildhalls, foundries, or larger street-fronting workyards.
        let workshop_site = matches!(pkind, Some(PremisesKind::Guildhall | PremisesKind::Foundry))
            || (building.is_some_and(|b| b.use_kind == Occupation::Workshop)
                && (lot.corner || lot.square_facing || lot.frontage_m >= 9.0))
            || self.has_request(ServiceKind::Workshop);
        if workshop_site {
            offer(ServiceKind::Workshop, None, None, 0.70 + d.work * 1.1);
        }

        // Shrines require real faith or Hallowed ground evidence.
        if (public || matches!(pkind, Some(PremisesKind::ShrineHall)))
            && (area.faith.is_some()
                || area.traits.contains(&DistrictTrait::HallowedGround)
                || self.has_request(ServiceKind::Shrine))
        {
            offer(
                ServiceKind::Shrine,
                area.faith,
                None,
                0.75 + d.civic + 0.65 * c.civic,
            );
        }

        // Schools require an institutional building and sufficient civic/wealth support.
        let school_spec = service_spec(ServiceKind::School);
        if building.is_some_and(|b| b.use_kind == Occupation::Institution)
            && ((area.wealth >= school_spec.min_wealth && d.density >= school_spec.min_density)
                || matches!(pkind, Some(PremisesKind::AcademyHall))
                || self.has_request(ServiceKind::School))
        {
            offer(
                ServiceKind::School,
                area.culture,
                None,
                0.70 + d.civic * area.wealth + 0.85 * c.civic,
            );
        }

        // Local magic-craft wards/sources appear ONLY when evidenced by city craft or magic traits.
        if let Some(craft) = evidenced_local_craft(area) {
            let ward_site = matches!(pkind, Some(PremisesKind::CraftSanctuary))
                || (public && (lot.square_facing || lot.corner || building.is_none()))
                || self.has_request(ServiceKind::CraftWard);
            if ward_site {
                offer(
                    ServiceKind::CraftWard,
                    None,
                    Some(craft),
                    0.95 + 0.65 * d.civic + 0.45 * c.civic,
                );
            }
        }
    }
}

struct Allocation<'a, 'b> {
    i: &'b StreetInputs<'a>,
    h: &'b Holdings,
    p: &'b Premises,
    c: &'b ServiceControls,
    roads: BTreeMap<Id, &'b Link>,
    areas: BTreeMap<Id, &'b Neighborhood>,
    incident: BTreeMap<Id, Vec<&'b Link>>,
    by_route: BTreeMap<Id, Vec<&'b Building>>,
    taken: BTreeSet<Id>,
    served: BTreeSet<(ServiceKind, Id)>,
    sites: Vec<Facility>,
    requests: Vec<FacilityRequest>,
    a: &'b AccessNetwork,
    millraces: Vec<Millrace>,
}

impl Allocation<'_, '_> {
    fn accept(&mut self, o: Offer) -> Result<(), String> {
        let lot = &self.h.lots[o.lot];
        if self.taken.contains(&lot.id) {
            return Ok(());
        }
        let Some(route) = self.roads.get(&lot.street).copied() else {
            return Ok(());
        };
        let Some(area) = self.areas.get(&lot.area).copied() else {
            return Ok(());
        };
        let spec = service_spec(o.kind);
        let request = self.requests.iter().position(|r| o.matches(lot, r));
        if request.is_none()
            && (self.c.coverage == 0.
                || area.demand.density < spec.min_density
                || o.score < 0.72 - 0.45 * self.c.coverage)
        {
            return Ok(());
        }

        let reach = (self.c.walk_m * spec.reach_mult).clamp(55.0, 520.0);

        // Enforce minimum same-kind separation so facilities never stack across street loops.
        if request.is_none() {
            let spacing = spec.min_spacing_m * (1.22 - 0.42 * self.c.coverage);
            if self
                .sites
                .iter()
                .any(|s| s.kind == o.kind && distance(s.entry, lot.entry) < spacing)
            {
                return Ok(());
            }
            if self.is_duplicated_by_parent(o.kind, lot.entry, reach) {
                return Ok(());
            }
        }

        let neighborhoods = walk(route, lot.entry, reach, &self.incident, &self.by_route);
        let mut users = Vec::new();
        let mut demand = 0u64;
        for b in neighborhoods {
            if !self.served.contains(&(o.kind, b.id)) {
                users.push(b.id);
                demand += b
                    .occupants()
                    .max(if b.use_kind == Occupation::Home { 0 } else { 2 });
            }
        }
        if demand == 0
            || request.is_none()
                && (demand as f64) < spec.base_need / (0.35 + 1.15 * self.c.coverage)
        {
            return Ok(());
        }

        let building = o.building.map(|n| &self.p.buildings[n]);
        let Some((geometry, entry)) = facility_geometry(
            self.i.urban.kernel,
            lot,
            o.kind,
            building,
            demand,
            self.c.quality,
        )?
        else {
            return Ok(());
        };
        let race = request.and_then(|r| {
            self.requests[r]
                .race
                .as_ref()
                .map(|race| (&self.requests[r], race))
        });
        for kept in &self.c.protected {
            if self
                .i
                .urban
                .kernel
                .relation(kept, &geometry, Predicate::Intersects)?
            {
                return Ok(());
            }
        }
        if let Some((r, plan)) = race {
            if o.evidence != Some(plan.reach)
                || self.millraces.iter().any(|other| other.reach == plan.reach)
            {
                return Ok(());
            }
            let site = MillSite {
                facility: r.id,
                lot,
                geometry: &geometry,
                access: self.a,
                holdings: self.h,
                premises: self.p,
                protected: &self.c.protected,
            };
            let Some(work) = Millrace::plan(self.i, plan, site)? else {
                return Ok(());
            };
            self.millraces.push(work);
        }

        let id = request
            .map(|r| self.requests.remove(r).id)
            .unwrap_or_else(|| child(lot.id, o.kind.label()));
        self.served.extend(users.iter().map(|u| (o.kind, *u)));
        self.taken.insert(lot.id);
        self.sites.push(Facility {
            id,
            kind: o.kind,
            lot: lot.id,
            route: lot.street,
            published_way: lot.published_way,
            geometry,
            entry,
            premises: building.map(|b| b.id),
            evidence: o.evidence,
            craft: o.craft,
            service_users: users,
            walk_m: reach,
            condition: (self.c.upkeep + area.wealth) * 0.5,
        });

        Ok(())
    }

    /// Suppress local works that would duplicate an already-sited RegionalPlace, City MajorWork/
    /// Hotspot, or City Park within the facility's service reach.
    fn is_duplicated_by_parent(&self, kind: ServiceKind, at: Point, reach: f64) -> bool {
        let dedup_r = reach * 0.85;
        for s in &self.i.urban.places.sites {
            if distance(s.center, at) < dedup_r && regional_place_covers(s.kind, kind) {
                return true;
            }
        }
        if let Some(program) = self.i.program {
            for dest in &program.destinations {
                let r = dest.influence_m.max(dedup_r * 0.75).min(dedup_r * 1.25);
                if distance(dest.center, at) < r && destination_covers(dest, kind) {
                    return true;
                }
            }
        }
        if kind == ServiceKind::Common {
            if let Some(layout) = self.i.layout {
                let k = self.i.urban.kernel;
                for w in layout.works.iter().filter(|w| w.kind == WorkKind::Park) {
                    if k.distance(&w.geometry, &pt(at)).unwrap_or(f64::INFINITY) < reach * 0.55 {
                        return true;
                    }
                }
            }
        }
        false
    }
}

fn regional_place_covers(place: PlaceKind, service: ServiceKind) -> bool {
    matches!(
        (place, service),
        (
            PlaceKind::Sanctuary | PlaceKind::Temple,
            ServiceKind::Shrine
        ) | (
            PlaceKind::MarketHall | PlaceKind::Harbor | PlaceKind::Waystation,
            ServiceKind::Market
        ) | (PlaceKind::Academy, ServiceKind::School)
            | (PlaceKind::ForgeHall, ServiceKind::Workshop)
            | (
                PlaceKind::Fortress | PlaceKind::Palace,
                ServiceKind::Watchpost
            )
            | (
                PlaceKind::IceArchive
                    | PlaceKind::SoundingStation
                    | PlaceKind::OathCourt
                    | PlaceKind::DoorHouse
                    | PlaceKind::HealingSpring,
                ServiceKind::CraftWard
            )
    )
}

fn destination_covers(dest: &Destination, service: ServiceKind) -> bool {
    if dest.is_park() {
        return service == ServiceKind::Common;
    }
    if !matches!(
        dest.kind,
        DestinationKind::MajorWork | DestinationKind::Hotspot
    ) {
        return false;
    }
    let label = dest.label.to_ascii_lowercase();
    match service {
        ServiceKind::Shrine => {
            label.contains("temple")
                || label.contains("sanctuary")
                || label.contains("shrine")
                || label.contains("cathedral")
        }
        ServiceKind::Market => {
            label.contains("market")
                || label.contains("bazaar")
                || label.contains("exchange")
                || label.contains("harbor")
        }
        ServiceKind::School => {
            label.contains("academy")
                || label.contains("college")
                || label.contains("library")
                || label.contains("school")
        }
        ServiceKind::Workshop => {
            label.contains("foundry")
                || label.contains("forge")
                || label.contains("dockyard")
                || label.contains("arsenal")
        }
        ServiceKind::Watchpost => {
            label.contains("citadel")
                || label.contains("fortress")
                || label.contains("palace")
                || label.contains("keep")
                || label.contains("garrison")
        }
        ServiceKind::CraftWard => {
            label.contains("ward")
                || label.contains("sanctum")
                || label.contains("observatory")
                || label.contains("archive")
                || label.contains("spire")
                || label.contains("vault")
        }
        _ => false,
    }
}

/// Build a non-circular, lot-aligned footprint for a local facility (never circular `k.buffer`
/// blobs). Building-housed facilities reuse their constituent building's geometry and entrance.
fn facility_geometry(
    k: &dyn SpatialKernel,
    lot: &Holding,
    kind: ServiceKind,
    building: Option<&Building>,
    demand: u64,
    quality: f64,
) -> Result<Option<(Geometry, Point)>, String> {
    if let Some(b) = building {
        return Ok(Some((b.geometry.clone(), b.entrance)));
    }
    let interior = xy(k.interior_position(&lot.geometry)?);
    let shape = match kind {
        ServiceKind::Well => {
            super::holdings::rectangle(interior, lot.bearing, lot.inward, [-1.3, 1.3], [-1.3, 1.3])
        }
        ServiceKind::Sanitation => {
            super::holdings::rectangle(interior, lot.bearing, lot.inward, [-2.0, 2.0], [-1.6, 1.6])
        }
        ServiceKind::Watchpost => {
            super::holdings::rectangle(interior, lot.bearing, lot.inward, [-2.2, 2.2], [-2.6, 2.6])
        }
        ServiceKind::CraftWard => {
            super::holdings::rectangle(interior, lot.bearing, lot.inward, [-1.9, 1.9], [-1.9, 1.9])
        }
        ServiceKind::Market | ServiceKind::Common => {
            // Inset polygon following the actual parcel walls (non-circular market/meeting apron).
            k.buffer(&lot.geometry, -0.45)?
                .and_then(polygon)
                .unwrap_or_else(|| lot.geometry.clone())
        }
        _ => {
            let half = ((demand as f64).sqrt() * (0.35 + 0.55 * quality)).clamp(2.5, 9.0);
            super::holdings::rectangle(
                interior,
                lot.bearing,
                lot.inward,
                [-half, half],
                [-half * 0.82, half * 0.82],
            )
        }
    };
    let Some(site) = k
        .overlay(&lot.geometry, &shape, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };
    let entry = xy(k.nearest_points(&pt(lot.entry), &site)?[1]);
    let approach = passage(lot.entry, entry);
    if !k.relation(&lot.geometry, &approach, Predicate::Covers)? && distance(lot.entry, entry) > 1.2
    {
        return Ok(None);
    }
    Ok(Some((site, entry)))
}

fn walk<'a>(
    start: &Link,
    entry: Point,
    reach: f64,
    incident: &BTreeMap<Id, Vec<&Link>>,
    buildings: &BTreeMap<Id, Vec<&'a Building>>,
) -> Vec<&'a Building> {
    let mut queue = BinaryHeap::new();
    let mut best = BTreeMap::new();
    let mut users = BTreeMap::new();
    let start_len = start.length_m();
    for (node, p) in [(start.from_node, start.from), (start.to_node, start.to)] {
        let d = distance(p, entry).min(start_len);
        let cost = (d * 100.).round() as u64;
        queue.push((std::cmp::Reverse(cost), node));
        best.insert(node, cost);
    }
    let mut visit = |route: Id, p: Point, remaining: f64| {
        for b in buildings
            .get(&route)
            .into_iter()
            .flatten()
            .filter(|b| distance(p, b.entrance) <= remaining)
        {
            users.insert(b.id, *b);
        }
    };
    visit(start.id, entry, reach);
    while let Some((std::cmp::Reverse(cost), node)) = queue.pop() {
        if cost > best[&node] || cost as f64 > reach * 100. {
            continue;
        }
        let Some(edges) = incident.get(&node) else {
            continue;
        };
        for l in edges {
            let (p, next) = if l.from_node == node {
                (l.from, l.to_node)
            } else {
                (l.to, l.from_node)
            };
            visit(l.id, p, reach - cost as f64 * 0.01);
            let new = cost + (l.length_m() * 100.).round() as u64;
            if new as f64 <= reach * 100. && best.get(&next).is_none_or(|previous| new < *previous)
            {
                queue.push((std::cmp::Reverse(new), next));
                best.insert(next, new);
            }
        }
    }
    users.into_values().collect()
}
