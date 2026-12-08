//! Seat and polity assembly from [`WorldChronicle`], living [`Settlements`], [`Cultures`],
//! [`Economy`], and [`RealmControls`].
//!
//! - Living chronicle realms seed capitals directly with their chronicle IDs, predecessor
//!   lineage, and rivalry pairs.
//! - `Confederacy` polities gather peer council towns of the same people so their fronts
//!   advance jointly across all member seats.
//! - `controls.fragmentation` monotonically controls independent seats (`CityState`,
//!   `Chiefdom`, and secondary-seat splits) without station-count formulas or caps.
//! - Ruined settlements are never seated as living polities.
use super::*;
use crate::civilization::chronicle::PlaceRole;
use crate::civilization::peoples::CultureLookup;
use crate::civilization::settlements::dist_m;

/// Planned political power prior to spatial territory formation.
pub(super) struct PolityPlan {
    pub id: Id,
    pub capital: Id,
    pub center: Point,
    pub form: Form,
    pub people: Option<Id>,
    pub faith: Option<Id>,
    pub tolerates_alpine: bool,
    pub strength: f64,
    /// Additional peer council towns launching territorial fronts under this polity ID.
    pub peer_seats: Vec<(Id, Point, f64)>,
    /// Fallen chronicle realm ID if `SuccessorOf`.
    pub predecessor: Option<Id>,
    /// Predecessor natural-region indices claimed from `WorldChronicle`.
    pub predecessor_regions: Vec<u32>,
    /// Rival polity IDs established by `WorldChronicle` (border keeps / seams).
    pub chronicle_rivals: Vec<Id>,
    /// Chronicle-assigned seats (watch fortresses, contested keeps, secondary hubs).
    pub chronicle_seats: Vec<Id>,
    pub causes: Vec<PolityCause>,
}

/// Assemble all World-scale polities from `WorldChronicle`, `Cultures`, `Settlements`,
/// `Economy`, and `RealmControls`.
pub(super) fn plan_polities(
    inputs: &RealmsInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    controls: &RealmControls,
    draw: Chance,
) -> Result<Vec<PolityPlan>, String> {
    let living: Vec<&Settlement> = inputs
        .settlements
        .centers
        .iter()
        .filter(|s| s.status != PlaceStatus::Ruined)
        .collect();
    let by_id: BTreeMap<Id, &Settlement> = living.iter().map(|&s| (s.id, s)).collect();
    let mut plans: Vec<PolityPlan> = vec![];
    let mut claimed_seats: BTreeSet<Id> = BTreeSet::new();

    add_chronicle_realms(
        inputs,
        cultures_ix,
        &by_id,
        controls,
        &mut plans,
        &mut claimed_seats,
    );
    let ctx = FragCtx {
        inputs,
        cultures_ix,
        living: &living,
        controls,
        draw,
    };
    add_fragmented_seats(&ctx, &mut plans, &mut claimed_seats);
    add_independent_controls(
        inputs,
        cultures_ix,
        controls,
        &mut plans,
        &mut claimed_seats,
    )?;
    attach_confederacy_peers(
        inputs,
        cultures_ix,
        &living,
        controls,
        &mut plans,
        &mut claimed_seats,
    );
    Ok(plans)
}

fn add_chronicle_realms(
    inputs: &RealmsInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    by_id: &BTreeMap<Id, &Settlement>,
    controls: &RealmControls,
    plans: &mut Vec<PolityPlan>,
    claimed_seats: &mut BTreeSet<Id>,
) {
    let Some(chron) = inputs.chronicle else {
        return;
    };
    let fallen_regions: BTreeMap<Id, Vec<u32>> = chron
        .realms
        .iter()
        .filter(|r| !r.living)
        .map(|r| (r.id, r.claimed_regions.clone()))
        .collect();
    let place_by_locus: BTreeMap<Id, Id> =
        chron.places.iter().map(|p| (p.locus_id, p.id)).collect();
    // At low fragmentation, merge nearby same-people Confederacy chronicle realms into
    // peer seats of one larger council rather than splitting them.
    let mut by_people_confed: BTreeMap<Id, usize> = BTreeMap::new();

    for realm in chron.realms.iter().filter(|r| r.living) {
        let Some(&place_id) = place_by_locus.get(&realm.capital_locus) else {
            continue;
        };
        let Some(&cap) = by_id.get(&place_id) else {
            continue;
        };
        if claimed_seats.contains(&cap.id) {
            continue;
        }
        let (people_id, ways, alpine) =
            culture_of(inputs, cultures_ix, cap, Some(realm.founder_people));
        let form = ways.as_ref().map_or_else(
            || form_of_governance(realm.governance, cap),
            |w| form_of(w, cap),
        );
        let strength = seat_strength(form, cap, inputs.economy, ways.as_ref());

        // Low-fragmentation confederacy consolidation: join nearby same-people council capitals.
        if form == Form::Confederacy && controls.fragmentation < 0.35 {
            if let (Some(pid), Some(&existing)) = (
                people_id,
                people_id.and_then(|id| by_people_confed.get(&id)),
            ) {
                let d = dist_m(plans[existing].center, cap.center, inputs.wrap);
                let merge_m =
                    FormFacts::of(Form::Confederacy).reach_m * (2.2 - 1.5 * controls.fragmentation);
                if d <= merge_m && !controls.independent.contains(&cap.id) {
                    plans[existing]
                        .peer_seats
                        .push((cap.id, cap.center, strength));
                    plans[existing].causes.push(polity_cause(
                        "council-union",
                        Some(cap.id),
                        "Peer council seat united into shared confederacy",
                    ));
                    claimed_seats.insert(cap.id);
                    let _ = pid;
                    continue;
                }
            }
        }

        let predecessor = realm
            .relations
            .iter()
            .find_map(|&(target, rel)| (rel == PolityRelation::SuccessorOf).then_some(target));
        let predecessor_regions = predecessor
            .and_then(|pid| fallen_regions.get(&pid))
            .cloned()
            .unwrap_or_default();
        let mut causes = vec![polity_cause(
            "chronicle-realm",
            Some(cap.id),
            format!("Living {:?} seated from world chronicle", form),
        )];
        if let Some(old_id) = predecessor {
            causes.push(polity_cause(
                "successor-claim",
                Some(old_id),
                "Claims the former territories of a fallen predecessor power",
            ));
        }

        let idx = plans.len();
        plans.push(PolityPlan {
            id: realm.id,
            capital: cap.id,
            center: cap.center,
            form,
            people: people_id,
            faith: cap.community.faiths.first().map(|f| f.0),
            tolerates_alpine: alpine,
            strength,
            peer_seats: vec![],
            predecessor,
            predecessor_regions,
            chronicle_rivals: realm.rivals.clone(),
            chronicle_seats: realm.seats.clone(),
            causes,
        });
        claimed_seats.insert(cap.id);
        if form == Form::Confederacy {
            if let Some(pid) = people_id {
                by_people_confed.entry(pid).or_insert(idx);
            }
        }
    }
}

struct FragCtx<'a> {
    inputs: &'a RealmsInputs<'a>,
    cultures_ix: &'a CultureLookup<'a>,
    living: &'a [&'a Settlement],
    controls: &'a RealmControls,
    draw: Chance,
}

fn add_fragmented_seats(
    ctx: &FragCtx<'_>,
    plans: &mut Vec<PolityPlan>,
    claimed_seats: &mut BTreeSet<Id>,
) {
    let chron_roles: BTreeMap<Id, PlaceRole> = ctx
        .inputs
        .chronicle
        .map(|c| c.places.iter().map(|p| (p.id, p.primary_role)).collect())
        .unwrap_or_default();
    let has_chronicle = ctx
        .inputs
        .chronicle
        .is_some_and(|c| c.realms.iter().any(|r| r.living));

    for people in ctx
        .inputs
        .cultures
        .folk
        .iter()
        .filter(|f| f.rank == FolkRank::People)
    {
        seed_people_seats(
            ctx,
            people,
            &chron_roles,
            has_chronicle,
            plans,
            claimed_seats,
        );
    }
}

fn seed_people_seats(
    ctx: &FragCtx<'_>,
    people: &crate::civilization::peoples::Folk,
    chron_roles: &BTreeMap<Id, PlaceRole>,
    has_chronicle: bool,
    plans: &mut Vec<PolityPlan>,
    claimed_seats: &mut BTreeSet<Id>,
) {
    let mut own: Vec<&Settlement> = ctx
        .living
        .iter()
        .copied()
        .filter(|s| culture_of(ctx.inputs, ctx.cultures_ix, s, None).0 == Some(people.id))
        .collect();
    if own.is_empty() {
        return;
    }
    own.sort_by(|a, b| {
        let score = |s: &Settlement| {
            let base = s.census.unwrap_or(500) as f64;
            let jitter = 0.85 + 0.30 * ctx.draw.about(&s.id.to_bytes()).unit([0., 1.]);
            base * jitter
        };
        score(b).total_cmp(&score(a)).then_with(|| a.id.cmp(&b.id))
    });

    let already_seated = plans.iter().any(|p| p.people == Some(people.id));
    let default_form = form_of(&people.ways, own[0]);
    let facts = FormFacts::of(default_form);
    let spacing_m = match default_form {
        Form::CityState => facts.reach_m * (1.85 - 1.25 * ctx.controls.fragmentation),
        Form::Chiefdom => facts.reach_m * (2.10 - 1.45 * ctx.controls.fragmentation),
        _ => facts.reach_m * (1.75 - 1.15 * ctx.controls.fragmentation),
    }
    .max(45_000.);

    let need_holy_first = !already_seated
        && default_form == Form::TempleDomain
        && own
            .iter()
            .any(|s| s.functions.contains(&SettlementRole::Sanctuary));

    let mut people_seated = already_seated;
    for s in own {
        if !can_seat_fragment(
            ctx,
            s,
            people,
            chron_roles,
            has_chronicle,
            people_seated,
            need_holy_first,
            spacing_m,
            plans,
            claimed_seats,
        ) {
            continue;
        }
        let form = form_of(&people.ways, s);
        let alpine = people
            .folk_kind
            .as_ref()
            .is_some_and(|fk| fk.tolerates_alpine);
        let strength = seat_strength(form, s, ctx.inputs.economy, Some(&people.ways));
        let cause_detail = if !people_seated {
            format!("Seat of {:?} authority for its people", form)
        } else {
            format!(
                "Independent {:?} seat arising under regional fragmentation",
                form
            )
        };
        plans.push(PolityPlan {
            id: child(s.id, "polity"),
            capital: s.id,
            center: s.center,
            form,
            people: Some(people.id),
            faith: s.community.faiths.first().map(|f| f.0),
            tolerates_alpine: alpine,
            strength,
            peer_seats: vec![],
            predecessor: None,
            predecessor_regions: vec![],
            chronicle_rivals: vec![],
            chronicle_seats: vec![],
            causes: vec![polity_cause("governance-seat", Some(s.id), cause_detail)],
        });
        claimed_seats.insert(s.id);
        people_seated = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn can_seat_fragment(
    ctx: &FragCtx<'_>,
    s: &Settlement,
    people: &crate::civilization::peoples::Folk,
    chron_roles: &BTreeMap<Id, PlaceRole>,
    has_chronicle: bool,
    people_seated: bool,
    need_holy_first: bool,
    spacing_m: f64,
    plans: &[PolityPlan],
    claimed_seats: &BTreeSet<Id>,
) -> bool {
    if claimed_seats.contains(&s.id) {
        return false;
    }
    if people_seated
        && chron_roles.get(&s.id).is_some_and(|r| {
            r.is_fortified() || matches!(r, PlaceRole::Retreat | PlaceRole::RareMine)
        })
    {
        return false;
    }
    if need_holy_first && !people_seated && !s.functions.contains(&SettlementRole::Sanctuary) {
        return false;
    }
    let form = form_of(&people.ways, s);
    let eligible = if !people_seated {
        !has_chronicle
            || ctx.controls.fragmentation >= 0.20
            || matches!(form, Form::CityState | Form::Chiefdom)
    } else {
        match form {
            Form::CityState => {
                ctx.controls.fragmentation > 0.05
                    && (s.order >= Order::Town || s.functions.contains(&SettlementRole::Port))
            }
            Form::Chiefdom => ctx.controls.fragmentation > 0.05,
            _ => ctx.controls.fragmentation > 0.45 && s.order >= Order::Town,
        }
    };
    if !eligible {
        return false;
    }
    if !people_seated {
        return true;
    }
    !plans.iter().any(|p| {
        dist_m(p.center, s.center, ctx.inputs.wrap) < spacing_m
            || p.peer_seats
                .iter()
                .any(|&(_, pt, _)| dist_m(pt, s.center, ctx.inputs.wrap) < spacing_m)
    })
}

fn add_independent_controls(
    inputs: &RealmsInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    controls: &RealmControls,
    plans: &mut Vec<PolityPlan>,
    claimed_seats: &mut BTreeSet<Id>,
) -> Result<(), String> {
    for &id in &controls.independent {
        let s = inputs
            .settlements
            .centers
            .iter()
            .find(|s| s.id == id)
            .ok_or("An independent city must exist in the map")?;
        if plans.iter().any(|p| p.capital == id) {
            continue;
        }
        // Detach if previously folded as a peer seat of a confederacy.
        for p in plans.iter_mut() {
            p.peer_seats.retain(|&(sid, _, _)| sid != id);
        }
        let (people_id, ways, alpine) = culture_of(inputs, cultures_ix, s, None);
        let form = Form::CityState;
        let strength = seat_strength(form, s, inputs.economy, ways.as_ref());
        plans.push(PolityPlan {
            id: child(s.id, "polity"),
            capital: s.id,
            center: s.center,
            form,
            people: people_id,
            faith: s.community.faiths.first().map(|f| f.0),
            tolerates_alpine: alpine,
            strength,
            peer_seats: vec![],
            predecessor: None,
            predecessor_regions: vec![],
            chronicle_rivals: vec![],
            chronicle_seats: vec![],
            causes: vec![polity_cause(
                "authored-independent",
                Some(s.id),
                "Chartered independent polity",
            )],
        });
        claimed_seats.insert(s.id);
    }
    Ok(())
}

/// Gather peer towns of the same people into each `Confederacy` so its territory is
/// genuinely formed jointly from multiple council seats rather than one capital.
fn attach_confederacy_peers(
    inputs: &RealmsInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    living: &[&Settlement],
    controls: &RealmControls,
    plans: &mut [PolityPlan],
    claimed_seats: &mut BTreeSet<Id>,
) {
    let base_reach = FormFacts::of(Form::Confederacy).reach_m;
    let step_reach = base_reach * (1.2 + 0.8 * controls.centralization);
    let max_span = base_reach * (2.0 + 0.8 * controls.centralization);
    let max_peers = 3usize;
    for plan in plans.iter_mut() {
        if plan.form != Form::Confederacy {
            continue;
        }
        let Some(pid) = plan.people else { continue };
        let ways = inputs
            .cultures
            .folk
            .iter()
            .find(|f| f.id == pid)
            .map(|f| &f.ways);
        let mut seat_pts = vec![plan.center];
        seat_pts.extend(plan.peer_seats.iter().map(|&(_, pt, _)| pt));

        while plan.peer_seats.len() < max_peers {
            let best = living
                .iter()
                .copied()
                .filter(|s| {
                    !claimed_seats.contains(&s.id)
                        && s.order >= Order::MarketTown
                        && culture_of(inputs, cultures_ix, s, None).0 == Some(pid)
                })
                .filter_map(|s| {
                    let from_cap = dist_m(plan.center, s.center, inputs.wrap);
                    let nearest = seat_pts
                        .iter()
                        .map(|&pt| dist_m(pt, s.center, inputs.wrap))
                        .fold(f64::INFINITY, f64::min);
                    (nearest >= 40_000. && nearest <= step_reach && from_cap <= max_span)
                        .then_some((s, nearest))
                })
                .max_by(|a, b| {
                    a.0.census
                        .unwrap_or(0)
                        .cmp(&b.0.census.unwrap_or(0))
                        .then_with(|| b.1.total_cmp(&a.1))
                });
            let Some((s, _)) = best else { break };
            let str_s = seat_strength(Form::Confederacy, s, inputs.economy, ways);
            plan.peer_seats.push((s.id, s.center, str_s));
            seat_pts.push(s.center);
            plan.causes.push(polity_cause(
                "council-peer",
                Some(s.id),
                "Peer town sharing council authority",
            ));
            claimed_seats.insert(s.id);
        }
    }
}

/// Resolve the living people, ways, and alpine tolerance governing `s`.
fn culture_of(
    inputs: &RealmsInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    s: &Settlement,
    hint_people: Option<Id>,
) -> (Option<Id>, Option<Ways>, bool) {
    let folk_from_id = |id: Id| {
        inputs
            .cultures
            .folk
            .iter()
            .find(|f| f.id == id)
            .map(|f| inputs.cultures.people_of(f))
    };
    let people = s
        .community
        .peoples
        .first()
        .and_then(|(cid, _)| folk_from_id(*cid))
        .or_else(|| {
            cultures_ix
                .at(s.center)
                .ok()
                .flatten()
                .map(|h| inputs.cultures.people_of(h.people))
        })
        .or_else(|| hint_people.and_then(folk_from_id));
    match people {
        Some(p) => (
            Some(p.id),
            Some(p.ways.clone()),
            p.folk_kind.as_ref().is_some_and(|fk| fk.tolerates_alpine),
        ),
        None => (hint_people, None, false),
    }
}

/// Political form implied by a people's [`Ways`] and seat character.
pub(super) fn form_of(w: &Ways, s: &Settlement) -> Form {
    match w.governance {
        Governance::Khanate => Form::Khanate,
        Governance::Clans => Form::Chiefdom,
        Governance::Merchants
            if w.seafaring > 0.3
                || w.pattern == Pattern::Urban
                || s.functions.contains(&SettlementRole::Port) =>
        {
            Form::CityState
        }
        Governance::Merchants | Governance::Council => Form::Confederacy,
        Governance::Temple => Form::TempleDomain,
        Governance::Kingship => Form::Kingdom,
    }
}

fn form_of_governance(g: Governance, s: &Settlement) -> Form {
    match g {
        Governance::Khanate => Form::Khanate,
        Governance::Clans => Form::Chiefdom,
        Governance::Merchants if s.functions.contains(&SettlementRole::Port) => Form::CityState,
        Governance::Merchants | Governance::Council => Form::Confederacy,
        Governance::Temple => Form::TempleDomain,
        Governance::Kingship => Form::Kingdom,
    }
}

/// How strongly a seat projects rule beside a 100k-person reference seat, grounded in
/// population, economic prosperity, arms supply, and governance martial posture.
fn seat_strength(form: Form, s: &Settlement, economy: &Economy, ways: Option<&Ways>) -> f64 {
    let facts = FormFacts::of(form);
    let pop = (s.census.unwrap_or(1_500) as f64 / 100_000.)
        .sqrt()
        .clamp(0.35, facts.max_strength);
    let martial = ways.map_or(1.0, |w| GovernanceFacts::of(w.governance).martial_demand);
    let econ_mod = economy
        .livelihoods
        .iter()
        .find(|l| l.settlement == s.id)
        .map_or(1.0, |l| {
            let arms = if l.exports.contains(&Good::Arms) || l.imports.contains(&Good::Arms) {
                0.08 * martial
            } else {
                0.
            };
            (0.90 + 0.18 * l.prosperity.clamp(0., 1.) + arms).clamp(0.88, 1.22)
        });
    (pop * econ_mod).clamp(0.35, facts.max_strength)
}
