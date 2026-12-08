//! Culture-driven realization of World chronicle places, authored requests, hierarchical
//! sizing, travel-cost parent assignment, multi-share demographics, and `forming::halo`
//! footprints.
use super::occupation::{LandMask, TravelGraph};
use super::*;
use crate::civilization::chronicle::{
    ActivatedPlace, Era, PlacePresence, PlaceRole, PlaceStatus, WorldChronicle,
};
use crate::civilization::peoples::{Building, CultureLookup, Pattern, ISOLATIONIST_OPENNESS};
use crate::forming::{self, Edge as FormEdge};
use crate::hydrology::OutletKind;
use std::f64::consts::{PI, TAU};

/// Per-settlement working metadata connecting realized settlements to chronicle/request facts.
#[derive(Clone, Debug, Default)]
pub(crate) struct PlaceMeta {
    pub(crate) inherited: bool,
    pub(crate) requested_census: Option<u64>,
    pub(crate) has_requested_envelope: bool,
    pub(crate) non_central: bool,
    pub(crate) primary_role: Option<PlaceRole>,
    pub(crate) founded_era: Option<Era>,
    pub(crate) centrality: u32,
    pub(crate) has_realm: bool,
    pub(crate) presence: Vec<PlacePresence>,
    pub(crate) offer_weight: f64,
}

/// Realize World-scale settlements from [`WorldChronicle::places`], honoring each living
/// culture's `Pattern` (`Mobile` peoples camp unless anchored at a permanent site).
pub(crate) fn realize_world_places(
    inputs: &SettlementInputs<'_>,
    chronicle: &WorldChronicle,
    cultures_ix: &CultureLookup<'_>,
    centers: &mut Vec<Settlement>,
    metas: &mut Vec<PlaceMeta>,
) -> Result<(), String> {
    for place in &chronicle.places {
        let center = point_in_chart(place.at, inputs.frame, inputs.wrap);
        let here = cultures_ix.at(center)?;
        let mobile_camp = place.status != PlaceStatus::Ruined
            && !place.pinned
            && !place.is_permanent_anchor()
            && here.is_some_and(|h| h.people.ways.pattern == Pattern::Mobile);

        let (role, order, functions) = chronicle_role_order_functions(place, mobile_camp);
        let evidence: Vec<Id> = place.causes.iter().filter_map(|c| c.feature_id).collect();
        let founding = place
            .events
            .iter()
            .map(|e| e.summary.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        let has_requested_envelope = place.requested_envelope.is_some();
        let envelope = place
            .requested_envelope
            .clone()
            .unwrap_or_else(|| point(center));
        let offer_weight = chronicle_offer_weight(place);

        centers.push(Settlement {
            id: place.id,
            name: place.name.clone(),
            center,
            envelope,
            role,
            functions,
            order,
            reach_m: order.spacing_m() * 0.5,
            development: 0.5,
            census: place.requested_census,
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
        metas.push(PlaceMeta {
            inherited: false,
            requested_census: place.requested_census,
            has_requested_envelope,
            non_central: place.primary_role.is_non_central(),
            primary_role: Some(place.primary_role),
            founded_era: Some(place.founded_era),
            centrality: place.centrality,
            has_realm: place.realm.is_some(),
            presence: place.presence.clone(),
            offer_weight,
        });
    }
    Ok(())
}

fn chronicle_role_order_functions(
    place: &ActivatedPlace,
    mobile_camp: bool,
) -> (SettlementRole, Order, Vec<SettlementRole>) {
    let base_role = place.primary_role.to_settlement_role();
    let mut functions: Vec<SettlementRole> =
        place.roles.iter().map(|r| r.to_settlement_role()).collect();
    if mobile_camp {
        functions.insert(0, SettlementRole::Camp);
        dedup_preserve_order(&mut functions);
        return (SettlementRole::Camp, Order::Camp, functions);
    }
    functions.insert(0, base_role);
    dedup_preserve_order(&mut functions);
    let order = if let Some(pop) = place.requested_census {
        order_for_pop(pop)
    } else if place.status == PlaceStatus::Ruined {
        Order::Village
    } else if place.primary_role.is_non_central() {
        match place.primary_role {
            PlaceRole::RareMine => Order::Town,
            PlaceRole::ContestedKeep | PlaceRole::WatchFortress | PlaceRole::SacredSeat => {
                Order::MarketTown
            }
            _ => Order::Village,
        }
    } else {
        match place.primary_role {
            PlaceRole::HomelandSeat | PlaceRole::Entrepot => Order::City,
            _ => Order::Town,
        }
    };
    (base_role, order, functions)
}

fn chronicle_offer_weight(place: &ActivatedPlace) -> f64 {
    let roles = place.roles.len().saturating_sub(1) as f64 * 0.35;
    let quals = place.site_qualities.len() as f64 * 0.25;
    let hub = if place.is_trade_hub() { 0.45 } else { 0. };
    (roles + quals + hub).clamp(0., 2.2)
}

pub(crate) fn dedup_preserve_order<T: PartialEq>(items: &mut Vec<T>) {
    let mut kept = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        if !kept.contains(&item) {
            kept.push(item);
        }
    }
    *items = kept;
}

/// Apply authored [`SettlementRequest`]s without forcing `Order::City`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_requests(
    inputs: &SettlementInputs<'_>,
    land_mask: &LandMask<'_>,
    cultures_ix: &CultureLookup<'_>,
    controls: &SettlementControls,
    draw: Chance,
    centers: &mut Vec<Settlement>,
    metas: &mut Vec<PlaceMeta>,
) -> Result<(), String> {
    let mut occupied: BTreeSet<Id> = centers.iter().map(|s| s.id).collect();
    for request in &controls.requests {
        validate_request(request, &mut occupied)?;
        let p = find_request_site(inputs, land_mask, request, draw)?;
        let here = cultures_ix.at(p)?;
        let role = request.role.unwrap_or_else(|| {
            if here.is_some_and(|h| h.people.ways.pattern == Pattern::Mobile) {
                SettlementRole::Camp
            } else {
                SettlementRole::Market
            }
        });
        let order = request_order(request, role);
        let mut functions = vec![role];
        if order >= Order::Town && role != SettlementRole::Market && role != SettlementRole::Camp {
            functions.push(SettlementRole::Market);
        }
        let (envelope, has_req_env) = match &request.envelope {
            Some(shape) => (
                validate_request_envelope(inputs, land_mask, shape, p)?,
                true,
            ),
            None => (point(p), false),
        };
        centers.push(Settlement {
            id: request.id,
            name: Some(request.name.clone()),
            center: p,
            envelope,
            role,
            functions,
            order,
            reach_m: order.spacing_m() * 0.5,
            development: 0.5,
            census: request.census,
            hinterland: 0,
            satellite_of: None,
            evidence: vec![],
            community: Community::default(),
            founding: founding_text(role, order),
            status: PlaceStatus::Living,
            site_qualities: vec![SiteQuality::AuthoredAnchor],
            chronicle: vec![],
            causes: vec![],
            substrate_language: None,
        });
        metas.push(PlaceMeta {
            inherited: false,
            requested_census: request.census,
            has_requested_envelope: has_req_env,
            non_central: false,
            primary_role: Some(PlaceRole::Authored),
            founded_era: Some(Era::LivingRealms),
            centrality: 1,
            has_realm: false,
            presence: vec![],
            offer_weight: 0.5,
        });
    }
    Ok(())
}

fn validate_request(
    request: &SettlementRequest,
    occupied: &mut BTreeSet<Id>,
) -> Result<(), String> {
    if request.id == Id::NIL
        || !occupied.insert(request.id)
        || !request.radius_m.is_finite()
        || request.radius_m < 0.
        || !request.center.iter().all(|v| v.is_finite())
    {
        return Err(
            "Settlement requests require distinct identities and finite positions and radii".into(),
        );
    }
    Ok(())
}

fn find_request_site(
    inputs: &SettlementInputs<'_>,
    land_mask: &LandMask<'_>,
    request: &SettlementRequest,
    draw: Chance,
) -> Result<Point, String> {
    let local = draw.about(&request.id.to_bytes());
    for k in 0..=72 {
        let p = if k == 0 {
            request.center
        } else {
            offset(
                request.center,
                local.unit([k as f64, 0.]) * TAU,
                request.radius_m * local.unit([k as f64, 1.]).sqrt(),
            )
        };
        if land_mask.habitable(p)? && request_siting_ok(inputs, p, &request.siting)? {
            return Ok(p);
        }
    }
    Err(format!(
        "No supported land satisfies the location and water relation for {}",
        request.name
    ))
}

fn request_order(request: &SettlementRequest, role: SettlementRole) -> Order {
    if role == SettlementRole::Camp {
        return Order::Camp;
    }
    if let Some(pop) = request.census {
        return order_for_pop(pop);
    }
    match role {
        SettlementRole::Farming | SettlementRole::Fishing | SettlementRole::Herding => {
            Order::MarketTown
        }
        SettlementRole::Sanctuary => Order::MarketTown,
        _ => Order::Town,
    }
}

fn validate_request_envelope(
    inputs: &SettlementInputs<'_>,
    land_mask: &LandMask<'_>,
    shape: &Geometry,
    p: Point,
) -> Result<Geometry, String> {
    let k = inputs.kernel;
    let covered = land_mask
        .workable(k, shape)?
        .ok_or("The requested settlement envelope misses dry land")?;
    if k.area(&covered)? < k.area(shape)? * 0.99999
        || !k.relation(&covered, &point(p), Predicate::Covers)?
    {
        return Err(
            "The required settlement envelope must contain its centre and fit on habitable land"
                .into(),
        );
    }
    LandMask::piece_at(k, covered, p)?
        .ok_or_else(|| "The required settlement envelope is disconnected".into())
}

fn request_siting_ok(
    inputs: &SettlementInputs<'_>,
    p: Point,
    condition: &Siting,
) -> Result<bool, String> {
    match *condition {
        Siting::Anywhere => Ok(true),
        Siting::Mouth => {
            let tol = (span(inputs.frame) * 0.015).clamp(400., 15_000.);
            Ok(inputs.water.reaches.iter().any(|r| {
                r.downstream.is_none()
                    && matches!(r.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea)
                    && dist_m(p, r.outlet.position, inputs.wrap) < tol
            }))
        }
        Siting::BetweenRivers {
            first,
            second,
            radius_m,
        } => {
            if first == second || radius_m <= 0. {
                return Ok(false);
            }
            let mut vectors = vec![];
            for id in [first, second] {
                let Some(r) = inputs.water.reaches.iter().find(|r| r.id == id) else {
                    return Ok(false);
                };
                let q = xy(inputs.kernel.nearest_points(&point(p), &r.geometry)?[1]);
                if dist_m(p, q, inputs.wrap) > radius_m {
                    return Ok(false);
                }
                vectors.push([q[0] - p[0], q[1] - p[1]]);
            }
            Ok(vectors[0][0] * vectors[1][0] + vectors[0][1] * vectors[1][1] < 0.)
        }
    }
}

/// Size living settlements from culture `Ways`, rural hinterlands, chronicle standing, and
/// `SettlementControls`, assign zone markets, and set travel-cost `satellite_of`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn size_and_assign_parents(
    inputs: &SettlementInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    graph: &TravelGraph,
    zones: &mut [RuralZone],
    eff_areas: &[f64],
    controls: &SettlementControls,
    draw: Chance,
    centers: &mut [Settlement],
    metas: &[PlaceMeta],
) {
    let attached = graph.attach(zones, centers, inputs.frame, inputs.wrap);
    let drawn = graph.serve_hinterlands(
        zones,
        eff_areas,
        centers,
        &attached,
        cultures_ix,
        controls,
        inputs.wrap,
    );

    // First pass: raw census for every living non-inherited settlement.
    let mut raw_central: Vec<(usize, f64)> = vec![];
    for k in 0..centers.len() {
        let meta = &metas[k];
        if meta.inherited {
            if centers[k].hinterland == 0 && drawn.hinterland_folk[k] > 0. {
                centers[k].hinterland = drawn.hinterland_folk[k].round() as u64;
            }
            continue;
        }
        if centers[k].status == PlaceStatus::Ruined {
            centers[k].census = None;
            centers[k].hinterland = 0;
            centers[k].reach_m = RUIN_DEFAULT_REACH_M;
            centers[k].development = 0.05;
            continue;
        }
        if let Some(req) = meta.requested_census {
            apply_living_metrics(
                &mut centers[k],
                req,
                drawn.hinterland_folk[k],
                drawn.area_km2[k],
                false,
            );
            continue;
        }
        let urbanism = cultures_ix
            .at(centers[k].center)
            .ok()
            .flatten()
            .map_or(0.16, |h| h.people.ways.urbanism);
        let jitter = draw.between(
            [centers[k].center[0] * 1e-4, centers[k].center[1] * 1e-4],
            [0.85, 1.18],
        );
        if centers[k].order == Order::Camp {
            let urbanize = 0.4 + 1.2 * controls.urbanization;
            let pop = (320. + 0.30 * drawn.urban_draw[k] + 550. * urbanize) * jitter;
            let pop = round50(pop.clamp(200., 4_500.));
            apply_living_metrics(
                &mut centers[k],
                pop,
                drawn.hinterland_folk[k],
                drawn.area_km2[k],
                false,
            );
            continue;
        }
        if meta.non_central {
            let pop = size_non_central(meta, urbanism, controls.urbanization, jitter);
            apply_living_metrics(
                &mut centers[k],
                pop,
                drawn.hinterland_folk[k],
                drawn.area_km2[k],
                true,
            );
            continue;
        }
        if meta.primary_role.is_some() {
            let raw = raw_central_census(meta, drawn.urban_draw[k], urbanism, controls, jitter);
            raw_central.push((k, raw));
        } else {
            let pop = size_regional_lesser(
                centers[k].order,
                meta.offer_weight,
                drawn.urban_draw[k],
                urbanism,
                controls,
                jitter,
            );
            apply_living_metrics(
                &mut centers[k],
                pop,
                drawn.hinterland_folk[k],
                drawn.area_km2[k],
                false,
            );
        }
    }

    apply_concentration_tilt(&raw_central, &drawn, controls.concentration, centers);
    assign_travel_parents(graph, &attached, inputs.wrap, centers);
}

fn size_non_central(meta: &PlaceMeta, urbanism: f64, ctrl_urban: f64, jitter: f64) -> u64 {
    let role = meta.primary_role.unwrap_or(PlaceRole::NotableVillage);
    let age = era_factor(meta.founded_era);
    let cent = 1.0 + (f64::from(meta.centrality) * 0.14).min(0.8);
    let u_mod = 0.75 + 0.55 * ctrl_urban + 0.35 * urbanism;
    let raw = match role {
        PlaceRole::ContestedKeep | PlaceRole::WatchFortress => {
            (1_300. * cent * u_mod * jitter).clamp(600., 3_600.)
        }
        PlaceRole::Retreat | PlaceRole::NotableVillage => {
            (420. * u_mod * jitter).clamp(180., 1_250.)
        }
        PlaceRole::SacredSeat => (1_100. * age * u_mod * jitter).clamp(350., 3_200.),
        PlaceRole::RareMine => (2_500. * u_mod * jitter).clamp(1_000., 6_000.),
        _ => (900. * u_mod * jitter).clamp(250., 2_500.),
    };
    round50(raw)
}

fn raw_central_census(
    meta: &PlaceMeta,
    hinterland_draw: f64,
    urbanism: f64,
    controls: &SettlementControls,
    jitter: f64,
) -> f64 {
    let role = meta.primary_role.unwrap_or(PlaceRole::HomelandSeat);
    let age = era_factor(meta.founded_era);
    let cent = 1.0 + (f64::from(meta.centrality) * 0.16).min(0.95);
    let cap = if meta.has_realm { 1.30 } else { 1.0 };
    let urbanize = 0.40 + 1.25 * controls.urbanization;
    let site_pull = 1.0 + 0.40 * controls.interaction * meta.offer_weight;
    let culture_u = 0.55 + 1.8 * urbanism;
    let base = match role {
        PlaceRole::FrontierMarket | PlaceRole::DoorPort => {
            14_000. * cent * culture_u * urbanize * site_pull * jitter
        }
        PlaceRole::Entrepot | PlaceRole::ColonialPort => {
            24_000. * cent * cap * culture_u * urbanize * site_pull * jitter
        }
        _ => 28_000. * age * cent * cap * culture_u * urbanize * site_pull * jitter,
    };
    let rural_term = hinterland_draw * site_pull;
    let blended = if rural_term > 0. {
        0.55 * base + 0.45 * rural_term.min(base * 2.5)
    } else {
        base
    };
    blended.clamp(2_500., 240_000.)
}

fn apply_concentration_tilt(
    raw_central: &[(usize, f64)],
    drawn: &super::occupation::HinterlandDraw,
    concentration: f64,
    centers: &mut [Settlement],
) {
    if raw_central.is_empty() {
        return;
    }
    let mean: f64 = raw_central.iter().map(|(_, v)| *v).sum::<f64>() / raw_central.len() as f64;
    let exp = (concentration - 0.5) * 1.25;
    for &(k, raw) in raw_central {
        let rel = (raw / mean.max(1.)).clamp(0.25, 4.5);
        let pop = round50((raw * rel.powf(exp)).clamp(2_000., 280_000.));
        apply_living_metrics(
            &mut centers[k],
            pop,
            drawn.hinterland_folk[k],
            drawn.area_km2[k],
            true,
        );
    }
}

fn size_regional_lesser(
    order: Order,
    offer_weight: f64,
    hinterland_draw: f64,
    urbanism: f64,
    controls: &SettlementControls,
    jitter: f64,
) -> u64 {
    let urbanize = 0.45 + 1.15 * controls.urbanization;
    let site_pull = 1.0 + 0.35 * controls.interaction * offer_weight;
    let (lo, hi, base) = match order {
        Order::MarketTown => (1_200., 4_400., 1_650.),
        Order::Village => (120., 1_150., 320.),
        _ => (4_500., 18_000., 5_500.),
    };
    let raw =
        (base * (0.65 + 1.4 * urbanism) * urbanize * site_pull + 0.25 * hinterland_draw) * jitter;
    round50(raw.clamp(lo, hi))
}

fn apply_living_metrics(
    s: &mut Settlement,
    pop: u64,
    hinterland: f64,
    area_km2: f64,
    update_order: bool,
) {
    s.census = Some(pop);
    if update_order && s.order != Order::Camp {
        s.order = order_for_pop(pop);
    }
    s.hinterland = hinterland.round() as u64;
    if area_km2 > 0. {
        s.reach_m = ((area_km2 * 1e6) / PI).sqrt().max(2_000.);
    } else if s.reach_m == 0. {
        s.reach_m = s.order.spacing_m() * 0.5;
    }
    s.development = ((pop as f64).max(10.).log10() / 6.2).clamp(0.05, 1.);
}

fn era_factor(era: Option<Era>) -> f64 {
    match era {
        Some(Era::Homelands) => 1.32,
        Some(Era::ContactAndEmpires) => 1.06,
        Some(Era::LivingRealms) => 0.88,
        Some(Era::Curiosities) => 0.72,
        None => 1.0,
    }
}

fn round50(v: f64) -> u64 {
    ((v / 50.).round() as u64 * 50).max(50)
}

/// Assign each living settlement's `satellite_of` via travel-graph cost (never straight-line
/// across wide oceans or impassable mountain barriers).
fn assign_travel_parents(
    graph: &TravelGraph,
    attached: &[Option<usize>],
    wrap: Option<f64>,
    centers: &mut [Settlement],
) {
    let n = centers.len();
    for k in 0..n {
        if centers[k].status == PlaceStatus::Ruined || centers[k].satellite_of.is_some() {
            continue;
        }
        let Some(na) = attached[k] else { continue };
        let own_order = centers[k].order;
        let mut best: Option<(Id, f64)> = None;
        for j in 0..n {
            if j == k || centers[j].status == PlaceStatus::Ruined {
                continue;
            }
            if centers[j].order <= own_order {
                continue;
            }
            let Some(nb) = attached[j] else { continue };
            let max_cost = centers[j].order.spacing_m() * SATELLITE_MAX_MULT;
            let planar = dist_m(centers[k].center, centers[j].center, wrap);
            let cost = if na == nb {
                if planar <= max_cost {
                    planar
                } else {
                    f64::INFINITY
                }
            } else {
                let gcost = graph.cost_between(na, nb, max_cost, false);
                if gcost.is_finite() {
                    gcost + 0.15 * planar
                } else {
                    f64::INFINITY
                }
            };
            if cost.is_finite() && best.is_none_or(|b| cost < b.1) {
                best = Some((centers[j].id, cost));
            }
        }
        centers[k].satellite_of = best.map(|(id, _)| id);
    }
}

/// Populate each settlement's `community` directly from [`CultureLookup::demographics_at`]
/// and chronicle [`PlacePresence`] layers. Never injects straight-line foreign minorities,
/// preserves isolationist `>= 90%` heartlands, and retains `CommonTongue` shares.
pub(crate) fn populate_communities(
    inputs: &SettlementInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    centers: &mut [Settlement],
    metas: &[PlaceMeta],
) -> Result<(), String> {
    let people_to_folk: BTreeMap<Id, Id> = inputs
        .cultures
        .folk
        .iter()
        .filter_map(|f| f.cause_id.map(|cid| (cid, f.id)))
        .collect();

    for (k, s) in centers.iter_mut().enumerate() {
        s.community =
            community_for_center(inputs, cultures_ix, &people_to_folk, s.center, &metas[k])?;
    }
    Ok(())
}

fn community_for_center(
    inputs: &SettlementInputs<'_>,
    cultures_ix: &CultureLookup<'_>,
    people_to_folk: &BTreeMap<Id, Id>,
    center: Point,
    meta: &PlaceMeta,
) -> Result<Community, String> {
    let Some(demo) = cultures_ix.demographics_at(center)? else {
        return Ok(fallback_community(inputs, people_to_folk, &meta.presence));
    };
    let isolated = demo
        .in_heartland
        .is_some_and(|f| f.openness <= ISOLATIONIST_OPENNESS);
    let mut folk_w: BTreeMap<Id, f64> = BTreeMap::new();
    for &(folk, share) in &demo.cultures {
        *folk_w.entry(folk.id).or_default() += share;
    }
    if !isolated && !meta.presence.is_empty() {
        blend_chronicle_presence(inputs, people_to_folk, &meta.presence, &mut folk_w);
    }
    let peoples = normalize_shares(folk_w, 5);
    let faiths = normalize_shares(demo.faiths.iter().map(|&(f, sh)| (f.id, sh)).collect(), 4);
    let tongues = collect_tongues(inputs, &demo.languages, &peoples);
    Ok(Community {
        peoples,
        faiths,
        tongues,
    })
}

fn collect_tongues(
    inputs: &SettlementInputs<'_>,
    languages: &[crate::civilization::peoples::SpokenLanguage<'_>],
    peoples: &[(Id, f64)],
) -> Vec<(Id, f64)> {
    let mut tongue_w: BTreeMap<Id, f64> = BTreeMap::new();
    for sl in languages {
        if let Some(ct) = sl.common_tongue {
            *tongue_w.entry(ct.id).or_default() += sl.share;
        } else if let Some(fam) = sl.family {
            *tongue_w.entry(fam.id).or_default() += sl.share;
        }
    }
    if tongue_w.is_empty() {
        for (fid, share) in peoples {
            if let Some(f) = inputs.cultures.get_folk(*fid) {
                *tongue_w.entry(f.family).or_default() += *share;
            }
        }
    }
    normalize_shares(tongue_w, 4)
}

fn blend_chronicle_presence(
    inputs: &SettlementInputs<'_>,
    people_to_folk: &BTreeMap<Id, Id>,
    presence: &[PlacePresence],
    folk_w: &mut BTreeMap<Id, f64>,
) {
    let mut mapped: Vec<(Id, f64)> = vec![];
    for pr in presence {
        let fid = if inputs.cultures.get_folk(pr.people).is_some() {
            Some(pr.people)
        } else {
            people_to_folk.get(&pr.people).copied()
        };
        if let Some(fid) = fid {
            mapped.push((fid, pr.share));
        }
    }
    let msum: f64 = mapped.iter().map(|(_, s)| *s).sum();
    if msum <= 0. {
        return;
    }
    for v in folk_w.values_mut() {
        *v *= 0.72;
    }
    for (fid, share) in mapped {
        *folk_w.entry(fid).or_default() += 0.28 * (share / msum);
    }
}

fn fallback_community(
    inputs: &SettlementInputs<'_>,
    people_to_folk: &BTreeMap<Id, Id>,
    presence: &[PlacePresence],
) -> Community {
    let mut folk_w: BTreeMap<Id, f64> = BTreeMap::new();
    for pr in presence {
        let fid = if inputs.cultures.get_folk(pr.people).is_some() {
            Some(pr.people)
        } else {
            people_to_folk.get(&pr.people).copied()
        };
        if let Some(fid) = fid {
            *folk_w.entry(fid).or_default() += pr.share;
        }
    }
    let peoples = normalize_shares(folk_w, 4);
    let mut tongue_w: BTreeMap<Id, f64> = BTreeMap::new();
    for &(fid, share) in &peoples {
        if let Some(f) = inputs.cultures.get_folk(fid) {
            *tongue_w.entry(f.family).or_default() += share;
        }
    }
    Community {
        peoples,
        faiths: vec![],
        tongues: normalize_shares(tongue_w, 4),
    }
}

fn normalize_shares(weights: BTreeMap<Id, f64>, limit: usize) -> Vec<(Id, f64)> {
    let mut list: Vec<(Id, f64)> = weights.into_iter().filter(|(_, v)| *v > 0.).collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.truncate(limit);
    let sum: f64 = list.iter().map(|(_, v)| *v).sum();
    if sum <= 0. {
        return vec![];
    }
    list.iter_mut()
        .for_each(|(_, v)| *v = ((*v / sum) * 100.).round() / 100.);
    list.retain(|(_, v)| *v > 0.);
    list
}

/// Build organic built-ground envelopes via [`forming::halo`], scaled by Ortman-Lobo
/// `census^0.75`, culture `Building`/`Pattern`, `controls.compactness`, and terrain slope,
/// clipped to dry workable land. Ruined places receive a weathered historical footprint.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_footprints(
    inputs: &SettlementInputs<'_>,
    land_mask: &LandMask<'_>,
    cultures_ix: &CultureLookup<'_>,
    controls: &SettlementControls,
    seed: u64,
    draw: Chance,
    centers: &mut [Settlement],
    metas: &[PlaceMeta],
) -> Result<(), String> {
    for k in 0..centers.len() {
        if metas[k].has_requested_envelope || !matches!(centers[k].envelope, Geometry::Point { .. })
        {
            continue;
        }
        let s = &centers[k];
        let pop = footprint_population(s, &metas[k]);
        let ways = cultures_ix.at(s.center)?.map(|h| &h.people.ways);
        let build = match ways.map(|w| w.building) {
            Some(Building::Stone | Building::Earth) => 1.20,
            Some(Building::Hide) => 0.30,
            Some(Building::Living) => 0.60,
            _ => 0.90,
        };
        let pattern = match ways.map(|w| w.pattern) {
            Some(Pattern::Urban) => 1.15,
            Some(Pattern::Dispersed) => 0.65,
            Some(Pattern::Mobile) => 0.45,
            _ => 1.0,
        };
        let density_ha = (30.
            * (pop / 5_000.).powf(0.25)
            * build
            * pattern
            * (0.65 + 0.70 * controls.compactness))
            .clamp(5., 280.);
        let radius = (pop / density_ha * 1e4 / PI).sqrt().max(65.);
        centers[k].envelope = halo_footprint(
            inputs,
            land_mask,
            s.id,
            s.center,
            radius,
            controls.compactness,
            seed,
            draw,
        )?;
    }
    Ok(())
}

fn footprint_population(s: &Settlement, meta: &PlaceMeta) -> f64 {
    if s.status == PlaceStatus::Ruined {
        return match meta.primary_role {
            Some(PlaceRole::HomelandSeat | PlaceRole::Entrepot) => 16_000.,
            Some(
                PlaceRole::SuccessorSeat | PlaceRole::ColonialPort | PlaceRole::FrontierMarket,
            ) => 8_000.,
            _ => 2_200.,
        };
    }
    s.census.unwrap_or(400) as f64
}

#[allow(clippy::too_many_arguments)]
fn halo_footprint(
    inputs: &SettlementInputs<'_>,
    land_mask: &LandMask<'_>,
    id: Id,
    center: Point,
    radius: f64,
    compactness: f64,
    seed: u64,
    draw: Chance,
) -> Result<Geometry, String> {
    let local = draw.about(&id.to_bytes());
    let orient = local.unit([0., 4.]) * TAU;
    let base_h = (inputs.height)(center)?;
    let reach = |dir: Point| -> f64 {
        let angle = dir[1].atan2(dir[0]);
        let axis = 1. + (angle - orient).cos().powi(2) * (1. - compactness) * 0.45;
        let probe = [center[0] + dir[0] * radius, center[1] + dir[1] * radius];
        let grade = (inputs.height)(probe)
            .map(|h| ((h - base_h).abs() / radius).min(1.))
            .unwrap_or(0.);
        (radius * axis / (1. + 4. * grade)).max(30.)
    };
    let edge = FormEdge {
        seed: seed ^ u64::from_le_bytes(id.to_bytes()[..8].try_into().unwrap_or([0; 8])),
        purpose: "settlement footprint",
        pull_m: (radius * 0.14).clamp(15., 350.),
        scale_m: (radius * 0.60).clamp(60., 1_500.),
        mesh_m: (radius * 0.08).clamp(10., 200.),
        detail: None,
    };
    let fallback = || {
        let r = radius.min(200.) * 0.5;
        Geometry::Polygon {
            coordinates: vec![(0..=8)
                .map(|k| Position::XY(offset(center, TAU * (k % 8) as f64 / 8., r)))
                .collect()],
        }
    };
    let Some(raw) = forming::halo(inputs.kernel, center, &reach, &edge)? else {
        return Ok(fallback());
    };
    Ok(match land_mask.workable(inputs.kernel, &raw)? {
        Some(g) => LandMask::piece_at(inputs.kernel, g, center)?.unwrap_or_else(fallback),
        None => fallback(),
    })
}
