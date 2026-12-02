use super::{anchored, grid::Field, unit, ClimateAnchor, ClimateDomain, ClimateSources, Ocean};
use crate::{
    chance::{Chance, Noise},
    spatial::{mix, smooth, span, Point},
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BinaryHeap};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ThermalControls {
    pub warmth_c: f64,
    pub latitude_contrast_c: f64,
    pub seasonality: f64,
    pub maritime_reach_metres: f64,
    pub lapse_c_per_km: f64,
    pub anchors: Vec<ClimateAnchor>,
}
impl Default for ThermalControls {
    fn default() -> Self {
        Self {
            warmth_c: 0.,
            latitude_contrast_c: 52.,
            seasonality: 1.,
            maritime_reach_metres: 240_000.,
            lapse_c_per_km: 6.2,
            anchors: vec![],
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Temperature {
    pub mean_c: f64,
    pub seasonal_range_c: f64,
}
impl Temperature {
    pub fn winter_c(self) -> f64 {
        self.mean_c - self.seasonal_range_c * 0.5
    }
    pub fn summer_c(self) -> f64 {
        self.mean_c + self.seasonal_range_c * 0.5
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Thermal {
    // Dry ground and local terrain and source effects let a finer terrain add its delta once.
    field: Field<4>,
    anchors: Vec<ClimateAnchor>,
}
impl Thermal {
    /// The ground the temperature field describes.
    pub fn extent(&self) -> atlas_map::Bounds {
        self.field.grid.bounds
    }
    pub fn sample(&self, p: Point) -> Option<Temperature> {
        let [mean, range, _, _] = self.field.at(p)?;
        Some(Temperature {
            mean_c: anchored(mean, &self.anchors, p, self.field.grid.wrap),
            seasonal_range_c: range,
        })
    }
}
/// Spread of the broad massif around a station. Air over a wide high plateau is heated by
/// the plateau itself, so it is warmer than air at the same height over an isolated peak.
const MASSIF_SIGMA_METRES: f64 = 150_000.;
/// Share of the lapse cooling a broad massif gives back.
const MASS_HEATING: f64 = 0.3;
/// Spreads of the ground a basin is measured against: a valley against its walls, a wide
/// basin against its far rim. A station takes the deeper of the two.
const BASIN_SIGMA_METRES: [f64; 2] = [90_000., 270_000.];
/// Depth below its surroundings at which a basin holds its air fully.
const BASIN_DEPTH_METRES: f64 = 600.;
/// Spread over which slopes are read for the sun they face.
const SLOPE_SIGMA_METRES: f64 = 25_000.;
/// Warming per unit of poleward rise, for slopes that face the equator.
const ASPECT_C: f64 = 75.;
/// How much the wind stretches maritime reach downwind and shortens it upwind.
const ONSHORE: f64 = 0.55;
/// Warming of air over and beside water a warm current carries poleward.
const WARM_WAKE_C: f64 = 4.;
/// Chill of air over and beside water upwelling from the deep.
const UPWELLING_C: f64 = 4.;
/// Spread over which the sea's own warmth or chill reaches the nearby shore.
const SEA_AIR_SIGMA_METRES: f64 = 120_000.;

// Propagate maritime access through low passes and downwind. Mountain crossings expend
// reach in proportion to ascent, so neighbouring valleys can have distinct seasonal ranges;
// sea air carries far inland downwind of a coast and barely past the shore upwind of one.
fn maritime_cost(d: &ClimateDomain, wind: &Wind) -> Vec<f64> {
    let grid = &d.topo.grid;
    let [sx, sy] = grid.steps();
    let mut cost = vec![f64::INFINITY; grid.count()];
    let mut queue = BinaryHeap::new();
    let winds: Vec<Point> = (0..grid.count())
        .map(|i| unit(wind.vector(grid.point(i))))
        .collect();
    for (i, &[_, coast, _]) in d.topo.values.iter().enumerate() {
        let side = i % grid.cols == 0 || i % grid.cols + 1 == grid.cols;
        if coast <= 0.
            || (side && !grid.full_wrap())
            || i < grid.cols
            || i >= grid.count() - grid.cols
        {
            cost[i] = f64::from(coast.max(0.));
            queue.push(Reverse((cost[i].to_bits(), i)));
        }
    }
    while let Some(Reverse((key, i))) = queue.pop() {
        let distance = f64::from_bits(key);
        if distance > cost[i] {
            continue;
        }
        for (dx, dy) in [
            (-1, 0),
            (1, 0),
            (0, -1),
            (0, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
            (1, 1),
        ] {
            let Some(j) = grid.neighbour(i, dx, dy) else {
                continue;
            };
            let along = [dx as f64 * sx, dy as f64 * sy];
            let length = along[0].hypot(along[1]);
            let w = winds[i];
            let downwind = (w[0] * along[0] + w[1] * along[1]) / length;
            let ascent =
                f64::from((d.topo.values[j][0].max(0.) - d.topo.values[i][0].max(0.)).max(0.));
            let next = distance + length * (1. - ONSHORE * downwind) + ascent * 110.;
            if next < cost[j] {
                cost[j] = next;
                queue.push(Reverse((next.to_bits(), j)));
            }
        }
    }
    cost
}
/// Station elevation read at the scales temperature answers to.
struct Relief {
    /// Dry ground: land height, below sea level too, and the sea surface offshore.
    ground: Vec<f64>,
    /// Height of the broad massif around each station.
    massif: Vec<f64>,
    /// How far a station lies below its surroundings, from nought to one. Basins hold
    /// still air that bakes in summer and pools cold in winter.
    enclosure: Vec<f64>,
    /// Rise of the smoothed ground toward the nearer pole, per metre. Slopes that face
    /// the equator take more sun.
    poleward_rise: Vec<f64>,
}
fn relief(d: &ClimateDomain) -> Relief {
    let grid = &d.topo.grid;
    let step = d.step();
    let ground: Vec<f64> = d
        .topo
        .values
        .iter()
        .map(|&[h, coast, _]| if coast > 0. { f64::from(h) } else { 0. })
        .collect();
    let massif = grid.blur(&ground, MASSIF_SIGMA_METRES.max(3. * step));
    let [valley, wide] = BASIN_SIGMA_METRES.map(|sigma| grid.blur(&ground, sigma.max(1.5 * step)));
    let around: Vec<f64> = valley.iter().zip(&wide).map(|(a, b)| a.max(*b)).collect();
    let smoothed = grid.blur(&ground, SLOPE_SIGMA_METRES.max(step));
    let sy = grid.steps()[1];
    let enclosure = (0..grid.count())
        .map(|i| {
            if d.topo.values[i][1] > 0. {
                crate::spatial::smooth((around[i] - ground[i]) / BASIN_DEPTH_METRES)
            } else {
                0.
            }
        })
        .collect();
    let poleward_rise = (0..grid.count())
        .map(|i| {
            let read = |dy| {
                grid.neighbour(i, 0, dy)
                    .map_or(smoothed[i], |j| smoothed[j])
            };
            (read(1) - read(-1)) / (2. * sy) * d.lat(grid.point(i)).signum()
        })
        .collect();
    Relief {
        ground,
        massif,
        enclosure,
        poleward_rise,
    }
}
/// The warming, positive, or chill, negative, that nearby seas give their air: warm
/// current wakes against upwelling cold water, spread from the sea onto the shore.
fn sea_air(d: &ClimateDomain, ocean: &Ocean) -> Vec<f64> {
    let grid = &d.topo.grid;
    let marine: Vec<_> = (0..grid.count())
        .map(|i| ocean.sample(grid.point(i)))
        .collect();
    let sigma = SEA_AIR_SIGMA_METRES.max(d.step());
    let sea = grid.blur(
        &marine
            .iter()
            .map(|m| f64::from(u8::from(m.is_some())))
            .collect::<Vec<_>>(),
        sigma,
    );
    let heat = grid.blur(
        &marine
            .iter()
            .map(|m| {
                m.map_or(0., |m| {
                    WARM_WAKE_C * m.warm_wake - UPWELLING_C * m.upwelling
                })
            })
            .collect::<Vec<_>>(),
        sigma,
    );
    heat.iter()
        .zip(&sea)
        .map(|(h, s)| if *s > 1e-6 { h / s } else { 0. })
        .collect()
}
fn anchors_valid(anchors: &[ClimateAnchor]) -> bool {
    anchors.iter().all(|a| {
        a.center.iter().all(|c| c.is_finite())
            && a.value.is_finite()
            && a.radius_metres.is_finite()
            && a.radius_metres > 0.
    })
}
/// Temperature runs after wind and currents: sea air reaches inland as the wind carries
/// it, and warm current wakes and upwelling seas warm or chill the air beside them.
#[expect(
    clippy::too_many_arguments,
    reason = "The host pins the wind and ocean revisions, controls, captured parent and sources to one run"
)]
pub fn temperature(
    d: &ClimateDomain,
    wind: &Wind,
    ocean: &Ocean,
    seed: u64,
    c: &ThermalControls,
    parent: Option<&Thermal>,
    sources: &ClimateSources,
) -> Result<Thermal, String> {
    if ![
        c.warmth_c,
        c.latitude_contrast_c,
        c.seasonality,
        c.maritime_reach_metres,
        c.lapse_c_per_km,
    ]
    .iter()
    .all(|v| v.is_finite())
        || c.latitude_contrast_c < 0.
        || c.seasonality < 0.
        || c.maritime_reach_metres <= 0.
        || c.lapse_c_per_km < 0.
        || !anchors_valid(&c.anchors)
    {
        return Err(
            "Temperature needs finite calibration, positive maritime reach and valid thermal zones"
                .into(),
        );
    }
    let maritime = maritime_cost(d, wind);
    let relief = relief(d);
    let sea_air = sea_air(d, ocean);
    // Isotherms meander as planetary waves do, most widely in the middle latitudes.
    let belt = Noise::new(
        Chance::for_seed(seed, "climate.thermal.belts"),
        span(d.world.bounds) * 0.45,
        4,
    );
    let field = Field::from_fn(&d.topo.grid, |i, p| {
        let fade = f64::from(d.topo.values[i][2]);
        let m = sources.values[i];
        let geographic = d.lat(p);
        let band = geographic.abs();
        let swing = 1.5 + 5. * smooth(1. - (band - 50.).abs() / 25.);
        let lat = (geographic + swing * d.world.sample(p, |q| belt.signed(q))).to_radians();
        let inland = 1. - (-maritime[i] / c.maritime_reach_metres).exp();
        // Interiors bake in the subtropics and freeze toward the poles; basins hold the
        // extreme of whichever their latitude gives.
        let continental = c.seasonality
            * (5. * smooth(1. - (band - 24.).abs() / 18.) - 9. * smooth((band - 42.) / 24.));
        let basin = relief.enclosure[i];
        let range = (3. + lat.sin().abs() * (9. + 25. * inland + 10. * basin)) * c.seasonality;
        let ground = relief.ground[i];
        let lapse = c.lapse_c_per_km / 1000.;
        // Effects of ground finer than a parent resolves: a finer map adds their change.
        let local = m.fire_warming_c - 3. * m.aurora.clamp(0., 1.)
            + MASS_HEATING * lapse * relief.massif[i].clamp(0., ground.max(0.))
            + 0.6 * basin * continental
            + (ASPECT_C * relief.poleward_rise[i]).clamp(-2.5, 2.5) * smooth(band / 35.);
        let mean = 28. + c.warmth_c - c.latitude_contrast_c * lat.sin().powi(2) - lapse * ground
            + inland * continental
            + (1. - inland) * sea_air[i]
            + local;
        if let Some(old) = parent.and_then(|v| v.field.at(p).zip(v.sample(p))) {
            let ([_, _, parent_ground, parent_local], temp) = old;
            let detail = -(ground - parent_ground) * lapse + local - parent_local;
            [
                temp.mean_c + fade * detail,
                mix(temp.seasonal_range_c, range, 0.18 * fade),
                ground,
                local,
            ]
        } else {
            [mean, range, ground, local]
        }
    });
    Ok(Thermal {
        field: field.inherit(d, parent.map(|v| &v.field)),
        anchors: c.anchors.clone(),
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WindControls {
    /// Bearing towards which air travels, counterclockwise from east.
    pub bearing_degrees: Option<f64>,
    pub strength: f64,
    pub variability: f64,
    pub monsoon: f64,
    pub bearings: Vec<ClimateAnchor>,
}
impl Default for WindControls {
    fn default() -> Self {
        Self {
            bearing_degrees: None,
            strength: 1.,
            variability: 0.4,
            monsoon: 0.6,
            bearings: vec![],
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct WindSample {
    pub vector: Point,
    pub shelter: f64,
    pub seasonal_reversal: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wind {
    field: Field<4>,
}
impl Wind {
    pub fn sample(&self, p: Point) -> Option<WindSample> {
        let [x, y, shelter, seasonal_reversal] = self.field.at(p)?;
        Some(WindSample {
            vector: [x, y],
            shelter,
            seasonal_reversal,
        })
    }
    /// The air's travel at any point of its ground, for owners that trace along it.
    pub(super) fn vector(&self, p: Point) -> Point {
        let [x, y, _, _] = self.field.clamped(p);
        [x, y]
    }
}
/// Wind runs first in climate. Uneven heating by sunlight, land and height drives it,
/// so it reads that heating directly rather than any later temperature product.
pub fn wind(
    d: &ClimateDomain,
    seed: u64,
    c: &WindControls,
    parent: Option<&Wind>,
) -> Result<Wind, String> {
    if ![c.strength, c.variability, c.monsoon]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.)
        || c.bearing_degrees.is_some_and(|v| !v.is_finite())
        || !anchors_valid(&c.bearings)
    {
        return Err("Invalid wind controls".into());
    }
    let variation = Noise::new(
        Chance::for_seed(seed, "climate.wind.meanders"),
        span(d.world.bounds) * 0.29,
        2,
    );
    let step = d.step();
    let field = Field::from_fn(&d.topo.grid, |_, p| {
        let [h, coast, fade] = d.topo(p);
        let lat = d.lat(p).to_radians();
        let noise = d.world.sample(p, |q| variation.signed(q));
        let grad = |axis: usize| {
            let mut a = p;
            let mut b = p;
            a[axis] -= step;
            b[axis] += step;
            let tgrad = d.heating(b) - d.heating(a);
            let cgrad = (d.topo(b)[1] - d.topo(a)[1]) / (2. * step);
            (tgrad, cgrad.clamp(-1., 1.))
        };
        let (tx, cx) = grad(0);
        let (ty, cy) = grad(1);
        let maritime = (-coast.abs() / 180_000.).exp();
        let monsoon = maritime * (d.heating(p) / 26.).clamp(0., 1.) * c.monsoon;
        let old = parent.and_then(|v| v.sample(p));
        let mut axis = old.map_or_else(
            || {
                unit([
                    -(lat * 6.).cos() + 0.025 * tx + cx * monsoon,
                    -(lat * 3.).sin() * 0.36
                        + 0.025 * ty
                        + cy * monsoon
                        + noise * c.variability * 0.55,
                ])
            },
            |w| unit(w.vector),
        );
        if let Some(a) = c.bearing_degrees {
            let (y, x) = a.to_radians().sin_cos();
            axis = [x, y];
        }
        for a in &c.bearings {
            let (y, x) = a.value.to_radians().sin_cos();
            let f = a.weight(p, d.world.width());
            axis = unit([mix(axis[0], x, f), mix(axis[1], y, f)]);
        }
        let look = |factor: f64| {
            d.topo([
                p[0] + axis[0] * step * factor,
                p[1] + axis[1] * step * factor,
            ])[0]
                .max(0.)
        };
        let barrier = ((look(1.5) - h.max(0.)) / 1200.).clamp(0., 1.);
        let shelter = ((look(-2.) - h.max(0.)) / 1200.).clamp(0., 0.88);
        let left = [-axis[1], axis[0]];
        let side = d.topo([p[0] - left[0] * step, p[1] - left[1] * step])[0]
            - d.topo([p[0] + left[0] * step, p[1] + left[1] * step])[0];
        axis = unit([
            axis[0] + left[0] * barrier * (side / 600.).tanh(),
            axis[1] + left[1] * barrier * (side / 600.).tanh(),
        ]);
        let speed = c.strength
            * (0.68 + 0.32 * (lat * 6.).cos().abs())
            * (1. - shelter)
            * (1. - 0.38 * barrier);
        let local = [
            axis[0] * speed,
            axis[1] * speed,
            shelter,
            monsoon.clamp(0., 1.),
        ];
        old.map_or(local, |w| {
            let base = [w.vector[0], w.vector[1], w.shelter, w.seasonal_reversal];
            std::array::from_fn(|j| mix(base[j], local[j], fade))
        })
    });
    Ok(Wind {
        field: field.inherit(d, parent.map(|v| &v.field)),
    })
}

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
#[expect(
    clippy::too_many_arguments,
    reason = "The host pins thermal, ocean and wind revisions independently for one moisture run"
)]
pub fn moisture(
    d: &ClimateDomain,
    t: &Thermal,
    ocean: &Ocean,
    w: &Wind,
    seed: u64,
    c: &MoistureControls,
    parent: Option<&Moisture>,
    sources: &ClimateSources,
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
    let noise = Noise::new(
        Chance::for_seed(seed, "climate.moisture.trajectory-mixing"),
        span(d.world.bounds) * 0.18,
        2,
    );
    let step = d.step();
    let field = Field::from_fn(&d.topo.grid, |i, p| {
        let [h, coast, fade] = d.topo(p);
        let [vx, vy, _, monsoon] = w.field.clamped(p);
        let storm = ocean.storm(p);
        let axis = unit([vx, vy]);
        let heat = t
            .sample(p)
            .map_or_else(|| t.field.clamped(p)[0], |v| v.mean_c);
        let mut sea_supply = 0.42;
        let mut travelled = 0.;
        let mut climbs = 0.;
        let mut pos = p;
        let mut downstream = h.max(0.);
        let mut windward = 0.;
        // Walk the actual incoming streamline. Every ascent upstream strips
        // supply before it reaches the querying site, even after a later descent.
        for n in 0..48 {
            let direction = unit(w.vector(pos));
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
                let warmth = t
                    .sample(next_chart)
                    .map_or_else(|| t.field.clamped(next_chart)[0], |v| v.mean_c);
                sea_supply = 0.48
                    + 0.91 * ((warmth + 8.) / 37.).clamp(0., 1.)
                    + ocean.sample(next_chart).map_or(0., |s| s.warm_wake * 0.15);
                break;
            }
            downstream = up.max(0.);
            pos = next_chart;
        }
        let fog = (-coast.abs() / 65_000.).exp()
            * (ocean.sample(p).map_or(0., |s| s.upwelling)
                + sources.values[i].pressure_upwelling * 0.2)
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
