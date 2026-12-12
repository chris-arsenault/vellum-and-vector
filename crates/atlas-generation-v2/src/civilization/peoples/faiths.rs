//! K5: Grounded ancestral faiths, SacredSeat spreading faiths (crossing cultural borders),
//! syncretic faiths on non-exclusive overlap, and causal-only schisms (spatial strait split
//! or conquered substrate collision).
use super::*;

pub(super) fn build_faiths(
    inputs: &CultureInputs<'_>,
    reader: &GroundReader<'_>,
    land_union: &Geometry,
    controls: &CultureControls,
    draw: Chance,
    out: &mut Cultures,
) -> Result<(), String> {
    add_ancestral_faiths(reader, draw, out)?;
    add_spreading_faiths(inputs, reader, land_union, controls, draw, out)?;
    add_syncretic_faiths(inputs, out)?;
    add_causal_schisms(inputs, out)?;
    Ok(())
}

fn add_ancestral_faiths(
    reader: &GroundReader<'_>,
    draw: Chance,
    out: &mut Cultures,
) -> Result<(), String> {
    let lands = out.lands.clone();
    for (idx, land) in lands.iter().enumerate() {
        let Some(folk) = out.get_folk(land.culture) else {
            continue;
        };
        if !folk.blended_from.is_empty() {
            continue;
        }
        let g = reader.at(folk.origin)?.unwrap_or_default();
        let facts = Devotion::choose_for_ground(&g, draw, idx as f64 + 1.).item();
        let fid = child(folk.id, "ancestral-faith");
        let vow = facts.draws_vow(draw, idx as f64 + 1.);
        out.faiths.push(Faith {
            id: fid,
            parent: None,
            devotion: facts.entry.key,
            origin: folk.origin,
            voice: folk.voice.clone(),
            vow,
            spreading: false,
            name: None,
            exclusiveness: facts.exclusiveness,
            syncretic_of: vec![],
            cause: Some(format!("Ancestral {:?} devotion", facts.entry.key)),
            cause_id: Some(folk.id),
        });
        out.faith_extents.push(FaithExtent {
            faith: fid,
            geometry: land.geometry.clone(),
            area_km2: land.area_km2,
        });
    }
    Ok(())
}

struct SpreadSeed {
    id: Id,
    origin: Point,
    facts: &'static DevotionFacts,
    voice: Voice,
    cause: String,
    cause_id: Option<Id>,
}

fn add_spreading_faiths(
    inputs: &CultureInputs<'_>,
    reader: &GroundReader<'_>,
    land_union: &Geometry,
    controls: &CultureControls,
    draw: Chance,
    out: &mut Cultures,
) -> Result<(), String> {
    if controls.faith_reach <= 0. {
        return Ok(());
    }
    let spread_seeds = gather_spread_seeds(inputs, reader, draw, out)?;
    if spread_seeds.is_empty() {
        return Ok(());
    }
    let mesh_m = effective_mesh_m(inputs);
    let (pace, warp) = culture_swells(inputs, mesh_m);
    let seeds: Vec<Seed> = spread_seeds
        .iter()
        .map(|s| Seed {
            at: s.origin,
            cause: Some(s.id),
            km2: FAITH_BUDGET_BASE_KM2
                * (0.2 + 1.6 * controls.faith_reach)
                * s.facts.spreading_propensity.max(0.35),
            reach_m: CULTURE_REACH_M * (0.4 + 1.4 * controls.faith_reach),
        })
        .collect();
    let ground = FormGround {
        area: land_union,
        parts: &[],
    };
    let detail = inputs.terrain.map(crate::elevation::Terrain::detail);
    let style = Style {
        purpose: "spreading faiths",
        seed: inputs.seed ^ 0x51a7_3d09,
        mesh_m,
        detail: detail.as_ref(),
        sample: &|p| Ok(reader.at(p)?.unwrap_or_default()),
        favour: &|g| {
            if g.hard_unpeopled || g.in_lake {
                0.
            } else {
                (0.52 + 0.34 * g.river_access + 0.26 * g.shore).clamp(0.15, 1.)
            }
        },
        toll: &|a, b| faith_toll(a, b),
        drag: Some(&|g, _| 1.0 + 5.5 * g.slope),
        seeds,
        scattered: None,
        extent: FormExtent::Budget,
        pace,
        warp,
    };
    let places = forming::form(inputs.kernel, &ground, &style)?;
    for (idx, s) in spread_seeds.iter().enumerate() {
        let Some(place) = places.iter().find(|p| p.cause == Some(s.id)) else {
            continue;
        };
        let Some(geom) = polygonal_only(place.geometry.clone()) else {
            continue;
        };
        let area_km2 = inputs.kernel.area(&geom)? / 1e6;
        if area_km2 < MIN_AREA_KM2 * 0.25 {
            continue;
        }
        let vow = s.facts.draws_vow(draw, 700. + idx as f64);
        out.faiths.push(Faith {
            id: s.id,
            parent: None,
            devotion: s.facts.entry.key,
            origin: s.origin,
            voice: s.voice.clone(),
            vow,
            spreading: true,
            name: None,
            exclusiveness: s.facts.exclusiveness,
            syncretic_of: vec![],
            cause: Some(s.cause.clone()),
            cause_id: s.cause_id,
        });
        out.faith_extents.push(FaithExtent {
            faith: s.id,
            geometry: geom,
            area_km2,
        });
    }
    Ok(())
}

fn gather_spread_seeds(
    inputs: &CultureInputs<'_>,
    reader: &GroundReader<'_>,
    draw: Chance,
    out: &Cultures,
) -> Result<Vec<SpreadSeed>, String> {
    let mut seeds = vec![];
    if let Some(chron) = inputs.chronicle {
        for (idx, p) in chron.places.iter().enumerate() {
            let is_sacred =
                p.primary_role == PlaceRole::SacredSeat || p.roles.contains(&PlaceRole::SacredSeat);
            if !is_sacred {
                continue;
            }
            let g = reader.at(p.at)?.unwrap_or_default();
            let facts = Devotion::choose_for_ground(&g, draw, 500. + idx as f64).item();
            let voice = p
                .primary_people
                .and_then(|id| out.get_folk(id))
                .or_else(|| out.folk.first())
                .map_or_else(
                    || Voice::simple(VOICES[0], inputs.seed),
                    |f| f.voice.clone(),
                );
            seeds.push(SpreadSeed {
                id: inputs.lineage.own("spreading-faith", &p.id.to_string()),
                origin: p.at,
                facts,
                voice,
                cause: "Spreading faith from chronicle SacredSeat".into(),
                cause_id: Some(p.id),
            });
        }
        if seeds.is_empty() {
            if let Some(p) = chron.places.iter().max_by_key(|p| p.centrality) {
                let g = reader.at(p.at)?.unwrap_or_default();
                let facts = Devotion::choose_for_ground(&g, draw, 600.).item();
                let voice = p
                    .primary_people
                    .and_then(|id| out.get_folk(id))
                    .or_else(|| out.folk.first())
                    .map_or_else(
                        || Voice::simple(VOICES[0], inputs.seed),
                        |f| f.voice.clone(),
                    );
                seeds.push(SpreadSeed {
                    id: inputs.lineage.own("spreading-faith", &p.id.to_string()),
                    origin: p.at,
                    facts,
                    voice,
                    cause: "Spreading faith from central chronicle seat".into(),
                    cause_id: Some(p.id),
                });
            }
        }
    }
    if seeds.is_empty() {
        if let Some(f) = out.folk.iter().find(|f| f.blended_from.is_empty()) {
            let g = reader.at(f.origin)?.unwrap_or_default();
            let facts = Devotion::choose_for_ground(&g, draw, 650.).item();
            seeds.push(SpreadSeed {
                id: child(f.id, "spreading-faith"),
                origin: f.origin,
                facts,
                voice: f.voice.clone(),
                cause: "Spreading faith from founding homeland".into(),
                cause_id: Some(f.id),
            });
        }
    }
    Ok(seeds)
}

fn faith_toll(a: &PointGround, b: &PointGround) -> f64 {
    if b.hard_unpeopled || b.in_lake {
        return f64::INFINITY;
    }
    let climb = (b.height_m - a.height_m).max(0.) * 24.;
    let crest = if (a.height_m >= 1_200.) != (b.height_m >= 1_200.)
        || (a.relief == Relief::Mountain) != (b.relief == Relief::Mountain)
    {
        CREST_TOLL_M * 0.65
    } else {
        0.
    };
    climb + crest
}

fn add_syncretic_faiths(inputs: &CultureInputs<'_>, out: &mut Cultures) -> Result<(), String> {
    let k = inputs.kernel;
    let existing_faiths = out.faiths.clone();
    let existing_extents = out.faith_extents.clone();
    let spreading: Vec<&Faith> = existing_faiths
        .iter()
        .filter(|f| f.spreading && f.exclusiveness <= SYNCRETISM_MAX_EXCL)
        .collect();
    let ancestral: Vec<&Faith> = existing_faiths
        .iter()
        .filter(|f| !f.spreading && f.syncretic_of.is_empty())
        .collect();

    for sp in spreading {
        let Some(sp_ext) = existing_extents.iter().find(|e| e.faith == sp.id) else {
            continue;
        };
        let sb = k.bounds(&sp_ext.geometry)?;
        for anc in &ancestral {
            if anc.devotion == sp.devotion {
                continue;
            }
            let Some(anc_ext) = existing_extents.iter().find(|e| e.faith == anc.id) else {
                continue;
            };
            let ab = k.bounds(&anc_ext.geometry)?;
            if sb.2 < ab.0 || ab.2 < sb.0 || sb.3 < ab.1 || ab.3 < sb.1 {
                continue;
            }
            let Some(ov) = k
                .overlay(&sp_ext.geometry, &anc_ext.geometry, Overlay::Intersection)?
                .and_then(polygonal_only)
            else {
                continue;
            };
            let area_km2 = k.area(&ov)? / 1e6;
            if area_km2 < MIN_AREA_KM2 {
                continue;
            }
            let sid = child(sp.id, &format!("syncretic-{}", anc.id));
            let origin = xy(k.interior_position(&ov)?);
            out.faiths.push(Faith {
                id: sid,
                parent: Some(sp.id),
                devotion: sp.devotion,
                origin,
                voice: Voice::blended(
                    vec![
                        (sp.voice.culture.clone(), 0.5),
                        (anc.voice.culture.clone(), 0.5),
                    ],
                    (sid.0 >> 64) as u64,
                ),
                vow: sp.vow || anc.vow,
                spreading: false,
                name: None,
                exclusiveness: (sp.exclusiveness * anc.exclusiveness).sqrt(),
                syncretic_of: vec![sp.devotion, anc.devotion],
                cause: Some(format!(
                    "Syncretic fusion of {:?} and {:?}",
                    sp.devotion, anc.devotion
                )),
                cause_id: Some(anc.id),
            });
            out.faith_extents.push(FaithExtent {
                faith: sid,
                geometry: ov,
                area_km2,
            });
        }
    }
    Ok(())
}

fn add_causal_schisms(inputs: &CultureInputs<'_>, out: &mut Cultures) -> Result<(), String> {
    let k = inputs.kernel;
    add_barrier_schisms(k, out)?;
    add_substrate_schisms(k, out)?;
    Ok(())
}

fn add_barrier_schisms(k: &dyn SpatialKernel, out: &mut Cultures) -> Result<(), String> {
    let snapshot: Vec<(usize, Faith)> = out
        .faith_extents
        .iter()
        .enumerate()
        .filter_map(|(i, fe)| {
            let f = out.get_faith(fe.faith)?;
            (f.spreading && f.parent.is_none()).then(|| (i, f.clone()))
        })
        .collect();
    for (ei, faith) in snapshot {
        let parts = poly_parts(&out.faith_extents[ei].geometry);
        if parts.len() < 2 {
            continue;
        }
        let mut big: Vec<(f64, Geometry)> = vec![];
        for p in parts {
            let km2 = k.area(&p)? / 1e6;
            if km2 >= MIN_AREA_KM2 {
                big.push((km2, p));
            }
        }
        if big.len() < 2 {
            continue;
        }
        big.sort_by(|a, b| b.0.total_cmp(&a.0));
        let main_idx = big
            .iter()
            .position(|(_, g)| k.distance(&point(faith.origin), g).unwrap_or(1e9) < 1e-3)
            .unwrap_or(0);
        let main = big.remove(main_idx);
        out.faith_extents[ei].geometry = main.1;
        out.faith_extents[ei].area_km2 = main.0;

        for (si, (km2, geom)) in big.into_iter().enumerate() {
            let sid = child(faith.id, &format!("barrier-schism-{si}"));
            let origin = xy(k.interior_position(&geom)?);
            out.faiths.push(Faith {
                id: sid,
                parent: Some(faith.id),
                origin,
                spreading: false,
                name: None,
                cause: Some("Schism across sea strait or physical barrier".into()),
                cause_id: Some(faith.id),
                ..faith.clone()
            });
            out.faith_extents.push(FaithExtent {
                faith: sid,
                geometry: geom,
                area_km2: km2,
            });
        }
    }
    Ok(())
}

fn add_substrate_schisms(k: &dyn SpatialKernel, out: &mut Cultures) -> Result<(), String> {
    let substrates: Vec<CultureRange> = out
        .ranges
        .iter()
        .filter(|r| r.kind == RangeKind::Substrate)
        .cloned()
        .collect();
    if substrates.is_empty() {
        return Ok(());
    }
    let spreading: Vec<(Faith, Geometry)> = out
        .faith_extents
        .iter()
        .filter_map(|fe| {
            let f = out.get_faith(fe.faith)?;
            (f.spreading && f.parent.is_none()).then(|| (f.clone(), fe.geometry.clone()))
        })
        .collect();
    for (faith, fgeom) in spreading {
        let fb = k.bounds(&fgeom)?;
        for sub in &substrates {
            let sb = k.bounds(&sub.geometry)?;
            if fb.2 < sb.0 || sb.2 < fb.0 || fb.3 < sb.1 || sb.3 < fb.1 {
                continue;
            }
            let Some(ov) = k
                .overlay(&fgeom, &sub.geometry, Overlay::Intersection)?
                .and_then(polygonal_only)
            else {
                continue;
            };
            let area_km2 = k.area(&ov)? / 1e6;
            if area_km2 < MIN_AREA_KM2 {
                continue;
            }
            let sid = child(faith.id, &format!("substrate-schism-{}", sub.id));
            if out.get_faith(sid).is_some() {
                continue;
            }
            let origin = xy(k.interior_position(&ov)?);
            out.faiths.push(Faith {
                id: sid,
                parent: Some(faith.id),
                origin,
                spreading: false,
                name: None,
                cause: Some("Schism from conquered substrate community".into()),
                cause_id: Some(sub.id),
                ..faith.clone()
            });
            out.faith_extents.push(FaithExtent {
                faith: sid,
                geometry: ov,
                area_km2,
            });
        }
    }
    Ok(())
}
