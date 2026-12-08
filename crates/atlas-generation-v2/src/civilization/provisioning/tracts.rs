//! Off-lattice formed working-land tracts (World regional belts & Region per-settlement
//! von Thünen rings), per-tract clearings, and unified `Provision` accounting.
use super::*;
use crate::chance::Noise;
use crate::civilization::catalogues::{craft_slot, smooth, Living};
use crate::civilization::catalogues::{ways::LivingFacts, GroundReader, PointGround};
use crate::civilization::chronicle::PlaceStatus;
use crate::civilization::peoples::{CultureLookup, Pattern, Ways};
use crate::civilization::settlements::{dist_m, Order, Settlement};
use crate::crafts::Craft;
use crate::ecology::{BodyKind, CoverChange, CoverKind, Relief};
use crate::forming::{self, Edge as FormEdge, Extent, Ground, Seed, Style, Swell};
use atlas_map::regions::parts as poly_parts;

/// Base World market reach (m) before `0.5 + 1.5 * controls.extent`.
const WORLD_MARKET_REACH_M: f64 = 120_000.;
/// Base Region market reach (m) per order before `0.5 + 1.5 * controls.extent`.
const REGION_TOWN_REACH_M: f64 = 38_000.;
const REGION_VILLAGE_REACH_M: f64 = 16_000.;
const MOBILE_RANGE_REACH_M: f64 = 175_000.;
/// Minimum single-polygon tract area (km²) at World vs Region scale.
const WORLD_MIN_TRACT_KM2: f64 = 120.;
const REGION_MIN_TRACT_KM2: f64 = 4.;
/// Minimum woodland fraction for `ManagedWood` niche or woodland clearing.
const MIN_WOODLAND_FOR_FORESTRY: f64 = 0.42;
const MIN_WOODLAND_FOR_CLEARING: f64 = 0.30;

/// Build formed working-land tracts and per-tract woodland clearings for the map's scale.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_tracts(
    inputs: &WorkingLandInputs<'_>,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    controls: &LandUseControls,
    parent: Option<&WorkingLand>,
    seed: u64,
    draw: Chance,
    out: &mut WorkingLand,
) -> Result<(), String> {
    if matches!(inputs.detail, Detail::City | Detail::Street) {
        return inherit_local_tracts(inputs, parent, out);
    }
    let Some(peopled_ground) = build_peopled_ground(inputs)? else {
        return Ok(());
    };
    let living: Vec<&Settlement> = inputs
        .settlements
        .centers
        .iter()
        .filter(|s| s.status != PlaceStatus::Ruined)
        .collect();
    if living.is_empty() {
        return Ok(());
    }

    let mesh_m = working_mesh_m(inputs);
    let seeds = build_catchment_seeds(inputs, &living, cultures_ix, controls);
    let catchments = form_catchments(inputs, ground, &peopled_ground, seeds, mesh_m, seed)?;
    let river_plains = collect_river_plains(inputs)?;
    let noise = Noise::new(draw.nth(3), (mesh_m * 4.).max(25_000.), 3);

    let ctx = TractCtx {
        inputs,
        ground,
        cultures_ix,
        controls,
        river_plains: &river_plains,
        noise,
        seed,
        min_km2: if inputs.detail == Detail::World {
            WORLD_MIN_TRACT_KM2
        } else {
            REGION_MIN_TRACT_KM2
        },
    };
    for place in catchments {
        let Some(sid) = place.cause else { continue };
        let Some(&s) = living.iter().find(|s| s.id == sid) else {
            continue;
        };
        emit_settlement_tracts(&ctx, s, place.geometry, out)?;
    }
    Ok(())
}

struct TractCtx<'a> {
    inputs: &'a WorkingLandInputs<'a>,
    ground: &'a GroundReader<'a>,
    cultures_ix: &'a CultureLookup<'a>,
    controls: &'a LandUseControls,
    river_plains: &'a [(Bounds, &'a Geometry)],
    noise: Noise,
    seed: u64,
    min_km2: f64,
}

fn working_mesh_m(inputs: &WorkingLandInputs<'_>) -> f64 {
    let sp = span(inputs.frame);
    let raw_base = inputs
        .terrain
        .map_or(0., crate::elevation::Terrain::reading_m);
    match inputs.detail {
        Detail::World => (sp / 220.).clamp(18_000., 35_000.).max(raw_base),
        _ => (sp / 130.).clamp(2_500., 8_000.).max(raw_base),
    }
}

/// Peopled dry ground inside `outline`: union of `Cultures::lands` clipped to dry continents
/// and `outline`, minus `Wildlife::dangerous` and `Magic` `WildZone`s.
fn build_peopled_ground(inputs: &WorkingLandInputs<'_>) -> Result<Option<Geometry>, String> {
    let k = inputs.kernel;
    let outline_mask = k.prepare_area(inputs.outline)?;
    let mut dry_parts = vec![];
    for m in &inputs.continents.land {
        let local =
            atlas_publication::features::chart::working(&m.geometry, inputs.frame, inputs.wrap, k)?;
        if let Some(cut) = outline_mask.intersection(&local)?.and_then(polygon) {
            dry_parts.extend(poly_parts(&cut));
        }
    }
    let Some(dry) = crate::spatial::gather(k, dry_parts)? else {
        return Ok(None);
    };
    let dry_mask = k.prepare_area(&dry)?;
    let mut peopled_parts = vec![];
    for land in &inputs.cultures.lands {
        let local = atlas_publication::features::chart::working(
            &land.geometry,
            inputs.frame,
            inputs.wrap,
            k,
        )?;
        if let Some(cut) = dry_mask.intersection(&local)?.and_then(polygon) {
            peopled_parts.extend(poly_parts(&cut));
        }
    }
    let Some(ground) = crate::spatial::gather(k, peopled_parts)? else {
        return Ok(None);
    };
    let mut cutouts = Vec::new();
    if let Some(wl) = inputs.wildlife {
        cutouts.extend(wl.dangerous.iter().map(|d| d.geometry.clone()));
    }
    for ls in inputs.magic.landscapes() {
        if ls.kind == crate::crafts::LandscapeKind::WildZone {
            cutouts.push(ls.geometry.clone());
        }
    }
    if cutouts.is_empty() {
        return Ok(Some(ground));
    }
    let Some(excluded) = k.union_all(&cutouts)? else {
        return Ok(Some(ground));
    };
    Ok(k.overlay(&ground, &excluded, Overlay::Difference)?
        .and_then(polygon))
}

fn build_catchment_seeds(
    inputs: &WorkingLandInputs<'_>,
    living: &[&Settlement],
    cultures_ix: &CultureLookup<'_>,
    controls: &LandUseControls,
) -> Vec<Seed> {
    let extent_scale = 0.5 + 1.5 * controls.extent;
    living
        .iter()
        .map(|s| {
            let mobile = s.order == Order::Camp
                || cultures_ix
                    .at(s.center)
                    .ok()
                    .flatten()
                    .is_some_and(|h| h.people.ways.pattern == Pattern::Mobile);
            let base_reach = if mobile {
                if inputs.detail == Detail::World {
                    MOBILE_RANGE_REACH_M
                } else {
                    MOBILE_RANGE_REACH_M * 0.45
                }
            } else if inputs.detail == Detail::World {
                WORLD_MARKET_REACH_M * world_order_factor(s.order)
            } else if s.order == Order::Village {
                REGION_VILLAGE_REACH_M
            } else {
                REGION_TOWN_REACH_M
            };
            let reach_m = base_reach * extent_scale;
            let km2 = (std::f64::consts::PI * reach_m * reach_m * 1e-6) * 0.85;
            Seed {
                at: s.center,
                cause: Some(s.id),
                km2,
                reach_m,
            }
        })
        .collect()
}

fn world_order_factor(o: Order) -> f64 {
    match o {
        Order::Metropolis => 1.35,
        Order::City => 1.15,
        Order::Town => 0.90,
        Order::MarketTown => 0.65,
        Order::Village => 0.45,
        Order::Camp => 1.25,
    }
}

fn form_catchments(
    inputs: &WorkingLandInputs<'_>,
    ground: &GroundReader<'_>,
    peopled_ground: &Geometry,
    seeds: Vec<Seed>,
    mesh_m: f64,
    seed: u64,
) -> Result<Vec<forming::Place>, String> {
    let sample = |p: Point| -> Result<(f64, bool, Relief), String> {
        let Some(g) = ground.at(p)? else {
            return Ok((0., true, Relief::Ice));
        };
        if g.hard_unpeopled || g.relief == Relief::Ice {
            return Ok((0., true, g.relief));
        }
        let rural = inputs.settlements.rural_at(p);
        let pace = if rural > 0.05 {
            (1. / (1. + 2.5 * g.slope)).clamp(0.18, 1.0)
        } else {
            0.22
        };
        Ok((pace, false, g.relief))
    };
    let favour = |s: &(f64, bool, Relief)| if s.1 { 0. } else { s.0 };
    let toll = |a: &(f64, bool, Relief), b: &(f64, bool, Relief)| {
        if a.2 == Relief::Mountain || b.2 == Relief::Mountain {
            mesh_m * 2.5
        } else {
            0.
        }
    };
    let detail = inputs.terrain.map(crate::elevation::Terrain::detail);
    let style = Style {
        purpose: "working land catchments",
        seed,
        mesh_m,
        detail: detail.as_ref(),
        sample: &sample,
        favour: &favour,
        toll: &toll,
        drag: None,
        seeds,
        scattered: None,
        extent: Extent::Budget,
        pace: Swell {
            strength: 0.22,
            scale_m: mesh_m * 5.,
        },
        warp: Swell {
            strength: mesh_m * 0.35,
            scale_m: mesh_m * 3.5,
        },
    };
    forming::form(
        inputs.kernel,
        &Ground {
            area: peopled_ground,
            parts: &[],
        },
        &style,
    )
}

fn collect_river_plains<'a>(
    inputs: &'a WorkingLandInputs<'a>,
) -> Result<Vec<(Bounds, &'a Geometry)>, String> {
    inputs
        .natural
        .bodies
        .iter()
        .filter(|b| b.kind == BodyKind::RiverPlain)
        .map(|b| Ok((inputs.kernel.bounds(&b.geometry)?, &b.geometry)))
        .collect()
}

/// Split one settlement's catchment into connected single-polygon tracts:
/// - River floodplains split out for alluvial/wet/irrigated fields.
/// - On Region maps, non-mobile settlements form an inner von Thünen ring via `forming::halo`.
fn emit_settlement_tracts(
    ctx: &TractCtx<'_>,
    s: &Settlement,
    catchment: Geometry,
    out: &mut WorkingLand,
) -> Result<(), String> {
    let k = ctx.inputs.kernel;
    let ways = ctx.cultures_ix.at(s.center)?.map(|h| h.people.ways.clone());
    let Some(ways) = ways else { return Ok(()) };

    let mut serial = 0u32;
    let (flood_pieces, rest) = split_floodplains(k, catchment, ctx.river_plains)?;
    for piece in flood_pieces {
        emit_single_polygon(ctx, s, &ways, piece, true, 0.78, &mut serial, out)?;
    }
    let Some(rest) = rest else { return Ok(()) };

    if ctx.inputs.detail == Detail::Region && ways.pattern != Pattern::Mobile {
        let rest_km2 = k.area(&rest)? / 1e6;
        let inner_r =
            ((rest_km2 * 1e6 / std::f64::consts::PI).sqrt() * 0.38).clamp(2_500., 12_000.);
        let edge = FormEdge::of_map(
            ctx.seed,
            "von thunen inner ring",
            (inner_r * 0.12).max(200.),
        );
        if let Some(ring) = forming::halo(k, s.center, &|_| inner_r, &edge)? {
            if let Some(inner) = k
                .overlay(&rest, &ring, Overlay::Intersection)?
                .and_then(polygon)
            {
                for piece in poly_parts(&inner) {
                    emit_single_polygon(ctx, s, &ways, piece, false, 0.88, &mut serial, out)?;
                }
            }
            if let Some(outer) = k
                .overlay(&rest, &ring, Overlay::Difference)?
                .and_then(polygon)
            {
                for piece in poly_parts(&outer) {
                    emit_single_polygon(ctx, s, &ways, piece, false, 0.35, &mut serial, out)?;
                }
            }
            return Ok(());
        }
    }

    for piece in poly_parts(&rest) {
        let mid = xy(k.interior_position(&piece)?);
        let d = dist_m(mid, s.center, ctx.inputs.wrap);
        let reach = (WORLD_MARKET_REACH_M * (0.5 + 1.5 * ctx.controls.extent)).max(1.);
        let near = (-d / (reach * 0.55)).exp().clamp(0.05, 1.0);
        emit_single_polygon(ctx, s, &ways, piece, false, near, &mut serial, out)?;
    }
    Ok(())
}

fn split_floodplains(
    k: &dyn SpatialKernel,
    geom: Geometry,
    river_plains: &[(Bounds, &Geometry)],
) -> Result<(Vec<Geometry>, Option<Geometry>), String> {
    let b = k.bounds(&geom)?;
    let mut flood_pieces = vec![];
    let mut remaining = Some(geom);
    for &(fb, fgeom) in river_plains {
        let Some(ref rem) = remaining else { break };
        if b.2 < fb.0 || fb.2 < b.0 || b.3 < fb.1 || fb.3 < b.1 {
            continue;
        }
        if let Some(inter) = k
            .overlay(rem, fgeom, Overlay::Intersection)?
            .and_then(polygon)
        {
            flood_pieces.extend(poly_parts(&inter));
            remaining = k
                .overlay(rem, fgeom, Overlay::Difference)?
                .and_then(polygon);
        }
    }
    Ok((flood_pieces, remaining))
}

#[allow(clippy::too_many_arguments)]
fn emit_single_polygon(
    ctx: &TractCtx<'_>,
    s: &Settlement,
    ways: &Ways,
    poly: Geometry,
    on_floodplain: bool,
    near: f64,
    serial: &mut u32,
    out: &mut WorkingLand,
) -> Result<(), String> {
    let k = ctx.inputs.kernel;
    let area_km2 = k.area(&poly)? / 1e6;
    if area_km2 < ctx.min_km2 {
        return Ok(());
    }
    let access = xy(k.interior_position(&poly)?);
    let Some(g) = ctx.ground.at(access)? else {
        return Ok(());
    };
    if g.hard_unpeopled {
        return Ok(());
    }
    let rural_km2 = ctx.inputs.settlements.rural_at(access).max(0.2);
    let swell = ctx.noise.signed(access);
    let (use_kind, intensity) = choose_land_use(
        &g,
        ways,
        on_floodplain,
        near,
        rural_km2,
        swell,
        ctx.controls,
    );
    let family = ctx
        .cultures_ix
        .at(access)?
        .map(|h| ctx.inputs.cultures.people_of(h.people).family);
    let crops: Vec<Id> = out
        .domesticates
        .iter()
        .filter(|d| Some(d.family) == family && use_kind.keeps().contains(&d.kind))
        .map(|d| d.id)
        .collect();
    let idx = *serial;
    *serial += 1;
    let id = child(s.id, &format!("{use_kind:?}:{idx}"));
    let bounds = k.bounds(&poly)?;
    let rural_folk = rural_km2 * area_km2;

    maybe_emit_clearing(ctx, id, &poly, use_kind, g.woodland, intensity, out)?;

    out.tracts.push(Tract {
        id,
        settlement: s.id,
        geometry: poly,
        use_kind,
        intensity,
        access,
        crops,
    });
    out.tract_meta.push(TractMeta {
        bounds,
        area_km2,
        rural_folk,
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn maybe_emit_clearing(
    ctx: &TractCtx<'_>,
    tract_id: Id,
    poly: &Geometry,
    use_kind: LandUse,
    woodland: f64,
    intensity: f64,
    out: &mut WorkingLand,
) -> Result<(), String> {
    if !use_kind.clears_woodland()
        || ctx.controls.clearing <= 0.
        || woodland < MIN_WOODLAND_FOR_CLEARING
        || intensity < (1. - ctx.controls.clearing)
    {
        return Ok(());
    }
    let k = ctx.inputs.kernel;
    let mut footprint = poly.clone();
    for shape in &ctx.controls.protected {
        match k
            .overlay(&footprint, shape, Overlay::Difference)?
            .and_then(polygon)
        {
            Some(g) => footprint = g,
            None => return Ok(()),
        }
    }
    let kind = if use_kind.cultivated() {
        CoverKind::Clearing
    } else {
        CoverKind::Grass
    };
    out.clearings.push(CoverChange {
        cause: tract_id,
        footprint,
        kind,
    });
    Ok(())
}

/// Choose [`LandUse`] and working intensity for one tract from [`PointGround`], [`Ways`],
/// distance-to-market `near`, rural density, noise `swell`, and controls.
#[allow(clippy::too_many_arguments)]
fn choose_land_use(
    g: &PointGround,
    ways: &Ways,
    on_floodplain: bool,
    near: f64,
    rural_km2: f64,
    swell: f64,
    controls: &LandUseControls,
) -> (LandUse, f64) {
    let broad = choose_broad_use(g, ways, near, swell, controls);
    let refined = match broad {
        LandUse::Arable => specialize_fields(g, ways, on_floodplain, near, swell),
        LandUse::Pasture
            if ways.pattern != Pattern::Mobile && g.height_m > 1_100. && near < 0.55 =>
        {
            LandUse::Transhumance
        }
        other => other,
    };
    let crowd = smooth(1., 60., rural_km2);
    let intensity =
        (controls.intensity * (0.3 + 0.7 * near) * (0.4 + 0.6 * crowd)).clamp(0.05, 1.0);
    (refined, intensity)
}

fn choose_broad_use(
    g: &PointGround,
    ways: &Ways,
    near: f64,
    swell: f64,
    controls: &LandUseControls,
) -> LandUse {
    let lean = |l: Living| {
        let lf = LivingFacts::ALL[l as usize];
        ways.living(l).max(0.02) * lf.support(g)
    };
    let arable_fit = lean(Living::Cultivation);
    let fields = arable_fit * (1.3 - 0.6 * controls.pastoral);
    let herds = lean(Living::Herding) * (0.7 + 0.6 * controls.pastoral);
    let fungal = lean(Living::Fungal);
    let forage = lean(Living::Foraging) * 0.6;
    let mobile = ways.pattern == Pattern::Mobile;

    // Dedicated ManagedWood niche: wooded margins or sloped timberlands near markets
    // where forestry competes directly with marginal arable ground.
    let wood_score = if !mobile && g.woodland >= MIN_WOODLAND_FOR_FORESTRY {
        let slope_bonus = if g.slope > 0.05 || arable_fit < 0.45 {
            1.45
        } else {
            0.75
        };
        g.woodland * 0.58 * (0.35 + 0.65 * near) * slope_bonus * (1. - 0.25 * swell)
    } else {
        0.
    };

    let options = [
        (LandUse::FungalBeds, fungal * (0.45 + 0.55 * near)),
        (
            LandUse::Pasture,
            herds * (0.5 + 0.5 * near) * if mobile { 0.15 } else { 1.0 },
        ),
        (
            LandUse::Range,
            herds * if mobile { 1.35 } else { 0.15 * (1. - near) },
        ),
        (LandUse::ManagedWood, wood_score),
        (LandUse::Foraging, forage * (1. - near)),
        (
            LandUse::Arable,
            fields * (0.35 + 0.65 * near) * (1. + 0.22 * swell),
        ),
    ];
    match options.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
        Some((kind, best)) if best > 0.005 => kind,
        _ => LandUse::Foraging,
    }
}

fn specialize_fields(
    g: &PointGround,
    ways: &Ways,
    on_floodplain: bool,
    near: f64,
    swell: f64,
) -> LandUse {
    let flood = on_floodplain || g.floodplain > 0.15;
    let watered = flood || g.river_access > 0.35;
    let green_slot = craft_slot(Craft::Greenwood);
    let tended = ways.practises(Craft::Greenwood) > 0.3 && g.crafts[green_slot] > 0.2;

    if flood && g.winter_c > 8. && g.moisture > 0.95 {
        LandUse::WetFields
    } else if flood && g.moisture < 0.75 {
        LandUse::FloodRecession
    } else if ways.irrigation && g.moisture < 0.7 && watered {
        LandUse::Irrigated
    } else if ways.terraces && g.slope > 0.06 {
        LandUse::Terraced
    } else if near > 0.7 && g.winter_c > -2. && (tended || (swell > 0.25 && g.winter_c > 3.)) {
        LandUse::Orchard
    } else {
        LandUse::Arable
    }
}

fn inherit_local_tracts(
    inputs: &WorkingLandInputs<'_>,
    parent: Option<&WorkingLand>,
    out: &mut WorkingLand,
) -> Result<(), String> {
    let Some(parent) = parent else {
        return Ok(());
    };
    let k = inputs.kernel;
    for t in &parent.tracts {
        let working =
            atlas_publication::features::chart::working(&t.geometry, inputs.frame, inputs.wrap, k)?;
        let Some(cut) = k
            .overlay(&working, inputs.outline, Overlay::Intersection)?
            .and_then(polygon)
        else {
            continue;
        };
        for (pi, part) in poly_parts(&cut).into_iter().enumerate() {
            let area_km2 = k.area(&part)? / 1e6;
            if area_km2 <= 0. {
                continue;
            }
            let access = xy(k.interior_position(&part)?);
            let bounds = k.bounds(&part)?;
            let rural_folk = inputs.settlements.rural_at(access) * area_km2;
            let mut cloned = t.clone();
            if pi > 0 {
                cloned.id = child(t.id, &format!("part-{pi}"));
            }
            cloned.geometry = part;
            cloned.access = access;
            out.tracts.push(cloned);
            out.tract_meta.push(TractMeta {
                bounds,
                area_km2,
                rural_folk,
            });
        }
    }
    Ok(())
}

pub(super) fn apply_pins(
    inputs: &WorkingLandInputs<'_>,
    controls: &LandUseControls,
    out: &mut WorkingLand,
) -> Result<(), String> {
    let k = inputs.kernel;
    for pin in &controls.pins {
        if out.tracts.iter().any(|t| t.id == pin.id) {
            continue;
        }
        let bounds = k.bounds(&pin.geometry)?;
        let area_km2 = k.area(&pin.geometry)? / 1e6;
        let rural_folk = inputs.settlements.rural_at(pin.access) * area_km2;
        out.tracts.push(pin.clone());
        out.tract_meta.push(TractMeta {
            bounds,
            area_km2,
            rural_folk,
        });
    }
    Ok(())
}

/// Unified [`Provision`] accounting computed directly from emitted tracts and rural workers.
pub(super) fn compute_provisions(
    inputs: &WorkingLandInputs<'_>,
    controls: &LandUseControls,
    out: &mut WorkingLand,
) {
    let mut surplus_by_id: BTreeMap<Id, f64> = BTreeMap::new();
    for (idx, t) in out.tracts.iter().enumerate() {
        let folk = out.tract_rural_folk(idx);
        let added = folk * t.use_kind.yield_over() * t.intensity * (0.5 + controls.intensity);
        *surplus_by_id.entry(t.settlement).or_default() += added;
    }
    for s in &inputs.settlements.centers {
        if s.status == PlaceStatus::Ruined {
            continue;
        }
        let surplus = surplus_by_id.get(&s.id).copied().unwrap_or(0.);
        let eaters = s.census.unwrap_or(0) as f64;
        out.provisions.push(Provision {
            settlement: s.id,
            surplus: surplus.round(),
            eaters,
            balance: (surplus - eaters).round(),
        });
    }
}
