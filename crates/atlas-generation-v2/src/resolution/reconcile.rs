//! Deterministic one-to-one reconciliation and canonical child-refinement cycles.
//!
//! Three invariants enforced structurally:
//! 1. **Keeping a parent beats moving its name to a neighbor:** [`reconcile`] compares every
//!    candidate match score against an explicit stay-put `retain_score(parent)`. If a parent's
//!    own evidence disappears and only a nearby neighbor remains, the parent stays retained in
//!    place while the neighbor gets a fresh identity.
//! 2. **Accurate 6-dimension resolution states:** matched parents advance their [`ResolutionState`]
//!    monotonically via [`ResolutionState::advance`]; newly discovered peers record their actual
//!    per-dimension state instead of falsely marking all six dimensions `Determined`.
//! 3. **Lineage-derived discovery identities:** unmatched child discoveries mint IDs from
//!    [`Lineage`] + semantic parent + discovery ordinal—never from rounded coordinates or clipped
//!    course offsets.
use super::{
    commitment::Established,
    roles::{lineage_discovery_id, CourseInterval, Locus},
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
    pub score: f64,
}

/// Complete outcome of reconciling parent [`Established`] subjects against child candidates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reconciliation {
    /// Matched pairs that beat the parent's stay-put retention bar: child keeps `parent_id`.
    pub matched: Vec<ReconcileMatch>,
    /// Indices into `established` retained in place because no candidate beat `retain_score`.
    pub unmatched_parents: Vec<usize>,
    /// Indices into `candidates` representing genuinely new occurrences eligible for fresh IDs.
    pub discovered: Vec<usize>,
}

/// Default stay-put retention bar for an established parent.
///
/// Locked (`Required`/`Pinned`) or already-located (`location == Determined`) parents require
/// substantially stronger physical corroboration before accepting a candidate match; a tangential
/// neighbor cannot steal their name.
pub fn default_retain_score<P>(parent: &Established<P>) -> f64 {
    if parent.authority.is_locked(ResolutionDimension::Location)
        || parent.resolution.location == DimensionResolution::Determined
    {
        0.70
    } else if parent.authority.is_any_locked() {
        0.60
    } else {
        0.50
    }
}

struct ScoredPair {
    locked: bool,
    margin: f64,
    score: f64,
    parent_id: Id,
    parent_index: usize,
    candidate_index: usize,
}

/// Callback transforming a matched `(parent, candidate)` pair into its refined child subject.
pub type MatchHandler<'a, P, C, O> = &'a dyn Fn(&Established<P>, &C) -> RefinedSubject<O>;
/// Callback retaining an unmatched parent in place (or returning `None` to drop).
pub type RetainHandler<'a, P, O> = &'a dyn Fn(&Established<P>) -> Option<RefinedSubject<O>>;
/// Callback constructing a newly discovered child subject from its lineage-derived `Id`.
pub type DiscoverHandler<'a, C, O> = &'a dyn Fn(Id, &C) -> RefinedSubject<O>;

/// Match established parent subjects against child candidates one-to-one while guaranteeing that
/// **keeping a parent in place beats moving its name onto a weak neighbor**.
///
/// A candidate is eligible to continue `parent` only when `match_score(parent, candidate)`
/// returns `Some(s)` strictly greater than `retain_score(parent)`. Authored/pinned parents match
/// ahead of generated parents; ties break deterministically by correspondence margin, parent `Id`,
/// and candidate index.
pub fn reconcile<P, C>(
    established: &[Established<P>],
    candidates: &[C],
    retain_score: impl Fn(&Established<P>) -> f64,
    match_score: impl Fn(&Established<P>, &C) -> Option<f64>,
) -> Reconciliation {
    let mut pairs: Vec<ScoredPair> = Vec::new();
    for (pi, parent) in established.iter().enumerate() {
        let stay = retain_score(parent).max(0.);
        let locked = parent.authority.is_any_locked();
        for (ci, cand) in candidates.iter().enumerate() {
            if let Some(s) = match_score(parent, cand) {
                if s.is_finite() && s > stay {
                    pairs.push(ScoredPair {
                        locked,
                        margin: s - stay,
                        score: s,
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
            .then_with(|| b.margin.total_cmp(&a.margin))
            .then_with(|| b.score.total_cmp(&a.score))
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
                score: p.score,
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
///
/// New discoveries mint IDs from `(lineage, scope_id, tag, ordinal)`—never from coordinates or
/// clipped-line station buckets.
#[derive(Clone, Copy, Debug)]
pub struct RefineScope<'a> {
    pub lineage: Lineage,
    pub scope_id: Id,
    pub tag: &'a str,
}

/// Callbacks for [`refine_course_commitments`].
pub struct CourseRefineCallbacks<'a, P, C, O> {
    pub parent_interval: &'a dyn Fn(&P) -> CourseInterval,
    pub cand_interval: &'a dyn Fn(&C) -> CourseInterval,
    pub on_match: MatchHandler<'a, P, C, O>,
    pub on_retain: RetainHandler<'a, P, O>,
    pub on_discover: DiscoverHandler<'a, C, O>,
}

/// Canonical child-refinement cycle along a reference course:
/// 1. Matches remapped parent commitments 1-to-1 via [`course_interval_correspondence`] against
///    [`default_retain_score`], so keeping a parent beats moving its name to a neighbor.
/// 2. Advances matched parent [`ResolutionState`] monotonically (`p.resolution.advance(...)`).
/// 3. Retains unmatched parent commitments in place via `on_retain`.
/// 4. Mints lineage-derived IDs (`lineage_discovery_id`) for genuinely new peers with their
///    truthful per-dimension [`ResolutionState`].
pub fn refine_course_commitments<P, C, O>(
    scope: RefineScope<'_>,
    established: &[Established<P>],
    candidates: &[C],
    callbacks: &CourseRefineCallbacks<'_, P, C, O>,
) -> Vec<RefinedCommitment<O>> {
    let rec = reconcile(established, candidates, default_retain_score, |p, c| {
        course_interval_correspondence(
            &(callbacks.parent_interval)(&p.subject),
            p.resolution,
            &(callbacks.cand_interval)(c),
        )
    });
    let mut used_ids: Vec<Id> = established.iter().map(|e| e.id).collect();
    let mut out =
        Vec::with_capacity(rec.matched.len() + rec.unmatched_parents.len() + rec.discovered.len());

    for m in &rec.matched {
        let p = &established[m.parent_index];
        let c = &candidates[m.candidate_index];
        let refined = (callbacks.on_match)(p, c);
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
        if let Some(refined) = (callbacks.on_retain)(p) {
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
        let refined = (callbacks.on_discover)(id, c);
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

/// Callbacks for [`refine_locus_commitments`].
pub struct LocusRefineCallbacks<'a, P, C, O> {
    pub parent_locus: &'a dyn Fn(&P) -> Locus,
    pub cand_point: &'a dyn Fn(&C) -> Point,
    pub on_match: MatchHandler<'a, P, C, O>,
    pub on_retain: RetainHandler<'a, P, O>,
    pub on_discover: DiscoverHandler<'a, C, O>,
}

/// Canonical child-refinement cycle for 2D loci (volcanoes, tears, wards, settlements) using
/// [`SpatialKernel::distance`], stay-put retention preference, monotonic resolution advancement,
/// and [`Lineage`]-derived discovery identities.
pub fn refine_locus_commitments<P, C, O>(
    k: &dyn SpatialKernel,
    scope: RefineScope<'_>,
    established: &[Established<P>],
    candidates: &[C],
    snap_tolerance_m: f64,
    callbacks: &LocusRefineCallbacks<'_, P, C, O>,
) -> Result<Vec<RefinedCommitment<O>>, String> {
    let mut scores: Vec<Vec<Option<f64>>> = Vec::with_capacity(established.len());
    for p in established {
        let locus = (callbacks.parent_locus)(&p.subject);
        let mut row = Vec::with_capacity(candidates.len());
        for c in candidates {
            let pt = (callbacks.cand_point)(c);
            row.push(locus_correspondence(
                k,
                &locus,
                p.resolution,
                p.authority.is_locked(ResolutionDimension::Location),
                pt,
                snap_tolerance_m,
            )?);
        }
        scores.push(row);
    }

    let cand_indices: Vec<usize> = (0..candidates.len()).collect();
    let rec = reconcile(
        established,
        &cand_indices,
        default_retain_score,
        |p, &ci| {
            let pi = established.iter().position(|e| e.id == p.id)?;
            scores[pi][ci]
        },
    );

    let mut used_ids: Vec<Id> = established.iter().map(|e| e.id).collect();
    let mut out =
        Vec::with_capacity(rec.matched.len() + rec.unmatched_parents.len() + rec.discovered.len());

    for m in &rec.matched {
        let p = &established[m.parent_index];
        let c = &candidates[m.candidate_index];
        let refined = (callbacks.on_match)(p, c);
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
        if let Some(refined) = (callbacks.on_retain)(p) {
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
        let refined = (callbacks.on_discover)(id, c);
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
    Ok(out)
}

/// Correspondence score in `(0, 1]` between two intervals on the same reference course.
///
/// Requires genuine physical overlap—a non-overlapping neighbor across a quiet stretch returns
/// `None` so it can never steal the parent's identity. Score combines intersection-over-union
/// (or containment when refining a broader approximate stretch into a narrower lip) with center
/// alignment, so an off-center rim neighbor falls below [`default_retain_score`].
pub fn course_interval_correspondence(
    parent: &CourseInterval,
    parent_resolution: ResolutionState,
    candidate: &CourseInterval,
) -> Option<f64> {
    if parent.course != candidate.course {
        return None;
    }
    let overlap = parent.overlap_m(*candidate);
    if overlap <= 0. {
        return None;
    }
    let parent_len = parent.length_m().max(1e-3);
    let cand_len = candidate.length_m().max(1e-3);
    let union_len =
        (parent.end_m.max(candidate.end_m) - parent.start_m.min(candidate.start_m)).max(1e-3);
    let mid_dist = (parent.midpoint_m() - candidate.midpoint_m()).abs();
    let half_parent = (parent_len * 0.5).max(1e-3);
    let center_align = 1. - (mid_dist / half_parent).min(1.);

    if parent_resolution.location == DimensionResolution::Determined {
        let iou = overlap / union_len;
        Some(0.65 * iou + 0.35 * center_align)
    } else {
        // An approximate parent stretch may narrow onto a sharper inner lip; require the refined
        // candidate to lie substantially inside the parent stretch AND near its center rather
        // than on an outer rim where a distinct neighbor sits.
        let containment = overlap / cand_len;
        Some(0.35 * containment + 0.65 * center_align)
    }
}

/// Kernel-backed correspondence score in `(0, 1]` between an established [`Locus`] and a
/// candidate position.
///
/// - When `location == Determined` or `location_locked == true`, only a candidate within tight
///   `snap_tolerance_m` of the exact site can match; any neighbor outside returns `None`.
/// - Scores smoothly as `1 - d / limit`, falling below [`default_retain_score`] on the outer half
///   of the search domain so a rim neighbor cannot steal the parent's name when the parent's own
///   evidence disappears.
pub fn locus_correspondence(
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
        snap_tolerance_m.max(1e-3)
    } else {
        parent.uncertainty_m.unwrap_or(snap_tolerance_m).max(1e-3)
    };
    if d > limit {
        return Ok(None);
    }
    let ratio = (d / limit).clamp(0., 1.);
    Ok(Some(1. - ratio))
}
