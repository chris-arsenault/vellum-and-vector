//! Region-scale refinement on top of an inherited [`WorldChronicle`].
use super::*;

/// Realize the full list of [`ActivatedPlace`]s for a refined Region over `frame`:
/// inherited parent World places first, then unused parent candidate loci, then finer
/// Region-scale sites keyed to upstream feature IDs.
pub fn refine_region_places(
    inputs: &ChronicleInputs<'_>,
    chronicle: &WorldChronicle,
    frame: Bounds,
    seed: u64,
) -> Result<Vec<ActivatedPlace>, String> {
    let (mut out, active_loci) = preserve_parent_places(inputs, chronicle, frame)?;
    activate_unused_loci(inputs, chronicle, &active_loci, frame, &mut out)?;
    activate_local_sites(inputs, frame, seed, &mut out)?;
    Ok(out)
}

fn in_frame(frame: Bounds, p: Point) -> bool {
    p[0] >= frame.0 && p[0] <= frame.2 && p[1] >= frame.1 && p[1] <= frame.3
}

fn in_danger(inputs: &ChronicleInputs<'_>, p: Point) -> bool {
    let pt = geom_point(p);
    inputs.wildlife.dangerous.iter().any(|dg| {
        inputs
            .kernel
            .relation(&dg.geometry, &pt, Predicate::Covers)
            .unwrap_or(false)
    })
}

fn on_dry_ground(inputs: &ChronicleInputs<'_>, p: Point) -> Result<bool, String> {
    if (inputs.height)(p)? < 0. {
        return Ok(false);
    }
    let pt = geom_point(p);
    if inputs.water.lakes.iter().any(|l| {
        inputs
            .kernel
            .relation(&l.geometry, &pt, Predicate::Covers)
            .unwrap_or(false)
    }) {
        return Ok(false);
    }
    if inputs.continents.land.is_empty() {
        return Ok(true);
    }
    Ok(inputs.continents.land.iter().any(|m| {
        inputs
            .kernel
            .relation(&m.geometry, &pt, Predicate::Covers)
            .unwrap_or(false)
    }))
}

fn preserve_parent_places(
    inputs: &ChronicleInputs<'_>,
    chronicle: &WorldChronicle,
    frame: Bounds,
) -> Result<(Vec<ActivatedPlace>, BTreeSet<Id>), String> {
    let mut out = vec![];
    let mut active_loci = BTreeSet::new();
    for place in &chronicle.places {
        active_loci.insert(place.locus_id);
        if !in_frame(frame, place.at) {
            continue;
        }
        let mut kept = place.clone();
        if !on_dry_ground(inputs, kept.at)? {
            if let Some(dry) = snap_short_to_dry(inputs, kept.at, REGION_SNAP_M.max(WALK_DAY_M))? {
                kept.at = dry;
            }
        }
        out.push(kept);
    }
    Ok((out, active_loci))
}

fn activate_unused_loci(
    inputs: &ChronicleInputs<'_>,
    chronicle: &WorldChronicle,
    active_loci: &BTreeSet<Id>,
    frame: Bounds,
    out: &mut Vec<ActivatedPlace>,
) -> Result<(), String> {
    let mut unused: Vec<&CandidateLocus> = chronicle
        .loci
        .iter()
        .filter(|l| {
            !active_loci.contains(&l.id)
                && in_frame(frame, l.at)
                && l.primary != LocusKind::RegionHeart
                && !in_danger(inputs, l.at)
        })
        .collect();
    unused.sort_by_key(|a| (a.primary, a.id));

    for locus in unused {
        if !on_dry_ground(inputs, locus.at)? || too_close(out, locus.at, inputs.wrap) {
            continue;
        }
        out.push(place_from_unused_locus(inputs, chronicle, locus));
    }
    Ok(())
}

fn place_from_unused_locus(
    inputs: &ChronicleInputs<'_>,
    chronicle: &WorldChronicle,
    locus: &CandidateLocus,
) -> ActivatedPlace {
    let role = regional_role(locus.primary);
    let pid = Id::v5(locus.id, b"regional-place");
    let lang = inputs.families.and_then(|f| f.lookup(inputs.kernel).ok());
    let sub_lang = lang
        .as_ref()
        .and_then(|l| l.first_at(locus.at).map(|fam| fam.id));
    let owner_realm = locus.region.and_then(|reg| {
        chronicle
            .realms
            .iter()
            .find(|r| r.living && r.claimed_regions.contains(&reg))
            .map(|r| r.id)
    });
    let primary_people = owner_realm.and_then(|rid| {
        chronicle
            .realms
            .iter()
            .find(|r| r.id == rid)
            .map(|r| r.founder_people)
    });
    let ev = ChronicleEvent {
        era: Era::LivingRealms,
        years_ago: 160,
        place: pid,
        kind: EventKind::RegionalFounded { role },
        summary: format!("Regional {} at {}", role.label(), locus.primary.label()),
    };
    let presence = primary_people
        .map(|people| PlacePresence {
            people,
            share: 1.0,
            origin: PresenceOrigin::Native,
        })
        .into_iter()
        .collect();
    ActivatedPlace {
        id: pid,
        locus_id: locus.id,
        at: locus.at,
        primary_role: role,
        roles: vec![role],
        status: PlaceStatus::Living,
        founded_era: Era::LivingRealms,
        primary_people,
        peoples: primary_people.into_iter().collect(),
        presence,
        substrate_language: sub_lang,
        realm: owner_realm,
        rivals: vec![],
        pinned: false,
        name: None,
        requested_census: None,
        requested_envelope: None,
        site_qualities: vec![],
        causes: locus.causes.clone(),
        events: vec![ev],
        centrality: 0,
    }
}

struct LocalCandidate {
    feature_id: Id,
    at: Point,
    role: PlaceRole,
    cause: PlaceCause,
}

fn activate_local_sites(
    inputs: &ChronicleInputs<'_>,
    frame: Bounds,
    seed: u64,
    out: &mut Vec<ActivatedPlace>,
) -> Result<(), String> {
    let mut local_cands = collect_local_candidates(inputs, frame)?;
    local_cands.sort_by_key(|c| c.feature_id);
    let chance = Chance::for_seed(seed, "regional chronicle places");
    for LocalCandidate {
        feature_id: feat_id,
        at,
        role,
        cause,
    } in local_cands
    {
        if !on_dry_ground(inputs, at)? || in_danger(inputs, at) || too_close(out, at, inputs.wrap) {
            continue;
        }
        if chance.unit([at[0] * 1e-4, at[1] * 1e-4]) > 0.75 {
            continue;
        }
        let pid = Id::v5(feat_id, b"regional-local-place");
        let lang = inputs
            .families
            .map(|f| f.lookup(inputs.kernel))
            .transpose()?;
        let sub_lang = lang.as_ref().and_then(|l| l.first_at(at).map(|fam| fam.id));
        let ev = ChronicleEvent {
            era: Era::LivingRealms,
            years_ago: 120,
            place: pid,
            kind: EventKind::RegionalFounded { role },
            summary: cause.detail.clone(),
        };
        out.push(ActivatedPlace {
            id: pid,
            locus_id: feat_id,
            at,
            primary_role: role,
            roles: vec![role],
            status: PlaceStatus::Living,
            founded_era: Era::LivingRealms,
            primary_people: None,
            peoples: vec![],
            presence: vec![],
            substrate_language: sub_lang,
            realm: None,
            rivals: vec![],
            pinned: false,
            name: None,
            requested_census: None,
            requested_envelope: None,
            site_qualities: vec![],
            causes: vec![cause],
            events: vec![ev],
            centrality: 0,
        });
    }
    Ok(())
}

fn collect_local_candidates(
    inputs: &ChronicleInputs<'_>,
    frame: Bounds,
) -> Result<Vec<LocalCandidate>, String> {
    let mut out = vec![];
    for reach in &inputs.water.reaches {
        let regional_depth =
            reach.depth_m >= REGION_NAVIGABLE_DEPTH_M && reach.depth_m < NAVIGABLE_DEPTH_M;
        let sea_outlet = reach.downstream.is_none()
            && matches!(reach.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea);
        if regional_depth && sea_outlet && in_frame(frame, reach.outlet.position) {
            out.push(LocalCandidate {
                feature_id: reach.id,
                at: reach.outlet.position,
                role: PlaceRole::FrontierMarket,
                cause: PlaceCause {
                    kind: "regional-river-mouth".into(),
                    feature_id: Some(reach.id),
                    era: Some(Era::LivingRealms),
                    detail: format!("Regional barge landing ({:.1} m river)", reach.depth_m),
                },
            });
        }
    }
    for site in &inputs.resources.sites {
        let qualifies = match site.kind {
            ResourceKind::MineralVein | ResourceKind::Placer => {
                site.commodity.is_some_and(|c| c.item().far_carried)
            }
            ResourceKind::Spring => true,
            _ => false,
        };
        if !qualifies {
            continue;
        }
        let at = xy(inputs.kernel.interior_position(&site.geometry)?);
        if !in_frame(frame, at) {
            continue;
        }
        let role = if site.kind == ResourceKind::Spring {
            PlaceRole::NotableVillage
        } else {
            PlaceRole::RareMine
        };
        out.push(LocalCandidate {
            feature_id: site.id,
            at,
            role,
            cause: PlaceCause {
                kind: "regional-resource".into(),
                feature_id: Some(site.id),
                era: Some(Era::LivingRealms),
                detail: format!(
                    "Regional {} settlement",
                    site.commodity.map_or("spring", |c| c.item().entry.name)
                ),
            },
        });
    }
    Ok(out)
}

fn too_close(existing: &[ActivatedPlace], at: Point, wrap: Option<f64>) -> bool {
    existing
        .iter()
        .any(|p| dist_m(p.at, at, wrap) < REGION_SPACING_M)
}

fn regional_role(kind: LocusKind) -> PlaceRole {
    match kind {
        LocusKind::MineralProvince | LocusKind::FireVein => PlaceRole::RareMine,
        LocusKind::NaturalHarbour | LocusKind::RiverMouth | LocusKind::Strait => {
            PlaceRole::ColonialPort
        }
        LocusKind::Pass => PlaceRole::FrontierMarket,
        LocusKind::CraftConfluence => PlaceRole::Retreat,
        LocusKind::VeilDoor => PlaceRole::DoorPort,
        _ => PlaceRole::NotableVillage,
    }
}

fn snap_short_to_dry(
    inputs: &ChronicleInputs<'_>,
    at: Point,
    max_m: f64,
) -> Result<Option<Point>, String> {
    for &r in &[max_m * 0.25, max_m * 0.5, max_m] {
        for step in 0..12 {
            let a = (step as f64) * std::f64::consts::TAU / 12.;
            let cand = [at[0] + r * a.cos(), at[1] + r * a.sin()];
            if on_dry_ground(inputs, cand)? {
                return Ok(Some(cand));
            }
        }
    }
    let pt = geom_point(at);
    let mut best: Option<(Point, f64)> = None;
    for m in &inputs.continents.land {
        let d = inputs.kernel.distance(&pt, &m.geometry)?;
        if d <= max_m {
            let [_, on_shore] = inputs.kernel.nearest_points(&pt, &m.geometry)?;
            let cand = xy(on_shore);
            if on_dry_ground(inputs, cand)? && best.is_none_or(|b| d < b.1) {
                best = Some((cand, d));
            }
        }
    }
    Ok(best.map(|(p, _)| p))
}
