//! Long-term climate on the accepted geography, in the map's east/north metre frame.
mod atmosphere;
mod currents;
mod grid;
mod publication;
#[cfg(test)]
mod tests;

use crate::{
    elevation::Terrain,
    scale::Scale,
    spatial::{smooth, Point},
};
use atlas_map::{spatial::SpatialKernel, Id};
pub use atmosphere::{
    moisture, temperature, wind, Moisture, MoistureControls, Rainfall, Temperature, Thermal,
    ThermalControls, Wind, WindControls, WindSample,
};
pub use currents::{ocean_circulation, CurrentControls, CurrentRoute, Marine, Ocean};
pub use grid::ClimateDomain;
pub use publication::ClimateBand;
use serde::{Deserialize, Serialize};

pub const THERMAL: &str = "thermal-character";
pub const OCEAN: &str = "ocean-current-pattern";
pub const WIND: &str = "wind-pattern";
pub const MOISTURE: &str = "moisture-character";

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
/// Early source forcing evaluated once against the accepted elevation at each
/// climate station. Sampling errors propagate before any product is installed.
pub struct ClimateSources {
    values: Vec<ClimateForcing>,
}
impl ClimateSources {
    pub fn sample(
        d: &ClimateDomain,
        forcing: &dyn Fn(Point, f64) -> Result<ClimateForcing, String>,
    ) -> Result<Self, String> {
        let mut values = vec![];
        atlas_hpc::try_collect_into(
            &mut values,
            (0..d.topo.grid.count()).map(|i| {
                let p = d.topo.grid.point(i);
                let v = forcing(p, f64::from(d.topo.values[i][0]))?;
                if ![
                    v.fire_warming_c,
                    v.aurora,
                    v.pressure_upwelling,
                    v.pressure_wake,
                    v.pressure_storm,
                    v.pressure_direction[0],
                    v.pressure_direction[1],
                ]
                .iter()
                .all(|v| v.is_finite())
                {
                    return Err("A climate source returned a nonfinite influence".into());
                }
                Ok::<_, String>(v)
            }),
        )?;
        Ok(Self { values })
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
pub(super) fn unit([x, y]: Point) -> Point {
    let len = x.hypot(y);
    if len <= 1e-10 {
        [0., 0.]
    } else {
        [x / len, y / len]
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClimateControls {
    pub temperature: ThermalControls,
    pub currents: CurrentControls,
    pub wind: WindControls,
    pub moisture: MoistureControls,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Climate {
    pub thermal: Thermal,
    pub ocean: Ocean,
    pub wind: Wind,
    pub moisture: Moisture,
}
impl Climate {
    #[expect(
        clippy::too_many_arguments,
        reason = "Expose the four seeds, controls and captured parent alongside the two sampling capabilities"
    )]
    pub fn generate(
        k: &dyn SpatialKernel,
        terrain: &Terrain,
        scale: Scale,
        seeds: [u64; 4],
        controls: &ClimateControls,
        parent: Option<&Self>,
        forcing: &dyn Fn(Point, f64) -> Result<ClimateForcing, String>,
    ) -> Result<Self, String> {
        let d = ClimateDomain::from_terrain(k, terrain, scale)?;
        let sources = ClimateSources::sample(&d, forcing)?;
        let thermal = temperature(
            &d,
            seeds[0],
            &controls.temperature,
            parent.map(|p| &p.thermal),
            &sources,
        )?;
        let ocean = ocean_circulation(
            k,
            &d,
            &thermal,
            seeds[1],
            &controls.currents,
            parent.map(|p| &p.ocean),
            &sources,
        )?;
        let wind = wind(
            &d,
            &thermal,
            &ocean,
            seeds[2],
            &controls.wind,
            parent.map(|p| &p.wind),
            &sources,
        )?;
        let moisture = moisture(
            &d,
            &thermal,
            &ocean,
            &wind,
            seeds[3],
            &controls.moisture,
            parent.map(|p| &p.moisture),
            &sources,
        )?;
        Ok(Self {
            thermal,
            ocean,
            wind,
            moisture,
        })
    }
}
