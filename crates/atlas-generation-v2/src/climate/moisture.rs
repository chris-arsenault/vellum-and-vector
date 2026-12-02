use super::{
    anchored, anchors_valid, grid::Field, unit, ClimateAnchor, ClimateDomain, Ocean, Thermal, Wind,
};
use crate::{
    chance::{Chance, Noise},
    geography::Upstream,
    spatial::{mix, span, Point},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MoistureControls {
    pub wetness: f64,
    pub drying_reach_metres: f64,
    pub orographic_contrast: f64,
    pub storm_contribution: f64,
    pub anchors: Vec<ClimateAnchor>,
}
impl Default for MoistureControls {
    fn default() -> Self {
        Self {
            wetness: 1.,
            drying_reach_metres: 700_000.,
            orographic_contrast: 1.,
            storm_contribution: 1.,
            anchors: vec![],
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Rainfall {
    pub annual_mm: f64,
    pub aridity: f64,
    pub seasonal_contrast: f64,
    pub fog: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Moisture {
    field: Field<4>,
    anchors: Vec<ClimateAnchor>,
}
impl Moisture {
    pub fn sample(&self, p: Point) -> Option<Rainfall> {
        let [rain, demand, seasonal_contrast, fog] = self.field.at(p)?;
        let annual_mm = anchored(rain, &self.anchors, p, self.field.grid.wrap);
        Some(Rainfall {
            annual_mm,
            aridity: (1. - annual_mm / demand.max(1.)).clamp(0., 1.),
            seasonal_contrast,
            fog,
        })
    }
}
/// Moisture runs last in climate: it carries sea supply along the wind, over the ground
/// and the temperatures that wind and currents have set.
pub fn moisture(
    d: &ClimateDomain,
    up: &Upstream<'_>,
    seed: u64,
    c: &MoistureControls,
    parent: Option<&Moisture>,
) -> Result<Moisture, String> {
    if ![
        c.wetness,
        c.drying_reach_metres,
        c.orographic_contrast,
        c.storm_contribution,
    ]
    .iter()
    .all(|v| v.is_finite() && *v >= 0.)
        || c.drying_reach_metres == 0.
        || !anchors_valid(&c.anchors)
        || c.anchors.iter().any(|a| a.value < 0.)
    {
        return Err("Invalid moisture calibration or rainfall zone".into());
    }
    let (t, ocean, w) = (up.get::<Thermal>()?, up.get::<Ocean>()?, up.get::<Wind>()?);
    let forcing = d.forcing(up)?;
    let noise = Noise::new(
        Chance::for_seed(seed, "climate.moisture.trajectory-mixing"),
        span(d.world.bounds) * 0.18,
        2,
    );
    let step = d.step();
    let field = Field::from_fn(&d.topo.grid, |i, p| {
        let [h, coast, fade] = d.topo(p);
        let air = w.near(p);
        let monsoon = air.seasonal_reversal;
        let storm = ocean.storm(p);
        let axis = unit(air.vector);
        let heat = t.near(p).mean_c;
        let mut sea_supply = 0.42;
        let mut travelled = 0.;
        let mut climbs = 0.;
        let mut pos = p;
        let mut downstream = h.max(0.);
        let mut windward = 0.;
        // Walk the actual incoming streamline. Every ascent upstream strips
        // supply before it reaches the querying site, even after a later descent.
        for n in 0..48 {
            let direction = unit(w.near(pos).vector);
            let move_by = step * (1. + 0.11 * n as f64);
            if direction == [0., 0.] {
                break;
            }
            let next = [
                pos[0] - direction[0] * move_by,
                pos[1] - direction[1] * move_by,
            ];
            let Some(next_chart) = d.topo.grid.chart(next) else {
                if let Some(v) = parent.and_then(|v| v.sample(pos)) {
                    sea_supply = (v.annual_mm / 1500.).clamp(0.08, 1.8);
                }
                break;
            };
            let [up, shore, _] = d.topo(next_chart);
            let ascent = (downstream - up.max(0.)).max(0.);
            if n == 0 {
                windward = ascent;
            } else {
                climbs += ascent;
            }
            travelled += move_by;
            if shore <= 0. {
                let warmth = t.near(next_chart).mean_c;
                sea_supply = 0.48
                    + 0.91 * ((warmth + 8.) / 37.).clamp(0., 1.)
                    + ocean.sample(next_chart).map_or(0., |s| s.warm_wake * 0.15);
                break;
            }
            downstream = up.max(0.);
            pos = next_chart;
        }
        let fog = (-coast.abs() / 65_000.).exp()
            * (ocean.sample(p).map_or(0., |s| s.upwelling) + forcing[i].pressure_upwelling * 0.2)
                .min(1.);
        let attenuation =
            (-travelled / c.drying_reach_metres - climbs * c.orographic_contrast / 1750.).exp();
        let lift = 1. + c.orographic_contrast * (windward / 650.).min(3.);
        let storms = storm * c.storm_contribution * 480. + monsoon * 190.;
        let rain = c.wetness
            * (95. + 1500. * sea_supply * attenuation * lift + storms + fog * 120.)
            * (1. + 0.07 * d.world.sample(p, |q| noise.signed(q)));
        let demand = 350. + 1050. * ((heat + 10.) / 43.).clamp(0., 1.4);
        let season = (0.18 + 0.58 * monsoon + 0.12 * storm + 0.09 * axis[1].abs()).clamp(0., 1.);
        let local = [rain, demand, season, fog];
        parent.and_then(|v| v.field.at(p)).map_or(local, |old| {
            std::array::from_fn(|i| mix(old[i], local[i], fade * 0.48))
        })
    });
    Ok(Moisture {
        field: field.inherit(d, parent.map(|v| &v.field)),
        anchors: c.anchors.clone(),
    })
}
