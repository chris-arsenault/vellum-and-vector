//! Clip linearly interpolated terrain triangles to the water datum. A second
//! signed value limits an emerged deposit to ground below the original datum.
use super::*;

#[derive(Clone, Copy)]
struct Vertex {
    p: Point,
    level: [f64; 2],
}
impl Vertex {
    fn crossing(self, other: Self, band: usize) -> Self {
        // Both neighbouring triangles must compute the same crossing, including
        // at world coordinates large enough for roundoff to affect GEOS noding.
        let (a, b) = if self.level[band] >= 0. {
            (self, other)
        } else {
            (other, self)
        };
        let t = a.level[band] / (a.level[band] - b.level[band]);
        Self {
            p: std::array::from_fn(|i| a.p[i] + t * (b.p[i] - a.p[i])),
            level: std::array::from_fn(|i| a.level[i] + t * (b.level[i] - a.level[i])),
        }
    }
}
fn clip(vertices: &[Vertex], band: usize) -> Vec<Vertex> {
    let mut result = Vec::with_capacity(vertices.len() + 1);
    let Some(mut previous) = vertices.last().copied() else {
        return result;
    };
    for &v in vertices {
        if (previous.level[band] > 0.) != (v.level[band] > 0.) {
            result.push(previous.crossing(v, band));
        }
        if v.level[band] > 0. {
            result.push(v);
        }
        previous = v;
    }
    result
}
fn face(vertices: [Vertex; 3], outline: &mut Outline) {
    let wet = clip(&vertices, 0);
    let selected = clip(&wet, 1);
    let mut ring: Vec<Point> = selected.into_iter().map(|v| v.p).collect();
    ring.dedup();
    if ring.len() > 2 {
        outline.face(&ring);
    }
}

/// A point's exact coordinates as a key: neighbouring faces compute shared vertices
/// identically, so equal keys are the same vertex.
type Key = (u64, u64);
fn key(p: Point) -> Key {
    ((p[0] + 0.).to_bits(), (p[1] + 0.).to_bits())
}
/// The boundary of a union of faces, found without dissolving them. Every face runs
/// counter-clockwise, its inside on the left; an edge two inside faces share appears once
/// in each direction and cancels, and the edges left chain into the rings of the union.
#[derive(Default)]
pub(crate) struct Outline {
    edges: std::collections::BTreeMap<(Key, Key), (Point, Point, usize)>,
}
impl Outline {
    pub(crate) fn face(&mut self, ring: &[Point]) {
        let mut clean: Vec<(Key, Point)> = Vec::with_capacity(ring.len());
        for &p in ring {
            let k = key(p);
            if clean.last().is_none_or(|(prev, _)| *prev != k) {
                clean.push((k, p));
            }
        }
        while clean.len() > 1 && clean.first().unwrap().0 == clean.last().unwrap().0 {
            clean.pop();
        }
        if clean.len() < 3 {
            return;
        }
        for i in 0..clean.len() {
            let (ka, a) = clean[i];
            let (kb, b) = clean[(i + 1) % clean.len()];
            if let Some(entry) = self.edges.get_mut(&(kb, ka)) {
                entry.2 -= 1;
                if entry.2 == 0 {
                    self.edges.remove(&(kb, ka));
                }
            } else {
                self.edges
                    .entry((ka, kb))
                    .and_modify(|entry| entry.2 += 1)
                    .or_insert((a, b, 1));
            }
        }
    }
    /// The closed rings the remaining edges form. Where rings touch at a vertex, each
    /// turns as far left as it can, so it closes around its own inside.
    pub(crate) fn rings(self) -> Result<Vec<Vec<Point>>, String> {
        let mut leaving = Leaving::new();
        for ((ka, kb), (from, to, count)) in self.edges {
            let entry = leaving.entry(ka).or_default();
            for _ in 0..count {
                entry.push(Edge { end: kb, from, to });
            }
        }
        let mut rings = vec![];
        while let Some(start) = leaving.keys().next().copied() {
            let Some(first) = take(&mut leaving, start, None) else {
                break;
            };
            let opening = [first.to[0] - first.from[0], first.to[1] - first.from[1]];
            let mut ring = vec![first.from];
            let mut edge = first;
            loop {
                ring.push(edge.to);
                let heading = [edge.to[0] - edge.from[0], edge.to[1] - edge.from[1]];
                // Back at the start, the ring closes unless another edge here turns
                // further left: then the start belongs to a ring that touches this one.
                let closes = edge.end == start
                    && leaving.get(&start).is_none_or(|others| {
                        others
                            .iter()
                            .all(|e| turn(heading, e) <= turn_to(heading, opening))
                    });
                if closes {
                    break;
                }
                edge = take(&mut leaving, edge.end, Some(heading))
                    .ok_or("An outline's boundary does not close")?;
            }
            if ring.len() > 3 {
                rings.push(ring);
            }
        }
        Ok(rings)
    }
    /// The union as polygons: counter-clockwise rings are shells, clockwise ones holes,
    /// each hole in the smallest shell that holds it.
    fn geometry(self) -> Result<Option<Geometry>, String> {
        Ok(polygons_of(self.rings()?))
    }
}
/// Rings as polygons: counter-clockwise rings are shells, clockwise ones holes, each hole
/// in the smallest shell that holds it.
pub(crate) fn polygons_of(rings: Vec<Vec<Point>>) -> Option<Geometry> {
    let ring = |r: &[Point]| r.iter().map(|&p| Position::XY(p)).collect::<Vec<_>>();
    let (mut shells, mut holes) = (vec![], vec![]);
    for r in rings.into_iter().flat_map(simple) {
        let area = signed_area(&r);
        if area > 0. {
            shells.push((area, vec![ring(&r)]));
        } else if area < 0. {
            holes.push(ring(&r));
        }
    }
    shells.sort_by(|a, b| a.0.total_cmp(&b.0));
    for hole in holes {
        // A point on the hole's own edge: it lies inside the shell that holds the
        // hole and never on an island inside the hole, whose edges it cannot share.
        let [a, b] = [xy(hole[0]), xy(hole[1])];
        let probe = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        if let Some((_, shell)) = shells.iter_mut().find(|(_, s)| encloses(&s[0], probe)) {
            shell.push(hole);
        }
    }
    let mut polygons: Vec<_> = shells.into_iter().map(|(_, rings)| rings).collect();
    match polygons.len() {
        0 => None,
        1 => Some(Geometry::Polygon {
            coordinates: polygons.remove(0),
        }),
        _ => Some(Geometry::MultiPolygon {
            coordinates: polygons,
        }),
    }
}
/// An edge of the boundary: from one vertex to the next, and the key of where it ends.
struct Edge {
    end: Key,
    from: Point,
    to: Point,
}
/// The boundary's edges by the vertex they leave.
type Leaving = std::collections::BTreeMap<Key, Vec<Edge>>;
/// Take an edge leaving `at`: the one turning furthest left from `heading`, or any when
/// there is no heading yet.
fn take(leaving: &mut Leaving, at: Key, heading: Option<Point>) -> Option<Edge> {
    let edges = leaving.get_mut(&at)?;
    let turn = |e: &Edge| heading.map_or(0., |h| turn(h, e));
    let pick = (0..edges.len()).max_by(|&i, &j| turn(&edges[i]).total_cmp(&turn(&edges[j])))?;
    let edge = edges.swap_remove(pick);
    if edges.is_empty() {
        leaving.remove(&at);
    }
    Some(edge)
}
/// A closed walk split into simple rings wherever it passes a vertex twice. A region whose
/// hole touches its outside at a point is walked as one loop through that point; the loop
/// between the two passes is the hole, the rest the shell.
pub(crate) fn simple(walk: Vec<Point>) -> Vec<Vec<Point>> {
    let mut rings = vec![];
    let mut path: Vec<Point> = vec![];
    let mut seen = std::collections::BTreeMap::<Key, usize>::new();
    for &p in &walk[..walk.len().saturating_sub(1)] {
        if let Some(&i) = seen.get(&key(p)) {
            let mut ring: Vec<Point> = path.drain(i..).collect();
            for q in &ring {
                seen.remove(&key(*q));
            }
            ring.push(p);
            if ring.len() > 3 {
                rings.push(ring);
            }
        }
        seen.insert(key(p), path.len());
        path.push(p);
    }
    if let Some(&first) = path.first() {
        path.push(first);
        if path.len() > 3 {
            rings.push(path);
        }
    }
    rings
}
/// How far left `e` turns from `heading`, in radians.
fn turn(heading: Point, e: &Edge) -> f64 {
    turn_to(heading, [e.to[0] - e.from[0], e.to[1] - e.from[1]])
}
fn turn_to(h: Point, d: Point) -> f64 {
    (h[0] * d[1] - h[1] * d[0]).atan2(h[0] * d[0] + h[1] * d[1])
}
/// Whether a closed ring holds `p`, by the crossings of a ray from it.
fn encloses(ring: &[Position], p: Point) -> bool {
    let mut inside = false;
    for w in ring.windows(2) {
        let ([x0, y0], [x1, y1]) = (xy(w[0]), xy(w[1]));
        if (y0 > p[1]) != (y1 > p[1]) && p[0] < x0 + (p[1] - y0) / (y1 - y0) * (x1 - x0) {
            inside = !inside;
        }
    }
    inside
}
/// Twice-signed area of a closed ring: positive counter-clockwise.
fn signed_area(ring: &[Point]) -> f64 {
    ring.windows(2)
        .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
        .sum()
}

impl super::mesh::Mesh {
    pub(super) fn lake_outline(
        &self,
        d: &Domain<'_>,
        cells: &[usize],
        level: f64,
        bed: &CoastDistance<'_>,
    ) -> Result<Option<Geometry>, String> {
        let mut origins = atlas_hpc::BitSet::new(self.points.len());
        let mut flooded = atlas_hpc::BitSet::new(self.points.len());
        for &cell in cells {
            flooded.add(cell);
            for y in [-1, 0] {
                for x in [-1, 0] {
                    if let Some(i) = self.offset(cell, x, y) {
                        origins.add(i);
                    }
                }
            }
        }
        let mut outline = Outline::default();
        let mut next = origins.next_set(0);
        while let Some(i) = next {
            next = origins.next_set(i + 1);
            let Some(ids) = self.quad(i) else { continue };
            let (vertices, leaks) = self.basin_quad(d, ids, &flooded, level);
            refine_quad(d, vertices, leaks, level, bed, &mut outline)?;
        }
        match outline.geometry()? {
            Some(g) => match filter_lake_components(self, d, cells, g) {
                Some(kept) => d.clip(&kept),
                None => Ok(None),
            },
            None => Ok(None),
        }
    }
    /// The outline of a group of stations where a continuous field is positive: `node`
    /// gives the field at a station, `at` at any point, given the value interpolated
    /// there between stations, when the field can be sampled. Squares the edge crosses
    /// are resampled at terrain resolution, or interpolated between stations, so the
    /// edge follows the field instead of cells.
    pub(crate) fn field_outline(
        &self,
        d: &Domain<'_>,
        cells: &[usize],
        node: &dyn Fn(usize) -> f64,
        at: Option<&FieldAt<'_>>,
    ) -> Result<Option<Geometry>, String> {
        let mut origins = atlas_hpc::BitSet::new(self.points.len());
        let mut member = atlas_hpc::BitSet::new(self.points.len());
        for &cell in cells {
            member.add(cell);
            for y in [-1, 0] {
                for x in [-1, 0] {
                    if let Some(i) = self.offset(cell, x, y) {
                        origins.add(i);
                    }
                }
            }
        }
        let inside = |j: usize| member.has(j) && self.active.has(j) && node(j) > 0.;
        // A square the field's edge crosses: some corners inside, some not.
        let crossed = |q: Option<usize>| {
            q.and_then(|q| self.quad(q)).is_some_and(|ids| {
                let n = ids.iter().filter(|&&j| inside(j)).count();
                n > 0 && n < 4
            })
        };
        let mut outline = Outline::default();
        let mut next = origins.next_set(0);
        while let Some(i) = next {
            next = origins.next_set(i + 1);
            let Some(ids) = self.quad(i) else { continue };
            let corners = ids.map(|j| {
                let mut p = self.points[j];
                if let Some(width) = d.wrap.filter(|_| self.wrap) {
                    p[0] -= ((p[0] - self.points[ids[0]][0]) / width).round() * width;
                }
                let value = if self.active.has(j) { node(j) } else { -1. };
                Vertex {
                    p,
                    level: [if member.has(j) { value } else { -value.abs() }, 1.],
                }
            });
            if !corners.iter().any(|v| v.level[0] > 0.) {
                continue;
            }
            // A crossed square resamples its whole subdivision. A square wholly inside
            // resamples only the edges it shares with a crossed square, so neighbours
            // agree on every shared vertex.
            let own = crossed(Some(i));
            let edges = [(0, -1), (1, 0), (0, 1), (-1, 0)]
                .map(|(x, y)| own || crossed(self.offset(i, x, y)));
            let sampling = Sampling { own, edges };
            refine_field(
                corners,
                at.filter(|_| own || edges.contains(&true)),
                sampling,
                &mut outline,
            )?;
        }
        match outline.geometry()? {
            Some(g) => d.clip(&g),
            None => Ok(None),
        }
    }
    fn offset(&self, i: usize, dx: isize, dy: isize) -> Option<usize> {
        let mut x = (i % self.nx) as isize + dx;
        let y = (i / self.nx) as isize + dy;
        if self.wrap {
            x = x.rem_euclid(self.nx as isize);
        }
        (x >= 0 && x < self.nx as isize && y >= 0 && y < self.ny as isize)
            .then(|| y as usize * self.nx + x as usize)
    }
    fn quad(&self, i: usize) -> Option<[usize; 4]> {
        Some([
            i,
            self.offset(i, 1, 0)?,
            self.offset(i, 1, 1)?,
            self.offset(i, 0, 1)?,
        ])
    }
    fn basin_quad(
        &self,
        d: &Domain<'_>,
        ids: [usize; 4],
        flooded: &atlas_hpc::BitSet,
        level: f64,
    ) -> ([Vertex; 4], [bool; 4]) {
        let mut vertices = [Vertex {
            p: [0.; 2],
            level: [0.; 2],
        }; 4];
        let mut leaks = [false; 4];
        for ((v, leak), &i) in vertices.iter_mut().zip(&mut leaks).zip(&ids) {
            let mut p = self.points[i];
            if let Some(width) = d.wrap.filter(|_| self.wrap) {
                p[0] -= ((p[0] - self.points[ids[0]][0]) / width).round() * width;
            }
            let s = self.sites[i];
            let raw_depth = level - s.height;
            let included = flooded.has(i);
            // Only an unflooded neighbor that also sits below `level` (across a pass or ridge)
            // is a leak corner; normal dry banks already have `raw_depth <= 0` naturally.
            let is_leak = !included && raw_depth > 0.;
            *leak = is_leak;
            let depth = if is_leak { -1e-3 } else { raw_depth };
            let land = if self.active.has(i) {
                s.coast
            } else {
                -self.step[0]
            };
            *v = Vertex {
                p,
                level: [depth, land.clamp(-self.step[0], self.step[0])],
            };
        }
        (vertices, leaks)
    }
}
/// Resample a square the field's edge crosses at the terrain samples between stations.
/// Without `at`, the field between stations is interpolated from the corners.
/// A field at any point, given the value interpolated there between stations.
pub(crate) type FieldAt<'a> = dyn Fn(Point, f64) -> Result<f64, String> + 'a;
/// Which of a square's subdivision points are resampled: its interior ones, and those on
/// each edge (bottom, right, top, left).
#[derive(Clone, Copy)]
struct Sampling {
    own: bool,
    edges: [bool; 4],
}
impl Sampling {
    fn at(self, i: usize, j: usize, last: usize) -> bool {
        let on = [j == 0, i == last, j == last, i == 0];
        if on.contains(&true) {
            on.iter().zip(self.edges).any(|(&o, e)| o && e)
        } else {
            self.own
        }
    }
}
fn refine_field(
    corners: [Vertex; 4],
    at: Option<&FieldAt<'_>>,
    sampling: Sampling,
    outline: &mut Outline,
) -> Result<(), String> {
    const INTERVALS: usize = 3;
    let mut vertices = Vec::with_capacity((INTERVALS + 1).pow(2));
    for j in 0..=INTERVALS {
        for i in 0..=INTERVALS {
            let u = i as f64 / INTERVALS as f64;
            let v = j as f64 / INTERVALS as f64;
            let weights = [(1. - u) * (1. - v), u * (1. - v), u * v, (1. - u) * v];
            if let Some(k) = weights.iter().position(|w| *w == 1.) {
                vertices.push(corners[k]);
                continue;
            }
            let p = std::array::from_fn(|k| {
                weights
                    .iter()
                    .zip(corners)
                    .map(|(w, c)| w * c.p[k])
                    .sum::<f64>()
            });
            let blended = || {
                weights
                    .iter()
                    .zip(corners)
                    .map(|(w, c)| w * c.level[0])
                    .sum::<f64>()
            };
            let value = match at.filter(|_| sampling.at(i, j, INTERVALS)) {
                Some(at) => at(p, blended())?,
                None => blended(),
            };
            // Only the group's own stations lend it ground; a neighbouring group's
            // field stays outside.
            let assigned = weights
                .iter()
                .zip(corners)
                .any(|(&w, c)| w > 0. && c.level[0] > 0.);
            vertices.push(Vertex {
                p,
                level: [if assigned { value } else { -value.abs() }, 1.],
            });
        }
    }
    for j in 0..INTERVALS {
        for i in 0..INTERVALS {
            let a = j * (INTERVALS + 1) + i;
            let b = a + 1;
            let c = b + INTERVALS + 1;
            let e = c - 1;
            face([vertices[a], vertices[b], vertices[c]], outline);
            face([vertices[a], vertices[c], vertices[e]], outline);
        }
    }
    Ok(())
}
fn filter_lake_components(
    m: &super::mesh::Mesh,
    d: &Domain<'_>,
    cells: &[usize],
    geometry: Geometry,
) -> Option<Geometry> {
    let Geometry::MultiPolygon { coordinates } = geometry else {
        return Some(geometry);
    };
    let contains_cell = |rings: &[Vec<Position>]| {
        let Some(outer) = rings.first() else {
            return false;
        };
        let Some(ref_x) = outer.first().map(|p| xy(*p)[0]) else {
            return false;
        };
        cells.iter().any(|&c| {
            let mut p = m.points[c];
            if let Some(w) = d.wrap.filter(|_| m.wrap) {
                p[0] -= ((p[0] - ref_x) / w).round() * w;
            }
            encloses(outer, p) && !rings[1..].iter().any(|hole| encloses(hole, p))
        })
    };
    let mut kept: Vec<_> = coordinates
        .into_iter()
        .filter(|rings| contains_cell(rings))
        .collect();
    match kept.len() {
        0 => None,
        1 => Some(Geometry::Polygon {
            coordinates: kept.remove(0),
        }),
        _ => Some(Geometry::MultiPolygon { coordinates: kept }),
    }
}

fn refine_quad(
    d: &Domain<'_>,
    corners: [Vertex; 4],
    leaks: [bool; 4],
    level: f64,
    bed: &CoastDistance<'_>,
    outline: &mut Outline,
) -> Result<(), String> {
    // Subdivide quads at up to 4x adaptive terrain sampling along the true elevation contour
    // `level - bed(p) == 0`. Only near an unflooded-below-level leak corner (`leak_w > 0.5`)
    // is the field tapered negative so ridge-less passes stay closed while true ridges and
    // sloping banks follow exact elevation lines with bit-for-bit shared-edge agreement.
    let intervals = 3 * usize::from(d.adaptive.clamp(1, 4));
    let mut vertices = Vec::with_capacity((intervals + 1).pow(2));
    for j in 0..=intervals {
        for i in 0..=intervals {
            let u = i as f64 / intervals as f64;
            let v = j as f64 / intervals as f64;
            let weights = [(1. - u) * (1. - v), u * (1. - v), u * v, (1. - u) * v];
            if let Some(k) = weights.iter().position(|w| *w == 1.) {
                vertices.push(corners[k]);
                continue;
            }
            let blend =
                |values: [f64; 4]| weights.iter().zip(values).map(|(w, v)| w * v).sum::<f64>();
            let p = std::array::from_fn(|k| blend(corners.map(|c| c.p[k])));
            let land = blend(corners.map(|c| c.level[1])).min(d.coast(p)?);
            let depth = level - bed(p)?;
            let leak_w: f64 = weights
                .iter()
                .zip(leaks)
                .filter(|(_, leak)| *leak)
                .map(|(&w, _)| w)
                .sum();
            let value = if leak_w > 0.5 {
                depth.min(-((leak_w - 0.5) * 4.0))
            } else {
                depth
            };
            vertices.push(Vertex {
                p,
                level: [value, land],
            });
        }
    }
    for j in 0..intervals {
        for i in 0..intervals {
            let a = j * (intervals + 1) + i;
            let b = a + 1;
            let c = b + intervals + 1;
            let e = c - 1;
            face([vertices[a], vertices[b], vertices[c]], outline);
            face([vertices[a], vertices[c], vertices[e]], outline);
        }
    }
    Ok(())
}
impl WaterNetwork {
    /// Contour the effective bed at each authorized mouth, then cut away accepted
    /// land and protected ground. A support polygon by itself says nothing about
    /// whether the deposited material breaks the water surface.
    pub fn emerged_shore(
        &self,
        k: &dyn SpatialKernel,
        accepted_land: &Geometry,
        base_bed: &dyn Fn(Point) -> Result<f64, String>,
    ) -> Result<Vec<(Id, Geometry)>, String> {
        let works = Earthworks::new(k, &self.amendments)?;
        let mut added = Vec::new();
        for op in self
            .amendments
            .iter()
            .filter(|a| a.kind == Earthwork::ShoreAccretion && a.displacement_m > 0.)
        {
            let Some(sea) = k
                .overlay(&op.support, accepted_land, Overlay::Difference)?
                .and_then(atlas_map::regions::polygon)
            else {
                continue;
            };
            for shore in atlas_map::regions::parts(&sea) {
                if let Some(g) = emergence(k, &works, &shore, op, base_bed)? {
                    added.push((op.cause, g));
                }
            }
        }
        Ok(added)
    }
}
fn emergence(
    k: &dyn SpatialKernel,
    works: &Earthworks<'_>,
    shore: &Geometry,
    op: &Amendment,
    base_bed: &dyn Fn(Point) -> Result<f64, String>,
) -> Result<Option<Geometry>, String> {
    let b = k.bounds(shore)?;
    let step = op.radius_m / 6.;
    if !step.is_finite() || step <= 0. {
        return Err("A deposit needs a finite positive radius".into());
    }
    let nx = ((b.2 - b.0) / step).ceil().max(1.) as usize;
    let ny = ((b.3 - b.1) / step).ceil().max(1.) as usize;
    let mut outline = Outline::default();
    let row = |j: usize| -> Result<Vec<Vertex>, String> {
        (0..=nx)
            .map(|i| {
                let p = crate::spatial::at(b, i as f64 / nx as f64, j as f64 / ny as f64);
                let z = base_bed(p)?;
                if !z.is_finite() {
                    return Err("Nonfinite coastal bed height".into());
                }
                Ok(Vertex {
                    p,
                    level: emergence_levels(works, p, z, op.cause)?,
                })
            })
            .collect()
    };
    let mut previous = row(0)?;
    for j in 1..=ny {
        let upper = row(j)?;
        for i in 0..nx {
            face([previous[i], previous[i + 1], upper[i + 1]], &mut outline);
            face([previous[i], upper[i + 1], upper[i]], &mut outline);
        }
        previous = upper;
    }
    let Some(g) = outline.geometry()? else {
        return Ok(None);
    };
    Ok(k.overlay(&g, shore, Overlay::Intersection)?
        .and_then(atlas_map::regions::polygon))
}
fn emergence_levels(
    works: &Earthworks<'_>,
    p: Point,
    base: f64,
    cause: Id,
) -> Result<[f64; 2], String> {
    let (mut cut, mut fill, mut mouth) = (0_f64, 0_f64, 0_f64);
    works.visit(p, |a, v| {
        cut = cut.min(v);
        if a.kind != Earthwork::ShoreAccretion {
            fill = fill.max(v);
        } else if a.cause == cause {
            mouth = mouth.max(v);
        }
    })?;
    let before = base + cut + fill;
    Ok([base + cut + mouth.max(fill), -before.max(base)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_spatial::geometry::NativeGeos;

    /// The unit squares at the given cells of a grid, as counter-clockwise faces.
    fn outline(cells: &[(i32, i32)]) -> Outline {
        let mut o = Outline::default();
        for &(x, y) in cells {
            let (x, y) = (f64::from(x), f64::from(y));
            o.face(&[[x, y], [x + 1., y], [x + 1., y + 1.], [x, y + 1.]]);
        }
        o
    }
    fn polygons(g: &Geometry) -> Vec<&Vec<Vec<Position>>> {
        match g {
            Geometry::Polygon { coordinates } => vec![coordinates],
            Geometry::MultiPolygon { coordinates } => coordinates.iter().collect(),
            _ => vec![],
        }
    }

    /// Faces that share edges become one outline, a ring of faces keeps its hole, and the
    /// outlines cover the faces' area.
    #[test]
    fn faces_join_into_the_outline_of_their_union() {
        let k = NativeGeos::new(0.001).unwrap();
        let row = outline(&[(0, 0), (1, 0), (2, 0)])
            .geometry()
            .unwrap()
            .unwrap();
        assert_eq!(polygons(&row).len(), 1);
        assert!((k.area(&row).unwrap() - 3.).abs() < 1e-9);

        let around: Vec<_> = (0..3)
            .flat_map(|x| (0..3).map(move |y| (x, y)))
            .filter(|&c| c != (1, 1))
            .collect();
        let ring = outline(&around).geometry().unwrap().unwrap();
        assert_eq!(polygons(&ring).len(), 1);
        assert_eq!(polygons(&ring)[0].len(), 2, "the hole was lost");
        assert!((k.area(&ring).unwrap() - 8.).abs() < 1e-9);
    }

    /// Where pieces touch at a single point the outline stays valid: faces meeting at a
    /// corner stay apart, and an inlet of the outside reaching the edge at one point is a
    /// hole touching the shell.
    #[test]
    fn outlines_that_touch_at_a_point_stay_valid() {
        let k = NativeGeos::new(0.001).unwrap();
        let corner = outline(&[(0, 0), (1, 1)]).geometry().unwrap().unwrap();
        assert_eq!(polygons(&corner).len(), 2);
        assert!((k.area(&corner).unwrap() - 2.).abs() < 1e-9);

        // Two pieces touching at the very vertex the chaining starts from.
        let mut pinch = Outline::default();
        pinch.face(&[[0., 0.], [1., 0.5], [0.5, 1.]]);
        pinch.face(&[[0., 0.], [0.5, -1.], [1., -0.5]]);
        let pinch = pinch.geometry().unwrap().unwrap();
        assert_eq!(polygons(&pinch).len(), 2);
        assert!(k.canonical(&pinch).is_ok(), "invalid outline");

        // A notch of the outside reaching the region's edge at a single point: a hole
        // touching the shell there, not one ring through the point twice.
        let mut notch = Outline::default();
        notch.face(&[[0., 0.], [1.5, 0.], [1., 1.], [0., 1.]]);
        notch.face(&[[1.5, 0.], [3., 0.], [3., 1.], [2., 1.]]);
        notch.face(&[[0., 1.], [1., 1.], [2., 1.], [3., 1.], [3., 2.], [0., 2.]]);
        let notch = notch.geometry().unwrap().unwrap();
        assert_eq!(polygons(&notch).len(), 1);
        assert_eq!(polygons(&notch)[0].len(), 2, "the notch is not a hole");
        assert!(k.canonical(&notch).is_ok(), "invalid outline");
        assert!((k.area(&notch).unwrap() - 5.5).abs() < 1e-9);
    }

    /// An island of the same ground inside a hole stays an island: the hole belongs to
    /// the shell around it, not to the island within it.
    #[test]
    fn an_island_inside_a_hole_leaves_the_hole_with_its_shell() {
        let k = NativeGeos::new(0.001).unwrap();
        let mut cells: Vec<_> = (0..5)
            .flat_map(|x| (0..5).map(move |y| (x, y)))
            .filter(|&(x, y)| !(1..=3).contains(&x) || !(1..=3).contains(&y))
            .collect();
        cells.push((2, 2));
        let g = outline(&cells).geometry().unwrap().unwrap();
        let parts = polygons(&g);
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().any(|p| p.len() == 2), "the hole was lost");
        assert!(k.canonical(&g).is_ok(), "invalid outline");
        assert!((k.area(&g).unwrap() - 17.).abs() < 1e-9);
    }

    #[test]
    fn adaptive_lake_outline_refines_curved_shore_without_straight_quad_walls() {
        let k = NativeGeos::new(0.01).unwrap();
        let bounds = Bounds(0., 0., 120_000., 120_000.);
        let bowl = |p: Point| {
            let r = (p[0] - 60_000.).hypot(p[1] - 60_000.);
            let angle = (p[1] - 60_000.).atan2(p[0] - 60_000.);
            // Lobed circular crater bowl with 5 embayments around r = 28 km.
            let rim = 28_000. + 4_500. * (5. * angle).sin();
            (r - rim) * 0.01 + 100.
        };
        let sample = |p: Point| {
            Ok(Site {
                height: bowl(p),
                coast: 50_000.,
                inland_sea: false,
                permeability: 0.3,
                hardness: 0.5,
                crater: false,
                climate: HydroClimate::default(),
                ..Site::default()
            })
        };
        let make = |adaptive: u8| {
            let d = Domain {
                kernel: &k,
                lineage: Lineage::of_world(11),
                bounds,
                outline: rectangle(bounds),
                wrap: None,
                spacing: 20_000.,
                detail: Detail::World,
                adaptive,
                scale: crate::scale::ScaleContext::from_lengths(
                    bounds, 20_000., adaptive, false, false,
                ),
                sample: Box::new(sample),
                coast_distance: None,
                bed_height: None,
                fine_height: None,
                presences: Default::default(),
                protected: vec![],
            };
            let m = crate::hydrology::mesh::Mesh::sample(&d, 11).unwrap();
            let flooded: Vec<usize> = (0..m.points.len())
                .filter(|&i| m.sites[i].height < 100.)
                .collect();
            let bed: &CoastDistance<'_> = &|p| Ok(bowl(p));
            m.lake_outline(&d, &flooded, 100., bed).unwrap().unwrap()
        };
        let coarse = make(1);
        let adapted = make(4);
        let npts = |g: &Geometry| {
            polygons(g)
                .into_iter()
                .flatten()
                .map(|r| r.len())
                .sum::<usize>()
        };
        assert!(k.canonical(&adapted).is_ok());
        assert!(
            npts(&adapted) > npts(&coarse) * 2,
            "adaptive lake shore ({}) must resolve finer curved embayments than 1x ({})",
            npts(&adapted),
            npts(&coarse)
        );
        // Also verify a lake with an internal mound crossing a shared edge between an
        // all-flooded quad and a half-flooded quad produces a valid non-self-intersecting outline.
        let mounded = |p: Point| {
            let d_mound = (p[0] - 60_000.).hypot(p[1] - 50_000.);
            bowl(p) + 40. * (-d_mound * d_mound / (2. * 4_500. * 4_500.)).exp()
        };
        let sample_m = |p: Point| {
            Ok(Site {
                height: mounded(p),
                coast: 50_000.,
                inland_sea: false,
                permeability: 0.3,
                hardness: 0.5,
                crater: false,
                climate: HydroClimate::default(),
                ..Site::default()
            })
        };
        let dm = Domain {
            kernel: &k,
            lineage: Lineage::of_world(12),
            bounds,
            outline: rectangle(bounds),
            wrap: None,
            spacing: 20_000.,
            detail: Detail::World,
            adaptive: 4,
            scale: crate::scale::ScaleContext::from_lengths(bounds, 20_000., 4, false, false),
            sample: Box::new(sample_m),
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            presences: Default::default(),
            protected: vec![],
        };
        let mm = crate::hydrology::mesh::Mesh::sample(&dm, 12).unwrap();
        let flooded_m: Vec<usize> = (0..mm.points.len())
            .filter(|&i| mm.sites[i].height < 100.)
            .collect();
        let bed_m: &CoastDistance<'_> = &|p| Ok(mounded(p));
        let g_m = mm
            .lake_outline(&dm, &flooded_m, 100., bed_m)
            .unwrap()
            .unwrap();
        assert!(k.canonical(&g_m).is_ok());

        // Verify a lake beside a deep neighboring valley across a ridge follows the true
        // elevation contour (`bed == level`) instead of getting sliced off near the station.
        let ridge_bowl = |p: Point| {
            let dx = p[0] - 50_000.;
            let dy = p[1] - 60_000.;
            if p[0] > 78_000. {
                // Deep adjacent valley far below lake datum (height = 0 m vs level = 100 m).
                0.
            } else {
                // Circular bowl centered at (50 km, 60 km) of radius 22 km, rising to a ridge at x = 75 km.
                let r = dx.hypot(dy);
                (r - 22_000.) * 0.015 + 100.
            }
        };
        let sample_r = |p: Point| {
            Ok(Site {
                height: ridge_bowl(p),
                coast: 50_000.,
                inland_sea: false,
                permeability: 0.3,
                hardness: 0.5,
                crater: false,
                climate: HydroClimate::default(),
                ..Site::default()
            })
        };
        let dr = Domain {
            kernel: &k,
            lineage: Lineage::of_world(13),
            bounds,
            outline: rectangle(bounds),
            wrap: None,
            spacing: 20_000.,
            detail: Detail::World,
            adaptive: 4,
            scale: crate::scale::ScaleContext::from_lengths(bounds, 20_000., 4, false, false),
            sample: Box::new(sample_r),
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            presences: Default::default(),
            protected: vec![],
        };
        let mr = crate::hydrology::mesh::Mesh::sample(&dr, 13).unwrap();
        let flooded_r: Vec<usize> = (0..mr.points.len())
            .filter(|&i| mr.points[i][0] < 75_000. && mr.sites[i].height < 100.)
            .collect();
        let bed_r: &CoastDistance<'_> = &|p| Ok(ridge_bowl(p));
        let g_r = mr
            .lake_outline(&dr, &flooded_r, 100., bed_r)
            .unwrap()
            .unwrap();
        // Every shoreline vertex must sit close to the true elevation contour `ridge_bowl == 100`.
        let max_err = polygons(&g_r)
            .into_iter()
            .flatten()
            .flatten()
            .map(|p| (ridge_bowl(xy(*p)) - 100.).abs())
            .fold(0_f64, f64::max);
        assert!(
            max_err < 12.,
            "lake shoreline should follow elevation contour near 100 m despite deep neighbor valley, max error {max_err:.2} m"
        );
        // Must not include a disconnected puddle in the eastern valley (x > 78 km).
        let b_r = k.bounds(&g_r).unwrap();
        assert!(
            b_r.2 < 78_000.,
            "far-side valley puddle leaked into lake outline: max_x = {:.1}",
            b_r.2
        );
    }
}
