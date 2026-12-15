//! Synthetic teachers: lines of the forms no earthly line was read for, built from the
//! process each form's cause describes rather than from the shaper, so fitting a form to
//! them asks the shaper to reach an organisation it was not given.
//!
//! Each starts from a straight margin with the land to the north and works octave by
//! octave from the broadest length down, placing its pieces at points of the shore as it
//! stands. Pieces are added to or cut from the land with the spatial kernel.
//!
//! - Steam: three fracture families. Bays bounded by two families and straight channels
//!   along one are cut into the shore; channels that meet set blocks adrift; small round
//!   pits are blown out of it.
//! - Breach: round bowls punched through the margin, often a second behind the first
//!   through a narrow gap, their seaward rims left as arcs of islets.
//! - Crystal: two cleavage bearings. Prisms grow out along the cleavage nearer the sea's
//!   direction, steps are cut back along both, and needles stand offshore along one.
//!
//! Rims start the same way, the platform to the north and the lowland to the south.
//!
//! - Canyon: canyons cut headward from the scarp, each a chain of segments narrowing and
//!   turning as it goes. Finer canyons cut into the walls of broader ones, so they branch.
//! - Mesa: the scarp retreats by unequal amounts: amphitheatres are cut back from it, and
//!   a remnant of the ground they took is left standing in some.
//! - Lobate: flow lobes push out from the front, each a run of discs swelling to its tip.
//! - Sag: a smooth rim crossed by narrowing valleys that reach out from the basin.
//!
//! A cascade's lines start the same way at the falls extent, a line of four kilometres
//! built from octaves of 1 km down to 8 m. A brink has the lip upstream to the north and
//! the drop to the south; a gorge wall has the plateau to the north and the gorge to the
//! south.
//!
//! - Horseshoe brink, after Niagara's Horseshoe Falls: the flow gathers where the lip is
//!   already furthest back, so amphitheatres are cut there, nesting at the head; at short
//!   lengths blocks break from a cap jointed in two square sets.
//! - Horseshoe gorge, after the Niagara Gorge: straight walls with a rare broad alcove and
//!   blocks broken from the cap.
//! - Curtain brink, after Victoria Falls, Iguazu and Shoshone Falls: a lip along one joint
//!   set, stepped back along it and a second set sixty degrees off, with narrow chutes cut
//!   back along the second set.
//! - Curtain gorge, after the Batoka Gorge below Victoria Falls: walls notched and toothed
//!   between two joint sets, with side slots cut back along them.
//! - Cataract brink, after the Nile cataracts and Khone Phapheng: rock ribs reaching
//!   downstream and chutes cut back between them, alike at every length.
//! - Cataract gorge: bays and spurs alike at every length, and islets standing in it.
//! - Rapids brink, after the Lachine Rapids and the fall-line rapids of the Potomac: a
//!   nearly straight ledge broken into ribs and chutes, more of them the shorter the length.
//!
//! Edifice footprints keep the edifice, or a collapse's standing wall, to the north:
//! shield, gullied, collapse, fissure and scoria (see each builder).
use atlas_chance::chance::Chance;
use atlas_map::spatial::{Overlay, SpatialKernel};
use atlas_map::{Bounds, Geometry, Position};
use atlas_spatial::geometry::NativeGeos;
use serde_json::{json, Value};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

type P = [f64; 2];

/// Lengths an extent's teacher is built over: its window and its octaves.
pub struct Span {
    pub name: &'static str,
    pub width: f64,
    pub broadest: f64,
    pub finest: f64,
}

pub fn spans() -> [Span; 2] {
    [
        Span {
            name: "region",
            width: 50_000.,
            broadest: 8_000.,
            finest: 125.,
        },
        Span {
            name: "world",
            width: 800_000.,
            broadest: 128_000.,
            finest: 2_000.,
        },
    ]
}

/// The span the lines of a cascade are built over.
pub fn falls_span() -> Span {
    Span {
        name: "falls",
        width: 4_096.,
        broadest: 1_024.,
        finest: 8.,
    }
}

fn ring(points: &[P]) -> Geometry {
    let mut c: Vec<Position> = points.iter().map(|p| Position::xy(p[0], p[1])).collect();
    c.push(c[0]);
    Geometry::Polygon {
        coordinates: vec![c],
    }
}

/// The polygons of `g`, wherever they lie in it; an overlay can return lines and points
/// beside them where pieces only touch.
fn polygons(g: &Geometry) -> Vec<Vec<Vec<Position>>> {
    match g {
        Geometry::Polygon { coordinates } => vec![coordinates.clone()],
        Geometry::MultiPolygon { coordinates } => coordinates.clone(),
        Geometry::GeometryCollection { geometries } => {
            geometries.iter().flat_map(polygons).collect()
        }
        _ => Vec::new(),
    }
}

fn along(theta: f64) -> P {
    [theta.cos(), theta.sin()]
}

fn at(p: P, d: P, s: f64) -> P {
    [p[0] + d[0] * s, p[1] + d[1] * s]
}

/// A parallelogram about `centre` with sides `a` long along `u` and `b` long along `v`.
fn parallelogram(centre: P, u: P, a: f64, v: P, b: f64) -> Geometry {
    let corner = |su: f64, sv: f64| at(at(centre, u, su * a / 2.), v, sv * b / 2.);
    ring(&[
        corner(-1., -1.),
        corner(1., -1.),
        corner(1., 1.),
        corner(-1., 1.),
    ])
}

fn ellipse(centre: P, long: f64, wide: f64, theta: f64) -> Geometry {
    let (u, v) = (along(theta), along(theta + FRAC_PI_2));
    let points: Vec<P> = (0..32)
        .map(|i| {
            let t = TAU * f64::from(i) / 32.;
            at(at(centre, u, long / 2. * t.cos()), v, wide / 2. * t.sin())
        })
        .collect();
    ring(&points)
}

/// A point of the shore and the unit direction out to sea there.
struct ShorePoint {
    p: P,
    sea: P,
}

struct Builder<'k> {
    k: &'k NativeGeos,
    land: Geometry,
    half: f64,
    chance: Chance,
    draws: u64,
}

impl<'k> Builder<'k> {
    fn new(k: &'k NativeGeos, width: f64, chance: Chance) -> Self {
        let half = width / 2.;
        Self {
            k,
            land: ring(&[[-half, 0.], [half, 0.], [half, half], [-half, half]]),
            half,
            chance,
            draws: 0,
        }
    }
    fn unit(&mut self) -> f64 {
        self.draws += 1;
        self.chance.unit([self.draws as f64, 0.])
    }
    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }
    fn frame(&self) -> Bounds {
        Bounds(-self.half, -self.half, self.half, self.half)
    }
    /// The edges of the frame `p` lies on, as bits: west, east, north, south.
    fn edges(&self, p: P) -> u8 {
        let e = self.half * 1e-6;
        u8::from(p[0] <= -self.half + e)
            | u8::from(p[0] >= self.half - e) << 1
            | u8::from(p[1] >= self.half - e) << 2
            | u8::from(p[1] <= -self.half + e) << 3
    }
    fn on_frame(&self, p: P) -> bool {
        self.edges(p) != 0
    }
    /// Whether the edge from `a` to `b` runs along the frame.
    fn along_frame(&self, a: P, b: P) -> bool {
        self.edges(a) & self.edges(b) != 0
    }
    fn overlay(&mut self, pieces: Vec<Geometry>, op: Overlay) {
        if pieces.is_empty() {
            return;
        }
        let Some(all) = self.k.union_all(&pieces).expect("pieces unite") else {
            return;
        };
        if let Some(next) = self.k.overlay(&self.land, &all, op).expect("an overlay") {
            self.land = next;
        }
        if let Some(clipped) = self
            .k
            .clip_by_rect(&self.land, self.frame())
            .expect("a clip")
        {
            self.land = clipped;
        }
        self.land = Geometry::MultiPolygon {
            coordinates: polygons(&self.land),
        };
    }
    /// Drop the pieces of land smaller than `least` square metres.
    fn drop_smaller(&mut self, least: f64) {
        let kept: Vec<Vec<Vec<Position>>> = polygons(&self.land)
            .into_iter()
            .filter(|p| {
                let g = Geometry::Polygon {
                    coordinates: p.clone(),
                };
                self.k.area(&g).expect("an area") >= least
            })
            .collect();
        self.land = Geometry::MultiPolygon { coordinates: kept };
    }
    /// The outer rings of the land, each turned so the land lies on its left.
    fn rings(&self) -> Vec<Vec<P>> {
        polygons(&self.land)
            .iter()
            .filter_map(|p| p.first())
            .map(|r| {
                let mut points: Vec<P> = r
                    .iter()
                    .map(|q| {
                        let c = q.coordinates();
                        [c[0], c[1]]
                    })
                    .collect();
                points.pop();
                let area: f64 = (0..points.len())
                    .map(|i| {
                        let (a, b) = (points[i], points[(i + 1) % points.len()]);
                        a[0] * b[1] - b[0] * a[1]
                    })
                    .sum();
                if area < 0. {
                    points.reverse();
                }
                points
            })
            .collect()
    }
    /// The shore's segments: every edge of the land not lying along the frame.
    fn segments(&self) -> Vec<(P, P)> {
        let mut out = Vec::new();
        for r in self.rings() {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if !self.along_frame(a, b) {
                    out.push((a, b));
                }
            }
        }
        out
    }
    /// `count` points along the shore, evenly by length in chance.
    fn shore_points(&mut self, count: usize) -> Vec<ShorePoint> {
        let segments = self.segments();
        let lengths: Vec<f64> = segments
            .iter()
            .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
            .collect();
        let total: f64 = lengths.iter().sum();
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let mut s = self.unit() * total;
            let mut i = 0;
            while i + 1 < lengths.len() && s > lengths[i] {
                s -= lengths[i];
                i += 1;
            }
            let (a, b) = segments[i];
            let t = (s / lengths[i].max(1e-9)).clamp(0., 1.);
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if self.on_frame(p) {
                continue;
            }
            // The land lies on each ring's left, so the sea lies on the right.
            let l = lengths[i].max(1e-9);
            let sea = [(b[1] - a[1]) / l, -(b[0] - a[0]) / l];
            out.push(ShorePoint { p, sea });
        }
        out
    }
    fn shore_length(&self) -> f64 {
        self.segments()
            .iter()
            .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
            .sum()
    }
    /// So many pieces that one stands about every `per` metres of shore.
    fn count(&self, every: f64) -> usize {
        (self.shore_length() / every).round() as usize
    }
    /// The shore as a teacher: open courses where the mainland meets the frame, closed
    /// rings for islands.
    fn shore(&self, profile: &str, extent: &str) -> Value {
        let (mut courses, mut rings) = (Vec::new(), Vec::new());
        for r in self.rings() {
            if !r.iter().any(|&p| self.on_frame(p)) {
                let mut closed = r.clone();
                closed.push(r[0]);
                rings.push(closed);
                continue;
            }
            // Start on the frame and run round, a course for each run of edges off it.
            let n = r.len();
            let start = (0..n)
                .find(|&i| self.along_frame(r[(i + n - 1) % n], r[i]))
                .unwrap_or(0);
            let mut current: Vec<P> = Vec::new();
            for j in 0..n {
                let (a, b) = (r[(start + j) % n], r[(start + j + 1) % n]);
                if self.along_frame(a, b) {
                    if current.len() >= 2 {
                        courses.push(std::mem::take(&mut current));
                    }
                    current.clear();
                } else {
                    if current.is_empty() {
                        current.push(a);
                    }
                    current.push(b);
                }
            }
            if current.len() >= 2 {
                courses.push(current);
            }
        }
        json!({
            "profile": profile, "extent": extent, "about": "synthetic",
            "courses": courses, "rings": rings, "reefs": [],
        })
    }
}

fn steam(b: &mut Builder, span: &Span) {
    let turn = b.between(0., PI);
    let families = [turn, turn + 1.1, turn + 2.2];
    let mut l = span.broadest;
    while l >= span.finest {
        let mut cuts = Vec::new();
        let bays = b.count(l / 0.2);
        for s in b.shore_points(bays) {
            let (i, j) = (b.unit() * 3., b.unit() * 2.);
            let (fa, fb) = (i as usize % 3, (i as usize + 1 + j as usize) % 3);
            let (u, v) = (along(families[fa]), along(families[fb]));
            let centre = at(s.p, s.sea, -0.25 * l);
            let (a, w) = (l * b.between(0.6, 1.4), l * b.between(0.6, 1.4));
            cuts.push(parallelogram(centre, u, a, v, w));
        }
        let channels = b.count(l / 0.2);
        for s in b.shore_points(channels) {
            let f = families[(b.unit() * 3.) as usize % 3];
            let mut u = along(f);
            if u[0] * s.sea[0] + u[1] * s.sea[1] > 0. {
                u = [-u[0], -u[1]];
            }
            let length = l * b.between(1., 2.5);
            let centre = at(s.p, u, length / 2. - 0.2 * l);
            cuts.push(parallelogram(
                centre,
                u,
                length,
                along(f + FRAC_PI_2),
                0.08 * l,
            ));
        }
        let pits = b.count(l / 0.05);
        for s in b.shore_points(pits) {
            let r = 0.15 * l * b.between(0.7, 1.3);
            cuts.push(ellipse(at(s.p, s.sea, -0.3 * r), 2. * r, 2. * r, 0.));
        }
        b.overlay(cuts, Overlay::Difference);
        l /= 2.;
    }
}

fn breach(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut cuts, mut rims) = (Vec::new(), Vec::new());
        // Broad bowls stand close; finer ones are fewer, so chains of distinct basins
        // read rather than a froth.
        let bowls = b.count(l / (0.3 * (l / span.broadest).sqrt()));
        for s in b.shore_points(bowls) {
            let r = l / 2. * b.between(0.7, 1.3);
            let depth = r * b.between(0.55, 0.85);
            let centre = at(s.p, s.sea, -depth);
            cuts.push(ellipse(centre, 2. * r, 2. * r, 0.));
            if b.unit() < 0.6 {
                // A second bowl behind the first, joined to it through a narrow gap.
                let r2 = r * b.between(0.6, 1.);
                let away = s.sea[1].atan2(s.sea[0]) + PI + b.between(-1., 1.);
                let behind = at(centre, along(away), r + r2 - 0.12 * r2);
                cuts.push(ellipse(behind, 2. * r2, 2. * r2, 0.));
            }
            // The seaward rim, broken by the throat on the bowl's axis.
            let axis = s.sea[1].atan2(s.sea[0]);
            for k in 0..8 {
                let off = (f64::from(k) - 3.5) / 3.5 * 1.2;
                if off.abs() < 0.2 || b.unit() > 0.5 || r < 4. * span.finest {
                    continue;
                }
                let theta = axis + off;
                let p = at(centre, along(theta), 1.08 * r);
                rims.push(ellipse(p, 0.25 * r, 0.06 * r, theta + FRAC_PI_2));
            }
        }
        b.overlay(cuts, Overlay::Difference);
        b.overlay(rims, Overlay::Union);
        l /= 2.;
    }
}

fn crystal(b: &mut Builder, span: &Span) {
    let turn = b.between(0., PI);
    let families = [turn, turn + 75_f64.to_radians()];
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut adds, mut cuts) = (Vec::new(), Vec::new());
        let prisms = b.count(l / 0.12);
        for s in b.shore_points(prisms) {
            // Out along the cleavage direction nearer the sea's.
            let mut best = (f64::MIN, [0., 0.], [0., 0.]);
            for (i, &f) in families.iter().enumerate() {
                for sign in [1., -1.] {
                    let u = along(f);
                    let u = [u[0] * sign, u[1] * sign];
                    let dot = u[0] * s.sea[0] + u[1] * s.sea[1];
                    if dot > best.0 {
                        best = (dot, u, along(families[1 - i]));
                    }
                }
            }
            let (_, u, v) = best;
            let length = 2.5 * l * b.between(0.6, 1.4);
            let centre = at(s.p, u, length / 2. - 0.3 * l);
            adds.push(parallelogram(centre, u, length, v, 0.5 * l));
        }
        let steps = b.count(l / 0.12);
        for s in b.shore_points(steps) {
            let centre = at(s.p, s.sea, -0.2 * l);
            let (u, v) = (along(families[0]), along(families[1]));
            cuts.push(parallelogram(centre, u, l, v, 0.8 * l));
        }
        let needles = b.count(l / 0.08);
        for s in b.shore_points(needles) {
            let centre = at(s.p, s.sea, l * b.between(0.6, 1.5));
            let f = (b.unit() * 2.) as usize % 2;
            adds.push(parallelogram(
                centre,
                along(families[f]),
                1.2 * l,
                along(families[1 - f]),
                0.12 * l,
            ));
        }
        b.overlay(adds, Overlay::Union);
        b.overlay(cuts, Overlay::Difference);
        l /= 2.;
    }
}

/// A run of segments from `from` along `heading`, each `step` long and turning by up to
/// `turn` radians, as wide at its start as `width` and narrowing by `taper` to its end.
fn tapering_run(b: &mut Builder, from: P, heading: f64, run: Run) -> Vec<Geometry> {
    let mut pieces = Vec::new();
    let (mut p, mut theta) = (from, heading);
    for i in 0..run.steps {
        let share = f64::from(i) / f64::from(run.steps.max(1));
        let w = run.width * (1. - (1. - run.taper) * share);
        let next = at(p, along(theta), run.step);
        let centre = [(p[0] + next[0]) / 2., (p[1] + next[1]) / 2.];
        pieces.push(parallelogram(
            centre,
            along(theta),
            run.step * 1.1,
            along(theta + FRAC_PI_2),
            w,
        ));
        p = next;
        theta += b.between(-run.turn, run.turn);
    }
    pieces
}

/// The shape of a [`tapering_run`].
#[derive(Clone, Copy)]
struct Run {
    steps: u32,
    step: f64,
    width: f64,
    taper: f64,
    turn: f64,
}

fn canyon(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let mut cuts = Vec::new();
        // A canyon about five times as long as it is wide, one to every three widths of
        // scarp, so the spurs between them stand.
        for s in b.shore_points(b.count(3. * l)) {
            let inland = s.sea[1].atan2(s.sea[0]) + PI + b.between(-0.3, 0.3);
            let run = Run {
                steps: 3,
                step: 0.5 * l * b.between(0.8, 1.2),
                width: 0.3 * l,
                taper: 0.4,
                turn: 0.35,
            };
            cuts.extend(tapering_run(b, at(s.p, s.sea, 0.1 * l), inland, run));
        }
        b.overlay(cuts, Overlay::Difference);
        // Where canyons meet they cut off pieces of the plateau; the small ones wear away.
        b.drop_smaller(4. * l * l);
        l /= 2.;
    }
}

fn mesa(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut cuts, mut remnants) = (Vec::new(), Vec::new());
        for s in b.shore_points(b.count(l / 0.35)) {
            let r = l / 2. * b.between(0.7, 1.3);
            let centre = at(s.p, s.sea, -0.4 * r);
            cuts.push(ellipse(centre, 2. * r, 1.6 * r, s.sea[1].atan2(s.sea[0])));
            if b.unit() < 0.45 && r > 4. * span.finest {
                // A remnant of the ground the amphitheatre took, standing in its mouth.
                let size = r * b.between(0.25, 0.45);
                let p = at(centre, s.sea, r * b.between(0.7, 1.4));
                remnants.push(ellipse(p, 1.3 * size, size, b.between(0., PI)));
            }
        }
        b.overlay(cuts, Overlay::Difference);
        b.overlay(remnants, Overlay::Union);
        l /= 2.;
    }
}

fn lobate(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let mut lobes = Vec::new();
        for s in b.shore_points(b.count(l / 0.3)) {
            let mut theta = s.sea[1].atan2(s.sea[0]) + b.between(-0.4, 0.4);
            let mut p = s.p;
            let steps = 4;
            for i in 0..steps {
                // Each lobe swells towards its tip, where the flow piled up as it stopped.
                let r = 0.22 * l * (0.7 + 0.6 * f64::from(i) / f64::from(steps));
                lobes.push(ellipse(p, 2. * r, 2. * r, 0.));
                p = at(p, along(theta), 0.22 * l);
                theta += b.between(-0.3, 0.3);
            }
        }
        b.overlay(lobes, Overlay::Union);
        l /= 2.;
    }
}

fn sag(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let mut valleys = Vec::new();
        for s in b.shore_points(b.count(l / 0.12)) {
            let out = s.sea[1].atan2(s.sea[0]) + b.between(-0.3, 0.3);
            let run = Run {
                steps: 2,
                step: 0.45 * l,
                width: 0.3 * l,
                taper: 0.4,
                turn: 0.4,
            };
            valleys.extend(tapering_run(b, at(s.p, s.sea, -0.1 * l), out, run));
        }
        b.overlay(valleys, Overlay::Union);
        l /= 2.;
    }
}

/// Drop the rock broken off the line: the brink, and a gorge wall of these forms, set
/// nothing apart.
fn keep_mainland(b: &mut Builder, span: &Span) {
    b.drop_smaller(0.01 * span.width * span.width);
}

/// The bearing out to sea at a shore point.
fn seaward(s: &ShorePoint) -> f64 {
    s.sea[1].atan2(s.sea[0])
}

/// The shore point the lip is furthest back at among `count` drawn, first.
fn furthest_back(b: &mut Builder, count: usize, keep: usize) -> Vec<ShorePoint> {
    let mut points = b.shore_points(count);
    points.sort_by(|x, y| y.p[1].total_cmp(&x.p[1]));
    points.truncate(keep);
    points
}

fn horseshoe_brink(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let mut cuts = Vec::new();
        // The deepest flow is where the lip has retreated most: the plunge pool undercuts
        // the soft beds there, and the cap above it falls in an amphitheatre.
        let keep = b.count(l / 0.12);
        for s in furthest_back(b, 4 * keep, keep) {
            let r = l / 2. * b.between(0.8, 1.2);
            let centre = at(s.p, s.sea, -0.35 * r);
            cuts.push(ellipse(centre, 1.6 * r, 2. * r, seaward(&s)));
        }
        // Blocks broken from a cap jointed in two square sets.
        if l <= 8. * span.finest {
            for s in b.shore_points(b.count(l / 0.2)) {
                let centre = at(s.p, s.sea, -0.15 * l);
                let (a, w) = (l * b.between(0.5, 1.), 0.6 * l * b.between(0.5, 1.));
                cuts.push(parallelogram(centre, along(0.), a, along(FRAC_PI_2), w));
            }
        }
        b.overlay(cuts, Overlay::Difference);
        b.drop_smaller(l * l);
        l /= 2.;
    }
    keep_mainland(b, span);
}

fn horseshoe_gorge(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let mut cuts = Vec::new();
        // A rare broad alcove where the falls once paused or a buried valley crossed.
        if l >= 16. * span.finest {
            for s in b.shore_points(b.count(l / 0.04)) {
                let r = l / 2. * b.between(0.7, 1.2);
                cuts.push(ellipse(
                    at(s.p, s.sea, -0.3 * r),
                    1.4 * r,
                    2. * r,
                    seaward(&s),
                ));
            }
        } else {
            for s in b.shore_points(b.count(l / 0.15)) {
                let centre = at(s.p, s.sea, -0.1 * l);
                let (a, w) = (l * b.between(0.5, 1.), 0.5 * l * b.between(0.5, 1.));
                cuts.push(parallelogram(centre, along(0.), a, along(FRAC_PI_2), w));
            }
        }
        b.overlay(cuts, Overlay::Difference);
        b.drop_smaller(l * l);
        l /= 2.;
    }
    keep_mainland(b, span);
}

fn curtain_brink(b: &mut Builder, span: &Span) {
    // The lip runs along one joint set; a second runs sixty degrees off it.
    let sets = [0., 1.05];
    let mut l = span.broadest;
    while l >= span.finest {
        let mut cuts = Vec::new();
        // Chutes like the Devil's Cataract, as wide as a few columns of the flow to a
        // tenth of the lip.
        if l >= 4. * span.finest && l <= span.broadest / 8. {
            for s in b.shore_points(b.count(l / 0.04)) {
                let mut u = along(sets[1]);
                if u[0] * s.sea[0] + u[1] * s.sea[1] > 0. {
                    u = [-u[0], -u[1]];
                }
                let length = l * b.between(1., 2.);
                let centre = at(s.p, u, length / 2. - 0.1 * l);
                cuts.push(parallelogram(
                    centre,
                    u,
                    length,
                    along(sets[1] + FRAC_PI_2),
                    0.3 * l,
                ));
            }
        }
        // The lip stays straight at its broad lengths and steps back between the sets below.
        let steps = if l <= span.broadest / 4. {
            b.count(l / 0.15)
        } else {
            0
        };
        for s in b.shore_points(steps) {
            let centre = at(s.p, s.sea, -0.2 * l);
            let (a, w) = (l * b.between(0.6, 1.2), 0.5 * l * b.between(0.6, 1.2));
            cuts.push(parallelogram(centre, along(sets[0]), a, along(sets[1]), w));
        }
        b.overlay(cuts, Overlay::Difference);
        b.drop_smaller(l * l);
        l /= 2.;
    }
    keep_mainland(b, span);
}

fn curtain_gorge(b: &mut Builder, span: &Span) {
    // The two joint sets stand 0.6 radians either side of the wall.
    let joint = 0.6_f64;
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut cuts, mut teeth) = (Vec::new(), Vec::new());
        // The walls zigzag at the lengths of the gorge's own width and below.
        let notches = if l <= span.broadest / 4. {
            b.count(l / 0.8)
        } else {
            0
        };
        for s in b.shore_points(notches) {
            let wall = [-s.sea[1], s.sea[0]];
            let half = l / 2. * b.between(0.7, 1.3);
            let deep = half * joint.tan();
            let (a, c) = (at(s.p, wall, -half), at(s.p, wall, half));
            let sea = |p: P, by: f64| at(p, s.sea, by);
            cuts.push(ring(&[sea(a, 0.1 * l), sea(s.p, -deep), sea(c, 0.1 * l)]));
            if b.unit() < 0.5 {
                let (a, c) = (at(s.p, wall, -half * 0.8), at(s.p, wall, half * 0.8));
                teeth.push(ring(&[
                    sea(c, -0.1 * l),
                    sea(s.p, 0.8 * deep),
                    sea(a, -0.1 * l),
                ]));
            }
        }
        if l >= 4. * span.finest {
            for s in b.shore_points(b.count(l / 0.05)) {
                let side = if b.unit() < 0.5 { joint } else { PI - joint };
                let u = along(seaward(&s) + PI - FRAC_PI_2 + side);
                let length = 2. * l * b.between(0.6, 1.2);
                let centre = at(s.p, u, length / 2. - 0.1 * l);
                cuts.push(parallelogram(
                    centre,
                    u,
                    length,
                    along(seaward(&s) + side),
                    0.15 * l,
                ));
            }
        }
        b.overlay(cuts, Overlay::Difference);
        b.overlay(teeth, Overlay::Union);
        b.drop_smaller(l * l);
        l /= 2.;
    }
    keep_mainland(b, span);
}

fn cataract_brink(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut ribs, mut chutes) = (Vec::new(), Vec::new());
        for s in b.shore_points(b.count(l / 0.25)) {
            let length = l * b.between(0.6, 1.2);
            let theta = seaward(&s) + b.between(-0.6, 0.6);
            let centre = at(s.p, along(theta), 0.3 * length);
            ribs.push(ellipse(centre, length, 0.5 * l, theta));
        }
        for s in b.shore_points(b.count(l / 0.25)) {
            let inland = seaward(&s) + PI + b.between(-0.4, 0.4);
            let run = Run {
                steps: 2,
                step: 0.5 * l,
                width: 0.35 * l,
                taper: 0.5,
                turn: 0.4,
            };
            chutes.extend(tapering_run(b, at(s.p, s.sea, 0.1 * l), inland, run));
        }
        b.overlay(ribs, Overlay::Union);
        b.overlay(chutes, Overlay::Difference);
        b.drop_smaller(l * l);
        l /= 2.;
    }
    keep_mainland(b, span);
}

fn cataract_gorge(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut bays, mut spurs, mut islets) = (Vec::new(), Vec::new(), Vec::new());
        for s in b.shore_points(b.count(l / 0.2)) {
            let r = l / 2. * b.between(0.6, 1.2);
            let theta = seaward(&s) + b.between(-0.5, 0.5);
            bays.push(ellipse(at(s.p, s.sea, -0.3 * r), 2. * r, 1.4 * r, theta));
        }
        for s in b.shore_points(b.count(l / 0.2)) {
            let r = l / 2. * b.between(0.6, 1.2);
            let theta = seaward(&s) + b.between(-0.5, 0.5);
            spurs.push(ellipse(at(s.p, s.sea, 0.3 * r), 2. * r, 1.4 * r, theta));
        }
        // Islets of the hard rock the river has worked round, standing in the gorge.
        if l <= span.broadest / 4. && l >= 2. * span.finest {
            for s in b.shore_points(b.count(l / 0.08)) {
                let centre = at(s.p, s.sea, l * b.between(0.8, 2.));
                let wall = s.sea[0].atan2(-s.sea[1]);
                islets.push(ellipse(
                    centre,
                    0.5 * l,
                    0.3 * l,
                    wall + b.between(-0.4, 0.4),
                ));
            }
        }
        b.overlay(bays, Overlay::Difference);
        b.overlay(spurs, Overlay::Union);
        b.overlay(islets, Overlay::Union);
        b.drop_smaller(0.05 * l * l);
        l /= 2.;
    }
}

fn rapids_brink(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut ribs, mut chutes) = (Vec::new(), Vec::new());
        // A ledge across the river is nearly straight at its broad lengths; ribs and
        // chutes crowd it at the short ones.
        let density = 0.35 * (8. * span.finest / l).min(1.);
        for s in b.shore_points(b.count(l / density)) {
            let theta = seaward(&s) + b.between(-0.3, 0.3);
            ribs.push(ellipse(at(s.p, s.sea, 0.25 * l), 1.2 * l, 0.35 * l, theta));
        }
        for s in b.shore_points(b.count(l / density)) {
            let inland = seaward(&s) + PI + b.between(-0.3, 0.3);
            let run = Run {
                steps: 2,
                step: 0.6 * l,
                width: 0.3 * l,
                taper: 0.4,
                turn: 0.3,
            };
            chutes.extend(tapering_run(b, at(s.p, s.sea, 0.1 * l), inland, run));
        }
        b.overlay(ribs, Overlay::Union);
        b.overlay(chutes, Overlay::Difference);
        b.drop_smaller(l * l);
        l /= 2.;
    }
    keep_mainland(b, span);
}

/// A disc of radius `r` about `centre`.
fn disc(centre: P, r: f64) -> Geometry {
    ellipse(centre, 2. * r, 2. * r, 0.)
}

/// A lava flow from `from` heading along `theta`: a run of `steps` discs as wide as `w`
/// that wanders as it goes, ending in `digits` lobes fanned about its tip.
fn flow(
    b: &mut Builder,
    from: P,
    theta: f64,
    w: f64,
    (steps, digits): (u32, u32),
) -> Vec<Geometry> {
    let (mut p, mut heading) = (from, theta);
    let mut pieces = vec![disc(p, w / 2.)];
    for _ in 1..steps {
        p = at(p, along(heading), 0.6 * w);
        heading += b.between(-0.35, 0.35);
        pieces.push(disc(p, w / 2.));
    }
    for _ in 0..digits {
        let fan = heading + b.between(-0.9, 0.9);
        pieces.push(disc(at(p, along(fan), 0.5 * w), 0.35 * w));
    }
    pieces
}

// Edifice footprints start the same way, the edifice to the north and the plain to the
// south; for a collapse, the standing wall to the north and the hollow to the south.

/// Shield: flows spill from the margin and run out over the plain, wandering and fanning
/// into lobes at their fronts, a fringe of them at every length.
fn shield(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let mut flows = Vec::new();
        for s in b.shore_points(b.count(2.5 * l)) {
            let theta = s.sea[1].atan2(s.sea[0]) + b.between(-0.3, 0.3);
            let w = 0.25 * l * b.between(0.7, 1.3);
            let steps = 3 + (b.unit() * 5.) as u32;
            let digits = 1 + (b.unit() * 3.) as u32;
            flows.extend(flow(b, at(s.p, s.sea, -0.2 * w), theta, w, (steps, digits)));
        }
        b.overlay(flows, Overlay::Union);
        l /= 2.;
    }
}

/// Gullied: one sector collapse at the broadest length, its amphitheatre cut back into the
/// cone and its hummocks strewn beyond; then at every length straight narrowing gullies
/// cut back into the cone, lahar fans spread from the mouths of some.
fn gullied(b: &mut Builder, span: &Span) {
    let broad = span.broadest;
    if let Some(s) = b.shore_points(1).pop() {
        let r = 0.6 * broad;
        let axis = s.sea[1].atan2(s.sea[0]);
        b.overlay(
            vec![ellipse(at(s.p, s.sea, -0.5 * r), 2. * r, 1.6 * r, axis)],
            Overlay::Difference,
        );
        let mut hummocks = Vec::new();
        for _ in 0..12 {
            let theta = axis + b.between(-0.6, 0.6);
            let p = at(s.p, along(theta), broad * b.between(0.4, 1.6));
            let size = broad * b.between(0.03, 0.08);
            hummocks.push(ellipse(p, 1.4 * size, size, b.between(0., PI)));
        }
        b.overlay(hummocks, Overlay::Union);
    }
    let mut l = broad;
    while l >= span.finest {
        let (mut cuts, mut fans) = (Vec::new(), Vec::new());
        for s in b.shore_points(b.count(5. * l)) {
            let axis = s.sea[1].atan2(s.sea[0]);
            let run = Run {
                steps: 2,
                step: 0.45 * l * b.between(0.8, 1.2),
                width: 0.2 * l,
                taper: 0.25,
                turn: 0.08,
            };
            cuts.extend(tapering_run(b, at(s.p, s.sea, 0.1 * l), axis + PI, run));
            if b.unit() < 0.4 {
                fans.push(ellipse(
                    at(s.p, s.sea, 0.2 * l),
                    0.6 * l,
                    0.35 * l,
                    axis + FRAC_PI_2,
                ));
            }
        }
        b.overlay(cuts, Overlay::Difference);
        b.overlay(fans, Overlay::Union);
        l /= 2.;
    }
}

/// Collapse: arcs bitten from the wall, contiguous at the broadest lengths and fewer at
/// the finest, each sometimes leaving a slump block standing in it, long along the wall.
fn collapse(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut bites, mut blocks) = (Vec::new(), Vec::new());
        let scallops = b.count(l / (0.8 * (l / span.broadest).sqrt()));
        for s in b.shore_points(scallops) {
            let r = l / 2. * b.between(0.7, 1.3);
            bites.push(disc(at(s.p, s.sea, 0.35 * r), r));
            if b.unit() < 0.35 && r > 4. * span.finest {
                let axis = s.sea[1].atan2(s.sea[0]);
                blocks.push(ellipse(
                    at(s.p, s.sea, -0.3 * r),
                    0.6 * r,
                    0.15 * r,
                    axis + FRAC_PI_2,
                ));
            }
        }
        b.overlay(bites, Overlay::Difference);
        b.overlay(blocks, Overlay::Union);
        l /= 2.;
    }
}

/// Fissure: the margin runs along the fissure. Overlapping rampart discs bead it, short
/// flows spill across it, and en-echelon segments stand beside it along the trend.
fn fissure(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let mut adds = Vec::new();
        for s in b.shore_points(b.count(l)) {
            adds.push(disc(at(s.p, s.sea, 0.1 * l), 0.3 * l * b.between(0.7, 1.3)));
        }
        for s in b.shore_points(b.count(4. * l)) {
            let theta = s.sea[1].atan2(s.sea[0]) + b.between(-0.3, 0.3);
            adds.extend(flow(b, s.p, theta, 0.3 * l, (2, 1)));
        }
        for s in b.shore_points(b.count(3. * l)) {
            let p = at(s.p, s.sea, l * b.between(0.5, 1.));
            let p = at(p, [1., 0.], l * b.between(-0.3, 0.3));
            adds.push(ellipse(p, 1.2 * l, 0.2 * l, b.between(-0.1, 0.1)));
        }
        b.overlay(adds, Overlay::Union);
        l /= 2.;
    }
}

/// Scoria: a smooth foot broken here and there by a long flow tongue, lobed at its front.
fn scoria(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let mut flows = Vec::new();
        for s in b.shore_points(b.count(10. * l)) {
            let theta = s.sea[1].atan2(s.sea[0]) + b.between(-0.3, 0.3);
            let w = 0.25 * l * b.between(0.8, 1.2);
            let steps = 6 + (b.unit() * 5.) as u32;
            flows.extend(flow(b, at(s.p, s.sea, -0.2 * w), theta, w, (steps, 2)));
        }
        b.overlay(flows, Overlay::Union);
        l /= 2.;
    }
}

// Mountain-front and seafloor-belt teachers keep the standing range (or trench trough) to
// the north and the foreland (or abyssal plain) to the south.

/// Alpine: U-shaped glacial troughs at broader lengths, nested cirque amphitheatres biting
/// into headwalls and arête spurs at finer lengths, and glaciated bastion knolls off trough
/// mouths.
fn alpine(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut cuts, mut spurs, mut bastions) = (Vec::new(), Vec::new(), Vec::new());
        if l >= 4. * span.finest {
            for s in b.shore_points(b.count(2.8 * l)) {
                let inland = seaward(&s) + PI + b.between(-0.22, 0.22);
                let run = Run {
                    steps: 3,
                    step: 0.52 * l * b.between(0.85, 1.15),
                    width: 0.36 * l,
                    taper: 0.72,
                    turn: 0.16,
                };
                cuts.extend(tapering_run(b, at(s.p, s.sea, 0.08 * l), inland, run));
                if b.unit() < 0.35 {
                    let out = at(s.p, s.sea, l * b.between(0.45, 0.95));
                    bastions.push(ellipse(
                        out,
                        0.42 * l,
                        0.26 * l,
                        seaward(&s) + b.between(-0.3, 0.3),
                    ));
                }
            }
        }
        for s in b.shore_points(b.count(1.6 * l)) {
            let r = 0.38 * l * b.between(0.75, 1.25);
            cuts.push(ellipse(
                at(s.p, s.sea, -0.35 * r),
                1.7 * r,
                1.9 * r,
                seaward(&s),
            ));
        }
        for s in b.shore_points(b.count(3.4 * l)) {
            let out = seaward(&s) + b.between(-0.25, 0.25);
            let run = Run {
                steps: 2,
                step: 0.38 * l,
                width: 0.28 * l,
                taper: 0.28,
                turn: 0.15,
            };
            spurs.extend(tapering_run(b, at(s.p, s.sea, -0.06 * l), out, run));
        }
        b.overlay(cuts, Overlay::Difference);
        b.overlay(spurs, Overlay::Union);
        b.drop_smaller(2.5 * l * l);
        b.overlay(bastions, Overlay::Union);
        l /= 2.;
    }
}

/// Cordillera: headward branching fluvial V-canyons separating dendritic tapering ridge spurs,
/// with occasional piedmont foothill ridges standing beyond the front.
fn cordillera(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut cuts, mut spurs, mut foothills) = (Vec::new(), Vec::new(), Vec::new());
        for s in b.shore_points(b.count(2.6 * l)) {
            let inland = seaward(&s) + PI + b.between(-0.35, 0.35);
            let run = Run {
                steps: 3,
                step: 0.55 * l * b.between(0.8, 1.2),
                width: 0.28 * l,
                taper: 0.32,
                turn: 0.32,
            };
            cuts.extend(tapering_run(b, at(s.p, s.sea, 0.08 * l), inland, run));
        }
        for s in b.shore_points(b.count(3.2 * l)) {
            let out = seaward(&s) + b.between(-0.3, 0.3);
            let run = Run {
                steps: 2,
                step: 0.42 * l * b.between(0.85, 1.15),
                width: 0.32 * l,
                taper: 0.38,
                turn: 0.24,
            };
            spurs.extend(tapering_run(b, at(s.p, s.sea, -0.08 * l), out, run));
            if b.unit() < 0.22 && l >= 4. * span.finest {
                let p = at(s.p, s.sea, l * b.between(0.75, 1.35));
                foothills.push(ellipse(p, 0.55 * l, 0.28 * l, out + b.between(-0.35, 0.35)));
            }
        }
        b.overlay(cuts, Overlay::Difference);
        b.overlay(spurs, Overlay::Union);
        b.drop_smaller(3. * l * l);
        b.overlay(foothills, Overlay::Union);
        l /= 2.;
    }
}

/// Fault-block: straight fault-faceted range-front blocks stepped en echelon along strike,
/// notched by short steep wineglass canyons, with narrow fault-sliver blocks along the foot.
fn fault_block(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut steps, mut notches, mut slivers) = (Vec::new(), Vec::new(), Vec::new());
        if l >= 4. * span.finest {
            for s in b.shore_points(b.count(3.5 * l)) {
                let strike = [-s.sea[1], s.sea[0]];
                steps.push(parallelogram(
                    at(s.p, s.sea, 0.14 * l),
                    strike,
                    1.25 * l * b.between(0.75, 1.25),
                    s.sea,
                    0.28 * l,
                ));
                if b.unit() < 0.28 {
                    let strike_angle = strike[1].atan2(strike[0]);
                    slivers.push(ellipse(
                        at(s.p, s.sea, 0.65 * l),
                        0.75 * l,
                        0.24 * l,
                        strike_angle + b.between(-0.12, 0.12),
                    ));
                }
            }
        }
        for s in b.shore_points(b.count(2.2 * l)) {
            let inland = seaward(&s) + PI + b.between(-0.12, 0.12);
            let run = Run {
                steps: 2,
                step: 0.34 * l * b.between(0.8, 1.15),
                width: 0.20 * l,
                taper: 0.26,
                turn: 0.08,
            };
            notches.extend(tapering_run(b, at(s.p, s.sea, 0.06 * l), inland, run));
        }
        b.overlay(steps, Overlay::Union);
        b.overlay(notches, Overlay::Difference);
        b.drop_smaller(2. * l * l);
        b.overlay(slivers, Overlay::Union);
        l /= 2.;
    }
}

/// Fold-belt: plunging en-echelon anticlinal ridge noses and synclinal coves aligned tightly
/// with the strike, occasional narrow cross-strike water gaps, and long parallel hogback
/// outliers standing before the front.
fn fold_belt(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut noses, mut coves, mut hogbacks) = (Vec::new(), Vec::new(), Vec::new());
        for s in b.shore_points(b.count(1.8 * l)) {
            let strike = s.sea[0].atan2(-s.sea[1]);
            let plunge = strike + b.between(-0.22, 0.22);
            noses.push(ellipse(
                at(s.p, s.sea, 0.16 * l),
                1.55 * l * b.between(0.8, 1.25),
                0.34 * l,
                plunge,
            ));
            if b.unit() < 0.35 && l >= 2. * span.finest {
                let off = at(s.p, s.sea, l * b.between(0.48, 0.95));
                hogbacks.push(ellipse(
                    off,
                    1.15 * l * b.between(0.75, 1.2),
                    0.24 * l,
                    strike + b.between(-0.1, 0.1),
                ));
            }
        }
        for s in b.shore_points(b.count(2.4 * l)) {
            let strike = s.sea[0].atan2(-s.sea[1]);
            coves.push(ellipse(
                at(s.p, s.sea, -0.14 * l),
                1.35 * l * b.between(0.8, 1.2),
                0.30 * l,
                strike + b.between(-0.2, 0.2),
            ));
        }
        b.overlay(noses, Overlay::Union);
        b.overlay(coves, Overlay::Difference);
        b.drop_smaller(1.5 * l * l);
        b.overlay(hogbacks, Overlay::Union);
        l /= 2.;
    }
}

/// Massif: broad shallow drainage bights and gently rounded swells on a worn shield uplift,
/// with scattered rounded monadnock tors off the piedmont.
fn massif(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut swells, mut bights, mut tors) = (Vec::new(), Vec::new(), Vec::new());
        for s in b.shore_points(b.count(4.5 * l)) {
            let r = 0.42 * l * b.between(0.8, 1.2);
            swells.push(ellipse(
                at(s.p, s.sea, 0.22 * r),
                2.1 * r,
                1.5 * r,
                seaward(&s),
            ));
        }
        for s in b.shore_points(b.count(4.5 * l)) {
            let r = 0.38 * l * b.between(0.8, 1.2);
            bights.push(ellipse(
                at(s.p, s.sea, -0.22 * r),
                2.0 * r,
                1.4 * r,
                seaward(&s),
            ));
            if b.unit() < 0.28 && l >= 2. * span.finest {
                let p = at(s.p, s.sea, l * b.between(0.55, 1.25));
                let sz = 0.22 * l * b.between(0.75, 1.25);
                tors.push(ellipse(p, 1.35 * sz, sz, b.between(0., PI)));
            }
        }
        b.overlay(swells, Overlay::Union);
        b.overlay(bights, Overlay::Difference);
        b.drop_smaller(2.5 * l * l);
        b.overlay(tors, Overlay::Union);
        l /= 2.;
    }
}

/// Spreading ridge: ridge-parallel blocks offset at right angles across transform fracture
/// notches, flanked by strike-parallel abyssal-hill slivers.
fn spreading_ridge(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut blocks, mut transforms, mut hills) = (Vec::new(), Vec::new(), Vec::new());
        for s in b.shore_points(b.count(3.0 * l)) {
            let strike = [-s.sea[1], s.sea[0]];
            blocks.push(parallelogram(
                at(s.p, s.sea, 0.16 * l),
                strike,
                1.2 * l * b.between(0.8, 1.25),
                s.sea,
                0.38 * l,
            ));
            if b.unit() < 0.32 && l >= 4. * span.finest {
                let angle = strike[1].atan2(strike[0]);
                hills.push(ellipse(
                    at(s.p, s.sea, 0.72 * l),
                    0.95 * l,
                    0.24 * l,
                    angle + b.between(-0.08, 0.08),
                ));
            }
        }
        for s in b.shore_points(b.count(3.4 * l)) {
            let strike = [-s.sea[1], s.sea[0]];
            transforms.push(parallelogram(
                at(s.p, s.sea, -0.18 * l),
                s.sea,
                0.68 * l * b.between(0.8, 1.2),
                strike,
                0.34 * l,
            ));
        }
        b.overlay(blocks, Overlay::Union);
        b.overlay(transforms, Overlay::Difference);
        b.drop_smaller(2. * l * l);
        b.overlay(hills, Overlay::Union);
        l /= 2.;
    }
}

/// Subduction trench: smooth sweeping margin indented by occasional arcuate seamount-collision
/// scars and flanked by rare thin outer-rise fault slivers.
fn trench(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut scars, mut bulges, mut slivers) = (Vec::new(), Vec::new(), Vec::new());
        for s in b.shore_points(b.count(6.5 * l)) {
            let r = 0.36 * l * b.between(0.8, 1.2);
            scars.push(disc(at(s.p, s.sea, 0.25 * r), r));
        }
        for s in b.shore_points(b.count(8.0 * l)) {
            let strike = s.sea[0].atan2(-s.sea[1]);
            bulges.push(ellipse(at(s.p, s.sea, 0.08 * l), 1.4 * l, 0.24 * l, strike));
            if b.unit() < 0.18 && l >= 4. * span.finest {
                slivers.push(ellipse(
                    at(s.p, s.sea, 0.52 * l),
                    0.85 * l,
                    0.20 * l,
                    strike + b.between(-0.08, 0.08),
                ));
            }
        }
        b.overlay(bulges, Overlay::Union);
        b.overlay(scars, Overlay::Difference);
        b.drop_smaller(2. * l * l);
        b.overlay(slivers, Overlay::Union);
        l /= 2.;
    }
}

// Impact crater footprint teachers keep the standing crater/ejecta structure to the north.

/// Fresh crater: radial fluidized ejecta lobes fanning out over the plain and small secondary
/// impact clusters scattered beyond the apron edge.
fn fresh_crater(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut lobes, mut secondaries) = (Vec::new(), Vec::new());
        for s in b.shore_points(b.count(2.8 * l)) {
            let theta = seaward(&s) + b.between(-0.25, 0.25);
            let w = 0.24 * l * b.between(0.8, 1.2);
            let steps = 2 + (b.unit() * 4.) as u32;
            lobes.extend(flow(b, at(s.p, s.sea, -0.15 * w), theta, w, (steps, 2)));
            if b.unit() < 0.28 && l <= span.broadest / 2. {
                let p = at(s.p, along(theta), l * b.between(0.65, 1.45));
                let r = 0.14 * l * b.between(0.7, 1.3);
                secondaries.push(disc(p, r));
            }
        }
        b.overlay(lobes, Overlay::Union);
        b.overlay(secondaries, Overlay::Union);
        l /= 2.;
    }
}

/// Complex crater: arcuate listric slump scallops and short radial rim gullies biting into the
/// crater margin, with concentric slump/terrace blocks standing near the foot.
fn complex_crater(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut scallops, mut blocks) = (Vec::new(), Vec::new());
        for s in b.shore_points(b.count(2.2 * l)) {
            let r = 0.42 * l * b.between(0.75, 1.25);
            scallops.push(disc(at(s.p, s.sea, 0.30 * r), r));
            if b.unit() < 0.32 && l >= 4. * span.finest {
                let strike = s.sea[0].atan2(-s.sea[1]);
                blocks.push(ellipse(
                    at(s.p, s.sea, 0.48 * l),
                    0.68 * l,
                    0.24 * l,
                    strike + b.between(-0.12, 0.12),
                ));
            }
        }
        for s in b.shore_points(b.count(4.5 * l)) {
            let inland = seaward(&s) + PI + b.between(-0.15, 0.15);
            let run = Run {
                steps: 2,
                step: 0.32 * l,
                width: 0.18 * l,
                taper: 0.35,
                turn: 0.1,
            };
            scallops.extend(tapering_run(b, at(s.p, s.sea, 0.06 * l), inland, run));
        }
        b.overlay(scallops, Overlay::Difference);
        b.drop_smaller(1.8 * l * l);
        b.overlay(blocks, Overlay::Union);
        l /= 2.;
    }
}

/// Eroded astrobleme: deep drainage breaches cutting across the worn impact ring and leaving
/// detached arcuate ring-remnant hills standing apart.
fn astrobleme(b: &mut Builder, span: &Span) {
    let mut l = span.broadest;
    while l >= span.finest {
        let (mut breaches, mut remnants) = (Vec::new(), Vec::new());
        for s in b.shore_points(b.count(2.4 * l)) {
            let inland = seaward(&s) + PI + b.between(-0.4, 0.4);
            let run = Run {
                steps: 3,
                step: 0.52 * l * b.between(0.8, 1.25),
                width: 0.36 * l,
                taper: 0.62,
                turn: 0.35,
            };
            breaches.extend(tapering_run(b, at(s.p, s.sea, 0.08 * l), inland, run));
            if b.unit() < 0.42 && l >= 2. * span.finest {
                let strike = s.sea[0].atan2(-s.sea[1]);
                let p = at(s.p, s.sea, l * b.between(0.45, 1.15));
                remnants.push(ellipse(
                    p,
                    0.78 * l * b.between(0.75, 1.25),
                    0.30 * l,
                    strike + b.between(-0.25, 0.25),
                ));
            }
        }
        b.overlay(breaches, Overlay::Difference);
        b.drop_smaller(2. * l * l);
        b.overlay(remnants, Overlay::Union);
        l /= 2.;
    }
}

/// Write each synthetic teacher named in `only`, or every one, at both extents into
/// `out`.
pub fn teach(out: &str, only: &[&str]) {
    let k = NativeGeos::new(0.01).expect("a spatial kernel");
    std::fs::create_dir_all(out).expect("an output directory");
    type Build = fn(&mut Builder, &Span);
    let falls: [(&str, Build); 7] = [
        ("horseshoe-brink", horseshoe_brink),
        ("horseshoe-gorge", horseshoe_gorge),
        ("curtain-brink", curtain_brink),
        ("curtain-gorge", curtain_gorge),
        ("cataract-brink", cataract_brink),
        ("cataract-gorge", cataract_gorge),
        ("rapids-brink", rapids_brink),
    ];
    for (name, build) in falls {
        if !only.is_empty() && !only.contains(&name) {
            continue;
        }
        write(&k, out, name, build, &falls_span());
    }
    let forms: [(&str, Build); 22] = [
        ("steam", steam),
        ("breach", breach),
        ("crystal", crystal),
        ("canyon", canyon),
        ("mesa", mesa),
        ("lobate", lobate),
        ("sag", sag),
        ("shield", shield),
        ("gullied", gullied),
        ("collapse", collapse),
        ("fissure", fissure),
        ("scoria", scoria),
        ("alpine", alpine),
        ("cordillera", cordillera),
        ("fault-block", fault_block),
        ("fold-belt", fold_belt),
        ("massif", massif),
        ("spreading-ridge", spreading_ridge),
        ("trench", trench),
        ("fresh-crater", fresh_crater),
        ("complex-crater", complex_crater),
        ("astrobleme", astrobleme),
    ];
    for (name, build) in forms {
        if !only.is_empty() && !only.contains(&name) {
            continue;
        }
        for span in spans() {
            write(&k, out, name, build, &span);
        }
    }
}

/// Build one teacher over `span` and write it into `out`.
fn write(k: &NativeGeos, out: &str, name: &str, build: fn(&mut Builder, &Span), span: &Span) {
    let started = std::time::Instant::now();
    let mut b = Builder::new(
        k,
        span.width,
        Chance::named(1, "coast-teacher")
            .about(name.as_bytes())
            .about(span.name.as_bytes()),
    );
    build(&mut b, span);
    let shore = b.shore(name, span.name);
    let path = format!("{out}/{name}-{}.json", span.name);
    std::fs::write(&path, shore.to_string()).expect("a written teacher");
    eprintln!(
        "{path}: {} courses, {} rings, {:.1}s",
        shore["courses"].as_array().map_or(0, Vec::len),
        shore["rings"].as_array().map_or(0, Vec::len),
        started.elapsed().as_secs_f64()
    );
}
