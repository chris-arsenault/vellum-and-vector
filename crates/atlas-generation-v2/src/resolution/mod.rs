//! Progressive geographic resolution library built directly on the canonical cross-scale
//! geographic feature model in [`atlas_map::geographic`] (ADR 0029).
//!
//! While `atlas-chance` standardizes randomness/noise and [`crate::forming`] standardizes
//! geometric shape construction, this module provides the generation-side swaths, probes,
//! generative realizers, ground-shaping directives, reconciliation cycles, and structural
//! operators that emit and refine [`atlas_map::GeographicProfile`] + [`atlas_map::NamedRole`] +
//! [`Relation`] records across `World → Country → Province → City → Ground`:
//!
//! - **Independent axes, never a 1D completeness ladder:** every feature carries its own
//!   [`Commitment`] (`Potential`, `Distribution`, `Established`, `Resolved`), six independent
//!   resolution dimensions ([`ResolutionState`]: existence, location, extent, structure,
//!   composition, relationships), independent [`FeatureAuthority`] (generated, preferred,
//!   required, pinned — overall and per-dimension), and multiple [`NamedRole`]s.
//! - **Coarse deferral + rare promotion:** sub-scale phenomena remain unresolved swaths
//!   ([`CourseSwath`], [`NetworkSwath`], [`Distribution`], [`Potential`]) while extreme-tail
//!   iconic landmarks promote to [`Established`] via [`promote_rare_course_landmarks`] /
//!   [`promote_rare_site_landmarks`] with immediate [`AccountedInterval`] / [`AccountedFootprint`].
//! - **Generative realization + physical ground shaping:** finer scales honor & reconcile
//!   established parents ([`refine_course_commitments`], [`refine_locus_commitments`]), discount
//!   accounted giants, generatively realize remaining swaths into competing domain outcomes
//!   ([`realize_along_course`], [`realize_along_network`], [`realize_in_region`],
//!   [`realize_potential_in_region`]) with zero per-parent count caps, attach [`GroundShaping`]
//!   directives so terrain agrees, and pass [`PopulationAccounting::UnresolvedRemainder`] forward.
//!
//! **Rule of thumb:** Functions in [`probe`] are read-only measurements of existing terrain—use
//! them as *evidence*, never as standalone coarse-scale feature classifiers.
//!
//! # What to reach for
//!
//! | The process needs | Reach for | Not |
//! |---|---|---|
//! | Express what is known vs. open independently per axis | [`GeographicProfile`], [`Commitment`], [`ResolutionState`], [`FeatureAuthority`] | a single 1D completeness ladder or hardcoded scale switches |
//! | Expose multiple spatial meanings on one published feature | [`NamedRole`], [`SpatialRoleKind`], [`SubjectMeta`] | collapsing everything to one geometry or untyped JSON |
//! | Pass unresolved opportunity along a river, fault network, or region | [`CourseSwath`], [`NetworkSwath`], [`Distribution`], [`Potential`] | an undifferentiated float grid or premature point scatter |
//! | Promote only iconic rare-tail landmarks at coarse scale (Niagara, Fuji, Everglades) | [`promote_rare_course_landmarks`], [`promote_rare_site_landmarks`] | classifying every steep cell or hill as a world landmark |
//! | Discount established giants before realizing new peers | [`AccountedInterval`] (`CourseSwath::residual_at`), [`AccountedFootprint`] (`Distribution::residual_at`) | sampling raw parent intensity directly |
//! | Generatively turn swaths into competing outcomes (rapids vs falls, canyon vs scarp, etc.) | [`realize_along_course`], [`realize_along_network`], [`realize_in_region`], [`realize_potential_in_region`] | a passive DEM cliff-classifier or a 1-per-river hard cap |
//! | Ensure newly realized falls, canyons, or cones deform local terrain/bed | [`GroundShaping`], [`Shaped`] | pasting flat symbols onto smooth inherited elevation |
//! | Measure longitudinal slopes or steep stretches as read-only evidence | [`probe_course_profile`], [`probe_course_swaths`] | `path.windows(2)` steepest-segment winners |
//! | Honor parent identities, retain unmatched parents, and mint fresh peer IDs | [`refine_course_commitments`], [`refine_locus_commitments`], [`reconcile`] | `(parent_id, kind)` single-slot keys or rank-stealing |
//! | Keep a station or swath anchored across river clipping or meandering | [`CourseProfile`], [`CourseInterval`], [`CourseProfile::remap_interval`], [`CourseSwath::remap`] | raw vertex indices or distances from a clipped endpoint |
//! | Capture an off-map cause whose effect enters a child map | [`NamedRole`] / [`Influence::capture_bounds`] + GIS `include_roles` | testing only whether the center is inside the frame |
//! | Trace coherent areas from potential fields with dry islands kept | [`delineate_potential`], [`delineate_field`] with `hysteresis_low` | a single noisy contour or circle |
//! | Split a waterfall crest around islands or shape an asymmetric edifice | [`articulate_course_crest`], [`articulate_body_contour`] | compass discs or single point icons |
//! | Break a complex into members that survive partial frame crops | [`decompose_complex`] | inventing a second parent complex per crop |
//! | Derive downstream features from upstream causes with clear provenance | [`manifest_from`] + [`Relation::ManifestationOf`] | untyped `evidence: Id` or flat string tags |
//! | Summarize fine detail back to a coarse overview or consistency check | [`generalize_envelope`], [`generalize_locus`] | mutating parent map records |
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
    AccountedFootprint, AccountedInterval, CourseSwath, Distribution, Established, NetworkSwath,
    Potential, Resolved,
};
pub use operators::{
    articulate_body_contour, articulate_course_crest, decompose_complex, delineate_field,
    delineate_potential, generalize_envelope, generalize_locus, manifest_from,
    BodyArticulationSpec, Constituent, DelineationSpec, Manifested,
};
pub use probe::{
    probe_course_profile, probe_course_swaths, BreakMorphology, CourseBreak, CourseProfileSpec,
    CourseSwathProbeSpec, SlopeSwathEvidence,
};
pub use realize::{
    promote_rare_course_landmarks, promote_rare_site_landmarks, realize_along_course,
    realize_along_network, realize_in_region, realize_potential_in_region, CourseDecider,
    CourseOpportunity, CourseOutcome, CourseRealization, CourseRealizeSpec, CourseRule,
    NetworkRealizeSpec, NetworkRule, RareCourseCandidate, RareCoursePromotion, RarePromotionSpec,
    RareSiteCandidate, RareSitePromotion, RealizedCourse, RealizedSite, RegionGround,
    RegionRealizeSpec, RegionRule, SiteDecider, SiteOpportunity, SiteOutcome,
};
pub use reconcile::{
    course_interval_correspondence, locus_correspondence, reconcile, refine_course_commitments,
    refine_locus_commitments, ReconcileMatch, Reconciliation, RefinedCommitment, RefinementOrigin,
};
pub use roles::{
    deterministic_course_id, deterministic_site_id, Body, CourseInterval, CoursePos, CourseProfile,
    Influence, Locus, Region, Relation, Spacing, SubjectMeta,
};
pub use shaping::{GroundShaping, Shaped};
