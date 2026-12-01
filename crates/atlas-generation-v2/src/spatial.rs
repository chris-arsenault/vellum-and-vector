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

type Segment = GeomWithData<Line<Point>, Id>;
#[derive(Default)]
pub struct LineIndex(RTree<Segment>);
impl LineIndex {
    pub fn new(lines: impl IntoIterator<Item = (Id, Point, Point)>) -> Self {
        Self(RTree::bulk_load(
            lines
                .into_iter()
                .map(|(id, a, b)| GeomWithData::new(Line::new(a, b), id))
                .collect(),
        ))
    }
    pub fn nearest(&self, p: Point) -> Option<(Id, f64)> {
        self.0
            .nearest_neighbor(p)
            .map(|s| (s.data, s.distance_2(&p).sqrt()))
    }
    /// Normal distance measured to the left of the directed segment, and position along it.
    pub fn section(&self, p: Point) -> Option<(Id, f64, f64)> {
        let (id, d, t, _) = Self::segment_section(self.0.nearest_neighbor(p)?, p);
        Some((id, d, t))
    }
    pub(crate) fn sections(
        &self,
        p: Point,
        radius: f64,
    ) -> impl Iterator<Item = (Id, f64, f64, f64)> + '_ {
        self.0
            .locate_within_distance(p, radius * radius)
            .map(move |s| Self::segment_section(s, p))
    }
    fn segment_section(s: &Segment, p: Point) -> (Id, f64, f64, f64) {
        let a = s.geom().from;
        let b = s.geom().to;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let cross = dx * (p[1] - a[1]) - dy * (p[0] - a[0]);
        let side = cross.signum();
        let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy)
            / dx.mul_add(dx, dy * dy).max(f64::MIN_POSITIVE);
        (
            s.data,
            s.distance_2(&p).sqrt() * if side < 0. { -1. } else { 1. },
            t.clamp(0., 1.),
            cross / dx.hypot(dy).max(f64::MIN_POSITIVE),
        )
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
