//! Generative swath-to-feature realization across courses, networks, and regions.
//!
//! All three realizers enforce:
//! - **One unified remainder contract:** [`CourseRemainder`] for 1D courses and [`SiteRemainder`]
//!   for 2D networks/regions—carrying exact cumulative accounted stretches/footprints rather than
//!   flat averaged scalars or missing remainders.
//! - **Shared spatial kernel:** junction detection, footprint discounting, area-derived sample
//!   density, and peer spacing all go through [`SpatialKernel`] and [`BoundsIndex`].
//! - **Zero fixed caps & zero coordinate-bucket IDs:** sampling density scales continuously from
//!   physical area and spacing, and promoted/discovered IDs derive from [`Lineage`].
use super::{
    commitment::{
        AccountedFootprint, AccountedInterval, CourseRemainder, Distribution, Established,
        FootprintDiscountIndex, NetworkSwath, Potential, SiteRemainder,
    },
    roles::{lineage_discovery_id, CourseInterval, CourseProfile, Spacing},
    shaping::GroundShaping,
};
use crate::{
    chance::{Chance, Scatter},
    spatial::{xy, Point},
};
use atlas_map::{
    spatial::{BoundsIndex, Overlay, SpatialKernel},
    Bounds, DimensionResolution, Geometry, Id, PopulationAccounting, Position, ResolutionState,
};
use atlas_publication::identity::Lineage;

// ---------------------------------------------------------------------------
// 1. Rare-tail landmark promotion (at coarse scales where ordinary peers stay deferred)
// ---------------------------------------------------------------------------

/// Continuous prominence criteria for promoting only iconic extreme-tail landmarks at coarse
/// scales while leaving ordinary occurrences deferred in their swath.
#[derive(Clone, Copy, Debug)]
pub struct RarePromotionSpec {
    pub min_prominence: f64,
    pub min_separation_m: f64,
    pub accounting_weight: f64,
    pub accounted_half_span_m: f64,
    pub accounted_margin_m: f64,
}

#[derive(Clone, Debug)]
pub struct RareCoursePromotion<T> {
    pub landmarks: Vec<Established<T>>,
    pub accounted: Vec<AccountedInterval>,
}

#[derive(Clone, Debug)]
pub struct RareSitePromotion<T> {
    pub landmarks: Vec<Established<T>>,
    pub accounted: Vec<AccountedFootprint>,
}

#[derive(Clone, Debug)]
pub struct RareCourseCandidate<T> {
    pub course: Id,
    pub interval: CourseInterval,
    pub prominence: f64,
    pub subject: T,
}

/// Promote only extreme-tail coarse landmarks along a course, minting IDs strictly from
/// [`Lineage`] (never rounded stations) and returning their [`AccountedInterval`]s.
pub fn promote_rare_course_landmarks<T>(
    lineage: Lineage,
    tag: &str,
    candidates: Vec<RareCourseCandidate<T>>,
    spec: RarePromotionSpec,
) -> RareCoursePromotion<T> {
    let mut scored: Vec<RareCourseCandidate<T>> = candidates
        .into_iter()
        .filter(|c| c.prominence.is_finite() && c.prominence >= spec.min_prominence)
        .collect();
    // hpc-exempt: sparse coarse-scale extreme-tail candidate ranking.
    scored.sort_by(|a, b| {
        b.prominence
            .total_cmp(&a.prominence)
            .then_with(|| a.course.cmp(&b.course))
            .then_with(|| a.interval.start_m.total_cmp(&b.interval.start_m))
    });

    let mut landmarks = Vec::new();
    let mut accounted = Vec::new();
    let mut chosen_mids: Vec<(Id, f64)> = Vec::new();
    for cand in scored {
        let mid = cand.interval.midpoint_m();
        if chosen_mids
            .iter()
            .any(|&(cid, m)| cid == cand.course && (m - mid).abs() < spec.min_separation_m)
        {
            continue;
        }
        let ordinal = landmarks.len();
        chosen_mids.push((cand.course, mid));
        let id = lineage_discovery_id(lineage, cand.course, tag, ordinal);
        let half = spec
            .accounted_half_span_m
            .max(cand.interval.length_m() * 0.5);
        let acc_interval = CourseInterval::new(
            cand.course,
            (mid - half).max(0.),
            (mid + half).min(cand.interval.total_m),
            cand.interval.total_m,
        );
        accounted.push(AccountedInterval::new(
            acc_interval,
            spec.accounted_margin_m,
            spec.accounting_weight,
        ));
        landmarks.push(Established::generated(id, cand.subject).with_resolution(
            ResolutionState::coarse_landmark(
                DimensionResolution::Open,
                DimensionResolution::Determined,
            ),
        ));
    }
    RareCoursePromotion {
        landmarks,
        accounted,
    }
}

#[derive(Clone, Debug)]
pub struct RareSiteCandidate<T> {
    pub footprint: Geometry,
    pub characteristic_m: f64,
    pub prominence: f64,
    pub subject: T,
}

/// Promote only extreme-tail 2D landmarks at coarse scale using [`SpatialKernel::distance`] for
/// separation, [`Lineage`] for IDs, and real footprint geometries for [`AccountedFootprint`].
pub fn promote_rare_site_landmarks<T>(
    k: &dyn SpatialKernel,
    lineage: Lineage,
    scope_id: Id,
    tag: &str,
    candidates: Vec<RareSiteCandidate<T>>,
    spec: RarePromotionSpec,
) -> Result<RareSitePromotion<T>, String> {
    let mut scored: Vec<(Point, RareSiteCandidate<T>)> = Vec::new();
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
            .then_with(|| a.0[0].total_cmp(&b.0[0]))
            .then_with(|| a.0[1].total_cmp(&b.0[1]))
    });

    let mut landmarks = Vec::new();
    let mut accounted = Vec::new();
    let mut chosen_geoms: Vec<Geometry> = Vec::new();
    let mut chosen_index = BoundsIndex::default();
    for (_, cand) in scored {
        let cb = k.bounds(&cand.footprint)?;
        let pad = spec.min_separation_m;
        let nearby = chosen_index.query(Bounds(cb.0 - pad, cb.1 - pad, cb.2 + pad, cb.3 + pad));
        let mut too_close = false;
        for idx in nearby {
            if k.distance(&chosen_geoms[idx], &cand.footprint)? < spec.min_separation_m {
                too_close = true;
                break;
            }
        }
        if too_close {
            continue;
        }
        let ordinal = landmarks.len();
        let id = lineage_discovery_id(lineage, scope_id, tag, ordinal);
        chosen_index.push(cb);
        chosen_geoms.push(cand.footprint.clone());
        accounted.push(AccountedFootprint::new(
            cand.footprint,
            cand.characteristic_m.max(spec.accounted_half_span_m * 2.),
            spec.accounted_margin_m,
            spec.accounting_weight,
        ));
        landmarks.push(Established::generated(id, cand.subject).with_resolution(
            ResolutionState::coarse_landmark(
                DimensionResolution::Approximate,
                DimensionResolution::Open,
            ),
        ));
    }
    Ok(RareSitePromotion {
        landmarks,
        accounted,
    })
}

// ---------------------------------------------------------------------------
// 2. Generative Course Realization (unified CourseRemainder contract)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct CourseOpportunity<'a, C, E> {
    pub station_m: f64,
    pub position: Point,
    pub tangent: Point,
    pub residual_intensity: f64,
    pub swath_character: &'a C,
    pub local_evidence: &'a E,
}

#[derive(Clone, Debug)]
pub struct CourseOutcome<O> {
    pub outcome: O,
    pub half_span_m: f64,
    pub priority: f64,
    pub accounting_weight: f64,
    pub accounting_margin_m: f64,
    pub shaping: Vec<GroundShaping>,
}

#[derive(Clone, Copy, Debug)]
pub struct CourseRealizeSpec {
    pub sample_step_m: f64,
    pub spacing: Spacing,
    pub min_residual_intensity: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RealizedCourse<O> {
    pub interval: CourseInterval,
    pub peak_station_m: f64,
    pub peak_point: Point,
    pub tangent: Point,
    pub residual_intensity: f64,
    pub outcome: O,
    pub shaping: Vec<GroundShaping>,
    pub accounted: AccountedInterval,
}

/// Complete result of [`realize_along_course`]: realized peer occurrences plus the spatially exact
/// cumulative [`CourseRemainder`] (never flattened to an average and never skipping discounting).
#[derive(Clone, Debug)]
pub struct CourseRealization<O, C> {
    pub realized: Vec<RealizedCourse<O>>,
    pub remainder: CourseRemainder<C>,
}

pub type CourseDecider<'a, C, E, O> =
    &'a dyn Fn(&CourseOpportunity<'_, C, E>, &Chance) -> Option<CourseOutcome<O>>;

pub struct CourseRule<'a, C, E, O> {
    pub probe: &'a dyn Fn(Point, f64) -> Result<E, String>,
    pub decide: CourseDecider<'a, C, E, O>,
}

/// Generatively realize zero, one, or many competing outcomes along a [`CourseProfile`] from
/// a [`CourseRemainder`] (swaths + cumulative accounted stretches), returning realized features
/// and the updated spatially exact [`CourseRemainder`] for finer child maps.
pub fn realize_along_course<C, E, O>(
    k: &dyn SpatialKernel,
    profile: &CourseProfile,
    input: &CourseRemainder<C>,
    rule: &CourseRule<'_, C, E, O>,
    spec: CourseRealizeSpec,
    chance: Chance,
) -> Result<CourseRealization<O, C>, String>
where
    C: Clone,
{
    let step = spec.sample_step_m.max(1e-3);
    let total = profile.total_m();
    let mut candidates: Vec<(f64, RealizedCourse<O>)> = Vec::new();

    for swath in &input.swaths {
        if swath.interval.course != profile.course || swath.interval.length_m() <= 0. {
            continue;
        }
        let len = swath.interval.length_m();
        let steps = ((len / step).ceil() as usize).max(1);
        for i in 0..=steps {
            let station_m = (swath.interval.start_m + i as f64 * step).min(swath.interval.end_m);
            let residual = swath.residual_at(station_m, &input.accounted);
            if residual < spec.min_residual_intensity {
                continue;
            }
            let (position, tangent) = profile.sample_at(k, station_m)?;
            let local_evidence = (rule.probe)(position, station_m)?;
            let opp = CourseOpportunity {
                station_m,
                position,
                tangent,
                residual_intensity: residual,
                swath_character: &swath.character,
                local_evidence: &local_evidence,
            };
            let Some(choice) = (rule.decide)(&opp, &chance) else {
                continue;
            };
            let half = choice.half_span_m.max(step * 0.5);
            let interval = CourseInterval::new(
                profile.course,
                (station_m - half).max(0.),
                (station_m + half).min(total),
                total,
            );
            let acc = AccountedInterval::new(
                interval,
                choice.accounting_margin_m.max(0.),
                choice.accounting_weight,
            );
            let rank = choice.priority.max(1e-6) * (0.75 + 0.5 * chance.unit(position));
            candidates.push((
                rank,
                RealizedCourse {
                    interval,
                    peak_station_m: station_m,
                    peak_point: position,
                    tangent,
                    residual_intensity: residual,
                    outcome: choice.outcome,
                    shaping: choice.shaping,
                    accounted: acc,
                },
            ));
        }
    }

    // hpc-exempt: sparse candidate ranking along one course.
    candidates.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.peak_station_m.total_cmp(&b.1.peak_station_m))
    });

    let mut realized: Vec<RealizedCourse<O>> = Vec::new();
    let mut cumulative_accounted: Vec<AccountedInterval> = input.accounted.clone();
    for (_, cand) in candidates {
        let cand_size = cand.interval.length_m();
        let blocked_established = input.accounted.iter().any(|a| {
            if a.interval.course != profile.course || a.weight <= 0.5 {
                return false;
            }
            let min_d = spec
                .spacing
                .min_separation(a.interval.length_m(), cand_size);
            (a.interval.midpoint_m() - cand.peak_station_m).abs() < min_d
                || a.interval.overlap_m(cand.interval) > 0.
        });
        if blocked_established {
            continue;
        }
        let blocked_peer = realized.iter().any(|r| {
            let min_d = spec
                .spacing
                .min_separation(r.interval.length_m(), cand_size);
            (r.peak_station_m - cand.peak_station_m).abs() < min_d
                || r.interval.overlap_m(cand.interval) > 0.
        });
        if blocked_peer {
            continue;
        }
        cumulative_accounted.push(cand.accounted);
        realized.push(cand);
    }

    // hpc-exempt: sparse realized course features sorted upstream-to-downstream.
    realized.sort_by(|a, b| a.peak_station_m.total_cmp(&b.peak_station_m));

    let remainder_swaths = input
        .swaths
        .iter()
        .cloned()
        .map(|mut sw| {
            sw.accounting = PopulationAccounting::UnresolvedRemainder;
            sw
        })
        .collect();
    Ok(CourseRealization {
        realized,
        remainder: CourseRemainder::new(remainder_swaths, cumulative_accounted),
    })
}

// ---------------------------------------------------------------------------
// 3. Generative Network & Region Realization (unified SiteRemainder contract)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct SiteOpportunity<'a, C, E> {
    pub position: Point,
    pub residual_intensity: f64,
    pub at_junction: bool,
    pub character: &'a C,
    pub local_evidence: &'a E,
}

#[derive(Clone, Debug)]
pub struct SiteOutcome<O> {
    pub outcome: O,
    /// Asymmetric physical footprint geometry (or point locus when extent is still open).
    pub footprint: Geometry,
    pub characteristic_size_m: f64,
    pub priority: f64,
    pub accounting_weight: f64,
    pub accounting_falloff_m: f64,
    pub shaping: Vec<GroundShaping>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RealizedSite<O> {
    pub position: Point,
    pub residual_intensity: f64,
    pub at_junction: bool,
    pub characteristic_size_m: f64,
    pub outcome: O,
    pub shaping: Vec<GroundShaping>,
    pub accounted: AccountedFootprint,
}

/// Unified result returned by **every** 2D realizer (`realize_along_network`,
/// `realize_in_region`, `realize_potential_in_region`): realized occurrences plus the spatially
/// exact cumulative [`SiteRemainder`] for finer child passes.
#[derive(Clone, Debug)]
pub struct SiteRealization<O> {
    pub realized: Vec<RealizedSite<O>>,
    pub remainder: SiteRemainder,
}

#[derive(Clone, Copy, Debug)]
pub struct NetworkRealizeSpec {
    pub step_m: f64,
    pub spacing: Spacing,
    pub junction_radius_m: f64,
    pub junction_boost: f64,
    pub min_residual_intensity: f64,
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
/// junction detection, asymmetric footprint discounting, and peer spacing, returning the unified
/// [`SiteRealization`] with cumulative [`SiteRemainder`].
pub fn realize_along_network<F, C, E, O>(
    ground: NetworkGround<'_>,
    swath: &NetworkSwath<F, C>,
    remainder: &SiteRemainder,
    rule: &NetworkRule<'_, C, E, O>,
    spec: NetworkRealizeSpec,
    chance: Chance,
) -> Result<SiteRealization<O>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let k = ground.kernel;
    let lines = ground.lines;
    let junctions = detect_junctions_kernel(k, lines, spec.junction_radius_m)?;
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
    let discount_index = FootprintDiscountIndex::build(k, &remainder.accounted)?;

    let step = spec.step_m.max(1e-3);
    let mut scored: Vec<(f64, RealizedSite<O>)> = Vec::new();
    for line in lines {
        let len = k.length(line)?;
        if !len.is_finite() || len <= 0. {
            continue;
        }
        let n = ((len / step).ceil() as usize).max(1);
        for i in 0..=n {
            let frac = (i as f64 / n as f64).clamp(0., 1.);
            let pos = k.line_at(line, frac)?;
            let p = xy(pos);
            let raw = (swath.intensity)(p)?;
            let residual = discount_index.discount(k, raw, p)?;
            if residual <= 0. {
                continue;
            }
            let r = spec.junction_radius_m;
            let pt = Geometry::Point { coordinates: pos };
            let mut at_junction = false;
            for j_idx in junction_index.query(Bounds(p[0] - r, p[1] - r, p[0] + r, p[1] + r)) {
                if k.distance(&junction_geoms[j_idx], &pt)? <= r {
                    at_junction = true;
                    break;
                }
            }
            let eff = if at_junction {
                residual * spec.junction_boost.max(1.)
            } else {
                residual
            };
            if eff < spec.min_residual_intensity {
                continue;
            }
            let local_evidence = (rule.probe)(p, at_junction)?;
            let opp = SiteOpportunity {
                position: p,
                residual_intensity: eff,
                at_junction,
                character: &swath.character,
                local_evidence: &local_evidence,
            };
            let Some(choice) = (rule.decide)(&opp, &chance) else {
                continue;
            };
            let size = choice.characteristic_size_m.max(1e-3);
            let acc = AccountedFootprint::new(
                choice.footprint,
                size,
                choice.accounting_falloff_m,
                choice.accounting_weight,
            );
            let rank = choice.priority.max(1e-6) * (0.75 + 0.5 * chance.unit(p));
            scored.push((
                rank,
                RealizedSite {
                    position: p,
                    residual_intensity: eff,
                    at_junction,
                    characteristic_size_m: size,
                    outcome: choice.outcome,
                    shaping: choice.shaping,
                    accounted: acc,
                },
            ));
        }
    }
    let realized = select_spaced_sites(k, scored, &remainder.accounted, spec.spacing)?;
    let next_remainder = remainder
        .clone()
        .with_additional(realized.iter().map(|r| r.accounted.clone()));
    Ok(SiteRealization {
        realized,
        remainder: next_remainder,
    })
}

/// Continuous parameters for generative realization across a 2D area—sample count derives
/// continuously from `area / spacing.characteristic_m^2 * oversample_density` (no fixed cap).
#[derive(Clone, Copy, Debug)]
pub struct RegionRealizeSpec {
    /// Expected number of probe candidates per `spacing.characteristic_m^2` cell (e.g. `4.0..=16.0`).
    pub oversample_density: f64,
    pub spacing: Spacing,
    pub min_residual_intensity: f64,
}

/// Generatively realize competing outcomes across `ground` from a [`Distribution`] and cumulative
/// [`SiteRemainder`], returning both realized sites and the updated [`SiteRemainder`].
pub fn realize_in_region<F, C, E, O>(
    ground: RegionGround<'_>,
    distribution: &Distribution<F, C>,
    remainder: &SiteRemainder,
    rule: &RegionRule<'_, C, E, O>,
    spec: RegionRealizeSpec,
    chance: Chance,
) -> Result<SiteRealization<O>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let k = ground.kernel;
    let bounds = k.bounds(ground.area)?;
    let mask = k.prepare_area(ground.area)?;
    let area_m2 = k.area(ground.area)?;
    let cell_m2 = spec.spacing.characteristic_m.max(1e-3).powi(2);
    // Continuous candidate count derived from physical area and characteristic spacing.
    let bbox_m2 = ((bounds.2 - bounds.0) * (bounds.3 - bounds.1)).max(area_m2);
    let sample_count = ((bbox_m2 / cell_m2) * spec.oversample_density.max(1.))
        .ceil()
        .max(1.) as usize;

    let discount_index = FootprintDiscountIndex::build(k, &remainder.accounted)?;
    let scatter = Scatter::new(chance.seed(), [1, 2, 3]);
    let mut scored: Vec<(f64, RealizedSite<O>)> = Vec::new();
    for i in 0..sample_count {
        let p = scatter.position(i, bounds);
        if !mask.covers(&Geometry::Point {
            coordinates: Position::XY(p),
        })? {
            continue;
        }
        let raw = (distribution.intensity)(p)?;
        let residual = discount_index.discount(k, raw, p)?;
        if residual < spec.min_residual_intensity {
            continue;
        }
        let local_evidence = (rule.probe)(p)?;
        let opp = SiteOpportunity {
            position: p,
            residual_intensity: residual,
            at_junction: false,
            character: &distribution.character,
            local_evidence: &local_evidence,
        };
        let Some(choice) = (rule.decide)(&opp, &chance) else {
            continue;
        };
        let size = choice.characteristic_size_m.max(1e-3);
        let acc = AccountedFootprint::new(
            choice.footprint,
            size,
            choice.accounting_falloff_m,
            choice.accounting_weight,
        );
        let rank = choice.priority.max(1e-6) * (0.75 + 0.5 * chance.unit(p));
        scored.push((
            rank,
            RealizedSite {
                position: p,
                residual_intensity: residual,
                at_junction: false,
                characteristic_size_m: size,
                outcome: choice.outcome,
                shaping: choice.shaping,
                accounted: acc,
            },
        ));
    }
    let realized = select_spaced_sites(k, scored, &remainder.accounted, spec.spacing)?;
    let next_remainder = remainder
        .clone()
        .with_additional(realized.iter().map(|r| r.accounted.clone()));
    Ok(SiteRealization {
        realized,
        remainder: next_remainder,
    })
}

/// Generatively realize zero, one, or many competing occurrences from a [`Potential`] field over
/// `ground`, returning the same unified [`SiteRealization`] + [`SiteRemainder`].
pub fn realize_potential_in_region<F, E, O>(
    ground: RegionGround<'_>,
    potential: &Potential<F>,
    remainder: &SiteRemainder,
    rule: &RegionRule<'_, (), E, O>,
    spec: RegionRealizeSpec,
    chance: Chance,
) -> Result<SiteRealization<O>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let dist = Distribution::whole(|p| (potential.suitability)(p), ());
    realize_in_region(ground, &dist, remainder, rule, spec, chance)
}

fn select_spaced_sites<O>(
    k: &dyn SpatialKernel,
    mut scored: Vec<(f64, RealizedSite<O>)>,
    accounted: &[AccountedFootprint],
    spacing: Spacing,
) -> Result<Vec<RealizedSite<O>>, String> {
    // hpc-exempt: sparse scatter/network candidate competition.
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.position[0].total_cmp(&b.1.position[0]))
            .then_with(|| a.1.position[1].total_cmp(&b.1.position[1]))
    });

    let mut acc_index = BoundsIndex::default();
    let mut max_acc_char = 0.0f64;
    for a in accounted {
        acc_index.push(k.bounds(&a.footprint)?);
        max_acc_char = max_acc_char.max(a.characteristic_m);
    }
    let mut kept: Vec<RealizedSite<O>> = Vec::new();
    let mut kept_index = BoundsIndex::default();

    for (_, cand) in scored {
        let cand_pt = Geometry::Point {
            coordinates: Position::XY(cand.position),
        };
        let cb = k.bounds(&cand.accounted.footprint)?;
        let search_pad = spacing
            .characteristic_m
            .max(cand.characteristic_size_m)
            .max(max_acc_char);
        let search = Bounds(
            cb.0 - search_pad,
            cb.1 - search_pad,
            cb.2 + search_pad,
            cb.3 + search_pad,
        );

        let mut blocked = false;
        for ai in acc_index.query(search) {
            let a = &accounted[ai];
            if a.weight <= 0.5 {
                continue;
            }
            let min_d = spacing.min_separation(a.characteristic_m, cand.characteristic_size_m);
            if k.distance(&a.footprint, &cand_pt)? < min_d * 0.5 {
                blocked = true;
                break;
            }
        }
        if blocked {
            continue;
        }
        for ki in kept_index.query(search) {
            let peer = &kept[ki];
            let peer_pt = Geometry::Point {
                coordinates: Position::XY(peer.position),
            };
            let min_d =
                spacing.min_separation(peer.characteristic_size_m, cand.characteristic_size_m);
            if k.distance(&peer_pt, &cand_pt)? < min_d {
                blocked = true;
                break;
            }
        }
        if blocked {
            continue;
        }
        kept_index.push(cb);
        kept.push(cand);
    }
    Ok(kept)
}

/// Detect network intersections and near-contact junctions exclusively through [`SpatialKernel`]
/// overlays, distances, and an R-tree envelope index.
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
