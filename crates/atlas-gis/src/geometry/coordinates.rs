//! Coordinate conversion avoids the GEOS 3.11 GeoJSON reader's XY-only format.
use atlas_map::{Geometry, Polygon, Position};
use geos::{CoordSeq, CoordType, GResult, Geom, Geometry as Native, GeometryTypes};

/// A value rounded to the grid with GEOS's arithmetic: a grid finer than one unit rounds by
/// its whole-number scale, so a value already on the grid stays exactly as it is.
pub(super) fn on_grid(value: f64, grid: f64) -> f64 {
    let round = |v: f64| (v + 0.5).floor();
    if grid > 1. {
        return round(value / grid) * grid;
    }
    let scale = 1. / grid;
    let whole = scale.round();
    let scale = if (scale - whole).abs() < 1e-6 {
        whole
    } else {
        scale
    };
    round(value * scale) / scale
}

/// Pure-Rust snapped bounding box `[min_x, min_y, max_x, max_y]`, avoiding GEOS conversion
/// and topology validation for bounds queries and disjoint-box early exits.
pub(super) fn bounds(value: &Geometry, grid: f64) -> Result<Option<[f64; 4]>, String> {
    let mut extent = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut any = false;
    fn visit(
        value: &Geometry,
        grid: f64,
        extent: &mut [f64; 4],
        any: &mut bool,
    ) -> Result<(), String> {
        let mut push = |p: &Position| -> Result<(), String> {
            let [x, y, z] = p.coordinates();
            if ![x, y, z].iter().all(|v| v.is_finite()) {
                return Err("Coordinates must be finite".into());
            }
            let gx = on_grid(x, grid);
            let gy = on_grid(y, grid);
            extent[0] = extent[0].min(gx);
            extent[1] = extent[1].min(gy);
            extent[2] = extent[2].max(gx);
            extent[3] = extent[3].max(gy);
            *any = true;
            Ok(())
        };
        match value {
            Geometry::Point { coordinates } => push(coordinates)?,
            Geometry::MultiPoint { coordinates } | Geometry::LineString { coordinates } => {
                for p in coordinates {
                    push(p)?;
                }
            }
            Geometry::MultiLineString { coordinates } | Geometry::Polygon { coordinates } => {
                for ring in coordinates {
                    for p in ring {
                        push(p)?;
                    }
                }
            }
            Geometry::MultiPolygon { coordinates } => {
                for poly in coordinates {
                    for ring in poly {
                        for p in ring {
                            push(p)?;
                        }
                    }
                }
            }
            Geometry::GeometryCollection { geometries } => {
                for g in geometries {
                    visit(g, grid, extent, any)?;
                }
            }
        }
        Ok(())
    }
    visit(value, grid, &mut extent, &mut any)?;
    Ok(any.then_some(extent))
}

/// Snapped bounding box of a single polygon's exterior and interior rings.
pub(super) fn polygon_bounds(rings: &Polygon, grid: f64) -> Result<Option<[f64; 4]>, String> {
    let mut extent = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut any = false;
    for ring in rings {
        for p in ring {
            let [x, y, z] = p.coordinates();
            if ![x, y, z].iter().all(|v| v.is_finite()) {
                return Err("Coordinates must be finite".into());
            }
            let gx = on_grid(x, grid);
            let gy = on_grid(y, grid);
            extent[0] = extent[0].min(gx);
            extent[1] = extent[1].min(gy);
            extent[2] = extent[2].max(gx);
            extent[3] = extent[3].max(gy);
            any = true;
        }
    }
    Ok(any.then_some(extent))
}

/// Pure-Rust shoelace area and Euclidean perimeter of a polygon (exterior minus holes).
pub(super) fn polygon_metrics(rings: &Polygon) -> (f64, f64) {
    let ring_area_perim = |ring: &[Position]| -> (f64, f64) {
        if ring.len() < 2 {
            return (0., 0.);
        }
        let mut twice_area = 0.;
        let mut perim = 0.;
        for w in ring.windows(2) {
            let [x0, y0, _] = w[0].coordinates();
            let [x1, y1, _] = w[1].coordinates();
            twice_area += x0 * y1 - x1 * y0;
            perim += (x1 - x0).hypot(y1 - y0);
        }
        ((twice_area * 0.5).abs(), perim)
    };
    let Some((exterior, holes)) = rings.split_first() else {
        return (0., 0.);
    };
    let (mut area, mut perim) = ring_area_perim(exterior);
    for hole in holes {
        let (ha, hp) = ring_area_perim(hole);
        area = (area - ha).max(0.);
        perim += hp;
    }
    (area, perim)
}

/// Whether every horizontal coordinate in `value` already lies on `grid`.
pub(super) fn is_on_grid(value: &Geometry, grid: f64) -> bool {
    let check = |p: &Position| {
        let [x, y, _] = p.coordinates();
        on_grid(x, grid) == x && on_grid(y, grid) == y
    };
    match value {
        Geometry::Point { coordinates } => check(coordinates),
        Geometry::MultiPoint { coordinates } | Geometry::LineString { coordinates } => {
            coordinates.iter().all(check)
        }
        Geometry::MultiLineString { coordinates } | Geometry::Polygon { coordinates } => {
            coordinates.iter().all(|r| r.iter().all(check))
        }
        Geometry::MultiPolygon { coordinates } => coordinates
            .iter()
            .all(|poly| poly.iter().all(|r| r.iter().all(check))),
        Geometry::GeometryCollection { geometries } => {
            geometries.iter().all(|g| is_on_grid(g, grid))
        }
    }
}
/// Horizontal coordinates are rounded to the grid when one is given, as GEOS rounds them.
fn sequence(points: &[Position], grid: Option<f64>) -> GResult<CoordSeq> {
    let xyz = points.iter().any(|p| matches!(p, Position::XYZ(_)));
    let kind = if xyz { CoordType::XYZ } else { CoordType::XY };
    let round = |v: f64| grid.map_or(v, |g| on_grid(v, g));
    let mut result = CoordSeq::new(points.len() as u32, kind)?;
    for (i, point) in points.iter().enumerate() {
        let [x, y, z] = point.coordinates();
        if ![x, y, z].iter().all(|v| v.is_finite()) {
            return Err(geos::Error::GenericError(
                "Coordinates must be finite".into(),
            ));
        }
        result.set_x(i, round(x))?;
        result.set_y(i, round(y))?;
        if xyz {
            result.set_z(i, z)?;
        }
    }
    Ok(result)
}
fn polygon(rings: &Polygon, grid: Option<f64>) -> GResult<Native> {
    let Some((exterior, interiors)) = rings.split_first() else {
        return Native::create_empty_polygon();
    };
    let ring = |points: &Vec<Position>| Native::create_linear_ring(sequence(points, grid)?);
    Native::create_polygon(
        ring(exterior)?,
        interiors.iter().map(ring).collect::<GResult<_>>()?,
    )
}
pub(super) fn read(value: &Geometry) -> GResult<Native> {
    read_on(value, None)
}
/// The geometry with each coordinate rounded to the grid; it may be invalid or collapsed.
pub(super) fn read_on_grid(value: &Geometry, grid: f64) -> GResult<Native> {
    read_on(value, Some(grid))
}
fn read_on(value: &Geometry, grid: Option<f64>) -> GResult<Native> {
    let line = |points: &[Position]| Native::create_line_string(sequence(points, grid)?);
    let point = |p: &Position| Native::create_point(sequence(std::slice::from_ref(p), grid)?);
    match value {
        Geometry::Point { coordinates } => point(coordinates),
        Geometry::LineString { coordinates } => line(coordinates),
        Geometry::Polygon { coordinates } => polygon(coordinates, grid),
        Geometry::MultiPoint { coordinates } => {
            Native::create_multipoint(coordinates.iter().map(point).collect::<GResult<_>>()?)
        }
        Geometry::MultiLineString { coordinates } => Native::create_multiline_string(
            coordinates
                .iter()
                .map(|p| line(p))
                .collect::<GResult<_>>()?,
        ),
        Geometry::MultiPolygon { coordinates } => Native::create_multipolygon(
            coordinates
                .iter()
                .map(|p| polygon(p, grid))
                .collect::<GResult<_>>()?,
        ),
        Geometry::GeometryCollection { geometries } => Native::create_geometry_collection(
            geometries
                .iter()
                .map(|g| read_on(g, grid))
                .collect::<GResult<_>>()?,
        ),
    }
}
fn points(value: &impl Geom) -> GResult<Vec<Position>> {
    let sequence = value.get_coord_seq()?;
    let xyz = value.has_z()?;
    (0..sequence.size()?)
        .map(|i| {
            let x = sequence.get_x(i)?;
            let y = sequence.get_y(i)?;
            if xyz {
                let z = sequence.get_z(i)?;
                if z.is_finite() {
                    return Ok(Position::XYZ([x, y, z]));
                }
            }
            Ok(Position::xy(x, y))
        })
        .collect()
}
fn rings(value: &impl Geom) -> GResult<Polygon> {
    let mut result = vec![points(&value.get_exterior_ring()?)?];
    for i in 0..value.get_num_interior_rings()? {
        result.push(points(&value.get_interior_ring_n(i)?)?);
    }
    Ok(result)
}
pub(super) fn write(value: &impl Geom) -> GResult<Geometry> {
    Ok(match value.geometry_type()? {
        GeometryTypes::Point => Geometry::Point {
            coordinates: points(value)?[0],
        },
        GeometryTypes::LineString | GeometryTypes::LinearRing => Geometry::LineString {
            coordinates: points(value)?,
        },
        GeometryTypes::Polygon => Geometry::Polygon {
            coordinates: rings(value)?,
        },
        GeometryTypes::MultiPoint => Geometry::MultiPoint {
            coordinates: (0..value.get_num_geometries()?)
                .map(|i| Ok(points(&value.get_geometry_n(i)?)?[0]))
                .collect::<GResult<_>>()?,
        },
        GeometryTypes::MultiLineString => Geometry::MultiLineString {
            coordinates: (0..value.get_num_geometries()?)
                .map(|i| points(&value.get_geometry_n(i)?))
                .collect::<GResult<_>>()?,
        },
        GeometryTypes::MultiPolygon => Geometry::MultiPolygon {
            coordinates: (0..value.get_num_geometries()?)
                .map(|i| rings(&value.get_geometry_n(i)?))
                .collect::<GResult<_>>()?,
        },
        GeometryTypes::GeometryCollection => Geometry::GeometryCollection {
            geometries: (0..value.get_num_geometries()?)
                .map(|i| write(&value.get_geometry_n(i)?))
                .collect::<GResult<_>>()?,
        },
    })
}
