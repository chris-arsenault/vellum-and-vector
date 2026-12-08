//! Purely geometric local site hunt, final-position same-landmass joining, and decoupled
//! size/order derivation for chronicle places. Zero grid sampling.
use super::*;

struct CandidateSpot {
    at: Point,
    qualities: Vec<SiteQuality>,
}

struct EvaluatedSpot {
    clean: bool,
    score: f64,
    qualities: Vec<SiteQuality>,
}

struct PreparedArea<'a> {
    bounds: Bounds,
    mask: std::rc::Rc<dyn atlas_map::spatial::AreaMask>,
    geom: &'a Geometry,
}

struct SitingEnv<'a> {
    inputs: &'a ChronicleInputs<'a>,
    chance: &'a Chance,
    land: Vec<PreparedArea<'a>>,
    lakes: Vec<PreparedArea<'a>>,
    floodplains: Vec<PreparedArea<'a>>,
    dangerous: Vec<PreparedArea<'a>>,
}

fn prepare_areas<'a>(
    k: &dyn SpatialKernel,
    geoms: impl Iterator<Item = &'a Geometry>,
) -> Result<Vec<PreparedArea<'a>>, String> {
    geoms
        .map(|geom| {
            Ok(PreparedArea {
                bounds: k.bounds(geom)?,
                mask: k.prepare_area(geom)?,
                geom,
            })
        })
        .collect()
}

/// Hunt exact ground sites for every activated place using published `atlas-map` feature
/// boundaries, then merge any same-landmass places whose final sited positions fall
/// within [`WALK_DAY_M`].
pub(crate) fn site_places(
    inputs: &ChronicleInputs<'_>,
    chance: &Chance,
    chronicle: &mut WorldChronicle,
) -> Result<(), String> {
    let locus_map: BTreeMap<Id, usize> = chronicle
        .loci
        .iter()
        .enumerate()
        .map(|(i, l)| (l.id, i))
        .collect();
    let land = prepare_areas(
        inputs.kernel,
        inputs.continents.land.iter().map(|m| &m.geometry),
    )?;
    let lakes = prepare_areas(
        inputs.kernel,
        inputs.water.lakes.iter().map(|l| &l.geometry),
    )?;
    let floodplains = prepare_areas(
        inputs.kernel,
        inputs
            .natural
            .bodies
            .iter()
            .filter(|b| b.kind == BodyKind::RiverPlain)
            .map(|b| &b.geometry),
    )?;
    let dangerous = prepare_areas(
        inputs.kernel,
        inputs.wildlife.dangerous.iter().map(|d| &d.geometry),
    )?;
    let env = SitingEnv {
        inputs,
        chance,
        land,
        lakes,
        floodplains,
        dangerous,
    };
    for (pi, place) in chronicle.places.iter_mut().enumerate() {
        let locus = locus_map
            .get(&place.locus_id)
            .map(|&li| &chronicle.loci[li]);
        site_one_place(&env, pi, place, locus)?;
    }
    join_sited_places(&locus_map, inputs.wrap, chronicle);
    Ok(())
}

fn site_one_place(
    env: &SitingEnv<'_>,
    pi: usize,
    place: &mut ActivatedPlace,
    locus: Option<&CandidateLocus>,
) -> Result<(), String> {
    if place.pinned {
        if !place.site_qualities.contains(&SiteQuality::AuthoredAnchor) {
            place.site_qualities.push(SiteQuality::AuthoredAnchor);
        }
        return Ok(());
    }
    let drift = role_drift_m(place.primary_role, locus);
    let max_slope = slope_bound(place.primary_role, locus);
    let spots = collect_candidate_spots(env, place, drift)?;
    let anchor_h = (env.inputs.height)(place.at)?;
    let in_flood = covered_by_any(&env.floodplains, place.at);

    let mut best_clean: Option<(Point, f64, Vec<SiteQuality>)> = None;
    let mut best_fallback: Option<(Point, f64, Vec<SiteQuality>)> = None;
    for (si, spot) in spots.into_iter().enumerate() {
        let Some(eval) = evaluate_spot(
            env,
            place,
            spot.at,
            spot.qualities,
            anchor_h,
            in_flood,
            drift,
            max_slope,
            pi,
            si,
        )?
        else {
            continue;
        };
        let slot = if eval.clean {
            &mut best_clean
        } else {
            &mut best_fallback
        };
        if slot.as_ref().is_none_or(|b| eval.score > b.1) {
            *slot = Some((spot.at, eval.score, eval.qualities));
        }
    }
    if let Some((chosen, _, mut quals)) = best_clean.or(best_fallback) {
        place.at = chosen;
        append_locus_qualities(env.inputs, locus, &mut quals);
        quals.sort();
        quals.dedup();
        place.site_qualities = quals;
    } else if !is_dry_ground(env, place.at) {
        if let Some(snapped) = snap_spot_to_land(env, place.at, WALK_DAY_M)? {
            place.at = snapped;
        }
    }
    Ok(())
}

fn is_dry_ground(env: &SitingEnv<'_>, p: Point) -> bool {
    (env.land.is_empty() || covered_by_any(&env.land, p)) && !covered_by_any(&env.lakes, p)
}

fn snap_spot_to_land(env: &SitingEnv<'_>, at: Point, max_m: f64) -> Result<Option<Point>, String> {
    let k = env.inputs.kernel;
    let pt = geom_point(at);
    let mut best: Option<(Point, f64)> = None;
    for area in &env.land {
        let d = k.distance(&pt, area.geom)?;
        if d > max_m {
            continue;
        }
        let [_, on_shore] = k.nearest_points(&pt, area.geom)?;
        let mut cand = xy(on_shore);
        let step = (cand[0] - at[0]).hypot(cand[1] - at[1]);
        if step > 1. {
            let nudged = [
                cand[0] + (cand[0] - at[0]) / step * 250.,
                cand[1] + (cand[1] - at[1]) / step * 250.,
            ];
            if is_dry_ground(env, nudged) && (env.inputs.height)(nudged)? >= 0. {
                cand = nudged;
            }
        }
        if is_dry_ground(env, cand)
            && (env.inputs.height)(cand)? >= 0.
            && best.is_none_or(|b| d < b.1)
        {
            best = Some((cand, d));
        }
    }
    Ok(best.map(|(p, _)| p))
}

fn collect_candidate_spots(
    env: &SitingEnv<'_>,
    place: &ActivatedPlace,
    drift: f64,
) -> Result<Vec<CandidateSpot>, String> {
    let mut spots = vec![CandidateSpot {
        at: place.at,
        qualities: vec![],
    }];
    if !is_dry_ground(env, place.at) {
        if let Some(snapped) = snap_spot_to_land(env, place.at, drift.max(WALK_DAY_M))? {
            spots.push(CandidateSpot {
                at: snapped,
                qualities: vec![SiteQuality::FirmBank],
            });
        }
    }
    let k = env.inputs.kernel;
    let anchor_pt = geom_point(place.at);
    for fp in &env.floodplains {
        if !in_bounds(place.at, fp.bounds) || !fp.mask.covers(&anchor_pt).unwrap_or(false) {
            continue;
        }
        if let Some(rim) = k.boundary(fp.geom)? {
            let [_, on_rim] = k.nearest_points(&anchor_pt, &rim)?;
            let rim_p = xy(on_rim);
            let d = dist_m(place.at, rim_p, env.inputs.wrap);
            if d > 1. && d <= drift {
                let (dx, dy) = ((rim_p[0] - place.at[0]) / d, (rim_p[1] - place.at[1]) / d);
                spots.push(CandidateSpot {
                    at: [rim_p[0] + dx * 500., rim_p[1] + dy * 500.],
                    qualities: vec![SiteQuality::OffFloodplain, SiteQuality::FirmBank],
                });
            }
        }
    }
    append_height_ring_spots(place, drift, &mut spots);
    Ok(spots)
}

fn append_height_ring_spots(place: &ActivatedPlace, drift: f64, spots: &mut Vec<CandidateSpot>) {
    let wants_height = matches!(
        place.primary_role,
        PlaceRole::ContestedKeep | PlaceRole::WatchFortress | PlaceRole::HomelandSeat
    );
    if wants_height && drift >= PASS_DRIFT_M {
        for &r in &[drift * 0.4, drift * 0.8] {
            for step in 0..8 {
                let a = (step as f64) * std::f64::consts::TAU / 8.;
                spots.push(CandidateSpot {
                    at: [place.at[0] + r * a.cos(), place.at[1] + r * a.sin()],
                    qualities: vec![],
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_spot(
    env: &SitingEnv<'_>,
    place: &ActivatedPlace,
    cand: Point,
    mut quals: Vec<SiteQuality>,
    anchor_h: f64,
    anchor_flood: bool,
    drift: f64,
    max_slope: f64,
    pi: usize,
    si: usize,
) -> Result<Option<EvaluatedSpot>, String> {
    let h = (env.inputs.height)(cand)?;
    if h < 0. || !is_dry_ground(env, cand) {
        return Ok(None);
    }
    let slope = local_slope(env.inputs.height, cand, 500.)?;
    let on_flood = covered_by_any(&env.floodplains, cand);
    let in_danger = covered_by_any(&env.dangerous, cand);

    if !on_flood && anchor_flood && !quals.contains(&SiteQuality::OffFloodplain) {
        quals.push(SiteQuality::OffFloodplain);
    }
    if on_flood {
        quals.push(SiteQuality::FloodplainMound);
    }
    if in_danger {
        quals.push(SiteQuality::DangerEdge);
    }
    if h > anchor_h + 40. {
        quals.push(SiteQuality::DefensibleHeight);
    }
    let mut score = role_spot_score(place, cand, h, anchor_h, drift, env.inputs.wrap);
    if on_flood {
        score -= 0.7;
    }
    if slope > max_slope {
        score -= 0.8;
    }
    let tie = env
        .chance
        .between([901. + pi as f64, si as f64], [0., SITE_TIE]);
    let clean = !in_danger && !on_flood && slope <= max_slope;
    Ok(Some(EvaluatedSpot {
        clean,
        score: score + tie,
        qualities: quals,
    }))
}

fn role_spot_score(
    place: &ActivatedPlace,
    cand: Point,
    h: f64,
    anchor_h: f64,
    drift: f64,
    wrap: Option<f64>,
) -> f64 {
    match place.primary_role {
        PlaceRole::ContestedKeep | PlaceRole::WatchFortress => {
            1.0 + ((h - anchor_h) / 150.).clamp(-0.5, 1.5)
        }
        PlaceRole::Entrepot | PlaceRole::ColonialPort | PlaceRole::DoorPort => {
            1.0 - (dist_m(place.at, cand, wrap) / drift.max(1.)) * 0.3
        }
        _ => 1.0 + ((h - anchor_h) / 300.).clamp(-0.2, 0.5),
    }
}

fn append_locus_qualities(
    inputs: &ChronicleInputs<'_>,
    locus: Option<&CandidateLocus>,
    quals: &mut Vec<SiteQuality>,
) {
    let Some(l) = locus else { return };
    for (tag, quality) in [
        (LocusKind::NaturalHarbour, SiteQuality::ShelteredBay),
        (LocusKind::Pass, SiteQuality::ColShoulder),
        (LocusKind::CraftConfluence, SiteQuality::CraftHeart),
        (LocusKind::VeilDoor, SiteQuality::VeilThreshold),
    ] {
        if l.tags.contains(&tag) {
            quals.push(quality);
        }
    }
    let mountain = l
        .region
        .and_then(|r| inputs.natural.regions.get(r as usize))
        .is_some_and(|r| r.character.relief == Relief::Mountain);
    if mountain && l.tags.contains(&LocusKind::MineralProvince) {
        quals.push(SiteQuality::MountainHold);
    }
}

fn in_bounds(p: Point, b: Bounds) -> bool {
    p[0] >= b.0 && p[0] <= b.2 && p[1] >= b.1 && p[1] <= b.3
}

fn covered_by_any(polys: &[PreparedArea<'_>], p: Point) -> bool {
    let mut pt: Option<Geometry> = None;
    for area in polys {
        if in_bounds(p, area.bounds) {
            let g = pt.get_or_insert_with(|| geom_point(p));
            if area.mask.covers(g).unwrap_or(false) {
                return true;
            }
        }
    }
    false
}

fn slope_bound(role: PlaceRole, locus: Option<&CandidateLocus>) -> f64 {
    let steep = matches!(
        role,
        PlaceRole::ContestedKeep | PlaceRole::WatchFortress | PlaceRole::RareMine
    ) || locus.is_some_and(|l| l.tags.contains(&LocusKind::Pass));
    if steep {
        MOUNTAIN_HOLD_SLOPE
    } else {
        SITE_SLOPE
    }
}

fn role_drift_m(role: PlaceRole, locus: Option<&CandidateLocus>) -> f64 {
    if locus.is_some_and(|l| l.tags.contains(&LocusKind::VeilDoor)) || role == PlaceRole::DoorPort {
        DOOR_DRIFT_M
    } else if locus.is_some_and(|l| l.tags.contains(&LocusKind::OasisSpring)) {
        SPRING_DRIFT_M
    } else if matches!(
        role,
        PlaceRole::ContestedKeep | PlaceRole::WatchFortress | PlaceRole::Retreat
    ) || locus.is_some_and(|l| l.tags.contains(&LocusKind::Pass))
    {
        PASS_DRIFT_M
    } else {
        CITY_DRIFT_M
    }
}

fn local_slope(
    height: &dyn Fn(Point) -> Result<f64, String>,
    p: Point,
    step: f64,
) -> Result<f64, String> {
    let e = height([p[0] + step, p[1]])?;
    let w = height([p[0] - step, p[1]])?;
    let n = height([p[0], p[1] + step])?;
    let s = height([p[0], p[1] - step])?;
    Ok(((e - w) / (2. * step)).hypot((n - s) / (2. * step)))
}

fn join_sited_places(
    locus_map: &BTreeMap<Id, usize>,
    wrap: Option<f64>,
    chronicle: &mut WorldChronicle,
) {
    let mut kept: Vec<ActivatedPlace> = Vec::with_capacity(chronicle.places.len());
    for place in chronicle.places.drain(..) {
        let lm = locus_map
            .get(&place.locus_id)
            .and_then(|&li| chronicle.loci[li].landmass);
        let partner = locus_map
            .get(&place.locus_id)
            .and_then(|&li| chronicle.loci[li].partner);
        let target = kept.iter().position(|existing| {
            let ex_lm = locus_map
                .get(&existing.locus_id)
                .and_then(|&li| chronicle.loci[li].landmass);
            ex_lm.is_some()
                && ex_lm == lm
                && partner != Some(existing.locus_id)
                && dist_m(existing.at, place.at, wrap) <= WALK_DAY_M
        });
        if let Some(idx) = target {
            merge_activated_place(&mut kept[idx], place);
        } else {
            kept.push(place);
        }
    }
    chronicle.places = kept;
}

fn merge_activated_place(host: &mut ActivatedPlace, place: ActivatedPlace) {
    extend_unique(&mut host.roles, place.roles);
    extend_unique(&mut host.peoples, place.peoples);
    merge_presence(&mut host.presence, place.presence);
    extend_unique(&mut host.rivals, place.rivals);
    if place.status == PlaceStatus::Contested && host.status == PlaceStatus::Living {
        host.status = PlaceStatus::Contested;
    }
    host.causes.extend(place.causes);
    host.events.extend(place.events);
    host.centrality += place.centrality;
}

fn extend_unique<T: PartialEq>(dst: &mut Vec<T>, src: Vec<T>) {
    for item in src {
        if !dst.contains(&item) {
            dst.push(item);
        }
    }
}

fn merge_presence(host: &mut Vec<PlacePresence>, incoming: Vec<PlacePresence>) {
    for pr in incoming {
        if let Some(existing) = host
            .iter_mut()
            .find(|e| e.people == pr.people && e.origin == pr.origin)
        {
            existing.share += pr.share;
        } else {
            host.push(pr);
        }
    }
    let psum: f64 = host.iter().map(|p| p.share).sum();
    if psum > 0. {
        for p in host.iter_mut() {
            p.share /= psum;
        }
    }
}

/// Derive a place's indicative [`Order`] and census purely from its historical role,
/// status, era founded, network centrality, and folk urbanism. Never filters visibility.
pub fn order_and_census(
    place: &ActivatedPlace,
    peoples: &[HistoricPeople],
    chance: &Chance,
) -> (Order, Option<u64>) {
    if let Some(req_pop) = place.requested_census {
        return (order_for_pop(req_pop), Some(req_pop));
    }
    if place.status == PlaceStatus::Ruined {
        return (Order::Village, None);
    }
    let urbanism = place
        .primary_people
        .and_then(|id| peoples.iter().find(|p| p.id == id))
        .map_or(0.55, |p| p.urbanism);
    let jitter = chance.between([place.at[0] * 1e-4, place.at[1] * 1e-4], [0.8, 1.25]);
    let age = match place.founded_era {
        Era::Homelands => 1.35,
        Era::ContactAndEmpires => 1.05,
        Era::LivingRealms => 0.85,
        Era::Curiosities => 0.70,
    };
    let cent = 1.0 + (f64::from(place.centrality) * 0.15).min(0.9);
    let cap = if place.realm.is_some()
        && matches!(
            place.primary_role,
            PlaceRole::HomelandSeat | PlaceRole::Entrepot | PlaceRole::Authored
        ) {
        1.35
    } else {
        1.0
    };
    let (order, raw_pop) = role_pop_band(place.primary_role, age, cent, urbanism, cap, jitter);
    (order, Some((raw_pop / 50.).round() as u64 * 50))
}

fn order_for_pop(pop: u64) -> Order {
    match pop {
        100_000.. => Order::Metropolis,
        20_000.. => Order::City,
        4_000.. => Order::Town,
        1_200.. => Order::MarketTown,
        _ => Order::Village,
    }
}

fn role_pop_band(
    role: PlaceRole,
    age: f64,
    cent: f64,
    urbanism: f64,
    cap: f64,
    jitter: f64,
) -> (Order, f64) {
    match role {
        PlaceRole::ContestedKeep | PlaceRole::WatchFortress => {
            let pop = (1_400. * cent * jitter).clamp(800., 3_500.);
            (
                if pop >= 2_200. {
                    Order::Town
                } else {
                    Order::Village
                },
                pop,
            )
        }
        PlaceRole::Retreat | PlaceRole::NotableVillage => {
            (Order::Village, (450. * jitter).clamp(200., 1_200.))
        }
        PlaceRole::SacredSeat => {
            let pop = (1_200. * age * jitter).clamp(400., 3_000.);
            (
                if pop >= 1_800. {
                    Order::MarketTown
                } else {
                    Order::Village
                },
                pop,
            )
        }
        PlaceRole::RareMine => (Order::Town, (2_800. * jitter).clamp(1_200., 6_000.)),
        PlaceRole::FrontierMarket | PlaceRole::DoorPort => {
            let pop = (18_000. * cent * (0.7 + urbanism) * jitter).clamp(8_000., 55_000.);
            (
                if pop >= 22_000. {
                    Order::City
                } else {
                    Order::Town
                },
                pop,
            )
        }
        PlaceRole::Entrepot | PlaceRole::ColonialPort => {
            let pop = (32_000. * cent * (0.7 + urbanism) * cap * jitter).clamp(15_000., 120_000.);
            (
                if pop >= 95_000. {
                    Order::Metropolis
                } else {
                    Order::City
                },
                pop,
            )
        }
        PlaceRole::HomelandSeat | PlaceRole::SuccessorSeat | PlaceRole::Authored => {
            let pop =
                (38_000. * age * cent * (0.6 + urbanism) * cap * jitter).clamp(18_000., 180_000.);
            (
                if pop >= 100_000. {
                    Order::Metropolis
                } else {
                    Order::City
                },
                pop,
            )
        }
    }
}
