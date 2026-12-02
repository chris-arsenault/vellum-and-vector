use super::*;
use crate::civilization::PlaceKind;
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
}
impl ServiceKind {
    fn label(self) -> &'static str {
        match self {
            Self::Well => "well",
            Self::Mill => "mill",
            Self::Market => "market",
            Self::Workshop => "public-workshop",
            Self::Sanitation => "sanitation",
            Self::Shrine => "shrine",
            Self::School => "school",
            Self::Common => "meeting-ground",
            Self::Watchpost => "watchhouse",
        }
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
    pub permit_water_works: bool,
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
            permit_water_works: false,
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
    score: f64,
}
impl LocalWorks {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.sites.iter().map(|s|feature(s.id,"landmarks",s.kind.label(),s.geometry.clone(),json!({
        "holding":s.lot,"route":s.published_way,"span":s.route,"entrance":s.entry,"premises":s.premises,"evidence":s.evidence,"serviceUsers":s.service_users,"walkM":s.walk_m,"condition":s.condition
    }))).collect()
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
            if !c.permit_water_works || r.kind != ServiceKind::Mill {
                return Err(
                    "A millrace requires a mill request and permission to alter water".into(),
                );
            }
        }
        let k = i.urban.kernel;
        let mut out = Self::default();
        let roads: BTreeMap<_, _> = a.links.iter().map(|l| (l.id, l)).collect();
        let areas: BTreeMap<_, _> = a.areas.iter().map(|area| (area.id, area)).collect();
        let buildings: BTreeMap<_, _> = p
            .buildings
            .iter()
            .enumerate()
            .map(|(n, b)| (b.lot, n))
            .collect();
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
            let b = buildings.get(&lot.id).copied();
            let site = Site {
                i,
                lot,
                area: areas[&lot.area],
                building: b.map(|n| &p.buildings[n]),
                p,
                c,
            };
            let mut offer = |kind, evidence, score: f64| {
                offers.push(Offer {
                    kind,
                    lot: lot_n,
                    building: b,
                    evidence,
                    score: score * (0.8 + 0.4 * draw.nth(kind as i32).unit(lot.entry)),
                })
            };

            site.water(&mut offer)?;
            site.civic(&mut offer);
            site.defense(roads[&lot.street], &mut offer)?;
        }
        let requests = c.requests.clone();
        let requested = |o: &Offer, r: &FacilityRequest| {
            o.kind == r.kind && distance(h.lots[o.lot].entry, r.near) <= r.radius_m
        };
        offers.sort_by(|x, y| {
            let score = |o: &Offer| {
                o.score
                    + if requests.iter().any(|r| requested(o, r)) {
                        10.
                    } else {
                        0.
                    }
            };
            score(y).total_cmp(&score(x)).then(x.lot.cmp(&y.lot))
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
impl Offer {
    fn matches(&self, lot: &Holding, r: &FacilityRequest) -> bool {
        self.kind == r.kind && distance(lot.entry, r.near) <= r.radius_m
    }
}
struct Site<'a, 'b> {
    i: &'b StreetInputs<'a>,
    lot: &'b Holding,
    area: &'b Neighborhood,
    building: Option<&'b Building>,
    p: &'b Premises,
    c: &'b ServiceControls,
}
type MakeOffer<'a> = dyn FnMut(ServiceKind, Option<Id>, f64) + 'a;
impl Site<'_, '_> {
    fn defense(&self, route: &Link, offer: &mut MakeOffer<'_>) -> Result<(), String> {
        use crate::civilization::SettlementRole;
        if self.c.defenses <= 0. || !(route.kind == StreetKind::Principal && route.inherited) {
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
        let Some(limit) = k.boundary(&s.envelope)? else {
            return Ok(());
        };
        let approach_position = xy(k.nearest_points(&pt(self.lot.entry), &route.axis())?[1]);
        let edge = k.distance(&pt(approach_position), &limit)?;
        let approach = route.source.unwrap_or(route.id);
        let on_external = self
            .i
            .urban
            .ways
            .segments
            .iter()
            .any(|w| w.id == approach && (w.from == s.id || w.to == s.id));
        let gate = self
            .i
            .layout
            .into_iter()
            .flat_map(|l| &l.works)
            .filter(|w| w.kind == WorkKind::Gate && w.related.contains(&approach))
            .map(|w| k.distance(&w.geometry, &pt(self.lot.entry)))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .any(|d| d < 28.);
        if !gate && !(on_external && edge < 40.) {
            return Ok(());
        }
        let role = matches!(
            s.role,
            SettlementRole::Market
                | SettlementRole::Port
                | SettlementRole::Pass
                | SettlementRole::Crossing
        );
        if role || self.area.demand.trade > 0.55 || gate {
            offer(
                ServiceKind::Watchpost,
                Some(approach),
                self.c.defenses * (1.3 + self.area.demand.trade + f64::from(gate)),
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
            if bank < if race { 80. } else { 4. }
                && r.runoff_m3_s > 0.8
                && matches!(lot.use_kind, HoldingUse::WorkYard | HoldingUse::Field)
                && building.is_none_or(|b| b.use_kind == Occupation::Workshop)
            {
                offer(ServiceKind::Mill, Some(r.id), 1. + d.work);
            }
        }
        let mut supply = f64::INFINITY;
        for spring in i
            .urban
            .water
            .landforms
            .iter()
            .filter(|s| s.kind == "spring")
        {
            let d = k.distance(&spring.geometry, &lot.geometry)?;
            supply = supply.min(d);
            if d < 8. && building.is_none() {
                offer(ServiceKind::Well, Some(spring.id), 2.);
            }
        }

        self.sanitation(supply, near_water, offer)
    }
    fn sanitation(
        &self,
        supply: f64,
        near_water: f64,
        offer: &mut MakeOffer<'_>,
    ) -> Result<(), String> {
        let Self {
            i,
            lot,
            area,
            building,
            p,
            c,
        } = self;
        let d = area.demand;
        let lot_z = (i.urban.height)(lot.entry)?;
        if building.is_none()
            && supply > 35.
            && near_water > 15.
            && matches!(lot.use_kind, HoldingUse::Common | HoldingUse::WorkYard)
            && (i.ground)(lot.entry)?.hazard < 0.5
        {
            let mut draining = false;
            for b in p
                .buildings
                .iter()
                .filter(|b| b.occupants() > 0 && distance(b.entrance, lot.entry) < c.walk_m)
            {
                if (i.urban.height)(b.entrance)? > lot_z + 0.1 {
                    draining = true;
                    break;
                }
            }
            if draining {
                offer(ServiceKind::Sanitation, None, 1. + d.density);
            }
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
        let public = matches!(
            lot.use_kind,
            HoldingUse::Civic | HoldingUse::Court | HoldingUse::Common
        );
        if public && building.is_none() {
            offer(ServiceKind::Common, None, d.civic + d.green);
        }
        if public && building.is_none()
            || building.is_some_and(|b| matches!(b.use_kind, Occupation::Shop | Occupation::Inn))
        {
            offer(ServiceKind::Market, None, d.trade * 1.5);
        }
        if building.is_some_and(|b| b.use_kind == Occupation::Workshop) {
            offer(ServiceKind::Workshop, None, d.work);
        }
        if public && area.faith.is_some() {
            offer(ServiceKind::Shrine, area.faith, d.civic + 0.6 * c.civic);
        }
        if building.is_some_and(|b| b.use_kind == Occupation::Institution) {
            offer(
                ServiceKind::School,
                area.culture,
                d.civic * area.wealth + c.civic,
            );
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
        let request = self.requests.iter().position(|r| o.matches(lot, r));
        if request.is_none() && (self.c.coverage == 0. || o.score < 0.62 - 0.45 * self.c.coverage) {
            return Ok(());
        }
        let inherited = self.i.urban.places.sites.iter().filter(|s| {
            matches!(
                (s.kind, o.kind),
                (PlaceKind::Sanctuary, ServiceKind::Shrine)
                    | (PlaceKind::MarketHall, ServiceKind::Market)
            )
        });
        if inherited
            .into_iter()
            .any(|s| distance(s.center, lot.entry) < self.c.walk_m)
        {
            return Ok(());
        }
        let route = self.roads[&lot.street];
        let neighborhoods = walk(
            route,
            lot.entry,
            self.c.walk_m,
            &self.incident,
            &self.by_route,
        );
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
        let need = match o.kind {
            ServiceKind::School => 24.,
            ServiceKind::Mill => 14.,
            ServiceKind::Market => 16.,
            ServiceKind::Watchpost => 18.,
            _ => 7.,
        };
        if demand == 0 || request.is_none() && (demand as f64) < need / (0.35 + self.c.coverage) {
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
            service_users: users,
            walk_m: self.c.walk_m,
            condition: (self.c.upkeep + self.areas[&lot.area].wealth) * 0.5,
        });

        Ok(())
    }
}
fn facility_geometry(
    k: &dyn SpatialKernel,
    lot: &Holding,
    kind: ServiceKind,
    building: Option<&Building>,
    demand: u64,
    quality: f64,
) -> Result<Option<(Geometry, Point)>, String> {
    Ok(Some(if let Some(b) = building {
        (b.geometry.clone(), b.entrance)
    } else {
        let interior = xy(k.interior_position(&lot.geometry)?);
        let radius = match kind {
            ServiceKind::Well => 1.4,
            ServiceKind::Sanitation => 2.0,
            _ => (demand as f64).sqrt() * (0.4 + quality),
        };
        let shape = if kind == ServiceKind::Watchpost {
            Some(super::holdings::rectangle(
                interior,
                lot.bearing,
                lot.inward,
                [-2., 2.],
                [-2.5, 2.5],
            ))
        } else {
            k.buffer(&pt(interior), radius)?
        };
        let Some(site) = shape else {
            return Ok(None);
        };
        let Some(site) = k
            .overlay(&lot.geometry, &site, Overlay::Intersection)?
            .and_then(polygon)
        else {
            return Ok(None);
        };
        let entry = xy(k.nearest_points(&pt(lot.entry), &site)?[1]);
        if !k.relation(&lot.geometry, &passage(lot.entry, entry), Predicate::Covers)? {
            return Ok(None);
        }
        (site, entry)
    }))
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
    for (node, p) in [(start.from_node, start.from), (start.to_node, start.to)] {
        let cost = (distance(p, entry) * 100.).round() as u64;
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
        for l in &incident[&node] {
            let (p, next) = if l.from_node == node {
                (l.from, l.to_node)
            } else {
                (l.to, l.from_node)
            };
            visit(l.id, p, reach - cost as f64 * 0.01);
            let new = cost + (distance(l.from, l.to) * 100.).round() as u64;
            if new as f64 <= reach * 100. && best.get(&next).is_none_or(|previous| new < *previous)
            {
                queue.push((std::cmp::Reverse(new), next));
                best.insert(next, new);
            }
        }
    }
    users.into_values().collect()
}
