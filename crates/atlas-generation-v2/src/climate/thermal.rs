use super::{
    anchored, anchors_valid, grid::Field, unit, ClimateAnchor, ClimateDomain, Ocean, Wind,
};
use crate::{
    chance::{Chance, Noise},
    geography::Upstream,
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
    pub(crate) field: Field<4>,
    pub(crate) anchors: Vec<ClimateAnchor>,
}
impl Thermal {
    /// The ground the temperature field describes.
    pub fn extent(&self) -> atlas_map::Bounds {
        self.field.grid.bounds
    }
    /// Temperature at a point of the ground, or none beyond it.
    pub fn sample(&self, p: Point) -> Option<Temperature> {
        self.field.at(p).map(|v| self.read(v, p))
    }
    /// Temperature at a point, read from the nearest edge of the ground beyond it.
    pub fn near(&self, p: Point) -> Temperature {
        self.read(self.field.clamped(p), p)
    }
    fn read(&self, [mean, range, _, _]: [f64; 4], p: Point) -> Temperature {
        Temperature {
            mean_c: anchored(mean, &self.anchors, p, self.field.grid.wrap),
            seasonal_range_c: range,
        }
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
/// Air over open water sits about this far below the water's own temperature.
const SEA_AIR_OFFSET_C: f64 = 1.;

// Propagate maritime access through low passes and downwind. Mountain crossings expend
// reach in proportion to ascent, so neighbouring valleys can have distinct seasonal ranges;
// sea air carries far inland downwind of a coast and barely past the shore upwind of one.
fn maritime_cost(d: &ClimateDomain, wind: &Wind) -> Vec<f64> {
    let grid = &d.topo.grid;
    let [sx, sy] = grid.steps();
    let mut cost = vec![f64::INFINITY; grid.count()];
    let mut queue = BinaryHeap::new();
    let winds: Vec<Point> = (0..grid.count())
        .map(|i| unit(wind.near(grid.point(i)).vector))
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
    /// Local concave hollow / canyon / sinkhole enclosure at regional and local scales,
    /// where still air pools cold and damp.
    local_hollow: Vec<f64>,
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
    // Scale slope aspect blur with station resolution so regional and city sun-traps /
    // shaded walls register sharply instead of washing out under a 25 km world blur.
    let slope_sigma = (step * 1.5).min(SLOPE_SIGMA_METRES).max(step);
    let smoothed = grid.blur(&ground, slope_sigma);
    let local_weight = smooth((25_000. - step) / 20_000.);
    let hollow_around = grid.blur(&ground, (step * 3.5).max(1.));
    let hollow_depth = (1200. * (step * 3.5 / 80_000.).max(1e-4).powf(0.58)).max(8.);
    let sy = grid.steps()[1];
    let enclosure = (0..grid.count())
        .map(|i| {
            if d.topo.values[i][1] > 0. {
                smooth((around[i] - ground[i]) / BASIN_DEPTH_METRES)
            } else {
                0.
            }
        })
        .collect();
    let local_hollow = (0..grid.count())
        .map(|i| {
            if d.topo.values[i][1] > 0. && local_weight > 0. {
                local_weight * smooth((hollow_around[i] - ground[i]) / hollow_depth)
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
        local_hollow,
        poleward_rise,
    }
}
/// Sea-level air at a latitude under the default calibration, before the sea, the
/// interior or the ground move it; air over water departs from this as the water does.
fn default_air(lat_degrees: f64) -> f64 {
    sea_level_air(lat_degrees, &ThermalControls::default())
}
/// Mean sea-level air at a latitude in degrees under `c`, before the sea, the interior
/// or the ground move it.
pub(crate) fn sea_level_air(lat_degrees: f64, c: &ThermalControls) -> f64 {
    28. + c.warmth_c - c.latitude_contrast_c * lat_degrees.to_radians().sin().powi(2)
}
/// How far the air the sea gives each station departs from the default air of its
/// latitude. Over water the air takes the water's own temperature, carried there by the
/// currents. Land takes the departure of the sea upwind, traced back along the wind; where
/// no sea lies within reach upwind it takes that of the sea nearest about it.
fn marine_air(d: &ClimateDomain, ocean: &Ocean, wind: &Wind, reach: f64) -> Vec<f64> {
    let grid = &d.topo.grid;
    let over_sea = |p: Point| {
        ocean
            .sample(p)
            .map(|m| m.temperature_c - SEA_AIR_OFFSET_C - default_air(d.lat(p)))
    };
    let sea: Vec<Option<f64>> = (0..grid.count()).map(|i| over_sea(grid.point(i))).collect();
    let weight: Vec<f64> = sea
        .iter()
        .map(|s| f64::from(u8::from(s.is_some())))
        .collect();
    let sum: Vec<f64> = sea.iter().map(|s| s.unwrap_or(0.)).collect();
    let sigma = (reach * 0.5).max(d.step());
    let (weight, sum) = (grid.blur(&weight, sigma), grid.blur(&sum, sigma));
    let step = d.step();
    let steps = (3. * reach / step).ceil() as usize;
    (0..grid.count())
        .map(|i| {
            if let Some(s) = sea[i] {
                return s;
            }
            let mut p = grid.point(i);
            for _ in 0..steps {
                let dir = unit(wind.near(p).vector);
                if dir == [0., 0.] {
                    break;
                }
                p = [p[0] - dir[0] * step, p[1] - dir[1] * step];
                match grid.chart(p) {
                    Some(q) => p = q,
                    None => break,
                }
                if let Some(s) = over_sea(p) {
                    return s;
                }
            }
            if weight[i] > 1e-6 {
                sum[i] / weight[i]
            } else {
                0.
            }
        })
        .collect()
}
/// Temperature runs after wind and currents. Air over the sea takes the water's own
/// temperature, which the currents carried there; the wind carries that sea air inland,
/// far downwind of a coast and barely past it upwind. Controls shift the air from there.
pub fn temperature(
    d: &ClimateDomain,
    up: &Upstream<'_>,
    seed: u64,
    c: &ThermalControls,
    parent: Option<&Thermal>,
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
    let forcing = d.forcing(up)?;
    let wind = up.get::<Wind>()?;
    let maritime = maritime_cost(d, wind);
    let relief = relief(d);
    let marine = marine_air(d, up.get::<Ocean>()?, wind, c.maritime_reach_metres);
    let local_weight = smooth((25_000. - d.step()) / 20_000.);
    // Isotherms meander as planetary waves do, most widely in the middle latitudes.
    let belt = Noise::new(
        Chance::for_seed(seed, "climate.thermal.belts"),
        span(d.world.bounds) * 0.45,
        4,
    );
    let field = Field::from_fn(&d.topo.grid, |i, p| {
        let m = forcing[i];
        let geographic = d.lat(p);
        let band = geographic.abs();
        let swing = 1.5 + 5. * smooth(1. - (band - 50.).abs() / 25.);
        let lat = (geographic + swing * d.world.sample(p, |q| belt.signed(q))).to_radians();
        let inland = 1. - (-maritime[i] / c.maritime_reach_metres).exp();
        // Interiors bake in the subtropics and freeze toward the poles; basins hold the
        // extreme of whichever their latitude gives. Coasts take the sea's air, so a
        // subtropical interior's +8 over the default air stands some 5–6 °C above its coast.
        let continental = c.seasonality
            * (8. * smooth(1. - (band - 24.).abs() / 18.) - 9. * smooth((band - 42.) / 24.));
        let basin = relief.enclosure[i];
        let hollow = relief.local_hollow[i];
        let shelter = wind.near(p).shelter;
        let range = (3. + lat.sin().abs() * (9. + 25. * inland + 10. * basin)) * c.seasonality;
        let ground = relief.ground[i];
        let lapse = c.lapse_c_per_km / 1000.;
        // Enduring topographic microclimates: sun-trap equator-facing sheltered slopes vs.
        // shaded walls, cold-air pooling in enclosed local hollows/canyons, and dry foehn
        // warming on sheltered leeward slopes. Continental massif heating and wide-basin
        // extremes stay in the macro world base so regional/city zooms never recompute a
        // 150 km blur inside a 10 km window.
        let aspect_boost = (ASPECT_C * relief.poleward_rise[i]).clamp(-2.2, 2.2)
            * smooth(band / 30.)
            * (0.65 + 0.55 * shelter);
        let hollow_chill = -3.4 * hollow * (0.45 + 0.55 * shelter);
        let foehn = if d.topo.values[i][1] > 0. {
            1.2 * shelter * (1. - hollow) * local_weight
        } else {
            0.
        };
        let macro_relief = MASS_HEATING * lapse * relief.massif[i].clamp(0., ground.max(0.))
            + 0.6 * basin * continental;
        // Effects of ground finer than a parent resolves: a finer map adds their change.
        let local =
            m.fire_warming_c - 3. * m.aurora.clamp(0., 1.) + aspect_boost + hollow_chill + foehn;
        let mean = sea_level_air(lat.to_degrees(), c) - lapse * ground
            + inland * continental
            + (1. - inland) * marine[i]
            + macro_relief
            + local;
        if let Some(old) = parent.and_then(|v| v.field.at(p).zip(v.sample(p))) {
            let ([_, _, parent_ground, parent_local], temp) = old;
            let detail = -(ground - parent_ground) * lapse + local - parent_local;
            [
                temp.mean_c + detail,
                mix(temp.seasonal_range_c, range, 0.55),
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
