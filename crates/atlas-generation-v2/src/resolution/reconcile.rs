//! Cartographic one-to-one reconciliation and child-refinement cycles.
//!
//! No weighted IoU or tuned magic retention constants—just one plain geometric rule:
//! - If a parent's location is already `Determined` (or locked), only a candidate within
//!   `snap_tolerance_m` of its site can match; anything further away leaves the parent put.
//! - If a parent's location is `Approximate` (or `Open`), it may settle onto a genuine candidate
//!   inside its own central core (inner half of its uncertainty radius or central core of its
//!   stretch), never handing its name to an outer-rim or cross-gap neighbor.
//! - Matched parents advance [`ResolutionState`] monotonically; newly discovered peers record
//!   their truthful partial state and derive IDs strictly from [`Lineage`].
use super::{
    commitment::Established,
    roles::{lineage_discovery_id, slice_line_fraction, CourseStretch, Locus},
};
use crate::spatial::Point;
use atlas_map::{
    spatial::SpatialKernel, DimensionResolution, FeatureAuthority, Geometry, Id, Position,
    ResolutionDimension, ResolutionState,
};
use atlas_publication::identity::Lineage;

/// One-to-one correspondence between an established parent subject and a child candidate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReconcileMatch {
    pub parent_index: usize,
    pub candidate_index: usize,
    pub parent_id: Id,
    pub distance_m: f64,
}

/// Complete outcome of reconciling parent [`Established`] subjects against child candidates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reconciliation {
    pub matched: Vec<ReconcileMatch>,
    pub unmatched_parents: Vec<usize>,
    pub discovered: Vec<usize>,
}

struct DistancePair {
    locked: bool,
    distance_m: f64,
    parent_id: Id,
    parent_index: usize,
    candidate_index: usize,
}

/// One-to-one nearest-distance reconciliation over pre-filtered eligible pairs.
///
/// Only `(parent, candidate)` pairs where `eligible_distance(parent, candidate)` returns
/// `Some(distance_m)` can match; every ineligible parent stays retained in place (`unmatched_parents`)
/// rather than handing its identity to a nearby neighbor. Locked parents match ahead of generated
/// parents, then shortest distance, then parent `Id`.
pub fn reconcile<P, C>(
    established: &[Established<P>],
    candidates: &[C],
    eligible_distance: impl Fn(&Established<P>, &C) -> Option<f64>,
) -> Reconciliation {
    let mut pairs: Vec<DistancePair> = Vec::new();
    for (pi, parent) in established.iter().enumerate() {
        let locked = parent.authority.is_any_locked();
        for (ci, cand) in candidates.iter().enumerate() {
            if let Some(d) = eligible_distance(parent, cand) {
                if d.is_finite() && d >= 0. {
                    pairs.push(DistancePair {
                        locked,
                        distance_m: d,
                        parent_id: parent.id,
                        parent_index: pi,
                        candidate_index: ci,
                    });
                }
            }
        }
    }
    // hpc-exempt: sparse correspondence table between parent and child subjects.
    pairs.sort_by(|a, b| {
        b.locked
            .cmp(&a.locked)
            .then_with(|| a.distance_m.total_cmp(&b.distance_m))
            .then_with(|| a.parent_id.cmp(&b.parent_id))
            .then_with(|| a.candidate_index.cmp(&b.candidate_index))
    });

    let mut parent_taken = vec![false; established.len()];
    let mut cand_taken = vec![false; candidates.len()];
    let mut matched = Vec::new();
    for p in pairs {
        if !parent_taken[p.parent_index] && !cand_taken[p.candidate_index] {
            parent_taken[p.parent_index] = true;
            cand_taken[p.candidate_index] = true;
            matched.push(ReconcileMatch {
                parent_index: p.parent_index,
                candidate_index: p.candidate_index,
                parent_id: p.parent_id,
                distance_m: p.distance_m,
            });
        }
    }
    let unmatched_parents = parent_taken
        .iter()
        .enumerate()
        .filter_map(|(i, &taken)| (!taken).then_some(i))
        .collect();
    let discovered = cand_taken
        .iter()
        .enumerate()
        .filter_map(|(i, &taken)| (!taken).then_some(i))
        .collect();
    Reconciliation {
        matched,
        unmatched_parents,
        discovered,
    }
}

/// How a child map record came to exist during a refinement cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefinementOrigin {
    MatchedParent,
    RetainedParent,
    Discovered,
}

/// A refined subject paired with its truthful per-dimension [`ResolutionState`].
#[derive(Clone, Debug, PartialEq)]
pub struct RefinedSubject<O> {
    pub subject: O,
    pub resolution: ResolutionState,
}

impl<O> RefinedSubject<O> {
    pub fn new(subject: O, resolution: ResolutionState) -> Self {
        Self {
            subject,
            resolution,
        }
    }
}

/// Output commitment from [`refine_course_commitments`] or [`refine_locus_commitments`].
#[derive(Clone, Debug, PartialEq)]
pub struct RefinedCommitment<T> {
    pub established: Established<T>,
    pub origin: RefinementOrigin,
}

/// Deterministic identity scope for a child-refinement cycle.
#[derive(Clone, Copy, Debug)]
pub struct RefineScope<'a> {
    pub lineage: Lineage,
    pub scope_id: Id,
    pub tag: &'a str,
}

pub type MatchHandler<'a, P, C, O> = &'a dyn Fn(&Established<P>, &C) -> RefinedSubject<O>;
pub type RetainHandler<'a, P, O> = &'a dyn Fn(&Established<P>) -> Option<RefinedSubject<O>>;
pub type DiscoverHandler<'a, C, O> = &'a dyn Fn(Id, &C) -> RefinedSubject<O>;

/// Distance tolerances for matching child stretches onto parent course stretches.
#[derive(Clone, Copy, Debug)]
pub struct StretchTolerance {
    /// Tight snap radius when the parent's location is already `Determined` or locked.
    pub snap_m: f64,
    /// Lateral corridor from the parent's central core when the parent's location is `Approximate`.
    pub corridor_m: f64,
}

pub struct CourseRefineCallbacks<'a, P, C, O> {
    pub parent_stretch: &'a dyn Fn(&P) -> CourseStretch,
    pub cand_stretch: &'a dyn Fn(&C) -> CourseStretch,
    pub on_match: MatchHandler<'a, P, C, O>,
    pub on_retain: RetainHandler<'a, P, O>,
    pub on_discover: DiscoverHandler<'a, C, O>,
}

/// Reconcile parent 2D course stretches against child candidates along the same course.
///
/// - Determined/location-locked parents only match a candidate whose midpoint lies within
///   `tolerance.snap_m`.
/// - Approximate parents only settle onto a candidate within `tolerance.corridor_m` of their
///   **central core** (`[0.25..0.75]` of the stretch), so outer-rim and cross-gap neighbors stay
///   separate.
pub fn refine_course_commitments<P, C, O>(
    k: &dyn SpatialKernel,
    scope: RefineScope<'_>,
    established: &[Established<P>],
    candidates: &[C],
    tolerance: StretchTolerance,
    callbacks: &CourseRefineCallbacks<'_, P, C, O>,
) -> Result<Vec<RefinedCommitment<O>>, String> {
    let mut dists: Vec<Vec<Option<f64>>> = Vec::with_capacity(established.len());
    for p in established {
        let ps = (callbacks.parent_stretch)(&p.subject);
        let mut row = Vec::with_capacity(candidates.len());
        for c in candidates {
            let cs = (callbacks.cand_stretch)(c);
            row.push(stretch_match_distance(
                k,
                &ps,
                p.resolution,
                p.authority.is_locked(ResolutionDimension::Location),
                &cs,
                tolerance,
            )?);
        }
        dists.push(row);
    }
    Ok(apply_reconciliation(
        scope,
        established,
        candidates,
        &dists,
        RefineHandlers {
            on_match: callbacks.on_match,
            on_retain: callbacks.on_retain,
            on_discover: callbacks.on_discover,
        },
    ))
}

pub struct LocusRefineCallbacks<'a, P, C, O> {
    pub parent_locus: &'a dyn Fn(&P) -> Locus,
    pub cand_point: &'a dyn Fn(&C) -> Point,
    pub on_match: MatchHandler<'a, P, C, O>,
    pub on_retain: RetainHandler<'a, P, O>,
    pub on_discover: DiscoverHandler<'a, C, O>,
}

/// Reconcile 2D parent loci (volcanoes, tears, wards, settlements) against child candidates.
///
/// - Determined/location-locked parents only match within `snap_tolerance_m`.
/// - Approximate parents only settle inside the inner half of their `uncertainty_m`, so an
///   outer-rim neighbor cannot steal the parent's name when the parent's own peak disappears.
pub fn refine_locus_commitments<P, C, O>(
    k: &dyn SpatialKernel,
    scope: RefineScope<'_>,
    established: &[Established<P>],
    candidates: &[C],
    snap_tolerance_m: f64,
    callbacks: &LocusRefineCallbacks<'_, P, C, O>,
) -> Result<Vec<RefinedCommitment<O>>, String> {
    let mut dists: Vec<Vec<Option<f64>>> = Vec::with_capacity(established.len());
    for p in established {
        let locus = (callbacks.parent_locus)(&p.subject);
        let mut row = Vec::with_capacity(candidates.len());
        for c in candidates {
            let pt = (callbacks.cand_point)(c);
            row.push(locus_match_distance(
                k,
                &locus,
                p.resolution,
                p.authority.is_locked(ResolutionDimension::Location),
                pt,
                snap_tolerance_m,
            )?);
        }
        dists.push(row);
    }
    Ok(apply_reconciliation(
        scope,
        established,
        candidates,
        &dists,
        RefineHandlers {
            on_match: callbacks.on_match,
            on_retain: callbacks.on_retain,
            on_discover: callbacks.on_discover,
        },
    ))
}

struct RefineHandlers<'a, P, C, O> {
    on_match: MatchHandler<'a, P, C, O>,
    on_retain: RetainHandler<'a, P, O>,
    on_discover: DiscoverHandler<'a, C, O>,
}

fn apply_reconciliation<P, C, O>(
    scope: RefineScope<'_>,
    established: &[Established<P>],
    candidates: &[C],
    dists: &[Vec<Option<f64>>],
    handlers: RefineHandlers<'_, P, C, O>,
) -> Vec<RefinedCommitment<O>> {
    let cand_indices: Vec<usize> = (0..candidates.len()).collect();
    let rec = reconcile(established, &cand_indices, |p, &ci| {
        let pi = established.iter().position(|e| e.id == p.id)?;
        dists[pi][ci]
    });

    let mut used_ids: Vec<Id> = established.iter().map(|e| e.id).collect();
    let mut out =
        Vec::with_capacity(rec.matched.len() + rec.unmatched_parents.len() + rec.discovered.len());

    for m in &rec.matched {
        let p = &established[m.parent_index];
        let c = &candidates[m.candidate_index];
        let refined = (handlers.on_match)(p, c);
        out.push(RefinedCommitment {
            established: Established {
                id: p.id,
                authority: p.authority.clone(),
                resolution: p.resolution.advance(refined.resolution),
                subject: refined.subject,
            },
            origin: RefinementOrigin::MatchedParent,
        });
    }
    for &pi in &rec.unmatched_parents {
        let p = &established[pi];
        if let Some(refined) = (handlers.on_retain)(p) {
            out.push(RefinedCommitment {
                established: Established {
                    id: p.id,
                    authority: p.authority.clone(),
                    resolution: p.resolution.advance(refined.resolution),
                    subject: refined.subject,
                },
                origin: RefinementOrigin::RetainedParent,
            });
        }
    }
    for (ordinal, &ci) in rec.discovered.iter().enumerate() {
        let c = &candidates[ci];
        let mut id = lineage_discovery_id(scope.lineage, scope.scope_id, scope.tag, ordinal);
        let mut salt = 1u32;
        while used_ids.contains(&id) {
            id = Id::v5(id, &salt.to_le_bytes());
            salt += 1;
        }
        used_ids.push(id);
        let refined = (handlers.on_discover)(id, c);
        out.push(RefinedCommitment {
            established: Established {
                id,
                authority: FeatureAuthority::generated(),
                resolution: refined.resolution,
                subject: refined.subject,
            },
            origin: RefinementOrigin::Discovered,
        });
    }
    out
}

/// Physical match distance between a parent [`CourseStretch`] and a child candidate stretch on
/// the same course, or `None` if keeping the parent in place beats moving it.
pub fn stretch_match_distance(
    k: &dyn SpatialKernel,
    parent: &CourseStretch,
    parent_resolution: ResolutionState,
    location_locked: bool,
    candidate: &CourseStretch,
    tolerance: StretchTolerance,
) -> Result<Option<f64>, String> {
    if parent.course != candidate.course {
        return Ok(None);
    }
    let (p_mid, _) = parent.midpoint_and_tangent(k)?;
    let (c_mid, _) = candidate.midpoint_and_tangent(k)?;
    let p_pt = Geometry::Point {
        coordinates: Position::XY(p_mid),
    };
    let c_pt = Geometry::Point {
        coordinates: Position::XY(c_mid),
    };
    let mid_dist = k.distance(&p_pt, &c_pt)?;

    let tight = location_locked || parent_resolution.location == DimensionResolution::Determined;
    if tight {
        return Ok((mid_dist <= tolerance.snap_m.max(0.)).then_some(mid_dist));
    }

    // Approximate parent stretch: candidate midpoint must sit near the parent's central core
    // (`[0.25..0.75]` of the parent stretch), so outer-rim and cross-gap neighbors stay distinct.
    let len = parent.length_m(k)?;
    let core = slice_line_fraction(k, &parent.geometry, 0.25, 0.75, (len * 0.1).max(1.))?;
    let dist_to_core = k.distance(&core, &c_pt)?;
    Ok((dist_to_core <= tolerance.corridor_m.max(tolerance.snap_m).max(0.)).then_some(mid_dist))
}

/// Physical match distance between a parent [`Locus`] and a candidate position, or `None` if
/// keeping the parent in place beats moving its name to a neighbor.
pub fn locus_match_distance(
    k: &dyn SpatialKernel,
    parent: &Locus,
    parent_resolution: ResolutionState,
    location_locked: bool,
    candidate: Point,
    snap_tolerance_m: f64,
) -> Result<Option<f64>, String> {
    let a = Geometry::Point {
        coordinates: Position::XY(parent.position),
    };
    let b = Geometry::Point {
        coordinates: Position::XY(candidate),
    };
    let d = k.distance(&a, &b)?;
    let tight = location_locked || parent_resolution.location == DimensionResolution::Determined;
    let limit = if tight {
        snap_tolerance_m.max(0.)
    } else {
        // Inner half of the approximate uncertainty domain: genuine settling succeeds while an
        // outer-rim neighbor leaves the parent retained in place.
        parent
            .uncertainty_m
            .map_or(snap_tolerance_m, |u| u * 0.5)
            .max(0.)
    };
    Ok((d <= limit).then_some(d))
}
