//! Features across map scales: one record, one scale step, one lookup ([ADR 0031]).
//!
//! A feature — a waterfall, a volcano, later a marsh or a ford — is held as a [`Subject`] that
//! says what maps have decided about it and what is still open. It is either an open
//! [`Population`] (members of a kind occur here to a budget, none of them an individual yet) or
//! an established individual whose exact place, body and parts stay open until a map is fine
//! enough for the [`Sizes`] that go with each.
//!
//! [`resolve`] is the scale step every family runs on every map. It decides *when*: a map
//! *notes* a feature, and holds it as an individual, when its renown reaches across a set share
//! of the country the map covers, and *draws* its body when its extent spans the map's mesh.
//! Only then does it ask the family. A family fills in [`Family`] and decides only *how*.
//!
//! A [`Population`]'s members are one fixed sequence, greatest first. Its support holds one
//! member for each of its spacings, so give a population the physical distance between
//! neighbouring members: the usual member is the budget divided among them, whatever ground the
//! population happens to cover. A member is known no further than it stands out among its own,
//! so a sheet marks only the members that stand apart on it.
//!
//! ## Adding a family
//!
//! 1. Add its row to [`FAMILIES`].
//! 2. Fill in [`Family`]: the populations a map has evidence for and their budgets, the sizes
//!    of a member, the sites a member can sit on, the member itself, its body, its parts, its
//!    effects and the outline of each effect, and what an individual costs its population.
//!    Choose among forms with a weighed catalogue through [`draw_weighed`], whose rows carry
//!    what the code would otherwise branch on; find sites with the organizers below; cut the
//!    ground with the shapers.
//! 3. Call [`resolve`] from the process that owns the family's product, store the returned set
//!    beside the product with [`SubjectSet::write_beside`], and shape the ground for each record
//!    by what the map [`Decided`], on one map only: every finer map inherits that ground.
//!
//! What the step holds to, whatever the family: a member is the same member, of the same size
//! and near the same place, on every map that notes it; a finer map moves a place only
//! within the search the coarser map left open, and never once the feature has its body; a part
//! sits where its whole put it; an authored feature stays within what its author allowed; and a
//! population's members never take more than its budget.
//!
//! | Where the kind lives | Sites from | Ground shaped by |
//! | :--- | :--- | :--- |
//! | Along a course (rivers, coasts, faults, routes) | [`organize_along_course`] | [`carve_valley_corridor`], [`carve_transverse_scarp`], [`shape_modulated_corridor`], [`articulate_transverse_crest`] |
//! | On a network of fractures (belts, lodes, spring lines) | [`organize_on_network`] | [`sculpt_edifice_form`], [`sculpt_sub_edifice_form`] |
//! | Over ground in patches and margins (wetlands, woods, tarns) | [`organize_patches_and_margins`] | [`grade_sill_and_basin`] |
//! | Where two things meet (crossings, fords, passes, landings) | [`organize_interface_sites`] | [`shape_modulated_corridor`], [`articulate_transverse_crest`] |
//!
//! Readers of other families' features go through [`Presences`]: what covers this ground, what
//! heat or spray reaches this point.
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
    scan_corridor_regimes, CorridorLocusSpec, CorridorRegimeSpec, DecomposedCourseStep, DeformOp,
    LocusAssembly, PlanformOp, RealizedLocus, SiteContext, SplitOp, StretchDecomposeSpec, ToeOp,
};
pub use container::{
    Authority, Body, BodyZone, CarrierAnchor, CourseStretch, Effect, EffectMedium,
    EffectMediumFacts, Locus, Population, RoleSet, Salience, SemanticRelation, Sizes, Subject,
    SubjectMeta, SubjectSet, MEDIA,
};
pub use family::{Family, FamilyFacts, FamilyKey, Member, Opening, Search, Site, FAMILIES};
pub use organizers::{
    organize_along_course, organize_interface_sites, organize_on_network,
    organize_patches_and_margins, CourseImpulse, CourseOrganizeSpec, CourseRegime, CourseSegment,
    CourseStationSample, DistributionRegime, InterfaceOrganizeSpec, InterfaceProbe, InterfaceSite,
    NetworkCluster, NetworkOrganization, NetworkOrganizeSpec, NetworkSegment, NetworkSite,
    OrganizedPatch, PatchOrganizeSpec,
};
pub use population::{member_id, Drawn, Sequence};
pub use presence::{Presence, Presences};
pub use runner::{
    project_onto_line, resolve, sample_line_fraction, slice_line_fraction, Decided, Occupied,
    Record, Resolved,
};
pub use shaping::{
    articulate_transverse_crest, carve_transverse_scarp, carve_valley_corridor,
    grade_sill_and_basin, sculpt_edifice_form, sculpt_sub_edifice_form, shape_modulated_corridor,
    BasinProfile, CorridorModulation, EarthworkPiece, EdificeProfile, TransverseScarp,
    TransverseScarpProfile, ValleyCorridor, ValleyProfile,
};
