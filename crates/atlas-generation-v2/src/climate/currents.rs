use super::{
    grid::Field, unit, ClimateAnchor, ClimateDomain, ClimateForcing, ClimateSources, Wind,
};
use crate::{
    chance::Chance,
    spatial::{mix, smooth, span, trace_paths, xy, Point},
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
/// Typical speed of the prevailing wind at unit wind strength. Gyres the wind drives
/// harder than this run stronger.
const WIND_DRIVE: f64 = 0.84;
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
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ocean {
    pub routes: Vec<CurrentRoute>,
    pub storms: Vec<StormTrack>,
    field: Field<7>,
    water: Option<Geometry>,
}
impl Ocean {
    /// Interpolated climate support. Exact coastal sites can query the accepted
    /// water polygon with sample_in, including narrow channels below station spacing.
    pub fn sample(&self, p: Point) -> Option<Marine> {
        let [x, y, exposure, upwelling, warm_wake, _, coast] = self.field.at(p)?;
        (coast <= 0.).then_some(Marine {
            vector: [x, y],
            exposure,
            upwelling,
            warm_wake,
        })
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
        let [x, y, exposure, upwelling, warm_wake, _, _] = self.field.clamped(q);
        Ok(Some(Marine {
            vector: [x, y],
            exposure,
            upwelling,
            warm_wake,
        }))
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
fn gyres(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    wind: &Wind,
    seed: u64,
    c: &CurrentControls,
    water: &Geometry,
) -> Result<Vec<CurrentRoute>, String> {
    let mut routes = vec![];
    let basis = Id::from_name("V2 climate marine basin");
    for (b, rings) in crate::continents::polygons(water)?.iter().enumerate() {
        let basin_shape = Geometry::Polygon {
            coordinates: rings.clone(),
        };
        let basin = Id::v5(basis, &(b as u64).to_be_bytes());
        let bounds = k.bounds(&basin_shape)?;
        let center = xy(k.interior_position(&basin_shape)?);
        let edge = k.boundary(&basin_shape)?.ok_or("Empty marine basin")?;
        let clearance = k.distance(
            &edge,
            &Geometry::Point {
                coordinates: Position::XY(center),
            },
        )?;
        let reach = (k.area(&basin_shape)?.sqrt() * 0.18).min(span(bounds) * 0.29);
        let axis = (reach.min(clearance * 0.82)).max(reach * 0.08);
        let draw = Chance::for_seed(seed, "climate.gyre.clearance").about(&basin.to_bytes());
        let mut surface_loops = vec![];
        for (depth, inset) in [0.52, 1.12].iter().enumerate() {
            let offset = axis * inset * draw.between([depth as f64, 0.], [0.75, 1.18]);
            let Some(interior) = k.buffer(&basin_shape, -offset)? else {
                continue;
            };
            for (i, poly) in crate::continents::polygons(&interior)?.iter().enumerate() {
                for (r, ring) in poly.iter().enumerate() {
                    let points: Vec<_> = ring.iter().copied().map(xy).collect();
                    let length = k.length(&line(&points))?;
                    if length < d.step() * 1.5 {
                        continue;
                    }
                    let coarse =
                        k.resample_trace(&line(&points), d.step() * 0.15, Some(d.step() * 1.4))?;
                    let Some(trace) = k.clip_trace(&coarse, &basin_shape)? else {
                        continue;
                    };
                    for (j, path) in trace_paths(&trace).into_iter().enumerate() {
                        let mut points: Vec<_> = path.into_iter().map(xy).collect();
                        // Signed planar area selects clockwise northern gyres. Deep
                        // return and island-boundary routes oppose the surface gyre.
                        let ccw = points
                            .windows(2)
                            .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
                            .sum::<f64>()
                            > 0.;
                        if ccw
                            != ((d.lat(center) < 0.) ^ c.reverse_rotation ^ (r > 0) ^ (depth > 0))
                        {
                            points.reverse();
                        }
                        // A gyre that spans warm and cold water, and that the wind drives
                        // hard, carries more.
                        let heat = points
                            .iter()
                            .map(|&p| d.heating(p))
                            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                                (a.min(v), b.max(v))
                            });
                        let contrast = (heat.1 - heat.0).clamp(0., 45.) / 45.;
                        let drive = points
                            .iter()
                            .map(|&p| {
                                let [x, y] = wind.vector(p);
                                x.hypot(y)
                            })
                            .sum::<f64>()
                            / points.len().max(1) as f64
                            / WIND_DRIVE;
                        let id = Id::v5(basin, format!("gyre {depth}/{i}/{r}/{j}").as_bytes());
                        if depth == 0 && r == 0 {
                            surface_loops.push(routes.len());
                        }
                        routes.push(CurrentRoute {
                            id,
                            basin,
                            points,
                            width_metres: (offset * 0.7).max(d.step() * 0.48),
                            strength: c.vigor
                                * drive
                                * (0.45 + contrast * 0.4)
                                * if depth == 0 { 1. } else { 0.65 },
                            deep: depth > 0,
                            pressure_source: None,
                        });
                    }
                }
            }
        }
        routes.extend(exchanges(k, d, &basin_shape, &routes, &surface_loops)?);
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
    sources: &ClimateSources,
) -> Result<Vec<CurrentRoute>, String> {
    // hpc-exempt: one entry per identified Pressure source, not per ocean sample.
    let mut peaks: BTreeMap<Id, (Point, ClimateForcing)> = BTreeMap::new();
    for i in 0..d.topo.grid.count() {
        if d.topo.values[i][1] > 0. {
            continue;
        }
        let p = d.topo.grid.point(i);
        let m = sources.values[i];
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

fn world_currents(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    wind: &Wind,
    seed: u64,
    c: &CurrentControls,
    water: &Geometry,
) -> Result<Vec<CurrentRoute>, String> {
    let Some(width) = d.world.width() else {
        return gyres(k, d, wind, seed, c, water);
    };
    // An ocean that crosses longitude can circulate across the chart edge. Build
    // the basin inset across that join, then publish its ordered pieces in-frame.
    let extended = k
        .union_all(&[
            atlas_map::regions::translate(water, -width),
            water.clone(),
            atlas_map::regions::translate(water, width),
        ])?
        .ok_or("Missing periodic water body")?;
    let mut routes = vec![];
    for r in gyres(k, d, wind, seed, c, &extended)? {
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
            let v = unit(wind.vector(p));
            if v == [0., 0.] {
                break;
            }
            p = [p[0] + v[0] * step, p[1] + v[1] * step];
            if d.topo.grid.chart(p).is_none() {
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
}
/// Currents run after wind, which drives the gyres and carries the storms that pressure
/// currents raise. Temperature, which reads them, runs later.
#[expect(
    clippy::too_many_arguments,
    reason = "The host pins the terrain, wind and early sources to one circulation run"
)]
pub fn ocean_circulation(
    k: &dyn SpatialKernel,
    d: &ClimateDomain,
    wind: &Wind,
    seed: u64,
    c: &CurrentControls,
    parent: Option<&Ocean>,
    sources: &ClimateSources,
) -> Result<Ocean, String> {
    if d.local {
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
    let mut routes = vec![];
    if let Some(water) = &d.water {
        routes = if let Some(old) = parent {
            regional(k, d, old, water)?
        } else {
            let mut basins = world_currents(k, d, wind, seed, c, water)?;
            basins.extend(pressure_routes(k, d, water, sources)?);
            basins
        };
        for pin in &c.pinned_routes {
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
    } else if !c.pinned_routes.is_empty() {
        return Err("Pinned current has no marine support".into());
    }
    let mut edges = vec![];
    for (r, route) in routes.iter().enumerate() {
        if route.deep {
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
        let [h, coast, fade] = d.topo(p);
        let m = sources.values[i];
        let nearest = index.nearest_neighbor_iter_with_distance_2(p).next();
        let (velocity, strength) = nearest.map_or(([0., 0.], 0.), |(s, d2)| {
            let route = &routes[s.data];
            let dir = unit([
                s.geom().to[0] - s.geom().from[0],
                s.geom().to[1] - s.geom().from[1],
            ]);
            let narrow = 1. + 0.45 * (-coast.abs() / route.width_metres).exp();
            let speed = route.strength * narrow * (-d2.sqrt() / route.width_metres).exp();
            ([dir[0] * speed, dir[1] * speed], speed)
        });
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
        let shelf = (-h.abs() / 580.).exp();
        let exposure = super::anchored(
            (strength * 0.7 + open * 0.55 + m.pressure_upwelling * 0.35) * c.coastal_exposure,
            &c.exposure_zones,
            p,
            d.world.width(),
        )
        .clamp(0., 1.);
        let upwell = (shelf * open * (0.25 + strength) + m.pressure_upwelling * 0.65).clamp(0., 1.);
        let wake = (0.5 * (1. - open) * strength + m.pressure_wake * 0.8).clamp(0., 1.);
        let track = traces
            .nearest(p)
            .map_or(0., |(_, distance)| (-distance / (d.step() * 2.)).exp());
        let storm = (track + m.pressure_storm * c.storm_frequency)
            .clamp(0., 1.)
            .max(if coast <= 0. {
                wake * c.storm_frequency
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
            coast,
        ];
        parent.and_then(|v| v.field.at(p)).map_or(local, |old| {
            let mut data = std::array::from_fn(|i| mix(old[i], local[i], fade));
            data[6] = coast;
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
