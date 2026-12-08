//! K5: Blended cultures at trade hubs, overlapping causal ranges (open-border frontiers,
//! conquered/overrun substrates, trade diasporas), and coastal/river/door common tongues.
use super::chronicle::ActivatedPlace;
use super::*;

struct BlendCtx<'a> {
    inputs: &'a CultureInputs<'a>,
    reader: &'a GroundReader<'a>,
    land_mask: std::rc::Rc<dyn atlas_map::spatial::AreaMask>,
    controls: &'a CultureControls,
    trade_segs: Vec<(Bounds, Point, Point)>,
    detail: Option<crate::detail::DetailMap>,
    mesh_m: f64,
}

pub(super) fn build_blends_ranges_tongues(
    inputs: &CultureInputs<'_>,
    reader: &GroundReader<'_>,
    land_union: &Geometry,
    controls: &CultureControls,
    _draw: Chance,
    out: &mut Cultures,
) -> Result<(), String> {
    let ctx = BlendCtx {
        inputs,
        reader,
        land_mask: inputs.kernel.prepare_area(land_union)?,
        controls,
        trade_segs: collect_chronicle_trade_segs(inputs),
        detail: inputs.terrain.map(crate::elevation::Terrain::detail),
        mesh_m: effective_mesh_m(inputs),
    };
    build_hub_blends_and_tongues(&ctx, out)?;
    build_frontier_ranges(&ctx, reader, out)?;
    build_substrate_ranges(&ctx, out)?;
    Ok(())
}

fn collect_chronicle_trade_segs(inputs: &CultureInputs<'_>) -> Vec<(Bounds, Point, Point)> {
    let mut segs = vec![];
    let Some(chron) = inputs.chronicle else {
        return segs;
    };
    for corr in &chron.corridors {
        for w in corr.waypoints.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (b[0] - a[0]).abs() <= 450_000. {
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
        }
    }
    segs
}

fn terrain_halo(
    ctx: &BlendCtx<'_>,
    origin: Point,
    budget_m: f64,
    edge: &FormEdge<'_>,
) -> Result<Option<Geometry>, String> {
    let step_m = (ctx.mesh_m * 0.45).max(3_500.);
    let reach = |dir: Point| {
        ctx.reader
            .march_ray(origin, dir, budget_m, step_m, &|g, pt| {
                let mut cost = 1.0 + 4.8 * g.slope;
                if g.relief == Relief::Mountain {
                    cost *= 2.35;
                } else if g.relief == Relief::Upland {
                    cost *= 1.42;
                }
                if g.moisture < 0.18 {
                    cost *= 1.65;
                }
                let water_pull = g.river_access.max(g.shore * 0.85);
                if water_pull > 0.1 {
                    cost /= 1.0 + 0.55 * water_pull;
                }
                if near_trade_seg(&ctx.trade_segs, pt, 32_000.) {
                    cost *= 0.68;
                }
                cost.max(0.42)
            })
    };
    forming::halo(ctx.inputs.kernel, origin, &reach, edge)
}

fn near_trade_seg(segs: &[(Bounds, Point, Point)], p: Point, band: f64) -> bool {
    let r2 = band * band;
    segs.iter().any(|&(b, a, c)| {
        if p[0] < b.0 - band || p[0] > b.2 + band || p[1] < b.1 - band || p[1] > b.3 + band {
            return false;
        }
        let (dx, dy) = (c[0] - a[0], c[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0. {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
        } else {
            0.
        };
        (p[0] - (a[0] + t * dx)).powi(2) + (p[1] - (a[1] + t * dy)).powi(2) <= r2
    })
}

fn build_hub_blends_and_tongues(ctx: &BlendCtx<'_>, out: &mut Cultures) -> Result<(), String> {
    let Some(chron) = ctx.inputs.chronicle else {
        return Ok(());
    };
    for place in &chron.places {
        if !place.is_trade_hub() {
            continue;
        }
        let shares = hub_culture_shares(ctx.inputs, out, place, ctx.controls)?;
        if shares.len() < 2 {
            continue;
        }
        let qualifies = shares[0].1 <= BLEND_MAX_SINGLE_SHARE
            && shares
                .iter()
                .filter(|(_, s)| *s >= BLEND_MIN_PARTNER_SHARE)
                .count()
                >= 2;
        if qualifies {
            crystallize_blend(ctx, place, &shares, out)?;
        }
        if matches!(
            place.primary_role,
            PlaceRole::Entrepot | PlaceRole::DoorPort
        ) {
            add_common_tongue(ctx, place, &shares, out)?;
        }
    }
    Ok(())
}

fn hub_culture_shares(
    inputs: &CultureInputs<'_>,
    out: &Cultures,
    place: &ActivatedPlace,
    controls: &CultureControls,
) -> Result<Vec<(Id, f64)>, String> {
    let k = inputs.kernel;
    let pt = point(place.at);
    let contact_scale = 0.4 + 1.2 * controls.contact;
    let presence = place.effective_presence();
    let mut raw: Vec<(Id, f64)> = vec![];
    for land in &out.lands {
        let Some(f) = out.get_folk(land.culture) else {
            continue;
        };
        if !f.blended_from.is_empty() {
            continue;
        }
        let pres_share: f64 = presence
            .iter()
            .filter(|pr| pr.people == f.id)
            .map(|pr| pr.share)
            .sum();
        let listed = pres_share > 0. || place.peoples.contains(&f.id);
        let d_land = k.distance(&pt, &land.geometry)?;
        let d_orig = dist_wrap(f.origin, place.at, inputs.wrap);
        let mut dist = d_land.min(d_orig);
        if listed {
            dist = dist.min(TRADE_HORIZON_M * 0.35);
        }
        if !listed && dist > TRADE_HORIZON_M {
            continue;
        }
        let pres_boost = if pres_share > 0. {
            0.7 + 0.8 * pres_share
        } else {
            1.0
        };
        let w = (0.25 + 0.75 * f.openness)
            * contact_scale
            * pres_boost
            * (-dist / (TRADE_HORIZON_M * 0.5)).exp();
        if w > 1e-6 {
            raw.push((f.id, w));
        }
    }
    let sum: f64 = raw.iter().map(|(_, w)| *w).sum();
    if sum <= 0. {
        return Ok(vec![]);
    }
    raw.iter_mut().for_each(|(_, w)| *w /= sum);
    raw.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Ok(raw)
}

fn crystallize_blend(
    ctx: &BlendCtx<'_>,
    place: &ActivatedPlace,
    shares: &[(Id, f64)],
    out: &mut Cultures,
) -> Result<(), String> {
    let k = ctx.inputs.kernel;
    let edge = capped_edge(
        ctx.inputs.seed ^ (place.id.0 as u64),
        "blended hub",
        HUB_BLEND_RADIUS_M,
        ctx.mesh_m,
        ctx.detail.as_ref(),
    );
    let Some(halo) = terrain_halo(ctx, place.at, HUB_BLEND_RADIUS_M, &edge)? else {
        return Ok(());
    };
    let Some(geom) = ctx.land_mask.intersection(&halo)?.and_then(polygonal_only) else {
        return Ok(());
    };
    let area_km2 = k.area(&geom)? / 1e6;
    if area_km2 < MIN_AREA_KM2 * 0.2 {
        return Ok(());
    }
    let bid = ctx
        .inputs
        .lineage
        .own("blended-culture", &place.id.to_string());
    let Some(primary) = out.get_folk(shares[0].0).cloned() else {
        return Ok(());
    };
    let (ways, openness, voice) = compose_blended_folk(out, shares, place.primary_role, bid);
    out.folk.push(Folk {
        id: bid,
        parent: Some(primary.id),
        rank: FolkRank::People,
        family: primary.family,
        ancestry: primary.ancestry,
        origin: place.at,
        voice,
        ways,
        focus: None,
        name: None,
        branch: primary.branch,
        folk_kind: primary.folk_kind.clone(),
        openness,
        blended_from: shares.to_vec(),
        cause: Some(format!("Blended culture at {:?} hub", place.primary_role)),
        cause_id: Some(place.id),
    });
    out.blends.push(LandExtent {
        culture: bid,
        geometry: geom,
        area_km2,
    });
    add_diaspora_ranges(ctx, place, shares, out)
}

fn compose_blended_folk(
    out: &Cultures,
    shares: &[(Id, f64)],
    role: PlaceRole,
    bid: Id,
) -> (Ways, f64, Voice) {
    let mut livings = [0.; 5];
    let mut urbanism = 0.;
    let mut seafaring = 0.0_f64;
    let mut openness = 0.;
    let mut terraces = false;
    let mut irrigation = false;
    let mut crafts: BTreeMap<Craft, f64> = BTreeMap::new();
    let mut voice_map: BTreeMap<String, f64> = BTreeMap::new();
    let primary = out.get_folk(shares[0].0).unwrap();

    for &(cid, s) in shares {
        let Some(f) = out.get_folk(cid) else { continue };
        for i in 0..5 {
            livings[i] += f.ways.livings[i] * s;
        }
        urbanism += f.ways.urbanism * s;
        seafaring = seafaring.max(f.ways.seafaring);
        openness += f.openness * s;
        terraces |= f.ways.terraces;
        irrigation |= f.ways.irrigation;
        for p in &f.ways.crafts {
            let e = crafts.entry(p.craft).or_insert(0.);
            *e = e.max(p.depth);
        }
        *voice_map.entry(f.voice.culture.clone()).or_insert(0.) += s;
    }
    let lsum: f64 = livings.iter().sum::<f64>().max(1e-9);
    livings.iter_mut().for_each(|v| *v /= lsum);
    let governance = match role {
        PlaceRole::Entrepot | PlaceRole::DoorPort | PlaceRole::ColonialPort => {
            Governance::Merchants
        }
        _ => primary.ways.governance,
    };
    let ways = Ways {
        livings,
        pattern: Pattern::Urban,
        urbanism: (urbanism + 0.25).clamp(0.45, 0.95),
        governance,
        kinship: Kinship::Guild,
        building: primary.ways.building,
        rite: primary.ways.rite,
        crafts: crafts
            .into_iter()
            .map(|(craft, depth)| Practice { craft, depth })
            .collect(),
        terraces,
        irrigation,
        seafaring,
    };
    let voice_shares = normalize_voice_shares(voice_map);
    let voice = Voice::blended(voice_shares, (bid.0 >> 64) as u64);
    (ways, (openness + 0.25).clamp(0.55, 0.95), voice)
}

fn normalize_voice_shares(map: BTreeMap<String, f64>) -> Vec<(String, f64)> {
    let sum: f64 = map.values().sum::<f64>().max(1e-9);
    let mut out: Vec<(String, f64)> = map.into_iter().map(|(k, v)| (k, v / sum)).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

fn add_diaspora_ranges(
    ctx: &BlendCtx<'_>,
    place: &ActivatedPlace,
    shares: &[(Id, f64)],
    out: &mut Cultures,
) -> Result<(), String> {
    let k = ctx.inputs.kernel;
    let contact_scale = 0.4 + 1.2 * ctx.controls.contact;
    for &(cid, share) in shares.iter().skip(1) {
        if share < BLEND_MIN_PARTNER_SHARE * 0.75 {
            continue;
        }
        let Some(f) = out.get_folk(cid) else { continue };
        let radius = HUB_BLEND_RADIUS_M * (0.9 + 0.7 * f.openness) * contact_scale.clamp(0.5, 1.4);
        let edge = capped_edge(
            ctx.inputs.seed ^ (cid.0 as u64),
            "trade diaspora",
            radius * 0.55,
            ctx.mesh_m,
            ctx.detail.as_ref(),
        );
        let Some(halo) = terrain_halo(ctx, place.at, radius, &edge)? else {
            continue;
        };
        let Some(geom) = ctx.land_mask.intersection(&halo)?.and_then(polygonal_only) else {
            continue;
        };
        if k.area(&geom)? / 1e6 < MIN_AREA_KM2 * 0.2 {
            continue;
        }
        let rid = child(place.id, &format!("diaspora-{cid}"));
        out.ranges.push(CultureRange {
            id: rid,
            culture: cid,
            kind: RangeKind::Diaspora,
            strength: (0.22 * f.openness * contact_scale).clamp(0.05, 0.35),
            cause: format!("Trade diaspora at {:?} hub", place.primary_role),
            cause_id: Some(place.id),
            geometry: geom,
        });
    }
    Ok(())
}

fn add_common_tongue(
    ctx: &BlendCtx<'_>,
    place: &ActivatedPlace,
    shares: &[(Id, f64)],
    out: &mut Cultures,
) -> Result<(), String> {
    // Keep nearby trade ports on one regional coastal koiné rather than stacking overlaps.
    if out.common_tongues.iter().any(|ct| {
        ctx.inputs
            .chronicle
            .and_then(|ch| ch.places.iter().find(|p| p.id == ct.hub))
            .is_some_and(|p| dist_wrap(p.at, place.at, ctx.inputs.wrap) < 350_000.)
    }) {
        return Ok(());
    }
    let k = ctx.inputs.kernel;
    let mut voice_map: BTreeMap<String, f64> = BTreeMap::new();
    for &(cid, s) in shares {
        if let Some(f) = out.get_folk(cid) {
            *voice_map.entry(f.voice.culture.clone()).or_insert(0.) += s;
        }
    }
    let voice_shares = normalize_voice_shares(voice_map);
    let ctid = ctx
        .inputs
        .lineage
        .own("common-tongue", &place.id.to_string());
    let voice = Voice::blended(voice_shares, (ctid.0 >> 64) as u64);

    let edge = capped_edge(
        ctx.inputs.seed,
        "common tongue",
        COMMON_TONGUE_WIDTH_M,
        ctx.mesh_m,
        ctx.detail.as_ref(),
    );
    let mut geoms = vec![];
    if let Some(hub_halo) = terrain_halo(ctx, place.at, HUB_BLEND_RADIUS_M * 1.15, &edge)? {
        geoms.push(hub_halo);
    }
    let mut traced_corridors = false;
    if let Some(chron) = ctx.inputs.chronicle {
        let trade_lines: Vec<Vec<Position>> = chron
            .corridors_touching(place.id)
            .filter(|c| c.kind == super::chronicle::CorridorKind::Trade && c.waypoints.len() >= 2)
            .map(|c| c.waypoints.iter().map(|&p| Position::XY(p)).collect())
            .collect();
        if !trade_lines.is_empty() {
            let multi = Geometry::MultiLineString {
                coordinates: trade_lines,
            };
            if let Some(band) = forming::corridor(k, &multi, &|_, _| COMMON_TONGUE_WIDTH_M, &edge)?
            {
                geoms.push(band);
                traced_corridors = true;
            }
        }
    }
    if !traced_corridors {
        if let Some(reach_halo) = terrain_halo(ctx, place.at, 340_000., &edge)? {
            if let Some(local_land) = ctx
                .land_mask
                .intersection(&reach_halo)?
                .and_then(polygonal_only)
            {
                if let Some(coast_band) =
                    forming::shore(k, &local_land, &|_, _| COMMON_TONGUE_WIDTH_M, true, &edge)?
                {
                    geoms.push(coast_band);
                }
            }
        }
    }
    let Some(merged) = union_polygonal(k, &geoms)? else {
        return Ok(());
    };
    let Some(geom) = ctx
        .land_mask
        .intersection(&merged)?
        .and_then(polygonal_only)
    else {
        return Ok(());
    };
    if k.area(&geom)? / 1e6 < MIN_AREA_KM2 * 0.2 {
        return Ok(());
    }
    out.common_tongues.push(CommonTongue {
        id: ctid,
        hub: place.id,
        voice,
        cause: format!("Maritime/river trade koiné from {:?}", place.primary_role),
        geometry: geom,
    });
    Ok(())
}

fn build_frontier_ranges(
    ctx: &BlendCtx<'_>,
    reader: &GroundReader<'_>,
    out: &mut Cultures,
) -> Result<(), String> {
    let k = ctx.inputs.kernel;
    let lands = out.lands.clone();
    let bboxes: Vec<Bounds> = lands
        .iter()
        .map(|l| k.bounds(&l.geometry))
        .collect::<Result<_, _>>()?;
    let pad = ctx.mesh_m * 1.5;

    for i in 0..lands.len() {
        for j in (i + 1)..lands.len() {
            if !boxes_near(bboxes[i], bboxes[j], pad) {
                continue;
            }
            let Some(border) = open_shared_border(
                k,
                reader,
                &lands[i].geometry,
                &lands[j].geometry,
                ctx.mesh_m,
            )?
            else {
                continue;
            };
            emit_frontier_side(ctx, &border, &lands[i], &lands[j], out)?;
            emit_frontier_side(ctx, &border, &lands[j], &lands[i], out)?;
        }
    }
    Ok(())
}

fn boxes_near(a: Bounds, b: Bounds, pad: f64) -> bool {
    a.2 + pad >= b.0 && b.2 + pad >= a.0 && a.3 + pad >= b.1 && b.3 + pad >= a.1
}

fn open_shared_border(
    k: &dyn SpatialKernel,
    reader: &GroundReader<'_>,
    a: &Geometry,
    b: &Geometry,
    mesh_m: f64,
) -> Result<Option<Geometry>, String> {
    let Some(ba) = k.buffer(a, mesh_m * 0.6)? else {
        return Ok(None);
    };
    let Some(rim_b) = k.boundary(b)? else {
        return Ok(None);
    };
    let Some(shared) = k.overlay(&rim_b, &ba, Overlay::Intersection)? else {
        return Ok(None);
    };
    let mut open_segs = vec![];
    for path in crate::spatial::trace_paths(&shared) {
        for w in path.windows(2) {
            let (p0, p1) = (xy(w[0]), xy(w[1]));
            let mid = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
            let g = reader.at(mid)?.unwrap_or_default();
            if !g.hard_unpeopled && g.height_m < 1_200. && g.relief != Relief::Mountain {
                open_segs.push(vec![Position::XY(p0), Position::XY(p1)]);
            }
        }
    }
    if open_segs.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Geometry::MultiLineString {
            coordinates: open_segs,
        }))
    }
}

fn emit_frontier_side(
    ctx: &BlendCtx<'_>,
    border: &Geometry,
    src: &LandExtent,
    dst: &LandExtent,
    out: &mut Cultures,
) -> Result<(), String> {
    let Some(sf) = out.get_folk(src.culture) else {
        return Ok(());
    };
    let contact_scale = 0.4 + 1.2 * ctx.controls.contact;
    let width = FRONTIER_BASE_M * sf.openness * contact_scale;
    if width < ctx.mesh_m * 0.4 {
        return Ok(());
    }
    let k = ctx.inputs.kernel;
    let edge = capped_edge(
        ctx.inputs.seed,
        "frontier range",
        width,
        ctx.mesh_m,
        ctx.detail.as_ref(),
    );
    let Some(band) = forming::corridor(k, border, &|_, _| width, &edge)? else {
        return Ok(());
    };
    let Some(geom) = k
        .overlay(&band, &dst.geometry, Overlay::Intersection)?
        .and_then(polygonal_only)
    else {
        return Ok(());
    };
    if k.area(&geom)? / 1e6 < MIN_AREA_KM2 * 0.2 {
        return Ok(());
    }
    let rid = child(src.culture, &format!("frontier-{}", dst.culture));
    out.ranges.push(CultureRange {
        id: rid,
        culture: src.culture,
        kind: RangeKind::Frontier,
        strength: (0.28 * sf.openness * contact_scale).clamp(0.05, 0.45),
        cause: "Open-border frontier contact".into(),
        cause_id: Some(dst.culture),
        geometry: geom,
    });
    Ok(())
}

fn build_substrate_ranges(ctx: &BlendCtx<'_>, out: &mut Cultures) -> Result<(), String> {
    let k = ctx.inputs.kernel;
    if let Some(fams) = ctx.inputs.families {
        for (oi, (old_idx, exp_idx, geom)) in fams.overrun_areas(k)?.into_iter().enumerate() {
            let Some(old_fam) = fams.families.get(old_idx as usize) else {
                continue;
            };
            let Some(exp_fam) = fams.families.get(exp_idx as usize) else {
                continue;
            };
            let Some(sub_folk_id) =
                folk_for_family(out, old_fam.id, old_fam.homeland, ctx.inputs.wrap)
            else {
                continue;
            };
            let rid = ctx
                .inputs
                .lineage
                .own("substrate-range", &format!("{}-{oi}", old_fam.id));
            out.ranges.push(CultureRange {
                id: rid,
                culture: sub_folk_id,
                kind: RangeKind::Substrate,
                strength: (0.30 * (0.3 + 0.7 * ctx.controls.expansion)).clamp(0.08, 0.45),
                cause: "Overrun language-family substrate".into(),
                cause_id: Some(old_fam.id),
                geometry: geom,
            });
            for f in &mut out.folk {
                if f.family == exp_fam.id && f.voice.substrate.is_none() {
                    f.voice.substrate = Some(old_fam.voice.culture.clone());
                }
            }
        }
    }
    add_conquest_substrates(ctx, out)
}

fn add_conquest_substrates(ctx: &BlendCtx<'_>, out: &mut Cultures) -> Result<(), String> {
    let Some(chron) = ctx.inputs.chronicle else {
        return Ok(());
    };
    let k = ctx.inputs.kernel;
    for place in &chron.places {
        let conquered = place.events.iter().find_map(|ev| match &ev.kind {
            EventKind::Conquered {
                substrate_people, ..
            } => Some(*substrate_people),
            _ => None,
        });
        let Some(sub_opt) = conquered else { continue };
        let Some(sub_id) = sub_opt.filter(|id| out.get_folk(*id).is_some()) else {
            continue;
        };
        let edge = capped_edge(
            ctx.inputs.seed ^ (sub_id.0 as u64),
            "conquest substrate",
            SUBSTRATE_HALO_M,
            ctx.mesh_m,
            ctx.detail.as_ref(),
        );
        let Some(halo) = terrain_halo(ctx, place.at, SUBSTRATE_HALO_M, &edge)? else {
            continue;
        };
        let Some(geom) = ctx.land_mask.intersection(&halo)?.and_then(polygonal_only) else {
            continue;
        };
        if k.area(&geom)? / 1e6 < MIN_AREA_KM2 * 0.2 {
            continue;
        }
        let sub_voice = out.get_folk(sub_id).map(|f| f.voice.culture.clone());
        out.ranges.push(CultureRange {
            id: child(place.id, &format!("conquest-substrate-{sub_id}")),
            culture: sub_id,
            kind: RangeKind::Substrate,
            strength: (0.32 * (0.3 + 0.7 * ctx.controls.expansion)).clamp(0.10, 0.45),
            cause: "Conquered chronicle substrate".into(),
            cause_id: Some(place.id),
            geometry: geom,
        });
        if let (Some(ruler_id), Some(sv)) = (place.primary_people, sub_voice) {
            if ruler_id != sub_id {
                if let Some(rf) = out.folk.iter_mut().find(|f| f.id == ruler_id) {
                    if rf.voice.substrate.is_none() {
                        rf.voice.substrate = Some(sv);
                    }
                }
            }
        }
    }
    Ok(())
}

fn folk_for_family(out: &Cultures, family: Id, homeland: Point, wrap: Option<f64>) -> Option<Id> {
    out.folk
        .iter()
        .find(|f| f.family == family && f.blended_from.is_empty())
        .or_else(|| {
            out.folk
                .iter()
                .filter(|f| f.blended_from.is_empty())
                .min_by(|a, b| {
                    dist_wrap(a.origin, homeland, wrap)
                        .total_cmp(&dist_wrap(b.origin, homeland, wrap))
                })
        })
        .map(|f| f.id)
}
