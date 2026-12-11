//! Four-era chronicle engine running over the sparse [`LocusGraph`] with
//! [`crate::chance::Chance`].
use super::folk::FolkProfile;
use super::*;
use atlas_catalogue::Closed;

struct TradeRoute {
    from_place: usize,
    to_place: usize,
    path: Vec<(usize, Option<EdgeMode>)>,
    riders: Vec<Id>,
}

struct EraCtx<'a> {
    inputs: &'a ChronicleInputs<'a>,
    lang: Option<crate::languages::LanguageLookup<'a>>,
    lineage: Lineage,
    chance: &'a Chance,
    controls: &'a ChronicleControls,
    locus_index: BTreeMap<Id, usize>,
    region_danger: Vec<f64>,
    activated_by_locus: BTreeMap<usize, usize>,
    node_peoples: BTreeMap<usize, BTreeSet<Id>>,
    node_centrality: BTreeMap<usize, u32>,
    region_owner: BTreeMap<u32, (usize, f64)>,
    trade_routes: Vec<TradeRoute>,
    chronicle: WorldChronicle,
}

impl<'a> EraCtx<'a> {
    fn push_place(
        &mut self,
        locus_idx: usize,
        place: ActivatedPlace,
        event: ChronicleEvent,
    ) -> usize {
        let idx = self.chronicle.places.len();
        self.chronicle.places.push(place);
        self.chronicle.events.push(event);
        self.activated_by_locus.insert(locus_idx, idx);
        idx
    }

    fn substrate_at(&self, p: Point) -> Option<Id> {
        self.lang
            .as_ref()
            .and_then(|l| l.first_at(p).map(|fam| fam.id))
    }

    fn nearest_people(&self, from_li: usize, max_cost: f64) -> Option<Id> {
        let sp = self.chronicle.graph.shortest_from(from_li, max_cost, None);
        self.chronicle
            .places
            .iter()
            .filter_map(|p| {
                let pid = p.primary_people?;
                let li = *self.locus_index.get(&p.locus_id)?;
                let d = sp.dist[li];
                d.is_finite().then_some((pid, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(pid, _)| pid)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    inputs: &ChronicleInputs<'_>,
    lineage: Lineage,
    chance: &Chance,
    controls: &ChronicleControls,
    habitable_land_km2: f64,
    loci: Vec<CandidateLocus>,
    graph: LocusGraph,
    notices: BTreeMap<Id, String>,
) -> Result<WorldChronicle, String> {
    let locus_index = loci.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
    let region_danger = compute_region_danger(inputs)?;
    let chronicle = WorldChronicle {
        habitable_land_km2,
        loci,
        graph,
        peoples: vec![],
        realms: vec![],
        places: vec![],
        corridors: vec![],
        events: vec![],
        notices,
    };
    if chronicle.loci.is_empty() {
        return Ok(chronicle);
    }
    let lang = inputs
        .families
        .map(|f| f.lookup(inputs.kernel))
        .transpose()?;
    let mut ctx = EraCtx {
        inputs,
        lang,
        lineage,
        chance,
        controls,
        locus_index,
        region_danger,
        activated_by_locus: BTreeMap::new(),
        node_peoples: BTreeMap::new(),
        node_centrality: BTreeMap::new(),
        region_owner: BTreeMap::new(),
        trade_routes: vec![],
        chronicle,
    };
    run_era1_authored(&mut ctx);
    run_era1_homelands(&mut ctx);
    run_era2_network(&mut ctx);
    run_era2_entrepots(&mut ctx);
    run_era2_frontier_markets(&mut ctx);
    run_era2_doors(&mut ctx);
    let old_capitals = run_era2_old_powers(&mut ctx);
    run_era2_catastrophes(&mut ctx, &old_capitals);
    let realm_start = run_era3_realms(&mut ctx);
    run_era3_contested_keeps(&mut ctx);
    run_era3_watch_fortresses(&mut ctx, realm_start);
    run_era3_sacred_seats(&mut ctx);
    run_era4_wonders(&mut ctx);
    finalize_contract(&mut ctx);
    Ok(ctx.chronicle)
}

fn run_era1_authored(ctx: &mut EraCtx<'_>) {
    let authored: Vec<(usize, SettlementRequest, CandidateLocus)> = ctx
        .chronicle
        .loci
        .iter()
        .enumerate()
        .filter_map(|(li, l)| l.authored.clone().map(|req| (li, req, l.clone())))
        .collect();
    for (li, req, locus) in authored {
        let ev = ChronicleEvent {
            era: Era::Homelands,
            years_ago: Era::Homelands.years_ago(),
            place: req.id,
            kind: EventKind::Authored { request_id: req.id },
            summary: format!("Authored anchor '{}'", req.name),
        };
        let sub_lang = ctx.substrate_at(locus.at);
        ctx.push_place(
            li,
            ActivatedPlace {
                id: req.id,
                locus_id: locus.id,
                at: locus.at,
                primary_role: PlaceRole::Authored,
                roles: vec![PlaceRole::Authored],
                status: PlaceStatus::Living,
                founded_era: Era::Homelands,
                primary_people: None,
                peoples: vec![],
                presence: vec![],
                substrate_language: sub_lang,
                realm: None,
                rivals: vec![],
                pinned: true,
                name: Some(req.name),
                requested_census: req.census,
                requested_envelope: req.envelope,
                site_qualities: vec![SiteQuality::AuthoredAnchor],
                causes: locus.causes,
                events: vec![ev.clone()],
                centrality: 0,
            },
            ev,
        );
    }
}

fn run_era1_homelands(ctx: &mut EraCtx<'_>) {
    let habitable_count = ctx
        .inputs
        .natural
        .regions
        .iter()
        .enumerate()
        .filter(|(i, r)| {
            r.character.relief != Relief::Ice
                && r.character.warmth != Warmth::Polar
                && ctx.region_danger[*i] < 0.5
        })
        .count()
        .max(1);
    let raw_target = ((ctx.chronicle.habitable_land_km2 / LAND_PER_PEOPLE_KM2)
        * (0.5 + ctx.controls.peoples))
        .round()
        .max(1.) as usize;
    let target = raw_target.min(habitable_count);
    let ancestries = draw_ancestries(ctx.inputs, &ctx.chronicle.loci, ctx.chance, target);
    let mut homeland_points: Vec<Point> = ctx.chronicle.places.iter().map(|p| p.at).collect();
    let mut used_regions: BTreeSet<u32> = BTreeSet::new();

    for (ord, ancestry) in ancestries.into_iter().enumerate() {
        let profile = FolkProfile::of(ancestry);
        let Some(li) = pick_homeland_locus(ctx, ord, &profile, &homeland_points, &used_regions)
        else {
            continue;
        };
        let locus = ctx.chronicle.loci[li].clone();
        let reg_idx = locus.region.unwrap_or(0);
        used_regions.insert(reg_idx);
        homeland_points.push(locus.at);
        seat_founding_people(ctx, ord, li, locus, &profile, reg_idx);
    }
}

fn pick_homeland_locus(
    ctx: &EraCtx<'_>,
    ord: usize,
    profile: &FolkProfile,
    homeland_points: &[Point],
    used_regions: &BTreeSet<u32>,
) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    let mut fallback: Option<(usize, f64)> = None;
    for (li, locus) in ctx.chronicle.loci.iter().enumerate() {
        let Some(reg_idx) = locus.region else {
            continue;
        };
        if ctx.activated_by_locus.contains_key(&li)
            || ctx
                .region_danger
                .get(reg_idx as usize)
                .copied()
                .unwrap_or(0.)
                >= 0.5
        {
            continue;
        }
        let aff = profile.locus_affinity(locus, ctx.inputs.natural.regions.get(reg_idx as usize));
        if aff <= 0. {
            continue;
        }
        let jitter = ctx.chance.between([ord as f64, li as f64], SCORE_JITTER);
        let novelty = if used_regions.contains(&reg_idx) {
            0.35
        } else {
            1.0
        };
        let score = aff * jitter * novelty;
        let spaced = homeland_points
            .iter()
            .all(|&hp| dist_m(hp, locus.at, ctx.inputs.wrap) >= HOMELAND_SPACING_M);
        if spaced && best.is_none_or(|b| score > b.1) {
            best = Some((li, score));
        }
        if fallback.is_none_or(|b| score > b.1) {
            fallback = Some((li, score));
        }
    }
    best.or(fallback).map(|(li, _)| li)
}

fn seat_founding_people(
    ctx: &mut EraCtx<'_>,
    ord: usize,
    li: usize,
    locus: CandidateLocus,
    profile: &FolkProfile,
    reg_idx: u32,
) {
    let people_id = ctx
        .lineage
        .own("chronicle-people", &format!("{ord}-{:?}", profile.ancestry));
    let sub_lang = ctx.substrate_at(locus.at);
    let relict_refuge = ctx
        .lang
        .as_ref()
        .and_then(|l| match &l.branch_at(locus.at)?.cause {
            BranchCause::Relict { refuge } => Some(format!("{refuge:?}")),
            _ => None,
        });
    let stay_rural = locus.primary == LocusKind::RegionHeart
        && profile.urbanism < RURAL_URBANISM
        && ctx.chance.unit([ord as f64, 17.]) < (1.0 - profile.urbanism);

    let seat_locus = if stay_rural {
        None
    } else {
        let pid = ctx.lineage.own("chronicle-place", &locus.id.to_string());
        let mut causes = locus.causes;
        if let Some(refuge) = &relict_refuge {
            causes.push(PlaceCause {
                kind: "relict-substrate".into(),
                feature_id: sub_lang,
                era: Some(Era::Homelands),
                detail: format!("Ancient linguistic relict refuge ({refuge})"),
            });
        }
        let ev = ChronicleEvent {
            era: Era::Homelands,
            years_ago: Era::Homelands.years_ago(),
            place: pid,
            kind: EventKind::Founded {
                people: people_id,
                role: PlaceRole::HomelandSeat,
            },
            summary: format!(
                "Founded as {} homeland seat ({})",
                profile.ancestry.leaning().singular,
                locus.primary.label()
            ),
        };
        let lid = locus.id;
        ctx.push_place(
            li,
            ActivatedPlace {
                id: pid,
                locus_id: lid,
                at: locus.at,
                primary_role: PlaceRole::HomelandSeat,
                roles: vec![PlaceRole::HomelandSeat],
                status: PlaceStatus::Living,
                founded_era: Era::Homelands,
                primary_people: Some(people_id),
                peoples: vec![people_id],
                presence: vec![],
                substrate_language: sub_lang,
                realm: None,
                rivals: vec![],
                pinned: false,
                name: None,
                requested_census: None,
                requested_envelope: None,
                site_qualities: vec![],
                causes,
                events: vec![ev.clone()],
                centrality: 0,
            },
            ev,
        );
        Some(lid)
    };
    ctx.chronicle.peoples.push(HistoricPeople {
        id: people_id,
        ancestry: profile.ancestry,
        homeland_region: reg_idx,
        seat_locus,
        substrate_language: sub_lang,
        relict_refuge,
        openness: profile.openness,
        urbanism: profile.urbanism,
        governance: profile.governance,
    });
}

fn run_era2_network(ctx: &mut EraCtx<'_>) {
    let seats: Vec<(usize, usize)> = ctx
        .chronicle
        .places
        .iter()
        .enumerate()
        .filter_map(|(pi, p)| ctx.locus_index.get(&p.locus_id).map(|&li| (pi, li)))
        .collect();
    for &(pi, li) in &seats {
        let sp = ctx.chronicle.graph.shortest_from(li, TRADE_HORIZON_M, None);
        for &(pj, lj) in &seats {
            if pj <= pi {
                continue;
            }
            let Some(path) = sp.path_to(lj) else { continue };
            let pa = ctx.chronicle.places[pi].primary_people;
            let pb = ctx.chronicle.places[pj].primary_people;
            for &(node, _) in &path {
                *ctx.node_centrality.entry(node).or_default() += 1;
                let set = ctx.node_peoples.entry(node).or_default();
                set.extend(pa);
                set.extend(pb);
            }
            let mut riders: Vec<Id> = pa.into_iter().chain(pb).collect();
            riders.sort();
            riders.dedup();
            ctx.trade_routes.push(TradeRoute {
                from_place: pi,
                to_place: pj,
                path,
                riders,
            });
        }
    }
    for (&li, &pi) in &ctx.activated_by_locus {
        if let Some(&c) = ctx.node_centrality.get(&li) {
            ctx.chronicle.places[pi].centrality = c;
        }
    }
}

fn run_era2_entrepots(ctx: &mut EraCtx<'_>) {
    let openness: BTreeMap<Id, f64> = ctx
        .chronicle
        .peoples
        .iter()
        .map(|p| (p.id, p.openness))
        .collect();
    let mut cands: Vec<(usize, f64, Vec<Id>)> = ctx
        .node_peoples
        .iter()
        .filter(|(&li, set)| {
            !ctx.activated_by_locus.contains_key(&li)
                && set.len() >= 2
                && ctx.chronicle.loci[li].tags.iter().any(|t| t.coastal())
        })
        .map(|(&li, set)| {
            let open_sum: f64 = set
                .iter()
                .map(|id| openness.get(id).copied().unwrap_or(0.5))
                .sum();
            let island_bonus = if ctx.chronicle.loci[li].island {
                1.6
            } else {
                1.0
            };
            let cent = f64::from(ctx.node_centrality.get(&li).copied().unwrap_or(1));
            let jitter = ctx.chance.between([201., li as f64], SCORE_JITTER);
            (
                li,
                open_sum * island_bonus * cent * jitter,
                set.iter().copied().collect(),
            )
        })
        .collect();
    cands.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut placed: Vec<Point> = vec![];
    for (li, _, blend) in cands {
        let locus = ctx.chronicle.loci[li].clone();
        if placed
            .iter()
            .any(|&ep| dist_m(ep, locus.at, ctx.inputs.wrap) < ENTREPOT_SPACING_M)
        {
            continue;
        }
        placed.push(locus.at);
        let pid = ctx.lineage.own("chronicle-place", &locus.id.to_string());
        let ev = ChronicleEvent {
            era: Era::ContactAndEmpires,
            years_ago: Era::ContactAndEmpires.years_ago(),
            place: pid,
            kind: EventKind::Blended {
                peoples: blend.clone(),
            },
            summary: format!(
                "{} bridging {} peoples' trade",
                if locus.island {
                    "Blended merchant isle"
                } else {
                    "Blended sea entrepôt"
                },
                blend.len()
            ),
        };
        let sub_lang = ctx.substrate_at(locus.at);
        let cent = ctx.node_centrality.get(&li).copied().unwrap_or(1);
        ctx.push_place(
            li,
            ActivatedPlace {
                id: pid,
                locus_id: locus.id,
                at: locus.at,
                primary_role: PlaceRole::Entrepot,
                roles: vec![PlaceRole::Entrepot],
                status: PlaceStatus::Living,
                founded_era: Era::ContactAndEmpires,
                primary_people: blend.first().copied(),
                peoples: blend,
                presence: vec![],
                substrate_language: sub_lang,
                realm: None,
                rivals: vec![],
                pinned: false,
                name: None,
                requested_census: None,
                requested_envelope: None,
                site_qualities: vec![],
                causes: locus.causes,
                events: vec![ev.clone()],
                centrality: cent,
            },
            ev,
        );
    }
}

fn run_era2_frontier_markets(ctx: &mut EraCtx<'_>) {
    let iso_peoples: Vec<HistoricPeople> = ctx
        .chronicle
        .peoples
        .iter()
        .filter(|p| p.openness <= ISOLATIONIST_OPENNESS && p.seat_locus.is_some())
        .cloned()
        .collect();
    for iso in iso_peoples {
        let Some((mli, other_people)) = find_frontier_market_node(ctx, &iso) else {
            continue;
        };
        let locus = ctx.chronicle.loci[mli].clone();
        let pid = ctx.lineage.own("chronicle-place", &locus.id.to_string());
        let blend = vec![iso.id, other_people];
        let ev = ChronicleEvent {
            era: Era::ContactAndEmpires,
            years_ago: Era::ContactAndEmpires.years_ago(),
            place: pid,
            kind: EventKind::Blended {
                peoples: blend.clone(),
            },
            summary: format!(
                "Frontier market outside {} homeland ({})",
                iso.ancestry.leaning().singular,
                locus.primary.label()
            ),
        };
        let sub_lang = ctx.substrate_at(locus.at);
        let cent = ctx.node_centrality.get(&mli).copied().unwrap_or(1);
        ctx.push_place(
            mli,
            ActivatedPlace {
                id: pid,
                locus_id: locus.id,
                at: locus.at,
                primary_role: PlaceRole::FrontierMarket,
                roles: vec![PlaceRole::FrontierMarket],
                status: PlaceStatus::Living,
                founded_era: Era::ContactAndEmpires,
                primary_people: Some(other_people),
                peoples: blend,
                presence: vec![],
                substrate_language: sub_lang,
                realm: None,
                rivals: vec![],
                pinned: false,
                name: None,
                requested_census: None,
                requested_envelope: None,
                site_qualities: vec![],
                causes: locus.causes,
                events: vec![ev.clone()],
                centrality: cent,
            },
            ev,
        );
    }
}

fn find_frontier_market_node(ctx: &EraCtx<'_>, iso: &HistoricPeople) -> Option<(usize, Id)> {
    let seat_li = *ctx.locus_index.get(&iso.seat_locus?)?;
    let sp = ctx
        .chronicle
        .graph
        .shortest_from(seat_li, TRADE_HORIZON_M, None);
    let (other_li, _, other_people) = ctx
        .chronicle
        .places
        .iter()
        .filter(|p| p.primary_people.is_some_and(|id| id != iso.id))
        .filter_map(|p| {
            let li = *ctx.locus_index.get(&p.locus_id)?;
            sp.dist[li]
                .is_finite()
                .then_some((li, sp.dist[li], p.primary_people?))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let path = sp.path_to(other_li)?;
    let mli = path
        .iter()
        .skip(1)
        .take(path.len().saturating_sub(2))
        .map(|&(n, _)| n)
        .find(|&n| {
            !ctx.activated_by_locus.contains_key(&n)
                && ctx.chronicle.loci[n].region != Some(iso.homeland_region)
        })?;
    Some((mli, other_people))
}

fn run_era2_doors(ctx: &mut EraCtx<'_>) {
    let mut visited = BTreeSet::new();
    let pairs: Vec<(usize, usize)> = ctx
        .chronicle
        .loci
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            let pid = l
                .partner
                .filter(|_| l.tags.contains(&LocusKind::VeilDoor))?;
            if visited.contains(&l.id) || visited.contains(&pid) {
                return None;
            }
            let &j = ctx.locus_index.get(&pid)?;
            visited.insert(l.id);
            visited.insert(pid);
            Some((i, j))
        })
        .collect();
    for (ord, (la, lb)) in pairs.into_iter().enumerate() {
        activate_door_pair(ctx, ord, la, lb);
    }
}

fn activate_door_pair(ctx: &mut EraCtx<'_>, ord: usize, la: usize, lb: usize) {
    let (Some(pa), Some(pb)) = (
        ctx.nearest_people(la, DOOR_REACH_M),
        ctx.nearest_people(lb, DOOR_REACH_M),
    ) else {
        return;
    };
    let prob = if pa != pb {
        (DOOR_ACTIVATION_PROB * 1.4).min(0.9)
    } else {
        DOOR_ACTIVATION_PROB * 0.5
    };
    if ctx.chance.unit([303., ord as f64]) > prob {
        return;
    }
    let place_a = door_place_id(ctx, la);
    let place_b = door_place_id(ctx, lb);
    let blend = if pa == pb { vec![pa] } else { vec![pa, pb] };
    activate_one_door_end(ctx, la, place_a, place_b, pa, &blend);
    activate_one_door_end(ctx, lb, place_b, place_a, pb, &blend);
}

fn door_place_id(ctx: &EraCtx<'_>, li: usize) -> Id {
    ctx.activated_by_locus
        .get(&li)
        .map(|&pi| ctx.chronicle.places[pi].id)
        .unwrap_or_else(|| {
            ctx.lineage
                .own("chronicle-place", &ctx.chronicle.loci[li].id.to_string())
        })
}

fn activate_one_door_end(
    ctx: &mut EraCtx<'_>,
    li: usize,
    pid: Id,
    partner_pid: Id,
    local_people: Id,
    blend: &[Id],
) {
    let door_feat = ctx.chronicle.loci[li]
        .causes
        .iter()
        .find(|c| c.kind == "veil-door")
        .and_then(|c| c.feature_id);
    let ev = ChronicleEvent {
        era: Era::ContactAndEmpires,
        years_ago: Era::ContactAndEmpires.years_ago(),
        place: pid,
        kind: EventKind::DoorLinked {
            partner_place: partner_pid,
            door_id: door_feat,
        },
        summary: "Paired Veil door port linking distant lands".into(),
    };
    if let Some(&existing) = ctx.activated_by_locus.get(&li) {
        let p = &mut ctx.chronicle.places[existing];
        if !p.roles.contains(&PlaceRole::DoorPort) {
            p.roles.push(PlaceRole::DoorPort);
        }
        for &b in blend {
            if !p.peoples.contains(&b) {
                p.peoples.push(b);
            }
        }
        p.events.push(ev.clone());
        ctx.chronicle.events.push(ev);
        return;
    }
    let locus = ctx.chronicle.loci[li].clone();
    let sub_lang = ctx.substrate_at(locus.at);
    let cent = ctx.node_centrality.get(&li).copied().unwrap_or(1);
    ctx.push_place(
        li,
        ActivatedPlace {
            id: pid,
            locus_id: locus.id,
            at: locus.at,
            primary_role: PlaceRole::DoorPort,
            roles: vec![PlaceRole::DoorPort],
            status: PlaceStatus::Living,
            founded_era: Era::ContactAndEmpires,
            primary_people: Some(local_people),
            peoples: blend.to_vec(),
            presence: vec![],
            substrate_language: sub_lang,
            realm: None,
            rivals: vec![],
            pinned: false,
            name: None,
            requested_census: None,
            requested_envelope: None,
            site_qualities: vec![],
            causes: locus.causes,
            events: vec![ev.clone()],
            centrality: cent,
        },
        ev,
    );
}

fn run_era2_old_powers(ctx: &mut EraCtx<'_>) -> Vec<(usize, Id)> {
    let founding: Vec<usize> = ctx
        .chronicle
        .places
        .iter()
        .enumerate()
        .filter(|(_, p)| p.primary_role == PlaceRole::HomelandSeat)
        .map(|(i, _)| i)
        .collect();
    let count =
        (founding.len() as f64 * OLD_POWER_SHARE * ctx.controls.upheaval * 2.0).round() as usize;
    let mut ranked: Vec<(usize, f64)> = founding
        .iter()
        .map(|&pi| {
            let cent = f64::from(ctx.chronicle.places[pi].centrality.max(1));
            (
                pi,
                cent * ctx.chance.between([401., pi as f64], SCORE_JITTER),
            )
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut capitals = vec![];
    for (ord, &(cap_pi, _)) in ranked.iter().take(count).enumerate() {
        if let Some(realm_id) = expand_one_old_power(ctx, ord, cap_pi) {
            capitals.push((cap_pi, realm_id));
        }
    }
    capitals
}

fn expand_one_old_power(ctx: &mut EraCtx<'_>, ord: usize, cap_pi: usize) -> Option<Id> {
    let cap_lid = ctx.chronicle.places[cap_pi].locus_id;
    let cap_li = *ctx.locus_index.get(&cap_lid)?;
    let founder = ctx.chronicle.places[cap_pi].primary_people?;
    let realm_id = ctx
        .lineage
        .own("chronicle-old-realm", &format!("{ord}-{cap_lid}"));
    let gov = ctx
        .chronicle
        .peoples
        .iter()
        .find(|p| p.id == founder)
        .map_or(Governance::Kingship, |p| p.governance);
    ctx.chronicle.realms.push(HistoricRealm {
        id: realm_id,
        capital_locus: cap_lid,
        founder_people: founder,
        governance: gov,
        living: false,
        claimed_regions: vec![],
        rivals: vec![],
        seats: vec![],
        relations: vec![],
    });
    let sp =
        ctx.chronicle
            .graph
            .shortest_from(cap_li, OLD_EMPIRE_REACH_M, Some(OLD_EMPIRE_MAX_HOPS));
    conquer_neighbours(ctx, ord, cap_pi, founder, realm_id, &sp);
    plant_colonial_port(ctx, cap_pi, founder, &sp);
    Some(realm_id)
}

fn conquer_neighbours(
    ctx: &mut EraCtx<'_>,
    ord: usize,
    cap_pi: usize,
    founder: Id,
    realm_id: Id,
    sp: &graph::ShortestPaths,
) {
    let mut targets: Vec<(usize, f64)> = ctx
        .chronicle
        .places
        .iter()
        .enumerate()
        .filter(|(pi, p)| {
            *pi != cap_pi
                && !p.pinned
                && p.status == PlaceStatus::Living
                && p.primary_people != Some(founder)
        })
        .filter_map(|(pi, p)| {
            let li = *ctx.locus_index.get(&p.locus_id)?;
            sp.dist[li].is_finite().then_some((pi, sp.dist[li]))
        })
        .collect();
    targets.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let max_c = if ctx.chance.unit([409., ord as f64]) < 0.5 {
        1
    } else {
        2
    };
    for &(tpi, _) in targets.iter().take(max_c) {
        let place_id = ctx.chronicle.places[tpi].id;
        let old_people = ctx.chronicle.places[tpi].primary_people;
        let ev = ChronicleEvent {
            era: Era::ContactAndEmpires,
            years_ago: Era::ContactAndEmpires.years_ago().saturating_sub(150),
            place: place_id,
            kind: EventKind::Conquered {
                by_realm: realm_id,
                substrate_people: old_people,
            },
            summary: "Conquered by an Era II power; older folk remain as substrate".into(),
        };
        let place = &mut ctx.chronicle.places[tpi];
        if !place.peoples.contains(&founder) {
            place.peoples.push(founder);
        }
        place.causes.push(PlaceCause {
            kind: "conquest".into(),
            feature_id: Some(realm_id),
            era: Some(Era::ContactAndEmpires),
            detail: "Conquered seat preserving older linguistic substrate".into(),
        });
        place.events.push(ev.clone());
        ctx.chronicle.events.push(ev);
    }
}

fn plant_colonial_port(
    ctx: &mut EraCtx<'_>,
    cap_pi: usize,
    founder: Id,
    sp: &graph::ShortestPaths,
) {
    let cap_at = ctx.chronicle.places[cap_pi].at;
    let Some(cli) = ctx
        .chronicle
        .loci
        .iter()
        .enumerate()
        .filter(|(li, l)| {
            !ctx.activated_by_locus.contains_key(li)
                && l.tags.iter().any(|t| t.coastal())
                && sp.dist[*li].is_finite()
                && dist_m(l.at, cap_at, ctx.inputs.wrap) >= 250_000.
        })
        .max_by(|(a, la), (b, lb)| la.quality.total_cmp(&lb.quality).then_with(|| b.cmp(a)))
        .map(|(li, _)| li)
    else {
        return;
    };
    let locus = ctx.chronicle.loci[cli].clone();
    let pid = ctx.lineage.own("chronicle-place", &locus.id.to_string());
    let sub_lang = ctx.substrate_at(locus.at);
    let cent = ctx.node_centrality.get(&cli).copied().unwrap_or(1);
    let ev = ChronicleEvent {
        era: Era::ContactAndEmpires,
        years_ago: Era::ContactAndEmpires.years_ago().saturating_sub(200),
        place: pid,
        kind: EventKind::Founded {
            people: founder,
            role: PlaceRole::ColonialPort,
        },
        summary: "Colonial port planted by an Era II maritime power".into(),
    };
    ctx.push_place(
        cli,
        ActivatedPlace {
            id: pid,
            locus_id: locus.id,
            at: locus.at,
            primary_role: PlaceRole::ColonialPort,
            roles: vec![PlaceRole::ColonialPort],
            status: PlaceStatus::Living,
            founded_era: Era::ContactAndEmpires,
            primary_people: Some(founder),
            peoples: vec![founder],
            presence: vec![],
            substrate_language: sub_lang,
            realm: None,
            rivals: vec![],
            pinned: false,
            name: None,
            requested_census: None,
            requested_envelope: None,
            site_qualities: vec![],
            causes: locus.causes,
            events: vec![ev.clone()],
            centrality: cent,
        },
        ev,
    );
}

fn run_era2_catastrophes(ctx: &mut EraCtx<'_>, old_capitals: &[(usize, Id)]) {
    let eligible: Vec<usize> = ctx
        .chronicle
        .places
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.pinned && p.status == PlaceStatus::Living)
        .map(|(i, _)| i)
        .collect();
    let count = ((eligible.len() as f64 * CATASTROPHE_SHARE * ctx.controls.upheaval).round()
        as usize)
        .min(eligible.len().saturating_sub(1));
    let mut ranked: Vec<(usize, f64, String, Option<Id>)> = eligible
        .iter()
        .map(|&pi| {
            let (s, cause, tid) =
                match_upstream_threat(ctx.inputs, ctx.chronicle.places[pi].at, old_capitals, pi);
            (
                pi,
                s * ctx.chance.between([501., pi as f64], SCORE_JITTER),
                cause,
                tid,
            )
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    for (pi, _, cause_str, threat_id) in ranked.into_iter().take(count) {
        ruin_and_spawn_successor(ctx, pi, cause_str, threat_id);
    }
}

fn ruin_and_spawn_successor(
    ctx: &mut EraCtx<'_>,
    pi: usize,
    cause_str: String,
    threat_id: Option<Id>,
) {
    let place_id = ctx.chronicle.places[pi].id;
    let ruin_at = ctx.chronicle.places[pi].at;
    let ruin_people = ctx.chronicle.places[pi].primary_people;
    let ruin_lm = ctx
        .locus_index
        .get(&ctx.chronicle.places[pi].locus_id)
        .and_then(|&li| ctx.chronicle.loci[li].landmass);
    let ev = ChronicleEvent {
        era: Era::ContactAndEmpires,
        years_ago: Era::ContactAndEmpires.years_ago().saturating_sub(320),
        place: place_id,
        kind: EventKind::Ruined {
            cause: cause_str.clone(),
            threat_id,
        },
        summary: format!("Ruined by {cause_str}"),
    };
    let p = &mut ctx.chronicle.places[pi];
    p.status = PlaceStatus::Ruined;
    p.causes.push(PlaceCause {
        kind: "ruin".into(),
        feature_id: threat_id,
        era: Some(Era::ContactAndEmpires),
        detail: format!("Ruined by {cause_str}"),
    });
    p.events.push(ev.clone());
    ctx.chronicle.events.push(ev);

    let Some(people_id) = ruin_people else { return };
    let Some(sli) = find_refugee_locus(ctx, ruin_at, ruin_lm) else {
        return;
    };
    let locus = ctx.chronicle.loci[sli].clone();
    let sid = ctx.lineage.own("chronicle-place", &locus.id.to_string());
    let sub_lang = ctx.substrate_at(locus.at);
    let cent = ctx.node_centrality.get(&sli).copied().unwrap_or(1);
    let sev = ChronicleEvent {
        era: Era::ContactAndEmpires,
        years_ago: Era::ContactAndEmpires.years_ago().saturating_sub(350),
        place: sid,
        kind: EventKind::RefugeeFounded {
            from_ruin: place_id,
            people: people_id,
        },
        summary: format!("Refugee successor founded after {cause_str}"),
    };
    ctx.push_place(
        sli,
        ActivatedPlace {
            id: sid,
            locus_id: locus.id,
            at: locus.at,
            primary_role: PlaceRole::SuccessorSeat,
            roles: vec![PlaceRole::SuccessorSeat],
            status: PlaceStatus::Living,
            founded_era: Era::ContactAndEmpires,
            primary_people: Some(people_id),
            peoples: vec![people_id],
            presence: vec![],
            substrate_language: sub_lang,
            realm: None,
            rivals: vec![],
            pinned: false,
            name: None,
            requested_census: None,
            requested_envelope: None,
            site_qualities: vec![],
            causes: locus.causes,
            events: vec![sev.clone()],
            centrality: cent,
        },
        sev,
    );
}

fn find_refugee_locus(ctx: &EraCtx<'_>, ruin_at: Point, ruin_lm: Option<u32>) -> Option<usize> {
    ctx.chronicle
        .loci
        .iter()
        .enumerate()
        .filter(|(li, l)| {
            !ctx.activated_by_locus.contains_key(li)
                && l.landmass == ruin_lm
                && l.region
                    .is_none_or(|r| ctx.region_danger.get(r as usize).copied().unwrap_or(0.) < 0.5)
        })
        .filter_map(|(li, l)| {
            let d = dist_m(ruin_at, l.at, ctx.inputs.wrap);
            (REFUGEE_MIN_M..=REFUGEE_MAX_M)
                .contains(&d)
                .then_some((li, l.quality))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|(li, _)| li)
}

fn run_era3_realms(ctx: &mut EraCtx<'_>) -> usize {
    let major_living: Vec<usize> = ctx
        .chronicle
        .places
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            p.status == PlaceStatus::Living
                && matches!(
                    p.primary_role,
                    PlaceRole::Authored
                        | PlaceRole::HomelandSeat
                        | PlaceRole::Entrepot
                        | PlaceRole::ColonialPort
                        | PlaceRole::SuccessorSeat
                )
        })
        .map(|(i, _)| i)
        .collect();
    let realm_start = ctx.chronicle.realms.len();
    for (ord, &pi) in major_living.iter().enumerate() {
        seat_living_realm(ctx, ord, pi);
    }
    for (&reg, &(ridx, _)) in &ctx.region_owner {
        ctx.chronicle.realms[ridx].claimed_regions.push(reg);
    }
    realm_start
}

fn seat_living_realm(ctx: &mut EraCtx<'_>, ord: usize, pi: usize) {
    let cap_lid = ctx.chronicle.places[pi].locus_id;
    let Some(&cap_li) = ctx.locus_index.get(&cap_lid) else {
        return;
    };
    let founder = ctx.chronicle.places[pi]
        .primary_people
        .or_else(|| ctx.chronicle.peoples.first().map(|p| p.id))
        .unwrap_or(cap_lid);
    let gov = ctx
        .chronicle
        .peoples
        .iter()
        .find(|p| p.id == founder)
        .map_or(Governance::Kingship, |p| p.governance);
    let realm_id = ctx
        .lineage
        .own("chronicle-realm", &format!("{ord}-{cap_lid}"));
    let ridx = ctx.chronicle.realms.len();
    ctx.chronicle.realms.push(HistoricRealm {
        id: realm_id,
        capital_locus: cap_lid,
        founder_people: founder,
        governance: gov,
        living: true,
        claimed_regions: vec![],
        rivals: vec![],
        seats: vec![],
        relations: vec![],
    });
    let ev = ChronicleEvent {
        era: Era::LivingRealms,
        years_ago: Era::LivingRealms.years_ago(),
        place: ctx.chronicle.places[pi].id,
        kind: EventKind::RealmSeat { realm: realm_id },
        summary: format!("Living realm capital ({gov:?})"),
    };
    ctx.chronicle.places[pi].realm = Some(realm_id);
    ctx.chronicle.places[pi].events.push(ev.clone());
    ctx.chronicle.events.push(ev);

    let sp = ctx
        .chronicle
        .graph
        .shortest_from(cap_li, REALM_CLAIM_REACH_M, None);
    for (li, locus) in ctx.chronicle.loci.iter().enumerate() {
        let cost = sp.dist[li];
        let Some(reg) = locus.region.filter(|_| cost.is_finite()) else {
            continue;
        };
        let r = &ctx.inputs.natural.regions[reg as usize];
        let blocked = r.character.relief == Relief::Ice
            || r.character.warmth == Warmth::Polar
            || ctx.region_danger[reg as usize] >= 0.5;
        if !blocked && ctx.region_owner.get(&reg).is_none_or(|&(_, b)| cost < b) {
            ctx.region_owner.insert(reg, (ridx, cost));
        }
    }
}

fn run_era3_contested_keeps(ctx: &mut EraCtx<'_>) {
    if ctx.controls.rivalry <= 0. {
        return;
    }
    let mut seams = collect_rival_seams(ctx);
    seams.sort_by(|a, b| b.3.total_cmp(&a.3).then_with(|| a.0.cmp(&b.0)));
    let mut fortified = BTreeSet::new();
    for (ord, (sli, ra, rb, tension)) in seams.into_iter().enumerate() {
        if ctx.activated_by_locus.contains_key(&sli) || fortified.contains(&(ra, rb)) {
            continue;
        }
        if ctx.chance.unit([601., ord as f64]) > (ctx.controls.rivalry * tension).clamp(0., 1.) {
            continue;
        }
        fortified.insert((ra, rb));
        place_contested_keep(ctx, sli, ra, rb);
    }
}

fn collect_rival_seams(ctx: &EraCtx<'_>) -> Vec<(usize, usize, usize, f64)> {
    let mut seams = vec![];
    for link in &ctx.inputs.natural.links {
        let (Some(&(ra, _)), Some(&(rb, _))) =
            (ctx.region_owner.get(&link.a), ctx.region_owner.get(&link.b))
        else {
            continue;
        };
        if ra == rb {
            continue;
        }
        let pair = if ra < rb { (ra, rb) } else { (rb, ra) };
        let Some(sli) = ctx
            .chronicle
            .loci
            .iter()
            .enumerate()
            .filter(|(li, l)| {
                !ctx.activated_by_locus.contains_key(li)
                    && (l.region == Some(link.a) || l.region == Some(link.b))
            })
            .min_by(|(_, a), (_, b)| {
                dist_m(a.at, link.pass, ctx.inputs.wrap).total_cmp(&dist_m(
                    b.at,
                    link.pass,
                    ctx.inputs.wrap,
                ))
            })
            .map(|(li, _)| li)
        else {
            continue;
        };
        let strategic = [
            LocusKind::Pass,
            LocusKind::Strait,
            LocusKind::RiverConfluence,
        ]
        .iter()
        .any(|k| ctx.chronicle.loci[sli].tags.contains(k));
        seams.push((sli, pair.0, pair.1, if strategic { 1.0 } else { 0.65 }));
    }
    seams
}

fn place_contested_keep(ctx: &mut EraCtx<'_>, sli: usize, ra: usize, rb: usize) {
    let id_a = ctx.chronicle.realms[ra].id;
    let id_b = ctx.chronicle.realms[rb].id;
    if !ctx.chronicle.realms[ra].rivals.contains(&id_b) {
        ctx.chronicle.realms[ra].rivals.push(id_b);
    }
    if !ctx.chronicle.realms[rb].rivals.contains(&id_a) {
        ctx.chronicle.realms[rb].rivals.push(id_a);
    }
    let locus = ctx.chronicle.loci[sli].clone();
    let pid = ctx.lineage.own("chronicle-place", &locus.id.to_string());
    let sub_lang = ctx.substrate_at(locus.at);
    let cent = ctx.node_centrality.get(&sli).copied().unwrap_or(1);
    let founder_a = ctx.chronicle.realms[ra].founder_people;
    let founder_b = ctx.chronicle.realms[rb].founder_people;
    let mut causes = locus.causes;
    causes.push(PlaceCause {
        kind: "contested-border".into(),
        feature_id: Some(id_a),
        era: Some(Era::LivingRealms),
        detail: format!(
            "Fortified keep contesting {} between rival realms",
            locus.primary.label()
        ),
    });
    let ev = ChronicleEvent {
        era: Era::LivingRealms,
        years_ago: Era::LivingRealms.years_ago().saturating_sub(40),
        place: pid,
        kind: EventKind::Contested {
            realms: vec![id_a, id_b],
        },
        summary: format!("Contested border keep guarding {}", locus.primary.label()),
    };
    ctx.push_place(
        sli,
        ActivatedPlace {
            id: pid,
            locus_id: locus.id,
            at: locus.at,
            primary_role: PlaceRole::ContestedKeep,
            roles: vec![PlaceRole::ContestedKeep],
            status: PlaceStatus::Contested,
            founded_era: Era::LivingRealms,
            primary_people: Some(founder_a),
            peoples: vec![founder_a, founder_b],
            presence: vec![],
            substrate_language: sub_lang,
            realm: Some(id_a),
            rivals: vec![id_a, id_b],
            pinned: false,
            name: None,
            requested_census: None,
            requested_envelope: None,
            site_qualities: vec![],
            causes,
            events: vec![ev.clone()],
            centrality: cent,
        },
        ev,
    );
}

fn run_era3_watch_fortresses(ctx: &mut EraCtx<'_>, realm_start: usize) {
    if ctx.controls.rivalry <= 0. {
        return;
    }
    for (ord, ridx) in (realm_start..ctx.chronicle.realms.len()).enumerate() {
        let Some((wli, threat_id)) = find_danger_frontier(ctx, ridx) else {
            continue;
        };
        if ctx.chance.unit([651., ord as f64]) > ctx.controls.rivalry * 0.75 {
            continue;
        }
        place_watch_fortress(ctx, ridx, wli, threat_id);
    }
}

fn find_danger_frontier(ctx: &EraCtx<'_>, ridx: usize) -> Option<(usize, Option<Id>)> {
    let claimed: BTreeSet<u32> = ctx.chronicle.realms[ridx]
        .claimed_regions
        .iter()
        .copied()
        .collect();
    ctx.inputs.natural.links.iter().find_map(|link| {
        let (safe_reg, danger_reg) =
            if claimed.contains(&link.a) && ctx.region_danger[link.b as usize] >= 0.5 {
                (link.a, link.b)
            } else if claimed.contains(&link.b) && ctx.region_danger[link.a as usize] >= 0.5 {
                (link.b, link.a)
            } else {
                return None;
            };
        let li = ctx
            .chronicle
            .loci
            .iter()
            .enumerate()
            .filter(|(i, l)| !ctx.activated_by_locus.contains_key(i) && l.region == Some(safe_reg))
            .min_by(|(_, a), (_, b)| {
                dist_m(a.at, link.pass, ctx.inputs.wrap).total_cmp(&dist_m(
                    b.at,
                    link.pass,
                    ctx.inputs.wrap,
                ))
            })
            .map(|(i, _)| i)?;
        let dr = &ctx.inputs.natural.regions[danger_reg as usize];
        let threat_id = ctx.inputs.wildlife.dangerous.iter().find_map(|d| {
            ctx.inputs
                .kernel
                .relation(&d.geometry, &dr.geometry, Predicate::Intersects)
                .ok()
                .filter(|&hit| hit)
                .map(|_| d.id)
        });
        Some((li, threat_id))
    })
}

fn place_watch_fortress(ctx: &mut EraCtx<'_>, ridx: usize, wli: usize, threat_id: Option<Id>) {
    let realm_id = ctx.chronicle.realms[ridx].id;
    let founder = ctx.chronicle.realms[ridx].founder_people;
    let locus = ctx.chronicle.loci[wli].clone();
    let pid = ctx.lineage.own("chronicle-place", &locus.id.to_string());
    let sub_lang = ctx.substrate_at(locus.at);
    let cent = ctx.node_centrality.get(&wli).copied().unwrap_or(1);
    let mut causes = locus.causes;
    causes.push(PlaceCause {
        kind: "watch-frontier".into(),
        feature_id: threat_id,
        era: Some(Era::LivingRealms),
        detail: "Watch fortress holding the frontier against dangerous country".into(),
    });
    let ev = ChronicleEvent {
        era: Era::LivingRealms,
        years_ago: Era::LivingRealms.years_ago().saturating_sub(60),
        place: pid,
        kind: EventKind::WatchEstablished {
            realm: realm_id,
            threat_id,
        },
        summary: "Frontier watch fortress guarding against dangerous wilds".into(),
    };
    ctx.push_place(
        wli,
        ActivatedPlace {
            id: pid,
            locus_id: locus.id,
            at: locus.at,
            primary_role: PlaceRole::WatchFortress,
            roles: vec![PlaceRole::WatchFortress],
            status: PlaceStatus::Living,
            founded_era: Era::LivingRealms,
            primary_people: Some(founder),
            peoples: vec![founder],
            presence: vec![],
            substrate_language: sub_lang,
            realm: Some(realm_id),
            rivals: vec![],
            pinned: false,
            name: None,
            requested_census: None,
            requested_envelope: None,
            site_qualities: vec![],
            causes,
            events: vec![ev.clone()],
            centrality: cent,
        },
        ev,
    );
}

fn run_era3_sacred_seats(ctx: &mut EraCtx<'_>) {
    let n_sacred = (ctx.chronicle.peoples.len() as f64 * SACRED_PER_PEOPLE).round() as usize;
    let mut cands: Vec<(usize, f64)> = ctx
        .chronicle
        .loci
        .iter()
        .enumerate()
        .filter(|(li, l)| {
            !ctx.activated_by_locus.contains_key(li)
                && l.region
                    .is_none_or(|r| ctx.region_danger.get(r as usize).copied().unwrap_or(0.) < 0.5)
        })
        .filter_map(|(li, l)| {
            let s = sacred_score(l);
            (s > 0.).then(|| (li, s * ctx.chance.between([701., li as f64], SCORE_JITTER)))
        })
        .collect();
    cands.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    for (sli, _) in cands.into_iter().take(n_sacred) {
        let locus = ctx.chronicle.loci[sli].clone();
        let pid = ctx.lineage.own("chronicle-place", &locus.id.to_string());
        let sub_lang = ctx.substrate_at(locus.at);
        let owner_realm = locus.region.and_then(|r| {
            ctx.region_owner
                .get(&r)
                .map(|&(ri, _)| ctx.chronicle.realms[ri].id)
        });
        let near_people = ctx.nearest_people(sli, TRADE_HORIZON_M);
        let ev = ChronicleEvent {
            era: Era::LivingRealms,
            years_ago: Era::LivingRealms.years_ago(),
            place: pid,
            kind: EventKind::SacredFounded {
                people: near_people,
            },
            summary: format!("Pilgrimage sanctuary at {}", locus.primary.label()),
        };
        ctx.push_place(
            sli,
            ActivatedPlace {
                id: pid,
                locus_id: locus.id,
                at: locus.at,
                primary_role: PlaceRole::SacredSeat,
                roles: vec![PlaceRole::SacredSeat],
                status: PlaceStatus::Living,
                founded_era: Era::LivingRealms,
                primary_people: near_people,
                peoples: near_people.into_iter().collect(),
                presence: vec![],
                substrate_language: sub_lang,
                realm: owner_realm,
                rivals: vec![],
                pinned: false,
                name: None,
                requested_census: None,
                requested_envelope: None,
                site_qualities: vec![],
                causes: locus.causes,
                events: vec![ev.clone()],
                centrality: 0,
            },
            ev,
        );
    }
}

fn sacred_score(l: &CandidateLocus) -> f64 {
    let f = |c: bool, w: f64| if c { w } else { 0. };
    f(l.tags.contains(&LocusKind::OasisSpring), 1.4)
        + f(
            l.tags.contains(&LocusKind::SaltBasin) || l.tags.contains(&LocusKind::GreenwoodHeart),
            1.1,
        )
        + f(
            l.crafts.contains(&Craft::Aurora) || l.crafts.contains(&Craft::Pressure),
            0.9,
        )
        + f(l.tags.contains(&LocusKind::CraftConfluence), 1.2)
}

fn run_era4_wonders(ctx: &mut EraCtx<'_>) {
    let target = ((ctx.chronicle.habitable_land_km2 / LAND_PER_WONDER_KM2) * ctx.controls.wonders)
        .round() as usize;
    if target == 0 {
        return;
    }
    let mut cands: Vec<(usize, PlaceRole, f64, String)> = ctx
        .chronicle
        .loci
        .iter()
        .enumerate()
        .filter(|(li, _)| !ctx.activated_by_locus.contains_key(li))
        .filter_map(|(li, l)| {
            let (role, score, text) = wonder_candidate(l)?;
            Some((
                li,
                role,
                score * ctx.chance.between([801., li as f64], SCORE_JITTER),
                text,
            ))
        })
        .collect();
    cands.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

    for (wli, role, _, desc) in cands.into_iter().take(target) {
        let locus = ctx.chronicle.loci[wli].clone();
        let pid = ctx.lineage.own("chronicle-place", &locus.id.to_string());
        let sub_lang = ctx.substrate_at(locus.at);
        let owner_realm = locus.region.and_then(|r| {
            ctx.region_owner
                .get(&r)
                .map(|&(ri, _)| ctx.chronicle.realms[ri].id)
        });
        let near_people = ctx.nearest_people(wli, TRADE_HORIZON_M);
        let ev = ChronicleEvent {
            era: Era::Curiosities,
            years_ago: Era::Curiosities.years_ago(),
            place: pid,
            kind: EventKind::WonderFounded { role },
            summary: desc,
        };
        ctx.push_place(
            wli,
            ActivatedPlace {
                id: pid,
                locus_id: locus.id,
                at: locus.at,
                primary_role: role,
                roles: vec![role],
                status: PlaceStatus::Living,
                founded_era: Era::Curiosities,
                primary_people: near_people,
                peoples: near_people.into_iter().collect(),
                presence: vec![],
                substrate_language: sub_lang,
                realm: owner_realm,
                rivals: vec![],
                pinned: false,
                name: None,
                requested_census: None,
                requested_envelope: None,
                site_qualities: vec![],
                causes: locus.causes,
                events: vec![ev.clone()],
                centrality: 0,
            },
            ev,
        );
    }
}

fn wonder_candidate(l: &CandidateLocus) -> Option<(PlaceRole, f64, String)> {
    if l.tags.contains(&LocusKind::CraftConfluence) {
        return Some((
            PlaceRole::Retreat,
            2.2,
            "Arcane retreat where three magical crafts meet".into(),
        ));
    }
    if l.tags.contains(&LocusKind::MineralProvince)
        && matches!(
            l.commodity,
            Some(Commodity::PreciousMetal | Commodity::Gems | Commodity::Arcane)
        )
    {
        return Some((
            PlaceRole::RareMine,
            1.8 * l.quality,
            format!(
                "Famed lone {} workings",
                l.commodity.map_or("ore", |c| c.item().entry.name)
            ),
        ));
    }
    if l.tags.contains(&LocusKind::FireVein)
        || l.tags.contains(&LocusKind::OasisSpring)
        || l.tags.contains(&LocusKind::Pass)
    {
        return Some((
            PlaceRole::NotableVillage,
            1.1 * l.quality,
            format!("Renowned small settlement at {}", l.primary.label()),
        ));
    }
    None
}

fn compute_region_danger(inputs: &ChronicleInputs<'_>) -> Result<Vec<f64>, String> {
    let k = inputs.kernel;
    let region_geoms: Vec<Geometry> = inputs
        .natural
        .regions
        .iter()
        .map(|r| r.geometry.clone())
        .collect();
    let danger_geoms: Vec<Geometry> = inputs
        .wildlife
        .dangerous
        .iter()
        .map(|d| d.geometry.clone())
        .collect();
    if danger_geoms.is_empty() || region_geoms.is_empty() {
        return Ok(vec![0.; inputs.natural.regions.len()]);
    }
    Ok(match k.union_all(&danger_geoms)? {
        Some(du) => k
            .intersection_areas(&du, &region_geoms)?
            .into_iter()
            .zip(&inputs.natural.regions)
            .map(|(a, r)| (a / (r.area_km2 * 1e6).max(1.)).clamp(0., 1.))
            .collect(),
        None => vec![0.; inputs.natural.regions.len()],
    })
}

fn draw_ancestries(
    inputs: &ChronicleInputs<'_>,
    loci: &[CandidateLocus],
    chance: &Chance,
    count: usize,
) -> Vec<Ancestry> {
    let mut out = Vec::with_capacity(count);
    let mut pool: Vec<FolkProfile> = FolkProfile::all();
    for step in 0..count {
        if pool.is_empty() {
            pool = FolkProfile::all();
        }
        if step == 0 {
            if let Some(pos) = pool.iter().position(|p| p.ancestry == Ancestry::Human) {
                out.push(pool.remove(pos).ancestry);
                continue;
            }
        }
        let chosen = weighted_pick(&pool, inputs, loci, chance, step);
        out.push(pool.remove(chosen).ancestry);
    }
    out
}

fn weighted_pick(
    pool: &[FolkProfile],
    inputs: &ChronicleInputs<'_>,
    loci: &[CandidateLocus],
    chance: &Chance,
    step: usize,
) -> usize {
    let weights: Vec<f64> = pool
        .iter()
        .map(|p| {
            let best_aff = loci
                .iter()
                .map(|l| {
                    p.locus_affinity(
                        l,
                        l.region
                            .and_then(|r| inputs.natural.regions.get(r as usize)),
                    )
                })
                .fold(0.1_f64, f64::max);
            (p.presence * best_aff).max(0.05)
        })
        .collect();
    let total: f64 = weights.iter().sum();
    let mut pick = chance.unit([101., step as f64]) * total;
    for (i, &w) in weights.iter().enumerate() {
        if pick <= w {
            return i;
        }
        pick -= w;
    }
    0
}

pub(super) fn match_upstream_threat(
    inputs: &ChronicleInputs<'_>,
    at: Point,
    old_capitals: &[(usize, Id)],
    place_idx: usize,
) -> (f64, String, Option<Id>) {
    let proximity = |d: f64| 1.0 - 0.55 * (d / THREAT_REACH_M).clamp(0.0, 1.0);
    let mut best: Option<(f64, String, Option<Id>)> = None;
    let mut consider = |score: f64, cause: String, id: Option<Id>| {
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, cause, id));
        }
    };

    for lair in &inputs.wildlife.lairs {
        let d = dist_m(at, lair.at, inputs.wrap);
        if d <= THREAT_REACH_M {
            if let Some((base, cause)) = lair_threat_cause(inputs, lair) {
                consider(base * proximity(d), cause.into(), Some(lair.id));
            }
        }
    }
    if let Some((volc, d)) = nearest_volcano(inputs, at) {
        consider(2.25 * proximity(d), "volcanic eruption".into(), Some(volc));
    }
    if let Some((reason, id, d)) = nearest_magic_threat(inputs, at) {
        consider(2.05 * proximity(d), reason, Some(id));
    }
    if let Some(&(_, realm_id)) = old_capitals.iter().find(|&&(pi, _)| pi == place_idx) {
        consider(1.55, "imperial collapse and sack".into(), Some(realm_id));
    }
    best.unwrap_or_else(|| (0.8, "ancient war and decline".into(), None))
}

fn lair_threat_cause(
    inputs: &ChronicleInputs<'_>,
    lair: &crate::ecology::Lair,
) -> Option<(f64, &'static str)> {
    if lair.holder != crate::ecology::Kingdom::Animal {
        return None;
    }
    if let Some(sp) = inputs
        .wildlife
        .species
        .iter()
        .find(|s| s.id == lair.species)
    {
        if sp.peril() != Some(crate::ecology::Peril::Kills) {
            return None;
        }
        return if sp.has(crate::ecology::Trait::Breath) {
            Some((2.4, "dragon awakening"))
        } else {
            Some((2.1, "great-beast awakening"))
        };
    }
    if inputs
        .wildlife
        .dangerous
        .iter()
        .any(|d| d.species == lair.species && d.peril == crate::ecology::Peril::Kills)
    {
        return Some((2.4, "dragon or great-beast awakening"));
    }
    None
}

fn nearest_volcano(inputs: &ChronicleInputs<'_>, at: Point) -> Option<(Id, f64)> {
    inputs
        .natural
        .bodies
        .iter()
        .filter(|b| b.kind == BodyKind::Volcano)
        .filter_map(|b| {
            let pt = inputs.kernel.interior_position(&b.geometry).ok().map(xy)?;
            let d = dist_m(at, pt, inputs.wrap);
            (d <= THREAT_REACH_M).then_some((b.cause, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

fn nearest_magic_threat(inputs: &ChronicleInputs<'_>, at: Point) -> Option<(String, Id, f64)> {
    let pt_geom = atlas_map::regions::point(Position::XY(at));
    let mut best: Option<(String, Id, f64)> = None;
    for ls in inputs.magic.landscapes() {
        if !matches!(ls.kind, LandscapeKind::WildZone | LandscapeKind::SaltPan) {
            continue;
        }
        let mut d = inputs
            .kernel
            .distance(&ls.geometry, &pt_geom)
            .unwrap_or(f64::INFINITY);
        if let Ok(pos) = inputs.kernel.interior_position(&ls.geometry) {
            d = d.min(dist_m(at, xy(pos), inputs.wrap));
        }
        if d <= THREAT_REACH_M && best.as_ref().is_none_or(|b| d < b.2) {
            let reason = if ls.kind == LandscapeKind::WildZone {
                "Veil wild-zone rupture"
            } else {
                "encroaching salt blight"
            };
            best = Some((reason.into(), ls.id, d));
        }
    }
    best
}

/// Populate the typed `WorldChronicle` output contract (`place.presence`, `corridors`,
/// `realm.seats`, `realm.relations`) from the eras just run so downstream consumers never
/// inspect `LocusGraph` directly.
fn finalize_contract(ctx: &mut EraCtx<'_>) {
    populate_place_presence(ctx);
    populate_corridors(ctx);
    populate_realm_seats_and_relations(ctx);
}

fn populate_place_presence(ctx: &mut EraCtx<'_>) {
    let openness: BTreeMap<Id, f64> = ctx
        .chronicle
        .peoples
        .iter()
        .map(|p| (p.id, p.openness))
        .collect();
    for place in &mut ctx.chronicle.places {
        place.presence = build_place_presence(place, &openness);
        for pr in &place.presence {
            if !place.peoples.contains(&pr.people) {
                place.peoples.push(pr.people);
            }
        }
    }
}

fn build_place_presence(
    place: &ActivatedPlace,
    openness: &BTreeMap<Id, f64>,
) -> Vec<PlacePresence> {
    let mut layers: Vec<PlacePresence> = vec![];
    let conquered_sub = place.events.iter().find_map(|ev| match ev.kind {
        EventKind::Conquered {
            substrate_people, ..
        } => substrate_people,
        _ => None,
    });
    for &pid in &place.peoples {
        let open = openness.get(&pid).copied().unwrap_or(0.5);
        let (origin, weight) = presence_for_person(place, pid, conquered_sub, open);
        layers.push(PlacePresence {
            people: pid,
            share: weight,
            origin,
        });
    }
    let sum: f64 = layers.iter().map(|l| l.share).sum();
    if sum > 0. {
        for l in &mut layers {
            l.share /= sum;
        }
    }
    layers.sort_by(|a, b| {
        b.share
            .total_cmp(&a.share)
            .then_with(|| a.people.cmp(&b.people))
    });
    layers
}

fn presence_for_person(
    place: &ActivatedPlace,
    pid: Id,
    conquered_sub: Option<Id>,
    open: f64,
) -> (PresenceOrigin, f64) {
    let is_primary = place.primary_people == Some(pid);
    if conquered_sub == Some(pid) && !is_primary {
        return (PresenceOrigin::Substrate, 0.35);
    }
    if conquered_sub.is_some() && !is_primary {
        return (PresenceOrigin::RulingElite, 0.35);
    }
    match place.primary_role {
        PlaceRole::Entrepot | PlaceRole::FrontierMarket | PlaceRole::DoorPort => {
            let origin = if is_primary {
                PresenceOrigin::Native
            } else {
                PresenceOrigin::TradeQuarter
            };
            (
                origin,
                (0.35 + 0.65 * open) * if is_primary { 1.15 } else { 1.0 },
            )
        }
        PlaceRole::ColonialPort => (PresenceOrigin::Colony, if is_primary { 0.8 } else { 0.3 }),
        PlaceRole::SuccessorSeat => (PresenceOrigin::Refugee, 1.0),
        PlaceRole::SacredSeat => (PresenceOrigin::Pilgrim, 1.0),
        PlaceRole::ContestedKeep | PlaceRole::WatchFortress => {
            if is_primary {
                (PresenceOrigin::RulingElite, 0.65)
            } else {
                (PresenceOrigin::Native, 0.35)
            }
        }
        _ => (
            if is_primary {
                PresenceOrigin::Native
            } else {
                PresenceOrigin::TradeQuarter
            },
            if is_primary { 0.75 } else { 0.25 },
        ),
    }
}

fn populate_corridors(ctx: &mut EraCtx<'_>) {
    let mut by_key: BTreeMap<(Id, Id, CorridorKind), ChronicleCorridor> = BTreeMap::new();
    for route in &ctx.trade_routes {
        let a = ctx.chronicle.places[route.from_place].id;
        let b = ctx.chronicle.places[route.to_place].id;
        if a == b {
            continue;
        }
        let (from, to) = if a < b { (a, b) } else { (b, a) };
        let mode = dominant_edge_mode(&route.path);
        let waypoints: Vec<Point> = route
            .path
            .iter()
            .filter_map(|&(li, _)| ctx.chronicle.loci.get(li).map(|l| l.at))
            .collect();
        let entry = by_key
            .entry((from, to, CorridorKind::Trade))
            .or_insert_with(|| ChronicleCorridor {
                from,
                to,
                mode,
                kind: CorridorKind::Trade,
                volume: 0.,
                peoples: vec![],
                realms: vec![],
                waypoints,
            });
        entry.volume += 1.;
        for &p in &route.riders {
            if !entry.peoples.contains(&p) {
                entry.peoples.push(p);
            }
        }
    }
    add_door_and_contested_corridors(ctx, &mut by_key);
    ctx.chronicle.corridors = by_key.into_values().collect();
}

fn add_door_and_contested_corridors(
    ctx: &EraCtx<'_>,
    by_key: &mut BTreeMap<(Id, Id, CorridorKind), ChronicleCorridor>,
) {
    let by_id: BTreeMap<Id, usize> = ctx
        .chronicle
        .places
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id, i))
        .collect();
    for place in &ctx.chronicle.places {
        for ev in &place.events {
            if let EventKind::DoorLinked { partner_place, .. } = ev.kind {
                let Some(&pi) = by_id.get(&partner_place) else {
                    continue;
                };
                let (from, to) = if place.id < partner_place {
                    (place.id, partner_place)
                } else {
                    (partner_place, place.id)
                };
                let entry = by_key
                    .entry((from, to, CorridorKind::Trade))
                    .or_insert_with(|| ChronicleCorridor {
                        from,
                        to,
                        mode: EdgeMode::Door,
                        kind: CorridorKind::Trade,
                        volume: 0.,
                        peoples: place.peoples.clone(),
                        realms: vec![],
                        waypoints: vec![place.at, ctx.chronicle.places[pi].at],
                    });
                entry.mode = EdgeMode::Door;
                entry.volume += 1.5;
            }
        }
    }
    for place in &ctx.chronicle.places {
        if place.rivals.len() < 2 {
            continue;
        }
        for realm in &ctx.chronicle.realms {
            if !place.rivals.contains(&realm.id) {
                continue;
            }
            let Some(cap) = ctx
                .chronicle
                .places
                .iter()
                .find(|p| p.locus_id == realm.capital_locus)
            else {
                continue;
            };
            let (from, to) = if place.id < cap.id {
                (place.id, cap.id)
            } else {
                (cap.id, place.id)
            };
            by_key
                .entry((from, to, CorridorKind::Contested))
                .or_insert_with(|| ChronicleCorridor {
                    from,
                    to,
                    mode: EdgeMode::Land,
                    kind: CorridorKind::Contested,
                    volume: 1.,
                    peoples: place.peoples.clone(),
                    realms: place.rivals.clone(),
                    waypoints: vec![place.at, cap.at],
                });
        }
    }
}

fn dominant_edge_mode(path: &[(usize, Option<EdgeMode>)]) -> EdgeMode {
    let mut best = EdgeMode::Land;
    for &(_, mode) in path {
        let Some(m) = mode else { continue };
        let rank = |x: EdgeMode| match x {
            EdgeMode::Land => 0,
            EdgeMode::River => 1,
            EdgeMode::Sea => 2,
            EdgeMode::Door => 3,
        };
        if rank(m) > rank(best) {
            best = m;
        }
    }
    best
}

fn populate_realm_seats_and_relations(ctx: &mut EraCtx<'_>) {
    let fallen_by_cap: BTreeMap<Id, Id> = ctx
        .chronicle
        .realms
        .iter()
        .filter(|r| !r.living)
        .map(|r| (r.capital_locus, r.id))
        .collect();
    for realm in &mut ctx.chronicle.realms {
        let mut seats = vec![];
        if let Some(cap) = ctx
            .chronicle
            .places
            .iter()
            .find(|p| p.locus_id == realm.capital_locus)
        {
            seats.push(cap.id);
        }
        for place in &ctx.chronicle.places {
            if place.realm == Some(realm.id)
                && place.status != PlaceStatus::Ruined
                && !seats.contains(&place.id)
            {
                seats.push(place.id);
            }
        }
        realm.seats = seats;
        let mut relations: Vec<(Id, PolityRelation)> = realm
            .rivals
            .iter()
            .map(|&r| (r, PolityRelation::Rival))
            .collect();
        if realm.living {
            if let Some(&old_id) = fallen_by_cap.get(&realm.capital_locus) {
                relations.push((old_id, PolityRelation::SuccessorOf));
            }
        }
        realm.relations = relations;
    }
}
