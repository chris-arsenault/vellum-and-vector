//! Climate for tests: the four owners in stage order, each given only its declared reads.
use super::*;
use crate::geography::{Owned, Upstream};
use atlas_map::spatial::SpatialKernel;

pub(crate) struct Climate {
    pub thermal: Thermal,
    pub ocean: Ocean,
    pub wind: Wind,
    pub moisture: Moisture,
}
#[derive(Default)]
pub(crate) struct ClimateControls {
    pub temperature: ThermalControls,
    pub currents: CurrentControls,
    pub wind: WindControls,
    pub moisture: MoistureControls,
}
pub(crate) fn run(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    c: &ClimateControls,
    parent: Option<&Climate>,
) -> Climate {
    let wind = wind(
        d,
        &Upstream::of(Wind::ID),
        4,
        &c.wind,
        parent.map(|p| &p.wind),
    )
    .unwrap();
    let up = Upstream::of(Ocean::ID).with(&wind);
    let ocean = ocean_circulation(k, d, &up, 3, &c.currents, parent.map(|p| &p.ocean)).unwrap();
    let up = Upstream::of(Thermal::ID).with(&wind).with(&ocean);
    let thermal = temperature(d, &up, 2, &c.temperature, parent.map(|p| &p.thermal)).unwrap();
    let up = Upstream::of(Moisture::ID)
        .with(&thermal)
        .with(&ocean)
        .with(&wind);
    let moisture = moisture(d, &up, 5, &c.moisture, parent.map(|p| &p.moisture)).unwrap();
    Climate {
        thermal,
        ocean,
        wind,
        moisture,
    }
}
