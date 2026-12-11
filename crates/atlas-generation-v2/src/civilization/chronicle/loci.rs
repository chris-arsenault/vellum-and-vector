//! Off-lattice extraction of latent [`CandidateLocus`] opportunities from published
//! physical, ecological, resource, magical and authored features.
use super::*;

pub(crate) struct ExtractedLoci {
    pub habitable_land_km2: f64,
    pub loci: Vec<CandidateLocus>,
    pub notices: BTreeMap<Id, String>,
}

struct SpatialEnv<'a> {
    inputs: &'a ChronicleInputs<'a>,
    lineage: Lineage,
    land_areas_km2: Vec<f64>,
    land_bounds: Vec<Bounds>,
    land_masks: Vec<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    land_geoms: Vec<Geometry>,
    land_index: Box<dyn atlas_map::spatial::SpatialIndex + 'a>,
    region_index: Box<dyn atlas_map::spatial::SpatialIndex + 'a>,
}

impl<'a> SpatialEnv<'a> {
    fn new(inputs: &'a ChronicleInputs<'a>, lineage: Lineage) -> Result<Self, String> {
        let k = inputs.kernel;
        let mut land_areas_km2 = Vec::with_capacity(inputs.continents.land.len());
        let mut land_bounds = Vec::with_capacity(inputs.continents.land.len());
        let mut land_masks = Vec::with_capacity(inputs.continents.land.len());
        let mut land_geoms = Vec::with_capacity(inputs.continents.land.len());
        for m in &inputs.continents.land {
            land_areas_km2.push(k.area(&m.geometry)? / 1e6);
            land_bounds.push(k.bounds(&m.geometry)?);
            land_masks.push(k.prepare_area(&m.geometry)?);
            land_geoms.push(m.geometry.clone());
        }
        let land_index = k.index(&land_geoms)?;
        let region_geoms: Vec<Geometry> = inputs
            .natural
            .regions
            .iter()
            .map(|r| r.geometry.clone())
            .collect();
        let region_index = k.index(&region_geoms)?;
        Ok(Self {
            inputs,
            lineage,
            land_areas_km2,
            land_bounds,
            land_masks,
            land_geoms,
            land_index,
            region_index,
        })
    }

    fn next_id(&self, tag: &str, key: &str) -> Id {
        self.lineage.own(tag, key)
    }

    fn locate_region(&self, p: Point) -> Result<Option<u32>, String> {
        let pos = Position::XY(p);
        if let Some(i) = self.region_index.covering(pos)?.into_iter().next() {
            return Ok(Some(i as u32));
        }
        Ok(self
            .region_index
            .nearest_with_distance(pos)?
            .filter(|(_, d)| *d <= WALK_DAY_M)
            .map(|(i, _)| i as u32))
    }

    fn point_on_land(&self, p: Point) -> Result<bool, String> {
        let mut pt: Option<Geometry> = None;
        for (i, &b) in self.land_bounds.iter().enumerate() {
            if point_in_bounds(p, b) {
                let g = pt.get_or_insert_with(|| geom_point(p));
                if self.land_masks[i].covers(g)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn locate_landmass(&self, p: Point) -> Result<(Option<u32>, bool), String> {
        let mut pt: Option<Geometry> = None;
        for (i, &b) in self.land_bounds.iter().enumerate() {
            if point_in_bounds(p, b) {
                let g = pt.get_or_insert_with(|| geom_point(p));
                if self.land_masks[i].covers(g)? {
                    return Ok((Some(i as u32), self.land_areas_km2[i] <= ISLAND_MAX_KM2));
                }
            }
        }
        let nearest = self
            .land_index
            .nearest_with_distance(Position::XY(p))?
            .filter(|(_, d)| *d <= WALK_DAY_M);
        Ok(match nearest {
            Some((i, _)) => (Some(i as u32), self.land_areas_km2[i] <= ISLAND_MAX_KM2),
            None => (None, false),
        })
    }
}

/// Extract all latent candidate loci off the station lattice and merge nearby loci on the
/// same landmass within [`WALK_DAY_M`].
pub(crate) fn extract(
    inputs: &ChronicleInputs<'_>,
    lineage: Lineage,
    controls: &ChronicleControls,
) -> Result<ExtractedLoci, String> {
    let env = SpatialEnv::new(inputs, lineage)?;
    let habitable_land_km2 = compute_habitable_land_km2(inputs)?;
    let mut raw = vec![];
    let mut notices = BTreeMap::new();

    extract_authored(&env, controls, &mut raw, &mut notices)?;
    extract_doors(&env, &mut raw)?;
    extract_straits(&env, &mut raw)?;
    extract_rivers(&env, &mut raw)?;
    extract_harbours(&env, &mut raw)?;
    extract_passes(&env, &mut raw)?;
    extract_resources(&env, &mut raw)?;
    let craft_unions = extract_crafts(&env, &mut raw)?;
    extract_region_hearts(&env, &mut raw)?;
    ensure_raw_loci_on_dry_land(&env, &mut raw)?;
    attach_craft_presence(inputs.kernel, &craft_unions, &mut raw)?;

    Ok(ExtractedLoci {
        habitable_land_km2,
        loci: merge_same_landmass(raw, inputs.wrap),
        notices,
    })
}

fn compute_habitable_land_km2(inputs: &ChronicleInputs<'_>) -> Result<f64, String> {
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
    let danger_share = match (danger_geoms.is_empty(), region_geoms.is_empty()) {
        (false, false) => match k.union_all(&danger_geoms)? {
            Some(du) => k
                .intersection_areas(&du, &region_geoms)?
                .into_iter()
                .zip(&inputs.natural.regions)
                .map(|(a, r)| (a / (r.area_km2 * 1e6).max(1.)).clamp(0., 1.))
                .collect(),
            None => vec![0.; inputs.natural.regions.len()],
        },
        _ => vec![0.; inputs.natural.regions.len()],
    };
    Ok(inputs
        .natural
        .regions
        .iter()
        .enumerate()
        .filter(|(i, r)| {
            r.character.relief != Relief::Ice
                && r.character.warmth != Warmth::Polar
                && danger_share[*i] < 0.5
        })
        .map(|(_, r)| r.area_km2)
        .sum())
}

struct AuthoredSpot {
    at: Point,
    landmass: Option<u32>,
    island: bool,
    region: Option<u32>,
}

fn extract_authored(
    env: &SpatialEnv<'_>,
    controls: &ChronicleControls,
    raw: &mut Vec<CandidateLocus>,
    notices: &mut BTreeMap<Id, String>,
) -> Result<(), String> {
    for req in &controls.requests {
        let Some(spot) = resolve_authored_spot(env, req)? else {
            notices.insert(
                req.id,
                "Authored settlement lies in water or ice with no dry shore in range".into(),
            );
            continue;
        };
        raw.push(CandidateLocus {
            id: req.id,
            at: spot.at,
            primary: LocusKind::Authored,
            tags: vec![LocusKind::Authored],
            region: spot.region,
            landmass: spot.landmass,
            island: spot.island,
            partner: None,
            reach: None,
            commodity: None,
            crafts: vec![],
            quality: 1.0,
            causes: vec![PlaceCause {
                kind: "authored".into(),
                feature_id: Some(req.id),
                era: Some(Era::Homelands),
                detail: format!("Authored settlement '{}'", req.name),
            }],
            authored: Some(req.clone()),
        });
    }
    Ok(())
}

fn resolve_authored_spot(
    env: &SpatialEnv<'_>,
    req: &SettlementRequest,
) -> Result<Option<AuthoredSpot>, String> {
    let at = req.center;
    let (landmass, island) = env.locate_landmass(at)?;
    let region = env.locate_region(at)?;
    let on_ice = region
        .is_some_and(|r| env.inputs.natural.regions[r as usize].character.relief == Relief::Ice);
    let on_land = env.land_geoms.is_empty() || env.point_on_land(at)?;
    if on_land && landmass.is_some() && !on_ice && (env.inputs.height)(at)? >= 0. {
        return Ok(Some(AuthoredSpot {
            at,
            landmass,
            island,
            region,
        }));
    }
    let search = req.radius_m.max(WALK_DAY_M);
    let Some((snapped, sn_lm, sn_isl)) = snap_to_dry_land(env, at, search)? else {
        return Ok(None);
    };
    Ok(Some(AuthoredSpot {
        at: snapped,
        landmass: Some(sn_lm),
        island: sn_isl,
        region: env.locate_region(snapped)?,
    }))
}

fn extract_doors(env: &SpatialEnv<'_>, raw: &mut Vec<CandidateLocus>) -> Result<(), String> {
    for (_, product) in env.inputs.magic.crafts() {
        for tear in &product.tears {
            let Some(partner) = tear.partner else {
                continue;
            };
            let (lm, island) = env.locate_landmass(tear.point)?;
            if lm.is_none() {
                continue;
            }
            raw.push(CandidateLocus {
                id: env.next_id("chronicle-door", &tear.id.to_string()),
                at: tear.point,
                primary: LocusKind::VeilDoor,
                tags: vec![LocusKind::VeilDoor],
                region: env.locate_region(tear.point)?,
                landmass: lm,
                island,
                partner: Some(env.next_id("chronicle-door", &partner.to_string())),
                reach: None,
                commodity: None,
                crafts: vec![Craft::Veil],
                quality: 1.0,
                causes: vec![PlaceCause {
                    kind: "veil-door".into(),
                    feature_id: Some(tear.id),
                    era: None,
                    detail: "Paired Veil tear linking distant lands".into(),
                }],
                authored: None,
            });
        }
    }
    Ok(())
}

fn extract_straits(env: &SpatialEnv<'_>, raw: &mut Vec<CandidateLocus>) -> Result<(), String> {
    for a in 0..env.land_geoms.len() {
        if env.land_areas_km2[a] < 5_000. {
            continue;
        }
        for b in (a + 1)..env.land_geoms.len() {
            try_add_strait_pair(env, &env.land_bounds, a, b, raw)?;
        }
    }
    Ok(())
}

fn try_add_strait_pair(
    env: &SpatialEnv<'_>,
    bounds: &[Bounds],
    a: usize,
    b: usize,
    raw: &mut Vec<CandidateLocus>,
) -> Result<(), String> {
    if env.land_areas_km2[b] < 5_000. || !boxes_within(bounds[a], bounds[b], STRAIT_MAX_M) {
        return Ok(());
    }
    let k = env.inputs.kernel;
    let d = k.distance(&env.land_geoms[a], &env.land_geoms[b])?;
    if d <= 1. || d > STRAIT_MAX_M {
        return Ok(());
    }
    let [pa, pb] = k.nearest_points(&env.land_geoms[a], &env.land_geoms[b])?;
    let key = format!(
        "{}-{}",
        env.inputs.continents.land[a].id, env.inputs.continents.land[b].id
    );
    let id_a = env.next_id("chronicle-strait-a", &key);
    let id_b = env.next_id("chronicle-strait-b", &key);
    let quality = (1. - d / STRAIT_MAX_M).clamp(0.2, 1.0);
    for (id, partner, at, lm_idx) in [(id_a, id_b, xy(pa), a), (id_b, id_a, xy(pb), b)] {
        raw.push(CandidateLocus {
            id,
            at,
            primary: LocusKind::Strait,
            tags: vec![LocusKind::Strait],
            region: env.locate_region(at)?,
            landmass: Some(lm_idx as u32),
            island: env.land_areas_km2[lm_idx] <= ISLAND_MAX_KM2,
            partner: Some(partner),
            reach: None,
            commodity: None,
            crafts: vec![],
            quality,
            causes: vec![PlaceCause {
                kind: "strait".into(),
                feature_id: Some(env.inputs.continents.land[lm_idx].id),
                era: None,
                detail: format!("Narrow strait ({:.0} km crossing)", d / 1_000.),
            }],
            authored: None,
        });
    }
    Ok(())
}

fn point_in_bounds(p: Point, b: Bounds) -> bool {
    p[0] >= b.0 && p[0] <= b.2 && p[1] >= b.1 && p[1] <= b.3
}

fn boxes_within(ba: Bounds, bb: Bounds, margin: f64) -> bool {
    !(ba.2 + margin < bb.0 || bb.2 + margin < ba.0 || ba.3 + margin < bb.1 || bb.3 + margin < ba.1)
}

fn extract_rivers(env: &SpatialEnv<'_>, raw: &mut Vec<CandidateLocus>) -> Result<(), String> {
    let navigable: BTreeMap<Id, usize> = env
        .inputs
        .water
        .reaches
        .iter()
        .enumerate()
        .filter(|(_, r)| r.depth_m >= NAVIGABLE_DEPTH_M)
        .map(|(i, r)| (r.id, i))
        .collect();
    let mut incoming: BTreeMap<Id, usize> = BTreeMap::new();
    for (&rid, &idx) in &navigable {
        let r = &env.inputs.water.reaches[idx];
        if let Some(down) = r.downstream.filter(|d| navigable.contains_key(d)) {
            *incoming.entry(down).or_default() += 1;
        }
        let sea_mouth = r.downstream.is_none()
            && matches!(r.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea);
        if sea_mouth {
            push_river_locus(
                env,
                rid,
                r.outlet.position,
                LocusKind::RiverMouth,
                r.depth_m,
                raw,
            )?;
        }
    }
    for (down_id, count) in incoming {
        if count < 2 {
            continue;
        }
        let down = &env.inputs.water.reaches[navigable[&down_id]];
        let at = crate::spatial::trace_paths(&down.geometry)
            .first()
            .and_then(|p| p.first().copied())
            .map(xy)
            .unwrap_or(down.outlet.position);
        push_river_locus(
            env,
            down_id,
            at,
            LocusKind::RiverConfluence,
            down.depth_m,
            raw,
        )?;
    }
    Ok(())
}

fn push_river_locus(
    env: &SpatialEnv<'_>,
    rid: Id,
    at: Point,
    kind: LocusKind,
    depth_m: f64,
    raw: &mut Vec<CandidateLocus>,
) -> Result<(), String> {
    let (lm, island) = env.locate_landmass(at)?;
    let (tag, detail) = if kind == LocusKind::RiverMouth {
        (
            "chronicle-mouth",
            format!("Navigable river mouth ({depth_m:.1} m deep)"),
        )
    } else {
        (
            "chronicle-confluence",
            "Confluence of navigable rivers".into(),
        )
    };
    raw.push(CandidateLocus {
        id: env.next_id(tag, &rid.to_string()),
        at,
        primary: kind,
        tags: vec![kind],
        region: env.locate_region(at)?,
        landmass: lm,
        island,
        partner: None,
        reach: Some(rid),
        commodity: None,
        crafts: vec![],
        quality: (depth_m / 6.0).clamp(0.3, 1.0),
        causes: vec![PlaceCause {
            kind: kind.label().into(),
            feature_id: Some(rid),
            era: None,
            detail,
        }],
        authored: None,
    });
    Ok(())
}

fn extract_harbours(env: &SpatialEnv<'_>, raw: &mut Vec<CandidateLocus>) -> Result<(), String> {
    if env.land_geoms.is_empty() {
        return Ok(());
    }
    for (ri, r) in env.inputs.natural.regions.iter().enumerate() {
        if r.conditions.coast_km <= 0. || r.character.relief == Relief::Ice {
            continue;
        }
        let Some((at, enclosure)) = best_region_bay(env, &r.geometry)? else {
            continue;
        };
        let (lm, island) = env.locate_landmass(at)?;
        raw.push(CandidateLocus {
            id: env.next_id("chronicle-harbour", &r.id.to_string()),
            at,
            primary: LocusKind::NaturalHarbour,
            tags: vec![LocusKind::NaturalHarbour],
            region: Some(ri as u32),
            landmass: lm,
            island,
            partner: None,
            reach: None,
            commodity: None,
            crafts: vec![],
            quality: enclosure,
            causes: vec![PlaceCause {
                kind: "natural-harbour".into(),
                feature_id: Some(r.id),
                era: None,
                detail: format!("Sheltered coastal bay ({:.0}% enclosed)", enclosure * 100.),
            }],
            authored: None,
        });
    }
    Ok(())
}

fn best_region_bay(
    env: &SpatialEnv<'_>,
    region_geom: &Geometry,
) -> Result<Option<(Point, f64)>, String> {
    let Some(boundary) = env.inputs.kernel.boundary(region_geom)? else {
        return Ok(None);
    };
    let samples = sample_boundary_points(&boundary);
    let mut best: Option<(Point, f64)> = None;
    for p in samples {
        let enc = bay_enclosure(env, p)?;
        if (HARBOUR_ENCLOSURE..=0.88).contains(&enc) && best.is_none_or(|b| enc > b.1) {
            best = Some((p, enc));
        }
    }
    Ok(best)
}

fn sample_boundary_points(boundary: &Geometry) -> Vec<Point> {
    let paths = crate::spatial::trace_paths(boundary);
    let mut all = vec![];
    for path in paths {
        let mut accum = HARBOUR_STEP_M;
        let mut prev: Option<Point> = None;
        for pos in path {
            let cur = xy(pos);
            if let Some(p) = prev {
                accum += (cur[0] - p[0]).hypot(cur[1] - p[1]);
            }
            if accum >= HARBOUR_STEP_M {
                all.push(cur);
                accum = 0.;
            }
            prev = Some(cur);
        }
    }
    if all.len() <= 48 {
        return all;
    }
    let step = (all.len() as f64) / 48.;
    (0..48)
        .map(|i| all[((i as f64 + 0.5) * step) as usize % all.len()])
        .collect()
}

fn extract_passes(env: &SpatialEnv<'_>, raw: &mut Vec<CandidateLocus>) -> Result<(), String> {
    for (li, link) in env.inputs.natural.links.iter().enumerate() {
        let ra = &env.inputs.natural.regions[link.a as usize];
        let rb = &env.inputs.natural.regions[link.b as usize];
        let is_high = |r: Relief| matches!(r, Relief::Mountain | Relief::Upland);
        let crosses_high = is_high(ra.character.relief) != is_high(rb.character.relief)
            || (ra.character.relief == Relief::Mountain && rb.character.relief == Relief::Mountain);
        let icy = ra.character.relief == Relief::Ice || rb.character.relief == Relief::Ice;
        if link.edge != crate::ecology::Edge::Landform || !crosses_high || icy || link.pass_m < 0. {
            continue;
        }
        let (lm, island) = env.locate_landmass(link.pass)?;
        raw.push(CandidateLocus {
            id: env.next_id("chronicle-pass", &format!("{}-{}-{li}", ra.id, rb.id)),
            at: link.pass,
            primary: LocusKind::Pass,
            tags: vec![LocusKind::Pass],
            region: env.locate_region(link.pass)?.or(Some(link.a)),
            landmass: lm,
            island,
            partner: None,
            reach: None,
            commodity: None,
            crafts: vec![],
            quality: 0.7,
            causes: vec![PlaceCause {
                kind: "mountain-pass".into(),
                feature_id: Some(ra.id),
                era: None,
                detail: format!("Landform pass at {:.0} m elevation", link.pass_m),
            }],
            authored: None,
        });
    }
    Ok(())
}

fn extract_resources(env: &SpatialEnv<'_>, raw: &mut Vec<CandidateLocus>) -> Result<(), String> {
    let k = env.inputs.kernel;
    let mut best_mineral: BTreeMap<u32, (usize, f64)> = BTreeMap::new();
    for (si, site) in env.inputs.resources.sites.iter().enumerate() {
        if matches!(site.kind, ResourceKind::MineralVein | ResourceKind::Placer)
            && site.commodity.is_some_and(|c| c.item().far_carried)
        {
            let at = xy(k.interior_position(&site.geometry)?);
            if let Some(reg) = env.locate_region(at)? {
                let score = site.grade * site.access.max(0.25);
                if best_mineral.get(&reg).is_none_or(|&(_, b)| score > b) {
                    best_mineral.insert(reg, (si, score));
                }
            }
        } else if site.kind == ResourceKind::Spring {
            try_add_arid_spring(env, site, raw)?;
        }
    }
    for (reg, (si, score)) in best_mineral {
        let site = &env.inputs.resources.sites[si];
        let at = xy(k.interior_position(&site.geometry)?);
        let (lm, island) = env.locate_landmass(at)?;
        raw.push(CandidateLocus {
            id: env.next_id("chronicle-mineral", &site.id.to_string()),
            at,
            primary: LocusKind::MineralProvince,
            tags: vec![LocusKind::MineralProvince],
            region: Some(reg),
            landmass: lm,
            island,
            partner: None,
            reach: None,
            commodity: site.commodity,
            crafts: vec![],
            quality: score.clamp(0.2, 1.0),
            causes: vec![PlaceCause {
                kind: "mineral-province".into(),
                feature_id: Some(site.id),
                era: None,
                detail: format!(
                    "Far-carried {} district",
                    site.commodity.map_or("ore", |c| c.item().entry.name)
                ),
            }],
            authored: None,
        });
    }
    Ok(())
}

fn try_add_arid_spring(
    env: &SpatialEnv<'_>,
    site: &crate::ecology::ResourceSite,
    raw: &mut Vec<CandidateLocus>,
) -> Result<(), String> {
    let at = xy(env.inputs.kernel.interior_position(&site.geometry)?);
    let Some(reg) = env.locate_region(at)? else {
        return Ok(());
    };
    if matches!(
        env.inputs.natural.regions[reg as usize].character.wetness,
        crate::ecology::Wetness::Humid
    ) {
        return Ok(());
    }
    let (lm, island) = env.locate_landmass(at)?;
    raw.push(CandidateLocus {
        id: env.next_id("chronicle-spring", &site.id.to_string()),
        at,
        primary: LocusKind::OasisSpring,
        tags: vec![LocusKind::OasisSpring],
        region: Some(reg),
        landmass: lm,
        island,
        partner: None,
        reach: None,
        commodity: None,
        crafts: vec![],
        quality: site.grade.clamp(0.3, 1.0),
        causes: vec![PlaceCause {
            kind: "oasis-spring".into(),
            feature_id: Some(site.id),
            era: None,
            detail: "Perennial spring in dry country".into(),
        }],
        authored: None,
    });
    Ok(())
}

fn extract_crafts(
    env: &SpatialEnv<'_>,
    raw: &mut Vec<CandidateLocus>,
) -> Result<Vec<(Craft, Geometry)>, String> {
    let k = env.inputs.kernel;
    let mut by_craft: BTreeMap<Craft, Vec<Geometry>> = BTreeMap::new();
    for ls in env.inputs.magic.landscapes() {
        let craft = ls.craft();
        if matches!(
            ls.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        ) {
            by_craft.entry(craft).or_default().push(ls.geometry.clone());
        }
        try_add_craft_heart(env, ls, raw)?;
    }
    let mut unions = vec![];
    for (c, gs) in by_craft {
        if let Some(u) = k.union_all(&gs)?.and_then(polygonal_only) {
            unions.push((c, u));
        }
    }
    extract_three_craft_overlaps(env, &unions, raw)?;
    Ok(unions)
}

fn try_add_craft_heart(
    env: &SpatialEnv<'_>,
    ls: &crate::crafts::Landscape,
    raw: &mut Vec<CandidateLocus>,
) -> Result<(), String> {
    let kind = match ls.kind {
        LandscapeKind::ActiveVein | LandscapeKind::EmberGround => LocusKind::FireVein,
        LandscapeKind::Deepwood | LandscapeKind::OasisChain => LocusKind::GreenwoodHeart,
        LandscapeKind::SaltPan | LandscapeKind::GlassFlat => LocusKind::SaltBasin,
        _ => return Ok(()),
    };
    let at = xy(env.inputs.kernel.interior_position(&ls.geometry)?);
    let (lm, island) = env.locate_landmass(at)?;
    if lm.is_none() {
        return Ok(());
    }
    raw.push(CandidateLocus {
        id: env.next_id("chronicle-craft", &ls.id.to_string()),
        at,
        primary: kind,
        tags: vec![kind],
        region: env.locate_region(at)?,
        landmass: lm,
        island,
        partner: None,
        reach: None,
        commodity: None,
        crafts: vec![ls.craft()],
        quality: ls.strength.clamp(0.25, 1.0),
        causes: vec![PlaceCause {
            kind: kind.label().into(),
            feature_id: Some(ls.id),
            era: None,
            detail: format!("{} landscape heart", kind.label()),
        }],
        authored: None,
    });
    Ok(())
}

fn extract_three_craft_overlaps(
    env: &SpatialEnv<'_>,
    unions: &[(Craft, Geometry)],
    raw: &mut Vec<CandidateLocus>,
) -> Result<(), String> {
    let k = env.inputs.kernel;
    let bounds: Vec<Bounds> = unions
        .iter()
        .map(|(_, g)| k.bounds(g))
        .collect::<Result<_, _>>()?;
    for i in 0..unions.len() {
        for j in (i + 1)..unions.len() {
            if !boxes_within(bounds[i], bounds[j], 0.) {
                continue;
            }
            let Some(ij) = k
                .overlay(&unions[i].1, &unions[j].1, Overlay::Intersection)?
                .and_then(polygonal_only)
            else {
                continue;
            };
            if k.area(&ij)? <= 1. {
                continue;
            }
            let ij_bounds = k.bounds(&ij)?;
            add_triple_overlaps(env, unions, &bounds, i, j, &ij, ij_bounds, raw)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_triple_overlaps(
    env: &SpatialEnv<'_>,
    unions: &[(Craft, Geometry)],
    bounds: &[Bounds],
    i: usize,
    j: usize,
    ij: &Geometry,
    ij_bounds: Bounds,
    raw: &mut Vec<CandidateLocus>,
) -> Result<(), String> {
    let k = env.inputs.kernel;
    for m in (j + 1)..unions.len() {
        if !boxes_within(ij_bounds, bounds[m], 0.) {
            continue;
        }
        let Some(ijk) = k
            .overlay(ij, &unions[m].1, Overlay::Intersection)?
            .and_then(polygonal_only)
        else {
            continue;
        };
        if k.area(&ijk)? <= 1. {
            continue;
        }
        let at = xy(k.interior_position(&ijk)?);
        let (lm, island) = env.locate_landmass(at)?;
        if lm.is_none() {
            continue;
        }
        let crafts = vec![unions[i].0, unions[j].0, unions[m].0];
        let key = format!(
            "{:?}-{:?}-{:?}-{:.0}-{:.0}",
            crafts[0], crafts[1], crafts[2], at[0], at[1]
        );
        raw.push(CandidateLocus {
            id: env.next_id("chronicle-confluence-craft", &key),
            at,
            primary: LocusKind::CraftConfluence,
            tags: vec![LocusKind::CraftConfluence],
            region: env.locate_region(at)?,
            landmass: lm,
            island,
            partner: None,
            reach: None,
            commodity: None,
            crafts,
            quality: 1.0,
            causes: vec![PlaceCause {
                kind: "craft-confluence".into(),
                feature_id: None,
                era: None,
                detail: "Three magical crafts overlap here".into(),
            }],
            authored: None,
        });
    }
    Ok(())
}

fn polygonal_only(g: Geometry) -> Option<Geometry> {
    let mut polys = vec![];
    collect_polygons(g, &mut polys);
    match polys.len() {
        0 => None,
        1 => Some(Geometry::Polygon {
            coordinates: polys.pop().unwrap(),
        }),
        _ => Some(Geometry::MultiPolygon { coordinates: polys }),
    }
}

fn collect_polygons(g: Geometry, out: &mut Vec<Vec<Vec<Position>>>) {
    match g {
        Geometry::Polygon { coordinates } => out.push(coordinates),
        Geometry::MultiPolygon { coordinates } => out.extend(coordinates),
        Geometry::GeometryCollection { geometries } => {
            for part in geometries {
                collect_polygons(part, out);
            }
        }
        _ => {}
    }
}

fn extract_region_hearts(
    env: &SpatialEnv<'_>,
    raw: &mut Vec<CandidateLocus>,
) -> Result<(), String> {
    let covered: BTreeSet<u32> = raw.iter().filter_map(|l| l.region).collect();
    for (ri, r) in env.inputs.natural.regions.iter().enumerate() {
        let ri_u32 = ri as u32;
        if covered.contains(&ri_u32) || r.character.relief == Relief::Ice {
            continue;
        }
        let (lm, island) = env.locate_landmass(r.conditions.valley)?;
        if lm.is_none() {
            continue;
        }
        raw.push(CandidateLocus {
            id: env.next_id("chronicle-region-heart", &r.id.to_string()),
            at: r.conditions.valley,
            primary: LocusKind::RegionHeart,
            tags: vec![LocusKind::RegionHeart],
            region: Some(ri_u32),
            landmass: lm,
            island,
            partner: None,
            reach: None,
            commodity: None,
            crafts: vec![],
            quality: 0.4,
            causes: vec![PlaceCause {
                kind: "region-heart".into(),
                feature_id: Some(r.id),
                era: None,
                detail: "Valley heart of a habitable natural region".into(),
            }],
            authored: None,
        });
    }
    Ok(())
}

fn attach_craft_presence(
    k: &dyn SpatialKernel,
    craft_unions: &[(Craft, Geometry)],
    raw: &mut [CandidateLocus],
) -> Result<(), String> {
    for (craft, union_geom) in craft_unions {
        let bounds = k.bounds(union_geom)?;
        k.with_point_coverage(union_geom, &mut |covers| {
            for locus in raw.iter_mut() {
                if !locus.crafts.contains(craft)
                    && point_in_bounds(locus.at, bounds)
                    && covers(Position::XY(locus.at))?
                {
                    locus.crafts.push(*craft);
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn merge_same_landmass(mut raw: Vec<CandidateLocus>, wrap: Option<f64>) -> Vec<CandidateLocus> {
    raw.sort_by_key(|a| (a.primary, a.id));
    let mut kept: Vec<CandidateLocus> = Vec::with_capacity(raw.len());
    let mut remapped: BTreeMap<Id, Id> = BTreeMap::new();

    for cand in raw {
        let target = kept.iter().position(|existing| {
            existing.landmass.is_some()
                && existing.landmass == cand.landmass
                && existing.partner != Some(cand.id)
                && dist_m(existing.at, cand.at, wrap) <= WALK_DAY_M
        });
        if let Some(idx) = target {
            remapped.insert(cand.id, kept[idx].id);
            merge_locus_into(&mut kept[idx], cand);
        } else {
            remapped.insert(cand.id, cand.id);
            kept.push(cand);
        }
    }
    for locus in &mut kept {
        if let Some(mapped) = locus.partner.and_then(|p| remapped.get(&p).copied()) {
            locus.partner = (mapped != locus.id).then_some(mapped);
        }
    }
    kept
}

fn merge_locus_into(host: &mut CandidateLocus, cand: CandidateLocus) {
    for tag in cand.tags {
        if !host.tags.contains(&tag) {
            host.tags.push(tag);
        }
    }
    for craft in cand.crafts {
        if !host.crafts.contains(&craft) {
            host.crafts.push(craft);
        }
    }
    host.partner = host.partner.or(cand.partner);
    host.reach = host.reach.or(cand.reach);
    host.commodity = host.commodity.or(cand.commodity);
    host.authored = host.authored.take().or(cand.authored);
    host.quality = host.quality.max(cand.quality);
    host.causes.extend(cand.causes);
}

fn bay_enclosure(env: &SpatialEnv<'_>, p: Point) -> Result<f64, String> {
    let mut hits = 0usize;
    for i in 0..12 {
        let a = (i as f64) * std::f64::consts::TAU / 12.;
        let probe = [
            p[0] + HARBOUR_PROBE_M * a.cos(),
            p[1] + HARBOUR_PROBE_M * a.sin(),
        ];
        if env.point_on_land(probe)? {
            hits += 1;
        }
    }
    Ok(hits as f64 / 12.)
}

fn ensure_raw_loci_on_dry_land(
    env: &SpatialEnv<'_>,
    raw: &mut Vec<CandidateLocus>,
) -> Result<(), String> {
    if env.land_geoms.is_empty() {
        return Ok(());
    }
    let mut kept = Vec::with_capacity(raw.len());
    for mut locus in raw.drain(..) {
        if locus.authored.is_some() || env.point_on_land(locus.at)? {
            kept.push(locus);
        } else if let Some((snapped, lm, isl)) = snap_to_dry_land(env, locus.at, WALK_DAY_M)? {
            locus.at = snapped;
            locus.landmass = Some(lm);
            locus.island = isl;
            locus.region = env.locate_region(snapped)?;
            kept.push(locus);
        }
    }
    *raw = kept;
    Ok(())
}

fn snap_to_dry_land(
    env: &SpatialEnv<'_>,
    at: Point,
    max_m: f64,
) -> Result<Option<(Point, u32, bool)>, String> {
    let pt = geom_point(at);
    let mut best: Option<(Point, u32, bool, f64)> = None;
    for (i, g) in env.land_geoms.iter().enumerate() {
        let d = env.inputs.kernel.distance(&pt, g)?;
        if d > max_m {
            continue;
        }
        let [_, on_land] = env.inputs.kernel.nearest_points(&pt, g)?;
        let mut candidate = xy(on_land);
        let step = (candidate[0] - at[0]).hypot(candidate[1] - at[1]);
        if step > 1. {
            let nudged = [
                candidate[0] + (candidate[0] - at[0]) / step * 250.,
                candidate[1] + (candidate[1] - at[1]) / step * 250.,
            ];
            if env.point_on_land(nudged)? && (env.inputs.height)(nudged)? >= 0. {
                candidate = nudged;
            }
        }
        if env.point_on_land(candidate)?
            && (env.inputs.height)(candidate)? >= 0.
            && best.is_none_or(|b| d < b.3)
        {
            best = Some((
                candidate,
                i as u32,
                env.land_areas_km2[i] <= ISLAND_MAX_KM2,
                d,
            ));
        }
    }
    Ok(best.map(|(p, lm, isl, _)| (p, lm, isl)))
}
