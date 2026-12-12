use super::{
    grid::Field, sea_equilibrium, unit, ClimateAnchor, ClimateDomain, ClimateForcing, Wind,
};
use crate::{
    chance::{Chance, Scatter},
    geography::Upstream,
    spatial::{mix, smooth, trace_paths, xy, Point},
};
use atlas_map::{
    spatial::{Predicate, SpatialKernel},
    Geometry, Id, Position,
};
use rstar::{
    primitives::{GeomWithData, Line},
    RTree,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CurrentControls {
    pub vigor: f64,
    pub reverse_rotation: bool,
    pub coastal_exposure: f64,
    pub storm_frequency: f64,
    pub pinned_routes: Vec<CurrentRoute>,
    pub exposure_zones: Vec<ClimateAnchor>,
}
impl Default for CurrentControls {
    fn default() -> Self {
        Self {
            vigor: 1.,
            reverse_rotation: false,
            coastal_exposure: 1.,
            storm_frequency: 1.,
            pinned_routes: vec![],
            exposure_zones: vec![],
        }
    }
}
/// Width, in degrees of latitude, of the swift current a gyre returns along its western
/// shore: friction against the earth's turning sets how narrow it runs.
const BOUNDARY_DEGREES: f64 = 3.;
/// Over-relaxation and sweeps of the circulation solve.
const RELAXATION: f64 = 1.8;
const SWEEPS: usize = 1200;
/// Share of the wind's push that drags surface water directly, turned 45° by the earth's
/// rotation, against the gyre flow at unit strength.
const WIND_DRIFT: f64 = 0.2;
/// Reach offshore, in degrees of latitude, of water that upwells where the wind drives the
/// surface away from a coast.
const UPWELLING_DEGREES: f64 = 2.;
/// Half-width, in degrees of latitude, of the band where the trades part surface water
/// either side of the equator and cold water rises.
const EQUATORIAL_DEGREES: f64 = 4.;
/// How far, in degrees of arc, water at unit current speed carries the warmth or chill of
/// where it came from before settling to the latitude it has reached.
const HEAT_REACH_DEGREES: f64 = 25.;
/// Chill of water upwelling from below, at full strength.
const UPWELLING_CHILL_C: f64 = 7.;
/// Warmth a magical pressure wake gives the water, at full strength.
const PRESSURE_WARMTH_C: f64 = 6.;
/// Spread, in degrees of latitude, over which eddies mix the water's heat sideways.
const EDDY_MIXING_DEGREES: f64 = 2.;
/// Current streamline starts lie this many station steps apart.
const CURRENT_SPACING_STEPS: f64 = 6.;
/// Steps traced along each current streamline, each a tenth of the spacing between starts.
const CURRENT_STEPS: usize = 30;
/// A storm born where a pressure current ends, carried on along the wind.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StormTrack {
    pub id: Id,
    pub source: Id,
    pub points: Vec<Point>,
    pub width_metres: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CurrentRoute {
    pub id: Id,
    pub basin: Id,
    pub points: Vec<Point>,
    pub width_metres: f64,
    pub strength: f64,
    pub deep: bool,
    pub pressure_source: Option<Id>,
}
#[derive(Clone, Copy, Debug)]
pub struct Marine {
    pub vector: Point,
    pub exposure: f64,
    pub upwelling: f64,
    pub warm_wake: f64,
    /// Mean surface temperature of the water, °C.
    pub temperature_c: f64,
}
/// Each station holds the current, exposure, upwelling, warm wake, pressure storminess, the water's
/// surface temperature and the signed coast distance that says whether it is sea.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ocean {
    pub routes: Vec<CurrentRoute>,
    pub storms: Vec<StormTrack>,
    pub(crate) field: Field<8>,
    pub(crate) water: Option<Geometry>,
}
impl Ocean {
    fn read([x, y, exposure, upwelling, warm_wake, _, temperature_c, _]: [f64; 8]) -> Marine {
        Marine {
            vector: [x, y],
            exposure,
            upwelling,
            warm_wake,
            temperature_c,
        }
    }
    /// Approximate grid spacing of the ocean circulation field in metres.
    pub fn spacing_m(&self) -> f64 {
        let b = self.field.grid.bounds;
        let dx = (b.2 - b.0) / self.field.grid.cols.saturating_sub(1).max(1) as f64;
        let dy = (b.3 - b.1) / self.field.grid.rows.saturating_sub(1).max(1) as f64;
        dx.max(dy).max(1.)
    }
    /// Interpolated climate support. Exact coastal sites can query the accepted
    /// water polygon with sample_in, including narrow channels below station spacing.
    pub fn sample(&self, p: Point) -> Option<Marine> {
        let values = self.field.at(p)?;
        (values[7] <= 0.).then(|| Self::read(values))
    }
    pub fn sample_in(&self, k: &dyn SpatialKernel, p: Point) -> Result<Option<Marine>, String> {
        let Some(q) = self.field.grid.chart(p) else {
            return Ok(None);
        };
        let Some(water) = &self.water else {
            return Ok(None);
        };
        if !k.relation(
            water,
            &Geometry::Point {
                coordinates: Position::XY(q),
            },
            Predicate::Covers,
        )? {
            return Ok(None);
        }
        Ok(Some(Self::read(self.field.clamped(q))))
    }
    /// Storminess at any point of the ground, over sea and the land storms cross, from
    /// nought to one.
    pub fn storm(&self, p: Point) -> f64 {
        self.field.clamped(p)[5]
    }
}
fn line(points: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: points.iter().copied().map(Position::XY).collect(),
    }
}
fn clipped(
    k: &dyn SpatialKernel,
    water: &Geometry,
    points: &[Point],
) -> Result<Vec<Vec<Point>>, String> {
    let Some(g) = k.clip_trace(&line(points), water)? else {
        return Ok(vec![]);
    };
    Ok(trace_paths(&g)
        .into_iter()
        .map(|p| p.into_iter().map(xy).collect())
        .collect())
}
/// Passages narrower than this many station steps are too narrow for the circulation
/// solve to carry flow through; they exchange water as straits instead.
const STRAIT_STEPS: f64 = 3.;

/// Straits between the open interiors of one sea. Shrinking each sea by half a strait's
/// width parts it wherever a passage too narrow for the circulation solve joins two
/// broader waters; each such passage carries a two-layer exchange.
fn straits(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    c: &CurrentControls,
    water: &Geometry,
) -> Result<Vec<CurrentRoute>, String> {
    let mut routes = vec![];
    let basis = Id::from_name("V2 climate marine basin");
    let offset = d.step() * STRAIT_STEPS * 0.5;
    for (b, rings) in crate::continents::polygons(water)?.iter().enumerate() {
        let basin_shape = Geometry::Polygon {
            coordinates: rings.clone(),
        };
        let basin = Id::v5(basis, &(b as u64).to_be_bytes());
        let Some(interior) = k.buffer(&basin_shape, -offset)? else {
            continue;
        };
        let mut loops = vec![];
        for (i, poly) in crate::continents::polygons(&interior)?.iter().enumerate() {
            let points: Vec<_> = poly[0].iter().copied().map(xy).collect();
            loops.push(CurrentRoute {
                id: Id::v5(basin, format!("interior {i}").as_bytes()),
                basin,
                points,
                width_metres: (offset * 0.7).max(d.step() * 0.48),
                strength: c.vigor * 0.6,
                deep: false,
                pressure_source: None,
            });
        }
        let all: Vec<usize> = (0..loops.len()).collect();
        routes.extend(exchanges(k, d, &basin_shape, &loops, &all)?);
    }
    Ok(routes)
}
/// The wind's push at each station. It is read over land too, so its twist runs smooth
/// across a coast rather than leaping where the push would stop.
fn stress(d: &ClimateDomain, wind: &Wind) -> Vec<Point> {
    let grid = &d.topo.grid;
    (0..grid.count())
        .map(|i| wind.near(grid.point(i)).vector)
        .collect()
}
/// The streamfunction of the wind-driven circulation: the wind's push twisting across the
/// water drives gyres, the earth's turning, stronger toward the equator in its effect on
/// the flow, drives their returns into swift narrow currents along western shores, and
/// friction holds them there. Land and the edges of a map that does not wrap hold none.
fn streamfunction(d: &ClimateDomain, tau: &[Point], c: &CurrentControls) -> Vec<f64> {
    let grid = &d.topo.grid;
    let sea: Vec<bool> = d.topo.values.iter().map(|v| v[1] <= 0.).collect();
    let arc: Vec<Point> = (0..grid.count()).map(|i| d.step_degrees(i)).collect();
    // Beyond the edge of the ground the wind reads as at the station itself, so the frame
    // twists the water no more than the open sea does.
    let read = |values: &[Point], i: usize, dx, dy, axis: usize| {
        grid.neighbour(i, dx, dy)
            .map_or(values[i][axis], |j| values[j][axis])
    };
    let curl: Vec<f64> = (0..grid.count())
        .map(|i| {
            let [ax, ay] = arc[i];
            (read(tau, i, 1, 0, 1) - read(tau, i, -1, 0, 1)) / (2. * ax)
                - (read(tau, i, 0, 1, 0) - read(tau, i, 0, -1, 0)) / (2. * ay)
        })
        .collect();
    // Over arc: friction r times the Laplacian, plus β times the eastward slope, balances
    // the curl; r over β is the western boundary current's width in degrees. Friction never
    // falls below what keeps the solve stable on a coarse grid.
    let turn = if c.reverse_rotation { -1. } else { 1. };
    let mut psi = vec![0.; grid.count()];
    let terms: Vec<[f64; 4]> = (0..grid.count())
        .map(|i| {
            let [ax, ay] = arc[i];
            let beta = turn * d.lat(grid.point(i)).to_radians().cos();
            let r = BOUNDARY_DEGREES.max(0.55 * beta.abs() * ax);
            let (east, west) = (
                r / (ax * ax) + beta / (2. * ax),
                r / (ax * ax) - beta / (2. * ax),
            );
            let north = r / (ay * ay);
            [east, west, north, 2. * r / (ax * ax) + 2. * north]
        })
        .collect();
    for _ in 0..SWEEPS {
        for i in 0..grid.count() {
            if !sea[i] {
                continue;
            }
            let at = |dx, dy| grid.neighbour(i, dx, dy).map_or(0., |j| psi[j]);
            let [east, west, north, centre] = terms[i];
            let next = (east * at(1, 0) + west * at(-1, 0) + north * (at(0, 1) + at(0, -1))
                - curl[i])
                / centre;
            psi[i] += RELAXATION * (next - psi[i]);
        }
    }
    psi
}
/// Surface current at each station, relative to the map's typical current: the gyre flow
/// along the streamfunction plus the wind's direct drag, turned to the right of the wind
/// in the north and to the left in the south.
fn surface_flow(d: &ClimateDomain, wind: &Wind, c: &CurrentControls) -> Vec<Point> {
    let grid = &d.topo.grid;
    let tau = stress(d, wind);
    let psi = streamfunction(d, &tau, c);
    let at = |i: usize, dx, dy| grid.neighbour(i, dx, dy).map_or(psi[i], |j| psi[j]);
    let gyre: Vec<Point> = (0..grid.count())
        .map(|i| {
            let [ax, ay] = d.step_degrees(i);
            [
                -(at(i, 0, 1) - at(i, 0, -1)) / (2. * ay),
                (at(i, 1, 0) - at(i, -1, 0)) / (2. * ax),
            ]
        })
        .collect();
    let sea: Vec<usize> = (0..grid.count())
        .filter(|&i| d.topo.values[i][1] <= 0.)
        .collect();
    let typical = sea
        .iter()
        .map(|&i| gyre[i][0].hypot(gyre[i][1]))
        .sum::<f64>()
        / sea.len().max(1) as f64;
    let typical = typical.max(f64::MIN_POSITIVE);
    (0..grid.count())
        .map(|i| {
            if d.topo.values[i][1] > 0. {
                return [0., 0.];
            }
            let turn = -d.lat(grid.point(i)).signum() * std::f64::consts::FRAC_PI_4;
            let (s, co) = turn.sin_cos();
            let [tx, ty] = tau[i];
            let drift = [tx * co - ty * s, tx * s + ty * co];
            [
                c.vigor * (gyre[i][0] / typical + WIND_DRIFT * drift[0]),
                c.vigor * (gyre[i][1] / typical + WIND_DRIFT * drift[1]),
            ]
        })
        .collect()
}
/// Where cold water rises: along coasts the wind drives surface water away from, its
/// transport turned to the right of the wind in the north and the left in the south, and
/// either side of the equator where the trades part the surface water.
fn upwelling(d: &ClimateDomain, wind: &Wind) -> Vec<f64> {
    let grid = &d.topo.grid;
    let [sx, sy] = grid.steps();
    let reach = d.degrees(UPWELLING_DEGREES).max(d.step());
    (0..grid.count())
        .map(|i| {
            let coast = f64::from(d.topo.values[i][1]);
            if coast > 0. {
                return 0.;
            }
            let p = grid.point(i);
            let lat = d.lat(p);
            let read = |dx, dy| {
                grid.neighbour(i, dx, dy)
                    .map_or(coast, |j| f64::from(d.topo.values[j][1]))
            };
            let offshore = unit([
                -(read(1, 0) - read(-1, 0)) / (2. * sx),
                -(read(0, 1) - read(0, -1)) / (2. * sy),
            ]);
            let [tx, ty] = wind.near(p).vector;
            let side = -lat.signum();
            let transport = [-ty * side, tx * side];
            let away = transport[0] * offshore[0] + transport[1] * offshore[1];
            // Offshore the coast distance is negative, so this decays out to sea.
            let coastal = smooth(away / 0.6) * (coast / reach).exp();
            let equatorial = smooth(1. - lat.abs() / EQUATORIAL_DEGREES) * smooth(-tx / 0.6);
            (coastal + 0.7 * equatorial).clamp(0., 1.)
        })
        .collect()
}
/// The temperature of the water at each sea station before upwelling: the equilibrium of
/// the latitudes it has come through, weighted toward the most recent, so it keeps the
/// warmth or chill of where it came from for a reach that grows with its speed. Water
/// whose path upstream runs off the ground or onto a shore keeps the temperature it had
/// there. Eddies then mix the heat sideways among neighbouring water.
fn carried_temperature(d: &ClimateDomain, flow: &[Point]) -> Vec<f64> {
    let grid = &d.topo.grid;
    let sea: Vec<f64> = d
        .topo
        .values
        .iter()
        .map(|v| f64::from(u8::from(v[1] <= 0.)))
        .collect();
    let along: Vec<f64> = advected_temperature(d, flow)
        .iter()
        .zip(&sea)
        .map(|(t, s)| t * s)
        .collect();
    let sigma = d.degrees(EDDY_MIXING_DEGREES).max(d.step());
    let (heat, water) = (grid.blur(&along, sigma), grid.blur(&sea, sigma));
    (0..grid.count())
        .map(|i| {
            if water[i] > 1e-6 {
                heat[i] / water[i]
            } else {
                sea_equilibrium(d.lat(grid.point(i)))
            }
        })
        .collect()
}
fn advected_temperature(d: &ClimateDomain, flow: &[Point]) -> Vec<f64> {
    let grid = &d.topo.grid;
    let field = Field::from_fn(grid, |i, _| flow[i]);
    let ds = d.step() * 0.5;
    (0..grid.count())
        .map(|i| {
            let p = grid.point(i);
            let here = sea_equilibrium(d.lat(p));
            let [x, y] = flow[i];
            let reach = d.degrees(HEAT_REACH_DEGREES * x.hypot(y).min(2.));
            if d.topo.values[i][1] > 0. || reach < ds {
                return here;
            }
            let (mut sum, mut weight, mut travelled) = (0., 0., 0.);
            let mut pos = p;
            let mut last = here;
            while travelled < 3. * reach {
                last = sea_equilibrium(d.lat(pos));
                let w = (-travelled / reach).exp() * ds;
                sum += w * last;
                weight += w;
                let [u, v] = field.clamped(pos);
                let speed = u.hypot(v);
                if speed <= 1e-6 {
                    break;
                }
                let back = [pos[0] - u / speed * ds, pos[1] - v / speed * ds];
                match grid.chart(back) {
                    Some(q) if d.topo(q)[1] <= 0. => pos = q,
                    _ => break,
                }
                travelled += ds;
            }
            // The rest of the path's weight lies beyond where the trace ended.
            let tail = (-travelled / reach).exp() * reach;
            (sum + tail * last) / (weight + tail)
        })
        .collect()
}
/// Current streamlines traced downstream from starts scattered over the water.
fn streamline_routes(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    flow: &[Point],
    seed: u64,
    water: &Geometry,
) -> Result<Vec<CurrentRoute>, String> {
    let grid = &d.topo.grid;
    let b = grid.bounds;
    let spacing = d.step() * CURRENT_SPACING_STEPS;
    let count = ((b.2 - b.0) * (b.3 - b.1) / spacing.powi(2)).ceil() as usize;
    let scatter = Scatter::new(
        Chance::for_seed(seed, "climate.current.streamlines").seed(),
        [1, 2, 3],
    );
    let field = Field::from_fn(grid, |i, _| flow[i]);
    let basin = circulation_basin();
    let mut routes = vec![];
    for (n, start) in scatter
        .spaced(b, count, spacing, count * 3)
        .into_iter()
        .enumerate()
    {
        if d.topo(start)[1] > 0. {
            continue;
        }
        let mut points = vec![start];
        let mut total = 0.;
        let mut p = start;
        let mut heading: Option<Point> = None;
        for _ in 0..CURRENT_STEPS {
            let [x, y] = field.clamped(p);
            let speed = x.hypot(y);
            if speed <= 1e-6 || heading.is_some_and(|h| h[0] * x + h[1] * y < 0.) {
                break;
            }
            heading = Some([x, y]);
            let q = [
                p[0] + x / speed * spacing * 0.1,
                p[1] + y / speed * spacing * 0.1,
            ];
            if grid.chart(q) != Some(q) || d.topo(q)[1] > 0. {
                break;
            }
            total += speed;
            points.push(q);
            p = q;
        }
        if points.len() < 4 {
            continue;
        }
        let strength = total / (points.len() - 1) as f64;
        for (part, piece) in clipped(k, water, &points)?.into_iter().enumerate() {
            if piece.len() < 2 {
                continue;
            }
            routes.push(CurrentRoute {
                id: Id::v5(basin, format!("current {n}/{part}").as_bytes()),
                basin,
                points: piece,
                // Swift currents run narrow, slow drifts broad.
                width_metres: d.step() * (0.5 + 0.8 / (0.5 + strength)),
                strength,
                deep: false,
                pressure_source: None,
            });
        }
    }
    Ok(routes)
}

/// When an inset separates the circulating interiors of one sea, test the
/// gap between their loops. Broad land barriers keep the basins disconnected.
fn exchanges(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    water: &Geometry,
    routes: &[CurrentRoute],
    loops: &[usize],
) -> Result<Vec<CurrentRoute>, String> {
    if loops.len() < 2 {
        return Ok(vec![]);
    }
    let shapes: Vec<_> = loops.iter().map(|&i| line(&routes[i].points)).collect();
    let index = k.index(&shapes)?;
    let marine = k.prepare_area(water)?;
    let mut exchanges = vec![];
    for (i, g) in shapes.iter().enumerate() {
        let a = &routes[loops[i]];
        let room = a.width_metres * 9.;
        let b = k.bounds(g)?;
        for j in index.query(atlas_map::Bounds(
            b.0 - room,
            b.1 - room,
            b.2 + room,
            b.3 + room,
        ))? {
            if j <= i {
                continue;
            }
            let other = &routes[loops[j]];
            let [start, end] = k.nearest_points(g, &shapes[j])?.map(xy);
            let dx = end[0] - start[0];
            let dy = end[1] - start[1];
            let gap = dx.hypot(dy);
            if gap <= 0. || gap > room {
                continue;
            }
            let mid = [(start[0] + end[0]) * 0.5, (start[1] + end[1]) * 0.5];
            let side = unit([-dy, dx]);
            let mut best = None;
            for deflect in [0., 0.12, -0.12, 0.3, -0.3, 0.6, -0.6] {
                let p = [
                    mid[0] + side[0] * gap * deflect,
                    mid[1] + side[1] * gap * deflect,
                ];
                let path = [start, p, end];
                if marine.covers(&line(&path))? {
                    let [h, shore, _] = d.topo(p);
                    let score = -h.max(-3500.) - shore.max(-room) * 0.005 - deflect.abs() * 200.;
                    if best.is_none_or(|(value, _)| score > value) {
                        best = Some((score, path));
                    }
                }
            }
            if let Some((_, points)) = best {
                // A strait carries both a swift surface exchange and a deeper return.
                let id = Id::v5(a.id, &other.id.to_bytes());
                let main = CurrentRoute {
                    id,
                    basin: a.basin,
                    points: points.to_vec(),
                    width_metres: a.width_metres.min(gap * 0.28),
                    strength: (a.strength + other.strength) * 0.86,
                    deep: false,
                    pressure_source: None,
                };
                let mut returning = main.clone();
                returning.id = Id::v5(id, b"deep exchange");
                returning.deep = true;
                returning.points.reverse();
                returning.strength *= 0.58;
                exchanges.extend([main, returning]);
            }
        }
    }
    Ok(exchanges)
}
fn regional(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    parent: &Ocean,
    water: &Geometry,
) -> Result<Vec<CurrentRoute>, String> {
    let mut result = vec![];
    for route in &parent.routes {
        // Work in the child's metre chart even when the selection straddles the seam.
        let width = d.world.width();
        let mid = (d.topo.grid.bounds.0 + d.topo.grid.bounds.2) * 0.5;
        let shift = width.map_or(0., |w| ((mid - route.points[0][0]) / w).round() * w);
        let near: Vec<_> = route.points.iter().map(|p| [p[0] + shift, p[1]]).collect();
        let images: Vec<_> = width.map_or_else(|| vec![0.], |w| vec![0., -w, w]);
        let mut part = 0;
        for offset in images {
            let shifted: Vec<_> = near.iter().map(|p| [p[0] + offset, p[1]]).collect();
            for points in clipped(k, water, &shifted)? {
                let mut finer = vec![points[0]];
                for pair in points.windows(2) {
                    let [a, b] = [pair[0], pair[1]];
                    let m = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                    let dir = unit([b[0] - a[0], b[1] - a[1]]);
                    let lateral = route.width_metres.min(d.step()) * 0.3 * d.topo(m)[2];
                    let options = [
                        m,
                        [m[0] - dir[1] * lateral, m[1] + dir[0] * lateral],
                        [m[0] + dir[1] * lateral, m[1] - dir[0] * lateral],
                    ];
                    let deepest = options
                        .into_iter()
                        .min_by(|&p, &q| d.topo(p)[0].total_cmp(&d.topo(q)[0]))
                        .unwrap_or(m);
                    let through = [a, deepest, b];
                    if k.relation(water, &line(&through), Predicate::Covers)?
                        && deepest != a
                        && deepest != b
                    {
                        finer.push(deepest);
                    }
                    finer.push(b);
                }
                let id = if part == 0 {
                    route.id
                } else {
                    Id::v5(route.id, format!("coastal part {part}").as_bytes())
                };
                result.push(CurrentRoute {
                    id,
                    points: finer,
                    ..route.clone()
                });
                part += 1;
            }
        }
    }
    Ok(result)
}

fn pressure_routes(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    water: &Geometry,
    sources: &[ClimateForcing],
) -> Result<Vec<CurrentRoute>, String> {
    // hpc-exempt: one entry per identified Pressure source, not per ocean sample.
    let mut peaks: BTreeMap<Id, (Point, ClimateForcing)> = BTreeMap::new();
    for i in 0..d.topo.grid.count() {
        if d.topo.values[i][1] > 0. {
            continue;
        }
        let p = d.topo.grid.point(i);
        let m = sources[i];
        if let Some(source) = m.pressure_source.filter(|_| {
            m.pressure_wake.max(m.pressure_upwelling) > 0.03
                && unit(m.pressure_direction) != [0., 0.]
        }) {
            let peak = peaks.entry(source).or_insert((p, m));
            if m.pressure_wake.max(m.pressure_upwelling)
                > peak.1.pressure_wake.max(peak.1.pressure_upwelling)
            {
                *peak = (p, m);
            }
        }
    }
    let mut result = vec![];
    for (source, (center, m)) in peaks {
        let step = d.step();
        let dir = unit(m.pressure_direction);
        let points: Vec<_> = (-3..=12)
            .map(|i| {
                [
                    center[0] + i as f64 * step * dir[0],
                    center[1] + i as f64 * step * dir[1],
                ]
            })
            .collect();
        for (i, points) in clipped(k, water, &points)?.into_iter().enumerate() {
            result.push(CurrentRoute {
                id: Id::v5(source, format!("marine pressure {i}").as_bytes()),
                basin: source,
                points,
                width_metres: step * 1.4,
                strength: m.pressure_wake.max(m.pressure_upwelling),
                pressure_source: Some(source),
                deep: false,
            });
        }
    }
    Ok(result)
}

/// Strait exchanges of the world's seas. A sea that crosses the chart edge is joined
/// across it, then its exchanges are published in-frame.
fn world_straits(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    c: &CurrentControls,
    water: &Geometry,
) -> Result<Vec<CurrentRoute>, String> {
    let Some(width) = d.world.width() else {
        return straits(k, d, c, water);
    };
    let extended = k
        .union_all(&[
            atlas_map::regions::translate(water, -width),
            water.clone(),
            atlas_map::regions::translate(water, width),
        ])?
        .ok_or("Missing periodic water body")?;
    let mut routes = vec![];
    for r in straits(k, d, c, &extended)? {
        for (i, points) in clipped(k, water, &r.points)?.into_iter().enumerate() {
            let id = if i == 0 {
                r.id
            } else {
                Id::v5(r.id, format!("wrapped current {i}").as_bytes())
            };
            routes.push(CurrentRoute {
                id,
                points,
                ..r.clone()
            });
        }
    }
    Ok(routes)
}

/// Authored routes replace any of the same identity, once each is shown to run through
/// connected water.
fn adopt_pins(
    k: &dyn SpatialKernel,
    water: &Geometry,
    pins: &[CurrentRoute],
    routes: &mut Vec<CurrentRoute>,
) -> Result<(), String> {
    for pin in pins {
        if pin.points.len() < 2
            || pin.points.iter().flatten().any(|x| !x.is_finite())
            || !pin.width_metres.is_finite()
            || pin.width_metres <= 0.
            || !pin.strength.is_finite()
            || pin.strength < 0.
            || !k.relation(water, &line(&pin.points), Predicate::Covers)?
        {
            return Err(format!(
                "Pinned current {} needs a connected marine corridor",
                pin.id
            ));
        }
        routes.retain(|r| r.id != pin.id);
        routes.push(pin.clone());
    }
    Ok(())
}
/// The basin that streamlines of the solved circulation are published under.
fn circulation_basin() -> Id {
    Id::from_name("V2 climate ocean circulation")
}
/// Storms born where pressure currents end, each carried along the wind.
fn storm_tracks(
    d: &ClimateDomain,
    wind: &Wind,
    routes: &[CurrentRoute],
    seed: u64,
    c: &CurrentControls,
) -> Vec<StormTrack> {
    let step = d.step();
    let mut tracks = vec![];
    for route in routes {
        let (Some(source), Some(&start)) = (route.pressure_source, route.points.last()) else {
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
            let raw = wind.near(p).vector;
            let speed = raw[0].hypot(raw[1]);
            if speed < 0.08 {
                break;
            }
            let v = [raw[0] / speed, raw[1] / speed];
            let ds = step * speed.clamp(0.35, 1.0);
            let next = [p[0] + v[0] * ds, p[1] + v[1] * ds];
            if !crate::spatial::contains(d.topo.grid.bounds, next) {
                break;
            }
            if d.topo.at(next).is_some_and(|[elev, _, _]| elev > 1_800.) {
                break;
            }
            p = next;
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
}
/// Currents run after wind, which drives the gyres and carries the storms that pressure
/// currents raise. Temperature, which reads them, runs later.
pub fn ocean_circulation(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    up: &Upstream<'_>,
    seed: u64,
    c: &CurrentControls,
    parent: Option<&Ocean>,
) -> Result<Ocean, String> {
    let wind = up.get::<Wind>()?;
    let sources = d.forcing(up)?;
    if d.local && d.water.is_none() {
        return parent
            .cloned()
            .ok_or_else(|| "Local marine climate requires the parent ocean circulation".into());
    }
    if ![c.vigor, c.coastal_exposure, c.storm_frequency]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.)
        || c.exposure_zones.iter().any(|z| {
            !z.radius_metres.is_finite() || z.radius_metres <= 0. || !(0.0..=1.).contains(&z.value)
        })
    {
        return Err("Invalid current strength, exposure or shelter zone".into());
    }
    // A region takes its parent's circulation; a world solves its own.
    let flow = match parent {
        Some(old) => (0..d.topo.grid.count())
            .map(|i| old.field.clamped(d.topo.grid.point(i)))
            .map(|v| [v[0], v[1]])
            .collect(),
        None => surface_flow(d, wind, c),
    };
    let rising = upwelling(d, wind);
    // A region takes its parent's sea temperature, which already holds its upwelling.
    let carried = match parent {
        Some(old) => (0..d.topo.grid.count())
            .map(|i| old.field.clamped(d.topo.grid.point(i))[6])
            .collect(),
        None => carried_temperature(d, &flow),
    };
    let mut routes = vec![];
    if let Some(water) = &d.water {
        routes = if let Some(old) = parent {
            if d.local {
                regional(k, d, old, water)?
            } else {
                let mut found = regional(k, d, old, water)?;
                // Discover newly resolved regional strait exchanges through island passages.
                let min_sep = d.step() * 2.5;
                for strait in straits(k, d, c, water)? {
                    let mid = strait.points[strait.points.len() / 2];
                    let near_existing = found.iter().any(|r| {
                        r.points
                            .iter()
                            .any(|q| (q[0] - mid[0]).hypot(q[1] - mid[1]) < min_sep)
                    });
                    if !near_existing {
                        found.push(strait);
                    }
                }
                found
            }
        } else {
            let mut found = streamline_routes(k, d, &flow, seed, water)?;
            found.extend(world_straits(k, d, c, water)?);
            found.extend(pressure_routes(k, d, water, sources)?);
            found
        };
        adopt_pins(k, water, &c.pinned_routes, &mut routes)?;
    } else if !c.pinned_routes.is_empty() {
        return Err("Pinned current has no marine support".into());
    }
    // Routes the solved flow does not already hold, pressure currents, strait exchanges
    // and pinned routes, add their own flow about them.
    let mut edges = vec![];
    for (r, route) in routes.iter().enumerate() {
        if route.deep || (route.basin == circulation_basin() && parent.is_none()) {
            continue;
        }
        for w in route.points.windows(2) {
            if w[0] == w[1] {
                continue;
            }
            edges.push(GeomWithData::new(Line::new(w[0], w[1]), r));
        }
    }
    let index = RTree::bulk_load(edges);
    let storms = match parent {
        Some(old) => old.storms.clone(),
        None => storm_tracks(d, wind, &routes, seed, c),
    };
    let traces = crate::spatial::LineIndex::new(
        storms
            .iter()
            .flat_map(|s| s.points.windows(2).map(move |p| (s.id, p[0], p[1]))),
    );
    let field = Field::from_fn(&d.topo.grid, |i, p| {
        let [_, coast, fade] = d.topo(p);
        let m = sources[i];
        let nearest = index.nearest_neighbor_iter_with_distance_2(p).next();
        let added = nearest.map_or([0., 0.], |(s, d2)| {
            let route = &routes[s.data];
            let dir = unit([
                s.geom().to[0] - s.geom().from[0],
                s.geom().to[1] - s.geom().from[1],
            ]);
            let speed = route.strength * (-d2.sqrt() / route.width_metres).exp();
            [dir[0] * speed, dir[1] * speed]
        });
        let velocity = if coast > 0. {
            [0., 0.]
        } else {
            [flow[i][0] + added[0], flow[i][1] + added[1]]
        };
        let strength = velocity[0].hypot(velocity[1]).min(1.5);
        let dir = unit(velocity);
        let reach = d.step() * 3.;
        let open = if dir == [0., 0.] {
            0.
        } else {
            (1..=4)
                .map(|i| {
                    let s = i as f64 * reach / 4.;
                    smooth(-d.topo([p[0] - dir[0] * s, p[1] - dir[1] * s])[1] / reach * 4.)
                })
                .sum::<f64>()
                * 0.25
        };
        let exposure = super::anchored(
            (strength * 0.5 + open * 0.55 + m.pressure_upwelling * 0.35) * c.coastal_exposure,
            &c.exposure_zones,
            p,
            d.world.width(),
        )
        .clamp(0., 1.);
        // Water carried poleward brings the warmth of lower latitudes with it, and its warm
        // layer runs deep: water driven off such a shore rises from that warm layer, not
        // from the cold water a slow equatorward current holds near the surface.
        let poleward = velocity[1] * d.lat(p).signum();
        let warm_layer = smooth(poleward / 0.9);
        let upwell =
            (rising[i] * (1. - 0.85 * warm_layer) + m.pressure_upwelling * 0.65).clamp(0., 1.);
        let wake = (warm_layer + m.pressure_wake * 0.8).clamp(0., 1.);
        let temperature = if parent.is_some() {
            carried[i]
        } else {
            (carried[i] - UPWELLING_CHILL_C * upwell + PRESSURE_WARMTH_C * m.pressure_wake)
                .max(sea_equilibrium(90.))
        };
        let track = traces
            .nearest(p)
            .map_or(0., |(_, distance)| (-distance / (d.step() * 2.)).exp());
        // Storms ride pressure tracks and the wakes pressure drives through the sea. The
        // warmth of an ordinary current reaches the rain through the water's temperature.
        let storm = (track + m.pressure_storm * c.storm_frequency)
            .clamp(0., 1.)
            .max(if coast <= 0. {
                m.pressure_wake * 0.8 * c.storm_frequency
            } else {
                0.
            });
        let local = [
            velocity[0],
            velocity[1],
            exposure,
            upwell,
            wake,
            storm,
            temperature,
            coast,
        ];
        parent.and_then(|v| v.field.at(p)).map_or(local, |old| {
            let mut data = std::array::from_fn(|i| mix(old[i], local[i], fade));
            data[7] = coast;
            data
        })
    });
    Ok(Ocean {
        routes,
        storms,
        field: field.inherit(d, parent.map(|v| &v.field)),
        water: d.water.clone(),
    })
}
