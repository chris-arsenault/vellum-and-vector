//! Long-term climate on the accepted geography, in the map's east/north metre frame.
//! Each product keeps its stations private to its own module and is read through
//! named accessors; the owners run wind, currents, temperature, then moisture.
pub(crate) mod currents;
pub(crate) mod grid;
pub(crate) mod moisture;
mod publication;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
pub(crate) mod thermal;
pub(crate) mod wind;

use crate::spatial::{smooth, Point};
use atlas_map::Id;
pub use currents::{ocean_circulation, CurrentControls, CurrentRoute, Marine, Ocean, StormTrack};
pub use grid::ClimateDomain;
pub use moisture::{moisture, Moisture, MoistureControls, Rainfall};
pub use publication::ClimateBand;
use serde::{Deserialize, Serialize};
pub use thermal::{temperature, Temperature, Thermal, ThermalControls};
pub use wind::{wind, Wind, WindControls, WindSample};

pub const THERMAL: &str = "thermal-character";
pub const OCEAN: &str = "ocean-current-pattern";
pub const WIND: &str = "wind-pattern";
pub const MOISTURE: &str = "moisture-character";

/// Magical source influence at one climate station.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClimateForcing {
    pub fire_warming_c: f64,
    pub aurora: f64,
    pub pressure_upwelling: f64,
    pub pressure_wake: f64,
    pub pressure_storm: f64,
    pub pressure_direction: Point,
    pub pressure_source: Option<Id>,
}
impl ClimateForcing {
    /// The stronger of two influences, field by field. A pressure ray's direction and
    /// source come with its stronger reach.
    fn strongest(self, other: Self) -> Self {
        let reach = |f: &Self| f.pressure_wake.max(f.pressure_upwelling);
        let ray = if reach(&other) > reach(&self) {
            &other
        } else {
            &self
        };
        Self {
            fire_warming_c: self.fire_warming_c.max(other.fire_warming_c),
            aurora: self.aurora.max(other.aurora),
            pressure_upwelling: self.pressure_upwelling.max(other.pressure_upwelling),
            pressure_wake: self.pressure_wake.max(other.pressure_wake),
            pressure_storm: self.pressure_storm.max(other.pressure_storm),
            pressure_direction: ray.pressure_direction,
            pressure_source: ray.pressure_source,
        }
    }
    fn finite(&self) -> bool {
        [
            self.fire_warming_c,
            self.aurora,
            self.pressure_upwelling,
            self.pressure_wake,
            self.pressure_storm,
            self.pressure_direction[0],
            self.pressure_direction[1],
        ]
        .iter()
        .all(|v| v.is_finite())
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ClimateAnchor {
    pub center: Point,
    pub radius_metres: f64,
    pub value: f64,
}
impl ClimateAnchor {
    fn weight(self, p: Point, wrap: Option<f64>) -> f64 {
        let mut dx = p[0] - self.center[0];
        if let Some(w) = wrap {
            dx -= (dx / w).round() * w;
        }
        smooth(1. - dx.hypot(p[1] - self.center[1]) / self.radius_metres.max(f64::MIN_POSITIVE))
    }
}
fn anchored(mut value: f64, anchors: &[ClimateAnchor], p: Point, wrap: Option<f64>) -> f64 {
    for a in anchors {
        value = crate::spatial::mix(value, a.value, a.weight(p, wrap));
    }
    value
}
fn anchors_valid(anchors: &[ClimateAnchor]) -> bool {
    anchors.iter().all(|a| {
        a.center.iter().all(|c| c.is_finite())
            && a.value.is_finite()
            && a.radius_metres.is_finite()
            && a.radius_metres > 0.
    })
}
/// The temperature, °C, open water settles to at a latitude when nothing carries heat to
/// or from it: warm near the equator, near freezing toward the poles. Ocean circulation
/// carries water away from it; temperature reads the departure.
pub(super) fn sea_equilibrium(lat_degrees: f64) -> f64 {
    const EQUATOR_C: f64 = 28.;
    const POLE_CONTRAST_C: f64 = 30.;
    const FREEZING_C: f64 = -1.8;
    (EQUATOR_C - POLE_CONTRAST_C * lat_degrees.to_radians().sin().powi(2)).max(FREEZING_C)
}
pub(super) fn unit([x, y]: Point) -> Point {
    let len = x.hypot(y);
    if len <= 1e-10 {
        [0., 0.]
    } else {
        [x / len, y / len]
    }
}
