//! Progressive geographic resolution primitives: parent commitment types, named spatial roles,
//! deterministic identity reconciliation, and composable operators for the six refinement verbs.
//!
//! While `atlas-chance` standardizes randomness/noise and [`crate::forming`] standardizes
//! geometric shape construction, this module gives every V2 outcome owner typed building blocks
//! for refining geography from coarse fields to localized structures and sites without conflating
//! geographic identity, spatial role, and domain computation.
//!
//! # What to reach for
//!
//! | The process needs | Reach for | Not |
//! |---|---|---|
//! | Pass favorable conditions with no guaranteed count | [`Potential`] | an undifferentiated float grid |
//! | Carry aggregate abundance without double-counting established giants | [`Distribution`] with [`Accounting::WholePopulation`] + [`Distribution::residual_at`] | sampling raw parent intensity directly |
//! | Preserve a particular named subject across zoom levels | [`Established`] + [`Authority`] | re-deriving IDs from rank or cell order |
//! | Refine a subject whose parts are already partially known | [`Resolved`] | replacing parent parts silently |
//! | Distinguish search area, physical footprint, influence reach, and spacing | [`Locus`], [`Body`], [`Region`], [`Influence`], [`Spacing`] | one `radius_m: f64` field |
//! | Capture an off-map cause whose effect enters a child map | [`Influence::capture_bounds`] | testing only whether the center is inside the frame |
//! | Keep a waterfall/bridge station anchored across river clipping or rerouting | [`CourseProfile`], [`CourseInterval`], [`CourseProfile::remap_interval`] | raw vertex indices or distances from a clipped endpoint |
//! | Match child discoveries against parent identities without stealing names | [`reconcile`], [`course_interval_correspondence`], [`locus_correspondence`] | `(parent_id, kind)` key with steepest-segment winner |
//! | Trace coherent areas from multi-evidence fields with dry islands kept | [`delineate_field`] with [`DelineationSpec::hysteresis_low`] | a single noisy contour or circle |
//! | Detect waterfalls, cataracts, and rapids invariant to vertex spacing | [`localize_along_course`] | `path.windows(2)` steepest segment |
//! | Place vents, fissures, or waystations favoring structural intersections | [`localize_along_network`] | uniform grid or blind scatter |
//! | Discover occurrences across a region accounting for established giants | [`localize_in_region`] | uniform exclusion circles |
//! | Split a waterfall crest around islands or shape an asymmetric edifice | [`articulate_course_crest`], [`articulate_body_contour`] | compass discs or single point icons |
//! | Break a complex into members that survive partial frame crops | [`decompose_complex`] | inventing a second parent complex per crop |
//! | Derive downstream features from upstream causes with clear provenance | [`manifest_from`] + [`Relation::ManifestationOf`] | untyped `evidence: Id` or flat string tags |
//! | Summarize fine detail back to a coarse overview or consistency check | [`generalize_envelope`], [`generalize_locus`] | mutating parent map records |
pub mod commitment;
pub mod operators;
pub mod reconcile;
pub mod roles;
#[cfg(test)]
mod tests;

pub use commitment::{
    AccountedFootprint, Accounting, Authority, Distribution, Established, Potential, Resolved,
};
pub use operators::{
    articulate_body_contour, articulate_course_crest, decompose_complex, delineate_field,
    generalize_envelope, generalize_locus, localize_along_course, localize_along_network,
    localize_in_region, manifest_from, BodyArticulationSpec, BreakMorphology, Constituent,
    CourseBreak, CourseProfileSpec, DelineationSpec, LocalizedPoint, Manifested,
    NetworkLocalizeSpec, RegionLocalizeSpec,
};
pub use reconcile::{
    course_interval_correspondence, locus_correspondence, reconcile, ReconcileMatch,
    Reconciliation,
};
pub use roles::{
    Body, CourseInterval, CoursePos, CourseProfile, Influence, Locus, Region, Relation, Spacing,
};
