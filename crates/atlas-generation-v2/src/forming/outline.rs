//! A place's edge: where its arrival time meets the earliest of any other place's, or its
//! own at the moment it stopped — the zero line of their difference, interpolated between
//! the mesh's points. Neighbours read the same difference with opposite signs, so they
//! draw one line between them. The line is then moved by the world's warp and the place
//! cut to its part.
use super::grow::{Grown, NONE};
use super::lattice::Lattice;
use super::refine::AdaptivePlaces;
use super::*;
use crate::detail::DetailMap;
use crate::hydrology::{polygons_of, Outline};
use atlas_map::Bounds;

/// The least ring kept, as a share of a mesh square.
const SPECK: f64 = 0.01;
/// `g` without the holes and parts too small for a mesh of `mesh_m` to tell from a
/// point: what places formed on it and joined with other ground leave between them.
pub fn without_specks(g: Geometry, mesh_m: f64) -> Option<Geometry> {
    let least = SPECK * mesh_m * mesh_m;
    let ring = |r: &Vec<atlas_map::Position>| {
        let pts: Vec<Point> = r.iter().map(|&p| crate::spatial::xy(p)).collect();
        signed_area(&pts).abs() >= least
    };
    let keep = |poly: Vec<Vec<atlas_map::Position>>| -> Option<Vec<Vec<atlas_map::Position>>> {
        let mut rings = poly.into_iter();
        let shell = rings.next().filter(ring)?;
        Some(std::iter::once(shell).chain(rings.filter(ring)).collect())
    };
    match g {
        Geometry::Polygon { coordinates } => {
            keep(coordinates).map(|coordinates| Geometry::Polygon { coordinates })
        }
        Geometry::MultiPolygon { coordinates } => {
            let polys: Vec<_> = coordinates.into_iter().filter_map(keep).collect();
            (!polys.is_empty()).then_some(Geometry::MultiPolygon { coordinates: polys })
        }
        other => Some(other),
    }
}
/// Twice the area a ring encloses, anticlockwise positive.
pub(super) fn signed_area(ring: &[Point]) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.
}
/// How far the warp's hold reaches in from a part's edge, in its own pulls.
const HOLD_REACH: f64 = 2.;
/// Vertices an edge is laid with for the warp, in each mesh step.
const WARP_VERTICES: f64 = 4.;
/// The largest arrival difference read, in mesh steps: beyond it a point is wholly one
/// place's or not.
const READ_STEPS: f64 = 4.;

pub(super) fn places<'a, S>(
    k: &dyn SpatialKernel,
    part: &Geometry,
    mesh: &'a Lattice,
    (grown, samples): (&'a Grown, &'a [Option<S>]),
    (style, seed_favour): (&'a Style<'a, S>, Option<SeedFavour<'a, S>>),
    fields: &'a Fields,
) -> Result<Vec<Place>, String> {
    let held = Held::of(mesh, grown, style.extent);
    let margins: Vec<f64> = (0..mesh.len())
        .map(|i| {
            grown
                .place_at(i)
                .map_or(0., |p| value(mesh, grown, held.stop[p as usize], p, i))
        })
        .collect();
    let adaptive = style.detail.filter(|d| d.max_octaves() > 0).map(|dm| {
        AdaptivePlaces::new(
            mesh,
            grown,
            samples,
            style,
            seed_favour,
            dm,
            &margins,
            &held.stop,
        )
    });
    let mut tracer = Tracer {
        mesh,
        grown,
        fields,
        detail: style.detail.filter(|d| d.max_octaves() > 0),
        adaptive,
        margins: &margins,
        values: vec![0.; mesh.len()],
        stamp: vec![NONE; mesh.len()],
    };
    let part_mask = k.prepare_area(part)?;
    let mut out: Vec<Place> = vec![];
    let mut index: Vec<Option<usize>> = vec![None; grown.sources.len()];
    for p in held.live() {
        let rings = tracer.trace(p, held.boxes[p as usize], held.stop[p as usize])?;
        let Some(g) = valid(k, rings)? else {
            continue;
        };
        let Some(g) = part_mask
            .intersection(&g)?
            .and_then(atlas_map::regions::polygon)
        else {
            continue;
        };
        let km2 = k.area(&g)? / 1e6;
        if km2 <= 0. {
            continue;
        }
        let src = &grown.sources[p as usize];
        index[p as usize] = Some(out.len());
        out.push(Place {
            geometry: g,
            km2,
            seed: src.at,
            cause: src.cause,
            key: src.key,
            neighbours: vec![],
        });
    }
    for m in &grown.meetings {
        if let (Some(i), Some(j)) = (index[m.a as usize], index[m.b as usize]) {
            out[i].neighbours.push((j, m.steps));
            out[j].neighbours.push((i, m.steps));
        }
    }
    Ok(out)
}

/// A place's rings as a valid area. Where a ring crosses itself or another — where the
/// edges of several places meet in one square or the warp pinches a narrow neck — the
/// area is rebuilt from the rings' lines, noded where they cross: the ground inside an
/// odd number of the rings, as a ring's inside is read.
pub(super) fn valid(
    k: &dyn SpatialKernel,
    rings: Vec<Vec<Point>>,
) -> Result<Option<Geometry>, String> {
    if rings.is_empty() {
        return Ok(None);
    }
    if let Some(g) = polygons_of(rings.clone()).and_then(|g| k.canonical(&g).ok()) {
        return Ok(Some(g));
    }
    let lines = Geometry::MultiLineString {
        coordinates: rings
            .iter()
            .map(|r| {
                r.iter()
                    .chain(r.first())
                    .map(|&p| atlas_map::Position::XY(p))
                    .collect()
            })
            .collect(),
    };
    let Some(noded) = k.node_lines(&lines)? else {
        return Ok(None);
    };
    let faces = k.polygonize(&noded)?;
    let points = k.interiors(&faces)?;
    let kept: Vec<Geometry> = faces
        .into_iter()
        .zip(points)
        .filter(|(_, p)| odd(&rings, crate::spatial::xy(*p)))
        .map(|(f, _)| f)
        .collect();
    if kept.is_empty() {
        return Ok(None);
    }
    k.union_all(&kept)
}
/// Whether `p` lies inside an odd number of `rings`.
fn odd(rings: &[Vec<Point>], p: Point) -> bool {
    let mut inside = false;
    for ring in rings {
        for (i, &a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
            {
                inside = !inside;
            }
        }
    }
    inside
}
/// What each place holds: the box of mesh points it holds and the moment it stopped.
struct Held {
    boxes: Vec<[i64; 4]>,
    stop: Vec<f64>,
}
impl Held {
    fn of(mesh: &Lattice, grown: &Grown, extent: Extent) -> Self {
        let n = grown.sources.len();
        let budget = matches!(extent, Extent::Budget);
        let mut stop = vec![if budget { 0. } else { f64::INFINITY }; n];
        if budget {
            for (s, &p) in grown.place_of.iter().enumerate() {
                stop[p as usize] = stop[p as usize].max(grown.stop[s]);
            }
        }
        let mut boxes = vec![[i64::MAX, i64::MAX, i64::MIN, i64::MIN]; n];
        for i in 0..mesh.len() {
            if let Some(p) = grown.place_at(i) {
                let (x, y) = ((i % mesh.nx) as i64, (i / mesh.nx) as i64);
                let b = &mut boxes[p as usize];
                *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            }
        }
        Self { boxes, stop }
    }
    /// The places that hold ground, in the order of their sources.
    fn live(&self) -> Vec<u32> {
        (0..self.boxes.len() as u32)
            .filter(|&p| self.boxes[p as usize][0] != i64::MAX)
            .collect()
    }
}

/// Traces one place at a time over the mesh.
struct Tracer<'a, S> {
    mesh: &'a Lattice,
    grown: &'a Grown,
    fields: &'a Fields,
    detail: Option<&'a DetailMap>,
    adaptive: Option<AdaptivePlaces<'a, S>>,
    /// Each held point's holder's reading there: how surely it holds it.
    margins: &'a [f64],
    values: Vec<f64>,
    /// The last place each square was traced for.
    stamp: Vec<u32>,
}
impl<S> Tracer<'_, S> {
    /// Place `p`'s outline, warped: the squares around the points it holds, within its
    /// box. Between two holders the edge crosses where each one's hold on its own point
    /// gives out, the same reading whichever of them traces it, so they draw one line;
    /// toward unheld ground, where the place's own arrival reaches its stop.
    fn trace(&mut self, p: u32, bounds: [i64; 4], stop: f64) -> Result<Vec<Vec<Point>>, String> {
        let mesh = self.mesh;
        let [x0, y0, x1, y1] = bounds;
        let mut held = vec![];
        for y in (y0 - 1).max(0)..=(y1 + 1).min(mesh.ny as i64 - 1) {
            for x in (x0 - 1).max(0)..=(x1 + 1).min(mesh.nx as i64 - 1) {
                let Some(i) = mesh.at(x, y) else { continue };
                self.values[i] = match self.grown.place_at(i) {
                    Some(q) if q == p => {
                        held.push(i);
                        self.margins[i]
                    }
                    Some(_) => -self.margins[i],
                    None => value(mesh, self.grown, stop, p, i),
                };
            }
        }
        let mut outline = Outline::default();
        let grown = self.grown;
        let owner = |i: usize| grown.place_at(i);
        for i in held {
            let (x, y) = ((i % mesh.nx) as i64, (i / mesh.nx) as i64);
            for (dx, dy) in [(0, 0), (-1, 0), (0, -1), (-1, -1)] {
                let Some(q) = mesh.at(x + dx, y + dy).filter(|&q| self.stamp[q] != p) else {
                    continue;
                };
                self.stamp[q] = p;
                if let Some(adaptive) = self.adaptive.as_mut() {
                    adaptive.emit_square(p, q, &self.values, &mut outline)?;
                } else {
                    square(mesh, &self.values, &owner, q, &mut outline);
                }
            }
        }
        // A ring smaller than the mesh can tell from a point is where three places meet
        // within one square, not ground of its own.
        let finest = self.detail.map_or(mesh.step, DetailMap::finest_m);
        let least = SPECK * finest * finest;
        let rings: Vec<Vec<Point>> = outline
            .rings()?
            .into_iter()
            .filter(|r| signed_area(r).abs() >= least)
            .map(|r| warped(mesh, self.fields, self.detail, &r))
            .collect();
        Ok(rings)
    }
}

/// Place `p`'s reading at point `i`: how much sooner it arrived than the earliest other
/// place that could take the point, or than its own stop; positive where it holds the
/// point.
pub(super) fn place_value(mesh: &Lattice, grown: &Grown, stop: f64, p: u32, i: usize) -> f64 {
    value(mesh, grown, stop, p, i)
}

fn value(mesh: &Lattice, grown: &Grown, stop: f64, p: u32, i: usize) -> f64 {
    let limit = READ_STEPS * mesh.step;
    let floor = 1e-3 * mesh.step;
    let mut own = f64::INFINITY;
    let mut other = f64::INFINITY;
    for &(t, s) in &grown.arrivals[i] {
        if grown.place_of[s as usize] == p {
            own = own.min(t);
        } else if t <= grown.stop[s as usize] {
            other = other.min(t);
        }
    }
    let read = if own.is_finite() {
        (stop.min(other) - own).clamp(-limit, limit)
    } else {
        -mesh.step
    };
    if grown.place_at(i) == Some(p) {
        read.max(floor)
    } else {
        read.min(-floor)
    }
}

/// The part of the mesh square with corner `q` where `values` is positive, as faces of
/// the outline: corners anticlockwise, the edge crossing each side where its two corners
/// differ, a square whose diagonal corners alone are inside parted by its middle.
pub(super) fn square(
    mesh: &Lattice,
    values: &[f64],
    owner: &dyn Fn(usize) -> Option<u32>,
    q: usize,
    outline: &mut Outline,
) {
    let (x, y) = ((q % mesh.nx) as i64, (q / mesh.nx) as i64);
    let (Some(a), Some(b), Some(c), Some(d)) = (
        mesh.at(x, y),
        mesh.at(x + 1, y),
        mesh.at(x + 1, y + 1),
        mesh.at(x, y + 1),
    ) else {
        return;
    };
    let ids = [a, b, c, d];
    let v = ids.map(|i| values[i]);
    let inside = v.map(|v| v > 0.);
    let count = inside.iter().filter(|&&i| i).count();
    if count == 0 {
        return;
    }
    let corner = |k: usize| mesh.points[ids[k]];
    let cross = |k: usize| crossing(mesh, values, ids[k], ids[(k + 1) % 4]);
    if count == 4 {
        outline.face(&[corner(0), corner(1), corner(2), corner(3)]);
        return;
    }
    // Where three or more holders meet in one square, each place's edge runs through the
    // square's middle, so they meet there and leave no ground between them.
    let mut holders = ids.map(owner);
    holders.sort();
    let meeting = holders.windows(2).filter(|w| w[0] != w[1]).count() >= 2;
    if meeting {
        outline.face(&through_middle(inside, &corner, &cross));
        return;
    }
    let diagonal = count == 2 && inside[0] == inside[2];
    if diagonal && v.iter().sum::<f64>() <= 0. {
        // Two corners apart: each its own corner of the square.
        for k in (0..4).filter(|&k| inside[k]) {
            outline.face(&[corner(k), cross(k), cross((k + 3) % 4)]);
        }
        return;
    }
    let mut ring = vec![];
    for k in 0..4 {
        if inside[k] {
            ring.push(corner(k));
        }
        if inside[k] != inside[(k + 1) % 4] {
            ring.push(cross(k));
        }
    }
    if ring.len() >= 3 {
        outline.face(&ring);
    }
}
/// The part of a square a place holds where three or more holders meet in it: its
/// corners, and from each crossing where it gives way, through the square's middle to the
/// crossing where it takes over again.
fn through_middle(
    inside: [bool; 4],
    corner: &dyn Fn(usize) -> Point,
    cross: &dyn Fn(usize) -> Point,
) -> Vec<Point> {
    let middle = (0..4)
        .map(corner)
        .fold([0., 0.], |m, p| [m[0] + p[0] / 4., m[1] + p[1] / 4.]);
    let mut ring = vec![];
    for k in 0..4 {
        if inside[k] {
            ring.push(corner(k));
        }
        if inside[k] != inside[(k + 1) % 4] {
            ring.push(cross(k));
            if inside[k] {
                ring.push(middle);
            }
        }
    }
    ring
}
/// Where the reading crosses nought between points `a` and `b`, worked from the lower
/// numbered point so the two places either side find the same vertex.
fn crossing(mesh: &Lattice, values: &[f64], a: usize, b: usize) -> Point {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let (vl, vh) = (values[lo], values[hi]);
    let t = (vl / (vl - vh)).clamp(1e-5, 1. - 1e-5);
    let (p, q) = (mesh.points[lo], mesh.points[hi]);
    [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]
}

/// A ring laid with vertices a quarter step apart and moved by the world's warp, held
/// still near the part's edge. Each side is laid from its lower end, so two places that
/// share it lay and move the same vertices.
fn warped(
    mesh: &Lattice,
    fields: &Fields,
    detail: Option<&DetailMap>,
    ring: &[Point],
) -> Vec<Point> {
    let Some((warp, pull)) = fields.warp.as_ref() else {
        return ring.to_vec();
    };
    let mut out = vec![];
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let forward = (a[0], a[1]) <= (b[0], b[1]);
        let (lo, hi) = if forward { (a, b) } else { (b, a) };
        let seg_b = Bounds(
            lo[0].min(hi[0]),
            lo[1].min(hi[1]),
            lo[0].max(hi[0]),
            lo[1].max(hi[1]),
        );
        let local_step = detail.map_or(mesh.step, |d| d.finest_in(seg_b).min(mesh.step));
        let gap = (local_step / WARP_VERTICES).max(1e-3);
        let n = ((hi[0] - lo[0]).hypot(hi[1] - lo[1]) / gap).ceil().max(1.) as usize;
        let mut side: Vec<Point> = (0..=n)
            .map(|s| {
                let t = s as f64 / n as f64;
                [lo[0] + t * (hi[0] - lo[0]), lo[1] + t * (hi[1] - lo[1])]
            })
            .collect();
        if !forward {
            side.reverse();
        }
        side.pop();
        out.extend(
            side.into_iter()
                .map(|p| warp_point(mesh, warp, *pull, fields.fine_warp.as_ref(), detail, p)),
        );
    }
    out
}

fn warp_point(
    mesh: &Lattice,
    warp: &Warp,
    pull: f64,
    fine_warp: Option<&(Warp, f64)>,
    detail: Option<&DetailMap>,
    p: Point,
) -> Point {
    let hold = mesh.hold(p, HOLD_REACH * pull);
    let [mut de, mut dn] = warp.pull(p).map(|v| hold * pull * v);
    if let (Some((fw, fp)), Some(d)) = (fine_warp, detail) {
        let ratio = (d.at(p) / mesh.step.max(1e-3)).clamp(0., 1.);
        let share = (1. - ratio).clamp(0., 1.);
        if share > 0. {
            let [fe, fn_] = fw.pull(p);
            let scale = hold * (*fp) * share;
            de += scale * fe;
            dn += scale * fn_;
        }
    }
    [p[0] + de, p[1] + dn]
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A ring that crosses itself, a bow tie, is rebuilt as its two lobes: the ground
    /// inside it once, valid, and no more nor less.
    #[test]
    fn a_ring_crossing_itself_is_rebuilt_as_the_ground_it_holds() {
        let k = atlas_spatial::geometry::NativeGeos::new(0.02).unwrap();
        let bowtie = vec![[0., 0.], [10., 10.], [10., 0.], [0., 10.]];
        let g = valid(&k, vec![bowtie]).unwrap().unwrap();
        assert!(
            (k.area(&g).unwrap() - 50.).abs() < 0.5,
            "{}",
            k.area(&g).unwrap()
        );
    }
}
