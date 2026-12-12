//! Place holding, maritime league federation, and resolution-independent area-based
//! diplomacy (`Rival`, `Ally`, `Tributary`, `Member`, `SuccessorOf`).
use super::seats::PolityPlan;
use super::territory::polygonal_only;
use super::*;
use crate::civilization::peoples::CultureLookup;
use std::collections::VecDeque;

/// Share of the smaller polity's held territory (km²) contested by a neighbour's claim
/// that turns border friction into outright rivalry.
const CONTEST_RIVAL_SHARE: f64 = 0.18;
/// Floor (km²) on contested ground needed to establish rivalry without a chronicle flashpoint.
const MIN_CONTEST_RIVAL_KM2: f64 = 15_000.;
/// Minimum maritime/river/door trade value (loads × good value) linking two city-states
/// into a merchant league.
const MIN_LEAGUE_TRADE_VALUE: f64 = 10.;
/// Minimum cultural openness allowing city-states of different peoples to join one league.
const OPEN_LEAGUE_MIN_OPENNESS: f64 = 0.45;
/// Minimum trade value supporting an alliance between same-faith neighbours.
const MIN_ALLY_TRADE_VALUE: f64 = 25.;
/// Higher trade value allowing same-faith non-adjacent trading partners to ally.
const STRONG_ALLY_TRADE_VALUE: f64 = 120.;
/// Area multiple making a claimant a hegemon capable of drawing tribute from a smaller
/// polity whose capital falls within its claim.
const TRIBUTARY_AREA_RATIO: f64 = 2.5;

type RelNote = (Id, Relation, Option<PolityCause>);

struct HoldAnchors {
    anchored: BTreeMap<Id, usize>,
    peer_set: BTreeSet<Id>,
    chron_seat_set: BTreeSet<Id>,
    chron_contested: BTreeSet<Id>,
}

/// Assign living settlements to their holding polities, mark regional seats and contested
/// places, and record exact settlement coordinates for `"hold"` features.
pub(super) fn hold_places(
    inputs: &RealmsInputs<'_>,
    plans: &[PolityPlan],
    controls: &RealmControls,
    realms: &mut Realms,
) -> Result<(), String> {
    let claim_bounds: Vec<Option<Bounds>> = realms
        .polities
        .iter()
        .map(|p| geometry_bounds(&p.claim))
        .collect();
    let anchors = collect_hold_anchors(inputs, plans);

    for s in inputs
        .settlements
        .centers
        .iter()
        .filter(|s| s.status != PlaceStatus::Ruined)
    {
        assign_place_hold(inputs, controls, &anchors, &claim_bounds, s, realms)?;
    }

    for p in &mut realms.polities {
        p.seats.retain(|id| p.controlled.contains(id));
    }
    Ok(())
}

fn collect_hold_anchors(inputs: &RealmsInputs<'_>, plans: &[PolityPlan]) -> HoldAnchors {
    let mut anchored = BTreeMap::new();
    let mut peer_set = BTreeSet::new();
    let mut chron_seat_set = BTreeSet::new();
    for (k, plan) in plans.iter().enumerate() {
        anchored.insert(plan.capital, k);
        for &(pid, _, _) in &plan.peer_seats {
            anchored.insert(pid, k);
            peer_set.insert(pid);
        }
        for &sid in &plan.chronicle_seats {
            if sid != plan.capital {
                chron_seat_set.insert(sid);
            }
        }
    }
    let chron_contested = inputs
        .chronicle
        .map(|c| {
            c.places
                .iter()
                .filter(|p| p.status == PlaceStatus::Contested || p.rivals.len() >= 2)
                .map(|p| p.id)
                .collect()
        })
        .unwrap_or_default();
    HoldAnchors {
        anchored,
        peer_set,
        chron_seat_set,
        chron_contested,
    }
}

fn assign_place_hold(
    inputs: &RealmsInputs<'_>,
    controls: &RealmControls,
    anchors: &HoldAnchors,
    claim_bounds: &[Option<Bounds>],
    s: &Settlement,
    realms: &mut Realms,
) -> Result<(), String> {
    let holder = match controls.allegiance.get(&s.id).copied() {
        Some(id) => Some(
            realms
                .polities
                .iter()
                .position(|p| p.id == id || p.capital == id)
                .ok_or("Required polity does not exist")?,
        ),
        None => anchors
            .anchored
            .get(&s.id)
            .copied()
            .or_else(|| find_holder(realms, s.center, inputs)),
    };
    let Some(k) = holder else { return Ok(()) };

    let q = normalize_point(s.center, realms.frame, realms.wrap);
    let contested = s.status == PlaceStatus::Contested
        || anchors.chron_contested.contains(&s.id)
        || realms.polities.iter().enumerate().any(|(j, other)| {
            j != k && polity_contains(&other.claim, claim_bounds[j], q, realms.wrap)
        });

    let p = &mut realms.polities[k];
    if !p.controlled.contains(&s.id) {
        p.controlled.push(s.id);
    }
    p.hold_points.insert(s.id, s.center);

    let is_seat = s.id != p.capital
        && (s.order >= Order::City
            || anchors.peer_set.contains(&s.id)
            || anchors.chron_seat_set.contains(&s.id));
    if is_seat && !p.seats.contains(&s.id) {
        p.seats.push(s.id);
    }
    if contested && s.id != p.capital && !p.contested.contains(&s.id) {
        p.contested.push(s.id);
    }
    Ok(())
}

fn find_holder(realms: &Realms, at: Point, inputs: &RealmsInputs<'_>) -> Option<usize> {
    let q = normalize_point(at, realms.frame, realms.wrap);
    if let Some(k) = realms
        .polities
        .iter()
        .position(|p| polity_contains(&p.territory, p.bounds, q, realms.wrap))
    {
        return Some(k);
    }
    let pt = point(q);
    realms
        .polities
        .iter()
        .enumerate()
        .filter_map(|(k, p)| {
            let d = inputs.kernel.distance(&pt, &p.territory).ok()?;
            (d <= HOLD_SNAP_M).then_some((k, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

/// Merchant city-states linked by meaningful sea/river/door trade federate into a
/// maritime [`Form::League`] under their wealthiest port.
pub(super) fn federate_leagues(
    inputs: &RealmsInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    realms: &mut Realms,
) {
    let merchants: Vec<usize> = (0..realms.polities.len())
        .filter(|&k| realms.polities[k].form == Form::CityState)
        .collect();
    if merchants.len() < 3 {
        return;
    }
    let adj = league_trade_graph(inputs, cultures_ix, realms, &merchants);
    for comp in connected_components(&adj) {
        if comp.len() < 3 {
            continue;
        }
        let members: Vec<usize> = comp.into_iter().map(|i| merchants[i]).collect();
        apply_league(inputs, &members, realms);
    }
}

fn league_trade_graph(
    inputs: &RealmsInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    realms: &Realms,
    merchants: &[usize],
) -> Vec<Vec<usize>> {
    let m = merchants.len();
    let cap_to_merchant: BTreeMap<Id, usize> = merchants
        .iter()
        .enumerate()
        .map(|(mi, &k)| (realms.polities[k].capital, mi))
        .collect();
    let openness: Vec<f64> = merchants
        .iter()
        .map(|&k| merchant_openness(inputs, cultures_ix, &realms.polities[k]))
        .collect();

    let mut pair_val = vec![vec![0.0_f64; m]; m];
    for e in inputs
        .economy
        .exchanges
        .iter()
        .filter(|e| matches!(e.mode, Mode::Sea | Mode::River | Mode::Door))
    {
        if let (Some(&a), Some(&b)) = (cap_to_merchant.get(&e.from), cap_to_merchant.get(&e.to)) {
            if a != b {
                let v = e.volume * e.cargo.item().value;
                pair_val[a][b] += v;
                pair_val[b][a] += v;
            }
        }
    }

    let mut adj = vec![vec![]; m];
    for i in 0..m {
        for j in (i + 1)..m {
            if pair_val[i][j] < MIN_LEAGUE_TRADE_VALUE {
                continue;
            }
            let same_people = realms.polities[merchants[i]].people.is_some()
                && realms.polities[merchants[i]].people == realms.polities[merchants[j]].people;
            let open =
                openness[i] >= OPEN_LEAGUE_MIN_OPENNESS && openness[j] >= OPEN_LEAGUE_MIN_OPENNESS;
            if same_people || open {
                adj[i].push(j);
                adj[j].push(i);
            }
        }
    }
    adj
}

fn merchant_openness(
    inputs: &RealmsInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    p: &Polity,
) -> f64 {
    p.people
        .and_then(|pid| inputs.cultures.folk.iter().find(|f| f.id == pid))
        .map(|f| f.openness)
        .or_else(|| {
            cultures_ix
                .at(p.center)
                .ok()
                .flatten()
                .map(|h| h.people.openness)
        })
        .unwrap_or(0.5)
}

fn connected_components(adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut visited = vec![false; adj.len()];
    let mut out = vec![];
    for start in 0..adj.len() {
        if visited[start] {
            continue;
        }
        let mut comp = vec![];
        let mut queue = VecDeque::from([start]);
        visited[start] = true;
        while let Some(u) = queue.pop_front() {
            comp.push(u);
            for &v in &adj[u] {
                if !visited[v] {
                    visited[v] = true;
                    queue.push_back(v);
                }
            }
        }
        out.push(comp);
    }
    out
}

fn apply_league(inputs: &RealmsInputs<'_>, members: &[usize], realms: &mut Realms) {
    let port_score = |k: usize| -> f64 {
        let cap_id = realms.polities[k].capital;
        let census = inputs
            .settlements
            .centers
            .iter()
            .find(|s| s.id == cap_id)
            .and_then(|s| s.census)
            .unwrap_or(0) as f64;
        let transit = inputs
            .economy
            .livelihoods
            .iter()
            .find(|l| l.settlement == cap_id)
            .map_or(0., |l| l.transit);
        census + transit * 20.
    };
    let head = *members
        .iter()
        .max_by(|&&a, &&b| {
            port_score(a)
                .total_cmp(&port_score(b))
                .then_with(|| realms.polities[b].id.cmp(&realms.polities[a].id))
        })
        .unwrap_or(&members[0]);

    let head_id = realms.polities[head].id;
    let league_facts = Form::League.item();
    realms.polities[head].form = Form::League;
    realms.polities[head].authority = Some(league_facts.authority.into());
    realms.polities[head].levy = Some(league_facts.levy.into());
    realms.polities[head].causes.push(polity_cause(
        "maritime-league",
        None,
        format!(
            "Heads a trade league of {} allied port cities",
            members.len()
        ),
    ));

    for &member in members {
        if member == head {
            continue;
        }
        let cap = realms.polities[member].capital;
        if !realms.polities[head].seats.contains(&cap) {
            realms.polities[head].seats.push(cap);
        }
        if !realms.polities[member]
            .relations
            .iter()
            .any(|x| x.0 == head_id)
        {
            realms.polities[member]
                .relations
                .push((head_id, Relation::Member));
        }
        realms.polities[member].causes.push(polity_cause(
            "league-member",
            Some(head_id),
            "Member port of a federated maritime trade league",
        ));
    }
}

/// Resolution-independent diplomacy resting on km² claim-territory overlap, chronicle
/// rivalries/flashpoints, shared faith + real trade value, hegemon claims, and fallen
/// predecessor succession.
pub(super) fn relate(
    inputs: &RealmsInputs<'_>,
    plans: &[PolityPlan],
    realms: &mut Realms,
) -> Result<(), String> {
    if realms.polities.is_empty() {
        return Ok(());
    }
    let matrix = DiplomacyMatrix::build(inputs, plans, realms)?;
    let notes: Vec<Vec<RelNote>> = (0..realms.polities.len())
        .map(|a| matrix.relations_for(realms, a))
        .collect();
    for (p, rels) in realms.polities.iter_mut().zip(notes) {
        for (target, rel, cause) in rels {
            if !p.relations.iter().any(|x| x.0 == target) {
                p.relations.push((target, rel));
                if let Some(c) = cause {
                    p.causes.push(c);
                }
            }
        }
    }
    Ok(())
}

struct DiplomacyMatrix {
    area_km2: Vec<f64>,
    claim_bounds: Vec<Option<Bounds>>,
    contested_km2: Vec<Vec<f64>>,
    chron_rivals: BTreeSet<(usize, usize)>,
    trade_val: Vec<Vec<f64>>,
    faith_of: Vec<Option<Id>>,
}

impl DiplomacyMatrix {
    fn build(
        inputs: &RealmsInputs<'_>,
        plans: &[PolityPlan],
        realms: &Realms,
    ) -> Result<Self, String> {
        let area_km2: Vec<f64> = realms
            .polities
            .iter()
            .map(|p| inputs.kernel.area(&p.territory).unwrap_or(0.) / 1e6)
            .collect();
        let claim_bounds: Vec<Option<Bounds>> = realms
            .polities
            .iter()
            .map(|p| geometry_bounds(&p.claim))
            .collect();
        let contested_km2 = compute_contested_areas(inputs.kernel, realms, &claim_bounds)?;
        let chron_rivals = collect_chronicle_rivals(inputs, plans, realms);
        let trade_val = compute_polity_trade(inputs, realms);
        let faith_of = realms
            .polities
            .iter()
            .map(|p| {
                inputs
                    .settlements
                    .centers
                    .iter()
                    .find(|s| s.id == p.capital)
                    .and_then(|s| s.community.faiths.first().map(|f| f.0))
            })
            .collect();
        Ok(Self {
            area_km2,
            claim_bounds,
            contested_km2,
            chron_rivals,
            trade_val,
            faith_of,
        })
    }

    fn is_rival(&self, a: usize, b: usize) -> bool {
        if self.chron_rivals.contains(&(a.min(b), a.max(b))) {
            return true;
        }
        let matters = (self.area_km2[a].min(self.area_km2[b]) * CONTEST_RIVAL_SHARE)
            .max(MIN_CONTEST_RIVAL_KM2);
        self.contested_km2[a][b] > matters
    }

    fn allies_for(&self, realms: &Realms, a: usize) -> Vec<usize> {
        let mut cands: Vec<(usize, f64)> = (0..realms.polities.len())
            .filter(|&b| {
                b != a
                    && !self.is_rival(a, b)
                    && !is_member_pair(realms, a, b)
                    && self.faith_of[a].is_some()
                    && self.faith_of[a] == self.faith_of[b]
                    && ((self.contested_km2[a][b] > 0.
                        && self.trade_val[a][b] >= MIN_ALLY_TRADE_VALUE)
                        || self.trade_val[a][b] >= STRONG_ALLY_TRADE_VALUE)
            })
            .map(|b| (b, self.trade_val[a][b]))
            .collect();
        cands.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
        cands.into_iter().take(2).map(|(b, _)| b).collect()
    }

    fn relations_for(&self, realms: &Realms, a: usize) -> Vec<RelNote> {
        let mut out = vec![];
        if let Some(old_id) = realms.polities[a].predecessor {
            out.push((old_id, Relation::SuccessorOf, None));
        }
        let allies = self.allies_for(realms, a);
        let cap_q = normalize_point(realms.polities[a].center, realms.frame, realms.wrap);
        for b in 0..realms.polities.len() {
            if b == a || is_member_pair(realms, a, b) {
                continue;
            }
            if let Some(note) = self.relation_between(realms, &allies, cap_q, a, b) {
                out.push(note);
            }
        }
        out
    }

    fn relation_between(
        &self,
        realms: &Realms,
        allies: &[usize],
        cap_q: Point,
        a: usize,
        b: usize,
    ) -> Option<RelNote> {
        let b_id = realms.polities[b].id;
        if self.is_rival(a, b) {
            let why = if self.chron_rivals.contains(&(a.min(b), a.max(b))) {
                "Historic rivalry over contested frontier keep"
            } else {
                "Rivalry over overlapping territorial claims"
            };
            return Some((
                b_id,
                Relation::Rival,
                Some(polity_cause("diplomacy-rival", Some(b_id), why)),
            ));
        }
        if allies.contains(&b) {
            return Some((
                b_id,
                Relation::Ally,
                Some(polity_cause(
                    "diplomacy-ally",
                    Some(b_id),
                    "Allied through shared faith and active trade",
                )),
            ));
        }
        if !polity_contains(
            &realms.polities[b].claim,
            self.claim_bounds[b],
            cap_q,
            realms.wrap,
        ) {
            return None;
        }
        let hegemon = self.area_km2[b] > self.area_km2[a].max(1.) * TRIBUTARY_AREA_RATIO
            && realms.polities[b].controlled.len() >= realms.polities[a].controlled.len();
        let steppe_tribute = realms.polities[b].form == Form::Khanate
            && realms.polities[a].form != Form::Khanate
            && self.area_km2[b] > self.area_km2[a];
        (hegemon || steppe_tribute).then(|| {
            (
                b_id,
                Relation::Tributary,
                Some(polity_cause(
                    "diplomacy-tributary",
                    Some(b_id),
                    if steppe_tribute {
                        "Pays tribute on the settled edge of a khanate's claim"
                    } else {
                        "Pays tribute to a dominant claimant power"
                    },
                )),
            )
        })
    }
}

fn compute_contested_areas(
    kernel: &dyn SpatialKernel,
    realms: &Realms,
    claim_bounds: &[Option<Bounds>],
) -> Result<Vec<Vec<f64>>, String> {
    let n = realms.polities.len();
    let mut contested = vec![vec![0.0_f64; n]; n];
    for i in 0..n {
        for j in (i + 1)..n {
            let mut km2 = 0.;
            if bounds_overlap(realms.polities[i].bounds, claim_bounds[j]) {
                km2 += intersection_km2(
                    kernel,
                    &realms.polities[i].territory,
                    &realms.polities[j].claim,
                )?;
            }
            if bounds_overlap(realms.polities[j].bounds, claim_bounds[i]) {
                km2 += intersection_km2(
                    kernel,
                    &realms.polities[j].territory,
                    &realms.polities[i].claim,
                )?;
            }
            contested[i][j] = km2;
            contested[j][i] = km2;
        }
    }
    Ok(contested)
}

fn collect_chronicle_rivals(
    inputs: &RealmsInputs<'_>,
    plans: &[PolityPlan],
    realms: &Realms,
) -> BTreeSet<(usize, usize)> {
    let id_to_idx: BTreeMap<Id, usize> = realms
        .polities
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id, i))
        .collect();
    let mut out = BTreeSet::new();
    for (i, plan) in plans.iter().enumerate() {
        for &rid in &plan.chronicle_rivals {
            if let Some(&j) = id_to_idx.get(&rid) {
                if i != j {
                    out.insert((i.min(j), i.max(j)));
                }
            }
        }
    }
    let Some(chron) = inputs.chronicle else {
        return out;
    };
    for place in &chron.places {
        for a in 0..place.rivals.len() {
            for b in (a + 1)..place.rivals.len() {
                if let (Some(&i), Some(&j)) = (
                    id_to_idx.get(&place.rivals[a]),
                    id_to_idx.get(&place.rivals[b]),
                ) {
                    if i != j {
                        out.insert((i.min(j), i.max(j)));
                    }
                }
            }
        }
    }
    out
}

fn compute_polity_trade(inputs: &RealmsInputs<'_>, realms: &Realms) -> Vec<Vec<f64>> {
    let n = realms.polities.len();
    let mut holder_of: BTreeMap<Id, usize> = BTreeMap::new();
    for (k, p) in realms.polities.iter().enumerate() {
        for &sid in &p.controlled {
            holder_of.insert(sid, k);
        }
    }
    let mut trade = vec![vec![0.0_f64; n]; n];
    for e in &inputs.economy.exchanges {
        if let (Some(&a), Some(&b)) = (holder_of.get(&e.from), holder_of.get(&e.to)) {
            if a != b {
                let v = e.volume * e.cargo.item().value;
                trade[a][b] += v;
                trade[b][a] += v;
            }
        }
    }
    trade
}

fn is_member_pair(realms: &Realms, a: usize, b: usize) -> bool {
    let a_id = realms.polities[a].id;
    let b_id = realms.polities[b].id;
    realms.polities[a]
        .relations
        .iter()
        .any(|&(t, r)| t == b_id && r == Relation::Member)
        || realms.polities[b]
            .relations
            .iter()
            .any(|&(t, r)| t == a_id && r == Relation::Member)
}

fn bounds_overlap(a: Option<Bounds>, b: Option<Bounds>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return true;
    };
    a.0 <= b.2 && a.2 >= b.0 && a.1 <= b.3 && a.3 >= b.1
}

fn intersection_km2(kernel: &dyn SpatialKernel, a: &Geometry, b: &Geometry) -> Result<f64, String> {
    let Some(g) = kernel
        .overlay(a, b, Overlay::Intersection)?
        .and_then(polygonal_only)
    else {
        return Ok(0.);
    };
    Ok(kernel.area(&g)? / 1e6)
}
