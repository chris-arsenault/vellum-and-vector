//! Powers and the ground they hold. A people's way of governing sets the form its
//! powers take: a kingdom or a temple domain holds the land its seat's reach covers; a
//! council of towns shares its land among several seats; merchant cities each hold a
//! close hinterland and join into a league along the sea lanes their trade runs on;
//! a khanate holds the herding range and not the fields; clans hold small lands of their
//! own. Each power's reach grows with its seat and falls away with travel, and where two
//! reach the same ground the stronger holds it and the other still claims it. Ground no
//! power reaches is held by none. A people overrun in the past still has its old land
//! claimed for it. Rivals contest ground, powers of one faith that trade much are
//! allies, and a small power whose seat lies within a great one's claim pays it tribute.
use super::country::{Country, Mode};
use super::peoples::{Cultures, FolkRank, Governance, Pattern};
use super::*;
use crate::{chance::Front, hydrology::StationGrid};

/// The form a power takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Form {
    Kingdom,
    /// Towns ruled together by a council, each keeping its own seat.
    Confederacy,
    CityState,
    /// Merchant cities joined along the sea lanes.
    League,
    /// Holy ground ruled from a temple.
    TempleDomain,
    Khanate,
    Chiefdom,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Relation {
    Rival,
    Ally,
    /// Pays tribute to the other.
    Tributary,
    /// Belongs to the other, a league.
    Member,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Polity {
    pub id: Id,
    pub capital: Id,
    pub center: Point,
    /// The ground it holds.
    pub territory: Geometry,
    /// The ground it claims, held or not.
    pub claim: Geometry,
    #[serde(default = "kingdom")]
    pub form: Form,
    /// The people whose way of governing it follows.
    #[serde(default)]
    pub people: Option<Id>,
    /// Its other seats: regional capitals, or a league's member cities.
    pub seats: Vec<Id>,
    pub controlled: Vec<Id>,
    /// Places it holds that another claims.
    pub contested: Vec<Id>,
    #[serde(default)]
    pub relations: Vec<(Id, Relation)>,
}
fn kingdom() -> Form {
    Form::Kingdom
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Realms {
    pub polities: Vec<Polity>,
    #[serde(default)]
    grid: Option<StationGrid>,
    /// Each station's holder, an index into `polities`.
    #[serde(default)]
    control: Vec<u16>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RealmControls {
    /// More, smaller powers toward one.
    pub fragmentation: f64,
    /// Further reach from a power's seat toward one.
    pub centralization: f64,
    /// Wider claims beyond held ground toward one.
    pub frontier: f64,
    pub independent: Vec<Id>,
    pub allegiance: BTreeMap<Id, Id>,
}
impl Default for RealmControls {
    fn default() -> Self {
        Self {
            fragmentation: 0.5,
            centralization: 0.55,
            frontier: 0.45,
            independent: vec![],
            allegiance: Default::default(),
        }
    }
}
const FREE: u16 = u16::MAX;
/// Metres of travel a power whose seat holds a hundred thousand people reaches, by form.
fn reach_m(form: Form) -> f64 {
    match form {
        Form::Kingdom | Form::TempleDomain => 380_000.,
        Form::Confederacy => 260_000.,
        Form::Khanate => 600_000.,
        Form::CityState | Form::League => 90_000.,
        Form::Chiefdom => 70_000.,
    }
}
impl Realms {
    /// The power holding the ground at `p`.
    pub fn holder(&self, p: Point) -> Option<&Polity> {
        let c = self.grid.as_ref()?.around(p)?;
        let (i, _) = c.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let k = *self.control.get(i)?;
        (k != FREE).then(|| self.polities.get(k as usize)).flatten()
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.polities
            .iter()
            .flat_map(|r| {
                let facts = json!({
                    "capital": r.capital, "form": r.form, "people": r.people, "seats": r.seats,
                    "controlled": r.controlled, "contested": r.contested, "relations": r.relations,
                });
                let holds = r.controlled.iter().map(|s| {
                    let role = if *s == r.capital {
                        Some("capital")
                    } else if r.seats.contains(s) {
                        Some("regionalCapital")
                    } else {
                        None
                    };
                    let mut facts = json!({"polityId": r.id, "contested": r.contested.contains(s)});
                    if let (Some(role), Some(map)) = (role, facts.as_object_mut()) {
                        map.insert("settlementRole".into(), json!(role));
                    }
                    feature(
                        Id::v5(r.id, &s.to_bytes()),
                        "realms",
                        "hold",
                        point(r.center),
                        json!({"describes": s, "facts": facts}),
                    )
                });
                [
                    feature(r.id, "realms", "realm", r.territory.clone(), facts),
                    feature(
                        child(r.id, "claim"),
                        "realms",
                        "claim",
                        r.claim.clone(),
                        json!({"realm": r.id, "capital": r.capital, "form": r.form}),
                    ),
                ]
                .into_iter()
                .chain(holds)
                .collect::<Vec<_>>()
            })
            .collect()
    }
    pub fn generate(
        c: &Country<'_>,
        up: &Upstream<'_>,
        seed: u64,
        controls: &RealmControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.fragmentation,
            controls.centralization,
            controls.frontier,
        ])?;
        let settlements = up.get::<Settlements>()?;
        let cultures = up.get::<Cultures>()?;
        let economy = up.get::<Economy>()?;
        let draw = Chance::for_seed(seed, "political seats");
        if let Some(parent) = parent {
            return Self::inherited(c, settlements, parent);
        }
        let mut seats = seat(c, settlements, cultures, controls, draw)?;
        for id in &controls.independent {
            let s = settlements
                .centers
                .iter()
                .find(|s| s.id == *id)
                .ok_or("An independent city must exist in the map")?;
            if !seats.iter().any(|x| x.settlement == *id) {
                seats.push(Seat {
                    settlement: *id,
                    station: c
                        .station(s.center)
                        .ok_or("An independent city must stand on the map")?,
                    form: Form::CityState,
                    people: None,
                    strength: 1.,
                });
            }
        }
        let mut out = Self {
            grid: Some(c.s.land.grid),
            control: vec![FREE; c.len()],
            ..Default::default()
        };
        let (held, claimed) = spread(c, &seats, controls, draw);
        out.control = held.iter().map(|h| h.map_or(FREE, |k| k as u16)).collect();
        for (k, s) in seats.iter().enumerate() {
            let site = settlements
                .centers
                .iter()
                .find(|x| x.id == s.settlement)
                .ok_or("Missing political seat")?;
            out.polities.push(Polity {
                id: child(s.settlement, "polity"),
                capital: s.settlement,
                center: site.center,
                territory: site.envelope.clone(),
                claim: site.envelope.clone(),
                form: s.form,
                people: s.people,
                seats: vec![],
                controlled: vec![],
                contested: vec![],
                relations: vec![],
            });
            let mine: Vec<usize> = (0..c.len()).filter(|&i| held[i] == Some(k)).collect();
            if let Some(g) = c.outline(&mine)? {
                out.polities[k].territory = g;
            }
            let claims: Vec<usize> = (0..c.len())
                .filter(|&i| claimed[i].contains(&k) || held[i] == Some(k))
                .collect();
            if let Some(g) = c.outline(&claims)? {
                out.polities[k].claim = g;
            }
        }
        out.past_claims(c, cultures)?;
        out.hold_places(c, settlements, &claimed, controls)?;
        out.leagues(c, settlements, economy);
        out.relate(c, settlements, economy, &claimed);
        Ok(out)
    }
    /// A refined map lies under its parent's powers: each station is held by whoever
    /// holds its point on the parent.
    fn inherited(
        c: &Country<'_>,
        settlements: &Settlements,
        parent: &Self,
    ) -> Result<Self, String> {
        let mut out = Self {
            polities: parent.polities.clone(),
            grid: Some(c.s.land.grid),
            control: vec![FREE; c.len()],
        };
        for i in 0..c.len() {
            if let Some(p) = parent.holder(c.point(i)) {
                out.control[i] = out
                    .polities
                    .iter()
                    .position(|q| q.id == p.id)
                    .map_or(FREE, |k| k as u16);
            }
        }
        for (k, p) in out.polities.iter_mut().enumerate() {
            let mine: Vec<usize> = (0..c.len())
                .filter(|&i| out.control[i] == k as u16)
                .collect();
            if let Some(g) = c.outline(&mine)? {
                p.territory = g;
            }
            p.controlled = settlements
                .centers
                .iter()
                .filter(|s| {
                    c.station(s.center)
                        .is_some_and(|i| out.control[i] == k as u16)
                })
                .map(|s| s.id)
                .collect();
        }
        out.polities.retain(|p| {
            !p.controlled.is_empty() || p.relations.iter().any(|r| r.1 == Relation::Member)
        });
        let ids: Vec<Id> = out.polities.iter().map(|p| p.id).collect();
        out.control = out
            .control
            .iter()
            .map(|&k| {
                if k == FREE {
                    FREE
                } else {
                    parent
                        .polities
                        .get(k as usize)
                        .and_then(|p| ids.iter().position(|id| *id == p.id))
                        .map_or(FREE, |v| v as u16)
                }
            })
            .collect();
        Ok(out)
    }
    /// Claims for overrun peoples: where a people was overrun and still has a power of
    /// its own, that power claims its old land.
    fn past_claims(&mut self, c: &Country<'_>, cultures: &Cultures) -> Result<(), String> {
        let lookup = cultures.lookup(c.s.d.kernel)?;
        for k in 0..self.polities.len() {
            let Some(people) = self.polities[k].people else {
                continue;
            };
            let lost: Vec<usize> = (0..c.len())
                .filter(|&i| {
                    lookup
                        .at(c.point(i))
                        .ok()
                        .flatten()
                        .and_then(|h| h.former)
                        .is_some_and(|f| f.id == people)
                })
                .collect();
            if lost.len() < 4 {
                continue;
            }
            if let Some(g) = c.outline(&lost)? {
                let joined =
                    c.s.d
                        .kernel
                        .union_all(&[self.polities[k].claim.clone(), g])?
                        .and_then(polygon);
                if let Some(j) = joined {
                    self.polities[k].claim = j;
                }
            }
        }
        Ok(())
    }
    fn hold_places(
        &mut self,
        c: &Country<'_>,
        settlements: &Settlements,
        claimed: &[Vec<usize>],
        controls: &RealmControls,
    ) -> Result<(), String> {
        for s in &settlements.centers {
            let Some(i) = c.station(s.center) else {
                continue;
            };
            let forced = controls.allegiance.get(&s.id).copied();
            let holder = match forced {
                Some(id) => Some(
                    self.polities
                        .iter()
                        .position(|p| p.id == id || p.capital == id)
                        .ok_or("Required polity does not exist")?,
                ),
                None => (self.control[i] != FREE).then_some(self.control[i] as usize),
            };
            let Some(k) = holder else { continue };
            let p = &mut self.polities[k];
            p.controlled.push(s.id);
            if s.id != p.capital && s.order >= Order::City {
                p.seats.push(s.id);
            }
            if claimed[i].iter().any(|&o| o != k) && s.id != p.capital {
                p.contested.push(s.id);
            }
        }
        Ok(())
    }
    /// Merchant cities of one people that trade much with each other by sea join a
    /// league under the greatest of them.
    fn leagues(&mut self, c: &Country<'_>, settlements: &Settlements, economy: &Economy) {
        let _ = c;
        let merchants: Vec<usize> = (0..self.polities.len())
            .filter(|&k| self.polities[k].form == Form::CityState)
            .collect();
        let mut joined: BTreeSet<usize> = BTreeSet::new();
        for &k in &merchants {
            if joined.contains(&k) {
                continue;
            }
            let people = self.polities[k].people;
            let mut members = vec![k];
            for &m in &merchants {
                if m == k || joined.contains(&m) || self.polities[m].people != people {
                    continue;
                }
                let (a, b) = (self.polities[k].capital, self.polities[m].capital);
                let trade = economy.exchanges.iter().any(|e| {
                    e.mode == Mode::Sea
                        && ((e.from == a && e.to == b) || (e.from == b && e.to == a))
                });
                if trade {
                    members.push(m);
                }
            }
            if members.len() < 3 {
                continue;
            }
            let census = |k: usize| {
                settlements
                    .centers
                    .iter()
                    .find(|s| s.id == self.polities[k].capital)
                    .and_then(|s| s.census)
                    .unwrap_or(0)
            };
            let head = *members.iter().max_by_key(|&&m| census(m)).unwrap_or(&k);
            let head_id = self.polities[head].id;
            self.polities[head].form = Form::League;
            for &m in &members {
                joined.insert(m);
                if m == head {
                    continue;
                }
                let capital = self.polities[m].capital;
                self.polities[head].seats.push(capital);
                self.polities[m].relations.push((head_id, Relation::Member));
            }
        }
    }
    /// Rivals contest ground; powers of one faith whose places trade much are allies;
    /// a small power whose seat lies in a great one's claim pays it tribute.
    fn relate(
        &mut self,
        c: &Country<'_>,
        settlements: &Settlements,
        economy: &Economy,
        claimed: &[Vec<usize>],
    ) {
        let picture = Diplomacy::of(self, c, settlements, economy, claimed);
        let n = self.polities.len();
        let mut found: Vec<Vec<(Id, Relation)>> = vec![vec![]; n];
        for (a, out) in found.iter_mut().enumerate() {
            let friends = picture.friends(a);
            for b in (0..n).filter(|&b| b != a) {
                if let Some(r) = picture.relation(&friends, a, b) {
                    out.push((self.polities[b].id, r));
                }
            }
        }
        for (p, rel) in self.polities.iter_mut().zip(found) {
            for r in rel {
                if !p.relations.iter().any(|x| x.0 == r.0) {
                    p.relations.push(r);
                }
            }
        }
    }
}
/// How the powers of a map stand to each other: the ground each holds that another
/// claims, the faith of each seat, and the trade between their places.
struct Diplomacy {
    contest: Vec<Vec<usize>>,
    faith: Vec<Option<Id>>,
    trade: Vec<Vec<usize>>,
    /// The places each holds.
    size: Vec<usize>,
    /// The stations each holds.
    ground: Vec<usize>,
    /// The powers whose claim each power's seat lies in.
    within: Vec<Vec<usize>>,
}
impl Diplomacy {
    fn of(
        r: &Realms,
        c: &Country<'_>,
        settlements: &Settlements,
        economy: &Economy,
        claimed: &[Vec<usize>],
    ) -> Self {
        let n = r.polities.len();
        let mut contest = vec![vec![0usize; n]; n];
        for (i, claims) in claimed.iter().enumerate().take(c.len()) {
            let h = r.control[i];
            if h == FREE {
                continue;
            }
            for &o in claims.iter().filter(|&&o| o != h as usize) {
                contest[h as usize][o] += 1;
            }
        }
        let faith = r
            .polities
            .iter()
            .map(|p| {
                settlements
                    .centers
                    .iter()
                    .find(|s| s.id == p.capital)
                    .and_then(|s| s.community.faiths.first().map(|f| f.0))
            })
            .collect();
        let mut holder: BTreeMap<Id, usize> = BTreeMap::new();
        for (k, p) in r.polities.iter().enumerate() {
            for s in &p.controlled {
                holder.insert(*s, k);
            }
        }
        let mut trade = vec![vec![0usize; n]; n];
        for e in &economy.exchanges {
            if let (Some(&a), Some(&b)) = (holder.get(&e.from), holder.get(&e.to)) {
                if a != b {
                    trade[a][b] += 1;
                    trade[b][a] += 1;
                }
            }
        }
        let size = r.polities.iter().map(|p| p.controlled.len()).collect();
        let mut ground = vec![0usize; n];
        for &h in r.control.iter().filter(|&&h| h != FREE) {
            ground[h as usize] += 1;
        }
        let within = r
            .polities
            .iter()
            .map(|p| {
                c.station(p.center)
                    .map(|i| claimed[i].clone())
                    .unwrap_or_default()
            })
            .collect();
        Self {
            contest,
            faith,
            trade,
            size,
            ground,
            within,
        }
    }
    fn contested(&self, a: usize, b: usize) -> usize {
        self.contest[a][b] + self.contest[b][a]
    }
    /// How much contested ground makes two powers rivals: a share of the smaller's
    /// land; less is a border neighbours share.
    fn matters(&self, a: usize, b: usize) -> usize {
        (self.ground[a].min(self.ground[b]) as f64 * 0.12).max(6.) as usize
    }
    /// Neighbours of one faith that trade most with each other stand together; a power
    /// keeps two such friends at most.
    fn friends(&self, a: usize) -> Vec<usize> {
        let mut friends: Vec<(usize, usize)> = (0..self.faith.len())
            .filter(|&b| b != a && (1..=self.matters(a, b)).contains(&self.contested(a, b)))
            .filter(|&b| self.faith[a].is_some() && self.faith[a] == self.faith[b])
            .map(|b| (b, self.trade[a][b]))
            .filter(|v| v.1 >= 2)
            .collect();
        friends.sort_by_key(|v| std::cmp::Reverse(v.1));
        friends.into_iter().take(2).map(|v| v.0).collect()
    }
    /// How power `a` stands to `b`: rivals contest much ground, friends stand together,
    /// and a small power whose seat lies in a great one's claim pays it tribute.
    fn relation(&self, friends: &[usize], a: usize, b: usize) -> Option<Relation> {
        if self.contested(a, b) > self.matters(a, b) {
            Some(Relation::Rival)
        } else if friends.contains(&b) {
            Some(Relation::Ally)
        } else if self.size[a] * 4 < self.size[b] && self.within[a].contains(&b) {
            Some(Relation::Tributary)
        } else {
            None
        }
    }
}
/// A power's seat: its place, its form, its people and its strength.
struct Seat {
    settlement: Id,
    station: usize,
    form: Form,
    people: Option<Id>,
    strength: f64,
}
/// The seats of power: each people's places of standing, as many and as spread as its
/// way of governing calls for.
fn seat(
    c: &Country<'_>,
    settlements: &Settlements,
    cultures: &Cultures,
    controls: &RealmControls,
    draw: Chance,
) -> Result<Vec<Seat>, String> {
    let lookup = cultures.lookup(c.s.d.kernel)?;
    let mut out = vec![];
    for people in cultures.folk.iter().filter(|f| f.rank == FolkRank::People) {
        let form = form_of(&people.ways);
        let mut own: Vec<(&Settlement, usize)> = settlements
            .centers
            .iter()
            .filter_map(|s| {
                let i = c.station(s.center)?;
                let here = lookup.at(s.center).ok().flatten()?;
                (cultures.people_of(here.people).id == people.id).then_some((s, i))
            })
            .collect();
        if own.is_empty() {
            continue;
        }
        own.sort_by(|a, b| {
            let score = |s: &Settlement| {
                s.census.unwrap_or(0) as f64
                    * (0.6 + 0.8 * draw.about(&s.id.to_bytes()).unit([0., 1.]))
            };
            score(b.0).total_cmp(&score(a.0))
        });
        let wanted = wanted(form, &own, controls);
        let spacing = reach_m(form) * 0.8;
        // A temple domain is ruled from a holy place where its people have one.
        let holy = form == Form::TempleDomain
            && own
                .iter()
                .any(|(x, _)| x.functions.contains(&SettlementRole::Sanctuary));
        let mut chosen: Vec<usize> = vec![];
        for (s, i) in &own {
            let first_unholy =
                holy && chosen.is_empty() && !s.functions.contains(&SettlementRole::Sanctuary);
            if chosen.len() >= wanted
                || first_unholy
                || chosen
                    .iter()
                    .any(|&j| dist(c.point(j), c.point(*i)) < spacing)
            {
                continue;
            }
            chosen.push(*i);
            out.push(Seat {
                settlement: s.id,
                station: *i,
                form,
                people: Some(people.id),
                strength: strength(form, s),
            });
        }
    }
    Ok(out)
}
/// The form a people's way of governing gives its powers.
fn form_of(w: &super::peoples::Ways) -> Form {
    match w.governance {
        Governance::Khanate => Form::Khanate,
        Governance::Clans => Form::Chiefdom,
        Governance::Merchants if w.seafaring > 0.3 || w.pattern == Pattern::Urban => {
            Form::CityState
        }
        Governance::Merchants | Governance::Council => Form::Confederacy,
        Governance::Temple => Form::TempleDomain,
        Governance::Kingship => Form::Kingdom,
    }
}
/// How many powers a people holds: city-states and chiefs many, a kingdom few.
fn wanted(form: Form, own: &[(&Settlement, usize)], controls: &RealmControls) -> usize {
    match form {
        Form::CityState => own
            .iter()
            .filter(|(s, _)| {
                s.order >= Order::City
                    || (s.functions.contains(&SettlementRole::Port)
                        && s.census.unwrap_or(0) > 40_000)
            })
            .count(),
        Form::Chiefdom => {
            (own.len() as f64 * (0.15 + 0.3 * controls.fragmentation)).ceil() as usize
        }
        Form::Khanate | Form::TempleDomain => 1 + usize::from(controls.fragmentation > 0.7),
        _ => (1. + own.len() as f64 / 60. * (0.5 + 2. * controls.fragmentation)).round() as usize,
    }
    .max(1)
}
/// How far a seat's rule reaches beside one of a hundred thousand people. A city's rule
/// reaches its own hinterland however great the city.
fn strength(form: Form, s: &Settlement) -> f64 {
    let most = if form == Form::CityState { 1.2 } else { 2.5 };
    (s.census.unwrap_or(1_000) as f64 / 100_000.)
        .sqrt()
        .clamp(0.25, most)
}
/// Each power's reach from its seat, stronger seats reaching further; where reaches
/// meet, the ground goes to the one that reaches it soonest for its strength. Held
/// ground is what a power reaches within its reach; claimed ground what it reaches
/// within its reach widened by the frontier control.
fn spread(
    c: &Country<'_>,
    seats: &[Seat],
    controls: &RealmControls,
    draw: Chance,
) -> (Vec<Option<usize>>, Vec<Vec<usize>>) {
    let sources: Vec<(usize, f64)> = seats.iter().map(|s| (s.station, 0.)).collect();
    let front = Front {
        chance: draw.nth(5),
        roughness: 0.35,
    };
    let reach =
        |k: usize| reach_m(seats[k].form) * seats[k].strength * (0.5 + controls.centralization);
    let pace = |k: usize, a: usize, b: usize| -> Option<f64> {
        let l = c.link_between(a, b)?;
        let s = &seats[k];
        let ground = match (s.form, l.mode) {
            (_, Mode::Door) => return None,
            (Form::CityState | Form::League, Mode::Sea) => 0.6,
            (_, Mode::Sea) => 0.15,
            (Form::Khanate, _) => {
                let herding = c.supports_living(b, super::country::Living::Herding);
                let fields = c.supports_living(b, super::country::Living::Cultivation);
                // Settled fields pay a khan tribute; the khan holds only their edge.
                if fields > herding * 1.5 {
                    0.08
                } else {
                    1.
                }
            }
            _ => 1.,
        };
        Some(ground * reach(k))
    };
    let held = front.claims(c, &sources, 1., pace);
    let widen = 1. + 1.2 * controls.frontier;
    let mut claimed = vec![vec![]; c.len()];
    for (k, s) in seats.iter().enumerate() {
        let alone = front.claims(c, &[(s.station, 0.)], widen, |_, a, b| pace(k, a, b));
        for i in 0..c.len() {
            if alone.arrival[i] <= widen && c.land(i) {
                claimed[i].push(k);
            }
        }
    }
    let holder = (0..c.len())
        .map(|i| {
            (c.land(i) && held.arrival[i] <= 1.)
                .then(|| held.holder(i))
                .flatten()
        })
        .collect();
    (holder, claimed)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecology::Landscape;
    use atlas_gis::geometry::NativeGeos;

    /// A khanate seated between fields and herding range holds far more of the range
    /// than of the fields; a kingdom from the same seat holds both alike.
    #[test]
    fn a_khanate_holds_the_range_and_not_the_fields() {
        let k = NativeGeos::new(0.001).unwrap();
        let land = Landscape::flat(120, 5, 4_000.);
        let mut c = Country::laid(&k, &land).unwrap();
        for (i, cap) in c.capacity.iter_mut().enumerate() {
            *cap = if i % 120 < 60 {
                [0.9, 0.3, 0., 0.2, 0.]
            } else {
                [0.05, 0.9, 0., 0.1, 0.]
            };
        }
        let held = |form: Form| {
            let seat = Seat {
                settlement: Id::from_name("seat"),
                station: 2 * 120 + 60,
                form,
                people: None,
                strength: 1.,
            };
            let (held, _) = spread(
                &c,
                &[seat],
                &RealmControls::default(),
                Chance::for_seed(3, "test"),
            );
            let side = |east: bool| {
                (0..c.len())
                    .filter(|&i| (i % 120 >= 60) == east && held[i].is_some())
                    .count()
            };
            (side(false), side(true))
        };
        let (fields, range) = held(Form::Khanate);
        assert!(
            range > 2 * fields,
            "khanate: {fields} field stations, {range} range stations"
        );
        let (fields, range) = held(Form::Kingdom);
        assert!(
            range < 2 * fields && fields < 2 * range,
            "kingdom: {fields} and {range}"
        );
    }
}
