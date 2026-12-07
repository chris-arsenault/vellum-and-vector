//! Off-lattice territorial and claim formation via [`crate::forming::form_by_seed`],
//! Veil-door enclave projection, past/predecessor claims, and Region refinement inheritance.
use super::seats::PolityPlan;
use super::*;
use crate::{
    civilization::catalogues::{ways::LivingFacts, PointGround},
    civilization::catalogues::Living,
    civilization::peoples::CultureLookup,
    civilization::settlements::dist_m,
    ecology::Relief,
    forming::{self, Extent as FormExtent, Ground as FormGround, Seed, Style, Swell},
};

/// One territorial seed launched into `forming::form_by_seed`. Multiple seeds (e.g. peer
/// council towns of a `Confederacy`, or a `Veil` door enclave) share one `polity_idx`.
struct SeedSpec {
    polity_idx: usize,
    seed: Seed,
}

/// Cached per-mesh-point reading shared across all polities in a single `forming` call.
#[derive(Clone, Copy)]
struct RealmSample {
    ground: PointGround,
    land_use: Option<LandUse>,
    primary_faith: Option<Id>,
}

/// Form World-scale territories and overlapping claims for all planned polities.
pub(super) fn form_world(
    inputs: &RealmsInputs<'_>,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    plans: &[PolityPlan],
    seed: u64,
    controls: &RealmControls,
) -> Result<Realms, String> {
    let mut out = Realms {
        polities: Vec::with_capacity(plans.len()),
        frame: Some(inputs.frame),
        wrap: inputs.wrap,
    };
    if plans.is_empty() {
        return Ok(out);
    }

    let land_union = dry_land_union(inputs)?;
    let mesh_m = effective_mesh_m(inputs);
    let (pace, warp) = realm_swells(inputs, mesh_m);
    let (specs, enclave_causes) = build_seed_specs(inputs, ground, cultures_ix, &land_union, plans, controls);

    let form_ground = FormGround {
        area: &land_union,
        parts: &[],
    };
    let form_seeds: Vec<Seed> = specs.iter().map(|s| s.seed).collect();
    let style = Style {
        purpose: "realm territories",
        seed,
        mesh_m,
        sample: &|p| sample_point(inputs, ground, cultures_ix, p),
        favour: &|s| base_favour(s),
        toll: &|a, b| realm_toll(a, b),
        drag: None,
        seeds: form_seeds,
        scattered: None,
        extent: FormExtent::Budget,
        pace,
        warp,
    };
    let places = forming::form_by_seed(inputs.kernel, &form_ground, &style, &|si, s| {
        seed_favour(&plans[specs[si].polity_idx], s)
    })?;

    // Group formed polygons by polity ID so multi-seat confederacies and door enclaves
    // unite into one polity territory.
    let mut parts_by_polity: BTreeMap<Id, Vec<Geometry>> = BTreeMap::new();
    for place in places {
        let Some(pid) = place.cause else { continue };
        if let Some(poly) = polygonal_only(place.geometry) {
            parts_by_polity.entry(pid).or_default().push(poly);
        }
    }

    let by_id: BTreeMap<Id, &Settlement> = inputs
        .settlements
        .centers
        .iter()
        .map(|s| (s.id, s))
        .collect();

    for (k, plan) in plans.iter().enumerate() {
        let facts = FormFacts::of(plan.form);
        let fallback = by_id
            .get(&plan.capital)
            .map(|s| s.envelope.clone())
            .unwrap_or_else(|| point(plan.center));
        let territory = match parts_by_polity.remove(&plan.id) {
            Some(geoms) if !geoms.is_empty() => union_polygonal(inputs.kernel, &geoms)?
                .unwrap_or_else(|| fallback.clone()),
            _ => form_local_fallback(inputs, &land_union, plan, seed, mesh_m, &fallback)?,
        };

        let mut causes = plan.causes.clone();
        if let Some(extra) = enclave_causes.get(&k) {
            causes.extend(extra.iter().cloned());
        }

        let (claim, past_cause) = form_claim(
            inputs,
            ground,
            cultures_ix,
            &land_union,
            plan,
            &specs,
            k,
            &territory,
            mesh_m,
            seed,
            controls,
        )?;
        if let Some(pc) = past_cause {
            causes.push(pc);
        }

        let bounds = geometry_bounds(&territory);
        let mut initial_seats: Vec<Id> = plan.peer_seats.iter().map(|&(id, _, _)| id).collect();
        for &cid in &plan.chronicle_seats {
            if cid != plan.capital && !initial_seats.contains(&cid) {
                initial_seats.push(cid);
            }
        }

        out.polities.push(Polity {
            id: plan.id,
            capital: plan.capital,
            center: plan.center,
            territory,
            claim,
            form: plan.form,
            people: plan.people,
            seats: initial_seats,
            controlled: vec![],
            contested: vec![],
            relations: vec![],
            causes,
            authority: Some(facts.authority.into()),
            levy: Some(facts.levy.into()),
            predecessor: plan.predecessor,
            hold_points: BTreeMap::new(),
            bounds,
        });
    }
    Ok(out)
}

/// Inherit parent World polities onto a refined Region map: clip `territory` and `claim`
/// to the Region's finer dry land, keep border-crossing polities even when their capital
/// sits outside the crop, and assign Region settlements (`controlled`, `contested`,
/// regional `seats`, `hold_points`).
pub(super) fn inherited(
    inputs: &RealmsInputs<'_>,
    controls: &RealmControls,
    parent: &Realms,
) -> Result<Realms, String> {
    let land_union = dry_land_union(inputs)?;
    let mut kept: Vec<Polity> = vec![];
    let mut kept_ids: BTreeSet<Id> = BTreeSet::new();
    let mut clipped_members: Vec<Polity> = vec![];

    for p in &parent.polities {
        let terr_clip = inputs
            .kernel
            .overlay(&p.territory, &land_union, Overlay::Intersection)?
            .and_then(polygonal_only);
        let claim_clip = inputs
            .kernel
            .overlay(&p.claim, &land_union, Overlay::Intersection)?
            .and_then(polygonal_only);
        let terr_area = terr_clip
            .as_ref()
            .map_or(0., |g| inputs.kernel.area(g).unwrap_or(0.));
        let claim_area = claim_clip
            .as_ref()
            .map_or(0., |g| inputs.kernel.area(g).unwrap_or(0.));
        if terr_area <= 0. && claim_area <= 0. {
            if p.relations.iter().any(|r| r.1 == Relation::Member) {
                clipped_members.push(p.clone());
            }
            continue;
        }
        let mut q = p.clone();
        q.territory = terr_clip.unwrap_or_else(|| point(q.center));
        q.claim = claim_clip.unwrap_or_else(|| q.territory.clone());
        q.bounds = geometry_bounds(&q.territory);
        q.controlled.clear();
        q.contested.clear();
        q.hold_points.clear();
        // Retain parent seats that exist inside the Region settlement list.
        let reg_ids: BTreeSet<Id> = inputs.settlements.centers.iter().map(|s| s.id).collect();
        q.seats.retain(|id| reg_ids.contains(id));
        kept_ids.insert(q.id);
        kept.push(q);
    }

    // Preserve league-member polities whose league head survived inside the Region crop.
    for mut m in clipped_members {
        let head_present = m
            .relations
            .iter()
            .any(|&(target, rel)| rel == Relation::Member && kept_ids.contains(&target));
        if head_present {
            m.bounds = geometry_bounds(&m.territory);
            m.controlled.clear();
            m.contested.clear();
            m.hold_points.clear();
            kept_ids.insert(m.id);
            kept.push(m);
        }
    }

    let mut out = Realms {
        polities: kept,
        frame: Some(inputs.frame),
        wrap: inputs.wrap,
    };

    // Assign every living Region settlement to its holding polity and contested claims.
    let claim_bounds: Vec<Option<Bounds>> = out
        .polities
        .iter()
        .map(|p| geometry_bounds(&p.claim))
        .collect();
    for s in inputs
        .settlements
        .centers
        .iter()
        .filter(|s| s.status != PlaceStatus::Ruined)
    {
        let forced = controls.allegiance.get(&s.id).copied();
        let holder_idx = match forced {
            Some(id) => Some(
                out.polities
                    .iter()
                    .position(|p| p.id == id || p.capital == id)
                    .ok_or("Required polity does not exist")?,
            ),
            None => find_region_holder(&out, s.center, inputs),
        };
        let Some(k) = holder_idx else { continue };
        let q = normalize_point(s.center, out.frame, out.wrap);
        let contested_by_other = out.polities.iter().enumerate().any(|(j, other)| {
            j != k && polity_contains(&other.claim, claim_bounds[j], q, out.wrap)
        }) || s.status == PlaceStatus::Contested;

        let p = &mut out.polities[k];
        p.controlled.push(s.id);
        p.hold_points.insert(s.id, s.center);
        if s.id != p.capital
            && (s.order >= Order::Town
                || (contested_by_other && s.functions.contains(&SettlementRole::Stronghold)))
            && !p.seats.contains(&s.id)
        {
            p.seats.push(s.id);
        }
        if contested_by_other && s.id != p.capital {
            p.contested.push(s.id);
        }
    }

    Ok(out)
}

fn find_region_holder(realms: &Realms, at: Point, inputs: &RealmsInputs<'_>) -> Option<usize> {
    let q = normalize_point(at, realms.frame, realms.wrap);
    if let Some(k) = realms
        .polities
        .iter()
        .position(|p| polity_contains(&p.territory, p.bounds, q, realms.wrap))
    {
        return Some(k);
    }
    // Fine Region coastlines/river banks can place a port slightly outside the coarser
    // parent World polygon; snap within `HOLD_SNAP_M` to the nearest polity territory.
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

fn build_seed_specs(
    inputs: &RealmsInputs<'_>,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    land_union: &Geometry,
    plans: &[PolityPlan],
    controls: &RealmControls,
) -> (Vec<SeedSpec>, BTreeMap<usize, Vec<PolityCause>>) {
    let cent = 0.50 + controls.centralization;
    let mut specs = Vec::new();
    let mut enclave_causes: BTreeMap<usize, Vec<PolityCause>> = BTreeMap::new();

    let tears: BTreeMap<Id, Point> = inputs
        .magic
        .crafts()
        .flat_map(|(_, c)| &c.tears)
        .map(|t| (t.id, t.point))
        .collect();
    let tear_list: Vec<(Id, Point, Id)> = inputs
        .magic
        .crafts()
        .flat_map(|(_, c)| &c.tears)
        .filter_map(|t| t.partner.map(|pid| (t.id, t.point, pid)))
        .collect();

    for (k, plan) in plans.iter().enumerate() {
        let facts = FormFacts::of(plan.form);
        let reach_m = facts.reach_m * plan.strength * cent;
        let km2 = facts.budget_km2 * plan.strength.powi(2) * cent.powi(2);
        let cap_seed = habitable_seed_point(inputs, ground, cultures_ix, land_union, plan.center);
        specs.push(SeedSpec {
            polity_idx: k,
            seed: Seed {
                at: cap_seed,
                cause: Some(plan.id),
                km2,
                reach_m,
            },
        });

        // Multi-seat Confederacy: launch peer council fronts simultaneously under the same ID.
        if facts.multi_seat {
            for &(_, peer_pt, peer_str) in &plan.peer_seats {
                let p_reach = facts.reach_m * peer_str * cent;
                let p_km2 = facts.budget_km2 * peer_str.powi(2) * cent.powi(2);
                let peer_seed =
                    habitable_seed_point(inputs, ground, cultures_ix, land_union, peer_pt);
                specs.push(SeedSpec {
                    polity_idx: k,
                    seed: Seed {
                        at: peer_seed,
                        cause: Some(plan.id),
                        km2: p_km2,
                        reach_m: p_reach,
                    },
                });
            }
        }

        // Veil-door enclave: a seat near a paired Veil door projects attenuated authority
        // through the threshold onto dry habitable ground unless another capital holds it.
        let mut seat_pts = vec![plan.center];
        seat_pts.extend(plan.peer_seats.iter().map(|&(_, pt, _)| pt));
        let mut added_partners: BTreeSet<Id> = BTreeSet::new();
        for &(tid, tpt, partner_id) in &tear_list {
            if added_partners.contains(&partner_id) {
                continue;
            }
            if !seat_pts
                .iter()
                .any(|&sp| dist_m(sp, tpt, inputs.wrap) <= DOOR_ENCLAVE_ACCESS_M)
            {
                continue;
            }
            let Some(&partner_pt) = tears.get(&partner_id) else {
                continue;
            };
            if !geometry_contains(land_union, partner_pt) {
                continue;
            }
            let rival_cap_there = plans.iter().enumerate().any(|(j, other)| {
                j != k && dist_m(other.center, partner_pt, inputs.wrap) <= DOOR_ENCLAVE_ACCESS_M
            });
            if rival_cap_there {
                continue;
            }
            added_partners.insert(partner_id);
            let e_reach = (reach_m * facts.enclave_ratio).max(35_000.);
            let e_km2 = (km2 * facts.enclave_ratio.powi(2)).max(4_000.);
            specs.push(SeedSpec {
                polity_idx: k,
                seed: Seed {
                    at: partner_pt,
                    cause: Some(plan.id),
                    km2: e_km2,
                    reach_m: e_reach,
                },
            });
            enclave_causes.entry(k).or_default().push(polity_cause(
                "veil-enclave",
                Some(tid),
                "Holds an enclave across a paired Veil door",
            ));
        }
    }
    (specs, enclave_causes)
}

#[allow(clippy::too_many_arguments)]
fn form_claim(
    inputs: &RealmsInputs<'_>,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    land_union: &Geometry,
    plan: &PolityPlan,
    all_specs: &[SeedSpec],
    polity_idx: usize,
    territory: &Geometry,
    mesh_m: f64,
    seed: u64,
    controls: &RealmControls,
) -> Result<(Geometry, Option<PolityCause>), String> {
    let widen = 1.0 + 1.15 * controls.frontier;
    let own_seeds: Vec<Seed> = all_specs
        .iter()
        .filter(|s| s.polity_idx == polity_idx)
        .map(|s| Seed {
            at: s.seed.at,
            cause: s.seed.cause,
            reach_m: s.seed.reach_m * widen,
            km2: s.seed.km2 * widen * widen,
        })
        .collect();

    let mut parts: Vec<Geometry> = vec![];
    if let Some(t) = polygonal_only(territory.clone()) {
        parts.push(t);
    }

    // Run `forming::form_by_seed` alone over a local crop around this polity's seeds so
    // claims overlap rivals naturally while staying O(local area).
    if controls.frontier > 0. && !own_seeds.is_empty() {
        form_widened_claim(
            inputs,
            ground,
            cultures_ix,
            land_union,
            plan,
            own_seeds,
            mesh_m,
            seed.wrapping_add((polity_idx as u64 + 1) * 97),
            &mut parts,
        )?;
    }

    // Add fallen-predecessor claims from `WorldChronicle` and overrun cultural substrates.
    let past_added = collect_past_claims(inputs, land_union, plan, &mut parts)?;

    let claim = union_polygonal(inputs.kernel, &parts)?.unwrap_or_else(|| territory.clone());
    let past_cause = past_added.then(|| {
        polity_cause(
            "historical-claim",
            plan.predecessor,
            "Maintains historical claims over ancestral or predecessor lands",
        )
    });
    Ok((claim, past_cause))
}

#[allow(clippy::too_many_arguments)]
fn form_widened_claim(
    inputs: &RealmsInputs<'_>,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    land_union: &Geometry,
    plan: &PolityPlan,
    own_seeds: Vec<Seed>,
    mesh_m: f64,
    claim_seed: u64,
    parts: &mut Vec<Geometry>,
) -> Result<(), String> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for s in &own_seeds {
        let pad = (s.reach_m * 1.15).max(80_000.);
        min_x = min_x.min(s.at[0] - pad);
        min_y = min_y.min(s.at[1] - pad);
        max_x = max_x.max(s.at[0] + pad);
        max_y = max_y.max(s.at[1] + pad);
    }
    let crop_box = Bounds(
        min_x.max(inputs.frame.0),
        min_y.max(inputs.frame.1),
        max_x.min(inputs.frame.2),
        max_y.min(inputs.frame.3),
    );
    if crop_box.2 <= crop_box.0 || crop_box.3 <= crop_box.1 {
        return Ok(());
    }
    let crop_rect = rectangle(crop_box);
    let Some(local_land) = inputs
        .kernel
        .overlay(land_union, &crop_rect, Overlay::Intersection)?
        .and_then(polygonal_only)
    else {
        return Ok(());
    };
    let (pace, warp) = realm_swells(inputs, mesh_m);
    let fg = FormGround {
        area: &local_land,
        parts: &[],
    };
    let style = Style {
        purpose: "realm claims",
        seed: claim_seed,
        mesh_m,
        sample: &|p| sample_point(inputs, ground, cultures_ix, p),
        favour: &|s| base_favour(s),
        toll: &|a, b| realm_toll(a, b),
        drag: None,
        seeds: own_seeds,
        scattered: None,
        extent: FormExtent::Budget,
        pace,
        warp,
    };
    for pl in forming::form_by_seed(inputs.kernel, &fg, &style, &|_, s| seed_favour(plan, s))? {
        if let Some(poly) = polygonal_only(pl.geometry) {
            parts.push(poly);
        }
    }
    Ok(())
}

fn collect_past_claims(
    inputs: &RealmsInputs<'_>,
    land_union: &Geometry,
    plan: &PolityPlan,
    parts: &mut Vec<Geometry>,
) -> Result<bool, String> {
    let mut past_added = false;
    for &ri in &plan.predecessor_regions {
        if let Some(reg) = inputs.natural.regions.get(ri as usize) {
            if let Some(g) = inputs
                .kernel
                .overlay(&reg.geometry, land_union, Overlay::Intersection)?
                .and_then(polygonal_only)
            {
                parts.push(g);
                past_added = true;
            }
        }
    }
    let Some(pid) = plan.people else {
        return Ok(past_added);
    };
    for range in inputs.cultures.ranges.iter().filter(|r| r.culture == pid) {
        let c = range.cause.to_ascii_lowercase();
        if !(c.contains("conquer") || c.contains("overrun") || c.contains("substrate")) {
            continue;
        }
        if let Some(g) = inputs
            .kernel
            .overlay(&range.geometry, land_union, Overlay::Intersection)?
            .and_then(polygonal_only)
        {
            parts.push(g);
            past_added = true;
        }
    }
    Ok(past_added)
}

fn sample_point(
    inputs: &RealmsInputs<'_>,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    p: Point,
) -> Result<RealmSample, String> {
    let g = ground.at(p)?.unwrap_or_default();
    let land_use = inputs.working_land.use_at(p);
    let primary_faith = cultures_ix
        .demographics_at(p)
        .ok()
        .flatten()
        .and_then(|d| d.faiths.first().map(|f| f.0.id));
    Ok(RealmSample {
        ground: g,
        land_use,
        primary_faith,
    })
}

fn base_favour(s: &RealmSample) -> f64 {
    if s.ground.hard_unpeopled || s.ground.relief == Relief::Ice {
        0.
    } else {
        1.
    }
}

fn seed_favour(plan: &PolityPlan, s: &RealmSample) -> f64 {
    if s.ground.hard_unpeopled || s.ground.relief == Relief::Ice {
        return 0.;
    }
    let facts = FormFacts::of(plan.form);
    match plan.form {
        Form::Khanate => khanate_favour(s),
        Form::TempleDomain => match (plan.faith, s.primary_faith) {
            (Some(a), Some(b)) if a == b => 1.25,
            (Some(_), Some(_)) => 0.65,
            _ => 0.95,
        },
        Form::CityState | Form::League => {
            if s.ground.shore > 0.10 || s.ground.river_access > 0.30 {
                facts.maritime_favour
            } else {
                0.78
            }
        }
        Form::Kingdom | Form::Confederacy | Form::Chiefdom => {
            if !plan.tolerates_alpine && s.ground.slope > 0.22 {
                0.70
            } else {
                1.0
            }
        }
    }
}

fn khanate_favour(s: &RealmSample) -> f64 {
    if matches!(
        s.land_use,
        Some(LandUse::Range | LandUse::Pasture | LandUse::Transhumance)
    ) {
        return 1.25;
    }
    if s.land_use.is_some_and(|u| u.cultivated()) {
        return 0.09;
    }
    let herding = LivingFacts::ALL[Living::Herding as usize].support(&s.ground);
    let cult = LivingFacts::ALL[Living::Cultivation as usize].support(&s.ground);
    if cult > herding * 1.35 {
        0.09
    } else if herding >= cult {
        1.20
    } else {
        0.55
    }
}

fn realm_toll(a: &RealmSample, b: &RealmSample) -> f64 {
    if b.ground.hard_unpeopled || b.ground.relief == Relief::Ice {
        return f64::INFINITY;
    }
    let mut toll = 0.;
    if (a.ground.height_m >= 1_200.) != (b.ground.height_m >= 1_200.)
        || (a.ground.relief == Relief::Mountain) != (b.ground.relief == Relief::Mountain)
    {
        toll += REALM_CREST_TOLL_M;
    }
    if (a.ground.moisture < 0.16) != (b.ground.moisture < 0.16) {
        toll += REALM_ARID_TOLL_M;
    }
    toll
}

fn dry_land_union(inputs: &RealmsInputs<'_>) -> Result<Geometry, String> {
    if inputs.continents.land.is_empty() {
        return Ok(inputs.outline.clone());
    }
    let land_geoms: Vec<Geometry> = inputs
        .continents
        .land
        .iter()
        .map(|l| l.geometry.clone())
        .collect();
    let merged = inputs
        .kernel
        .union_all(&land_geoms)?
        .and_then(polygonal_only);
    match merged {
        Some(land) => Ok(inputs
            .kernel
            .overlay(&land, inputs.outline, Overlay::Intersection)?
            .and_then(polygonal_only)
            .unwrap_or(land)),
        None => Ok(inputs.outline.clone()),
    }
}

fn effective_mesh_m(inputs: &RealmsInputs<'_>) -> f64 {
    let w = (inputs.frame.2 - inputs.frame.0).abs();
    let h = (inputs.frame.3 - inputs.frame.1).abs();
    let span_m = w.max(h).max(1_000.);
    match inputs.detail {
        Detail::World => {
            let floor = (span_m / 240.).min(REALM_WORLD_MESH_FLOOR_M);
            inputs.mesh_m.max(floor)
        }
        _ => {
            let floor = (span_m / 180.).min(REALM_REGION_MESH_FLOOR_M);
            inputs.mesh_m.max(floor)
        }
    }
}

fn realm_swells(inputs: &RealmsInputs<'_>, mesh_m: f64) -> (Swell, Swell) {
    let span_m = (inputs.frame.2 - inputs.frame.0)
        .abs()
        .max((inputs.frame.3 - inputs.frame.1).abs());
    let pace_scale = REALM_PACE_SCALE_M.min((span_m * 0.35).max(mesh_m * 4.));
    let warp_scale = REALM_WARP_SCALE_M.min((span_m * 0.25).max(mesh_m * 3.));
    let warp_str = REALM_WARP_STRENGTH_M.min(warp_scale * 0.20);
    (
        Swell {
            strength: REALM_PACE_STRENGTH,
            scale_m: pace_scale,
        },
        Swell {
            strength: warp_str,
            scale_m: warp_scale,
        },
    )
}

fn habitable_seed_point(
    inputs: &RealmsInputs<'_>,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    land_union: &Geometry,
    origin: Point,
) -> Point {
    let ok = |p: Point| -> bool {
        geometry_contains(land_union, p)
            && sample_point(inputs, ground, cultures_ix, p)
                .ok()
                .is_some_and(|s| base_favour(&s) > 0.)
    };
    if ok(origin) {
        return origin;
    }
    for radius in [18_000., 36_000., 60_000., 95_000.] {
        for i in 0..16 {
            let ang = std::f64::consts::TAU * (i as f64) / 16.;
            let cand = [origin[0] + radius * ang.cos(), origin[1] + radius * ang.sin()];
            if ok(cand) {
                return cand;
            }
        }
    }
    origin
}

/// If a living capital sits on a small coastal islet below the world mesh resolution,
/// form a bounded dry-land halo around it so it holds its island/nearby shore instead
/// of collapsing to a tiny town footprint.
fn form_local_fallback(
    inputs: &RealmsInputs<'_>,
    land_union: &Geometry,
    plan: &PolityPlan,
    seed: u64,
    mesh_m: f64,
    fallback: &Geometry,
) -> Result<Geometry, String> {
    let radius = (FormFacts::of(plan.form).reach_m * plan.strength * 0.25).clamp(25_000., 90_000.);
    let edge = forming::Edge {
        seed: seed.wrapping_add(u64::from_le_bytes(plan.id.to_bytes()[..8].try_into().unwrap())),
        purpose: "realm fallback halo",
        pull_m: radius * 0.28,
        scale_m: radius * 0.9,
        mesh_m: (radius / 10.).min(mesh_m).max(2_000.),
    };
    let Some(halo) = forming::halo(inputs.kernel, plan.center, &|_| radius, &edge)? else {
        return Ok(fallback.clone());
    };
    let clipped = inputs
        .kernel
        .overlay(&halo, land_union, Overlay::Intersection)?
        .and_then(polygonal_only);
    Ok(clipped.unwrap_or_else(|| fallback.clone()))
}

fn union_polygonal(
    kernel: &dyn SpatialKernel,
    geoms: &[Geometry],
) -> Result<Option<Geometry>, String> {
    if geoms.is_empty() {
        return Ok(None);
    }
    if geoms.len() == 1 {
        return Ok(polygonal_only(geoms[0].clone()));
    }
    Ok(kernel.union_all(geoms)?.and_then(polygonal_only))
}

pub(super) fn polygonal_only(g: Geometry) -> Option<Geometry> {
    match g {
        Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => Some(g),
        Geometry::GeometryCollection { geometries } => {
            let mut polys = vec![];
            for item in geometries {
                match item {
                    Geometry::Polygon { coordinates } => polys.push(coordinates),
                    Geometry::MultiPolygon { coordinates } => polys.extend(coordinates),
                    _ => {}
                }
            }
            match polys.len() {
                0 => None,
                1 => Some(Geometry::Polygon {
                    coordinates: polys.pop().unwrap(),
                }),
                _ => Some(Geometry::MultiPolygon { coordinates: polys }),
            }
        }
        _ => None,
    }
}
