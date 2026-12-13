//! Generative swath-to-feature realization across courses, networks, and regions.
//!
//! Every realizer shares ONE unified [`Remainder`] contract of 2D [`Occupied`] footprints, routes
//! spatial queries through [`SpatialKernel`], derives sample density continuously from physical
//! extent/spacing, and derives new landmark identities strictly from [`Lineage`].
use super::{
    commitment::{
        CourseSwath, Distribution, Established, NetworkSwath, Occupied, OccupiedIndex, Potential,
        Remainder,
    },
    roles::{lineage_discovery_id, sample_line_fraction, slice_line_fraction, Spacing},
    shaping::GroundShaping,
};
use crate::{
    chance::{Chance, Scatter},
    spatial::{xy, Point},
};
use atlas_map::{
    spatial::{BoundsIndex, Overlay, SpatialKernel},
    Bounds, DimensionResolution, Geometry, Id, Position, ResolutionState,
};
use atlas_publication::identity::Lineage;

// ---------------------------------------------------------------------------
// 1. Rare-tail coarse landmark promotion
// ---------------------------------------------------------------------------

/// Continuous prominence criteria for promoting only iconic extreme-tail landmarks at coarse
/// scales while leaving ordinary occurrences deferred in their swath.
#[derive(Clone, Copy, Debug)]
pub struct RarePromotionSpec {
    pub min_prominence: f64,
    pub min_separation_m: f64,
    pub clearance_m: f64,
}

#[derive(Clone, Debug)]
pub struct RareLandmarkCandidate<T> {
    pub scope: Id,
    pub footprint: Geometry,
    pub prominence: f64,
    pub subject: T,
}

#[derive(Clone, Debug)]
pub struct RarePromotion<T> {
    pub landmarks: Vec<Established<T>>,
    pub occupied: Vec<Occupied>,
}

/// Promote only extreme-tail coarse landmarks (course or 2D site), enforcing spatial separation
/// via [`SpatialKernel::distance`], minting IDs from [`Lineage`], and returning [`Occupied`]
/// footprints so child maps never stack ordinary peers on top of them.
pub fn promote_rare_landmarks<T>(
    k: &dyn SpatialKernel,
    lineage: Lineage,
    tag: &str,
    candidates: Vec<RareLandmarkCandidate<T>>,
    initial_resolution: ResolutionState,
    spec: RarePromotionSpec,
) -> Result<RarePromotion<T>, String> {
    let mut scored: Vec<(Point, RareLandmarkCandidate<T>)> = Vec::new();
    for c in candidates {
        if c.prominence.is_finite() && c.prominence >= spec.min_prominence {
            let anchor = xy(k.interior_position(&c.footprint)?);
            scored.push((anchor, c));
        }
    }
    // hpc-exempt: sparse coarse-scale extreme-tail candidate ranking.
    scored.sort_by(|a, b| {
        b.1.prominence
            .total_cmp(&a.1.prominence)
            .then_with(|| a.1.scope.cmp(&b.1.scope))
            .then_with(|| a.0[0].total_cmp(&b.0[0]))
            .then_with(|| a.0[1].total_cmp(&b.0[1]))
    });

    let mut landmarks = Vec::new();
    let mut occupied = Vec::new();
    let mut chosen_geoms: Vec<Geometry> = Vec::new();
    let mut chosen_index = BoundsIndex::default();
    for (_, cand) in scored {
        let cb = k.bounds(&cand.footprint)?;
        let pad = spec.min_separation_m;
        let too_close = chosen_index
            .query(Bounds(cb.0 - pad, cb.1 - pad, cb.2 + pad, cb.3 + pad))
            .into_iter()
            .any(|idx| {
                k.distance(&chosen_geoms[idx], &cand.footprint)
                    .is_ok_and(|d| d < spec.min_separation_m)
            });
        if too_close {
            continue;
        }
        let ordinal = landmarks.len();
        let id = lineage_discovery_id(lineage, cand.scope, tag, ordinal);
        chosen_index.push(cb);
        chosen_geoms.push(cand.footprint.clone());
        occupied.push(Occupied::new(cand.footprint, spec.clearance_m));
        landmarks
            .push(Established::generated(id, cand.subject).with_resolution(initial_resolution));
    }
    Ok(RarePromotion {
        landmarks,
        occupied,
    })
}

// ---------------------------------------------------------------------------
// 2. Shared Realization Output (one contract for courses, networks, and regions)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Realized<O> {
    pub position: Point,
    pub tangent: Option<Point>,
    pub footprint: Geometry,
    pub at_junction: bool,
    pub strength: f64,
    pub characteristic_size_m: f64,
    pub outcome: O,
    pub shaping: Vec<GroundShaping>,
    pub occupied: Occupied,
}

/// Unified result returned by **every** realizer (`realize_along_course`,
/// `realize_along_network`, `realize_in_region`, `realize_potential_in_region`).
#[derive(Clone, Debug)]
pub struct Realization<O> {
    pub realized: Vec<Realized<O>>,
    pub remainder: Remainder,
}

// ---------------------------------------------------------------------------
// 3. Generative Course Realization (direct 2D stretch matching, zero 1D remapping)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct CourseOpportunity<'a, C, E> {
    pub position: Point,
    pub tangent: Point,
    pub swath_strength: f64,
    pub swath_character: &'a C,
    pub local_evidence: &'a E,
}

#[derive(Clone, Debug)]
pub struct CourseOutcome<O> {
    pub outcome: O,
    pub half_span_m: f64,
    pub clearance_m: f64,
    pub priority: f64,
    pub shaping: Vec<GroundShaping>,
}

#[derive(Clone, Copy, Debug)]
pub struct CourseRealizeSpec {
    pub sample_step_m: f64,
    pub swath_corridor_m: f64,
    pub spacing: Spacing,
    pub min_swath_strength: f64,
}

#[derive(Clone, Copy)]
pub struct CourseGround<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub course: Id,
    pub line: &'a Geometry,
}

pub type CourseDecider<'a, C, E, O> =
    &'a dyn Fn(&CourseOpportunity<'_, C, E>, &Chance) -> Option<CourseOutcome<O>>;

pub struct CourseRule<'a, C, E, O> {
    pub probe: &'a dyn Fn(Point) -> Result<E, String>,
    pub decide: CourseDecider<'a, C, E, O>,
}

/// Generatively realize zero, one, or many competing outcomes along a 2D course polyline wherever
/// it passes within `swath_corridor_m` of parent [`CourseSwath`] stretches and outside already
/// [`Occupied`] footprints in `remainder`.
pub fn realize_along_course<C, E, O>(
    ground: CourseGround<'_>,
    swaths: &[CourseSwath<C>],
    remainder: &Remainder,
    rule: &CourseRule<'_, C, E, O>,
    spec: CourseRealizeSpec,
    chance: Chance,
) -> Result<Realization<O>, String> {
    let k = ground.kernel;
    let total = k.length(ground.line)?;
    if !total.is_finite() || total <= 0. {
        return Ok(Realization {
            realized: vec![],
            remainder: remainder.clone(),
        });
    }

    let matching_swaths: Vec<&CourseSwath<C>> = swaths
        .iter()
        .filter(|s| s.stretch.course == ground.course && s.strength >= spec.min_swath_strength)
        .collect();
    if matching_swaths.is_empty() {
        return Ok(Realization {
            realized: vec![],
            remainder: remainder.clone(),
        });
    }
    let mut swath_index = BoundsIndex::default();
    for sw in &matching_swaths {
        let Bounds(w, s, e, n) = k.bounds(&sw.stretch.geometry)?;
        let pad = spec.swath_corridor_m.max(0.);
        swath_index.push(Bounds(w - pad, s - pad, e + pad, n + pad));
    }

    let occupied_index = OccupiedIndex::build(k, &remainder.occupied)?;
    let step = spec.sample_step_m.max(1e-3);
    let steps = ((total / step).ceil() as usize).max(1);
    let mut scored: Vec<(f64, Realized<O>)> = Vec::new();

    for i in 0..=steps {
        let frac = (i as f64 / steps as f64).clamp(0., 1.);
        let (pos, tangent) = sample_line_fraction(k, ground.line, frac)?;
        if occupied_index.claims_point(k, pos, 0.)? {
            continue;
        }
        let pt = Geometry::Point {
            coordinates: Position::XY(pos),
        };
        let mut best_swath: Option<&CourseSwath<C>> = None;
        for si in swath_index.query(Bounds(pos[0], pos[1], pos[0], pos[1])) {
            let sw = matching_swaths[si];
            if k.distance(&sw.stretch.geometry, &pt)? <= spec.swath_corridor_m
                && best_swath.is_none_or(|b| sw.strength > b.strength)
            {
                best_swath = Some(sw);
            }
        }
        let Some(sw) = best_swath else {
            continue;
        };

        let local_evidence = (rule.probe)(pos)?;
        let opp = CourseOpportunity {
            position: pos,
            tangent,
            swath_strength: sw.strength,
            swath_character: &sw.character,
            local_evidence: &local_evidence,
        };
        let Some(choice) = (rule.decide)(&opp, &chance) else {
            continue;
        };
        let half_frac = (choice.half_span_m.max(step * 0.5) / total).clamp(0., 0.5);
        let stretch_geom = slice_line_fraction(
            k,
            ground.line,
            (frac - half_frac).max(0.),
            (frac + half_frac).min(1.),
            step,
        )?;
        let size = (choice.half_span_m * 2.).max(step);
        let occ = Occupied::new(stretch_geom.clone(), choice.clearance_m);
        let rank = choice.priority.max(1e-6) * (0.75 + 0.5 * chance.unit(pos));
        scored.push((
            rank,
            Realized {
                position: pos,
                tangent: Some(tangent),
                footprint: stretch_geom,
                at_junction: false,
                strength: sw.strength,
                characteristic_size_m: size,
                outcome: choice.outcome,
                shaping: choice.shaping,
                occupied: occ,
            },
        ));
    }

    let realized = select_spaced(k, scored, &remainder.occupied, spec.spacing)?;
    let next_remainder = remainder
        .clone()
        .with_additional(realized.iter().map(|r| r.occupied.clone()));
    Ok(Realization {
        realized,
        remainder: next_remainder,
    })
}

// ---------------------------------------------------------------------------
// 4. Generative Network & Region Realization
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct SiteOpportunity<'a, C, E> {
    pub position: Point,
    pub strength: f64,
    pub at_junction: bool,
    pub character: &'a C,
    pub local_evidence: &'a E,
}

#[derive(Clone, Debug)]
pub struct SiteOutcome<O> {
    pub outcome: O,
    pub footprint: Geometry,
    pub characteristic_size_m: f64,
    pub clearance_m: f64,
    pub priority: f64,
    pub shaping: Vec<GroundShaping>,
}

#[derive(Clone, Copy, Debug)]
pub struct NetworkRealizeSpec {
    pub step_m: f64,
    pub spacing: Spacing,
    pub junction_radius_m: f64,
    pub junction_boost: f64,
    pub min_strength: f64,
}

pub type SiteDecider<'a, C, E, O> =
    &'a dyn Fn(&SiteOpportunity<'_, C, E>, &Chance) -> Option<SiteOutcome<O>>;

pub struct NetworkRule<'a, C, E, O> {
    pub probe: &'a dyn Fn(Point, bool) -> Result<E, String>,
    pub decide: SiteDecider<'a, C, E, O>,
}

#[derive(Clone, Copy)]
pub struct NetworkGround<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub lines: &'a [Geometry],
}

#[derive(Clone, Copy)]
pub struct RegionGround<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub area: &'a Geometry,
}

pub struct RegionRule<'a, C, E, O> {
    pub probe: &'a dyn Fn(Point) -> Result<E, String>,
    pub decide: SiteDecider<'a, C, E, O>,
}

/// Generatively realize uneven clusters along a polyline network using [`SpatialKernel`] for
/// junction detection, spatial exclusion against `remainder`, and peer spacing.
pub fn realize_along_network<F, C, E, O>(
    ground: NetworkGround<'_>,
    swath: &NetworkSwath<F, C>,
    remainder: &Remainder,
    rule: &NetworkRule<'_, C, E, O>,
    spec: NetworkRealizeSpec,
    chance: Chance,
) -> Result<Realization<O>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let k = ground.kernel;
    let junctions = detect_junctions_kernel(k, ground.lines, spec.junction_radius_m)?;
    let junction_geoms: Vec<Geometry> = junctions
        .iter()
        .map(|&p| Geometry::Point {
            coordinates: Position::XY(p),
        })
        .collect();
    let mut junction_index = BoundsIndex::default();
    for g in &junction_geoms {
        junction_index.push(k.bounds(g)?);
    }
    let occupied_index = OccupiedIndex::build(k, &remainder.occupied)?;

    let step = spec.step_m.max(1e-3);
    let mut scored: Vec<(f64, Realized<O>)> = Vec::new();
    for line in ground.lines {
        let len = k.length(line)?;
        if !len.is_finite() || len <= 0. {
            continue;
        }
        let n = ((len / step).ceil() as usize).max(1);
        for i in 0..=n {
            let frac = (i as f64 / n as f64).clamp(0., 1.);
            let pos = k.line_at(line, frac)?;
            let p = xy(pos);
            if occupied_index.claims_point(k, p, 0.)? {
                continue;
            }
            let raw = (swath.strength)(p)?;
            if !raw.is_finite() || raw <= 0. {
                continue;
            }
            let r = spec.junction_radius_m;
            let pt = Geometry::Point { coordinates: pos };
            let at_junction = junction_index
                .query(Bounds(p[0] - r, p[1] - r, p[0] + r, p[1] + r))
                .into_iter()
                .any(|j_idx| {
                    k.distance(&junction_geoms[j_idx], &pt)
                        .is_ok_and(|d| d <= r)
                });
            let eff = if at_junction {
                raw * spec.junction_boost.max(1.)
            } else {
                raw
            };
            if eff < spec.min_strength {
                continue;
            }
            let local_evidence = (rule.probe)(p, at_junction)?;
            let opp = SiteOpportunity {
                position: p,
                strength: eff,
                at_junction,
                character: &swath.character,
                local_evidence: &local_evidence,
            };
            let Some(choice) = (rule.decide)(&opp, &chance) else {
                continue;
            };
            let size = choice.characteristic_size_m.max(1e-3);
            let occ = Occupied::new(choice.footprint.clone(), choice.clearance_m);
            let rank = choice.priority.max(1e-6) * (0.75 + 0.5 * chance.unit(p));
            scored.push((
                rank,
                Realized {
                    position: p,
                    tangent: None,
                    footprint: choice.footprint,
                    at_junction,
                    strength: eff,
                    characteristic_size_m: size,
                    outcome: choice.outcome,
                    shaping: choice.shaping,
                    occupied: occ,
                },
            ));
        }
    }
    let realized = select_spaced(k, scored, &remainder.occupied, spec.spacing)?;
    let next_remainder = remainder
        .clone()
        .with_additional(realized.iter().map(|r| r.occupied.clone()));
    Ok(Realization {
        realized,
        remainder: next_remainder,
    })
}

/// Continuous parameters for generative realization across a 2D area—sample count scales
/// continuously from `area / spacing.characteristic_m^2 * oversample_density`.
#[derive(Clone, Copy, Debug)]
pub struct RegionRealizeSpec {
    pub oversample_density: f64,
    pub spacing: Spacing,
    pub min_strength: f64,
}

/// Generatively realize competing outcomes across `ground` from a [`Distribution`] and
/// [`Remainder`], skipping already-occupied ground and returning the updated [`Remainder`].
pub fn realize_in_region<F, C, E, O>(
    ground: RegionGround<'_>,
    distribution: &Distribution<F, C>,
    remainder: &Remainder,
    rule: &RegionRule<'_, C, E, O>,
    spec: RegionRealizeSpec,
    chance: Chance,
) -> Result<Realization<O>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let k = ground.kernel;
    let bounds = k.bounds(ground.area)?;
    let mask = k.prepare_area(ground.area)?;
    let area_m2 = k.area(ground.area)?;
    let cell_m2 = spec.spacing.characteristic_m.max(1e-3).powi(2);
    let bbox_m2 = ((bounds.2 - bounds.0) * (bounds.3 - bounds.1)).max(area_m2);
    let sample_count = ((bbox_m2 / cell_m2) * spec.oversample_density.max(1.))
        .ceil()
        .max(1.) as usize;

    let occupied_index = OccupiedIndex::build(k, &remainder.occupied)?;
    let scatter = Scatter::new(chance.seed(), [1, 2, 3]);
    let mut scored: Vec<(f64, Realized<O>)> = Vec::new();
    for i in 0..sample_count {
        let p = scatter.position(i, bounds);
        if !mask.covers(&Geometry::Point {
            coordinates: Position::XY(p),
        })? {
            continue;
        }
        if occupied_index.claims_point(k, p, 0.)? {
            continue;
        }
        let strength = (distribution.strength)(p)?;
        if !strength.is_finite() || strength < spec.min_strength {
            continue;
        }
        let local_evidence = (rule.probe)(p)?;
        let opp = SiteOpportunity {
            position: p,
            strength,
            at_junction: false,
            character: &distribution.character,
            local_evidence: &local_evidence,
        };
        let Some(choice) = (rule.decide)(&opp, &chance) else {
            continue;
        };
        let size = choice.characteristic_size_m.max(1e-3);
        let occ = Occupied::new(choice.footprint.clone(), choice.clearance_m);
        let rank = choice.priority.max(1e-6) * (0.75 + 0.5 * chance.unit(p));
        scored.push((
            rank,
            Realized {
                position: p,
                tangent: None,
                footprint: choice.footprint,
                at_junction: false,
                strength,
                characteristic_size_m: size,
                outcome: choice.outcome,
                shaping: choice.shaping,
                occupied: occ,
            },
        ));
    }
    let realized = select_spaced(k, scored, &remainder.occupied, spec.spacing)?;
    let next_remainder = remainder
        .clone()
        .with_additional(realized.iter().map(|r| r.occupied.clone()));
    Ok(Realization {
        realized,
        remainder: next_remainder,
    })
}

/// Generatively realize zero, one, or many competing occurrences from a [`Potential`] field over
/// `ground`, returning the same unified [`Realization`] + [`Remainder`].
pub fn realize_potential_in_region<F, E, O>(
    ground: RegionGround<'_>,
    potential: &Potential<F>,
    remainder: &Remainder,
    rule: &RegionRule<'_, (), E, O>,
    spec: RegionRealizeSpec,
    chance: Chance,
) -> Result<Realization<O>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let dist = Distribution::whole(|p| (potential.suitability)(p), ());
    realize_in_region(ground, &dist, remainder, rule, spec, chance)
}

fn select_spaced<O>(
    k: &dyn SpatialKernel,
    mut scored: Vec<(f64, Realized<O>)>,
    occupied: &[Occupied],
    spacing: Spacing,
) -> Result<Vec<Realized<O>>, String> {
    // hpc-exempt: sparse candidate competition.
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.position[0].total_cmp(&b.1.position[0]))
            .then_with(|| a.1.position[1].total_cmp(&b.1.position[1]))
    });

    let mut occ_index = BoundsIndex::default();
    let mut max_occ_clearance = 0.0f64;
    for o in occupied {
        occ_index.push(o.padded_bounds(k)?);
        max_occ_clearance = max_occ_clearance.max(o.clearance_m);
    }
    let mut kept: Vec<Realized<O>> = Vec::new();
    let mut kept_index = BoundsIndex::default();

    for (_, cand) in scored {
        let cb = k.bounds(&cand.footprint)?;
        let pad = spacing
            .characteristic_m
            .max(cand.characteristic_size_m)
            .max(max_occ_clearance);
        let search = Bounds(cb.0 - pad, cb.1 - pad, cb.2 + pad, cb.3 + pad);

        let blocked_occ = occ_index.query(search).into_iter().any(|oi| {
            let o = &occupied[oi];
            k.distance(&o.footprint, &cand.footprint)
                .is_ok_and(|d| d <= o.clearance_m)
        });
        if blocked_occ {
            continue;
        }
        let cand_pt = Geometry::Point {
            coordinates: Position::XY(cand.position),
        };
        let blocked_peer = kept_index.query(search).into_iter().any(|ki| {
            let peer = &kept[ki];
            let peer_pt = Geometry::Point {
                coordinates: Position::XY(peer.position),
            };
            let min_d =
                spacing.min_separation(peer.characteristic_size_m, cand.characteristic_size_m);
            k.distance(&peer_pt, &cand_pt).is_ok_and(|d| d < min_d)
        });
        if blocked_peer {
            continue;
        }
        kept_index.push(cb);
        kept.push(cand);
    }
    Ok(kept)
}

fn detect_junctions_kernel(
    k: &dyn SpatialKernel,
    lines: &[Geometry],
    radius_m: f64,
) -> Result<Vec<Point>, String> {
    let mut line_index = BoundsIndex::default();
    let mut line_bounds = Vec::with_capacity(lines.len());
    for line in lines {
        let b = k.bounds(line)?;
        line_index.push(b);
        line_bounds.push(b);
    }

    let mut junctions: Vec<Point> = Vec::new();
    let mut j_geoms: Vec<Geometry> = Vec::new();
    let mut j_index = BoundsIndex::default();

    for i in 0..lines.len() {
        let b = line_bounds[i];
        let query = Bounds(
            b.0 - radius_m,
            b.1 - radius_m,
            b.2 + radius_m,
            b.3 + radius_m,
        );
        for j in line_index.query(query) {
            if j <= i {
                continue;
            }
            let mut hits: Vec<Point> = Vec::new();
            if let Some(inter) = k.overlay(&lines[i], &lines[j], Overlay::Intersection)? {
                collect_points(&inter, &mut hits);
            } else if k.distance(&lines[i], &lines[j])? <= radius_m {
                let [pa, pb] = k.nearest_points(&lines[i], &lines[j])?;
                let a = xy(pa);
                let b = xy(pb);
                hits.push([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]);
            }
            for pt in hits {
                let g = Geometry::Point {
                    coordinates: Position::XY(pt),
                };
                let dup = j_index
                    .query(Bounds(
                        pt[0] - radius_m,
                        pt[1] - radius_m,
                        pt[0] + radius_m,
                        pt[1] + radius_m,
                    ))
                    .into_iter()
                    .any(|idx| k.distance(&j_geoms[idx], &g).is_ok_and(|d| d < radius_m));
                if !dup {
                    j_index.push(k.bounds(&g)?);
                    j_geoms.push(g);
                    junctions.push(pt);
                }
            }
        }
    }
    Ok(junctions)
}

fn collect_points(geom: &Geometry, out: &mut Vec<Point>) {
    match geom {
        Geometry::Point { coordinates } => out.push(xy(*coordinates)),
        Geometry::MultiPoint { coordinates } => {
            out.extend(coordinates.iter().copied().map(xy));
        }
        Geometry::LineString { coordinates } => {
            if let Some(mid) = coordinates.get(coordinates.len() / 2) {
                out.push(xy(*mid));
            }
        }
        Geometry::MultiLineString { coordinates } => {
            for line in coordinates {
                if let Some(mid) = line.get(line.len() / 2) {
                    out.push(xy(*mid));
                }
            }
        }
        Geometry::GeometryCollection { geometries } => {
            for g in geometries {
                collect_points(g, out);
            }
        }
        _ => {}
    }
}

/// Default coarse resolution state for promoted iconic landmarks along a course (existence &
/// course relationship determined; location approximate; extent/structure/composition open).
pub fn coarse_course_landmark_state() -> ResolutionState {
    ResolutionState::coarse_landmark(DimensionResolution::Open, DimensionResolution::Determined)
}

/// Default coarse resolution state for promoted iconic 2D landmarks (existence determined;
/// location & extent approximate; structure & composition open).
pub fn coarse_site_landmark_state() -> ResolutionState {
    ResolutionState::coarse_landmark(DimensionResolution::Approximate, DimensionResolution::Open)
}
