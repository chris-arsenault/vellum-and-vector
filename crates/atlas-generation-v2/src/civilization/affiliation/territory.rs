//! Off-lattice territorial and claim formation via [`crate::forming::form_by_seed`],
//! Veil-door enclave projection, past/predecessor claims, and Region refinement inheritance.
use super::seats::PolityPlan;
use super::*;
use crate::{
    civilization::catalogues::Living,
    civilization::catalogues::{ways::LivingFacts, PointGround},
    civilization::peoples::CultureLookup,
    civilization::settlements::dist_m,
    ecology::{Habitat, Relief},
    forming::{self, Extent as FormExtent, Ground as FormGround, Seed, Style, Swell},
};

const CORRIDOR_BAND_M: f64 = 34_000.;

/// Pre-indexed trade routes, historical corridors, and mountain passes along which
/// political authority projects faster than across roadless country.
struct CorridorIndex {
    segs: Vec<(Bounds, Point, Point)>,
    passes: Vec<Point>,
}

impl CorridorIndex {
    fn build(inputs: &RealmsInputs<'_>) -> Self {
        let mut segs = vec![];
        if let Some(chron) = inputs.chronicle {
            for corr in &chron.corridors {
                for w in corr.waypoints.windows(2) {
                    if (w[1][0] - w[0][0]).abs() <= 450_000. {
                        push_seg(&mut segs, w[0], w[1]);
                    }
                }
            }
        }
        let centers: BTreeMap<Id, Point> = inputs
            .settlements
            .centers
            .iter()
            .map(|s| (s.id, s.center))
            .collect();
        for ex in &inputs.economy.exchanges {
            if matches!(ex.mode, Mode::Land | Mode::River) {
                if let (Some(&a), Some(&b)) = (centers.get(&ex.from), centers.get(&ex.to)) {
                    if (b[0] - a[0]).abs() <= 450_000.
                        && (b[0] - a[0]).hypot(b[1] - a[1]) <= 800_000.
                    {
                        push_seg(&mut segs, a, b);
                    }
                }
            }
        }
        let passes = inputs.natural.links.iter().map(|l| l.pass).collect();
        Self { segs, passes }
    }

    fn boost_at(&self, p: Point) -> f64 {
        let mut min_d2 = CORRIDOR_BAND_M * CORRIDOR_BAND_M;
        for &(b, a, c) in &self.segs {
            if p[0] >= b.0 - CORRIDOR_BAND_M
                && p[0] <= b.2 + CORRIDOR_BAND_M
                && p[1] >= b.1 - CORRIDOR_BAND_M
                && p[1] <= b.3 + CORRIDOR_BAND_M
            {
                min_d2 = min_d2.min(seg_dist2(p, a, c));
            }
        }
        for &pass in &self.passes {
            let d2 = (p[0] - pass[0]).powi(2) + (p[1] - pass[1]).powi(2);
            min_d2 = min_d2.min(d2);
        }
        (1.0 - min_d2.sqrt() / CORRIDOR_BAND_M).clamp(0.0, 1.0)
    }
}

fn push_seg(segs: &mut Vec<(Bounds, Point, Point)>, a: Point, b: Point) {
    segs.push((
        Bounds(
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ),
        a,
        b,
    ));
}

fn seg_dist2(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0. {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    } else {
        0.
    };
    (p[0] - (a[0] + t * dx)).powi(2) + (p[1] - (a[1] + t * dy)).powi(2)
}

/// Shared immutable context for World territorial and claim formation.
struct TerritorialCtx<'a> {
    inputs: &'a RealmsInputs<'a>,
    ground: &'a GroundReader<'a>,
    cultures_ix: &'a CultureLookup<'a>,
    land_mask: std::rc::Rc<dyn atlas_map::spatial::AreaMask>,
    corridors: CorridorIndex,
    detail: Option<crate::detail::DetailMap>,
    mesh_m: f64,
}

/// One territorial seed launched into `forming::form_by_seed`. Multiple seeds (e.g. peer
/// council towns of a `Confederacy`, or a `Veil` door enclave) share one `polity_idx`.
struct SeedSpec {
    polity_idx: usize,
    seed: Seed,
}

/// Cached per-mesh-point reading shared across all polities in a single `forming` call.
#[derive(Clone, Copy)]
struct RealmSample {
    point: Point,
    ground: PointGround,
    land_use: Option<LandUse>,
    primary_faith: Option<Id>,
    corridor: f64,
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
    let land_mask = inputs.kernel.prepare_area(&land_union)?;
    let mesh_m = effective_mesh_m(inputs);
    let ctx = TerritorialCtx {
        inputs,
        ground,
        cultures_ix,
        land_mask,
        corridors: CorridorIndex::build(inputs),
        detail: inputs.terrain.map(crate::elevation::Terrain::detail),
        mesh_m,
    };
    let (pace, warp) = realm_swells(inputs, mesh_m);
    let (specs, enclave_causes) =
        build_seed_specs(inputs, ground, cultures_ix, &land_union, plans, controls);

    let form_ground = FormGround {
        area: &land_union,
        parts: &[],
    };
    let form_seeds: Vec<Seed> = specs.iter().map(|s| s.seed).collect();
    let style = Style {
        purpose: "realm territories",
        seed,
        mesh_m,
        detail: ctx.detail.as_ref(),
        sample: &|p| sample_point(&ctx, p),
        favour: &|s| base_favour(s),
        toll: &|a, b| realm_toll(ground, a, b),
        drag: Some(&|s, _| realm_drag(s)),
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
        if let (Some(pid), Some(poly)) = (place.cause, polygonal_only(place.geometry)) {
            parts_by_polity.entry(pid).or_default().push(poly);
        }
    }

    let territories = resolve_seat_territories(&ctx, plans, seed, &mut parts_by_polity)?;

    for ((k, plan), territory) in plans.iter().enumerate().zip(territories) {
        let facts = FormFacts::of(plan.form);

        let mut causes = plan.causes.clone();
        if let Some(extra) = enclave_causes.get(&k) {
            causes.extend(extra.iter().cloned());
        }

        let (claim, past_cause) = form_claim(&ctx, plans, &specs, k, &territory, (seed, controls))?;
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
    let land_mask = inputs.kernel.prepare_area(&land_union)?;
    let mut kept: Vec<Polity> = vec![];
    let mut kept_ids: BTreeSet<Id> = BTreeSet::new();
    let mut clipped_members: Vec<Polity> = vec![];

    for p in &parent.polities {
        let terr_clip = land_mask
            .intersection(&p.territory)?
            .and_then(polygonal_only);
        let claim_clip = land_mask.intersection(&p.claim)?.and_then(polygonal_only);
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
        let max_snap = ((km2 * 1e6 / std::f64::consts::PI).sqrt() * 0.65)
            .min(reach_m * 0.4)
            .clamp(18_000., 60_000.);
        let cap_seed = habitable_seed_point(
            inputs,
            ground,
            cultures_ix,
            land_union,
            plan.center,
            max_snap,
        );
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
                let p_snap = ((p_km2 * 1e6 / std::f64::consts::PI).sqrt() * 0.65)
                    .min(p_reach * 0.4)
                    .clamp(18_000., 60_000.);
                let peer_seed =
                    habitable_seed_point(inputs, ground, cultures_ix, land_union, peer_pt, p_snap);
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

fn form_claim(
    ctx: &TerritorialCtx<'_>,
    plans: &[PolityPlan],
    all_specs: &[SeedSpec],
    polity_idx: usize,
    territory: &Geometry,
    (seed, controls): (u64, &RealmControls),
) -> Result<(Geometry, Option<PolityCause>), String> {
    let plan = &plans[polity_idx];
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

    if controls.frontier > 0. && !own_seeds.is_empty() {
        form_widened_claim(
            ctx,
            plans,
            polity_idx,
            own_seeds,
            seed.wrapping_add((polity_idx as u64 + 1) * 97),
            &mut parts,
        )?;
    }

    let past_added = collect_past_claims(ctx.inputs, ctx.land_mask.as_ref(), plan, &mut parts)?;

    let claim = union_polygonal(ctx.inputs.kernel, &parts)?.unwrap_or_else(|| territory.clone());
    let past_cause = past_added.then(|| {
        polity_cause(
            "historical-claim",
            plan.predecessor,
            "Maintains historical claims over ancestral or predecessor lands",
        )
    });
    Ok((claim, past_cause))
}

fn form_widened_claim(
    ctx: &TerritorialCtx<'_>,
    plans: &[PolityPlan],
    polity_idx: usize,
    own_seeds: Vec<Seed>,
    claim_seed: u64,
    parts: &mut Vec<Geometry>,
) -> Result<(), String> {
    let Some(crop_box) = claim_crop_bounds(ctx.inputs.frame, &own_seeds) else {
        return Ok(());
    };
    let crop_rect = rectangle(crop_box);
    let Some(local_land) = ctx
        .land_mask
        .intersection(&crop_rect)?
        .and_then(polygonal_only)
    else {
        return Ok(());
    };
    let (pace, warp) = realm_swells(ctx.inputs, ctx.mesh_m);
    let fg = FormGround {
        area: &local_land,
        parts: &[],
    };
    let plan = &plans[polity_idx];
    let style = Style {
        purpose: "realm claims",
        seed: claim_seed,
        mesh_m: ctx.mesh_m,
        detail: ctx.detail.as_ref(),
        sample: &|p| sample_point(ctx, p),
        favour: &|s| base_favour(s),
        toll: &|a, b| realm_toll(ctx.ground, a, b),
        drag: Some(&|s, _| realm_drag(s)),
        seeds: own_seeds,
        scattered: None,
        extent: FormExtent::Budget,
        pace,
        warp,
    };
    for pl in forming::form_by_seed(ctx.inputs.kernel, &fg, &style, &|_, s| {
        claim_favour(plan, plans, polity_idx, s, ctx.inputs.wrap)
    })? {
        if let Some(poly) = polygonal_only(pl.geometry) {
            parts.push(poly);
        }
    }
    Ok(())
}

fn claim_crop_bounds(frame: Bounds, seeds: &[Seed]) -> Option<Bounds> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for s in seeds {
        let pad = (s.reach_m * 1.18).max(80_000.);
        min_x = min_x.min(s.at[0] - pad);
        min_y = min_y.min(s.at[1] - pad);
        max_x = max_x.max(s.at[0] + pad);
        max_y = max_y.max(s.at[1] + pad);
    }
    let b = Bounds(
        min_x.max(frame.0),
        min_y.max(frame.1),
        max_x.min(frame.2),
        max_y.min(frame.3),
    );
    (b.2 > b.0 && b.3 > b.1).then_some(b)
}

fn collect_past_claims(
    inputs: &RealmsInputs<'_>,
    land_mask: &dyn atlas_map::spatial::AreaMask,
    plan: &PolityPlan,
    parts: &mut Vec<Geometry>,
) -> Result<bool, String> {
    let mut past_added = false;
    for &ri in &plan.predecessor_regions {
        if let Some(reg) = inputs.natural.regions.get(ri as usize) {
            if let Some(g) = land_mask
                .intersection(&reg.geometry)?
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
        if let Some(g) = land_mask
            .intersection(&range.geometry)?
            .and_then(polygonal_only)
        {
            parts.push(g);
            past_added = true;
        }
    }
    Ok(past_added)
}

fn sample_point(ctx: &TerritorialCtx<'_>, p: Point) -> Result<RealmSample, String> {
    let g = ctx.ground.at(p)?.unwrap_or_default();
    let land_use = ctx.inputs.working_land.use_at(p);
    let primary_faith = ctx
        .cultures_ix
        .demographics_at(p)
        .ok()
        .flatten()
        .and_then(|d| d.faiths.first().map(|f| f.0.id));
    let corridor = ctx.corridors.boost_at(p);
    Ok(RealmSample {
        point: p,
        ground: g,
        land_use,
        primary_faith,
        corridor,
    })
}

fn base_favour(s: &RealmSample) -> f64 {
    if s.ground.hard_unpeopled || s.ground.relief == Relief::Ice || s.ground.in_lake {
        0.
    } else {
        1.
    }
}

fn seed_favour(plan: &PolityPlan, s: &RealmSample) -> f64 {
    if base_favour(s) <= 0. {
        return 0.;
    }
    let facts = FormFacts::of(plan.form);
    let terrain_mult = terrain_conductance(plan, s);
    let form_mult = match plan.form {
        Form::Khanate => return khanate_favour(s) * (1.0 + 0.30 * s.corridor),
        Form::TempleDomain => match (plan.faith, s.primary_faith) {
            (Some(a), Some(b)) if a == b => 1.30,
            (Some(_), Some(_)) => 0.60,
            _ => 0.95,
        },
        Form::CityState | Form::League => {
            if s.ground.shore > 0.08 || s.ground.river_access > 0.30 {
                facts.maritime_favour * 1.15
            } else {
                0.68
            }
        }
        Form::Kingdom | Form::Confederacy | Form::Chiefdom => 1.0,
    };
    (form_mult * terrain_mult).max(0.08)
}

fn terrain_conductance(plan: &PolityPlan, s: &RealmSample) -> f64 {
    let corridor_pull = 1.0 + 0.42 * s.ground.river_access + 0.36 * s.corridor;
    let settled = match s.land_use {
        Some(u) if u.cultivated() => 1.28,
        Some(_) => 1.12,
        None => 0.64,
    };
    let relief_mult = if plan.tolerates_alpine {
        match s.ground.relief {
            Relief::Mountain | Relief::Upland => 1.20,
            _ => 0.86,
        }
    } else {
        let slope_damp = 1.0 / (1.0 + 6.5 * s.ground.slope);
        let r = match s.ground.relief {
            Relief::Mountain => 0.28,
            Relief::Upland => 0.62,
            _ => 1.0,
        };
        r * slope_damp
    };
    let cover_mult = cover_resistance(s);
    corridor_pull * settled * relief_mult * cover_mult
}

fn cover_resistance(s: &RealmSample) -> f64 {
    if s.land_use.is_some() {
        return 1.0;
    }
    let mut mult = 1.0;
    if s.ground.woodland > 0.65 {
        mult *= 0.64;
    }
    if matches!(
        s.ground.habitat,
        Some(
            Habitat::Swamp
                | Habitat::Marsh
                | Habitat::Fen
                | Habitat::Bog
                | Habitat::FungalMire
                | Habitat::WendingFen
        )
    ) {
        mult *= 0.48;
    }
    if s.ground.moisture < 0.18 {
        mult *= 0.46;
    }
    mult
}

fn claim_favour(
    plan: &PolityPlan,
    plans: &[PolityPlan],
    polity_idx: usize,
    s: &RealmSample,
    wrap: Option<f64>,
) -> f64 {
    let base = seed_favour(plan, s);
    if base <= 0. {
        return 0.;
    }
    let mut damp = 1.0_f64;
    for (j, other) in plans.iter().enumerate() {
        if j != polity_idx {
            let d = dist_m(s.point, other.center, wrap);
            if d < 180_000. {
                let t = ((d - 60_000.) / 120_000.).clamp(0., 1.);
                damp = damp.min(0.22 + 0.78 * t);
            }
        }
    }
    base * damp
}

fn realm_drag(s: &RealmSample) -> f64 {
    1.0 + 7.5 * s.ground.slope
        + if s.ground.relief == Relief::Mountain {
            0.85
        } else {
            0.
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

fn realm_toll(ground: &GroundReader<'_>, a: &RealmSample, b: &RealmSample) -> f64 {
    if b.ground.hard_unpeopled || b.ground.relief == Relief::Ice || b.ground.in_lake {
        return f64::INFINITY;
    }
    let climb = (b.ground.height_m - a.ground.height_m).max(0.);
    let mut toll = climb * 42. + (a.ground.height_m - b.ground.height_m).abs() * 14.;
    if crosses_elevation_tier(a.ground.height_m, b.ground.height_m)
        || (a.ground.relief == Relief::Mountain) != (b.ground.relief == Relief::Mountain)
    {
        toll += REALM_CREST_TOLL_M;
    } else if (a.ground.relief == Relief::Upland) != (b.ground.relief == Relief::Upland) {
        toll += REALM_UPLAND_TOLL_M;
    }
    let river = ground.river_barrier(a.point, b.point);
    if river > 0. {
        toll += river * REALM_RIVER_TOLL_M;
    }
    if a.ground.region_id != 0
        && b.ground.region_id != 0
        && a.ground.region_id != b.ground.region_id
    {
        toll += REALM_REGION_TOLL_M;
    }
    if (a.ground.moisture < 0.18) != (b.ground.moisture < 0.18) {
        toll += REALM_ARID_TOLL_M;
    }
    toll
}

fn crosses_elevation_tier(ha: f64, hb: f64) -> bool {
    [850., 1_350., 1_950.]
        .into_iter()
        .any(|t| (ha >= t) != (hb >= t))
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
    let raw_base = inputs.terrain.map_or_else(
        || (span_m / 90.).clamp(10_000., 24_000.),
        crate::elevation::Terrain::reading_m,
    );
    match inputs.detail {
        Detail::World => {
            let floor = (span_m / 240.).min(REALM_WORLD_MESH_FLOOR_M);
            raw_base.max(floor)
        }
        _ => {
            let floor = (span_m / 180.).min(REALM_REGION_MESH_FLOOR_M);
            raw_base.max(floor)
        }
    }
}

fn realm_swells(inputs: &RealmsInputs<'_>, mesh_m: f64) -> (Swell, Swell) {
    let span_m = (inputs.frame.2 - inputs.frame.0)
        .abs()
        .max((inputs.frame.3 - inputs.frame.1).abs());
    let pace_scale = REALM_PACE_SCALE_M.min((span_m * 0.35).max(mesh_m * 4.));
    let warp_scale = REALM_WARP_SCALE_M.min((span_m * 0.25).max(mesh_m * 3.5));
    let warp_str = REALM_WARP_STRENGTH_M
        .max(mesh_m * 1.45)
        .min(warp_scale * 0.24);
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
    max_snap_m: f64,
) -> Point {
    let origin_landmass = inputs
        .continents
        .land
        .iter()
        .position(|m| geometry_contains(&m.geometry, origin));
    let same_landmass = |p: Point| -> bool {
        match origin_landmass {
            Some(idx) => geometry_contains(&inputs.continents.land[idx].geometry, p),
            None => true,
        }
    };
    let ok = |p: Point| -> bool {
        same_landmass(p)
            && geometry_contains(land_union, p)
            && ground
                .at(p)
                .ok()
                .flatten()
                .is_some_and(|g| !g.hard_unpeopled && g.relief != Relief::Ice && !g.in_lake)
    };
    let _ = cultures_ix;
    if ok(origin) {
        return origin;
    }
    for radius in [18_000., 26_000., 36_000., 60_000.] {
        if radius > max_snap_m {
            break;
        }
        for i in 0..16 {
            let ang = std::f64::consts::TAU * (i as f64) / 16.;
            let cand = [
                origin[0] + radius * ang.cos(),
                origin[1] + radius * ang.sin(),
            ];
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
    ctx: &TerritorialCtx<'_>,
    plan: &PolityPlan,
    seed: u64,
    fallback: &Geometry,
) -> Result<Geometry, String> {
    let radius = (FormFacts::of(plan.form).reach_m * plan.strength * 0.25).clamp(25_000., 90_000.);
    let edge = forming::Edge {
        seed: seed.wrapping_add(u64::from_le_bytes(
            plan.id.to_bytes()[..8].try_into().unwrap(),
        )),
        purpose: "realm fallback halo",
        pull_m: radius * 0.32,
        scale_m: radius * 0.85,
        mesh_m: (radius / 10.).min(ctx.mesh_m).max(2_000.),
        detail: ctx.detail.as_ref(),
    };
    let step_m = (ctx.mesh_m * 0.45).max(3_000.);
    let reach = |dir: Point| {
        ctx.ground
            .march_ray(plan.center, dir, radius, step_m, &|g, pt| {
                let sample = RealmSample {
                    point: pt,
                    ground: *g,
                    land_use: ctx.inputs.working_land.use_at(pt),
                    primary_faith: None,
                    corridor: ctx.corridors.boost_at(pt),
                };
                1.0 / seed_favour(plan, &sample).max(0.15)
            })
    };
    let Some(halo) = forming::halo(ctx.inputs.kernel, plan.center, &reach, &edge)? else {
        return Ok(fallback.clone());
    };
    let clipped = ctx.land_mask.intersection(&halo)?.and_then(polygonal_only);
    Ok(clipped.unwrap_or_else(|| fallback.clone()))
}

fn resolve_seat_territories(
    ctx: &TerritorialCtx<'_>,
    plans: &[PolityPlan],
    seed: u64,
    parts_by_polity: &mut BTreeMap<Id, Vec<Geometry>>,
) -> Result<Vec<Geometry>, String> {
    let by_id: BTreeMap<Id, &Settlement> = ctx
        .inputs
        .settlements
        .centers
        .iter()
        .map(|s| (s.id, s))
        .collect();
    let mut territories: Vec<Geometry> = Vec::with_capacity(plans.len());
    let mut needs_seat_anchor = vec![false; plans.len()];
    for (k, plan) in plans.iter().enumerate() {
        let fallback = by_id
            .get(&plan.capital)
            .map(|s| s.envelope.clone())
            .unwrap_or_else(|| point(plan.center));
        let formed = parts_by_polity
            .remove(&plan.id)
            .filter(|g| !g.is_empty())
            .map(|geoms| union_polygonal(ctx.inputs.kernel, &geoms))
            .transpose()?
            .flatten();
        let (terr, anchored) = ensure_capital_reach(ctx, plan, seed, (&fallback, formed))?;
        needs_seat_anchor[k] = anchored;
        territories.push(terr);
    }
    carve_seat_enclaves(ctx.inputs.kernel, &needs_seat_anchor, &mut territories)?;
    Ok(territories)
}

fn ensure_capital_reach(
    ctx: &TerritorialCtx<'_>,
    plan: &PolityPlan,
    seed: u64,
    pair: (&Geometry, Option<Geometry>),
) -> Result<(Geometry, bool), String> {
    let (fallback, formed) = pair;
    let cap_pt = point(plan.center);
    if let Some(t) = formed {
        if ctx.inputs.kernel.distance(&t, &cap_pt)? <= HOLD_SNAP_M {
            return Ok((t, false));
        }
        if FormFacts::of(plan.form).multi_seat {
            let local = form_local_fallback(ctx, plan, seed, fallback)?;
            let joined = union_polygonal(ctx.inputs.kernel, &[t, local.clone()])?.unwrap_or(local);
            return Ok((joined, true));
        }
    }
    let local = form_local_fallback(ctx, plan, seed, fallback)?;
    Ok((local, true))
}

fn carve_seat_enclaves(
    kernel: &dyn SpatialKernel,
    needs_seat_anchor: &[bool],
    territories: &mut [Geometry],
) -> Result<(), String> {
    for (k, &anchored) in needs_seat_anchor.iter().enumerate() {
        if anchored {
            subtract_anchor_from_rivals(kernel, k, needs_seat_anchor, territories)?;
        }
    }
    Ok(())
}

fn subtract_anchor_from_rivals(
    kernel: &dyn SpatialKernel,
    k: usize,
    needs_seat_anchor: &[bool],
    territories: &mut [Geometry],
) -> Result<(), String> {
    let Some(a) = geometry_bounds(&territories[k]) else {
        return Ok(());
    };
    let anchor = territories[k].clone();
    for j in 0..territories.len() {
        if j == k || (needs_seat_anchor[j] && j < k) {
            continue;
        }
        let overlaps = geometry_bounds(&territories[j])
            .is_some_and(|b| !(a.2 < b.0 || b.2 < a.0 || a.3 < b.1 || b.3 < a.1));
        if overlaps {
            if let Some(trimmed) = kernel
                .overlay(&territories[j], &anchor, Overlay::Difference)?
                .and_then(polygonal_only)
            {
                territories[j] = trimmed;
            }
        }
    }
    Ok(())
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
