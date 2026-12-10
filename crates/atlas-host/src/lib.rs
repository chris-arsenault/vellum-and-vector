//! Application composition and generation hosting. GIS storage lives in atlas-gis.
pub mod authored_maps;
pub mod authored_terrain;
#[cfg(target_arch = "wasm32")]
pub mod browser_workspace;
pub mod context_files;
pub mod context_inventory;
pub mod geology;
#[cfg(not(target_arch = "wasm32"))]
pub mod map_http;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_jobs;
pub mod store_fs;
pub mod structure_maps;
pub mod town_names;
