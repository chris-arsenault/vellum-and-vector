//! GEOS operations and spatial indices shared by the servers and Python.
pub mod editing;
pub mod geometry;
mod geometry_bulk;
mod geometry_sites;
mod geometry_trace;
pub mod native_map_geometry;
pub struct EncodedGeometry {
    pub bytes: Vec<u8>,
    pub bounds: atlas_map::Bounds,
}
