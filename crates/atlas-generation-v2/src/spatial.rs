use atlas_map::{Bounds, Geometry, Id, Position};
use rstar::{
    primitives::{GeomWithData, Line},
    PointDistance, RTree,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Point = [f64; 2];
pub struct Boundary {
    pub(crate) geometry: Geometry,
    interior: std::rc::Rc<dyn atlas_map::spatial::AreaMask>,
    edges: LineIndex,
}
impl Boundary {
    pub fn new(
        k: &dyn atlas_map::spatial::SpatialKernel,
        shape: &atlas_map::RegionGeometry,
    ) -> Result<Self, String> {
        let geometry = atlas_map::regions::as_geometry(shape);
        let mut segments = vec![];
        for ring in crate::continents::polygons(&geometry)?.iter().flatten() {
            segments.extend(ring.windows(2).map(|w| (Id::NIL, xy(w[0]), xy(w[1]))));
        }
        Ok(Self {
            interior: k.prepare_area(&geometry)?,
            geometry,
            edges: LineIndex::new(segments),
        })
    }
    pub fn inside_distance(&self, p: Point) -> Result<f64, String> {
        if !self.interior.covers(&Geometry::Point {
            coordinates: Position::XY(p),
        })? {
            return Ok(0.);
        }
        Ok(self.edges.nearest(p).map_or(0., |(_, d)| d))
    }
}

/// A clipped ordered trace may contain adjacent sublines or isolated tangent
/// points. Join consecutive stations before assigning a formation identity.
pub(crate) fn trace_paths(g: &Geometry) -> Vec<Vec<Position>> {
    fn append(g: &Geometry, out: &mut Vec<Vec<Position>>) {
        match g {
            Geometry::GeometryCollection { geometries } => {
                for part in geometries {
                    append(part, out);
                }
            }
            Geometry::MultiLineString { coordinates } => {
                for part in coordinates {
                    join(part, out);
                }
            }
            Geometry::LineString { coordinates } => join(coordinates, out),
            _ => (),
        }
    }
    fn join(line: &[Position], out: &mut Vec<Vec<Position>>) {
        if line.len() < 2 {
            return;
        }
        if let Some(prev) = out.last_mut().filter(|p| p.last() == line.first()) {
            prev.extend_from_slice(&line[1..]);
        } else {
            out.push(line.to_vec());
        }
    }
    let mut out = vec![];
    append(g, &mut out);
    out
}
/// One area from polygons that mostly do not meet: those that intersect another are
/// unioned with it, the rest gathered as they are, so the geometry engine only dissolves
/// where pieces actually overlap.
pub(crate) fn gather(
    k: &dyn atlas_map::spatial::SpatialKernel,
    polygons: Vec<Geometry>,
) -> Result<Option<Geometry>, String> {
    let mut index = atlas_map::spatial::BoundsIndex::default();
    let mut bounds = vec![];
    for g in &polygons {
        let b = k.bounds(g)?;
        index.push(b);
        bounds.push(b);
    }
    let mut group: Vec<usize> = (0..polygons.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for (i, &b) in bounds.iter().enumerate() {
        for j in index.query(b) {
            if j > i
                && root(&mut group, i) != root(&mut group, j)
                && k.relation(
                    &polygons[i],
                    &polygons[j],
                    atlas_map::spatial::Predicate::Intersects,
                )?
            {
                let (a, c) = (root(&mut group, i), root(&mut group, j));
                group[c] = a;
            }
        }
    }
    let mut groups = BTreeMap::<usize, Vec<Geometry>>::new();
    for (i, g) in polygons.into_iter().enumerate() {
        groups.entry(root(&mut group, i)).or_default().push(g);
    }
    let mut parts = vec![];
    for (_, members) in groups {
        let merged = match members.len() {
            1 => members.into_iter().next(),
            _ => k.union_all(&members)?,
        };
        parts.extend(merged.iter().flat_map(atlas_map::regions::parts));
    }
    let coordinates: Vec<_> = parts
        .into_iter()
        .filter_map(|p| match p {
            Geometry::Polygon { coordinates } => Some(coordinates),
            _ => None,
        })
        .collect();
    Ok((!coordinates.is_empty()).then_some(Geometry::MultiPolygon { coordinates }))
}
pub fn xy(p: Position) -> Point {
    let [x, y, _] = p.coordinates();
    [x, y]
}
pub fn at(b: Bounds, u: f64, v: f64) -> Point {
    [b.0 + (b.2 - b.0) * u, b.1 + (b.3 - b.1) * v]
}
pub fn intersects(a: Bounds, b: Bounds) -> bool {
    a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3
}
pub fn contains(b: Bounds, [x, y]: Point) -> bool {
    x >= b.0 && x <= b.2 && y >= b.1 && y <= b.3
}
pub fn valid(b: Bounds) -> bool {
    [b.0, b.1, b.2, b.3, b.2 - b.0, b.3 - b.1]
        .iter()
        .all(|n| n.is_finite())
        && b.2 > b.0
        && b.3 > b.1
}
pub fn span(b: Bounds) -> f64 {
    (b.2 - b.0).min(b.3 - b.1)
}
pub fn edge_distance(b: Bounds, p: Point) -> f64 {
    (p[0] - b.0).min(b.2 - p[0]).min(p[1] - b.1).min(b.3 - p[1])
}
pub fn smooth(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Owners distinguish an out-of-support coordinate from a valid zero or category.
pub trait Sample {
    type Value;
    fn sample(&self, point: Point, fidelity: f64) -> Result<Option<Self::Value>, String>;
    fn bulk(&self, points: &[Point], fidelity: f64) -> Result<Vec<Option<Self::Value>>, String> {
        let mut values = Vec::new();
        self.bulk_into(points, fidelity, &mut values)?;
        Ok(values)
    }
    fn bulk_into(
        &self,
        points: &[Point],
        fidelity: f64,
        values: &mut Vec<Option<Self::Value>>,
    ) -> Result<(), String> {
        atlas_hpc::try_collect_into(values, points.iter().map(|&p| self.sample(p, fidelity)))
    }
}

#[derive(Clone, Copy)]
struct SegmentMeta {
    id: Id,
    stations: Option<[f64; 2]>,
    width_share: f64,
    inv_len2: f64,
    inv_len: f64,
}
type Segment = GeomWithData<Line<Point>, SegmentMeta>;
#[derive(Default)]
pub struct LineIndex(RTree<Segment>);
impl LineIndex {
    pub fn new(lines: impl IntoIterator<Item = (Id, Point, Point)>) -> Self {
        Self::from_segments(lines.into_iter().map(|(id, a, b)| (id, a, b, None, 1.)))
    }
    pub(crate) fn with_stations_and_widths(
        lines: impl IntoIterator<Item = (Id, Point, Point, [f64; 2], f64)>,
    ) -> Self {
        Self::from_segments(
            lines
                .into_iter()
                .map(|(id, a, b, st, w)| (id, a, b, Some(st), w)),
        )
    }
    fn from_segments(
        lines: impl IntoIterator<Item = (Id, Point, Point, Option<[f64; 2]>, f64)>,
    ) -> Self {
        Self(RTree::bulk_load(
            lines
                .into_iter()
                .map(|(id, a, b, stations, width_share)| {
                    let dx = b[0] - a[0];
                    let dy = b[1] - a[1];
                    let len2 = dx.mul_add(dx, dy * dy).max(f64::MIN_POSITIVE);
                    let inv_len2 = 1. / len2;
                    let inv_len = inv_len2.sqrt();
                    GeomWithData::new(
                        Line::new(a, b),
                        SegmentMeta {
                            id,
                            stations,
                            width_share,
                            inv_len2,
                            inv_len,
                        },
                    )
                })
                .collect(),
        ))
    }
    pub fn nearest(&self, p: Point) -> Option<(Id, f64)> {
        self.0
            .nearest_neighbor(p)
            .map(|s| (s.data.id, s.distance_2(&p).sqrt()))
    }
    pub(crate) fn has_within(&self, p: Point, radius: f64) -> bool {
        self.0
            .locate_within_distance(p, radius * radius)
            .next()
            .is_some()
    }
    /// Normal distance measured to the left of the directed segment, and position along it.
    pub fn section(&self, p: Point) -> Option<(Id, f64, f64)> {
        let (meta, d, t, _, _) = Self::segment_section_full(self.0.nearest_neighbor(p)?, p);
        Some((meta.id, d, t))
    }
    pub(crate) fn sections(
        &self,
        p: Point,
        radius: f64,
    ) -> impl Iterator<Item = (Id, f64, f64, f64)> + '_ {
        self.0
            .locate_within_distance(p, radius * radius)
            .map(move |s| {
                let (meta, d, t, normal, _) = Self::segment_section_full(s, p);
                (meta.id, d, t, normal)
            })
    }
    /// Nearby segments together with pre-stored station weights and the closest point (`foot`).
    pub(crate) fn sections_with_foot_meta(
        &self,
        p: Point,
        radius: f64,
    ) -> impl Iterator<Item = (Id, Option<[f64; 2]>, f64, f64, f64, Point)> + '_ {
        self.0
            .locate_within_distance(p, radius * radius)
            .map(move |s| {
                let (meta, d, t, normal, foot) = Self::segment_section_full(s, p);
                (meta.id, meta.stations, d, t, normal, foot)
            })
    }
    /// Nearby segments with pre-stored station weights, branch width share, and closest point.
    pub(crate) fn sections_with_ridge_meta(
        &self,
        p: Point,
        radius: f64,
    ) -> impl Iterator<Item = (Id, Option<[f64; 2]>, f64, f64, f64, f64, Point)> + '_ {
        self.0
            .locate_within_distance(p, radius * radius)
            .map(move |s| {
                let (meta, d, t, normal, foot) = Self::segment_section_full(s, p);
                (meta.id, meta.stations, meta.width_share, d, t, normal, foot)
            })
    }
    #[inline]
    fn segment_section_full(s: &Segment, p: Point) -> (SegmentMeta, f64, f64, f64, Point) {
        let a = s.geom().from;
        let b = s.geom().to;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let (px, py) = (p[0] - a[0], p[1] - a[1]);
        let cross = dx * py - dy * px;
        let t = (px * dx + py * dy)
            .mul_add(s.data.inv_len2, 0.)
            .clamp(0., 1.);
        let foot = [a[0] + t * dx, a[1] + t * dy];
        let (fx, fy) = (p[0] - foot[0], p[1] - foot[1]);
        let dist = fx.mul_add(fx, fy * fy).sqrt();
        let d = if cross < 0. { -dist } else { dist };
        (s.data, d, t, cross * s.data.inv_len, foot)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub id: Id,
    pub position: Point,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge<A> {
    pub id: Id,
    pub from: Id,
    pub to: Id,
    pub attribute: A,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Graph<A> {
    pub nodes: BTreeMap<Id, Point>,
    pub edges: Vec<Edge<A>>,
}
impl<A> Default for Graph<A> {
    fn default() -> Self {
        Self {
            nodes: BTreeMap::new(),
            edges: vec![],
        }
    }
}
impl<A> Graph<A> {
    pub fn drawn(id: Id, points: &[Point], attribute: A) -> Result<Self, String>
    where
        A: Clone,
    {
        if points.len() < 2 || points.windows(2).any(|w| w[0] == w[1]) {
            return Err("Draw a path through at least two distinct vertices".into());
        }
        let mut nodes = points.iter().enumerate().map(|(i, &position)| Node {
            id: Id::v5(id, &(i as u64).to_be_bytes()),
            position,
        });
        let mut graph = Self::default();
        let mut previous = nodes.next().expect("validated path");
        graph.edges.reserve(points.len() - 1);
        for node in nodes {
            graph.connect(previous, node.clone(), attribute.clone());
            previous = node;
        }
        Ok(graph)
    }
    pub fn connect(&mut self, from: Node, to: Node, attribute: A) {
        let id = Id::v5(from.id, &to.id.to_bytes());
        self.edges.push(Edge {
            id,
            from: from.id,
            to: to.id,
            attribute,
        });
        self.nodes.insert(from.id, from.position);
        self.nodes.insert(to.id, to.position);
    }
    pub fn incident(&self, id: Id) -> impl Iterator<Item = &Edge<A>> {
        self.edges
            .iter()
            .filter(move |e| e.from == id || e.to == id)
    }
    pub fn index(&self) -> LineIndex {
        LineIndex::new(
            self.edges
                .iter()
                .map(|e| (e.id, self.nodes[&e.from], self.nodes[&e.to])),
        )
    }
    pub fn geometry(&self) -> Geometry {
        Geometry::MultiLineString {
            coordinates: self
                .edges
                .iter()
                .map(|e| {
                    vec![
                        Position::XY(self.nodes[&e.from]),
                        Position::XY(self.nodes[&e.to]),
                    ]
                })
                .collect(),
        }
    }
}

/// Points along `line` no more than `step` metres apart, its vertices among them.
pub fn points_along(line: &Geometry, step: f64) -> Vec<Point> {
    let step = step.max(1e-3);
    let mut out = vec![];
    for path in trace_paths(line) {
        let course: Vec<Point> = path.into_iter().map(xy).collect();
        out.extend(course.first().copied());
        for w in course.windows(2) {
            let length = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let n = (length / step).ceil().max(1.) as usize;
            for s in 1..=n {
                let t = s as f64 / n as f64;
                out.push([
                    w[0][0] + t * (w[1][0] - w[0][0]),
                    w[0][1] + t * (w[1][1] - w[0][1]),
                ]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_map::{regions::rectangle, spatial::SpatialKernel};
    use atlas_spatial::geometry::NativeGeos;

    /// Overlapping pieces are dissolved into one and separate ones kept apart, and the
    /// whole is a valid area of the pieces' union.
    #[test]
    fn gathering_dissolves_only_pieces_that_meet() {
        let k = NativeGeos::new(0.001).unwrap();
        let area = gather(
            &k,
            vec![
                rectangle(Bounds(0., 0., 2., 2.)),
                rectangle(Bounds(1., 1., 3., 3.)),
                rectangle(Bounds(10., 0., 11., 1.)),
            ],
        )
        .unwrap()
        .unwrap();
        let Geometry::MultiPolygon { coordinates } = &area else {
            panic!("expected several polygons");
        };
        assert_eq!(coordinates.len(), 2);
        assert!(k.canonical(&area).is_ok(), "invalid area");
        assert!((k.area(&area).unwrap() - 8.).abs() < 1e-9);
    }
}
