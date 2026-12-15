//! Indexed geometry queries and site construction use standard R-tree and GEOS operations.
use crate::geometry::{NativeGeos, Prepared};
use atlas_map::spatial::{SpatialIndex, SpatialResult};
use atlas_map::{Bounds, Geometry, Position};
use geos::{Geom, Geometry as Native};
use rstar::{
    primitives::{GeomWithData, Rectangle},
    PointDistance, RTree, AABB,
};
use std::collections::BTreeMap;

type EnvelopeItem = GeomWithData<Rectangle<[f64; 2]>, usize>;
type IndexedShape = yoke::Yoke<Prepared<'static>, Box<Native>>;

fn prepare_shape(spatial: &NativeGeos, value: &Geometry) -> SpatialResult<IndexedShape> {
    let shape = Box::new(spatial.read(value)?);
    yoke::Yoke::try_attach_to_cart(shape, |g| g.to_prepared_geom().map(Prepared))
        .map_err(|e| e.to_string())
}

pub(crate) struct NativeIndex<'a> {
    spatial: &'a NativeGeos,
    tree: RTree<EnvelopeItem>,
    shapes: Vec<IndexedShape>,
}
impl<'a> NativeIndex<'a> {
    pub(crate) fn new(spatial: &'a NativeGeos, values: &[Geometry]) -> SpatialResult<Self> {
        let shapes = values
            .iter()
            .map(|v| prepare_shape(spatial, v))
            .collect::<SpatialResult<Vec<_>>>()?;
        let mut entries = Vec::with_capacity(shapes.len());
        for (i, shape) in shapes.iter().enumerate() {
            let e = shape
                .backing_cart()
                .get_extent()
                .map_err(|e| e.to_string())?;
            entries.push(GeomWithData::new(
                Rectangle::from_corners([e[0], e[1]], [e[2], e[3]]),
                i,
            ));
        }
        Ok(Self {
            spatial,
            tree: RTree::bulk_load(entries),
            shapes,
        })
    }

    fn covers_point(&self, i: usize, point: &Native) -> SpatialResult<bool> {
        self.shapes[i]
            .get()
            .0
            .covers(point)
            .map_err(|e| e.to_string())
    }

    fn point_distance(&self, i: usize, point: &Native) -> SpatialResult<f64> {
        if self.covers_point(i, point)? {
            return Ok(0.);
        }
        self.shapes[i]
            .backing_cart()
            .distance(point)
            .map_err(|e| e.to_string())
    }
}
fn envelope(bounds: Bounds) -> SpatialResult<AABB<[f64; 2]>> {
    if ![bounds.0, bounds.1, bounds.2, bounds.3]
        .iter()
        .all(|v| v.is_finite())
        || bounds.0 > bounds.2
        || bounds.1 > bounds.3
    {
        return Err("Index bounds must be finite and ordered".into());
    }
    Ok(AABB::from_corners(
        [bounds.0, bounds.1],
        [bounds.2, bounds.3],
    ))
}
impl SpatialIndex for NativeIndex<'_> {
    fn query(&self, bounds: Bounds) -> SpatialResult<Vec<usize>> {
        let mut hits: Vec<_> = self
            .tree
            .locate_in_envelope_intersecting(envelope(bounds)?)
            .map(|entry| entry.data)
            .collect();
        hits.sort_unstable();
        Ok(hits)
    }
    fn covering(&self, position: Position) -> SpatialResult<Vec<usize>> {
        let point = self.spatial.native_point(position)?;
        let x = point.get_x().map_err(|e| e.to_string())?;
        let y = point.get_y().map_err(|e| e.to_string())?;
        let mut hits = Vec::new();
        for i in self.query(Bounds(x, y, x, y))? {
            if self.covers_point(i, &point)? {
                hits.push(i);
            }
        }
        Ok(hits)
    }
    fn distances(&self, bounds: Bounds, position: Position) -> SpatialResult<Vec<(usize, f64)>> {
        let point = self.spatial.native_point(position)?;
        self.query(bounds)?
            .into_iter()
            .map(|i| Ok((i, self.point_distance(i, &point)?)))
            .collect()
    }
    fn nearest_with_distance(&self, position: Position) -> SpatialResult<Option<(usize, f64)>> {
        let point = self.spatial.native_point(position)?;
        let xy = [
            point.get_x().map_err(|e| e.to_string())?,
            point.get_y().map_err(|e| e.to_string())?,
        ];
        let mut best = None;
        let mut distance = f64::INFINITY;
        // Envelope distance is a lower bound. The R-tree stops before unrelated geometry is read.
        for candidate in self.tree.nearest_neighbor_iter(xy) {
            if candidate.distance_2(&xy) > distance * distance {
                break;
            }
            let actual = self.point_distance(candidate.data, &point)?;
            if actual == 0. {
                return Ok(Some((candidate.data, actual)));
            }
            if actual < distance {
                best = Some(candidate.data);
                distance = actual;
            }
        }
        Ok(best.map(|i| (i, distance)))
    }
}

fn site_key(position: Position) -> (u64, u64) {
    let [x, y, _] = position.coordinates();
    let key = |v: f64| {
        if v == 0.0 {
            0
        } else {
            v.to_bits()
        }
    };
    (key(x), key(y))
}
pub(crate) fn delaunay(
    spatial: &NativeGeos,
    points: &[Position],
) -> SpatialResult<Vec<[usize; 2]>> {
    // Index the coordinates actually supplied to GEOS. A separately rounded key
    // can disagree with GEOS precision reduction at a grid boundary.
    let points = points
        .iter()
        .map(|p| spatial.read(&Geometry::Point { coordinates: *p }))
        .collect::<SpatialResult<Vec<_>>>()?;
    let indices: BTreeMap<_, _> = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            Ok((
                site_key(Position::xy(
                    p.get_x().map_err(|e| e.to_string())?,
                    p.get_y().map_err(|e| e.to_string())?,
                )),
                i,
            ))
        })
        .collect::<SpatialResult<_>>()?;
    if indices.len() < 2 {
        return Ok(Vec::new());
    }
    let input = Native::create_multipoint(points).map_err(|e| e.to_string())?;
    let edges = NativeGeos::json(
        input
            .delaunay_triangulation(0.0, true)
            .map_err(|e| e.to_string())?,
    )?;
    let Some(Geometry::MultiLineString { coordinates }) = edges else {
        return Err("Could not connect geographic sites".into());
    };
    coordinates
        .into_iter()
        .map(|edge| {
            if edge.len() != 2 {
                return Err("A Delaunay edge needs two sites".into());
            }
            let index = |p| {
                indices
                    .get(&site_key(p))
                    .copied()
                    .ok_or_else(|| String::from("GEOS returned an unknown site"))
            };
            Ok([index(edge[0])?, index(edge[1])?])
        })
        .collect()
}
fn rectangle(bounds: Bounds) -> SpatialResult<Geometry> {
    envelope(bounds)?;
    let Bounds(x0, y0, x1, y1) = bounds;
    Ok(Geometry::Polygon {
        coordinates: vec![vec![
            Position::xy(x0, y0),
            Position::xy(x1, y0),
            Position::xy(x1, y1),
            Position::xy(x0, y1),
            Position::xy(x0, y0),
        ]],
    })
}
pub(crate) fn voronoi(
    spatial: &NativeGeos,
    sites: &[Position],
    bounds: Bounds,
) -> SpatialResult<Vec<Option<Geometry>>> {
    if sites.is_empty() {
        return Ok(Vec::new());
    }
    let clip = spatial.read(&rectangle(bounds)?)?;
    let input = spatial.read(&Geometry::MultiPoint {
        coordinates: sites.to_vec(),
    })?;
    let cells = input
        .voronoi(Some(&clip), 0.0, false)
        .map_err(|e| e.to_string())?;
    let Some(Geometry::GeometryCollection { geometries }) = NativeGeos::json(cells)? else {
        return Ok(vec![None; sites.len()]);
    };
    let index = NativeIndex::new(spatial, &geometries)?;
    sites
        .iter()
        .map(|p| site_cell(spatial, &index, *p, &clip))
        .collect()
}
fn site_cell(
    spatial: &NativeGeos,
    index: &NativeIndex<'_>,
    position: Position,
    clip: &Native,
) -> SpatialResult<Option<Geometry>> {
    if let Some(i) = index.covering(position)?.into_iter().next() {
        let cell = index.shapes[i].backing_cart().as_ref();
        // A cell is an area. Where it meets the clip along an edge the overlay can add
        // that edge as a line, and a later overlay refuses an operand of mixed dimension.
        return Ok(NativeGeos::json(
            cell.intersection_prec(clip, spatial.precision)
                .map_err(|e| e.to_string())?,
        )?
        .and_then(atlas_map::regions::polygon));
    }
    Ok(None)
}
