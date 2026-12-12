use super::{anchors_valid, grid::Field, unit, ClimateAnchor, ClimateDomain, ClimateForcing};
use crate::{
    chance::{Chance, Noise, Scatter},
    geography::Upstream,
    spatial::{mix, smooth, span, Point},
};
use serde::{Deserialize, Serialize};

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
    /// Pressure of the deep circulation, in units of the planetary belts' swing (about
    /// 5 hPa): below zero in troughs where the air rises, above it under highs where it
    /// sinks. It leaves out the shallow heat lows and cold highs of continents.
    pub deep_pressure: f64,
}
/// A short line traced along the wind from a scattered start, for reading its direction.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Streamline {
    pub points: Vec<Point>,
    /// Mean wind speed along the line, relative to the map's typical wind.
    pub speed: f64,
    /// Length of the arrowhead drawn at its downwind end.
    pub head_metres: f64,
}
/// Each station holds the wind's components and, apart from them, its speed. Blending
/// components alone between stations of opposite wind cancels them, drawing a false calm
/// line wherever the wind turns about; the speed is blended in its own right. Beside them
/// it holds shelter, seasonal reversal and the pressure of the deep circulation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wind {
    pub(crate) field: Field<6>,
    pub streamlines: Vec<Streamline>,
}
impl Wind {
    /// Wind at a point of the ground, or none beyond it.
    pub fn sample(&self, p: Point) -> Option<WindSample> {
        self.field.at(p).map(Self::read)
    }
    /// Wind at a point, read from the nearest edge of the ground beyond it, for owners
    /// that trace along the air's travel.
    pub fn near(&self, p: Point) -> WindSample {
        Self::read(self.field.clamped(p))
    }
    fn read([x, y, speed, shelter, seasonal_reversal, deep_pressure]: [f64; 6]) -> WindSample {
        let dir = unit([x, y]);
        WindSample {
            vector: [dir[0] * speed, dir[1] * speed],
            shelter,
            seasonal_reversal,
            deep_pressure,
        }
    }
}

// Planetary spreads are in degrees of latitude: belts, cells and calms scale with the
// planet, so a small world packs them close. Terrain spreads stay in metres.
/// Spread of the land that sets a continent's own pressure.
const CONTINENT_SIGMA_DEGREES: f64 = 10.;
/// Strength of continental pressure cells against the planetary belts: heat lows over
/// subtropical interiors and oceanic highs beside them, cold highs over boreal interiors
/// and oceanic lows beside those.
const CONTINENTAL_PRESSURE: f64 = 1.;
/// Strength of each ocean's own cell: a high centred in its subtropics, a low toward
/// its subpolar side. A subtropical ocean high stands about 13 hPa above its margins,
/// against about 10 hPa from the equatorial trough to the subtropical ridge, which the
/// belts span as two units.
const OCEAN_CELLS: f64 = 2.5;
/// Spread that rounds an ocean's cell about the water farthest from land.
const OCEAN_CELL_SIGMA_DEGREES: f64 = 4.;
/// Strength of the drawn pressure swells at full variability.
const PRESSURE_SWELLS: f64 = 1.2;
/// Octaves of the drawn pressure swells, broad cells down to regional bends.
const SWELL_OCTAVES: usize = 5;
/// How far the pressure belts and the ocean cells that ride them wander north and south
/// along their length, at full swing of the drawn field: the equatorial trough and the
/// subtropical ridge lie well off their mean latitude in places.
const BELT_WANDER_DEGREES: f64 = 12.;
/// Pressure lowered for each degree a fire vein field warms the ground: the heat drives the
/// air up over the field and draws the wind in, so fire country holds its own low and its
/// own rain.
const FIRE_LOW_PER_C: f64 = 0.5;
/// Pressure raised over fully charged aurora ground: the cold it holds sinks the air above
/// into a dome of dry, still high pressure.
const AURORA_HIGH: f64 = 2.;
/// Spread of a source's low or high, so the wind turns about it as a cell.
const SOURCE_CELL_SIGMA_DEGREES: f64 = 3.;
/// Spread over which wind speed is read, so calm belts are bands of light and variable
/// air a few degrees across rather than lines.
const CALM_SIGMA_DEGREES: f64 = 2.;
/// Latitude by which the earth's turning fully steers the wind along the isobars.
const STEERING_ONSET_DEGREES: f64 = 15.;
/// How far friction turns the wind across the isobars toward low pressure, over sea
/// and over land: the tangent of about 14° and 27°.
const CROSS_ISOBAR: [f64; 2] = [0.25, 0.5];
/// Wind over land relative to wind over open water.
const LAND_DRAG: f64 = 0.8;
/// How strongly rising ground turns the wind to run along it.
const BLOCKING: f64 = 0.85;
/// Slope at which rising ground blocks the wind fully.
const BLOCKING_SLOPE: f64 = 0.012;
/// Spread over which slopes steer the wind.
const TERRAIN_SIGMA_METRES: f64 = 40_000.;
/// Streamline starts lie this many station steps apart.
const STREAMLINE_SPACING_STEPS: f64 = 7.;
/// Steps traced along each streamline, each a tenth of the spacing between starts.
const STREAMLINE_STEPS: usize = 24;

/// How far each sea station lies from land, as a share of the farthest any water in its
/// latitude row lies: one at the heart of the widest ocean, rising toward the heart of
/// every narrower one, rounded so each ocean's cell has a smooth centre.
fn openness(d: &ClimateDomain) -> Vec<f64> {
    let grid = &d.topo.grid;
    let offshore: Vec<f64> = d
        .topo
        .values
        .iter()
        .map(|v| f64::from((-v[1]).max(0.)))
        .collect();
    let row_max: Vec<f64> = (0..grid.rows)
        .map(|r| {
            offshore[r * grid.cols..(r + 1) * grid.cols]
                .iter()
                .fold(0., |a: f64, &b| a.max(b))
        })
        .collect();
    let share: Vec<f64> = (0..grid.count())
        .map(|i| {
            let top = row_max[i / grid.cols];
            if top > 0. {
                offshore[i] / top
            } else {
                0.
            }
        })
        .collect();
    grid.blur(&share, d.degrees(OCEAN_CELL_SIGMA_DEGREES).max(d.step()))
}
/// Pressure at every station, in units of the planetary belts' swing.
struct Pressure {
    /// What the surface wind answers to: the deep circulation and the shallow heat lows
    /// and cold highs of the continents.
    surface: Vec<f64>,
    /// The deep circulation alone, whose highs sink the air aloft and whose lows lift it:
    /// the planetary belts, each ocean's own cell, the cells of magical heat and cold, and
    /// drawn swells. A continent's summer heat low turns the wind at the ground while the
    /// air above it still sinks.
    deep: Vec<f64>,
}
/// The pressure the wind answers to at every station: planetary belts of low and high
/// pressure, continental cells from the spread of land, each ocean's own cell, the lows
/// and highs of magical heat and cold, and drawn swells.
fn pressure(
    d: &ClimateDomain,
    seed: u64,
    c: &WindControls,
    forcing: &[ClimateForcing],
) -> Pressure {
    let grid = &d.topo.grid;
    let charge: Vec<f64> = forcing
        .iter()
        .map(|f| AURORA_HIGH * f.aurora.clamp(0., 1.) - FIRE_LOW_PER_C * f.fire_warming_c)
        .collect();
    let magical = grid.blur(&charge, d.degrees(SOURCE_CELL_SIGMA_DEGREES).max(d.step()));
    let land: Vec<f64> = d
        .topo
        .values
        .iter()
        .map(|v| f64::from(u8::from(v[1] > 0.)))
        .collect();
    let broad = grid.blur(&land, d.degrees(CONTINENT_SIGMA_DEGREES).max(d.step()));
    let open = openness(d);
    let swells = Noise::new(
        Chance::for_seed(seed, "climate.wind.pressure"),
        span(d.world.bounds) * 0.45,
        SWELL_OCTAVES,
    );
    let wander = Noise::new(
        Chance::for_seed(seed, "climate.wind.belts"),
        span(d.world.bounds) * 0.5,
        3,
    );
    let (deep, continental): (Vec<f64>, Vec<f64>) = (0..grid.count())
        .map(|i| {
            let p = grid.point(i);
            let lat = d.lat(p);
            // The belts lie along a wandering latitude, so their calm edges bend and break.
            let lat = lat + BELT_WANDER_DEGREES * d.world.sample(p, |q| wander.signed(q));
            let band = lat.abs();
            // Equatorial low, subtropical highs, subpolar lows and polar highs.
            let belts = -(6. * lat.to_radians()).cos();
            let interior = 2. * (broad[i] - 0.5);
            let continental = CONTINENTAL_PRESSURE
                * interior
                * (smooth((band - 45.) / 20.) - smooth(1. - (band - 28.).abs() / 18.));
            let oceanic = OCEAN_CELLS
                * open[i]
                * (smooth(1. - (band - 30.).abs() / 16.)
                    - 0.6 * smooth(1. - (band - 58.).abs() / 14.));
            let deep = belts
                + oceanic
                + magical[i]
                + c.variability * PRESSURE_SWELLS * d.world.sample(p, |q| swells.signed(q));
            (deep, continental)
        })
        .unzip();
    Pressure {
        surface: deep.iter().zip(&continental).map(|(a, b)| a + b).collect(),
        deep,
    }
}
/// The slope of a station field east and north over the given step lengths, across the
/// seam of a world that wraps.
fn slope_over(d: &ClimateDomain, values: &[f64], step: impl Fn(usize) -> Point) -> Vec<Point> {
    let grid = &d.topo.grid;
    (0..grid.count())
        .map(|i| {
            let read = |dx, dy| grid.neighbour(i, dx, dy).map_or(values[i], |j| values[j]);
            let [sx, sy] = step(i);
            [
                (read(1, 0) - read(-1, 0)) / (2. * sx),
                (read(0, 1) - read(0, -1)) / (2. * sy),
            ]
        })
        .collect()
}
/// The slope of a station field per metre of ground, for terrain.
fn gradient(d: &ClimateDomain, values: &[f64]) -> Vec<Point> {
    let steps = d.topo.grid.steps();
    slope_over(d, values, |_| steps)
}
/// The slope of a station field per degree of arc on the planet, for pressure and the
/// spread of land, so the chart's stretching toward the poles does not steepen them.
fn arc_gradient(d: &ClimateDomain, values: &[f64]) -> Vec<Point> {
    slope_over(d, values, |i| d.step_degrees(i))
}
/// The prevailing wind of the planet at each station, before terrain: steered along the
/// isobars by the earth's turning, clockwise about highs in the north and anticlockwise
/// in the south, and drawn across them toward low pressure by friction, more over land.
fn prevailing(d: &ClimateDomain, pressure: &[f64]) -> Vec<Point> {
    let grid = &d.topo.grid;
    let slope = arc_gradient(d, pressure);
    let typical = slope.iter().map(|g| g[0].hypot(g[1])).sum::<f64>() / slope.len() as f64;
    let typical = typical.max(f64::MIN_POSITIVE);
    let winds: Vec<Point> = (0..grid.count())
        .map(|i| {
            let g = [slope[i][0] / typical, slope[i][1] / typical];
            let lat = d.lat(grid.point(i)).to_radians();
            let steer = (lat.sin() / STEERING_ONSET_DEGREES.to_radians().sin()).clamp(-1., 1.);
            let cross = CROSS_ISOBAR[usize::from(d.topo.values[i][1] > 0.)];
            [-g[1] * steer - cross * g[0], g[0] * steer - cross * g[1]]
        })
        .collect();
    let typical = winds.iter().map(|v| v[0].hypot(v[1])).sum::<f64>() / winds.len() as f64;
    let typical = typical.max(f64::MIN_POSITIVE);
    // Direction is the local flow; speed is read over a broader spread, so the air goes
    // light across a calm belt rather than stopping on a line.
    let speeds: Vec<f64> = winds.iter().map(|v| v[0].hypot(v[1]) / typical).collect();
    let broad = grid.blur(&speeds, d.degrees(CALM_SIGMA_DEGREES).max(d.step()));
    winds
        .into_iter()
        .zip(broad)
        .map(|(v, speed)| {
            let dir = unit(v);
            [dir[0] * speed, dir[1] * speed]
        })
        .collect()
}
/// Where summer lows over warm land reverse the wind for a season: strong land and sea
/// contrast at the continental scale, in the low latitudes.
fn monsoons(d: &ClimateDomain, c: &WindControls) -> Vec<f64> {
    let grid = &d.topo.grid;
    let land: Vec<f64> = d
        .topo
        .values
        .iter()
        .map(|v| f64::from(u8::from(v[1] > 0.)))
        .collect();
    let sigma = d.degrees(CONTINENT_SIGMA_DEGREES * 0.5).max(d.step());
    let contrast = gradient(d, &grid.blur(&land, sigma));
    (0..grid.count())
        .map(|i| {
            let band = d.lat(grid.point(i)).abs();
            let shore = contrast[i][0].hypot(contrast[i][1]) * sigma * 2.5;
            (c.monsoon * smooth(shore) * smooth(1. - (band - 18.).abs() / 16.)).clamp(0., 1.)
        })
        .collect()
}
/// Turn a wind to run along rising ground rather than over it.
fn steer_by_terrain(v: Point, slope: Point) -> Point {
    let steep = slope[0].hypot(slope[1]);
    if steep <= 0. {
        return v;
    }
    let n = [slope[0] / steep, slope[1] / steep];
    let speed = v[0].hypot(v[1]);
    let dir = unit(v);
    let uphill = dir[0] * n[0] + dir[1] * n[1];
    if uphill <= 0. {
        return v;
    }
    let block = BLOCKING * smooth(steep / BLOCKING_SLOPE) * uphill;
    let turned = unit([dir[0] - block * n[0], dir[1] - block * n[1]]);
    [turned[0] * speed, turned[1] * speed]
}
/// Wind runs first in climate. Uneven heating by sunlight, land, height and magical
/// sources drives it, so it reads that heating directly rather than any later
/// temperature product.
pub fn wind(
    d: &ClimateDomain,
    up: &Upstream<'_>,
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
    let grid = &d.topo.grid;
    let step = d.step();
    // A region keeps its parent's pressure and planetary wind.
    let (deep, planetary) = match parent {
        Some(_) => (vec![], vec![]),
        None => {
            let pressure = pressure(d, seed, c, d.forcing(up)?);
            let planetary = prevailing(d, &pressure.surface);
            (pressure.deep, planetary)
        }
    };
    let reversal = monsoons(d, c);
    let heights: Vec<f64> = d
        .topo
        .values
        .iter()
        .map(|v| f64::from(v[0].max(0.)))
        .collect();
    // Scale terrain steering blur continuously with station spacing so regional valleys,
    // passes, and cliff faces steer wind instead of washing out under a 40 km world blur.
    let terrain_sigma = (step * 2.5).min(TERRAIN_SIGMA_METRES).max(step);
    let slopes = gradient(d, &grid.blur(&heights, terrain_sigma));
    let local_avg = grid.blur(&heights, (step * 3.).max(1.));
    let relief_scale = |dist: f64| (1200. * (dist / 80_000.).max(1e-4).powf(0.58)).max(8.);
    let crest_scale = relief_scale(step * 3.);
    let field = Field::from_fn(grid, |i, p| {
        let [h, coast, _fade] = d.topo(p);
        let old = parent.and_then(|v| v.sample(p));
        let mut v = old.map_or_else(|| planetary[i], |w| w.vector);
        if let Some(a) = c.bearing_degrees {
            let (y, x) = a.to_radians().sin_cos();
            let speed = v[0].hypot(v[1]).max(1.);
            v = [x * speed, y * speed];
        }
        for a in &c.bearings {
            let (y, x) = a.value.to_radians().sin_cos();
            let f = a.weight(p, d.world.width());
            let speed = v[0].hypot(v[1]);
            let dir = unit([
                mix(v[0] / speed.max(1e-9), x, f),
                mix(v[1] / speed.max(1e-9), y, f),
            ]);
            v = [dir[0] * speed, dir[1] * speed];
        }
        v = steer_by_terrain(v, slopes[i]);
        let axis = unit(v);
        let perp = [-axis[1], axis[0]];
        let look = |along: f64, across: f64| {
            let q = [
                p[0] + (axis[0] * along + perp[0] * across) * step,
                p[1] + (axis[1] * along + perp[1] * across) * step,
            ];
            (d.topo.grid.chart(q).is_some(), d.topo(q)[0].max(0.))
        };
        let h_dry = h.max(0.);
        // Continuous scale-invariant barrier and leeward shelter across near and mid horizons.
        // If an upwind ray exits a child frame, preserve the parent's shelter rather than
        // assuming flat unsheltered ground outside the border.
        let (_, ahead) = look(1.5, 0.);
        let barrier = ((ahead - h_dry) / relief_scale(1.5 * step)).clamp(0., 1.);
        let mut shelter = 0.0_f64;
        for factor in [1.5_f64, 2.5, 4.5] {
            let (inside, up) = look(-factor, 0.);
            let s = if inside {
                ((up - h_dry) / relief_scale(factor * step)).clamp(0., 0.90)
            } else {
                old.map_or(0., |w| w.shelter)
            };
            shelter = shelter.max(s);
        }
        // Exposed crests/precipices accelerate wind over the brow; saddles/passes funnel air
        // when terrain rises steeply on both flanks perpendicular to the prevailing wind.
        let crest_prom = ((h_dry - local_avg[i]) / crest_scale).clamp(0., 1.);
        let (_, left_h) = look(0., 2.2);
        let (_, right_h) = look(0., -2.2);
        let left_rise = (left_h - h_dry).max(0.);
        let right_rise = (right_h - h_dry).max(0.);
        let pass_funnel = (left_rise.min(right_rise) / relief_scale(2.2 * step)).clamp(0., 1.);
        let exposure_boost = if coast > 0. {
            1. + (0.42 * crest_prom + 0.34 * pass_funnel) * (1. - shelter)
        } else {
            1.
        };
        let drag = if coast > 0. && old.is_none() {
            LAND_DRAG
        } else {
            1.
        };
        let base = if let Some(w) = old {
            // Undo parent's coarse terrain shelter before applying this map's finer-scale
            // shelter, barrier, and crest/pass acceleration so lees are not double-damped.
            v[0].hypot(v[1]) / (1. - w.shelter).max(0.25)
        } else {
            c.strength * (0.35 + 0.65 * v[0].hypot(v[1]).min(1.8))
        };
        let speed = base * drag * (1. - shelter) * (1. - 0.32 * barrier) * exposure_boost;
        [
            axis[0] * speed,
            axis[1] * speed,
            speed,
            shelter,
            reversal[i],
            old.map_or_else(|| deep[i], |w| w.deep_pressure),
        ]
    });
    let field = field.inherit(d, parent.map(|v| &v.field));
    let streamlines = streamlines(d, &field, seed);
    Ok(Wind { field, streamlines })
}
/// Short lines traced downwind from starts scattered evenly over the ground.
fn streamlines(d: &ClimateDomain, field: &Field<6>, seed: u64) -> Vec<Streamline> {
    let grid = &d.topo.grid;
    let b = grid.bounds;
    let spacing = d.step() * STREAMLINE_SPACING_STEPS;
    let count = ((b.2 - b.0) * (b.3 - b.1) / spacing.powi(2)).ceil() as usize;
    let scatter = Scatter::new(
        Chance::for_seed(seed, "climate.wind.streamlines").seed(),
        [1, 2, 3],
    );
    let typical = field.values.iter().map(|v| f64::from(v[2])).sum::<f64>()
        / field.values.len().max(1) as f64;
    let mut lines = vec![];
    for start in scatter.spaced(b, count, spacing, count * 3) {
        let mut points = vec![start];
        let mut total = 0.;
        let mut p = start;
        let mut heading: Option<Point> = None;
        for _ in 0..STREAMLINE_STEPS {
            let [x, y] = Wind::read(field.clamped(p)).vector;
            let speed = x.hypot(y);
            // A line ends where winds meet head on, as at the equatorial convergence.
            if speed <= 1e-6 || heading.is_some_and(|h| h[0] * x + h[1] * y < 0.) {
                break;
            }
            heading = Some([x, y]);
            total += speed;
            let q = [
                p[0] + x / speed * spacing * 0.1,
                p[1] + y / speed * spacing * 0.1,
            ];
            // A line stops at the edge of the ground and at the seam of a wrapping world.
            if grid.chart(q) != Some(q) {
                break;
            }
            points.push(q);
            p = q;
        }
        if points.len() > 2 {
            let steps = (points.len() - 1) as f64;
            lines.push(Streamline {
                speed: total / steps / typical.max(f64::MIN_POSITIVE),
                head_metres: spacing * 0.15,
                points,
            });
        }
    }
    lines
}
