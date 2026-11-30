//! Fixed physical detail levels shared by both execution hosts.
use crate::{
    lattice::TRIANGLE_AREA,
    scale::{AreaUnit, MapScale},
};
pub use atlas_publication::{HexSize, Profile};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Draft,
    Standard,
    Fine,
}
/// The lattice cell span when `edges` triangle edges make one side of a `hex`.
pub fn real_scale_span(hex: HexSize, edges: u32) -> f64 {
    // A hex of side s spans s√3 across flats; its triangles have side s/n and their
    // centres sit side/√3 apart, so the centre spacing is across-flats / 3n.
    let spacing = hex.across_flats() / (3.0 * f64::from(edges.max(1)));
    TRIANGLE_AREA.sqrt() * spacing
}
impl Quality {
    pub fn cell_area_km2(self, profile: Profile) -> Result<f64, &'static str> {
        let world = match self {
            Self::Draft => 800.0,
            Self::Standard => 200.0,
            Self::Fine => 50.0,
        };
        match profile {
            Profile::World => Ok(world),
            Profile::Region => Ok(world * 0.01),
            _ => Err("A real-scale map takes its cell size from its hex size"),
        }
    }
    pub fn cell_span(self, profile: Profile) -> Result<f64, &'static str> {
        Ok(MapScale::area_units(
            self.cell_area_km2(profile)?,
            AreaUnit::SquareKilometre,
            AreaUnit::SquareMetre,
        )
        .sqrt())
    }
    /// How many triangle edges make one side of a hex. A hex holds six times its square.
    pub fn triangles_per_hex_edge(self) -> u32 {
        match self {
            Self::Draft => 1,
            Self::Standard => 2,
            Self::Fine => 3,
        }
    }
    /// The shared triangular lattice's cell span for a real-scale map at this hex size.
    pub fn real_scale_span(self, hex: HexSize) -> f64 {
        real_scale_span(hex, self.triangles_per_hex_edge())
    }
    /// The regional level whose cells give an extent of this many square metres about a
    /// standard region's triangle count: each level holds a seventh of the one above it.
    pub fn level_for_extent(area: f64) -> u32 {
        let reference = MapScale::REFERENCE_WIDTH * MapScale::REFERENCE_HEIGHT * 0.35;
        ((reference / area.max(1.)).ln() / 7f64.ln())
            .round()
            .max(1.) as u32
    }
    pub fn regional_span(self, level: u32) -> Result<f64, &'static str> {
        if level == 0 {
            return Err("Choose a positive regional scale level");
        }
        let detail = match self {
            Self::Draft => 4.0,
            Self::Standard => 1.0,
            Self::Fine => 0.25,
        };
        let standard_area = MapScale::REFERENCE_WIDTH * MapScale::REFERENCE_HEIGHT * 0.35
            / 7.0_f64.powf(f64::from(level))
            / 60_000.0;
        let span = (standard_area * detail).sqrt();
        if span.is_finite() && span > 0.0 {
            Ok(span)
        } else {
            Err("Regional scale exceeds numeric representation")
        }
    }
}
