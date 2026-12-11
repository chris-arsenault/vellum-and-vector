//! Region-scale refinement: parent World preservation, unused chronicle loci activation on
//! peopled ground, and travel-spaced regional market towns, villages, and nomadic camps.
use super::living::{dedup_preserve_order, PlaceMeta};
use super::occupation::{in_bounds, point_rural_density, LandMask, TravelGraph};
use super::*;
use crate::chance::order as chance_order;
use crate::civilization::catalogues::GroundReader;
use crate::civilization::catalogues::Living;
use crate::civilization::chronicle::{
    CandidateLocus, ChronicleEvent, Era, EventKind, LocusKind, PlaceCause, PlacePresence,
    PlaceRole, PlaceStatus, PresenceOrigin, SiteQuality, MOUNTAIN_HOLD_SLOPE,
    REGION_NAVIGABLE_DEPTH_M, REGION_SNAP_M, SITE_SLOPE,
};
use crate::civilization::peoples::{CultureLookup, Pattern};
use crate::crafts::{Craft, LandscapeKind};
use crate::ecology::{BodyKind, ResourceKind};
use crate::hydrology::OutletKind;
use crate::languages::LanguageLookup;
use atlas_catalogue::Closed;
use std::f64::consts::TAU;

/// Sampling interval (m) along regional navigable reaches for barge landings.
const BARGE_LANDING_STEP_M: f64 = 35_000.;
/// Minimum local rural density (folk/km²) for ordinary regional market towns, villages, camps.
const MARKET_MIN_DENSITY: f64 = 3.5;
const VILLAGE_MIN_DENSITY: f64 = 2.0;
const CAMP_MIN_DENSITY: f64 = 0.35;

/// Inherit parent World places inside `frame`/`outline`, preserving exact `Id`, chronicle,
/// causes, name, order, census, and status. Returns the set of chronicle locus IDs already
/// active on the parent map.
pub(crate) fn inherit_parent_places(
    inputs: &SettlementInputs<'_>,
    parent: Option<&Settlements>,
    controls: &SettlementControls,
    centers: &mut Vec<Settlement>,
    metas: &mut Vec<PlaceMeta>,
) -> Result<BTreeSet<Id>, String> {
    let mut active_loci = BTreeSet::new();
    if let Some(chron) = inputs.chronicle {
        for p in &chron.places {
            active_loci.insert(p.locus_id);
        }
    }
    let Some(parent) = parent else {
        return Ok(active_loci);
    };
    let k = inputs.kernel;
    for s in &parent.centers {
        if controls.requests.iter().any(|r| r.id == s.id) {
            continue;
        }
        let mut center = point_in_chart(s.center, inputs.frame, inputs.wrap);
        let working =
            atlas_publication::features::chart::working(&s.envelope, inputs.frame, inputs.wrap, k)?;
        let clipped = k
            .overlay(&working, inputs.outline, Overlay::Intersection)?
            .and_then(polygon);
        if clipped.is_none() && !in_frame(inputs.frame, center) {
            continue;
        }
        if (inputs.height)(center)? < 0. {
            if let Some(dry) = snap_short_to_dry(inputs.height, center, REGION_SNAP_M)? {
                center = dry;
            }
        }
        let mut kept = s.clone();
        kept.center = center;
        let has_env = clipped.is_some();
        kept.envelope = clipped.unwrap_or_else(|| point(center));
        centers.push(kept);
        metas.push(PlaceMeta {
            inherited: true,
            requested_census: s.census,
            has_requested_envelope: has_env,
            ..Default::default()
        });
    }
    Ok(active_loci)
}

/// Populate Region-scale places beyond inherited World places: unused chronicle loci on
/// peopled ground first, followed by grounded regional market towns, nomadic camps, and
/// villages spaced by travel cost scaled by `controls.abundance`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn populate_region_places(
    inputs: &SettlementInputs<'_>,
    ground: &GroundReader<'_>,
    land_mask: &LandMask<'_>,
    cultures_ix: &CultureLookup<'_>,
    zones: &[RuralZone],
    graph: &TravelGraph,
    active_loci: &BTreeSet<Id>,
    seed: u64,
    controls: &SettlementControls,
    centers: &mut Vec<Settlement>,
    metas: &mut Vec<PlaceMeta>,
) -> Result<(), String> {
    let lang = inputs
        .families
        .map(|f| f.lookup(inputs.kernel))
        .transpose()?;
    let floodplains = prepare_floodplains(inputs)?;
    let ctx = RegionCtx {
        inputs,
        ground,
        land_mask,
        cultures_ix,
        zones,
        graph,
        lang: lang.as_ref(),
        floodplains: &floodplains,
        controls,
        draw: Chance::for_seed(seed, "regional lesser places"),
    };
    promote_unused_loci(&ctx, active_loci, centers, metas)?;
    found_lesser_places(&ctx, seed, centers, metas)?;
    Ok(())
}

struct PreparedFloodplain<'a> {
    bounds: Bounds,
    mask: Rc<dyn AreaMask>,
    geom: &'a Geometry,
}

struct RegionCtx<'a> {
    inputs: &'a SettlementInputs<'a>,
    ground: &'a GroundReader<'a>,
    land_mask: &'a LandMask<'a>,
    cultures_ix: &'a CultureLookup<'a>,
    zones: &'a [RuralZone],
    graph: &'a TravelGraph,
    lang: Option<&'a LanguageLookup<'a>>,
    floodplains: &'a [PreparedFloodplain<'a>],
    controls: &'a SettlementControls,
    draw: Chance,
}

fn prepare_floodplains<'a>(
    inputs: &'a SettlementInputs<'a>,
) -> Result<Vec<PreparedFloodplain<'a>>, String> {
    let k = inputs.kernel;
    inputs
        .natural
        .bodies
        .iter()
        .filter(|b| b.kind == BodyKind::RiverPlain)
        .map(|b| {
            Ok(PreparedFloodplain {
                bounds: k.bounds(&b.geometry)?,
                mask: k.prepare_area(&b.geometry)?,
                geom: &b.geometry,
            })
        })
        .collect()
}

fn promote_unused_loci(
    ctx: &RegionCtx<'_>,
    active_loci: &BTreeSet<Id>,
    centers: &mut Vec<Settlement>,
    metas: &mut Vec<PlaceMeta>,
) -> Result<(), String> {
    let Some(chron) = ctx.inputs.chronicle else {
        return Ok(());
    };
    let mut unused: Vec<&CandidateLocus> = chron
        .loci
        .iter()
        .filter(|l| {
            !active_loci.contains(&l.id)
                && in_frame(ctx.inputs.frame, l.at)
                && l.primary != LocusKind::RegionHeart
        })
        .collect();
    unused.sort_by_key(|l| (l.primary, l.id));

    let spacing = Order::MarketTown.spacing_m() * (1.6 - 1.1 * ctx.controls.abundance);
    for locus in unused {
        let Some(SitedSpot { at, quals }) =
            site_regional_spot(ctx, locus.at, locus_max_slope(locus))?
        else {
            continue;
        };
        let Some(here) = ctx.cultures_ix.at(at)? else {
            continue;
        };
        if too_close_travel(ctx, centers, at, spacing, Order::MarketTown) {
            continue;
        }
        let place_role = regional_locus_role(locus.primary);
        let mobile_camp =
            !place_role.is_permanent_anchor() && here.people.ways.pattern == Pattern::Mobile;
        let (role, order) = if mobile_camp {
            (SettlementRole::Camp, Order::Camp)
        } else {
            (place_role.to_settlement_role(), Order::MarketTown)
        };
        let pid = Id::v5(locus.id, b"regional-place");
        if centers.iter().any(|c| c.id == pid) {
            continue;
        }
        let sub_lang = ctx.lang.and_then(|l| l.first_at(at).map(|fam| fam.id));
        let ev = ChronicleEvent {
            era: Era::LivingRealms,
            years_ago: 160,
            place: pid,
            kind: EventKind::RegionalFounded { role: place_role },
            summary: format!(
                "Regional {} at {}",
                place_role.label(),
                locus.primary.label()
            ),
        };
        let mut functions = vec![role];
        if order != Order::Camp && role != SettlementRole::Market {
            functions.push(SettlementRole::Market);
        }
        centers.push(Settlement {
            id: pid,
            name: None,
            center: at,
            envelope: point(at),
            role,
            functions,
            order,
            reach_m: order.spacing_m() * 0.5,
            development: 0.35,
            census: None,
            hinterland: 0,
            satellite_of: None,
            evidence: locus.causes.iter().filter_map(|c| c.feature_id).collect(),
            community: Community::default(),
            founding: ev.summary.clone(),
            status: PlaceStatus::Living,
            site_qualities: quals,
            chronicle: vec![ev],
            causes: locus.causes.clone(),
            substrate_language: sub_lang,
        });
        metas.push(PlaceMeta {
            presence: vec![PlacePresence {
                people: here.people.id,
                share: 1.0,
                origin: PresenceOrigin::Native,
            }],
            offer_weight: 0.9,
            ..Default::default()
        });
    }
    Ok(())
}

struct RegionalCandidate {
    key: Id,
    at: Point,
    role: SettlementRole,
    offer: f64,
    rural: f64,
    mobile: bool,
    max_slope: f64,
    cause: PlaceCause,
    evidence: Option<Id>,
    rank: f64,
}

fn found_lesser_places(
    ctx: &RegionCtx<'_>,
    seed: u64,
    centers: &mut Vec<Settlement>,
    metas: &mut Vec<PlaceMeta>,
) -> Result<(), String> {
    let mut raw = vec![];
    collect_river_candidates(ctx, &mut raw);
    collect_pass_and_resource_candidates(ctx, &mut raw)?;
    collect_craft_candidates(ctx, &mut raw)?;
    collect_rural_pocket_candidates(ctx, seed, &mut raw);

    let mut evaluated = evaluate_candidates(ctx, raw)?;
    evaluated.sort_by(|a, b| b.rank.total_cmp(&a.rank).then_with(|| a.key.cmp(&b.key)));

    place_regional_pass(ctx, &evaluated, Order::MarketTown, centers, metas)?;
    place_regional_pass(ctx, &evaluated, Order::Camp, centers, metas)?;
    place_regional_pass(ctx, &evaluated, Order::Village, centers, metas)?;
    Ok(())
}

struct RawCandidate {
    key: Id,
    at: Point,
    role: SettlementRole,
    offer: f64,
    max_slope: f64,
    cause: PlaceCause,
    evidence: Option<Id>,
}

fn collect_river_candidates(ctx: &RegionCtx<'_>, out: &mut Vec<RawCandidate>) {
    let frame = ctx.inputs.frame;
    let mut junction_counts: BTreeMap<(i64, i64), (Point, Id, f64)> = BTreeMap::new();
    for reach in &ctx.inputs.water.reaches {
        if reach.depth_m < REGION_NAVIGABLE_DEPTH_M {
            continue;
        }
        let sea = reach.downstream.is_none()
            && matches!(reach.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea);
        if sea && in_frame(frame, reach.outlet.position) {
            out.push(RawCandidate {
                key: Id::v5(reach.id, b"regional-mouth"),
                at: reach.outlet.position,
                role: SettlementRole::Port,
                offer: 0.95,
                max_slope: SITE_SLOPE,
                cause: PlaceCause {
                    kind: "regional-river-mouth".into(),
                    feature_id: Some(reach.id),
                    era: Some(Era::LivingRealms),
                    detail: format!("Barge harbour at river mouth ({:.1} m)", reach.depth_m),
                },
                evidence: Some(reach.id),
            });
        }
        if reach.downstream.is_some() && in_frame(frame, reach.outlet.position) {
            let p = reach.outlet.position;
            let cell = (
                (p[0] / 2_000.).round() as i64,
                (p[1] / 2_000.).round() as i64,
            );
            junction_counts
                .entry(cell)
                .or_insert((p, reach.id, reach.depth_m));
        }
        sample_barge_landings(frame, reach, out);
    }
    for (_, (p, rid, depth)) in junction_counts {
        out.push(RawCandidate {
            key: Id::v5(rid, b"regional-confluence"),
            at: p,
            role: SettlementRole::RiverPort,
            offer: 0.78,
            max_slope: SITE_SLOPE,
            cause: PlaceCause {
                kind: "regional-confluence".into(),
                feature_id: Some(rid),
                era: Some(Era::LivingRealms),
                detail: format!("River confluence landing ({:.1} m)", depth),
            },
            evidence: Some(rid),
        });
    }
}

fn sample_barge_landings(
    frame: Bounds,
    reach: &crate::hydrology::Reach,
    out: &mut Vec<RawCandidate>,
) {
    let mut along = 0.;
    let mut next_mark = BARGE_LANDING_STEP_M;
    let mut idx = 0u32;
    for path in crate::spatial::trace_paths(&reach.geometry) {
        for w in path.windows(2) {
            let (a, b) = (xy(w[0]), xy(w[1]));
            let len = dist(a, b);
            while along + len >= next_mark {
                let t = ((next_mark - along) / len.max(1.)).clamp(0., 1.);
                let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                if in_frame(frame, p) {
                    let role = if reach.depth_m >= 1.2 {
                        SettlementRole::RiverPort
                    } else {
                        SettlementRole::Crossing
                    };
                    out.push(RawCandidate {
                        key: Id::v5(reach.id, &idx.to_le_bytes()),
                        at: p,
                        role,
                        offer: 0.62,
                        max_slope: SITE_SLOPE,
                        cause: PlaceCause {
                            kind: "regional-river-landing".into(),
                            feature_id: Some(reach.id),
                            era: Some(Era::LivingRealms),
                            detail: format!("River landing ({:.1} m channel)", reach.depth_m),
                        },
                        evidence: Some(reach.id),
                    });
                }
                idx += 1;
                next_mark += BARGE_LANDING_STEP_M;
            }
            along += len;
        }
    }
}

fn collect_pass_and_resource_candidates(
    ctx: &RegionCtx<'_>,
    out: &mut Vec<RawCandidate>,
) -> Result<(), String> {
    let frame = ctx.inputs.frame;
    for (li, link) in ctx.inputs.natural.links.iter().enumerate() {
        if link.pass_m < 450. || !in_frame(frame, link.pass) {
            continue;
        }
        let key = Id::v5(Id::from_name("regional-pass"), &(li as u64).to_le_bytes());
        out.push(RawCandidate {
            key,
            at: link.pass,
            role: SettlementRole::Pass,
            offer: 0.68,
            max_slope: MOUNTAIN_HOLD_SLOPE,
            cause: PlaceCause {
                kind: "regional-pass".into(),
                feature_id: None,
                era: Some(Era::LivingRealms),
                detail: format!("Highland pass ({:.0} m)", link.pass_m),
            },
            evidence: None,
        });
    }
    for site in &ctx.inputs.resources.sites {
        let Some((role, offer, slope)) =
            resource_candidate_spec(site.kind, site.grade * site.access)
        else {
            continue;
        };
        let at = xy(ctx.inputs.kernel.interior_position(&site.geometry)?);
        if !in_frame(frame, at) {
            continue;
        }
        out.push(RawCandidate {
            key: Id::v5(site.id, b"regional-resource"),
            at,
            role,
            offer,
            max_slope: slope,
            cause: PlaceCause {
                kind: "regional-resource".into(),
                feature_id: Some(site.id),
                era: Some(Era::LivingRealms),
                detail: format!(
                    "Local {} working",
                    site.commodity.map_or("spring", |c| c.item().entry.name)
                ),
            },
            evidence: Some(site.id),
        });
    }
    Ok(())
}

fn resource_candidate_spec(kind: ResourceKind, value: f64) -> Option<(SettlementRole, f64, f64)> {
    let v = value.clamp(0.1, 1.0);
    match kind {
        ResourceKind::MineralVein
        | ResourceKind::Placer
        | ResourceKind::Quarry
        | ResourceKind::Evaporite => {
            Some((SettlementRole::Mining, 0.55 + 0.45 * v, MOUNTAIN_HOLD_SLOPE))
        }
        ResourceKind::Spring => Some((SettlementRole::Market, 0.72, SITE_SLOPE)),
        ResourceKind::Fish => Some((SettlementRole::Fishing, 0.45 + 0.3 * v, SITE_SLOPE)),
        ResourceKind::Timber => Some((SettlementRole::Market, 0.35 + 0.25 * v, SITE_SLOPE)),
        _ => None,
    }
}

fn collect_craft_candidates(
    ctx: &RegionCtx<'_>,
    out: &mut Vec<RawCandidate>,
) -> Result<(), String> {
    let frame = ctx.inputs.frame;
    for ls in ctx.inputs.magic.landscapes() {
        let Some(role) = craft_site_role(ls.craft(), ls.kind) else {
            continue;
        };
        let at = xy(ctx.inputs.kernel.interior_position(&ls.geometry)?);
        if !in_frame(frame, at) {
            continue;
        }
        let practised = ctx
            .cultures_ix
            .at(at)?
            .map_or(0., |h| h.people.ways.practises(ls.craft()));
        if practised <= 0.05 {
            continue;
        }
        out.push(RawCandidate {
            key: Id::v5(ls.id, b"regional-craft"),
            at,
            role,
            offer: (0.45 + 0.55 * practised) * ls.strength.clamp(0.3, 1.0),
            max_slope: SITE_SLOPE,
            cause: PlaceCause {
                kind: "regional-craft".into(),
                feature_id: Some(ls.id),
                era: Some(Era::LivingRealms),
                detail: format!("Local {:?} craft site", ls.craft()),
            },
            evidence: Some(ls.id),
        });
    }
    Ok(())
}

fn craft_site_role(craft: Craft, kind: LandscapeKind) -> Option<SettlementRole> {
    match (craft, kind) {
        (Craft::Fire, LandscapeKind::ActiveVein | LandscapeKind::CoreGravel) => {
            Some(SettlementRole::Forge)
        }
        (Craft::Aurora, LandscapeKind::ChargedIce | LandscapeKind::MeltLine) => {
            Some(SettlementRole::Archive)
        }
        (Craft::Pressure, LandscapeKind::FogCoast | LandscapeKind::ShelteredWake) => {
            Some(SettlementRole::Sounding)
        }
        (Craft::Salt, LandscapeKind::SaltPan | LandscapeKind::Sabkha) => {
            Some(SettlementRole::OathCourt)
        }
        (Craft::Greenwood, LandscapeKind::WellMeadow | LandscapeKind::OasisChain) => {
            Some(SettlementRole::Grove)
        }
        (Craft::Veil, LandscapeKind::Door) => Some(SettlementRole::DoorPort),
        _ => None,
    }
}

/// World-coordinate-keyed rural valley anchors: identical across overlapping Region frames!
fn collect_rural_pocket_candidates(ctx: &RegionCtx<'_>, seed: u64, out: &mut Vec<RawCandidate>) {
    let f = ctx.inputs.frame;
    let draw = Chance::for_seed(seed, "regional rural anchors");
    let x0 = (f.0 / RURAL_ANCHOR_CELL_M).floor() as i64;
    let x1 = (f.2 / RURAL_ANCHOR_CELL_M).ceil() as i64;
    let y0 = (f.1 / RURAL_ANCHOR_CELL_M).floor() as i64;
    let y1 = (f.3 / RURAL_ANCHOR_CELL_M).ceil() as i64;
    for gx in x0..=x1 {
        for gy in y0..=y1 {
            let jx = draw.between([gx as f64, gy as f64], [0.15, 0.85]);
            let jy = draw.between([gx as f64 + 17.3, gy as f64 - 11.7], [0.15, 0.85]);
            let at = [
                (gx as f64 + jx) * RURAL_ANCHOR_CELL_M,
                (gy as f64 + jy) * RURAL_ANCHOR_CELL_M,
            ];
            if !in_frame(f, at) {
                continue;
            }
            let mut bytes = [0u8; 16];
            bytes[..8].copy_from_slice(&gx.to_le_bytes());
            bytes[8..].copy_from_slice(&gy.to_le_bytes());
            out.push(RawCandidate {
                key: Id::v5(Id::from_name("regional-rural-pocket"), &bytes),
                at,
                role: SettlementRole::Farming,
                offer: 0.15,
                max_slope: SITE_SLOPE,
                cause: PlaceCause {
                    kind: "regional-rural".into(),
                    feature_id: None,
                    era: Some(Era::LivingRealms),
                    detail: "Settled rural country".into(),
                },
                evidence: None,
            });
        }
    }
}

fn evaluate_candidates(
    ctx: &RegionCtx<'_>,
    raw: Vec<RawCandidate>,
) -> Result<Vec<RegionalCandidate>, String> {
    let mut out = Vec::with_capacity(raw.len());
    for cand in raw {
        let Some(SitedSpot { at, .. }) = site_regional_spot(ctx, cand.at, cand.max_slope)? else {
            continue;
        };
        let Some(here) = ctx.cultures_ix.at(at)? else {
            continue;
        };
        let rural = point_rural_density(at, ctx.ground, ctx.cultures_ix)?;
        if rural <= 0.05 {
            continue;
        }
        let mobile = here.people.ways.pattern == Pattern::Mobile;
        let role = if cand.cause.kind == "regional-rural" {
            if mobile {
                SettlementRole::Camp
            } else {
                match here.people.ways.chief() {
                    Living::Herding => SettlementRole::Herding,
                    Living::Fishing => SettlementRole::Fishing,
                    Living::Cultivation => SettlementRole::Farming,
                    _ => SettlementRole::Market,
                }
            }
        } else {
            cand.role
        };
        let weight = rural * (1. + 2. * ctx.controls.interaction * cand.offer);
        let u = ctx.draw.unit([at[0] * 1e-4, at[1] * 1e-4]);
        out.push(RegionalCandidate {
            key: cand.key,
            at,
            role,
            offer: cand.offer,
            rural,
            mobile,
            max_slope: cand.max_slope,
            cause: cand.cause,
            evidence: cand.evidence,
            rank: chance_order(weight.max(0.01), u),
        });
    }
    Ok(out)
}

fn place_regional_pass(
    ctx: &RegionCtx<'_>,
    candidates: &[RegionalCandidate],
    order: Order,
    centers: &mut Vec<Settlement>,
    metas: &mut Vec<PlaceMeta>,
) -> Result<(), String> {
    let spacing = order.spacing_m() * (1.6 - 1.1 * ctx.controls.abundance);
    let min_density = match order {
        Order::MarketTown => MARKET_MIN_DENSITY,
        Order::Camp => CAMP_MIN_DENSITY,
        Order::Village => VILLAGE_MIN_DENSITY,
        _ => MARKET_MIN_DENSITY,
    } * (0.65 + 0.7 * (1. - ctx.controls.abundance));

    for cand in candidates {
        let allowed = match order {
            Order::Camp => cand.mobile && cand.rural >= min_density,
            Order::MarketTown => {
                (!cand.mobile || cand.offer > 0.6)
                    && (cand.rural >= min_density || cand.offer >= 0.70)
            }
            Order::Village => !cand.mobile && (cand.rural >= min_density || cand.offer >= 0.50),
            _ => false,
        };
        if !allowed || too_close_travel(ctx, centers, cand.at, spacing, order) {
            continue;
        }
        let Some(SitedSpot { at, quals }) = site_regional_spot(ctx, cand.at, cand.max_slope)?
        else {
            continue;
        };
        let role = if order == Order::Camp {
            SettlementRole::Camp
        } else {
            cand.role
        };
        let mut functions = vec![role];
        if order == Order::MarketTown && role != SettlementRole::Market {
            functions.push(SettlementRole::Market);
        }
        dedup_preserve_order(&mut functions);
        let sub_lang = ctx.lang.and_then(|l| l.first_at(at).map(|fam| fam.id));
        let pid = Id::v5(cand.key, &[order as u8]);
        if centers.iter().any(|c| c.id == pid) {
            continue;
        }
        let founding = if cand.cause.kind == "regional-rural" {
            founding_text(role, order)
        } else {
            format!("{} at {}", founding_text(role, order), cand.cause.detail)
        };
        centers.push(Settlement {
            id: pid,
            name: None,
            center: at,
            envelope: point(at),
            role,
            functions,
            order,
            reach_m: order.spacing_m() * 0.5,
            development: 0.25,
            census: None,
            hinterland: 0,
            satellite_of: None,
            evidence: cand.evidence.into_iter().collect(),
            community: Community::default(),
            founding,
            status: PlaceStatus::Living,
            site_qualities: quals,
            chronicle: vec![],
            causes: vec![cand.cause.clone()],
            substrate_language: sub_lang,
        });
        metas.push(PlaceMeta {
            offer_weight: cand.offer,
            ..Default::default()
        });
    }
    Ok(())
}

struct SitedSpot {
    at: Point,
    quals: Vec<SiteQuality>,
}

/// Site a regional candidate on dry, habitable, non-dangerous, buildable ground; step off
/// a floodplain onto its rim when possible.
fn site_regional_spot(
    ctx: &RegionCtx<'_>,
    at: Point,
    max_slope: f64,
) -> Result<Option<SitedSpot>, String> {
    let mut chosen = at;
    let mut quals = vec![];
    if let Some(rim_spot) = step_off_floodplain(ctx, at)? {
        chosen = rim_spot;
        quals.push(SiteQuality::OffFloodplain);
    }
    if !in_frame(ctx.inputs.frame, chosen) {
        return Ok(None);
    }
    if (ctx.inputs.height)(chosen)? < 0. || !ctx.land_mask.habitable(chosen)? {
        if let Some(dry) = snap_short_to_dry(ctx.inputs.height, chosen, REGION_SNAP_M)? {
            if ctx.land_mask.habitable(dry)? && in_frame(ctx.inputs.frame, dry) {
                chosen = dry;
            } else {
                return Ok(None);
            }
        } else {
            return Ok(None);
        }
    }
    if ctx.ground.at(chosen)?.is_none_or(|g| g.hard_unpeopled) {
        return Ok(None);
    }
    if local_slope(ctx.inputs.height, chosen, 400.)? > max_slope {
        return Ok(None);
    }
    Ok(Some(SitedSpot { at: chosen, quals }))
}

fn step_off_floodplain(ctx: &RegionCtx<'_>, at: Point) -> Result<Option<Point>, String> {
    let pt = point(at);
    let k = ctx.inputs.kernel;
    for fp in ctx.floodplains {
        if !in_bounds(at, fp.bounds) || !fp.mask.covers(&pt).unwrap_or(false) {
            continue;
        }
        if let Some(rim) = k.boundary(fp.geom)? {
            let [_, on_rim] = k.nearest_points(&pt, &rim)?;
            let rim_p = xy(on_rim);
            let d = dist_m(at, rim_p, ctx.inputs.wrap);
            if d > 1. && d <= 8_000. {
                let cand = [
                    rim_p[0] + (rim_p[0] - at[0]) / d * 400.,
                    rim_p[1] + (rim_p[1] - at[1]) / d * 400.,
                ];
                if (ctx.inputs.height)(cand)? >= 0. && ctx.land_mask.habitable(cand)? {
                    return Ok(Some(cand));
                }
            }
        }
    }
    Ok(None)
}

fn too_close_travel(
    ctx: &RegionCtx<'_>,
    centers: &[Settlement],
    at: Point,
    spacing: f64,
    order: Order,
) -> bool {
    let z_at = ctx
        .graph
        .zone_for_point(ctx.zones, at, ctx.inputs.frame, ctx.inputs.wrap);
    for s in centers {
        if s.status == PlaceStatus::Ruined {
            continue;
        }
        let blocks = match order {
            Order::Camp => true,
            _ => s.order >= order,
        };
        if !blocks {
            continue;
        }
        let d = dist_m(s.center, at, ctx.inputs.wrap);
        if d >= spacing {
            continue;
        }
        let z_s = ctx
            .graph
            .zone_for_point(ctx.zones, s.center, ctx.inputs.frame, ctx.inputs.wrap);
        if let (Some(za), Some(zb)) = (z_at, z_s) {
            if za != zb {
                let cost = ctx.graph.cost_between(za, zb, spacing, false);
                if cost >= spacing {
                    continue;
                }
            }
        }
        return true;
    }
    false
}

fn local_slope(
    height: &dyn Fn(Point) -> Result<f64, String>,
    p: Point,
    step: f64,
) -> Result<f64, String> {
    let e = height([p[0] + step, p[1]])?;
    let w = height([p[0] - step, p[1]])?;
    let n = height([p[0], p[1] + step])?;
    let s = height([p[0], p[1] - step])?;
    Ok(((e - w) / (2. * step)).hypot((n - s) / (2. * step)))
}

fn snap_short_to_dry(
    height: &dyn Fn(Point) -> Result<f64, String>,
    at: Point,
    max_m: f64,
) -> Result<Option<Point>, String> {
    for step in 0..8 {
        let a = (step as f64) * TAU / 8.;
        let cand = [at[0] + max_m * a.cos(), at[1] + max_m * a.sin()];
        if height(cand)? >= 0. {
            return Ok(Some(cand));
        }
    }
    Ok(None)
}

fn locus_max_slope(locus: &CandidateLocus) -> f64 {
    if matches!(
        locus.primary,
        LocusKind::Pass | LocusKind::MineralProvince | LocusKind::FireVein
    ) {
        MOUNTAIN_HOLD_SLOPE
    } else {
        SITE_SLOPE
    }
}

fn regional_locus_role(kind: LocusKind) -> PlaceRole {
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
