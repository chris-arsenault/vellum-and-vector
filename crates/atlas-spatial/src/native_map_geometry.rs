use crate::{geometry::NativeGeos, EncodedGeometry};
use atlas_map::{spatial::SpatialKernel, Geometry};
use geos::{CoordDimensions, Geom, Geometry as Native, WKBWriter};
use std::io;
#[derive(Clone)]
pub struct NativeMapGeometry;
impl NativeMapGeometry {
    /// Transport already realized coordinates to PostGIS without snapping or normalizing.
    pub fn wkb(&self, shape: &Geometry) -> io::Result<Vec<u8>> {
        let geometry = crate::geometry::coordinates::read(shape).map_err(io::Error::other)?;
        let mut writer = WKBWriter::new().map_err(io::Error::other)?;
        writer.set_output_dimension(CoordDimensions::ThreeD);
        writer.write_wkb(&geometry).map_err(io::Error::other)
    }

    pub fn decode_wkb(&self, bytes: &[u8]) -> io::Result<Geometry> {
        let geometry = Native::new_from_wkb(bytes).map_err(io::Error::other)?;
        crate::geometry::coordinates::write(&geometry).map_err(io::Error::other)
    }

    pub fn encode(&self, shape: &Geometry, precision: f64) -> io::Result<EncodedGeometry> {
        let kernel = NativeGeos::new(precision).map_err(io::Error::other)?;
        let geometry = kernel.read_exact(shape).map_err(io::Error::other)?;
        let [w, s, e, n]: [f64; 4] = geometry
            .get_extent()
            .map_err(io::Error::other)?
            .try_into()
            .map_err(|_| io::Error::other("Invalid geometry extent"))?;
        Ok(EncodedGeometry {
            bytes: geometry.to_wkb().map_err(io::Error::other)?,
            bounds: atlas_map::Bounds(w, s, e, n),
        })
    }
    pub fn decode(&self, bytes: &[u8]) -> io::Result<Geometry> {
        NativeGeos::json(Native::new_from_wkb(bytes).map_err(io::Error::other)?)
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("Empty stored map geometry"))
    }
    /// The planar area of a stored geometry, in its own coordinate units squared.
    pub fn area(&self, bytes: &[u8]) -> io::Result<f64> {
        Native::new_from_wkb(bytes)
            .and_then(|geometry| geometry.area())
            .map_err(io::Error::other)
    }
    pub fn spatial(&self, precision: f64) -> io::Result<Box<dyn SpatialKernel + '_>> {
        Ok(Box::new(
            NativeGeos::new(precision).map_err(io::Error::other)?,
        ))
    }
}
