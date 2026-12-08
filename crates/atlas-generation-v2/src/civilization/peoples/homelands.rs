//! K4: Culture cast (chronicle homelands + rural homelands + authored homelands),
//! non-covering majority `Lands` (`forming::form_by_seed` + `Extent::Budget`),
//! nested `Heartlands`, and non-overlapping `Regional Traditions`.
use super::*;

pub(super) struct CultureSeed {
    pub id: Id,
    pub origin: Point,
    pub folk: FolkKind,
    pub openness: f64,
    pub family: Id,
    pub branch: Option<Id>,
    pub voice: Voice,
    pub name: Option<String>,
    pub cause: String,
    pub cause_id: Option<Id>,
    pub is_rural: bool,
}

struct CastCtx<'a> {
    inputs: &'a CultureInputs<'a>,
    reader: &'a GroundReader<'a>,
    lang: Option<&'a LanguageLookup<'a>>,
    controls: &'a CultureControls,
    draw: Chance,
}

struct TraditionParts {
    geoms: Vec<Geometry>,
    cause_id: Option<Id>,
    cause: String,
}

/// Assemble the culture cast from `WorldChronicle.peoples`, unseated peopled rural
/// regions, and authored `controls.homelands`.
pub(super) fn build_cast(
    inputs: &CultureInputs<'_>,
    reader: &GroundReader<'_>,
    lang: Option<&LanguageLookup<'_>>,
    controls: &CultureControls,
    draw: Chance,
) -> Result<Vec<CultureSeed>, String> {
    let ctx = CastCtx {
        inputs,
        reader,
        lang,
        controls,
        draw,
    };
    let mut cast = vec![];
    let mut seated_regions = BTreeSet::new();
    add_chronicle_homelands(&ctx, &mut cast, &mut seated_regions);
    add_authored_homelands(&ctx, &mut cast);
    add_rural_homelands(&ctx, &seated_regions, &mut cast);
    if cast.is_empty() {
        add_fallback_homeland(&ctx, &mut cast);
    }
    Ok(cast)
}

fn add_chronicle_homelands(
    ctx: &CastCtx<'_>,
    cast: &mut Vec<CultureSeed>,
    seated_regions: &mut BTreeSet<u32>,
) {
    let Some(chron) = ctx.inputs.chronicle else {
        return;
    };
    for (idx, hp) in chron.peoples.iter().enumerate() {
        seated_regions.insert(hp.homeland_region);
        let at = hp
            .seat_locus
            .and_then(|lid| chron.loci.iter().find(|l| l.id == lid).map(|l| l.at))
            .or_else(|| {
                ctx.inputs
                    .natural
                    .regions
                    .get(hp.homeland_region as usize)
                    .map(|r| r.conditions.valley)
            })
            .unwrap_or([0., 0.]);
        let g = ctx.reader.region_ground(hp.homeland_region as usize);
        let mut folk = FolkKind::of_ancestry(hp.ancestry);
        folk.openness =
            (hp.openness + ctx.draw.between([idx as f64, 3.], [-0.06, 0.06])).clamp(0.05, 0.95);
        folk.default_governance = hp.governance;
        let (family, branch, voice) =
            resolve_speech(ctx.inputs, ctx.lang, at, hp.substrate_language);
        let _ = g;
        cast.push(CultureSeed {
            id: hp.id,
            origin: at,
            openness: folk.openness,
            folk,
            family,
            branch,
            voice,
            name: None,
            cause: format!("Founding chronicle homeland ({:?})", hp.ancestry),
            cause_id: hp.seat_locus.or(Some(hp.id)),
            is_rural: hp.seat_locus.is_none(),
        });
    }
}

fn add_authored_homelands(ctx: &CastCtx<'_>, cast: &mut Vec<CultureSeed>) {
    for (idx, h) in ctx.controls.homelands.iter().enumerate() {
        let g = ctx.reader.at(h.at).ok().flatten().unwrap_or_default();
        let folk = h
            .ancestry
            .as_deref()
            .and_then(Ancestry::from_key)
            .map(FolkKind::of_ancestry)
            .unwrap_or_else(|| pick_folk_for_ground(&g, ctx.controls, ctx.draw, 100. + idx as f64));
        let (family, branch, voice) = resolve_speech(ctx.inputs, ctx.lang, h.at, None);
        cast.push(CultureSeed {
            id: h.id,
            origin: h.at,
            openness: folk.openness,
            folk,
            family,
            branch,
            voice,
            name: Some(h.name.clone()),
            cause: format!("Authored homeland '{}'", h.name),
            cause_id: Some(h.id),
            is_rural: false,
        });
    }
}

fn add_rural_homelands(
    ctx: &CastCtx<'_>,
    seated_regions: &BTreeSet<u32>,
    cast: &mut Vec<CultureSeed>,
) {
    let mut unseated: Vec<(usize, f64, Point, PointGround)> = vec![];
    for (ri, r) in ctx.inputs.natural.regions.iter().enumerate() {
        if seated_regions.contains(&(ri as u32)) || r.character.relief == Relief::Ice {
            continue;
        }
        let g = ctx
            .reader
            .at(r.conditions.valley)
            .ok()
            .flatten()
            .unwrap_or_else(|| ctx.reader.region_ground(ri));
        if g.hard_unpeopled {
            continue;
        }
        unseated.push((ri, r.area_km2, r.conditions.valley, g));
    }
    let total_km2: f64 = unseated.iter().map(|u| u.1).sum();
    let per_rural = RURAL_HOMELAND_KM2 / (0.2 + 1.6 * ctx.controls.diversity);
    if total_km2 < per_rural * 0.5 || unseated.is_empty() {
        return;
    }
    let want = ((total_km2 / per_rural).round() as usize)
        .max(1)
        .min(unseated.len());
    let spacing = (per_rural * 1e6).sqrt() * 0.55;
    let mut used: Vec<Point> = cast.iter().map(|c| c.origin).collect();
    for slot in 0..want {
        let weights: Vec<f64> = unseated
            .iter()
            .map(|(_, area, p, _)| {
                if used
                    .iter()
                    .any(|&u| dist_wrap(u, *p, ctx.inputs.wrap) < spacing)
                {
                    0.
                } else {
                    *area
                }
            })
            .collect();
        let Some(pick) = ticket(ctx.draw.unit([slot as f64, 19.]), &weights) else {
            break;
        };
        let (ri, _, at, g) = unseated[pick];
        used.push(at);
        let folk = pick_folk_for_ground(&g, ctx.controls, ctx.draw, 200. + slot as f64);
        let (family, branch, voice) = resolve_speech(ctx.inputs, ctx.lang, at, None);
        let reg_id = ctx.inputs.natural.regions[ri].id;
        cast.push(CultureSeed {
            id: ctx
                .inputs
                .lineage
                .own("rural-culture", &format!("{reg_id}-{slot}")),
            origin: at,
            openness: folk.openness,
            folk,
            family,
            branch,
            voice,
            name: None,
            cause: "Rural homeland in unseated natural region".into(),
            cause_id: Some(reg_id),
            is_rural: true,
        });
    }
}

fn add_fallback_homeland(ctx: &CastCtx<'_>, cast: &mut Vec<CultureSeed>) {
    let Some((ri, r)) = ctx
        .inputs
        .natural
        .regions
        .iter()
        .enumerate()
        .find(|(_, r)| r.character.relief != Relief::Ice)
    else {
        return;
    };
    let at = r.conditions.valley;
    let g = ctx.reader.region_ground(ri);
    if g.hard_unpeopled {
        return;
    }
    let folk = pick_folk_for_ground(&g, ctx.controls, ctx.draw, 300.);
    let (family, branch, voice) = resolve_speech(ctx.inputs, ctx.lang, at, None);
    cast.push(CultureSeed {
        id: ctx.inputs.lineage.own("culture-home", &r.id.to_string()),
        origin: at,
        openness: folk.openness,
        folk,
        family,
        branch,
        voice,
        name: None,
        cause: "Homeland in habitable natural region".into(),
        cause_id: Some(r.id),
        is_rural: false,
    });
}

fn pick_folk_for_ground(
    g: &PointGround,
    controls: &CultureControls,
    draw: Chance,
    tag: f64,
) -> FolkKind {
    let emergent_prob = 1.0 - controls.familiar.clamp(0., 1.);
    if draw.unit([tag, 5.]) < emergent_prob {
        return FolkKind::synthesize_emergent(g, draw, tag);
    }
    let pool: Vec<FolkKind> = FolkKind::catalog()
        .into_iter()
        .filter(|fk| {
            let key = fk.legacy_ancestry().key();
            let excluded = controls.excluded.iter().any(|e| e == key);
            let allowed =
                controls.ancestries.is_empty() || controls.ancestries.iter().any(|a| a == key);
            !excluded && allowed
        })
        .collect();
    let best_fit = pool
        .iter()
        .map(|fk| fk.ground_favour(g))
        .fold(0.0_f64, f64::max);
    if pool.is_empty() || best_fit < EMERGENT_NICHE_FIT {
        return FolkKind::synthesize_emergent(g, draw, tag);
    }
    let weights: Vec<f64> = pool
        .iter()
        .map(|fk| fk.ground_favour(g).powi(2) * fk.presence)
        .collect();
    let idx = ticket(draw.unit([tag, 7.]), &weights).unwrap_or(0);
    let mut chosen = pool[idx].clone();
    chosen.openness = (chosen.openness + draw.between([tag, 9.], [-0.08, 0.08])).clamp(0.05, 0.95);
    chosen
}

fn resolve_speech(
    inputs: &CultureInputs<'_>,
    lang: Option<&LanguageLookup<'_>>,
    at: Point,
    hint_family: Option<Id>,
) -> (Id, Option<Id>, Voice) {
    let fam = hint_family
        .and_then(|hid| inputs.families?.families.iter().find(|f| f.id == hid))
        .or_else(|| lang.and_then(|l| l.at(at)));
    let branch = lang.and_then(|l| l.branch_at(at));
    match fam {
        Some(f) => {
            let voice = branch
                .filter(|b| {
                    inputs
                        .families
                        .is_some_and(|lf| lf.families[b.family as usize].id == f.id)
                })
                .map_or_else(|| f.voice.clone(), |b| b.voice.clone());
            (f.id, branch.map(|b| b.id), voice)
        }
        None => (
            inputs.lineage.own("language family", "0"),
            None,
            Voice::simple(VOICES[0], inputs.seed),
        ),
    }
}

/// Form non-covering majority `Lands`, nested `Heartlands`, and non-overlapping
/// `Regional Traditions` over `land_union`.
pub(super) fn form_lands_heartlands_traditions(
    inputs: &CultureInputs<'_>,
    reader: &GroundReader<'_>,
    land_union: &Geometry,
    cast: &[CultureSeed],
    draw: Chance,
    out: &mut Cultures,
) -> Result<(), String> {
    if cast.is_empty() {
        return Ok(());
    }
    let mesh_m = effective_mesh_m(inputs);
    let (pace, warp) = culture_swells(inputs, mesh_m);
    let seeds: Vec<Seed> = cast
        .iter()
        .map(|c| {
            let scale = if c.is_rural { 0.85 } else { 1.0 };
            let km2 = CULTURE_LAND_KM2 * (0.6 + 0.8 * c.openness) * c.folk.pace * scale;
            let reach_m = CULTURE_REACH_M * (0.7 + 0.6 * c.openness) * c.folk.pace;
            Seed {
                at: c.origin,
                cause: Some(c.id),
                km2,
                reach_m,
            }
        })
        .collect();
    let ground = FormGround {
        area: land_union,
        parts: &[],
    };
    let detail = inputs.terrain.map(crate::elevation::Terrain::detail);
    let style = Style {
        purpose: "culture lands",
        seed: inputs.seed,
        mesh_m,
        detail: detail.as_ref(),
        sample: &|p| {
            Ok(CultureSample {
                point: p,
                ground: reader.at(p)?.unwrap_or_default(),
            })
        },
        favour: &|s| {
            if s.ground.hard_unpeopled || s.ground.in_lake {
                0.
            } else {
                1.
            }
        },
        toll: &|a, b| culture_toll(reader, a, b),
        drag: Some(&|s, _| culture_drag(&s.ground)),
        seeds,
        scattered: None,
        extent: FormExtent::Budget,
        pace,
        warp,
    };
    let places = forming::form_by_seed(inputs.kernel, &ground, &style, &|si, s| {
        culture_seed_favour(&cast[si].folk, &s.ground)
    })?;

    for (ci, seed) in cast.iter().enumerate() {
        let Some(place) = places.iter().find(|p| p.cause == Some(seed.id)) else {
            continue;
        };
        let Some(geom) = polygonal_only(place.geometry.clone()) else {
            continue;
        };
        let area_km2 = inputs.kernel.area(&geom)? / 1e6;
        if area_km2 < MIN_AREA_KM2 * 0.25 {
            continue;
        }
        let avg = reader.at(seed.origin)?.unwrap_or_default();
        let folk_draw = draw.about(&seed.id.to_bytes());
        let ways = compose_ways(&avg, &seed.folk, folk_draw);
        let folk = Folk {
            id: seed.id,
            parent: None,
            rank: FolkRank::People,
            family: seed.family,
            ancestry: seed.folk.legacy_ancestry(),
            origin: seed.origin,
            voice: seed.voice.clone(),
            ways,
            focus: None,
            name: seed.name.clone(),
            branch: seed.branch,
            folk_kind: Some(seed.folk.clone()),
            openness: seed.openness,
            blended_from: vec![],
            cause: Some(seed.cause.clone()),
            cause_id: seed.cause_id,
        };
        let land = LandExtent {
            culture: seed.id,
            geometry: geom.clone(),
            area_km2,
        };
        out.folk.push(folk);
        out.lands.push(land.clone());
        if let Some(hl) = form_heartland(inputs, reader, seed, &land, mesh_m, ci)? {
            out.heartlands.push(hl);
        }
        let parent_folk = out.folk.last().unwrap().clone();
        add_traditions(inputs, reader, &parent_folk, &land, mesh_m, out)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct CultureSample {
    point: Point,
    ground: PointGround,
}

fn culture_seed_favour(folk: &FolkKind, g: &PointGround) -> f64 {
    let base = folk.ground_favour(g);
    if base <= 0. {
        return 0.;
    }
    let valley = 1.0 + 0.36 * g.river_access + 0.18 * g.shore;
    let slope_damp = if folk.tolerates_alpine {
        1.0
    } else {
        1.0 / (1.0 + 4.5 * g.slope)
    };
    base * valley * slope_damp
}

fn culture_drag(g: &PointGround) -> f64 {
    1.0 + 6.5 * g.slope
        + if g.relief == Relief::Mountain {
            0.70
        } else {
            0.
        }
}

fn culture_toll(reader: &GroundReader<'_>, a: &CultureSample, b: &CultureSample) -> f64 {
    if b.ground.hard_unpeopled || b.ground.in_lake {
        return f64::INFINITY;
    }
    let climb = (b.ground.height_m - a.ground.height_m).max(0.);
    let mut toll = climb * 38. + (a.ground.height_m - b.ground.height_m).abs() * 12.;
    let crosses_tier = [850., 1_300., 1_900.]
        .into_iter()
        .any(|t| (a.ground.height_m >= t) != (b.ground.height_m >= t));
    if crosses_tier
        || (a.ground.relief == Relief::Mountain) != (b.ground.relief == Relief::Mountain)
    {
        toll += CREST_TOLL_M;
    } else if (a.ground.relief == Relief::Upland) != (b.ground.relief == Relief::Upland) {
        toll += UPLAND_TOLL_M;
    }
    let river = reader.river_barrier(a.point, b.point);
    if river > 0. {
        toll += river * RIVER_TOLL_M;
    }
    if a.ground.region_id != 0
        && b.ground.region_id != 0
        && a.ground.region_id != b.ground.region_id
    {
        toll += REGION_TOLL_M;
    }
    if (a.ground.moisture < 0.25) != (b.ground.moisture < 0.25) {
        toll += ARID_TOLL_M;
    }
    toll
}

fn form_heartland(
    inputs: &CultureInputs<'_>,
    reader: &GroundReader<'_>,
    seed: &CultureSeed,
    land: &LandExtent,
    mesh_m: f64,
    ci: usize,
) -> Result<Option<HeartlandExtent>, String> {
    let budget_km2 = land.area_km2 * HEARTLAND_AREA_FACTOR * (1. - seed.openness).clamp(0.15, 0.95);
    if budget_km2 < MIN_AREA_KM2 * 0.2 {
        return Ok(None);
    }
    let (pace, warp) = culture_swells(inputs, mesh_m);
    let ground = FormGround {
        area: &land.geometry,
        parts: &[],
    };
    let detail = inputs.terrain.map(crate::elevation::Terrain::detail);
    let style = Style {
        purpose: "culture heartland",
        seed: inputs.seed ^ ((ci as u64 + 1) * 0x9e37_79b9),
        mesh_m,
        detail: detail.as_ref(),
        sample: &|p| {
            Ok(CultureSample {
                point: p,
                ground: reader.at(p)?.unwrap_or_default(),
            })
        },
        favour: &|s| {
            if s.ground.hard_unpeopled || s.ground.in_lake {
                0.
            } else {
                1.
            }
        },
        toll: &|a, b| culture_toll(reader, a, b),
        drag: Some(&|s, _| culture_drag(&s.ground)),
        seeds: vec![Seed {
            at: seed.origin,
            cause: Some(seed.id),
            km2: budget_km2,
            reach_m: CULTURE_REACH_M * 0.55,
        }],
        scattered: None,
        extent: FormExtent::Budget,
        pace,
        warp,
    };
    let places = forming::form_by_seed(inputs.kernel, &ground, &style, &|_, s| {
        culture_seed_favour(&seed.folk, &s.ground)
    })?;
    let Some(place) = places.into_iter().next() else {
        return Ok(None);
    };
    let Some(geom) = inputs
        .kernel
        .overlay(&place.geometry, &land.geometry, Overlay::Intersection)?
        .and_then(polygonal_only)
    else {
        return Ok(None);
    };
    Ok(Some(HeartlandExtent {
        culture: seed.id,
        openness: seed.openness,
        geometry: geom,
    }))
}

fn add_traditions(
    inputs: &CultureInputs<'_>,
    reader: &GroundReader<'_>,
    parent: &Folk,
    land: &LandExtent,
    mesh_m: f64,
    out: &mut Cultures,
) -> Result<(), String> {
    let by_living = collect_tradition_parts(inputs, reader, parent, &land.geometry, mesh_m)?;
    emit_traditions(inputs.kernel, parent, land, by_living, out)
}

fn collect_tradition_parts(
    inputs: &CultureInputs<'_>,
    reader: &GroundReader<'_>,
    parent: &Folk,
    land_geom: &Geometry,
    mesh_m: f64,
) -> Result<BTreeMap<Living, TraditionParts>, String> {
    let chief = parent.ways.chief();
    let k = inputs.kernel;
    let mut by_living: BTreeMap<Living, TraditionParts> = BTreeMap::new();
    for (ri, r) in inputs.natural.regions.iter().enumerate() {
        let g = reader.region_ground(ri);
        let best = best_region_living(&g, &parent.ways);
        if best == chief {
            continue;
        }
        if let Some(ov) = k
            .overlay(land_geom, &r.geometry, Overlay::Intersection)?
            .and_then(polygonal_only)
        {
            let entry = by_living.entry(best).or_insert_with(|| TraditionParts {
                geoms: vec![],
                cause_id: Some(r.id),
                cause: format!("Contrasting {best:?} natural region"),
            });
            entry.geoms.push(ov);
        }
    }
    if chief != Living::Fishing {
        let detail = inputs.terrain.map(crate::elevation::Terrain::detail);
        let edge = capped_edge(
            inputs.seed,
            "coast tradition",
            COAST_TRADITION_M,
            mesh_m,
            detail.as_ref(),
        );
        if let Some(shore_band) =
            forming::shore(k, land_geom, &|_, _| COAST_TRADITION_M, true, &edge)?
        {
            if let Some(ov) = k
                .overlay(land_geom, &shore_band, Overlay::Intersection)?
                .and_then(polygonal_only)
            {
                let entry = by_living
                    .entry(Living::Fishing)
                    .or_insert_with(|| TraditionParts {
                        geoms: vec![],
                        cause_id: None,
                        cause: "Coastal maritime tradition".into(),
                    });
                entry.geoms.push(ov);
            }
        }
        add_river_tradition(inputs, k, land_geom, mesh_m, &mut by_living)?;
    }
    Ok(by_living)
}

fn emit_traditions(
    k: &dyn SpatialKernel,
    parent: &Folk,
    land: &LandExtent,
    by_living: BTreeMap<Living, TraditionParts>,
    out: &mut Cultures,
) -> Result<(), String> {
    let mut remaining = land.geometry.clone();
    for (living, parts) in by_living {
        let Some(merged) = union_polygonal(k, &parts.geoms)? else {
            continue;
        };
        let Some(clean) = k
            .overlay(&merged, &remaining, Overlay::Intersection)?
            .and_then(polygonal_only)
        else {
            continue;
        };
        let km2 = k.area(&clean)? / 1e6;
        if km2 < TRADITION_MIN_KM2 || km2 / land.area_km2.max(1.) < TRADITION_MIN_SHARE {
            continue;
        }
        if let Some(next_rem) = k
            .overlay(&remaining, &clean, Overlay::Difference)?
            .and_then(polygonal_only)
        {
            remaining = next_rem;
        }
        let tid = child(parent.id, &format!("{living:?} tradition"));
        let ways = tradition_ways(&parent.ways, living);
        let origin = xy(k.interior_position(&clean)?);
        out.folk.push(Folk {
            id: tid,
            parent: Some(parent.id),
            rank: FolkRank::Tradition,
            focus: Some(living),
            ways,
            origin,
            name: None,
            cause: Some(parts.cause),
            cause_id: parts.cause_id,
            ..parent.clone()
        });
        out.traditions.push(LandExtent {
            culture: tid,
            geometry: clean,
            area_km2: km2,
        });
    }
    Ok(())
}

fn tradition_ways(base: &Ways, living: Living) -> Ways {
    let mut ways = base.clone();
    ways.livings[living as usize] *= 3.;
    let sum: f64 = ways.livings.iter().sum::<f64>().max(1e-9);
    ways.livings.iter_mut().for_each(|v| *v /= sum);
    if living == Living::Herding {
        ways.pattern = Pattern::Mobile;
        ways.building = Building::Hide;
        ways.urbanism *= 0.45;
    } else if living == Living::Fishing {
        ways.seafaring = (ways.seafaring + 0.35).min(1.);
    }
    ways
}

fn best_region_living(g: &PointGround, ways: &Ways) -> Living {
    LivingFacts::ALL
        .into_iter()
        .max_by(|a, b| {
            let sa = a.support(g) * ways.living(a.living).max(0.08);
            let sb = b.support(g) * ways.living(b.living).max(0.08);
            sa.total_cmp(&sb)
        })
        .map_or(ways.chief(), |f| f.living)
}

fn add_river_tradition(
    inputs: &CultureInputs<'_>,
    k: &dyn SpatialKernel,
    remaining: &Geometry,
    mesh_m: f64,
    by_living: &mut BTreeMap<Living, TraditionParts>,
) -> Result<(), String> {
    let rb = k.bounds(remaining)?;
    let mut lines = vec![];
    for r in &inputs.water.reaches {
        if r.depth_m < 1.4 {
            continue;
        }
        let b = k.bounds(&r.geometry)?;
        if b.2 < rb.0 || rb.2 < b.0 || b.3 < rb.1 || rb.3 < b.1 {
            continue;
        }
        for path in crate::spatial::trace_paths(&r.geometry) {
            if path.len() >= 2 {
                lines.push(path);
            }
        }
    }
    if lines.is_empty() {
        return Ok(());
    }
    let multi = Geometry::MultiLineString { coordinates: lines };
    let detail = inputs.terrain.map(crate::elevation::Terrain::detail);
    let edge = capped_edge(
        inputs.seed,
        "river tradition",
        RIVER_TRADITION_M,
        mesh_m,
        detail.as_ref(),
    );
    if let Some(band) = forming::corridor(k, &multi, &|_, _| RIVER_TRADITION_M, &edge)? {
        if let Some(ov) = k
            .overlay(remaining, &band, Overlay::Intersection)?
            .and_then(polygonal_only)
        {
            let entry = by_living
                .entry(Living::Fishing)
                .or_insert_with(|| TraditionParts {
                    geoms: vec![],
                    cause_id: None,
                    cause: "Navigable riverine tradition".into(),
                });
            entry.geoms.push(ov);
        }
    }
    Ok(())
}
