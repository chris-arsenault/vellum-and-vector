//! Progressive geographic resolution library built directly on the canonical cross-scale
//! geographic feature model in [`atlas_map::geographic`] (ADR 0029).
//!
//! Core guarantees enforced across every primitive:
//! - **Independent axes, no 1D ladder:** [`GeographicProfile`] carries [`Commitment`], six
//!   independent resolution dimensions ([`ResolutionState`]), and per-dimension
//!   [`FeatureAuthority`]; [`NamedRole`] exposes multiple named spatial roles simultaneously.
//! - **Keeping a parent beats moving it:** [`reconcile`] requires candidate matches to strictly
//!   beat a parent's stay-put [`default_retain_score`]; a nearby neighbor never steals a parent's
//!   name when the parent's own evidence disappears.
//! - **One unified remainder contract:** [`CourseRemainder`] (1D) and [`SiteRemainder`] (2D)
//!   preserve exact cumulative accounted stretches and asymmetric footprint geometries across
//!   every realizer (`realize_along_course`, `realize_along_network`, `realize_in_region`,
//!   `realize_potential_in_region`).
//! - **Lineage identity:** matched parents keep their `place_id`; newly discovered peers derive
//!   identities strictly from [`atlas_publication::identity::Lineage`]—never from rounded
//!   coordinates or clipped-line station buckets.
//! - **Shared spatial kernel & non-circular shaping:** all containment, clipping, distance,
//!   projection, and intersection queries use [`atlas_map::spatial::SpatialKernel`], sample
//!   density scales continuously with physical area/spacing, and [`GroundShaping`] uses organic
//!   [`Body`]/[`Geometry`] shapes rather than circles.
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
    AuthoringLevel, Commitment, CourseReference, DimensionResolution, FeatureAuthority,
    GeographicProfile, NamedRole, PopulationAccounting, ResolutionDimension, ResolutionState,
    SpatialRoleKind,
};
pub use commitment::{
    discount_footprints, AccountedFootprint, AccountedInterval, CourseRemainder, CourseSwath,
    Distribution, Established, NetworkSwath, Potential, Resolved, SiteRemainder,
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
    promote_rare_course_landmarks, promote_rare_site_landmarks, realize_along_course,
    realize_along_network, realize_in_region, realize_potential_in_region, CourseDecider,
    CourseOpportunity, CourseOutcome, CourseRealization, CourseRealizeSpec, CourseRule,
    NetworkGround, NetworkRealizeSpec, NetworkRule, RareCourseCandidate, RareCoursePromotion,
    RarePromotionSpec, RareSiteCandidate, RareSitePromotion, RealizedCourse, RealizedSite,
    RegionGround, RegionRealizeSpec, RegionRule, SiteDecider, SiteOpportunity, SiteOutcome,
    SiteRealization,
};
pub use reconcile::{
    course_interval_correspondence, default_retain_score, locus_correspondence, reconcile,
    refine_course_commitments, refine_locus_commitments, CourseRefineCallbacks,
    LocusRefineCallbacks, ReconcileMatch, Reconciliation, RefineScope, RefinedCommitment,
    RefinedSubject, RefinementOrigin,
};
pub use roles::{
    lineage_discovery_id, Body, CourseInterval, CoursePos, CourseProfile, Influence, Locus, Region,
    Relation, Spacing, SubjectMeta,
};
pub use shaping::{GroundShaping, Shaped};
