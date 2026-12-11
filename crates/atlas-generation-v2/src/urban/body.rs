//! Organic built city body formed via [`crate::forming::form`].
//!
//! Replaces verbatim circular `Settlement.envelope` halos with travel-cost front growth
//! over dry buildable ground: urban ground stretches along incoming regional highways and
//! sheltered waterfronts, retreats from steep hills and water barriers, preserves
//! neighboring independent settlements, and leaves surrounding countryside open inside
//! the city map frame.
use super::*;
use crate::forming::{self, Extent as FormExtent, Ground as FormGround, Seed, Style, Swell};
use atlas_map::{
    regions::{parts as poly_parts, rectangle, without_holes},
    Bounds,
};

struct BodySample {
    height: f64,
    grade: f64,
    road_dist: f64,
    water_dist: f64,
    wetness: f64,
    woodland: f64,
    hazard: f64,
    soil_depth_m: f64,
}

/// Form the organic built city body for settlement `s` inside `input.selection`,
/// preserving its approximate built area budget while letting terrain, water, and
/// incoming highways shape non-circular lobes and gate suburbs.
pub(super) fn form_body(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    districts: &[&DistrictProgram],
    c: &LayoutControls,
    seed: u64,
) -> Result<Option<Geometry>, String> {
    let k = input.kernel;
    let Some(base_env) = input.body(s)? else {
        return Ok(None);
    };
    let base_area = k.area(&base_env)?;
    if base_area <= 0. {
        return Ok(None);
    }
    let radius = (base_area / std::f64::consts::PI).sqrt();
    let Some((dry_arena, water_union, roads)) = prepare_body_arena(input, s, &base_env, radius)?
    else {
        return Ok(Some(base_env));
    };

    // Divide the target built-area budget across connected dry banks holding districts.
    let seeds = bank_seeds(k, s, &base_env, &dry_arena, districts, (base_area, radius))?;
    if seeds.is_empty() {
        return Ok(Some(base_env));
    }

    let mesh_m = (radius / 18.).clamp(45., 140.);
    let step = (mesh_m * 0.5).max(12.);
    let sample = |p: Point| sample_body_point(input, &roads, water_union.as_ref(), step, p);
    let favour = score_body_favour;
    let toll = |a: &BodySample, b: &BodySample| -> f64 { (a.height - b.height).abs() * 3.0 };

    let local_seed = seed ^ u64::from_le_bytes(s.id.to_bytes()[..8].try_into().unwrap_or([0; 8]));
    let style = Style {
        purpose: "city organic body",
        seed: local_seed,
        mesh_m,
        detail: None,
        sample: &sample,
        favour: &favour,
        toll: &toll,
        drag: None,
        seeds,
        scattered: None,
        extent: FormExtent::Budget,
        pace: Swell {
            strength: BODY_PACE_STRENGTH,
            scale_m: (radius * 0.42).max(150.),
        },
        warp: Swell {
            strength: (radius * BODY_WARP_FRACTION).clamp(28., 220.),
            scale_m: (radius * 0.34).max(160.),
        },
    };
    let ground = FormGround {
        area: &dry_arena,
        parts: &[],
    };
    let mut pieces: Vec<Geometry> = forming::form(k, &ground, &style)?
        .into_iter()
        .map(|p| p.geometry)
        .collect();
    if pieces.is_empty() {
        return Ok(Some(base_env));
    }
    finalize_body(input, (s, c), &base_env, &dry_arena, &mut pieces)
}

type BodyArena = (Geometry, Option<Geometry>, Vec<Geometry>);

fn prepare_body_arena(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    base_env: &Geometry,
    radius: f64,
) -> Result<Option<BodyArena>, String> {
    let k = input.kernel;
    let eb = k.bounds(base_env)?;
    let pad = (radius * 0.95).max(300.);
    let window = rectangle(Bounds(eb.0 - pad, eb.1 - pad, eb.2 + pad, eb.3 + pad));
    let Some(arena) = area_only(
        k,
        k.overlay(input.selection, &window, Overlay::Intersection)?,
    )?
    else {
        return Ok(None);
    };
    let water_parts = input.selected_water(&arena)?;
    let water_union = union(
        k,
        &water_parts
            .iter()
            .map(|(_, g)| g.clone())
            .collect::<Vec<_>>(),
    )?;
    let Some(dry_arena) = subtract_exclusions(input, s, &arena, water_union.as_ref(), radius)?
    else {
        return Ok(None);
    };
    let mut roads = Vec::new();
    for w in input.ways.segments.iter().filter(|w| w.mode.overland()) {
        if let Some(trace) = k.clip_trace(&w.geometry, &arena)? {
            roads.push(trace);
        }
    }
    Ok(Some((dry_arena, water_union, roads)))
}

fn finalize_body(
    input: &UrbanInputs<'_>,
    (s, c): (&Settlement, &LayoutControls),
    base_env: &Geometry,
    dry_arena: &Geometry,
    pieces: &mut Vec<Geometry>,
) -> Result<Option<Geometry>, String> {
    let k = input.kernel;
    ensure_anchor_coverage(k, (s, c), dry_arena, pieces)?;
    let Some(merged) = area_only(k, union(k, pieces)?)? else {
        return Ok(Some(base_env.clone()));
    };
    let solid = without_holes(&merged, k)?;
    let body =
        area_only(k, k.overlay(&solid, dry_arena, Overlay::Intersection)?)?.unwrap_or(merged);
    Ok(
        area_only(k, k.overlay(&body, input.selection, Overlay::Intersection)?)?
            .or_else(|| Some(base_env.clone())),
    )
}

fn sample_body_point(
    input: &UrbanInputs<'_>,
    roads: &[Geometry],
    water_union: Option<&Geometry>,
    step: f64,
    p: Point,
) -> Result<BodySample, String> {
    let k = input.kernel;
    let height = (input.height)(p)?;
    let hx =
        ((input.height)([p[0] + step, p[1]])? - (input.height)([p[0] - step, p[1]])?) / (2. * step);
    let hy =
        ((input.height)([p[0], p[1] + step])? - (input.height)([p[0], p[1] - step])?) / (2. * step);
    let grade = hx.hypot(hy);
    let pt = point(p);
    let mut road_dist = f64::INFINITY;
    for r in roads {
        road_dist = road_dist.min(k.distance(&pt, r)?);
    }
    let water_dist = match water_union {
        Some(w) => k.distance(&pt, w)?,
        None => f64::INFINITY,
    };
    let g = (input.ground)(p)?;
    Ok(BodySample {
        height,
        grade,
        road_dist,
        water_dist,
        wetness: g.wetness,
        woodland: g.woodland,
        hazard: g.hazard,
        soil_depth_m: g.soil_depth_m,
    })
}

fn score_body_favour(b: &BodySample) -> f64 {
    // Never expand urban ground into open ocean/sea (`height <= 0`).
    if b.height <= 0.0 {
        return 0.0;
    }
    if b.grade >= BODY_STEEP_BAR_GRADE {
        return 0.03;
    }
    let slope = 1. / (1. + BODY_SLOPE_DRAG * b.grade * b.grade);
    // Wetlands/swamps, hazards, dense woodland, and exposed bedrock naturally resist sprawl.
    let wet_drag = 1. / (1. + 3.2 * b.wetness);
    let hazard_drag = 1. / (1. + 3.5 * b.hazard);
    let wood_drag = 1. - 0.25 * b.woodland.clamp(0., 1.);
    let rock_drag = if b.soil_depth_m < 0.25 { 0.72 } else { 1.0 };
    let road = if b.road_dist.is_finite() {
        1. + (BODY_ROAD_BOOST - 1.) * (-(b.road_dist / BODY_ROAD_CORRIDOR_M).powi(2)).exp()
    } else {
        1.
    };
    let water = if b.water_dist.is_finite() {
        1. + (BODY_WATER_BOOST - 1.)
            * (-(b.water_dist / (BODY_ROAD_CORRIDOR_M * 0.7)).powi(2)).exp()
    } else {
        1.
    };
    ((slope * wet_drag * hazard_drag * wood_drag * rock_drag * road * water)
        / (BODY_ROAD_BOOST * 1.1))
        .clamp(0.03, 1.0)
}

fn subtract_exclusions(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    arena: &Geometry,
    water_union: Option<&Geometry>,
    radius: f64,
) -> Result<Option<Geometry>, String> {
    let k = input.kernel;
    let mut blocked = Vec::new();
    if let Some(w) = water_union {
        blocked.push(w.clone());
    }
    if let Some(sea) = ocean_mask(input, arena, radius)? {
        blocked.push(sea);
    }
    let neighbor_pad = (radius * 0.08).clamp(40., 200.);
    for other in &input.settlements.centers {
        if other.id == s.id {
            continue;
        }
        if k.relation(arena, &other.envelope, Predicate::Intersects)? {
            if let Some(buf) = k.buffer(&other.envelope, neighbor_pad)? {
                blocked.push(buf);
            } else {
                blocked.push(other.envelope.clone());
            }
        }
    }
    match union(k, &blocked)? {
        Some(ex) => area_only(k, k.overlay(arena, &ex, Overlay::Difference)?),
        None => Ok(Some(arena.clone())),
    }
}

/// Build an exclusion mask for open ocean (`height <= 0.0`) inside `arena` so `forming::form`'s
/// edge warp cannot push coastal city outlines into the sea. Returns `None` on inland sites.
fn ocean_mask(
    input: &UrbanInputs<'_>,
    arena: &Geometry,
    radius: f64,
) -> Result<Option<Geometry>, String> {
    let k = input.kernel;
    let b = k.bounds(arena)?;
    let step = (radius / 18.).clamp(45., 140.);
    let cols = ((b.2 - b.0) / step).ceil().clamp(1., 64.) as usize;
    let rows = ((b.3 - b.1) / step).ceil().clamp(1., 64.) as usize;
    let dx = (b.2 - b.0) / cols as f64;
    let dy = (b.3 - b.1) / rows as f64;
    let mut wet_cells = Vec::new();
    for r in 0..rows {
        let y0 = b.1 + r as f64 * dy;
        let ym = y0 + 0.5 * dy;
        for c in 0..cols {
            let x0 = b.0 + c as f64 * dx;
            let xm = x0 + 0.5 * dx;
            if (input.height)([xm, ym])? <= 0.0 {
                wet_cells.push(rectangle(Bounds(x0, y0, x0 + dx, y0 + dy)));
            }
        }
    }
    if wet_cells.is_empty() {
        return Ok(None);
    }
    union(k, &wet_cells)
}

fn bank_seeds(
    k: &dyn SpatialKernel,
    s: &Settlement,
    base_env: &Geometry,
    dry_arena: &Geometry,
    districts: &[&DistrictProgram],
    (base_area, radius): (f64, f64),
) -> Result<Vec<Seed>, String> {
    // Travel cost divides step length by normalized favour (~1 / (BODY_ROAD_BOOST * 1.1) on flat
    // open ground), so scale reach into travel-cost units so Extent::Budget controls total area.
    let reach_m = radius * BODY_MAX_EXTENT_MULT * BODY_ROAD_BOOST * 2.0;
    let banks = poly_parts(dry_arena);
    let mut bank_entries: Vec<(Point, f64)> = Vec::new();
    let mut total_weight = 0.0;
    for bank in &banks {
        let env_share = k
            .overlay(bank, base_env, Overlay::Intersection)?
            .and_then(|g| k.area(&g).ok())
            .unwrap_or(0.0);
        let bank_districts: Vec<&&DistrictProgram> = districts
            .iter()
            .filter(|d| {
                k.relation(bank, &point(d.center), Predicate::Covers)
                    .unwrap_or(false)
            })
            .collect();
        let has_center = k.relation(bank, &point(s.center), Predicate::Covers)?;
        if !has_center && bank_districts.is_empty() && env_share < base_area * 0.05 {
            continue;
        }
        let anchor = if has_center {
            s.center
        } else if let Some(first) = bank_districts.first() {
            first.center
        } else {
            xy(k.interior_position(bank)?)
        };
        let weight = env_share.max(base_area * 0.05);
        total_weight += weight;
        bank_entries.push((anchor, weight));
    }
    if total_weight <= 0. {
        return Ok(vec![]);
    }
    Ok(bank_entries
        .into_iter()
        .map(|(at, w)| Seed {
            at,
            cause: Some(s.id),
            km2: (base_area * (w / total_weight)) / 1e6,
            reach_m,
        })
        .collect())
}

fn ensure_anchor_coverage(
    k: &dyn SpatialKernel,
    (s, c): (&Settlement, &LayoutControls),
    dry_arena: &Geometry,
    pieces: &mut Vec<Geometry>,
) -> Result<(), String> {
    let Some(current) = union(k, pieces)? else {
        return Ok(());
    };
    for pin in c.district_pins.iter().filter(|d| d.settlement == s.id) {
        if let Some(clipped) = area_only(
            k,
            k.overlay(&pin.geometry, dry_arena, Overlay::Intersection)?,
        )? {
            pieces.push(clipped);
        }
    }
    for w in c.works.iter().filter(|w| w.settlement == s.id) {
        let pad = match w.kind {
            WorkKind::Park | WorkKind::Reservation => 2.0,
            _ => w.width_m.max(12.),
        };
        cover_if_missing(k, &current, dry_arena, &w.geometry, pad, pieces)?;
    }
    Ok(())
}

fn cover_if_missing(
    k: &dyn SpatialKernel,
    current: &Geometry,
    dry_arena: &Geometry,
    target: &Geometry,
    pad: f64,
    pieces: &mut Vec<Geometry>,
) -> Result<(), String> {
    if k.relation(current, target, Predicate::Covers)? {
        return Ok(());
    }
    let Some(buf) = k.buffer(target, pad)? else {
        return Ok(());
    };
    if let Some(clipped) = area_only(k, k.overlay(&buf, dry_arena, Overlay::Intersection)?)? {
        pieces.push(clipped);
    }
    Ok(())
}
