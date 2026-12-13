//! Deterministic one-to-one reconciliation separating occurrence identity from ranking.
//!
//! When a child map discovers finer occurrences (e.g. two drops on a refined river reach, or
//! secondary peaks in a mountain range), a naive `(parent_id, kind)` key with a steepest-segment
//! winner silently transfers an established name onto a different physical feature.
//!
//! [`reconcile`] matches established parent subjects against child candidates by spatial and
//! structural correspondence first—preserving parent identities where they belong, retaining
//! unmatched parent context cleanly, and marking only genuinely new occurrences as discovered.
use super::{
    commitment::Established,
    roles::{CourseInterval, Locus},
};
use crate::spatial::Point;
use atlas_map::Id;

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
        let locked = parent.authority.is_locked();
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
