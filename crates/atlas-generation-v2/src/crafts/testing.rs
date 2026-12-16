//! Constructed ground for the crafts' tests: a 600 × 400 km world sampled every 10 km,
//! sea along its southern edge.
use super::*;
use crate::hydrology::{Detail, Domain, HydroClimate, HydroFeature, Site};
use atlas_map::{regions::rectangle, Bounds};
use atlas_publication::identity::Lineage;
use atlas_spatial::geometry::NativeGeos;

/// The sea along the southern edge, this many metres deep into the map.
pub const SHORE: f64 = 20_000.;

pub fn domain<'a>(k: &'a NativeGeos, site: impl Fn(Point) -> Site + 'a) -> Domain<'a> {
    let bounds = Bounds(0., 0., 600_000., 400_000.);
    Domain {
        kernel: k,
        bounds,
        outline: rectangle(bounds),
        spacing: 10_000.,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(bounds, 10_000., 1, false, false),
        lineage: Lineage::of_world(5),
        detail: Detail::World,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(move |p| Ok(site(p))),
    }
}
/// Ground at `height`, sea south of the shore, with the climate given.
pub fn site(p: Point, height: f64, climate: HydroClimate) -> Site {
    Site {
        height: if p[1] < SHORE { -50. } else { height },
        coast: p[1] - SHORE,
        inland_sea: false,
        permeability: 0.35,
        hardness: 0.5,
        crater: false,
        climate,
        ..Site::default()
    }
}
pub fn record(name: &str, kind: &str, area: Bounds) -> HydroFeature {
    HydroFeature {
        id: Id::v5(Id::NIL, name.as_bytes()),
        cause: Id::NIL,
        kind: kind.into(),
        layer: "ice".into(),
        geometry: rectangle(area),
        attributes: Default::default(),
        subject: Default::default(),
    }
}
