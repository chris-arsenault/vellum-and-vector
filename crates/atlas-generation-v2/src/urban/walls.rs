//! Walked emergent multi-era city walls and gates.
//!
//! Replaces uniform inward-buffered rings with bounded look-ahead rim walking:
//! - No wall-type enum: closed circuits, open coastal/river arcs, nested inner walls,
//!   worn ruins, and unwalled cities emerge from terrain, water barriers, historical wear,
//!   `CityCharter.posture` (`fortification`, `citadel_focus`, `planned_order`), and
//!   `LayoutControls.enclosure`.
//! - Emits each continuous gate-split wall stretch as its own `WorkKind::Wall` so ADR 0026
//!   `SpatialSet<CitySpatial>` bounds stay tight when slicing a single district.
use super::*;
use crate::civilization::{chronicle::EventKind, SettlementRole};
use atlas_chance::chance::Noise;
use std::f64::consts::{PI, TAU};

/// Result of walking city fortifications: the sheltered interior polygon (if any) used by
/// `partition.rs` to weight walled urban density above unwalled gate suburbs/outskirts.
pub(super) struct EnclosureResult {
    pub sheltered: Option<Geometry>,
}

type WalkedEra = (Vec<Vec<Point>>, bool);
type ValidatedEra = (Geometry, Option<Geometry>);
type GateSpec = (Id, Point, f64, Id);

struct EraTrim<'a> {
    body: &'a Geometry,
    body_area: f64,
    enclosure: f64,
    wear: Option<(Noise, f64)>,
}

struct EnclosureContext<'a> {
    input: &'a UrbanInputs<'a>,
    s: &'a Settlement,
    body: &'a Geometry,
    body_area: f64,
    radius: f64,
    body_mask: &'a dyn atlas_map::spatial::AreaMask,
    water_union: Option<&'a Geometry>,
    reserves_union: Option<&'a Geometry>,
    center: Point,
    base_h: f64,
    step_m: f64,
    posture: OrderPosture,
    historic_conflict: bool,
    c: &'a LayoutControls,
    draw: Chance,
}

struct WalkEnv<'a> {
    input: &'a UrbanInputs<'a>,
    body_mask: &'a dyn atlas_map::spatial::AreaMask,
    water_union: Option<&'a Geometry>,
    reserves_union: Option<&'a Geometry>,
    center: Point,
    base_h: f64,
    target_r: f64,
    step_m: f64,
    planned: f64,
    rim_noise: Noise,
}

#[expect(
    clippy::too_many_arguments,
    reason = "Walked multi-era wall builder reads body, charter posture, water, layout controls, seeded chance, and existing works"
)]
pub(super) fn enclose(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    charter: Option<&CityCharter>,
    water: &[(Id, Geometry)],
    c: &LayoutControls,
    seed: u64,
    out: &mut Vec<CityWork>,
    start: usize,
) -> Result<EnclosureResult, String> {
    let k = input.kernel;
    let pinned_walls: Vec<(Id, Geometry)> = out[start..]
        .iter()
        .filter(|w| w.kind == WorkKind::Wall)
        .map(|w| (w.id, w.geometry.clone()))
        .collect();
    if !pinned_walls.is_empty() {
        install_gates(k, s, out, start, (pinned_walls, false, 15.))?;
        return Ok(EnclosureResult { sheltered: None });
    }
    if c.enclosure <= 0. {
        return Ok(EnclosureResult { sheltered: None });
    }

    let posture = charter.map(|ch| ch.posture).unwrap_or(OrderPosture {
        fortification: 0.65,
        planned_order: 0.50,
        standing_segregation: 0.55,
        wealth_spread: 0.50,
        use_mixing: 0.68,
        citadel_focus: 0.45,
    });
    let historic_conflict = s.chronicle.iter().any(|e| {
        matches!(
            e.kind,
            EventKind::Conquered { .. }
                | EventKind::Contested { .. }
                | EventKind::WatchEstablished { .. }
        )
    }) || s.role == SettlementRole::Stronghold;

    let draw = Chance::for_seed(seed, "city enclosure").about(&s.id.to_bytes());
    let has_pinned_gates = out[start..].iter().any(|w| w.kind == WorkKind::Gate);
    let open_trade_discount =
        if !historic_conflict && matches!(s.role, SettlementRole::Port | SettlementRole::Market) {
            0.14
        } else {
            0.0
        };
    // Continuous fortification propensity: peaceful freeholds/ports/markets regularly remain unwalled,
    // moderate polities split between unwalled/partial/single, and fortified seats build multi-era walls.
    let enclosure_scale = (c.enclosure / 0.72).clamp(0.0, 1.45);
    let wall_chance =
        ((0.06 + 0.70 * posture.fortification + if historic_conflict { 0.22 } else { 0.0 }
            - open_trade_discount)
            * enclosure_scale)
            .clamp(0.0, 0.96);
    if !has_pinned_gates && draw.unit([7., 3.]) >= wall_chance {
        return Ok(EnclosureResult { sheltered: None });
    }

    let body_area = k.area(body)?;
    if body_area <= 0. {
        return Ok(EnclosureResult { sheltered: None });
    }
    let radius = (body_area / PI).sqrt();
    let body_mask = k.prepare_area(body)?;
    let center = if body_mask.covers(&point(s.center))? {
        s.center
    } else {
        xy(k.interior_position(body)?)
    };
    let water_union = union(k, &water.iter().map(|(_, g)| g.clone()).collect::<Vec<_>>())?;
    let reserves_union = union(
        k,
        &out[start..]
            .iter()
            .filter(|w| matches!(w.kind, WorkKind::Park | WorkKind::Reservation))
            .map(|w| w.geometry.clone())
            .collect::<Vec<_>>(),
    )?;

    let base_h = (input.height)(center)?;
    let step_m = WALL_STEP_M.min(radius * 0.14).max(28.);
    let mut generated_walls: Vec<(Id, Geometry)> = Vec::new();
    let mut shelter_polys: Vec<Geometry> = Vec::new();

    let ctx = EnclosureContext {
        input,
        s,
        body,
        body_area,
        radius,
        body_mask: body_mask.as_ref(),
        water_union: water_union.as_ref(),
        reserves_union: reserves_union.as_ref(),
        center,
        base_h,
        step_m,
        posture,
        historic_conflict,
        c,
        draw,
    };
    if let Some((trace, shelter)) = build_outer_era(&ctx, &out[start..])? {
        generated_walls.push((child(s.id, "principal enclosure"), trace));
        if let Some(poly) = shelter {
            shelter_polys.push(poly);
        }
    }
    if let Some((trace, shelter)) = build_inner_era(&ctx)? {
        generated_walls.push((child(s.id, "inner enclosure"), trace));
        if let Some(poly) = shelter {
            shelter_polys.push(poly);
        }
    }

    if generated_walls.is_empty() {
        return Ok(EnclosureResult { sheltered: None });
    }
    let min_stretch_m = (radius * 0.08).clamp(55., 160.);
    install_gates(k, s, out, start, (generated_walls, true, min_stretch_m))?;
    let sheltered = union(k, &shelter_polys)?;
    Ok(EnclosureResult { sheltered })
}

fn build_outer_era(
    ctx: &EnclosureContext<'_>,
    existing_works: &[CityWork],
) -> Result<Option<ValidatedEra>, String> {
    let outer_scale =
        (0.48 + 0.22 * ctx.c.enclosure - 0.06 * ctx.posture.citadel_focus).clamp(0.38, 0.74);
    let outer_r = if ctx.c.circularity > 0. {
        ctx.radius * (outer_scale * (1.1 - 0.35 * ctx.c.circularity)).clamp(0.35, 0.88)
    } else {
        ctx.radius * outer_scale
    };
    let outer_env = WalkEnv {
        input: ctx.input,
        body_mask: ctx.body_mask,
        water_union: ctx.water_union,
        reserves_union: ctx.reserves_union,
        center: ctx.center,
        base_h: ctx.base_h,
        target_r: outer_r,
        step_m: ctx.step_m,
        planned: (ctx.posture.planned_order + ctx.c.circularity * 0.4).clamp(0., 1.),
        rim_noise: ctx
            .draw
            .about(b"outer wall rim")
            .noise((outer_r * 0.48).max(130.), 3),
    };
    let Some((mut paths, closed)) = walk_era(&outer_env, ctx.body, ctx.draw.nth(1))? else {
        return Ok(None);
    };
    align_pinned_gates(ctx.input.kernel, ctx.body, existing_works, &mut paths)?;
    let has_pinned_gates = existing_works.iter().any(|w| w.kind == WorkKind::Gate);
    let partial_chance = (0.56 - 0.52 * ctx.posture.fortification
        + if ctx.historic_conflict { -0.10 } else { 0.08 })
    .clamp(0.06, 0.55);
    let (eff_enclosure, outer_wear) =
        if !has_pinned_gates && ctx.c.enclosure < 0.85 && ctx.draw.unit([11., 5.]) < partial_chance
        {
            if ctx.draw.unit([13., 9.]) < 0.55 {
                // Coherent partial rampart arc defending one side while leaving peaceful outskirts open.
                let arc = (0.34 + 0.28 * ctx.draw.unit([15., 2.])).min(ctx.c.enclosure);
                (arc, None)
            } else {
                // Broadly breached/dismantled circuit leaving substantial standing stretches.
                let wear_noise = ctx
                    .draw
                    .about(b"outer wall breach")
                    .noise((outer_r * 0.90).max(240.), 2);
                (ctx.c.enclosure, Some((wear_noise, 0.38)))
            }
        } else {
            (ctx.c.enclosure, None)
        };
    let trim = EraTrim {
        body: ctx.body,
        body_area: ctx.body_area,
        enclosure: eff_enclosure,
        wear: outer_wear,
    };
    validate_and_trim_era(ctx.input.kernel, &paths, closed, &trim)
}

fn build_inner_era(ctx: &EnclosureContext<'_>) -> Result<Option<ValidatedEra>, String> {
    let inner_prob = (0.32 * ctx.posture.citadel_focus
        + 0.25 * f64::from(ctx.historic_conflict)
        + 0.18 * (ctx.posture.fortification - 0.45).max(0.)
        + if ctx.s.census.unwrap_or(0) >= 70_000 {
            0.24
        } else {
            0.
        })
    .clamp(0., 0.88);
    if ctx.radius < 600. || ctx.c.enclosure < 0.45 || ctx.draw.unit([2., 1.]) >= inner_prob {
        return Ok(None);
    }
    let inner_r = ctx.radius * (0.28 + 0.14 * (1. - ctx.posture.citadel_focus)).clamp(0.24, 0.44);
    let inner_env = WalkEnv {
        input: ctx.input,
        body_mask: ctx.body_mask,
        water_union: ctx.water_union,
        reserves_union: ctx.reserves_union,
        center: ctx.center,
        base_h: ctx.base_h,
        target_r: inner_r,
        step_m: (ctx.step_m * 0.8).max(24.),
        planned: ctx.posture.planned_order,
        rim_noise: ctx
            .draw
            .about(b"inner wall rim")
            .noise((inner_r * 0.45).max(110.), 3),
    };
    let Some((paths, closed)) = walk_era(&inner_env, ctx.body, ctx.draw.nth(2))? else {
        return Ok(None);
    };
    // Citadel-focused or fortified capitals can keep a complete intact inner circuit; others show broad historic wear.
    let keep_intact = ctx.posture.citadel_focus >= 0.48 && ctx.draw.unit([19., 4.]) < 0.55;
    let wear = if keep_intact {
        None
    } else {
        let wear_noise = ctx.draw.about(b"old wall wear").noise(
            (inner_r * 0.85).max(WALL_OLD_WEAR_SCALE_M * 0.75).max(140.),
            2,
        );
        let wear_threshold = (0.28 + 0.26 * (1. - ctx.posture.citadel_focus)).clamp(0.20, 0.54);
        Some((wear_noise, wear_threshold))
    };
    let trim = EraTrim {
        body: ctx.body,
        body_area: ctx.body_area,
        enclosure: 1.0,
        wear,
    };
    validate_and_trim_era(ctx.input.kernel, &paths, closed, &trim)
}

/// Walk one wall era around `env.center` using bounded 2-step look-ahead:
/// closes into a circuit when dry ground permits, or walks both directions from the start
/// to terminate cleanly against water/cliffs/body edges (open coastal or river arc).
fn walk_era(env: &WalkEnv<'_>, body: &Geometry, draw: Chance) -> Result<Option<WalkedEra>, String> {
    let Some((start_pt, start_angle)) = pick_start_point(env, draw)? else {
        return Ok(None);
    };
    let max_steps = ((TAU * env.target_r / env.step_m) * 1.45).clamp(24., 180.) as usize;

    let (fwd, closed) =
        walk_direction(env, start_pt, start_angle + PI * 0.5, 1.0, max_steps, true)?;
    if closed && fwd.len() >= 6 {
        return Ok(Some((vec![fwd], true)));
    }
    // Did not close (hit water, steep cliff, or edge): also walk backward from start_pt
    // to form a coherent anchor-to-anchor defensive arc.
    let (mut bwd, _) = walk_direction(
        env,
        start_pt,
        start_angle - PI * 0.5,
        -1.0,
        max_steps.saturating_sub(fwd.len()).max(16),
        false,
    )?;
    bwd.reverse();
    if bwd.len() > 1 {
        bwd.pop();
        bwd.extend(fwd);
    } else {
        bwd = fwd;
    }
    if bwd.len() < 4 {
        return Ok(None);
    }
    // Keep only points inside dry body.
    let kept = clip_walk_to_body(env.input.kernel, body, env.water_union, &bwd)?;
    if kept.is_empty() {
        return Ok(None);
    }
    Ok(Some((kept, false)))
}

fn pick_start_point(env: &WalkEnv<'_>, draw: Chance) -> Result<Option<(Point, f64)>, String> {
    let offset = draw.unit([0., 0.]) * TAU;
    let mut best: Option<(f64, Point, f64)> = None;
    for i in 0..24 {
        let a = offset + TAU * i as f64 / 24.;
        let r = env.target_r
            * (1.
                + 0.14
                    * (1. - env.planned)
                    * env.rim_noise.signed([a.cos() * 500., a.sin() * 500.]));
        let p = [env.center[0] + r * a.cos(), env.center[1] + r * a.sin()];
        if !point_buildable(env, p)? {
            continue;
        }
        let h = (env.input.height)(p)?;
        let score = h - env.base_h + 15. * draw.unit([i as f64, 4.]);
        if best.is_none_or(|(b, _, _)| score > b) {
            best = Some((score, p, a));
        }
    }
    Ok(best.map(|(_, p, a)| (p, a)))
}

fn walk_direction(
    env: &WalkEnv<'_>,
    start: Point,
    initial_heading: f64,
    ccw_sign: f64,
    max_steps: usize,
    allow_close: bool,
) -> Result<(Vec<Point>, bool), String> {
    let mut path = vec![start];
    let mut cur = start;
    let mut heading = initial_heading;
    let max_turn = if env.planned > 0.65 { 0.42 } else { 0.65 };

    for step_idx in 0..max_steps {
        if allow_close
            && step_idx >= 6
            && distance(cur, start) <= env.step_m * 1.45
            && segment_clear(env, cur, start)?
        {
            path.push(start);
            return Ok((path, true));
        }
        let Some((next, next_heading)) =
            choose_next_step(env, &path, cur, heading, (ccw_sign, max_turn))?
        else {
            break;
        };
        path.push(next);
        cur = next;
        heading = next_heading;
    }
    Ok((path, false))
}

fn choose_next_step(
    env: &WalkEnv<'_>,
    path: &[Point],
    cur: Point,
    heading: f64,
    (ccw_sign, max_turn): (f64, f64),
) -> Result<Option<(Point, f64)>, String> {
    const FAN: [f64; 9] = [-1.0, -0.65, -0.38, -0.18, 0.0, 0.18, 0.38, 0.65, 1.0];
    let cur_h = (env.input.height)(cur)?;
    let mut best: Option<(f64, Point, f64)> = None;
    for f in FAN {
        let cand_h = heading + f * max_turn;
        let q = [
            cur[0] + env.step_m * cand_h.cos(),
            cur[1] + env.step_m * cand_h.sin(),
        ];
        if !step_valid(env, cur, cur_h, q)? || backtracks_into(path, q, env.step_m) {
            continue;
        }
        let s1 = score_rim_point(env, q, cur_h, ccw_sign, cand_h)?;
        let look = best_lookahead(env, q, cand_h, ccw_sign, max_turn)?;
        // Smooth quadratic (L2) curvature cost avoids L1 deadzone straight-chord polygon corners.
        let turn_cost = f * f * (0.45 + 1.4 * env.planned);
        let total = s1 + look - turn_cost;
        if best.is_none_or(|(b, _, _)| total > b) {
            best = Some((total, q, cand_h));
        }
    }
    Ok(best.map(|(_, q, h)| (q, h)))
}

fn backtracks_into(path: &[Point], q: Point, step_m: f64) -> bool {
    path.len() >= 4
        && path[..path.len() - 3]
            .iter()
            .any(|&old| distance(old, q) < step_m * 0.72)
}

fn best_lookahead(
    env: &WalkEnv<'_>,
    q: Point,
    cand_h: f64,
    ccw_sign: f64,
    max_turn: f64,
) -> Result<f64, String> {
    let mut look = -1e6_f64;
    let q_h = (env.input.height)(q)?;
    for f2 in [-0.6, 0.0, 0.6] {
        let h2 = cand_h + f2 * max_turn;
        let q2 = [q[0] + env.step_m * h2.cos(), q[1] + env.step_m * h2.sin()];
        if step_valid(env, q, q_h, q2)? {
            look = look.max(score_rim_point(env, q2, q_h, ccw_sign, h2)?);
        }
    }
    Ok(if look > -1e5 { 0.45 * look } else { -12.0 })
}

fn score_rim_point(
    env: &WalkEnv<'_>,
    q: Point,
    prev_h: f64,
    ccw_sign: f64,
    heading: f64,
) -> Result<f64, String> {
    let dx = q[0] - env.center[0];
    let dy = q[1] - env.center[1];
    let r = dx.hypot(dy).max(1.);
    // Generous organic radial undulation so even flat-plain walls never read as uniform circles.
    let drift = 1. + 0.36 * (1. - 0.50 * env.planned) * env.rim_noise.signed(q);
    let desired_r = env.target_r * drift;
    let radial_err = ((r - desired_r) / env.target_r.max(1.)).abs();

    let tangent_angle = dy.atan2(dx) + ccw_sign * PI * 0.5;
    let align = (heading - tangent_angle).cos();

    let h = (env.input.height)(q)?;
    let grade = (h - prev_h).abs() / env.step_m.max(1.);
    let ridge_bonus = ((h - env.base_h) / 40.).clamp(-1.5, 2.0);
    // Gently pull inward when the walker approaches the outer dry-body edge so walls don't skid flat.
    let outward = [
        q[0] + dx / r * env.step_m * 1.1,
        q[1] + dy / r * env.step_m * 1.1,
    ];
    let edge_penalty = if env.body_mask.covers(&point(outward))? {
        0.0
    } else {
        2.8
    };
    Ok(6.0 * align - 14.0 * radial_err + 1.4 * ridge_bonus - 8.0 * grade - edge_penalty)
}

fn point_buildable(env: &WalkEnv<'_>, p: Point) -> Result<bool, String> {
    if (env.input.height)(p)? <= 0.0 {
        return Ok(false);
    }
    let g = (env.input.ground)(p)?;
    if g.wetness > 0.68 {
        return Ok(false);
    }
    let pt = point(p);
    if !env.body_mask.covers(&pt)? {
        return Ok(false);
    }
    if let Some(w) = env.water_union {
        if env.input.kernel.relation(w, &pt, Predicate::Covers)? {
            return Ok(false);
        }
    }
    if let Some(res) = env.reserves_union {
        if env.input.kernel.relation(res, &pt, Predicate::Covers)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn step_valid(env: &WalkEnv<'_>, from: Point, from_h: f64, to: Point) -> Result<bool, String> {
    if !point_buildable(env, to)? {
        return Ok(false);
    }
    let to_h = (env.input.height)(to)?;
    let grade = (to_h - from_h).abs() / distance(from, to).max(1.);
    if grade > WALL_STEEP_CLIFF_GRADE {
        return Ok(false);
    }
    segment_clear(env, from, to)
}

fn segment_clear(env: &WalkEnv<'_>, a: Point, b: Point) -> Result<bool, String> {
    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    if !point_buildable(env, mid)? {
        return Ok(false);
    }
    let seg = line(&[a, b]);
    if let Some(w) = env.water_union {
        if env.input.kernel.relation(w, &seg, Predicate::Intersects)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn clip_walk_to_body(
    k: &dyn SpatialKernel,
    body: &Geometry,
    water_union: Option<&Geometry>,
    pts: &[Point],
) -> Result<Vec<Vec<Point>>, String> {
    let trace = line(pts);
    let Some(clipped) = k.clip_trace(&trace, body)? else {
        return Ok(vec![]);
    };
    let dry = match water_union {
        Some(w) => match k.overlay(&clipped, w, Overlay::Difference)? {
            Some(g) => g,
            None => return Ok(vec![]),
        },
        None => clipped,
    };
    Ok(crate::spatial::trace_paths(&dry)
        .into_iter()
        .filter(|p| p.len() >= 2)
        .map(|p| p.into_iter().map(xy).collect())
        .collect())
}

fn align_pinned_gates(
    k: &dyn SpatialKernel,
    body: &Geometry,
    local_works: &[CityWork],
    paths: &mut [Vec<Point>],
) -> Result<(), String> {
    for gate in local_works.iter().filter(|w| w.kind == WorkKind::Gate) {
        let Geometry::Point { coordinates } = gate.geometry else {
            continue;
        };
        let gp = xy(coordinates);
        let mut nearest = None;
        for (pi, section) in paths.iter().enumerate() {
            for (si, seg) in section.windows(2).enumerate() {
                let d = k.distance(&line(&[seg[0], seg[1]]), &gate.geometry)?;
                if nearest.is_none_or(|(best, _, _)| d < best) {
                    nearest = Some((d, pi, si));
                }
            }
        }
        if let Some((d, pi, si)) = nearest {
            if d > 0.01 {
                let a = paths[pi][si];
                let b = paths[pi][si + 1];
                let shaped = line(&[a, gp, b]);
                if !k.relation(body, &shaped, Predicate::Covers)? {
                    return Err(
                        "A requested gate would carry the enclosure outside the inhabited body"
                            .into(),
                    );
                }
                paths[pi].insert(si + 1, gp);
            }
        }
    }
    Ok(())
}

fn validate_and_trim_era(
    k: &dyn SpatialKernel,
    paths: &[Vec<Point>],
    closed: bool,
    trim: &EraTrim<'_>,
) -> Result<Option<ValidatedEra>, String> {
    let Some(sheltered_poly) = validate_era_footprint(k, paths, closed, trim)? else {
        return Ok(None);
    };
    let mut kept_lines: Vec<Vec<Position>> = Vec::new();
    for path in paths {
        let take = if trim.enclosure >= 0.7 {
            path.len()
        } else {
            (path.len() as f64 * trim.enclosure / 0.7).ceil() as usize
        };
        let slice = &path[..take.min(path.len())];
        if slice.len() < 2 {
            continue;
        }
        if let Some((wear_noise, threshold)) = trim.wear {
            append_surviving_wear_runs(slice, wear_noise, threshold, &mut kept_lines);
        } else {
            kept_lines.push(slice.iter().copied().map(Position::XY).collect());
        }
    }
    if kept_lines.is_empty() {
        return Ok(None);
    }
    let trace = if kept_lines.len() == 1 {
        Geometry::LineString {
            coordinates: kept_lines.pop().unwrap(),
        }
    } else {
        Geometry::MultiLineString {
            coordinates: kept_lines,
        }
    };
    Ok(Some((trace, sheltered_poly)))
}

fn validate_era_footprint(
    k: &dyn SpatialKernel,
    paths: &[Vec<Point>],
    closed: bool,
    trim: &EraTrim<'_>,
) -> Result<Option<Option<Geometry>>, String> {
    if closed && !paths.is_empty() && paths[0].len() >= 4 {
        let mut ring: Vec<Position> = paths[0].iter().copied().map(Position::XY).collect();
        if ring.first() != ring.last() {
            ring.push(ring[0]);
        }
        let poly = Geometry::Polygon {
            coordinates: vec![ring],
        };
        if let Some(valid) = area_only(k, k.overlay(&poly, trim.body, Overlay::Intersection)?)? {
            if k.area(&valid)? < trim.body_area * WALL_MIN_SHELTER_SHARE {
                return Ok(None);
            }
            return Ok(Some(Some(valid)));
        }
        return Ok(Some(None));
    }
    let total_len: f64 = paths
        .iter()
        .flat_map(|p| p.windows(2))
        .map(|w| distance(w[0], w[1]))
        .sum();
    if total_len < (trim.body_area / PI).sqrt() * 0.45 {
        return Ok(None);
    }
    Ok(Some(None))
}

fn append_surviving_wear_runs(
    slice: &[Point],
    wear_noise: Noise,
    threshold: f64,
    kept_lines: &mut Vec<Vec<Position>>,
) {
    let mut run: Vec<Position> = Vec::new();
    for seg in slice.windows(2) {
        let mid = [(seg[0][0] + seg[1][0]) * 0.5, (seg[0][1] + seg[1][1]) * 0.5];
        if wear_noise.unit(mid) >= threshold {
            if run.is_empty() {
                run.push(Position::XY(seg[0]));
            }
            run.push(Position::XY(seg[1]));
        } else if run.len() >= 2 {
            kept_lines.push(std::mem::take(&mut run));
        } else {
            run.clear();
        }
    }
    if run.len() >= 2 {
        kept_lines.push(run);
    }
}

fn install_gates(
    k: &dyn SpatialKernel,
    s: &Settlement,
    out: &mut Vec<CityWork>,
    start: usize,
    (walls, generated, min_stretch_m): (Vec<(Id, Geometry)>, bool, f64),
) -> Result<(), String> {
    let roads: Vec<_> = out[start..]
        .iter()
        .filter(|w| w.kind == WorkKind::PrincipalWay)
        .map(|w| (w.id, w.geometry.clone(), w.width_m))
        .collect();

    for (era_id, wall) in walls {
        let (gaps, new_gates) = collect_wall_crossings(k, &out[start..], &roads, era_id, &wall)?;
        if generated {
            emit_split_stretches_and_gates(
                k,
                s,
                era_id,
                (wall, gaps, new_gates, min_stretch_m),
                out,
            )?;
        } else {
            for (gate_id, p, width, road_id) in new_gates {
                out.push(CityWork {
                    id: gate_id,
                    settlement: s.id,
                    kind: WorkKind::Gate,
                    geometry: point(p),
                    width_m: width,
                    related: vec![era_id, road_id],
                });
            }
        }
    }
    Ok(())
}

fn collect_wall_crossings(
    k: &dyn SpatialKernel,
    existing: &[CityWork],
    roads: &[(Id, Geometry, f64)],
    era_id: Id,
    wall: &Geometry,
) -> Result<(Vec<Geometry>, Vec<GateSpec>), String> {
    let mut gaps = Vec::new();
    let mut new_gates: Vec<GateSpec> = Vec::new();
    for (road_id, g, width) in roads {
        let Some(cross) = k.overlay(wall, g, Overlay::Intersection)? else {
            continue;
        };
        for (i, p) in intersection_points(&cross).into_iter().enumerate() {
            let geometry = point(p);
            let exists = existing.iter().any(|w| {
                w.kind == WorkKind::Gate
                    && k.distance(&w.geometry, &geometry)
                        .is_ok_and(|d| d < (*width).max(3.))
            }) || new_gates
                .iter()
                .any(|(_, gp, _, _)| distance(*gp, p) < (*width).max(3.));
            if !exists {
                new_gates.push((
                    child(era_id, &format!("gate {road_id} {i}")),
                    p,
                    *width,
                    *road_id,
                ));
            }
            if let Some(gap) = k.buffer(&geometry, width * 0.6 + 0.2)? {
                gaps.push(gap);
            }
        }
    }
    Ok((gaps, new_gates))
}

fn emit_split_stretches_and_gates(
    k: &dyn SpatialKernel,
    s: &Settlement,
    era_id: Id,
    (wall, gaps, new_gates, min_stretch_m): (Geometry, Vec<Geometry>, Vec<GateSpec>, f64),
    out: &mut Vec<CityWork>,
) -> Result<(), String> {
    let remaining = match union(k, &gaps)? {
        Some(g) => k.overlay(&wall, &g, Overlay::Difference)?,
        None => Some(wall),
    };
    let mut stretch_ids: Vec<(Id, Geometry)> = Vec::new();
    if let Some(rem) = remaining {
        // Emit each continuous wall stretch separately for tight ADR 0026 SpatialSet bounds.
        for (idx, coords) in crate::spatial::trace_paths(&rem).into_iter().enumerate() {
            if coords.len() < 2 {
                continue;
            }
            let geom = Geometry::LineString {
                coordinates: coords,
            };
            if k.length(&geom)? < min_stretch_m {
                continue;
            }
            let id = child(era_id, &format!("stretch {idx}"));
            stretch_ids.push((id, geom.clone()));
            out.push(CityWork {
                id,
                settlement: s.id,
                kind: WorkKind::Wall,
                geometry: geom,
                width_m: 3.,
                related: vec![],
            });
        }
    }
    for (gate_id, p, width, road_id) in new_gates {
        let Some(wall_id) = stretch_ids
            .iter()
            .filter_map(|(wid, wg)| k.distance(&point(p), wg).ok().map(|d| (d, *wid)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, wid)| wid)
        else {
            continue;
        };
        out.push(CityWork {
            id: gate_id,
            settlement: s.id,
            kind: WorkKind::Gate,
            geometry: point(p),
            width_m: width,
            related: vec![wall_id, road_id],
        });
    }
    Ok(())
}

fn intersection_points(g: &Geometry) -> Vec<Point> {
    match g {
        Geometry::Point { coordinates } => vec![xy(*coordinates)],
        Geometry::MultiPoint { coordinates } => coordinates.iter().map(|p| xy(*p)).collect(),
        Geometry::GeometryCollection { geometries } => {
            geometries.iter().flat_map(intersection_points).collect()
        }
        _ => vec![],
    }
}
