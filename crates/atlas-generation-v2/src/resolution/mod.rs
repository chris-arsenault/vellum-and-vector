//! Four-pillar progressive geographic resolution library (ADR 0030).
//!
//! Reference consumer: [`crate::hydrology::waterfalls`].
//!
//! ## Quick-Pick Guide for Domain Authors
//!
//! | Domain Geometry | Container & Anchor | Organizer | Physical Shaper(s) |
//! | :--- | :--- | :--- | :--- |
//! | **1D Course / Corridor** (rivers, coasts, faults, routes) | `SubjectSet<D>` + `CarrierAnchor::OnCourse` | [`organize_along_course`] (`atlas_hpc::PrefixProfile`) | [`carve_valley_corridor`], [`carve_transverse_scarp`], [`shape_modulated_corridor`], [`articulate_transverse_crest`] |
//! | **1D Network / Fractures** (volcanic belts, ore lodes, springs) | `SubjectSet<D>` + `CarrierAnchor::OnBody` or `Free` | [`organize_on_network`] (anisotropic strike + junction boost) | [`sculpt_edifice_form`], [`sculpt_sub_edifice_form`] |
//! | **2D Areal Patch / Margin** (wetlands, forests, tarns, districts) | `SubjectSet<D>` + `CarrierAnchor::OnBody` (`Interior` / `Margin`) | [`organize_patches_and_margins`] (`DominantMargins`, `InterfaceClusters`, `SillDelineatedBasin`) | [`grade_sill_and_basin`] |
//! | **Dual-Manifold Interface** (crossings, fords, passes, landings) | `SubjectSet<D>` + `CarrierAnchor::OnCourse` | [`organize_interface_sites`] (opposing-bank / constriction pairing) | [`shape_modulated_corridor`], [`articulate_transverse_crest`] |
//!
//! Always derive discovery floors, spacing, and dimensions continuously from
//! [`crate::scale::ScaleContext`] (`spacing_m`, `finest_m`) rather than branching on scale enums,
//! and persist `SubjectSet<D>` in `ByteStore` so off-map aprons and influences slice automatically.
pub mod compose;
pub mod container;
pub mod organizers;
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
    Authority, Body, BodyZone, CarrierAnchor, CourseStretch, DistributionRole, Influence, Locus,
    PopulationAccounting, RoleSet, Salience, SemanticRelation, Subject, SubjectMeta, SubjectSet,
};
pub use organizers::{
    organize_along_course, organize_interface_sites, organize_on_network,
    organize_patches_and_margins, CourseImpulse, CourseOrganizeSpec, CourseRegime, CourseSegment,
    CourseStationSample, DistributionRegime, InterfaceOrganizeSpec, InterfaceProbe, InterfaceSite,
    NetworkCluster, NetworkOrganization, NetworkOrganizeSpec, NetworkSegment, NetworkSite,
    OrganizedPatch, PatchOrganizeSpec,
};
pub use runner::{
    lineage_discovery_id, project_onto_line, refine_subjects, sample_line_fraction,
    slice_line_fraction, BodyCarrierFn, Candidate, CarrierLookup, CourseCarrierFn, DecomposeFn,
    MergeDomainFn, Occupied, ProgressiveSpec, ReconciledSubject, RefinementOutcome,
    RetainedMagnitudeFn,
};
pub use shaping::{
    articulate_transverse_crest, carve_transverse_scarp, carve_valley_corridor,
    grade_sill_and_basin, sculpt_edifice_form, sculpt_sub_edifice_form, shape_modulated_corridor,
    BasinProfile, CorridorModulation, EarthworkPiece, EdificeProfile, TransverseScarp,
    TransverseScarpProfile, ValleyCorridor, ValleyProfile,
};
