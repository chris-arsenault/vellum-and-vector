//! Deterministic one-to-one reconciliation and canonical child-refinement cycles.
//!
//! When a child map discovers finer occurrences (e.g. two drops on a refined river reach, or
//! secondary vents in a volcanic belt), a naive `(parent_id, kind)` key with a steepest-segment
//! winner silently transfers an established name onto a different physical feature.
//!
//! - [`reconcile`]: matches established parent subjects against child candidates 1-to-1 by
//!   spatial/structural correspondence, prioritizing locked (`Authored`/`Pinned`) parents.
//! - [`refine_course_commitments`] and [`refine_locus_commitments`]: complete child refinement
//!   helpers that match parent commitments 1-to-1, retain unmatched parent commitments cleanly
//!   (instead of silently dropping a world landmark on sampling jitter), and mint deterministic
//!   bucketed IDs for newly discovered peers (never single-slot `(parent, kind)` keys).
use super::{
    commitment::Established,
    roles::{deterministic_course_id, deterministic_site_id, CourseInterval, Locus},
};
use crate::spatial::Point;
use atlas_map::{FeatureAuthority, Id, ResolutionState};

/// One-to-one correspondence between an established parent subject and a child candidate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReconcileMatch {
    pub parent_index: usize,
    pub candidate_index: usize,
    pub parent_id: Id,
    pub score: f64,
}

/// Complete outcome of reconciling parent [`Established`] subjects against child candidates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reconciliation {
    /// Matched pairs: child keeps `parent_id`.
    pub matched: Vec<ReconcileMatch>,
    /// Indices into `established` that matched no child candidate (retain context rather than
    /// transferring their name to an unrelated neighbor).
    pub unmatched_parents: Vec<usize>,
    /// Indices into `candidates` that represent genuinely new occurrences eligible for fresh IDs.
    pub discovered: Vec<usize>,
}

/// Match established parent subjects against child candidates one-to-one using `score`.
///
/// `score(parent, candidate)` returns `Some(correspondence > 0.)` when the candidate is a valid
/// continuation of `parent`, or `None` when they cannot refer to the same occurrence.
///
/// Authored and pinned parents match ahead of generated parents; ties break deterministically
/// by correspondence score, parent `Id`, and candidate index.
pub fn reconcile<P, C>(
    established: &[Established<P>],
    candidates: &[C],
    score: impl Fn(&P, &C) -> Option<f64>,
) -> Reconciliation {
    let mut pairs: Vec<(bool, f64, Id, usize, usize)> = Vec::new();
    for (pi, parent) in established.iter().enumerate() {
        let locked = parent.authority.is_any_locked();
        for (ci, cand) in candidates.iter().enumerate() {
            if let Some(s) = score(&parent.subject, cand) {
                if s.is_finite() && s > 0. {
                    pairs.push((locked, s, parent.id, pi, ci));
                }
            }
        }
    }
    // hpc-exempt: sparse correspondence table between parent and child subjects.
    pairs.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.4.cmp(&b.4))
    });

    let mut parent_taken = vec![false; established.len()];
    let mut cand_taken = vec![false; candidates.len()];
    let mut matched = Vec::new();
    for (_, s, id, pi, ci) in pairs {
        if !parent_taken[pi] && !cand_taken[ci] {
            parent_taken[pi] = true;
            cand_taken[ci] = true;
            matched.push(ReconcileMatch {
                parent_index: pi,
                candidate_index: ci,
                parent_id: id,
                score: s,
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

/// How an output record in a child map came to exist during a refinement cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefinementOrigin {
    /// Continued an established parent commitment matched to refined child evidence.
    MatchedParent,
    /// Preserved an established parent commitment even when local evidence did not re-trigger it.
    RetainedParent,
    /// Newly discovered peer realized from an unresolved swath at this finer scale.
    Discovered,
}

/// An output commitment from [`refine_course_commitments`] or [`refine_locus_commitments`].
#[derive(Clone, Debug, PartialEq)]
pub struct RefinedCommitment<T> {
    pub established: Established<T>,
    pub origin: RefinementOrigin,
}

/// Canonical child-refinement cycle along a reference course:
/// 1. Matches remapped parent `Established<P>` commitments against child candidates 1-to-1 via
///    [`course_interval_correspondence`].
/// 2. Preserves unmatched parent commitments inside the visible course via `retain_parent` (so an
///    iconic world waterfall never vanishes just because coarse elevation was smooth).
/// 3. Mints deterministic station-bucketed IDs (via [`deterministic_course_id`]) for genuinely
///    new peer discoveries (never single-slot per reach), avoiding collisions with parent IDs.
#[allow(clippy::too_many_arguments)]
pub fn refine_course_commitments<P, C, O>(
    course_id: Id,
    tag: &str,
    established: &[Established<P>],
    candidates: &[C],
    parent_interval: impl Fn(&P) -> CourseInterval,
    cand_interval: impl Fn(&C) -> CourseInterval,
    max_shift_m: f64,
    id_bucket_m: f64,
    on_match: impl Fn(&Established<P>, &C) -> O,
    on_retain: impl Fn(&Established<P>) -> Option<O>,
    on_discover: impl Fn(Id, &C) -> O,
) -> Vec<RefinedCommitment<O>> {
    let rec = reconcile(established, candidates, |p, c| {
        course_interval_correspondence(&parent_interval(p), &cand_interval(c), max_shift_m)
    });
    let mut used_ids: Vec<Id> = established.iter().map(|e| e.id).collect();
    let mut out = Vec::with_capacity(
        rec.matched.len() + rec.unmatched_parents.len() + rec.discovered.len(),
    );

    for m in &rec.matched {
        let p = &established[m.parent_index];
        let c = &candidates[m.candidate_index];
        out.push(RefinedCommitment {
            established: Established {
                id: p.id,
                authority: p.authority.clone(),
                resolution: p.resolution,
                subject: on_match(p, c),
            },
            origin: RefinementOrigin::MatchedParent,
        });
    }
    for &pi in &rec.unmatched_parents {
        let p = &established[pi];
        if let Some(subject) = on_retain(p) {
            out.push(RefinedCommitment {
                established: Established {
                    id: p.id,
                    authority: p.authority.clone(),
                    resolution: p.resolution,
                    subject,
                },
                origin: RefinementOrigin::RetainedParent,
            });
        }
    }
    for &ci in &rec.discovered {
        let c = &candidates[ci];
        let mid = cand_interval(c).midpoint_m();
        let mut id = deterministic_course_id(course_id, tag, mid, id_bucket_m);
        let mut salt = 1u32;
        while used_ids.contains(&id) {
            id = Id::v5(id, &salt.to_le_bytes());
            salt += 1;
        }
        used_ids.push(id);
        out.push(RefinedCommitment {
            established: Established {
                id,
                authority: FeatureAuthority::generated(),
                resolution: ResolutionState::determined(),
                subject: on_discover(id, c),
            },
            origin: RefinementOrigin::Discovered,
        });
    }
    out
}

/// Canonical child-refinement cycle for 2D loci (volcanoes, canyons, shrines, settlements):
/// matches parent commitments 1-to-1 via [`locus_correspondence`], retains unmatched parents, and
/// mints deterministic XY-bucketed IDs for newly discovered peers.
#[allow(clippy::too_many_arguments)]
pub fn refine_locus_commitments<P, C, O>(
    scope_id: Id,
    tag: &str,
    established: &[Established<P>],
    candidates: &[C],
    parent_locus: impl Fn(&P) -> Locus,
    cand_point: impl Fn(&C) -> Point,
    fallback_radius_m: f64,
    id_bucket_m: f64,
    on_match: impl Fn(&Established<P>, &C) -> O,
    on_retain: impl Fn(&Established<P>) -> Option<O>,
    on_discover: impl Fn(Id, &C) -> O,
) -> Vec<RefinedCommitment<O>> {
    let rec = reconcile(established, candidates, |p, c| {
        locus_correspondence(&parent_locus(p), cand_point(c), fallback_radius_m)
    });
    let mut used_ids: Vec<Id> = established.iter().map(|e| e.id).collect();
    let mut out = Vec::with_capacity(
        rec.matched.len() + rec.unmatched_parents.len() + rec.discovered.len(),
    );

    for m in &rec.matched {
        let p = &established[m.parent_index];
        let c = &candidates[m.candidate_index];
        out.push(RefinedCommitment {
            established: Established {
                id: p.id,
                authority: p.authority.clone(),
                resolution: p.resolution,
                subject: on_match(p, c),
            },
            origin: RefinementOrigin::MatchedParent,
        });
    }
    for &pi in &rec.unmatched_parents {
        let p = &established[pi];
        if let Some(subject) = on_retain(p) {
            out.push(RefinedCommitment {
                established: Established {
                    id: p.id,
                    authority: p.authority.clone(),
                    resolution: p.resolution,
                    subject,
                },
                origin: RefinementOrigin::RetainedParent,
            });
        }
    }
    for &ci in &rec.discovered {
        let c = &candidates[ci];
        let pt = cand_point(c);
        let mut id = deterministic_site_id(scope_id, tag, pt, id_bucket_m);
        let mut salt = 1u32;
        while used_ids.contains(&id) {
            id = Id::v5(id, &salt.to_le_bytes());
            salt += 1;
        }
        used_ids.push(id);
        out.push(RefinedCommitment {
            established: Established {
                id,
                authority: FeatureAuthority::generated(),
                resolution: ResolutionState::determined(),
                subject: on_discover(id, c),
            },
            origin: RefinementOrigin::Discovered,
        });
    }
    out
}

/// Correspondence score in `(0, 2]` between two intervals on the same reference course.
///
/// Returns `None` if they lie on different courses or are separated by more than `max_shift_m`
/// without overlapping. Overlapping intervals always score higher than merely nearby intervals.
pub fn course_interval_correspondence(
    parent: &CourseInterval,
    candidate: &CourseInterval,
    max_shift_m: f64,
) -> Option<f64> {
    if parent.course != candidate.course {
        return None;
    }
    let overlap = parent.overlap_m(*candidate);
    let mid_dist = (parent.midpoint_m() - candidate.midpoint_m()).abs();
    let union_len = (parent.end_m.max(candidate.end_m) - parent.start_m.min(candidate.start_m))
        .max(1e-3);
    if overlap > 0. {
        let iou = overlap / union_len;
        let proximity = 1. / (1. + mid_dist / max_shift_m.max(1.));
        return Some(1. + 0.7 * iou + 0.3 * proximity);
    }
    let gap = (parent.start_m.max(candidate.start_m) - parent.end_m.min(candidate.end_m)).max(0.);
    if gap <= max_shift_m && mid_dist <= max_shift_m * 1.5 {
        Some(1. / (1. + gap / (max_shift_m * 0.5).max(1.)))
    } else {
        None
    }
}

/// Correspondence score in `(0, 1]` between an established [`Locus`] and a candidate position.
///
/// Uses `parent.uncertainty_m` when declared, falling back to `fallback_radius_m`.
pub fn locus_correspondence(
    parent: &Locus,
    candidate: Point,
    fallback_radius_m: f64,
) -> Option<f64> {
    let limit = parent.uncertainty_m.unwrap_or(fallback_radius_m).max(1e-3);
    let d = (parent.position[0] - candidate[0]).hypot(parent.position[1] - candidate[1]);
    (d <= limit).then(|| 1. / (1. + d / (limit * 0.5)))
}
