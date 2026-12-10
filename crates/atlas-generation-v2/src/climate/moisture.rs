use super::{
    anchored, anchors_valid, grid::Field, sea_equilibrium, unit, ClimateAnchor, ClimateDomain,
    Ocean, Thermal, Wind, WindSample,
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
            // Air carries sea moisture thousands of kilometres inland, rained out and
            // given back by the ground on the way; where it sinks, it simply yields none.
            drying_reach_metres: 5_000_000.,
            orographic_contrast: 1.,
            storm_contribution: 1.,
            anchors: vec![],
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Rainfall {
    pub annual_mm: f64,
    /// Water the air would take from wet ground over a year.
    pub demand_mm: f64,
    pub aridity: f64,
    pub seasonal_contrast: f64,
    pub fog: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Moisture {
    pub(crate) field: Field<4>,
    pub(crate) anchors: Vec<ClimateAnchor>,
}
impl Moisture {
    pub fn sample(&self, p: Point) -> Option<Rainfall> {
        let [rain, demand, seasonal_contrast, fog] = self.field.at(p)?;
        let annual_mm = anchored(rain, &self.anchors, p, self.field.grid.wrap);
        Some(Rainfall {
            annual_mm,
            demand_mm: demand.max(1.),
            aridity: (1. - annual_mm / demand.max(1.)).clamp(0., 1.),
            seasonal_contrast,
            fog,
        })
    }
}
/// Moisture air reaching land from beyond any sea brings, against air off the warmest sea.
const REMOTE_SUPPLY: f64 = 0.42;
/// How much more water a sea gives the air for each degree it is warmer: evaporation rises
/// some five percent a degree, a little slower than the air's capacity to hold it.
const SEA_SUPPLY_PER_C: f64 = 0.05;
/// Rain a rising column yields at most, against air that neither rises nor sinks.
const ASCENT_LIMIT: f64 = 2.;
/// How steeply the rain yield falls with pressure, per unit of the planetary belts' swing.
const ASCENT_PER_PRESSURE: f64 = 1.;
/// Rise of air carried poleward at the typical wind speed, in units of the planetary belts'
/// swing in pressure: it rides up over cooler air and rains, while air carried toward the
/// equator sinks, warms and dries. Western flanks of the subtropical highs are wet and their
/// eastern flanks dry for this reason as much as for the warmth of the water beneath.
const POLEWARD_ASCENT: f64 = 1.;
/// Steps traced back along the wind, each longer than the last.
const TRACE_STEPS: usize = 48;

/// Moisture the air takes up over water of this surface temperature, one over the
/// warmest open sea.
fn evaporation(sea_c: f64) -> f64 {
    (SEA_SUPPLY_PER_C * (sea_c - sea_equilibrium(0.))).exp()
}
/// Share of its moisture the air at `p` yields as rain, against air that neither rises nor
/// sinks: more where it converges into low pressure or is carried poleward and rises, little
/// where it sinks under a high or toward the equator, and never more than a rising column
/// can wring out.
fn ascent_yield(d: &ClimateDomain, air: &WindSample, p: Point) -> f64 {
    let poleward = air.vector[1] * d.lat(p).signum();
    let rising = POLEWARD_ASCENT * poleward - air.deep_pressure;
    ASCENT_LIMIT / (1. + (ASCENT_LIMIT - 1.) * (-ASCENT_PER_PRESSURE * rising).exp())
}
/// What the air reaching a site brought with it, traced back along the wind to its sea.
struct Trajectory {
    /// Moisture the air took up over its source sea.
    supply: f64,
    /// Metres the air has come over land: the straight distance back to where the trace
    /// ended, and never less than the distance to the nearest sea. Air that winds or
    /// circles in a cell mixes with the air beside it, so its loops add no drying.
    reach: f64,
    /// Metres of ground climbed on the way, before the last step to the site.
    climbs: f64,
    /// Metres the ground rises over the last step to the site.
    windward: f64,
}
/// Walk the incoming streamline back to the sea. Every ascent upstream strips supply
/// before it reaches the site, even after a later descent.
fn trace(
    d: &ClimateDomain,
    w: &Wind,
    t: &Thermal,
    ocean: &Ocean,
    parent: Option<&Moisture>,
    p: Point,
) -> Trajectory {
    let step = d.step();
    let mut path = Trajectory {
        supply: REMOTE_SUPPLY,
        reach: 0.,
        climbs: 0.,
        windward: 0.,
    };
    let mut pos = p;
    let mut downstream = d.topo(p)[0].max(0.);
    // Whether the trace found where its air came from: a sea or the parent's ground.
    let mut source = false;
    for n in 0..TRACE_STEPS {
        let direction = unit(w.near(pos).vector);
        if direction == [0., 0.] {
            break;
        }
        let move_by = step * (1. + 0.11 * n as f64);
        let next = [
            pos[0] - direction[0] * move_by,
            pos[1] - direction[1] * move_by,
        ];
        let Some(next) = d.topo.grid.chart(next) else {
            // Beyond a region's ground, the parent's rain says what the air brings,
            // less the yield of the air it fell from.
            if let Some(v) = parent.and_then(|v| v.sample(pos)) {
                let yielded = ascent_yield(d, &w.near(pos), pos);
                path.supply = (v.annual_mm / 1500. / yielded).clamp(0.08, 1.8);
                source = true;
            }
            break;
        };
        let [up, shore, _] = d.topo(next);
        let ascent = (downstream - up.max(0.)).max(0.);
        if n == 0 {
            path.windward = ascent;
        } else {
            path.climbs += ascent;
        }
        pos = next;
        if shore <= 0. {
            let sea_c = ocean
                .sample(next)
                .map_or_else(|| t.near(next).mean_c, |s| s.temperature_c);
            path.supply = evaporation(sea_c);
            source = true;
            break;
        }
        downstream = up.max(0.);
    }
    // Air that never leaves its cell is fed from the nearest sea by mixing.
    let inland = d.topo(p)[1].max(0.);
    path.reach = if source {
        d.world.dx(pos[0] - p[0]).hypot(pos[1] - p[1]).max(inland)
    } else {
        inland
    };
    path
}
/// Moisture runs last in climate. Air takes up water over the sea as warm as currents
/// have made it, carries it along the wind, and yields it as rain where it rises: into the
/// low pressure the wind was drawn from and up the ground in its way.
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
    let field = Field::from_fn(&d.topo.grid, |i, p| {
        let [_, coast, fade] = d.topo(p);
        let air = w.near(p);
        let monsoon = air.seasonal_reversal;
        let storm = ocean.storm(p);
        let axis = unit(air.vector);
        let heat = t.near(p).mean_c;
        let path = trace(d, w, t, ocean, parent, p);
        let fog = (-coast.abs() / 65_000.).exp()
            * (ocean.sample(p).map_or(0., |s| s.upwelling) + forcing[i].pressure_upwelling * 0.2)
                .min(1.);
        let attenuation = (-path.reach / c.drying_reach_metres
            - path.climbs * c.orographic_contrast / 1750.)
            .exp();
        let lift = 1. + c.orographic_contrast * (path.windward / 650.).min(3.);
        let yielded = path.supply * attenuation * ascent_yield(d, &air, p) * lift;
        let storms = storm * c.storm_contribution * 480. + monsoon * 190.;
        let rain = c.wetness
            * (95. + 1500. * yielded + storms + fog * 120.)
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
