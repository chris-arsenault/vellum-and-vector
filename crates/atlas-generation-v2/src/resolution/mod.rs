//! Progressive geographic resolution across map scales (Essay v2: *Progressive geographic
//! resolution*, [ADR 0031]).
//!
//! A geographic feature is stored in [`SubjectSet<D>`] as a [`Subject<D>`] expressing its current
//! epistemic commitment (Essay §02):
//! - an aggregate [`Distribution`] over a `Course`, `Network`, or `Region` support with a physical
//!   budget and characteristic `spacing_m`, or
//! - an `Established` individual occurrence carrying distinct Radius Test dimensions (Essay §03):
//!   positional `uncertainty_m` on [`container::Locus`], physical body [`Radii::extent_m`], system
//!   localization scale [`Radii::localize_m`], constituent decomposition scale
//!   [`Radii::constituent_m`], and cross-process [`Effect::reach_m`].
//!
//! [`resolve`] owns the scale step (`Inherit -> Localize -> Settle -> Articulate -> Decompose ->
//! Manifest`). A domain implements [`Family`], defining only *how* its phenomenon behaves and how
//! [`Family::articulate`] builds occupied [`Body`] geometry and physical `Ground` work **once** on
//! the first map whose fine mesh resolves `extent_m`. Downstream processes query occupied ground
//! and environmental media (`Heat`, `Spray`) through [`Presences`].
//!
//! [ADR 0031]: ../../../../docs/adr/0031-library-owned-scale-resolution.md
pub mod compose;
pub mod container;
pub mod family;
pub mod organizers;
pub mod population;
pub mod presence;
pub mod runner;
pub mod shaping;
#[cfg(test)]
mod tests;

pub use compose::{
    corridor_locus_modulations, decompose_course_stretch, draw_weighed, realize_corridor_locus,
    scan_corridor_regimes, BrinkIsland, CorridorLocusSpec, CorridorRegimeSpec, DeformOp,
    LocusAssembly, PlanformOp, SiteContext, SplitOp, StretchDecomposeSpec, ToeOp,
};
pub use container::{
    Authority, Body, BodyZone, CarrierAnchor, CourseStretch, Distribution, Effect, EffectMedium,
    Radii, RoleSet, Salience, SemanticRelation, Subject, SubjectMeta, SubjectSet, MEDIA,
};
pub use family::{
    Articulation, DistributionSpec, Family, FamilyKey, Occurrence, Search, Site, FAMILIES,
};
pub use organizers::{
    organize_along_course, organize_on_network, CourseOrganizeSpec, CourseRegime,
    CourseStationSample, NetworkOrganizeSpec, NetworkSegment,
};
pub use presence::Presences;
pub use runner::{project_onto_line, resolve, sample_line_fraction, slice_line_fraction, Occupied};
pub use shaping::{
    carve_valley_corridor, sculpt_edifice_form, sculpt_sub_edifice_form, shape_modulated_corridor,
    CorridorModulation, EarthworkPiece, EdificeProfile, ValleyProfile,
};
