//! Generative swath-to-feature realization across courses, networks, and regions.
//!
//! Every geographic domain follows one coherent scale rhythm:
//! 1. **Coarse deferral + rare promotion** ([`promote_rare_course_landmarks`],
//!    [`promote_rare_site_landmarks`]): when ordinary instances are sub-scale
//!    ([`super::commitment::ResolutionMode::DeferToSwath`]), leave the broad corridor/belt as an
//!    unresolved swath and promote *only* rare extreme-tail landmarks to [`Established`],
//!    recording their [`AccountedInterval`] / [`AccountedFootprint`] immediately.
//! 2. **Generative realization** ([`realize_along_course`], [`realize_along_network`],
//!    [`realize_in_region`], [`realize_potential_in_region`]): at finer scales, discount
//!    already-established landmarks from parent `WholePopulation` swaths, sample local domain
//!    evidence + deterministic [`Chance`], generatively select among **competing morphological
//!    outcomes** (e.g. rapids vs single drop vs cataract; canyon vs scarp vs spire cluster;
//!    stratovolcano vs cinder field) with zero arbitrary per-parent count caps, attach
//!    [`GroundShaping`] directives, and emit [`Accounting::UnresolvedRemainder`] swaths for even
//!    finer maps.
use super::{
    commitment::{
        AccountedFootprint, AccountedInterval, CourseSwath, Distribution, Established,
        NetworkSwath, Potential,
    },
    roles::{
        deterministic_course_id, deterministic_site_id, CourseInterval, CourseProfile, Spacing,
    },
    shaping::GroundShaping,
};
use crate::{
    chance::{Chance, Scatter},
    spatial::Point,
};
use atlas_map::{
    spatial::SpatialKernel, DimensionResolution, Geometry, Id, PopulationAccounting, Position,
    ResolutionState,
};

// ---------------------------------------------------------------------------
// 1. Rare-tail landmark promotion (at coarse DeferToSwath scales)
// ---------------------------------------------------------------------------

/// Continuous prominence criteria for promoting only iconic extreme-tail landmarks at coarse
/// scales while leaving ordinary occurrences deferred in their swath.
#[derive(Clone, Copy, Debug)]
pub struct RarePromotionSpec {
    /// Minimum prominence score required for an iconic coarse-scale landmark.
    pub min_prominence: f64,
    /// Minimum separation (metres) between promoted rare landmarks so giants do not cluster on
    /// the same coarse escarpment or belt peak.
    pub min_separation_m: f64,
    /// Accounting weight (`0..=1`) subtracted from the parent `WholePopulation` swath around each
    /// promoted landmark.
    pub accounting_weight: f64,
    /// Half-width (metres) of each promoted landmark's accounted stretch/footprint.
    pub accounted_half_span_m: f64,
    /// Smooth falloff margin (metres) outside the accounted course stretch.
    pub accounted_margin_m: f64,
}

/// Result of rare-landmark promotion: the promoted [`Established`] landmarks plus the accounted
/// support child scales must discount from the parent swath.
#[derive(Clone, Debug)]
pub struct RareCoursePromotion<T> {
    pub landmarks: Vec<Established<T>>,
    pub accounted: Vec<AccountedInterval>,
}

/// Result of rare-landmark promotion across a 2D area or network.
#[derive(Clone, Debug)]
pub struct RareSitePromotion<T> {
    pub landmarks: Vec<Established<T>>,
    pub accounted: Vec<AccountedFootprint>,
}

/// Candidate for rare coarse-scale promotion along a course.
#[derive(Clone, Debug)]
pub struct RareCourseCandidate<T> {
    pub course: Id,
    pub interval: CourseInterval,
    pub prominence: f64,
    pub subject: T,
}

/// Promote only extreme-tail coarse landmarks along a course (e.g. a Niagara-class Major Falls
/// where a high-discharge trunk crosses a major escarpment), leaving ordinary steep stretches
/// deferred in their [`CourseSwath`].
pub fn promote_rare_course_landmarks<T>(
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
        chosen_mids.push((cand.course, mid));
        let id = deterministic_course_id(
            cand.course,
            tag,
            mid,
            (spec.accounted_half_span_m * 0.5).max(1.),
        );
        let half = spec.accounted_half_span_m.max(cand.interval.length_m() * 0.5);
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
        landmarks.push(
            Established::generated(id, cand.subject).with_resolution(
                ResolutionState::coarse_landmark(
                    DimensionResolution::Open,
                    DimensionResolution::Determined,
                ),
            ),
        );
    }
    RareCoursePromotion {
        landmarks,
        accounted,
    }
}

/// Candidate for rare coarse-scale promotion at a 2D site (e.g. continental caldera giant or
/// grand marshland).
#[derive(Clone, Debug)]
pub struct RareSiteCandidate<T> {
    pub position: Point,
    pub prominence: f64,
    pub subject: T,
}

/// Promote only extreme-tail 2D landmarks at coarse scale, returning both [`Established`]
/// records and their [`AccountedFootprint`]s so child scales discount them cleanly.
pub fn promote_rare_site_landmarks<T>(
    scope_id: Id,
    tag: &str,
    candidates: Vec<RareSiteCandidate<T>>,
    spec: RarePromotionSpec,
) -> RareSitePromotion<T> {
    let mut scored: Vec<RareSiteCandidate<T>> = candidates
        .into_iter()
        .filter(|c| c.prominence.is_finite() && c.prominence >= spec.min_prominence)
        .collect();
    // hpc-exempt: sparse coarse-scale extreme-tail candidate ranking.
    scored.sort_by(|a, b| {
        b.prominence
            .total_cmp(&a.prominence)
            .then_with(|| a.position[0].total_cmp(&b.position[0]))
            .then_with(|| a.position[1].total_cmp(&b.position[1]))
    });

    let mut landmarks = Vec::new();
    let mut accounted = Vec::new();
    let mut chosen: Vec<Point> = Vec::new();
    for cand in scored {
        if chosen.iter().any(|p| {
            (p[0] - cand.position[0]).hypot(p[1] - cand.position[1]) < spec.min_separation_m
        }) {
            continue;
        }
        chosen.push(cand.position);
        let id = deterministic_site_id(
            scope_id,
            tag,
            cand.position,
            (spec.accounted_half_span_m * 0.5).max(1.),
        );
        accounted.push(AccountedFootprint::new(
            cand.position,
            spec.accounted_half_span_m,
            spec.accounting_weight,
        ));
        landmarks.push(
            Established::generated(id, cand.subject).with_resolution(
                ResolutionState::coarse_landmark(
                    DimensionResolution::Open,
                    DimensionResolution::Determined,
                ),
            ),
        );
    }
    RareSitePromotion {
        landmarks,
        accounted,
    }
}

// ---------------------------------------------------------------------------
// 2. Generative Course Realization (CourseSwath -> competing outcomes + remainder)
// ---------------------------------------------------------------------------

/// Context passed to a domain decision closure when generatively realizing a [`CourseSwath`].
#[derive(Clone, Copy, Debug)]
pub struct CourseOpportunity<'a, C, E> {
    pub station_m: f64,
    pub position: Point,
    pub tangent: Point,
    /// Remaining swath intensity after discounting already-established stretches.
    pub residual_intensity: f64,
    /// Swath qualitative character inherited from parent or local steep-corridor probe.
    pub swath_character: &'a C,
    /// Refined local physical evidence sampled at `position` (slope, rock hardness contrast, etc.).
    pub local_evidence: &'a E,
}

/// Domain choice returned when an opportunity along a course resolves into a concrete outcome.
#[derive(Clone, Debug)]
pub struct CourseOutcome<O> {
    /// Competing morphological outcome chosen by the domain (e.g. Rapids vs SingleDrop vs Cataract).
    pub outcome: O,
    /// Physical half-length (metres) occupied along the course by this realized feature.
    pub half_span_m: f64,
    /// Relative score used for spatial competition when nearby stations both qualify.
    pub priority: f64,
    /// Fraction (`0..=1`) of local swath intensity consumed by this realized outcome.
    pub accounting_weight: f64,
    /// Smooth falloff margin (metres) outside `half_span_m` when discounting the swath.
    pub accounting_margin_m: f64,
    /// Optional terrain/bed shaping directives so physical elevation agrees with this feature.
    pub shaping: Vec<GroundShaping>,
}

/// Parameters controlling generative realization along a [`CourseProfile`].
#[derive(Clone, Copy, Debug)]
pub struct CourseRealizeSpec {
    /// Physical sampling step along each swath (metres).
    pub sample_step_m: f64,
    /// Characteristic spacing and clustering along the course (allows 0, 1, or many occurrences
    /// along one river with no hard count cap).
    pub spacing: Spacing,
    /// Minimum residual swath intensity required to evaluate an opportunity.
    pub min_residual_intensity: f64,
    /// Fraction (`0..=1`) of unconsumed swath intensity carried forward as `UnresolvedRemainder`
    /// for finer child scales (`0.` emits no remainder; `0.5..=0.85` retains sub-scale capacity).
    pub carry_remainder_share: f64,
}

/// One concretely realized occurrence along a course.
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

/// Complete result of [`realize_along_course`]: realized peer occurrences plus unresolved
/// remainder swaths for even finer child scales.
#[derive(Clone, Debug)]
pub struct CourseRealization<O, C> {
    pub realized: Vec<RealizedCourse<O>>,
    pub remainder: Vec<CourseSwath<C>>,
}

/// Decision closure selecting a competing course outcome (or `None`) from an opportunity.
pub type CourseDecider<'a, C, E, O> =
    &'a dyn Fn(&CourseOpportunity<'_, C, E>, &Chance) -> Option<CourseOutcome<O>>;

/// Domain probe and decision rule for [`realize_along_course`].
pub struct CourseRule<'a, C, E, O> {
    pub probe: &'a dyn Fn(Point, f64) -> Result<E, String>,
    pub decide: CourseDecider<'a, C, E, O>,
}

/// Generatively realize zero, one, or many discrete occurrences along a [`CourseProfile`] from
/// inherited or probed [`CourseSwath`]s, discounting `accounted` established stretches, sampling
/// refined local evidence + [`Chance`], and selecting among competing domain outcomes.
pub fn realize_along_course<C, E, O>(
    profile: &CourseProfile,
    swaths: &[CourseSwath<C>],
    accounted: &[AccountedInterval],
    rule: &CourseRule<'_, C, E, O>,
    spec: CourseRealizeSpec,
    chance: Chance,
) -> Result<CourseRealization<O, C>, String>
where
    C: Clone,
{
    let step = spec.sample_step_m.max(1.);
    let total = profile.total_m();
    let mut candidates: Vec<(f64, RealizedCourse<O>)> = Vec::new();

    for swath in swaths {
        if swath.interval.course != profile.course || swath.interval.length_m() <= 0. {
            continue;
        }
        let len = swath.interval.length_m();
        let steps = ((len / step).ceil() as usize).max(1);
        for i in 0..=steps {
            let station_m = (swath.interval.start_m + i as f64 * step).min(swath.interval.end_m);
            let residual = swath.residual_at(station_m, accounted);
            if residual < spec.min_residual_intensity {
                continue;
            }
            let (position, tangent) = profile.sample_at(station_m);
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
    let mut all_accounted: Vec<AccountedInterval> = accounted.to_vec();
    for (_, cand) in candidates {
        let cand_size = cand.interval.length_m();
        let blocked_established = accounted.iter().any(|a| {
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
        let blocked_peer = realized.iter().any(|k| {
            let min_d = spec
                .spacing
                .min_separation(k.interval.length_m(), cand_size);
            (k.peak_station_m - cand.peak_station_m).abs() < min_d
                || k.interval.overlap_m(cand.interval) > 0.
        });
        if blocked_peer {
            continue;
        }
        all_accounted.push(cand.accounted);
        realized.push(cand);
    }

    // Sort realized results in upstream-to-downstream physical station order for clean consumption.
    // hpc-exempt: sparse realized course features.
    realized.sort_by(|a, b| a.peak_station_m.total_cmp(&b.peak_station_m));

    // Emit UnresolvedRemainder swaths for sub-segments that still hold positive residual capacity.
    let mut remainder = Vec::new();
    let share = spec.carry_remainder_share.clamp(0., 1.);
    if share > 0. {
        for swath in swaths {
            if swath.interval.course != profile.course || swath.interval.length_m() <= 0. {
                continue;
            }
            let samples = ((swath.interval.length_m() / step).ceil() as usize).clamp(2, 64);
            let mut sum_res = 0.0f64;
            for i in 0..=samples {
                let s = swath.interval.start_m
                    + swath.interval.length_m() * (i as f64 / samples as f64);
                let mut explained = 0.0f64;
                for a in &all_accounted {
                    let cov = a.coverage_at(profile.course, s);
                    if cov > 0. {
                        explained = 1. - (1. - explained) * (1. - cov);
                    }
                }
                sum_res += swath.intensity * (1. - explained);
            }
            let mean_res = (sum_res / (samples + 1) as f64) * share;
            if mean_res >= spec.min_residual_intensity * 0.25 {
                remainder.push(CourseSwath {
                    interval: swath.interval,
                    intensity: mean_res,
                    character: swath.character.clone(),
                    accounting: PopulationAccounting::UnresolvedRemainder,
                });
            }
        }
    }

    Ok(CourseRealization {
        realized,
        remainder,
    })
}

// ---------------------------------------------------------------------------
// 3. Generative Network & Region Realization (competing outcomes + accounting)
// ---------------------------------------------------------------------------

/// Context passed to a domain decision closure for 2D network or region realization.
#[derive(Clone, Copy, Debug)]
pub struct SiteOpportunity<'a, C, E> {
    pub position: Point,
    pub residual_intensity: f64,
    pub at_junction: bool,
    pub character: &'a C,
    pub local_evidence: &'a E,
}

/// Domain choice returned when a 2D site opportunity resolves into a concrete outcome.
#[derive(Clone, Debug)]
pub struct SiteOutcome<O> {
    pub outcome: O,
    pub characteristic_size_m: f64,
    pub priority: f64,
    pub accounting_weight: f64,
    pub shaping: Vec<GroundShaping>,
}

/// One concretely realized 2D occurrence (on a network or in a region).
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

/// Parameters for generative realization along a fracture, ridge, or route network.
#[derive(Clone, Copy, Debug)]
pub struct NetworkRealizeSpec {
    pub step_m: f64,
    pub spacing: Spacing,
    /// Distance within which two network segments count as forming a junction/intersection.
    pub junction_radius_m: f64,
    /// Multiplicative boost applied to residual intensity near a network junction.
    pub junction_boost: f64,
    /// Minimum residual intensity required to evaluate an opportunity.
    pub min_residual_intensity: f64,
}

/// Decision closure selecting a competing 2D site outcome (or `None`) from an opportunity.
pub type SiteDecider<'a, C, E, O> =
    &'a dyn Fn(&SiteOpportunity<'_, C, E>, &Chance) -> Option<SiteOutcome<O>>;

/// Domain probe and decision rule for [`realize_along_network`].
pub struct NetworkRule<'a, C, E, O> {
    pub probe: &'a dyn Fn(Point, bool) -> Result<E, String>,
    pub decide: SiteDecider<'a, C, E, O>,
}

/// Spatial kernel and domain polygon over which regional realization runs.
#[derive(Clone, Copy)]
pub struct RegionGround<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub area: &'a Geometry,
}

/// Domain probe and decision rule for [`realize_in_region`] and [`realize_potential_in_region`].
pub struct RegionRule<'a, C, E, O> {
    pub probe: &'a dyn Fn(Point) -> Result<E, String>,
    pub decide: SiteDecider<'a, C, E, O>,
}

/// Generatively realize uneven clusters along a polyline network from a [`NetworkSwath`],
/// automatically discounting `accounted` established giants, favoring structural junctions,
/// choosing competing domain outcomes, and returning newly accounted footprints + shaping.
pub fn realize_along_network<F, C, E, O>(
    lines: &[Vec<Point>],
    swath: &NetworkSwath<F, C>,
    accounted: &[AccountedFootprint],
    rule: &NetworkRule<'_, C, E, O>,
    spec: NetworkRealizeSpec,
    chance: Chance,
) -> Result<Vec<RealizedSite<O>>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let junctions = detect_junctions(lines, spec.junction_radius_m);
    let step = spec.step_m.max(1.);
    let mut scored: Vec<(f64, RealizedSite<O>)> = Vec::new();
    for (li, line) in lines.iter().enumerate() {
        let Some(prof) =
            CourseProfile::from_points(Id::v5(Id::NIL, &li.to_le_bytes()), line.clone())
        else {
            continue;
        };
        let n = ((prof.total_m() / step).ceil() as usize).max(1);
        for i in 0..=n {
            let s = (i as f64 * step).min(prof.total_m());
            let (p, _) = prof.sample_at(s);
            let raw = (swath.intensity)(p)?;
            let residual = swath.residual_at(raw, p, accounted);
            if residual <= 0. {
                continue;
            }
            let at_junction = junctions
                .iter()
                .any(|&j| (j[0] - p[0]).hypot(j[1] - p[1]) <= spec.junction_radius_m);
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
            let size = choice.characteristic_size_m.max(1.);
            let acc = AccountedFootprint::new(p, size * 0.5, choice.accounting_weight);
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
    Ok(select_spaced_sites(scored, accounted, spec.spacing))
}

/// Parameters for generative realization across a 2D area from a [`Distribution`] or [`Potential`].
#[derive(Clone, Copy, Debug)]
pub struct RegionRealizeSpec {
    pub sample_count: usize,
    pub spacing: Spacing,
    pub min_residual_intensity: f64,
}

/// Generatively realize competing outcomes across `ground` from a parent [`Distribution`],
/// automatically discounting `accounted` established giants when `WholePopulation`.
pub fn realize_in_region<F, C, E, O>(
    ground: RegionGround<'_>,
    distribution: &Distribution<F, C>,
    accounted: &[AccountedFootprint],
    rule: &RegionRule<'_, C, E, O>,
    spec: RegionRealizeSpec,
    chance: Chance,
) -> Result<Vec<RealizedSite<O>>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let bounds = ground.kernel.bounds(ground.area)?;
    let mask = ground.kernel.prepare_area(ground.area)?;
    let scatter = Scatter::new(chance.seed(), [1, 2, 3]);
    let mut scored: Vec<(f64, RealizedSite<O>)> = Vec::new();
    for i in 0..spec.sample_count {
        let p = scatter.position(i, bounds);
        if !mask.covers(&Geometry::Point {
            coordinates: Position::XY(p),
        })? {
            continue;
        }
        let raw = (distribution.intensity)(p)?;
        let residual = distribution.residual_at(raw, p, accounted);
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
        let size = choice.characteristic_size_m.max(1.);
        let acc = AccountedFootprint::new(p, size * 0.5, choice.accounting_weight);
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
    Ok(select_spaced_sites(scored, accounted, spec.spacing))
}

/// Generatively realize zero, one, or many discrete occurrences directly from a [`Potential`]
/// field over `ground` (e.g. plateau rim potential resolving into canyons, scarps, or rock spires,
/// where a small crop may legitimately yield zero outcomes).
pub fn realize_potential_in_region<F, E, O>(
    ground: RegionGround<'_>,
    potential: &Potential<F>,
    accounted: &[AccountedFootprint],
    rule: &RegionRule<'_, (), E, O>,
    spec: RegionRealizeSpec,
    chance: Chance,
) -> Result<Vec<RealizedSite<O>>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let dist = Distribution::whole(|p| (potential.suitability)(p), ());
    realize_in_region(ground, &dist, accounted, rule, spec, chance)
}

fn select_spaced_sites<O>(
    mut scored: Vec<(f64, RealizedSite<O>)>,
    accounted: &[AccountedFootprint],
    spacing: Spacing,
) -> Vec<RealizedSite<O>> {
    // hpc-exempt: sparse scatter/network candidate competition.
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.position[0].total_cmp(&b.1.position[0]))
            .then_with(|| a.1.position[1].total_cmp(&b.1.position[1]))
    });
    let mut kept: Vec<RealizedSite<O>> = Vec::new();
    for (_, cand) in scored {
        let blocked_established = accounted.iter().any(|a| {
            let min_d = spacing.min_separation(a.radius_m * 2., cand.characteristic_size_m);
            (a.center[0] - cand.position[0]).hypot(a.center[1] - cand.position[1]) < min_d
        });
        if blocked_established {
            continue;
        }
        let blocked_peer = kept.iter().any(|k| {
            let min_d = spacing.min_separation(k.characteristic_size_m, cand.characteristic_size_m);
            (k.position[0] - cand.position[0]).hypot(k.position[1] - cand.position[1]) < min_d
        });
        if blocked_peer {
            continue;
        }
        kept.push(cand);
    }
    kept
}

fn detect_junctions(lines: &[Vec<Point>], radius_m: f64) -> Vec<Point> {
    let mut junctions = Vec::new();
    let r2 = radius_m * radius_m;
    for i in 0..lines.len() {
        for j in (i + 1)..lines.len() {
            for a in lines[i].windows(2) {
                for b in lines[j].windows(2) {
                    if let Some(hit) = segment_intersection_or_near(a[0], a[1], b[0], b[1], r2) {
                        if !junctions
                            .iter()
                            .any(|q: &Point| (q[0] - hit[0]).powi(2) + (q[1] - hit[1]).powi(2) < r2)
                        {
                            junctions.push(hit);
                        }
                    }
                }
            }
        }
    }
    junctions
}

fn segment_intersection_or_near(
    a0: Point,
    a1: Point,
    b0: Point,
    b1: Point,
    r2: f64,
) -> Option<Point> {
    let r = [a1[0] - a0[0], a1[1] - a0[1]];
    let s = [b1[0] - b0[0], b1[1] - b0[1]];
    let denom = r[0] * s[1] - r[1] * s[0];
    if denom.abs() > 1e-9 {
        let qp = [b0[0] - a0[0], b0[1] - a0[1]];
        let t = (qp[0] * s[1] - qp[1] * s[0]) / denom;
        let u = (qp[0] * r[1] - qp[1] * r[0]) / denom;
        if (0. ..=1.).contains(&t) && (0. ..=1.).contains(&u) {
            return Some([a0[0] + t * r[0], a0[1] + t * r[1]]);
        }
    }
    for &p in &[a0, a1] {
        for &q in &[b0, b1] {
            if (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) <= r2 {
                return Some([(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5]);
            }
        }
    }
    None
}
