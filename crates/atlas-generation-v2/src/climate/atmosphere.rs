use super::{anchored, grid::Field, unit, ClimateAnchor, ClimateDomain, ClimateSources, Ocean};
use crate::{
    chance::{Chance, Noise},
    spatial::{mix, span, Point},
};
use atlas_map::Id;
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
    // Elevation and source anomaly permit a finer terrain to add its delta once.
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
// Propagate maritime access through low passes. Mountain crossings expend reach
// in proportion to ascent, so neighbouring valleys can have distinct seasonal ranges.
fn maritime_cost(d: &ClimateDomain) -> Vec<f64> {
    let grid = &d.topo.grid;
    let [sx, sy] = grid.steps();
    let mut cost = vec![f64::INFINITY; grid.count()];
    let mut queue = BinaryHeap::new();
    let full_wrap = grid
        .wrap
        .is_some_and(|w| (grid.bounds.2 - grid.bounds.0 - w).abs() < 1.);
    for (i, &[_, coast, _]) in d.topo.values.iter().enumerate() {
        if coast <= 0.
            || i % grid.cols == 0
            || i % grid.cols + 1 == grid.cols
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
        let x = i % grid.cols;
        let y = i / grid.cols;
        let neighbours = [
            (
                if x > 0 {
                    Some(i - 1)
                } else {
                    full_wrap.then(|| i + grid.cols - 2)
                },
                sx,
            ),
            (
                if x + 1 < grid.cols {
                    Some(i + 1)
                } else {
                    full_wrap.then(|| i + 2 - grid.cols)
                },
                sx,
            ),
            (y.checked_sub(1).map(|_| i - grid.cols), sy),
            ((y + 1 < grid.rows).then_some(i + grid.cols), sy),
        ];
        for (j, step) in neighbours {
            let Some(j) = j else {
                continue;
            };
            let ascent =
                f64::from((d.topo.values[j][0].max(0.) - d.topo.values[i][0].max(0.)).max(0.));
            let next = distance + step + ascent * 110.;
            if next < cost[j] {
                cost[j] = next;
                queue.push(Reverse((next.to_bits(), j)));
            }
        }
    }
    cost
}
fn anchors_valid(anchors: &[ClimateAnchor]) -> bool {
    anchors.iter().all(|a| {
        a.center.iter().all(|c| c.is_finite())
            && a.value.is_finite()
            && a.radius_metres.is_finite()
            && a.radius_metres > 0.
    })
}
pub fn temperature(
    d: &ClimateDomain,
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
    let maritime = maritime_cost(d);
    let belt = Noise::new(
        Chance::for_seed(seed, "climate.thermal.belts"),
        span(d.world.bounds) * 0.55,
        2,
    );
    let step = d.step();
    let field = Field::from_fn(&d.topo.grid, |i, p| {
        let [h, coast, fade] = d.topo(p);
        let m = sources.values[i];
        let anomaly = m.fire_warming_c - 3. * m.aurora.clamp(0., 1.);
        let lat = (d.lat(p) + 4. * d.world.sample(p, |q| belt.signed(q))).to_radians();
        let inland = 1. - (-maritime[i] / c.maritime_reach_metres).exp();
        let range = (3. + lat.sin().abs() * (9. + 25. * inland)) * c.seasonality;
        let rim = [[step, 0.], [-step, 0.], [0., step], [0., -step]]
            .map(|v| d.topo([p[0] + v[0], p[1] + v[1]])[0])
            .into_iter()
            .fold(f64::INFINITY, f64::min);
        let pool = if coast > 0. {
            ((rim - h) / 450.).clamp(0., 1.) * 4.
        } else {
            0.
        };
        let dry_height = h.max(0.);
        let mean = 28. + c.warmth_c
            - c.latitude_contrast_c * lat.sin().powi(2)
            - c.lapse_c_per_km * dry_height / 1000.
            + anomaly
            - pool;
        if let Some(old) = parent.and_then(|v| v.field.at(p).zip(v.sample(p))) {
            let ([_, _, parent_h, parent_anomaly], temp) = old;
            let detail = -(dry_height - parent_h) * c.lapse_c_per_km / 1000. + anomaly
                - parent_anomaly
                - pool;
            [
                temp.mean_c + fade * detail,
                mix(temp.seasonal_range_c, range, 0.18 * fade),
                dry_height,
                anomaly,
            ]
        } else {
            [mean, range, dry_height, anomaly]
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
    pub storm_frequency: f64,
    pub bearings: Vec<ClimateAnchor>,
}
impl Default for WindControls {
    fn default() -> Self {
        Self {
            bearing_degrees: None,
            strength: 1.,
            variability: 0.4,
            monsoon: 0.6,
            storm_frequency: 1.,
            bearings: vec![],
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct WindSample {
    pub vector: Point,
    pub shelter: f64,
    pub seasonal_reversal: f64,
    pub storm: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StormTrack {
    pub id: Id,
    pub source: Id,
    pub points: Vec<Point>,
    pub width_metres: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wind {
    field: Field<5>,
    pub storms: Vec<StormTrack>,
}
impl Wind {
    pub fn sample(&self, p: Point) -> Option<WindSample> {
        let [x, y, shelter, seasonal_reversal, storm] = self.field.at(p)?;
        Some(WindSample {
            vector: [x, y],
            shelter,
            seasonal_reversal,
            storm,
        })
    }
}
#[expect(
    clippy::too_many_arguments,
    reason = "The host pins these independently revisioned inputs to one wind run"
)]
pub fn wind(
    d: &ClimateDomain,
    t: &Thermal,
    ocean: &Ocean,
    seed: u64,
    c: &WindControls,
    parent: Option<&Wind>,
    sources: &ClimateSources,
) -> Result<Wind, String> {
    if ![c.strength, c.variability, c.monsoon, c.storm_frequency]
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
    let mut field = Field::from_fn(&d.topo.grid, |_, p| {
        let [h, coast, fade] = d.topo(p);
        let lat = d.lat(p).to_radians();
        let noise = d.world.sample(p, |q| variation.signed(q));
        let grad = |axis: usize| {
            let mut a = p;
            let mut b = p;
            a[axis] -= step;
            b[axis] += step;
            let temperature = |p| {
                t.sample(p)
                    .map_or_else(|| t.field.clamped(p)[0], |v| v.mean_c)
            };
            let tgrad = temperature(b) - temperature(a);
            let cgrad = (d.topo(b)[1] - d.topo(a)[1]) / (2. * step);
            (tgrad, cgrad.clamp(-1., 1.))
        };
        let (tx, cx) = grad(0);
        let (ty, cy) = grad(1);
        let maritime = (-coast.abs() / 180_000.).exp();
        let warm = t
            .sample(p)
            .map_or_else(|| t.field.clamped(p)[0], |v| v.mean_c);
        let sea = ocean.sample(p).map_or(0., |v| v.warm_wake);
        let monsoon = maritime * (warm / 26.).clamp(0., 1.) * c.monsoon;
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
            sea * c.storm_frequency,
        ];
        old.map_or(local, |w| {
            let base = [
                w.vector[0],
                w.vector[1],
                w.shelter,
                w.seasonal_reversal,
                w.storm,
            ];
            std::array::from_fn(|j| mix(base[j], local[j], fade))
        })
    });
    let storms = if let Some(old) = parent {
        old.storms.clone()
    } else {
        let mut tracks = vec![];
        for route in &ocean.routes {
            let Some(source) = route.pressure_source else {
                continue;
            };
            let Some(&start) = route.points.last() else {
                continue;
            };
            if Chance::for_seed(seed, "climate.pressure.storms")
                .about(&source.to_bytes())
                .unit(start)
                > c.storm_frequency
            {
                continue;
            }
            let mut points = vec![start];
            let mut p = start;
            for _ in 0..18 {
                let Some([x, y, _, _, _]) = field.at(p) else {
                    break;
                };
                let v = unit([x, y]);
                if v == [0., 0.] {
                    break;
                }
                p = [p[0] + v[0] * step, p[1] + v[1] * step];
                if field.grid.chart(p).is_none() {
                    break;
                }
                points.push(p);
            }
            if points.len() > 1 {
                tracks.push(StormTrack {
                    id: Id::v5(route.id, b"pressure storm"),
                    source,
                    points,
                    width_metres: step * 2.,
                });
            }
        }
        tracks
    };
    let segments = storms
        .iter()
        .flat_map(|s| s.points.windows(2).map(move |p| (s.id, p[0], p[1])));
    let traces = crate::spatial::LineIndex::new(segments);
    for (i, v) in field.values.iter_mut().enumerate() {
        let p = d.topo.grid.point(i);
        let storm = traces
            .nearest(p)
            .map_or(0., |(_, distance)| (-distance / (step * 2.)).exp());
        v[4] = v[4].max(
            (storm + sources.values[i].pressure_storm * c.storm_frequency).clamp(0., 1.) as f32,
        );
    }
    Ok(Wind {
        field: field.inherit(d, parent.map(|v| &v.field)),
        storms,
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
        let [vx, vy, _, monsoon, storm] = w.field.clamped(p);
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
            let [x, y, _, _, _] = w.field.clamped(pos);
            let direction = unit([x, y]);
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
