//! What a generator hands over to make a finished map, whatever numerical model it runs:
//! the feature records it keeps, the catalogue of feature kinds and layer styles, and the
//! writer of map rasters with the paged arrays it writes through. Nothing here knows a
//! generation process or a numerical field.
pub mod authored;
pub mod authoring_catalog;
pub mod catalogue;
pub mod control;
pub mod features;
pub mod geotiff;
pub mod heightmap;
pub mod identity;
pub mod layers;
pub mod profile;
pub mod raster;
pub mod render;
pub mod storage;
pub mod terrain;
pub mod upload;
pub use profile::{HexSize, HexSizeFacts, Profile, ProfileFacts, HEX_SIZES, PROFILES};
