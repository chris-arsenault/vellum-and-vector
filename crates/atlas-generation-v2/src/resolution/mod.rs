//! Progressive geographic resolution library built directly on [`atlas_map::geographic`] (ADR 0029).
//!
//! Designed for cartographic coherence rather than exact cross-scale numerical accounting:
//! - **Independent 6D axes & named roles:** [`GeographicProfile`] and [`NamedRole`] expose
//!   what is settled vs open without collapsing dimensions or forcing circular footprints.
//! - **2D spatial exclusion ([`Remainder`]):** every realizer (`realize_along_course`,
//!   `realize_along_network`, `realize_in_region`, `realize_potential_in_region`) shares one
//!   list of [`Occupied`] 2D geometries—no 1D metre chainage or Gaussian conservation math.
//! - **Plain stay-put reconciliation:** determined/locked parents only snap within
//!   `snap_tolerance_m`; approximate parents only settle inside their own core; keeping a parent
//!   in place always beats moving its name onto a neighbor.
//! - **Lineage identity & shared kernel:** matched parents keep their `place_id`, new discoveries
//!   derive IDs from [`atlas_publication::identity::Lineage`], and geometry goes through
//!   [`atlas_map::spatial::SpatialKernel`].
pub mod commitment;
pub mod operators;
pub mod probe;
pub mod realize;
pub mod reconcile;
pub mod roles;
pub mod shaping;
#[cfg(test)]
mod tests;

pub use atlas_map::{
    AuthoringLevel, Commitment, DimensionResolution, FeatureAuthority, GeographicProfile,
    NamedRole, PopulationAccounting, ResolutionDimension, ResolutionState, SpatialRoleKind,
};
pub use commitment::{
    CourseSwath, Distribution, Established, NetworkSwath, Occupied, Potential, Remainder, Resolved,
};
pub use operators::{
    articulate_body_contour, articulate_course_crest, decompose_complex, delineate_field,
    delineate_potential, generalize_envelope, generalize_locus, manifest_from,
    BodyArticulationSpec, Constituent, DecomposeSpec, DelineationSpec, Manifested,
};
pub use probe::{
    probe_course_profile, probe_course_swaths, BreakMorphology, CourseBreak, CourseProfileSpec,
    CourseSwathProbeSpec, SlopeSwathEvidence,
};
pub use realize::{
    coarse_course_landmark_state, coarse_site_landmark_state, promote_rare_landmarks,
    realize_along_course, realize_along_network, realize_in_region, realize_potential_in_region,
    CourseDecider, CourseGround, CourseOpportunity, CourseOutcome, CourseRealizeSpec, CourseRule,
    NetworkGround, NetworkRealizeSpec, NetworkRule, RareLandmarkCandidate, RarePromotion,
    RarePromotionSpec, Realization, Realized, RegionGround, RegionRealizeSpec, RegionRule,
    SiteDecider, SiteOpportunity, SiteOutcome,
};
pub use reconcile::{
    locus_match_distance, reconcile, refine_course_commitments, refine_locus_commitments,
    stretch_match_distance, CourseRefineCallbacks, DiscoverHandler, LocusRefineCallbacks,
    MatchHandler, ReconcileMatch, Reconciliation, RefineScope, RefinedCommitment, RefinedSubject,
    RefinementOrigin, RetainHandler, StretchTolerance,
};
pub use roles::{
    lineage_discovery_id, sample_line_fraction, slice_line_fraction, Body, CourseStretch,
    Influence, Locus, Region, Relation, Spacing, SubjectMeta,
};
pub use shaping::{GroundShaping, Shaped};
