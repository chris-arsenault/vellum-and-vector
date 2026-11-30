//! Feature extraction and publication: numerical outputs and generated records become GIS products.
//! This stage runs during map production. View requests read the resulting GIS store and never
//! invoke extraction or open its numerical inputs.
// Arconis: docs/architecture/subsystems.arconis#item=extraction — feature extraction reads numerical outputs and writes GIS.
pub mod authored;
pub mod channels;
pub mod crop;
pub mod descriptor;
pub mod fields;
pub mod geographies;
pub mod history;
pub mod illustration;
pub mod inspection;
pub mod key;
pub mod placed;
pub mod product;
pub mod registry;
pub mod samples;
pub mod sampling;
pub mod town;
pub(crate) mod urban;
pub mod vectors;
pub use atlas_publication::{catalogue, geotiff, layers, raster, terrain, upload};
