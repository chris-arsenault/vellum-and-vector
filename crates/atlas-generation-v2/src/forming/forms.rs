//! The forms a place takes from the feature that causes it. A process names the form its
//! cause gives a place and the measures that set it; the form builds the place's ground
//! from the earlier feature's own geometry, and the world's noise moves its edge.
//!
//! - `corridor`: about a line, as wide at each point as the process says — a river's
//!   plain, a fault's ore belt, a placer's gravels.
//! - `around` and `shore`: about an area's edge — a volcano's field with its ground, a
//!   coast's storm band inside the land.
//! - `halo`: about a point, as far in each direction as the process says — a spring's wet
//!   ground, a lair's country.
//! - `level`: the ground of an area where a field stands above or below a level — a
//!   basin's floor below its old shore, a range's ground above the treeline.
//! - `reach`: along a line network from a point, down or up it — the reaches below a
//!   goldfield.
//! - `plume`: carried along a field from sources, spreading as it goes — dust downwind,
//!   ash, a current's bank.
//! - `form` (growth): fronts from seeds over favoured ground, where spread itself sets the
//!   shape.
//!
//! Forms return ground; a process clips, joins and takes ground away with the kernel.
use super::lattice::Lattice;
use super::outline::{signed_area, square, valid};
use super::refine::AdaptiveLevel;
use super::*;
use crate::detail::DetailMap;
use crate::hydrology::Outline;
use atlas_map::{spatial::Overlay, Bounds, Position};

/// Swells in a form's edge noise: four, each half as broad and strong as the last.
const EDGE_SWELLS: usize = 4;
/// The narrowest a corridor or halo is made by its noise, as a share of what its
/// process asked: the noise moves an edge, it never closes a place.
const LEAST_SHARE: f64 = 0.25;
/// Sides on a rounded cap/join polygon built directly in Rust: radial error is
/// `1 - cos(pi/16) < 2%`, matching the old 1/50 scallop target without per-sample GEOS
/// buffer calls.
const CAP_SIDES: usize = 16;
/// Corner cosine below which a path vertex is always sampled so sharp corners and
/// headlands keep their tip.
const SHARP_CORNER_DOT: f64 = 0.85;
/// The share of a corridor's width by which a bend in its path may be straightened: the
/// share by which a buffer simplifies its line in GEOS.
const SPINE_SHARE: f64 = 0.01;
/// The most a corridor's width may change over one step between its samples, as a share
/// of the step: where it changes faster, or the corridor ends, samples close in.
const WIDTH_SLOPE: f64 = 0.5;
/// Rays a halo is drawn with.
const HALO_RAYS: usize = 72;

/// How the world's noise moves a form's edge: up to `pull_m` either way over swells of
/// `scale_m`, the same field wherever it is read, so two places read alike where they
/// meet; and the map's terrain reading `mesh_m` the edge is drawn at, below a quarter of
/// which a form draws no ground.
#[derive(Clone, Copy, Debug)]
pub struct Edge<'a> {
    pub seed: u64,
    pub purpose: &'a str,
    pub pull_m: f64,
    pub scale_m: f64,
    pub mesh_m: f64,
    pub detail: Option<&'a DetailMap>,
}
/// How far the world's noise moves an edge on a map, in the map's terrain readings, and
/// the breadth of its swells: enough that an edge never reads as drawn with a compass,
/// little enough that it stays on the feature that made it.
const MAP_EDGE_PULL: f64 = 1.5;
const MAP_EDGE_SCALE: f64 = 6.;
/// The same for one body, as shares of its half-width.
const BODY_EDGE_PULL: f64 = 0.14;
const BODY_EDGE_SCALE: f64 = 0.6;
impl<'a> Edge<'a> {
    /// The world's edge noise for `purpose` on a map whose terrain reading is `mesh_m`.
    pub fn of_map(seed: u64, purpose: &'a str, mesh_m: f64) -> Self {
        Self {
            seed,
            purpose,
            pull_m: MAP_EDGE_PULL * mesh_m,
            scale_m: MAP_EDGE_SCALE * mesh_m,
            mesh_m,
            detail: None,
        }
    }
    /// The world's edge noise for one body `half_width_m` to each side, drawn every `grain_m`:
    /// its swells belong to the body, so it keeps its outline whichever map first shapes it.
    pub fn of_body(seed: u64, purpose: &'a str, half_width_m: f64, grain_m: f64) -> Self {
        Self {
            seed,
            purpose,
            pull_m: BODY_EDGE_PULL * half_width_m,
            scale_m: BODY_EDGE_SCALE * half_width_m,
            mesh_m: grain_m,
            detail: None,
        }
    }
    /// The world's adaptive edge noise for `purpose` guided by `detail`.
    pub fn of_detail(seed: u64, purpose: &'a str, detail: &'a DetailMap) -> Self {
        let base_m = detail.base_m();
        Self {
            seed,
            purpose,
            pull_m: MAP_EDGE_PULL * base_m,
            scale_m: MAP_EDGE_SCALE * base_m,
            mesh_m: base_m,
            detail: Some(detail),
        }
    }
    /// Unwarped contour/form edge guided by `detail`.
    pub fn still_detail(seed: u64, purpose: &'a str, detail: &'a DetailMap) -> Self {
        Self {
            seed,
            purpose,
            pull_m: 0.,
            scale_m: 0.,
            mesh_m: detail.base_m(),
            detail: Some(detail),
        }
    }
    /// Unwarped contour/form edge at uniform `mesh_m`.
    pub fn still(seed: u64, purpose: &'a str, mesh_m: f64) -> Self {
        Self {
            seed,
            purpose,
            pull_m: 0.,
            scale_m: 0.,
            mesh_m,
            detail: None,
        }
    }
    pub(crate) fn local_mesh_m(&self, p: Point) -> f64 {
        self.detail
            .map_or(self.mesh_m, |d| d.at(p).min(self.mesh_m))
    }
    /// The narrowest ground a form draws at `p`: a quarter of the local reading.
    fn finest_at(&self, p: Point) -> f64 {
        0.25 * self.local_mesh_m(p)
    }
    fn noise(&self) -> Option<Noise> {
        (self.pull_m > 0. && self.scale_m > 0.).then(|| {
            Noise::new(
                Chance::for_seed(self.seed, self.purpose),
                self.scale_m,
                EDGE_SWELLS,
            )
        })
    }
    fn fine_noise(&self) -> Option<Noise> {
        let dm = self.detail.filter(|d| d.max_octaves() > 0)?;
        (self.pull_m > 0. && self.mesh_m > 0.).then(|| {
            Noise::new(
                Chance::for_seed(self.seed, self.purpose).nth(7),
                self.mesh_m,
                (dm.max_octaves() as usize).clamp(1, EDGE_SWELLS),
            )
        })
    }
    /// Metres the noise moves an edge at `p`, outward positive.
    fn shift(&self, noise: Option<&Noise>, fine: Option<&Noise>, p: Point) -> f64 {
        let Some(dm) = self.detail else {
            return noise.map_or(0., |n| self.pull_m * n.signed(p));
        };
        let ratio = (dm.at(p) / dm.base_m().max(1e-3)).clamp(1. / 32., 1.);
        let local_pull = self.pull_m * ratio;
        let share = (1. - ratio).clamp(0., 1.);
        let coarse_v = noise.map_or(0., |n| n.signed(p));
        let fine_v = fine.map_or(coarse_v, |fn_| fn_.signed(p));
        local_pull * ((1. - 0.55 * share) * coarse_v + 0.55 * share * fine_v)
    }
}

struct CorridorSampler<'a> {
    width: &'a dyn Fn(Point, f64) -> f64,
    edge: &'a Edge<'a>,
}
struct CorridorWalk<'a> {
    next_at: f64,
    run: Vec<(Point, f64)>,
    pieces: &'a mut Vec<Geometry>,
}
/// A stretch of a corridor's path between two of the points it is walked through: its
/// ends, its length, and the metres along the whole path at each end.
struct Stretch {
    a: Point,
    b: Point,
    length: f64,
    along: [f64; 2],
}
impl CorridorSampler<'_> {
    fn radius(&self, p: Point, along: f64) -> Option<f64> {
        let asked = (self.width)(p, along);
        (asked >= self.edge.finest_at(p)).then_some(asked)
    }
    /// The pieces of the corridor about one path: quads between samples, wedges at its
    /// bends and caps at its ends, walked through the points `spine` keeps.
    fn path(&self, pts: &[Point], pieces: &mut Vec<Geometry>) {
        if pts.len() == 1 {
            if let Some(r) = self.radius(pts[0], 0.) {
                pieces.push(disc_poly(pts[0], r));
            }
            return;
        }
        let mut along = Vec::with_capacity(pts.len());
        let mut total = 0.;
        for (i, &p) in pts.iter().enumerate() {
            if i > 0 {
                total += dist(pts[i - 1], p);
            }
            along.push(total);
        }
        let asked: Vec<f64> = pts
            .iter()
            .zip(&along)
            .map(|(&p, &a)| (self.width)(p, a))
            .collect();
        let kept = spine(pts, &asked);
        let mut walk = CorridorWalk {
            next_at: 0.,
            run: vec![],
            pieces,
        };
        let mut walked = 0.;
        let mut prev_dir: Option<Point> = None;
        for w in kept.windows(2) {
            let (a, b) = (pts[w[0]], pts[w[1]]);
            let length = dist(a, b);
            if length <= 0. {
                continue;
            }
            let dir = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
            if prev_dir.is_some_and(|pd| pd[0] * dir[0] + pd[1] * dir[1] < SHARP_CORNER_DOT) {
                walk.next_at = walk.next_at.min(walked);
            }
            let stretch = Stretch {
                a,
                b,
                length,
                along: [along[w[0]], along[w[1]]],
            };
            self.segment(&stretch, walked, &mut walk);
            walked += length;
            prev_dir = Some(dir);
        }
        if walk.run.len() == 1 {
            if let Some(&end) = pts.last() {
                if let Some(r) = self.radius(end, total) {
                    if dist(walk.run[0].0, end) > 1e-6 {
                        walk.run.push((end, r));
                    }
                }
            }
        }
        flush_corridor_run(&mut walk.run, walk.pieces);
    }
    /// Samples `s`, which starts `walked` metres into the walk. Its sides run straight
    /// between samples, so a sample stands every half the corridor's width where the width
    /// holds, and closer, down to the finest ground the edge draws, where the width
    /// changes by more than `WIDTH_SLOPE` of the step or the corridor ends.
    fn segment(&self, s: &Stretch, walked: f64, walk: &mut CorridorWalk<'_>) {
        let (dx, dy) = (s.b[0] - s.a[0], s.b[1] - s.a[1]);
        let at = |t: f64| {
            let f = t / s.length;
            (
                [s.a[0] + f * dx, s.a[1] + f * dy],
                s.along[0] + f * (s.along[1] - s.along[0]),
            )
        };
        while walk.next_at < walked + s.length {
            let t = (walk.next_at - walked).clamp(0., s.length);
            let (p, along) = at(t);
            let finest = self.edge.finest_at(p);
            let Some(r) = self.radius(p, along) else {
                flush_corridor_run(&mut walk.run, walk.pieces);
                walk.next_at += finest.max(s.length / 16.).max(1.);
                continue;
            };
            walk.run.push((p, r));
            let mut step = (r * 0.5).max(finest);
            while step > finest {
                let ahead = (t + step).min(s.length);
                if ahead <= t {
                    break;
                }
                let (q, q_along) = at(ahead);
                let holds = self
                    .radius(q, q_along)
                    .is_some_and(|rq| (rq - r).abs() <= WIDTH_SLOPE * (ahead - t));
                if holds {
                    break;
                }
                step = (step * 0.5).max(finest);
            }
            walk.next_at += step;
        }
    }
}

/// The points of a path a corridor is walked through, as indices into `pts`: a bend
/// stays where the path strays from the chord across it by more than
/// `SPINE_SHARE` of the narrowest width asked over that stretch. The corridor's side is
/// that far from the path, so a smaller bend moves it by no more than that share, while
/// walking every small bend of a wide corridor overlays thousands of pieces each as wide
/// as the corridor.
fn spine(pts: &[Point], asked: &[f64]) -> Vec<usize> {
    let last = pts.len() - 1;
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[last] = true;
    let mut open = vec![(0, last)];
    while let Some((i, j)) = open.pop() {
        if j <= i + 1 {
            continue;
        }
        let narrowest = asked[i..=j].iter().copied().fold(f64::INFINITY, f64::min);
        let tolerance = SPINE_SHARE * narrowest.max(0.);
        let (mut far, mut far_at) = (-1., i);
        for (m, &p) in pts.iter().enumerate().take(j).skip(i + 1) {
            let d = segment_distance(p, pts[i], pts[j]);
            if d > far {
                (far, far_at) = (d, m);
            }
        }
        if far > tolerance {
            keep[far_at] = true;
            open.push((i, far_at));
            open.push((far_at, j));
        }
    }
    (0..pts.len()).filter(|&i| keep[i]).collect()
}

/// Metres from `p` to the segment `a`–`b`.
fn segment_distance(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let span = dx * dx + dy * dy;
    let t = if span > 0. {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / span).clamp(0., 1.)
    } else {
        0.
    };
    dist(p, [a[0] + t * dx, a[1] + t * dy])
}

/// The ground about `line`: at each point of it, as far either side as `width` says —
/// given the point and the metres along its path — its edge moved by the world's warp.
pub fn corridor(
    k: &dyn SpatialKernel,
    line: &Geometry,
    width: &dyn Fn(Point, f64) -> f64,
    edge: &Edge<'_>,
) -> Result<Option<Geometry>, String> {
    let sampler = CorridorSampler { width, edge };
    let mut pieces = vec![];
    for path in crate::spatial::trace_paths(line) {
        let pts: Vec<Point> = path.into_iter().map(crate::spatial::xy).collect();
        sampler.path(&pts, &mut pieces);
    }
    let Some(ground) = union(k, &pieces)? else {
        return Ok(None);
    };
    if edge.pull_m <= 0. || edge.scale_m <= 0. {
        return Ok(Some(ground));
    }
    let rings: Vec<Vec<Point>> = rings_of(&ground)
        .iter()
        .map(|ring| warp_ring(ring, edge, edge.mesh_m))
        .collect();
    valid(k, rings)
}

/// The ground about the one path `line`, its width told by the share of the path passed —
/// nought where it starts, one where it ends — rather than by the metres along it.
pub fn corridor_by_share(
    k: &dyn SpatialKernel,
    line: &Geometry,
    width: &dyn Fn(f64) -> f64,
    edge: &Edge<'_>,
) -> Result<Option<Geometry>, String> {
    let length_m = k.length(line)?;
    corridor(
        k,
        line,
        &|_, along_m| width((along_m / length_m).min(1.)),
        edge,
    )
}

/// Every ring of a polygon or multipolygon without its closing point, each outer ring
/// anticlockwise and each hole clockwise, as `valid` reads them.
fn rings_of(g: &Geometry) -> Vec<Vec<Point>> {
    let polygons: Vec<&atlas_map::Polygon> = match g {
        Geometry::Polygon { coordinates } => vec![coordinates],
        Geometry::MultiPolygon { coordinates } => coordinates.iter().collect(),
        _ => vec![],
    };
    let mut rings = vec![];
    for polygon in polygons {
        for (i, ring) in polygon.iter().enumerate() {
            let mut pts: Vec<Point> = ring.iter().copied().map(crate::spatial::xy).collect();
            if pts.len() > 1 && pts.first() == pts.last() {
                pts.pop();
            }
            if pts.len() < 3 {
                continue;
            }
            if (signed_area(&pts) > 0.) != (i == 0) {
                pts.reverse();
            }
            rings.push(pts);
        }
    }
    rings
}

fn flush_corridor_run(run: &mut Vec<(Point, f64)>, pieces: &mut Vec<Geometry>) {
    if run.is_empty() {
        return;
    }
    if run.len() == 1 {
        pieces.push(disc_poly(run[0].0, run[0].1));
        run.clear();
        return;
    }
    let mut first_normal: Option<(Point, f64, Point)> = None;
    let mut prev_dir: Option<(Point, Point)> = None;
    let mut last_normal: Option<(Point, f64, Point)> = None;
    for w in run.windows(2) {
        let ((a, ra), (b, rb)) = (w[0], w[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len <= 1e-9 {
            continue;
        }
        let dir = [dx / len, dy / len];
        let n = [-dir[1], dir[0]];
        if first_normal.is_none() {
            first_normal = Some((a, ra, n));
        }
        if let Some((pdir, pn)) = prev_dir {
            let dot = pdir[0] * dir[0] + pdir[1] * dir[1];
            let cross = pdir[0] * dir[1] - pdir[1] * dir[0];
            if dot < -0.999 {
                pieces.push(disc_poly(a, ra));
            } else if cross > 1e-9 {
                // Left turn (CCW): outer bend sweeps CCW from -pn to -n.
                let angle = cross.atan2(dot);
                pieces.push(bend_wedge(a, ra, [-pn[0], -pn[1]], [-n[0], -n[1]], angle));
            } else if cross < -1e-9 {
                // Right turn (CW): outer bend sweeps CCW from +n to +pn.
                let angle = (-cross).atan2(dot);
                pieces.push(bend_wedge(a, ra, n, pn, angle));
            }
        }
        pieces.push(tapered_quad(a, ra, b, rb, n));
        prev_dir = Some((dir, n));
        last_normal = Some((b, rb, n));
    }
    if let (Some((a0, r0, n0)), Some((ak, rk, nk))) = (first_normal, last_normal) {
        pieces.push(semicircle_cap(a0, r0, n0));
        pieces.push(semicircle_cap(ak, rk, [-nk[0], -nk[1]]));
    } else {
        pieces.push(disc_poly(run[0].0, run[0].1));
    }
    run.clear();
}

fn tapered_quad(a: Point, ra: f64, b: Point, rb: f64, n: Point) -> Geometry {
    let v0 = Position::XY([a[0] + ra * n[0], a[1] + ra * n[1]]);
    let va = Position::XY(a);
    let v1 = Position::XY([a[0] - ra * n[0], a[1] - ra * n[1]]);
    let v2 = Position::XY([b[0] - rb * n[0], b[1] - rb * n[1]]);
    let vb = Position::XY(b);
    let v3 = Position::XY([b[0] + rb * n[0], b[1] + rb * n[1]]);
    Geometry::Polygon {
        coordinates: vec![vec![v0, va, v1, v2, vb, v3, v0]],
    }
}

/// Watertight CCW circular-arc sector bridging the outer corner `c + r * start_n` to
/// `c + r * end_n` across `angle` radians (`0 < angle < pi`). Intermediate arc vertices
/// use the circumscribed radius so no chord ever undercuts `r`.
fn bend_wedge(c: Point, r: f64, start_n: Point, end_n: Point, angle: f64) -> Geometry {
    let step_angle = std::f64::consts::TAU / CAP_SIDES as f64;
    let steps = (angle / step_angle).ceil().max(1.) as usize;
    let r_mid = r / (0.5 * angle / steps as f64).cos().max(0.5);
    let base = start_n[1].atan2(start_n[0]);
    let mut ring = Vec::with_capacity(steps + 3);
    ring.push(Position::XY(c));
    ring.push(Position::XY([c[0] + r * start_n[0], c[1] + r * start_n[1]]));
    for i in 1..steps {
        let a = base + angle * (i as f64 / steps as f64);
        ring.push(Position::XY([
            c[0] + r_mid * a.cos(),
            c[1] + r_mid * a.sin(),
        ]));
    }
    ring.push(Position::XY([c[0] + r * end_n[0], c[1] + r * end_n[1]]));
    ring.push(ring[0]);
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}

/// Watertight CCW semicircular endcap sweeping `pi` radians from `c + r * start_n` to
/// `c - r * start_n`, sharing its exact diameter chord with the adjacent `tapered_quad`.
fn semicircle_cap(c: Point, r: f64, start_n: Point) -> Geometry {
    let half_sides = (CAP_SIDES / 2).max(4);
    let r_mid = r
        / (0.5 * std::f64::consts::PI / half_sides as f64)
            .cos()
            .max(0.5);
    let base = start_n[1].atan2(start_n[0]);
    let mut ring = Vec::with_capacity(half_sides + 3);
    ring.push(Position::XY(c));
    ring.push(Position::XY([c[0] + r * start_n[0], c[1] + r * start_n[1]]));
    for i in 1..half_sides {
        let a = base + std::f64::consts::PI * (i as f64 / half_sides as f64);
        ring.push(Position::XY([
            c[0] + r_mid * a.cos(),
            c[1] + r_mid * a.sin(),
        ]));
    }
    ring.push(Position::XY([c[0] - r * start_n[0], c[1] - r * start_n[1]]));
    ring.push(ring[0]);
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}

fn disc_poly(c: Point, r: f64) -> Geometry {
    let mut ring = Vec::with_capacity(CAP_SIDES + 1);
    for i in 0..CAP_SIDES {
        let a = std::f64::consts::TAU * i as f64 / CAP_SIDES as f64;
        ring.push(Position::XY([c[0] + r * a.cos(), c[1] + r * a.sin()]));
    }
    ring.push(ring[0]);
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}

/// An area and the ground about its edge, `width` out from it: a volcano's field with
/// the cone, a lake and its shore.
pub fn around(
    k: &dyn SpatialKernel,
    area: &Geometry,
    width: &dyn Fn(Point, f64) -> f64,
    edge: &Edge<'_>,
) -> Result<Option<Geometry>, String> {
    let Some(area) = atlas_map::regions::polygon(area.clone()) else {
        return Ok(None);
    };
    let Some(rim) = k.boundary(&area)? else {
        return Ok(None);
    };
    let band = corridor(k, &rim, width, edge)?;
    union(k, &[area].into_iter().chain(band).collect::<Vec<_>>())
}

/// The band along an area's edge `width` deep, inside it or outside it: the land's storm
/// coast, a forest's margin.
pub fn shore(
    k: &dyn SpatialKernel,
    area: &Geometry,
    width: &dyn Fn(Point, f64) -> f64,
    inside: bool,
    edge: &Edge<'_>,
) -> Result<Option<Geometry>, String> {
    let Some(area) = atlas_map::regions::polygon(area.clone()) else {
        return Ok(None);
    };
    let Some(rim) = k.boundary(&area)? else {
        return Ok(None);
    };
    let Some(band) = corridor(k, &rim, width, edge)? else {
        return Ok(None);
    };
    let op = if inside {
        Overlay::Intersection
    } else {
        Overlay::Difference
    };
    Ok(k.overlay(&band, &area, op)?
        .and_then(atlas_map::regions::polygon))
}

/// The ground about a point, out as far in each direction as `reach` says — given the
/// direction as a unit vector — its rim moved by the edge's noise. Every ray leaves the
/// point once, so the ground is never folded.
pub fn halo(
    k: &dyn SpatialKernel,
    at: Point,
    reach: &dyn Fn(Point) -> f64,
    edge: &Edge<'_>,
) -> Result<Option<Geometry>, String> {
    let noise = edge.noise();
    let fine = edge.fine_noise();
    let mult = (edge.mesh_m / edge.local_mesh_m(at).max(1e-3)).round() as usize;
    let rays = (HALO_RAYS * mult.clamp(1, 4)).min(HALO_RAYS * 4);
    let mut ring = vec![];
    for n in 0..rays {
        let a = std::f64::consts::TAU * n as f64 / rays as f64;
        let dir = [a.cos(), a.sin()];
        let asked = reach(dir);
        if asked <= 0. {
            continue;
        }
        let rim = [at[0] + dir[0] * asked, at[1] + dir[1] * asked];
        let r = (asked + edge.shift(noise.as_ref(), fine.as_ref(), rim)).max(LEAST_SHARE * asked);
        ring.push([at[0] + dir[0] * r, at[1] + dir[1] * r]);
    }
    if ring.len() < 3 {
        return Ok(None);
    }
    valid(k, vec![ring])
}

/// What the `level` form reads: the field's level, which side of it the place lies on,
/// and the spacing it is read at.
#[derive(Clone, Copy, Debug)]
pub struct Contour {
    pub level: f64,
    pub above: bool,
    pub mesh_m: f64,
}
/// The ground of `area` where `field` stands above (or below) the contour's level,
/// edged by the field's contour read every `mesh_m`, moved by the edge's noise.
pub fn level(
    k: &dyn SpatialKernel,
    area: &Geometry,
    field: &dyn Fn(Point) -> Result<f64, String>,
    contour: Contour,
    edge: &Edge<'_>,
) -> Result<Option<Geometry>, String> {
    let base_mesh = if contour.mesh_m > 0. {
        contour.mesh_m
    } else {
        edge.mesh_m
    };
    let jitter = Chance::for_seed(edge.seed, "forming lattice");
    let mesh = Lattice::laid(k, area, base_mesh, jitter)?;
    let sign = if contour.above { 1. } else { -1. };
    let mut values = vec![-1.; mesh.len()];
    for i in 0..mesh.len() {
        if mesh.active[i] {
            let v = sign * (field(mesh.points[i])? - contour.level);
            values[i] = if v == 0. { -f64::EPSILON } else { v };
        }
    }
    let mut outline = Outline::default();
    if let Some(dm) = edge.detail.filter(|d| d.max_octaves() > 0) {
        let mut adaptive = AdaptiveLevel::new(&mesh, &values, dm, field, (contour.level, sign));
        for q in 0..mesh.len() {
            adaptive.emit_square(q, &mut outline)?;
        }
    } else {
        let owner = |i: usize| (values[i] > 0.).then_some(0u32);
        for q in 0..mesh.len() {
            square(&mesh, &values, &owner, q, &mut outline);
        }
    }
    let rings: Vec<Vec<Point>> = outline
        .rings()?
        .into_iter()
        .map(|r| warp_ring(&r, edge, base_mesh))
        .collect();
    let Some(g) = valid(k, rings)? else {
        return Ok(None);
    };
    Ok(k.prepare_area(area)?
        .intersection(&g)?
        .and_then(atlas_map::regions::polygon))
}
/// The ground of `area` where `field` stands from `from` up to `to`, each bound optional:
/// a `level` above the one and below the other, as a hillside's belt between two heights.
pub fn band(
    k: &dyn SpatialKernel,
    area: &Geometry,
    field: &dyn Fn(Point) -> Result<f64, String>,
    [from, to]: [Option<f64>; 2],
    mesh_m: f64,
    edge: &Edge<'_>,
) -> Result<Option<Geometry>, String> {
    let bound = |at: Option<f64>, above: bool| -> Result<Option<Option<Geometry>>, String> {
        at.map(|level_m| {
            let contour = Contour {
                level: level_m,
                above,
                mesh_m,
            };
            level(k, area, field, contour, edge)
        })
        .transpose()
    };
    let lower = bound(from, true)?;
    let upper = bound(to, false)?;
    match (lower, upper) {
        (Some(None), _) | (_, Some(None)) => Ok(None),
        (Some(Some(a)), Some(Some(b))) => Ok(k
            .overlay(&a, &b, Overlay::Intersection)?
            .and_then(atlas_map::regions::polygon)),
        (Some(Some(g)), None) | (None, Some(Some(g))) => Ok(Some(g)),
        (None, None) => Ok(Some(area.clone())),
    }
}
/// A ring laid with vertices a quarter of `mesh_m` apart and moved by the world's warp,
/// its pull held to the slope that never folds an edge.
fn warp_ring(ring: &[Point], edge: &Edge<'_>, mesh_m: f64) -> Vec<Point> {
    if edge.pull_m <= 0. || edge.scale_m <= 0. {
        return ring.to_vec();
    }
    let chance = Chance::for_seed(edge.seed, edge.purpose);
    let swells = ((edge.scale_m / mesh_m).log2().floor() as i64 + 1).clamp(1, WARP_SWELLS) as usize;
    let warp = Warp::new([chance.nth(2), chance.nth(3)], edge.scale_m, swells);
    let pull = edge.pull_m.min(WARP_SLOPE * edge.scale_m);
    let mut out = vec![];
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let seg_b = Bounds(
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        );
        let local_m = edge
            .detail
            .map_or(mesh_m, |d| d.finest_in(seg_b).min(mesh_m));
        let gap = (local_m / 4.).max(1e-3);
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / gap).ceil().max(1.) as usize;
        for s in 0..n {
            let t = s as f64 / n as f64;
            let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
            let [de, dn] = warp.pull(p);
            out.push([p[0] + pull * de, p[1] + pull * dn]);
        }
    }
    out
}

/// A line network: each line runs one way and leads into the line `next[i]`, if any — a
/// river's reaches running downstream.
pub struct Network<'a> {
    pub lines: &'a [Vec<Point>],
    pub next: &'a [Option<usize>],
}
/// Which way a reach runs along a network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The one way the lines run: downstream.
    Down,
    /// Back up every line that leads in: upstream into each branch.
    Up,
}
/// The paths of `network` within `distance` metres of `from` along it, going `way`; none
/// where `from` lies further than `snap` metres from every line.
pub fn reach(
    net: &Network<'_>,
    from: Point,
    distance: f64,
    way: Way,
    snap: f64,
) -> Vec<Vec<Point>> {
    let Some((line, seg, at)) = nearest(net, from).filter(|n| dist(n.2, from) <= snap) else {
        return vec![];
    };
    let mut out = vec![];
    match way {
        Way::Down => {
            let mut path = vec![at];
            let mut left = distance;
            let (mut l, mut s) = (line, seg + 1);
            loop {
                let pts = &net.lines[l];
                while s < pts.len() && left > 0. {
                    left -= step_to(&mut path, pts[s], left);
                    s += 1;
                }
                match net.next[l] {
                    Some(n) if left > 0. => (l, s) = (n, 1),
                    _ => break,
                }
            }
            out.push(path);
        }
        Way::Up => {
            // Back from `at` along its line, then up each line leading in, each branch
            // with what distance is left to it.
            let mut queue = vec![(line, seg, at, distance)];
            while let Some((l, s, start, left)) = queue.pop() {
                let pts = &net.lines[l];
                let mut path = vec![start];
                let mut rest = left;
                let mut i = s as isize;
                while i >= 0 && rest > 0. {
                    rest -= step_to(&mut path, pts[i as usize], rest);
                    i -= 1;
                }
                out.push(path);
                if rest > 0. {
                    for (u, n) in net.next.iter().enumerate() {
                        if *n == Some(l) && !net.lines[u].is_empty() {
                            let end = net.lines[u].len() - 1;
                            queue.push((u, end, net.lines[u][end], rest));
                        }
                    }
                }
            }
        }
    }
    out.retain(|p| p.len() >= 2);
    out
}
/// Steps `path` toward `to` by at most `left` metres; the metres stepped.
fn step_to(path: &mut Vec<Point>, to: Point, left: f64) -> f64 {
    let from = *path.last().expect("a path starts somewhere");
    let d = dist(from, to);
    if d <= left {
        path.push(to);
        d
    } else {
        let t = left / d;
        path.push([
            from[0] + t * (to[0] - from[0]),
            from[1] + t * (to[1] - from[1]),
        ]);
        left
    }
}
/// The line, segment and point of `net` nearest `p`.
fn nearest(net: &Network<'_>, p: Point) -> Option<(usize, usize, Point)> {
    let mut best: Option<(f64, usize, usize, Point)> = None;
    for (l, pts) in net.lines.iter().enumerate() {
        for (s, w) in pts.windows(2).enumerate() {
            let q = closest(w[0], w[1], p);
            let d = dist(q, p);
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, l, s, q));
            }
        }
    }
    best.map(|b| (b.1, b.2, b.3))
}
fn closest(a: Point, b: Point, p: Point) -> Point {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0. {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    } else {
        0.
    };
    [a[0] + t * dx, a[1] + t * dy]
}
fn dist(a: Point, b: Point) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// How a plume carries: how far, in steps of how long, how wide at its source, and how
/// much wider for each metre it is carried.
#[derive(Clone, Copy, Debug)]
pub struct Carry {
    pub reach_m: f64,
    pub step_m: f64,
    pub width_m: f64,
    pub spread: f64,
}
/// What a field carries from `sources`: from each, the path along `flow` — a unit heading,
/// none where the field is still — for the carry's reach, as wide as it has spread by
/// then, its edge moved by the noise. Paths from neighbouring sources join.
pub fn plume(
    k: &dyn SpatialKernel,
    sources: &[Point],
    flow: &dyn Fn(Point) -> Result<Option<Point>, String>,
    carry: Carry,
    edge: &Edge<'_>,
) -> Result<Option<Geometry>, String> {
    let step = carry.step_m.max(1.);
    // The corridor's rounded endcap adds its tip radius beyond the path end, so stop the
    // centreline slightly shy of `reach_m` to keep the plume's reach true to `carry.reach_m`.
    let tip_r = carry.width_m + carry.spread * carry.reach_m;
    let run_m = (carry.reach_m - 0.5 * tip_r).max(0.5 * carry.reach_m);
    let mut paths = vec![];
    for &start in sources {
        let mut path = vec![start];
        let mut p = start;
        let mut gone = 0.;
        while gone < run_m {
            let Some(h) = flow(p)? else { break };
            let ds = step.min(run_m - gone);
            p = [p[0] + h[0] * ds, p[1] + h[1] * ds];
            gone += ds;
            path.push(p);
        }
        if path.len() >= 2 {
            paths.push(path.into_iter().map(Position::XY).collect::<Vec<_>>());
        }
    }
    if paths.is_empty() {
        return Ok(None);
    }
    let lines = Geometry::MultiLineString { coordinates: paths };
    let width = |_: Point, along: f64| carry.width_m + carry.spread * along;
    corridor(k, &lines, &width, edge)
}

fn union(k: &dyn SpatialKernel, shapes: &[Geometry]) -> Result<Option<Geometry>, String> {
    if shapes.is_empty() {
        return Ok(None);
    }
    Ok(k.union_all(shapes)?.and_then(atlas_map::regions::polygon))
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_spatial::geometry::NativeGeos;

    #[test]
    fn gentle_corridor_bends_form_a_single_watertight_polygon_without_slits() {
        let k = NativeGeos::new(0.01).unwrap();
        // 16 segments turning 2 degrees per bend (cos 2 deg = 0.99939 > old 0.998 cutoff),
        // which previously left 15 razor-thin outer V-slits reaching the centerline.
        let r_arc = 1_500_000.0_f64;
        let step_rad = 2.0_f64.to_radians();
        let coords: Vec<Position> = (0..=16)
            .map(|i| {
                let a = i as f64 * step_rad;
                Position::XY([r_arc * a.cos(), r_arc * a.sin()])
            })
            .collect();
        let line = Geometry::LineString {
            coordinates: coords,
        };
        let half_w = 50_000.0;
        let still = Edge::still(7, "corridor bend test", 10_000.);
        let poly = corridor(&k, &line, &|_, _| half_w, &still)
            .unwrap()
            .expect("corridor polygon");
        match &poly {
            Geometry::Polygon { coordinates } => {
                assert_eq!(
                    coordinates.len(),
                    1,
                    "corridor must have no interior slit holes"
                );
            }
            other => panic!("expected single Polygon, got {other:?}"),
        }
        let line_len = k.length(&line).unwrap();
        let boundary = k.boundary(&poly).unwrap().expect("boundary");
        let perim = k.length(&boundary).unwrap();
        let expected_perim = 2.0 * line_len + std::f64::consts::TAU * half_w;
        assert!(
            (perim - expected_perim).abs() < 0.04 * expected_perim,
            "perimeter {perim:.0} m should match watertight ribbon {expected_perim:.0} m (no V-slits)"
        );
    }

    /// A funnel told to widen from 1 km to 5 km along its path covers the ground between those
    /// widths, however long the path is.
    #[test]
    fn a_width_told_by_share_runs_from_the_start_of_the_path_to_its_end() {
        let k = NativeGeos::new(0.01).unwrap();
        let still = Edge::still(7, "funnel test", 200.);
        for length in [60_000., 240_000.] {
            let line = Geometry::LineString {
                coordinates: vec![Position::xy(0., 0.), Position::xy(length, 0.)],
            };
            let funnel = corridor_by_share(&k, &line, &|share| 1_000. + 4_000. * share, &still)
                .unwrap()
                .expect("funnel");
            let b = k.bounds(&funnel).unwrap();
            assert!((b.3 - 5_000.).abs() < 500., "widest {:.0} m", b.3);
            let body = 2. * 3_000. * length;
            let ends = 0.5 * std::f64::consts::PI * (1_000_f64.powi(2) + 5_000_f64.powi(2));
            let area = k.area(&funnel).unwrap();
            assert!(
                (area / (body + ends) - 1.).abs() < 0.1,
                "funnel covers {:.0} km2",
                area / 1e6
            );
        }
    }

    /// A fire fracture at city scale: 12 km walked in 3 m steps that each turn sharply.
    fn fracture() -> Vec<Point> {
        let mut p = [0., 0.];
        let mut pts = vec![p];
        for i in 0..4_000 {
            let heading: f64 = if i % 2 == 0 { 0.3 } else { -0.3 };
            p = [p[0] + 3. * heading.cos(), p[1] + 3. * heading.sin()];
            pts.push(p);
        }
        pts
    }

    #[test]
    fn a_wide_corridor_straightens_bends_far_smaller_than_its_width_and_a_narrow_one_keeps_them() {
        let pts = fracture();
        let wide = spine(&pts, &vec![20_000.; pts.len()]);
        assert!(wide.len() < 10, "wide corridor walks {} points", wide.len());
        let narrow = spine(&pts, &vec![5.; pts.len()]);
        assert!(
            narrow.len() > pts.len() / 2,
            "narrow corridor keeps {} of {} points",
            narrow.len(),
            pts.len()
        );
    }

    #[test]
    fn a_wide_warped_corridor_on_a_finely_bent_path_keeps_its_width_and_a_moved_edge() {
        let k = NativeGeos::new(0.01).unwrap();
        let pts = fracture();
        let line = Geometry::LineString {
            coordinates: pts.iter().map(|&p| Position::XY(p)).collect(),
        };
        let half_w = 20_000.;
        let warped = Edge::of_map(7, "wide corridor test", 10.);
        let still = Edge::still(7, "wide corridor test", 10.);
        let ground = |edge: &Edge<'_>| {
            corridor(&k, &line, &|_, _| half_w, edge)
                .unwrap()
                .expect("corridor ground")
        };
        let (moved, plain) = (ground(&warped), ground(&still));
        let length = dist(pts[0], pts[pts.len() - 1]);
        let expected = 2. * half_w * length + std::f64::consts::PI * half_w * half_w;
        let area = k.area(&moved).unwrap();
        assert!(
            (area - expected).abs() < 0.03 * expected,
            "area {area:.0} m² against a {expected:.0} m² ribbon"
        );
        // Ground the warp moves across: out past the plain edge and in from it, against
        // the plain edge's length times the warp's pull, which its slope holds.
        let shifted = |a: &Geometry, b: &Geometry| {
            k.overlay(a, b, Overlay::Difference)
                .unwrap()
                .map_or(0., |g| k.area(&g).unwrap())
        };
        let crossed = shifted(&moved, &plain) + shifted(&plain, &moved);
        let rim = k.length(&k.boundary(&plain).unwrap().unwrap()).unwrap();
        let pull = warped.pull_m.min(WARP_SLOPE * warped.scale_m);
        assert!(
            crossed > 0.1 * rim * pull,
            "the warp moves {crossed:.0} m² across a {rim:.0} m edge"
        );
    }
}
