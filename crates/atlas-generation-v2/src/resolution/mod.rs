//! Progressive geographic resolution library: scale-aware commitments, swaths, generative
//! realization, ground shaping, identity reconciliation, and structural refinement operators.
//!
//! While `atlas-chance` standardizes randomness/noise and [`crate::forming`] standardizes
//! geometric shape construction, this module encodes the **World → Region → City → Ground**
//! generative rhythm across every V2 outcome owner:
//!
//! 1. **Coarse deferral + rare promotion**: when a phenomenon is sub-scale at the current map
//!    spacing ([`ScaleReadiness`] → [`ResolutionMode::DeferToSwath`]), emit an unresolved swath
//!    ([`CourseSwath`], [`NetworkSwath`], [`Distribution`], or [`Potential`]) and promote *only*
//!    rare iconic landmarks to [`Established`] via [`promote_rare_course_landmarks`] /
//!    [`promote_rare_site_landmarks`].
//! 2. **Fine generative realization**: at finer scales ([`ResolutionMode::RealizePeers`] /
//!    [`ResolutionMode::ArticulateDetail`]), **honor & reconcile** parent commitments
//!    ([`refine_course_commitments`] / [`refine_locus_commitments`]), **discount** established
//!    giants ([`AccountedInterval`] / [`AccountedFootprint`]), **generatively realize** remaining
//!    swaths into competing morphological outcomes ([`realize_along_course`],
//!    [`realize_along_network`], [`realize_in_region`], [`realize_potential_in_region`]) with
//!    zero arbitrary per-parent count caps, attach [`GroundShaping`] directives so physical
//!    terrain agrees, and carry [`Accounting::UnresolvedRemainder`] downward.
//!
//! **Rule of thumb:** Functions in [`probe`] are read-only measurements of existing terrain—use
//! them as *evidence*, never as standalone coarse-scale feature classifiers.
//!
//! # What to reach for
//!
//! | The process needs | Reach for | Not |
//! |---|---|---|
//! | Decide whether to defer a phenomenon to a swath, realize peers, or articulate detail | [`ScaleReadiness::mode`] (`DeferToSwath` / `RealizePeers` / `ArticulateDetail`) | hardcoded `if World` switches or stamping sub-scale features on coarse DEMs |
//! | Pass unresolved opportunity along a river, fault network, or region | [`CourseSwath`], [`NetworkSwath`], [`Distribution`], [`Potential`] | an undifferentiated float grid or premature point scatter |
//! | Promote only iconic rare-tail landmarks at coarse scale (Niagara, Fuji, Everglades) | [`promote_rare_course_landmarks`], [`promote_rare_site_landmarks`] | classifying every steep cell or hill as a world landmark |
//! | Discount established giants before realizing new peers | [`AccountedInterval`] (`CourseSwath::residual_at`), [`AccountedFootprint`] (`Distribution::residual_at`) | sampling raw parent intensity directly |
//! | Generatively turn swaths into competing outcomes (rapids vs falls, canyon vs scarp, etc.) | [`realize_along_course`], [`realize_along_network`], [`realize_in_region`], [`realize_potential_in_region`] | a passive DEM cliff-classifier or a 1-per-river hard cap |
//! | Ensure newly realized falls, canyons, or cones deform local terrain/bed | [`GroundShaping`], [`Shaped`] | pasting flat symbols onto smooth inherited elevation |
//! | Measure longitudinal slopes or steep stretches as read-only evidence | [`probe_course_profile`], [`probe_course_swaths`] | `path.windows(2)` steepest-segment winners |
//! | Honor parent identities, retain unmatched parents, and mint fresh peer IDs | [`refine_course_commitments`], [`refine_locus_commitments`], [`reconcile`] | `(parent_id, kind)` single-slot keys or rank-stealing |
//! | Keep a station or swath anchored across river clipping or meandering | [`CourseProfile`], [`CourseInterval`], [`CourseProfile::remap_interval`], [`CourseSwath::remap`] | raw vertex indices or distances from a clipped endpoint |
//! | Distinguish search area, physical footprint, influence reach, and spacing | [`Locus`], [`Body`], [`Region`], [`Influence`], [`Spacing`] | one `radius_m: f64` field |
//! | Capture an off-map cause whose effect enters a child map | [`Influence::capture_bounds`] | testing only whether the center is inside the frame |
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

pub use commitment::{
    AccountedFootprint, AccountedInterval, Accounting, Authority, CourseSwath, Distribution,
    Established, NetworkSwath, Potential, ResolutionMode, Resolved, ScaleReadiness,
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
    Influence, Locus, Region, Relation, Spacing,
};
pub use shaping::{GroundShaping, Shaped};
