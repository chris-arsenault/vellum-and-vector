//! Shaping lines by characters, octave by octave inside one band of lengths.
//!
//! Lines keep one thing on their left throughout: land, for a coast. Each octave, from
//! the broadest down, first draws the line's runs as long as the octave along its
//! facet bearings, where its character has facets, then adds three things in turn.
//! Inlets and capes as wide as the octave
//! are cut into or out from the line. Bodies as long as the octave are set apart on the
//! line's right; they are shaped as lines of their own from then on, though they set no
//! bodies apart themselves. Then every line, with its new flanks and bodies, swings by
//! one octave of the shared field. Every proposal is
//! tested where it is made: it must not cross a line, come closer to one than its own
//! half-width, or swallow one. A proposal that fails is not made.
//!
//! Only lengths inside the band are touched. A refinement shaping a parent's line in the
//! band below the parent's shortest wavelength adds only finer detail.
//! The ends of an open line stay where they are.
use super::geometry::{
    arcs, at_arc, crosses_any, densify, distance, inside, left_of, within_reach, Point, Segment,
    Segments,
};
use super::{Character, Motif, Realization};
use crate::chance::Chance;
use atlas_map::Bounds;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

/// One stretch of a line given one character, from `from` to `to` metres along the
/// line as it was given. Stretches meet over [`Setting::blend`] metres.
#[derive(Clone, Copy, Debug)]
pub struct Stretch<'a> {
    pub from: f64,
    pub to: f64,
    pub character: &'a Character,
    /// The draws of the feature this stretch belongs to.
    pub realization: Realization,
    /// The bearing in radians that grain runs along here, if there is one.
    pub grain: Option<f64>,
}

/// A fixed line nothing may cross or come close to, such as the edge of the ground being
/// shaped. What lies on its left is inside; nothing is set apart on its right.
#[derive(Clone, Debug)]
pub struct Fence {
    pub points: Vec<Point>,
    pub closed: bool,
}

/// A line to shape. A closed line joins its last point to its first and need not repeat it.
#[derive(Clone, Debug)]
pub struct Course<'a> {
    pub points: Vec<Point>,
    pub closed: bool,
    pub stretches: Vec<Stretch<'a>>,
}

/// What every line is shaped within.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    /// Sampling detail in metres. Point spacing is half this length, and the
    /// shortest wavelength requires four samples (twice this length).
    pub finest: f64,
    /// Exclusive upper bound in metres. The line keeps its course above it; below
    /// it the line as given carries only its sampling, which is settled before shaping.
    pub coarsest: f64,
    /// Metres over which neighbouring stretches blend.
    pub blend: f64,
    /// The field every stretch reads, so stretches meet without a seam.
    pub field: Chance,
}

impl Setting {
    /// Use the same physical octaves (kilometres doubled or halved) in every
    /// band. Splitting at any parent detail then visits each wavelength once.
    fn octaves(&self) -> impl Iterator<Item = f64> {
        let start = (2. * self.finest / 1_000.).log2().ceil() as i32;
        let end = (self.coarsest / 1_000.).log2().ceil() as i32;
        (start..end).rev().map(|power| 1_000. * 2_f64.powi(power))
    }
}

/// A body set apart from a line.
#[derive(Clone, Debug)]
pub struct Body {
    /// Its outline, left-handed: what it encloses lies on the left.
    pub ring: Vec<Point>,
    /// The course it was set apart from, by index.
    pub course: usize,
    /// Where along that course, in metres along the line as given.
    pub home: f64,
}

/// Shaped lines, in the order given, and the bodies set apart from them.
#[derive(Clone, Debug)]
pub struct Shaped {
    pub courses: Vec<Vec<Point>>,
    pub bodies: Vec<Body>,
}

struct Ring {
    points: Vec<Point>,
    home: Vec<f64>,
    course: usize,
    closed: bool,
    key: u64,
}

struct Context<'a, 'b> {
    courses: &'b [Course<'a>],
    setting: &'b Setting,
    lengths: Vec<f64>,
    spacing: f64,
    base: Segments,
    fences: &'b [Fence],
}

/// Shape `courses` by their stretches' characters within `setting`'s band, keeping
/// clear of `fences`.
pub fn shape(courses: &[Course<'_>], fences: &[Fence], setting: &Setting) -> Shaped {
    let spacing = setting.finest / 2.;
    let mut lengths = Vec::with_capacity(courses.len());
    let mut rings: Vec<Ring> = courses
        .iter()
        .enumerate()
        .map(|(c, course)| {
            let mut points = course.points.clone();
            if course.closed && points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
            if course.closed {
                points.push(points[0]);
            }
            let mut points = densify(&points, spacing);
            if course.closed {
                points.pop();
            }
            let ring = Ring {
                home: arcs(&points),
                points,
                course: c,
                closed: course.closed,
                // The first stretch already carries the feature's draw. Keep the
                // batch index solely for routing geometry back to the caller.
                key: course
                    .stretches
                    .first()
                    .map_or(0, |st| st.realization.part("course").seed() as u32 as u64),
            };
            lengths.push(Measure::of(&ring).total);
            ring
        })
        .collect();
    let base = Segments::of(rings.iter().map(|r| (&r.points[..], r.closed)));
    let context = Context {
        courses,
        setting,
        lengths,
        spacing,
        base,
        fences,
    };
    let mut octaves = setting.octaves().peekable();
    if octaves.peek().is_some() {
        context.settle(&mut rings);
    }
    for (k, lambda) in (1..).zip(octaves) {
        context.facet(&mut rings, k, lambda);
        context.motifs(&mut rings, k, lambda);
        context.detach(&mut rings, k, lambda);
        context.roughen(&mut rings, k, lambda);
        for ring in &mut rings {
            redensify(ring, spacing);
        }
    }
    let mut shaped = Shaped {
        courses: Vec::with_capacity(courses.len()),
        bodies: Vec::new(),
    };
    for (i, ring) in rings.into_iter().enumerate() {
        if i < courses.len() {
            shaped.courses.push(ring.points);
        } else {
            shaped.bodies.push(Body {
                home: ring.home[0],
                ring: ring.points,
                course: ring.course,
            });
        }
    }
    shaped
}

/// Arc positions of a ring, its total length and its point lookups.
struct Measure {
    arcs: Vec<f64>,
    total: f64,
    closed: bool,
}

impl Measure {
    fn of(ring: &Ring) -> Self {
        let mut a = arcs(&ring.points);
        let mut total = *a.last().unwrap_or(&0.);
        if ring.closed && ring.points.len() > 1 {
            total += distance(ring.points[ring.points.len() - 1], ring.points[0]);
        }
        if a.is_empty() {
            a.push(0.);
        }
        Self {
            arcs: a,
            total,
            closed: ring.closed,
        }
    }
    fn wrap(&self, s: f64) -> f64 {
        if self.closed {
            s.rem_euclid(self.total)
        } else {
            s.clamp(0., self.total)
        }
    }
    /// The point at `s`, the unit direction of the line there and the home of the
    /// nearer vertex.
    fn at(&self, ring: &Ring, s: f64) -> (Point, Point, f64) {
        let s = self.wrap(s);
        let n = ring.points.len();
        if self.closed && s >= self.arcs[n - 1] {
            let (a, b) = (ring.points[n - 1], ring.points[0]);
            let span = self.total - self.arcs[n - 1];
            let t = if span > 0. {
                (s - self.arcs[n - 1]) / span
            } else {
                0.
            };
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let home = if t < 0.5 {
                ring.home[n - 1]
            } else {
                ring.home[0]
            };
            return (p, direction(a, b), home);
        }
        let (p, i) = at_arc(&ring.points, &self.arcs, s);
        let j = (i + 1).min(n - 1);
        let near = if distance(p, ring.points[i]) <= distance(p, ring.points[j]) {
            i
        } else {
            j
        };
        (
            p,
            direction(ring.points[i], ring.points[j]),
            ring.home[near],
        )
    }
    /// The vertices strictly between two positions, in order along the line.
    fn between(&self, from: f64, to: f64) -> Vec<usize> {
        let n = self.arcs.len();
        let (from, to) = (self.wrap(from), self.wrap(to));
        let first = self.arcs.partition_point(|&a| a <= from);
        let end = self.arcs.partition_point(|&a| a < to);
        if from <= to {
            (first..end).collect()
        } else {
            (first..n).chain(0..end).collect()
        }
    }
    /// The distance along the line between two positions, the short way round a closed line.
    fn apart(&self, a: f64, b: f64) -> f64 {
        let d = (a - b).abs();
        if self.closed {
            d.min(self.total - d)
        } else {
            d
        }
    }
}

fn direction(a: Point, b: Point) -> Point {
    let l = distance(a, b).max(1e-12);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

/// The angle `theta` turned the share `g` of the way to the grain, whichever way along
/// the grain is nearer.
fn follow(theta: f64, grain: Option<f64>, g: f64) -> f64 {
    let Some(bearing) = grain else {
        return theta;
    };
    let mut d = (bearing - theta).rem_euclid(PI);
    if d > FRAC_PI_2 {
        d -= PI;
    }
    theta + g.clamp(0., 1.) * d
}

/// The corner of a two-leg path from `a` to `b` whose legs run along the two of
/// `facets`, bearings from `grain`, nearest the chord's direction on either side; the
/// corner on the chord's left for a positive `side`. None where the facets cannot
/// bracket the chord.
fn facet_corner(a: Point, b: Point, grain: f64, facets: &[f64], side: f64) -> Option<Point> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let heading = d[1].atan2(d[0]);
    // Each bearing runs both ways; the nearest direction turning left of the chord and
    // the nearest turning right.
    let (mut left, mut right) = (None::<f64>, None::<f64>);
    for &f in facets {
        for dir in [grain + f, grain + f + PI] {
            let turn = (dir - heading + PI).rem_euclid(2. * PI) - PI;
            if turn > 1e-9 && left.is_none_or(|l| turn < l) {
                left = Some(turn);
            } else if turn < -1e-9 && right.is_none_or(|r| turn > r) {
                right = Some(turn);
            }
            if turn.abs() <= 1e-9 {
                return None;
            }
        }
    }
    let (l, r) = (left?, right?);
    if l >= FRAC_PI_2 || -r >= FRAC_PI_2 {
        return None;
    }
    // d = x·u + y·v along the left-turned direction u and the right-turned direction
    // v; leaving along u first puts the corner on the chord's left.
    let (u, v) = (
        [(heading + l).cos(), (heading + l).sin()],
        [(heading + r).cos(), (heading + r).sin()],
    );
    let det = u[0] * v[1] - u[1] * v[0];
    if det.abs() < 1e-12 {
        return None;
    }
    let x = (d[0] * v[1] - d[1] * v[0]) / det;
    let y = (u[0] * d[1] - u[1] * d[0]) / det;
    Some(if side > 0. {
        [a[0] + u[0] * x, a[1] + u[1] * x]
    } else {
        [a[0] + v[0] * y, a[1] + v[1] * y]
    })
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn ring_bounds(points: &[Point], pad: f64) -> Bounds {
    let mut b = Bounds(f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in points {
        b = Bounds(b.0.min(p[0]), b.1.min(p[1]), b.2.max(p[0]), b.3.max(p[1]));
    }
    Bounds(b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad)
}

/// Points with tags carried along: each new point takes the tag of the point before it.
fn densify_tagged(points: &[Point], tags: &[f64], step: f64) -> (Vec<Point>, Vec<f64>) {
    let mut out = Vec::with_capacity(points.len());
    let mut out_tags = Vec::with_capacity(points.len());
    for (i, &p) in points.iter().enumerate() {
        if i > 0 {
            let a = points[i - 1];
            let n = (distance(a, p) / step).ceil() as usize;
            for k in 1..n {
                let t = k as f64 / n as f64;
                out.push([a[0] + (p[0] - a[0]) * t, a[1] + (p[1] - a[1]) * t]);
                out_tags.push(tags[i - 1] + (tags[i] - tags[i - 1]) * t);
            }
        }
        out.push(p);
        out_tags.push(tags[i]);
    }
    (out, out_tags)
}

fn redensify(ring: &mut Ring, step: f64) {
    let n = ring.points.len();
    let mut points = Vec::with_capacity(n);
    let mut home = Vec::with_capacity(n);
    let count = if ring.closed { n } else { n.saturating_sub(1) };
    for i in 0..count {
        let (a, b) = (ring.points[i], ring.points[(i + 1) % n]);
        points.push(a);
        home.push(ring.home[i]);
        let m = (distance(a, b) / step).ceil() as usize;
        for k in 1..m {
            let t = k as f64 / m as f64;
            points.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            home.push(ring.home[i]);
        }
    }
    if !ring.closed {
        if let (Some(&p), Some(&h)) = (ring.points.last(), ring.home.last()) {
            points.push(p);
            home.push(h);
        }
    }
    ring.points = points;
    ring.home = home;
}

/// One stretch's figures read at one length, with its feature's trait applied to the rate.
struct Proposal<'a> {
    s: f64,
    width: f64,
    sign: f64,
    motif: &'a Motif,
    chance: Chance,
    grain: Option<f64>,
}

/// The lines already standing when an octave began, and those placed during it.
struct Occupied {
    standing: Segments,
    placed: Segments,
}

impl Occupied {
    /// Rings are owners from nought; fences follow them.
    fn of(rings: &[Ring], fences: &[Fence]) -> Self {
        Self {
            standing: Segments::of(
                rings
                    .iter()
                    .map(|r| (&r.points[..], r.closed))
                    .chain(fences.iter().map(|f| (&f.points[..], f.closed))),
            ),
            placed: Segments::default(),
        }
    }
    /// The standing and placed segments near `b`.
    fn near(&self, b: Bounds) -> (Vec<Segment>, Vec<Segment>) {
        (self.standing.gather(b), self.placed.gather(b))
    }
}

struct Cut {
    from: f64,
    to: f64,
    outline: Vec<Point>,
    home: f64,
}

impl Context<'_, '_> {
    /// Each stretch's weight at `home` on course `c`, summing to one.
    fn weights(&self, c: usize, home: f64, out: &mut Vec<f64>) {
        let course = &self.courses[c];
        let (total, blend) = (self.lengths[c], self.setting.blend.max(1e-9));
        out.clear();
        for st in &course.stretches {
            let ramp =
                |x: f64| smooth((x - st.from) / blend + 0.5) * smooth((st.to - x) / blend + 0.5);
            let w = if course.closed {
                ramp(home).max(ramp(home + total)).max(ramp(home - total))
            } else {
                ramp(home)
            };
            out.push(w);
        }
        let sum: f64 = out.iter().sum();
        if sum > 0. {
            out.iter_mut().for_each(|w| *w /= sum);
        }
    }

    fn motifs(&self, rings: &mut [Ring], k: u32, lambda: f64) {
        let mut occupied = Occupied::of(rings, self.fences);
        let mut weights = Vec::new();
        let mut cuts: Vec<Vec<Cut>> = (0..rings.len()).map(|_| Vec::new()).collect();
        for (ri, ring) in rings.iter().enumerate() {
            let course = &self.courses[ring.course];
            let measure = Measure::of(ring);
            let mut proposals = Vec::new();
            for (j, st) in course.stretches.iter().enumerate() {
                let c = st.character;
                for (name, motif, sign) in [("inlets", &c.inlets, 1.), ("capes", &c.capes, -1.)] {
                    let factor =
                        st.realization
                            .trait_factor(name, c.variation.spread, c.variation.coupling);
                    let rate = motif.rate.at(lambda) * factor / lambda;
                    if rate.is_nan() || rate <= 0. {
                        continue;
                    }
                    let chance = st
                        .realization
                        .part(name)
                        .about(&ring.key.to_le_bytes())
                        .nth(k as i32);
                    let mut s = 0.;
                    for i in 0.. {
                        let draw = chance.nth(i);
                        s += draw.wait([0., 0.], rate);
                        if s >= measure.total {
                            break;
                        }
                        let (_, _, home) = measure.at(ring, s);
                        self.weights(ring.course, home, &mut weights);
                        if draw.unit([1., 0.]) < weights[j] {
                            proposals.push(Proposal {
                                s,
                                width: lambda * (draw.unit([2., 0.]) - 0.5).exp2(),
                                sign,
                                motif,
                                chance: draw,
                                grain: st.grain,
                            });
                        }
                    }
                }
            }
            proposals.sort_by(|a, b| a.s.total_cmp(&b.s));
            let mut taken: Vec<(f64, f64)> = Vec::new();
            for p in &proposals {
                if taken
                    .iter()
                    .any(|&(s, w)| measure.apart(s, p.s) < w + p.width)
                {
                    continue;
                }
                if let Some(cut) = self.cut(ri, ring, &measure, p, &occupied) {
                    occupied.placed.add(&cut.outline, false);
                    taken.push((p.s, p.width));
                    cuts[ri].push(cut);
                }
            }
        }
        for (ring, cuts) in rings.iter_mut().zip(cuts) {
            if !cuts.is_empty() {
                splice(ring, cuts);
            }
        }
    }

    /// The outline of one inlet or cape, if it fits.
    fn cut(
        &self,
        ri: usize,
        ring: &Ring,
        measure: &Measure,
        p: &Proposal<'_>,
        occupied: &Occupied,
    ) -> Option<Cut> {
        let w = p.width;
        let fits = if ring.closed {
            measure.total >= 4. * w
        } else {
            p.s >= w && p.s + w <= measure.total
        };
        if !fits {
            return None;
        }
        let (a, _, _) = measure.at(ring, p.s - w / 2.);
        let (b, _, _) = measure.at(ring, p.s + w / 2.);
        let (c, t, home) = measure.at(ring, p.s);
        let n = [-t[1], t[0]];
        let theta0 = (p.sign * n[1]).atan2(p.sign * n[0]);
        let m = p.motif;
        let depth = w * m.aspect.at(w) * (m.spread.at(w) * p.chance.bell([3., 0.])).exp();
        let lean = m.lean.at(w);
        let reach = 2. * depth + w;
        let away = |theta: f64| {
            let head = [c[0] + depth * theta.cos(), c[1] + depth * theta.sin()];
            self.base
                .nearest(head, reach, |_| false)
                .map_or(reach, |(d, _)| d)
        };
        let (plus, minus) = (away(theta0 + lean), away(theta0 - lean));
        let side = if (plus - minus).abs() < w / 4. {
            p.chance.signed([4., 0.]).signum()
        } else if plus > minus {
            1.
        } else {
            -1.
        };
        let mut theta = follow(theta0 + side * lean, p.grain, m.grain.at(w));
        let steps = (depth / (w / 2.)).ceil().max(2.);
        let h = depth / steps;
        let steps = steps as usize;
        let turn = m.wander.at(w) * (h / w).sqrt();
        let taper = m.taper.at(w).clamp(0., 1.);
        let mut axis = vec![(c, theta)];
        for i in 1..=steps {
            theta += turn * p.chance.bell([5., i as f64]);
            let q = axis[i - 1].0;
            axis.push(([q[0] + h * theta.cos(), q[1] + h * theta.sin()], theta));
        }
        let half = |i: usize| (w / 2.) * (1. - (1. - taper) * i as f64 / steps as f64);
        let flank = |i: usize, s: f64| {
            let (q, th) = axis[i];
            let r = half(i) * s * p.sign;
            [q[0] - r * th.sin(), q[1] + r * th.cos()]
        };
        let mut points = vec![a];
        let mut tags = vec![w / 2.];
        for i in 1..=steps {
            points.push(flank(i, 1.));
            tags.push(half(i));
        }
        let (q, th) = axis[steps];
        let r = half(steps);
        let start = th + p.sign * FRAC_PI_2;
        for k in 1..4 {
            let phi = start - p.sign * FRAC_PI_4 * f64::from(k);
            points.push([q[0] + r * phi.cos(), q[1] + r * phi.sin()]);
            tags.push(r);
        }
        for i in (1..=steps).rev() {
            points.push(flank(i, -1.));
            tags.push(half(i));
        }
        points.push(b);
        tags.push(w / 2.);
        let (outline, tags) = densify_tagged(&points, &tags, self.spacing);
        let from = p.s - w / 2.;
        let to = p.s + w / 2.;
        // The outline as it will stand spliced into the line, with a mouth's width of the
        // line kept either side, must not cross itself: this tests the joints too.
        let mut spliced: Vec<Point> = measure
            .between(from - w, from)
            .into_iter()
            .map(|i| ring.points[i])
            .collect();
        spliced.extend_from_slice(&outline);
        spliced.extend(
            measure
                .between(to, to + w)
                .into_iter()
                .map(|i| ring.points[i]),
        );
        if !Segments::of([(&spliced[..], false)]).crossings().is_empty() {
            return None;
        }
        // The stretch the outline replaces may be crossed; the line a mouth's width either
        // side of it may come close but not be crossed.
        let replaced = |s: &Segment| {
            let span = distance(s.a, s.b);
            s.owner == ri
                && measure.apart(measure.arcs[s.order] + span / 2., p.s) <= (w + span) / 2.
        };
        let near_mouth = |s: &Segment| {
            s.owner == ri && measure.apart(measure.arcs[s.order], p.s) <= w + 2. * self.spacing
        };
        let reach = tags.iter().copied().fold(self.spacing, f64::max);
        let area_bounds = ring_bounds(&outline, reach);
        let (near_world, near_pending) = occupied.near(area_bounds);
        for seg in outline.windows(2) {
            if crosses_any(&near_world, seg[0], seg[1], replaced)
                || crosses_any(&near_pending, seg[0], seg[1], |_| false)
            {
                return None;
            }
        }
        let last = outline.len() - 1;
        for (i, &q) in outline.iter().enumerate().take(last).skip(1) {
            let clear = tags[i].max(self.spacing);
            if within_reach(&near_world, q, clear, near_mouth)
                || within_reach(&near_pending, q, clear, |_| false)
            {
                return None;
            }
        }
        let mut area = outline.clone();
        area.extend(
            measure
                .between(from, to)
                .into_iter()
                .rev()
                .map(|i| ring.points[i]),
        );
        if near_world
            .iter()
            .any(|s| !near_mouth(s) && inside(&area, s.a))
            || near_pending.iter().any(|s| inside(&area, s.a))
        {
            return None;
        }
        Some(Cut {
            from,
            to,
            outline,
            home,
        })
    }

    fn roughen(&self, rings: &mut [Ring], k: u32, lambda: f64) {
        let field = self.setting.field.nth(k as i32);
        let noise = field.noise(lambda, 1);
        let patches = field.about(b"patches").noise(lambda * 4., 2);
        let moments = Moments::of(&noise, lambda);
        let mut weights = Vec::new();
        let mut moves: Vec<Vec<Point>> = Vec::with_capacity(rings.len());
        for ring in rings.iter() {
            let course = &self.courses[ring.course];
            let n = ring.points.len();
            let figures: Vec<[f64; 7]> = course
                .stretches
                .iter()
                .map(|st| {
                    let r = &st.character.roughness;
                    let v = st.character.variation;
                    [
                        r.amplitude.at(lambda)
                            * st.realization.trait_factor("rough", v.spread, v.coupling),
                        r.cusp.at(lambda),
                        r.skew.at(lambda),
                        r.patchiness.at(lambda),
                        r.grain.at(lambda).max(1e-6),
                        st.grain.map_or(0., |b| (2. * b).cos()),
                        st.grain.map_or(0., |b| (2. * b).sin()),
                    ]
                })
                .collect();
            if figures.iter().all(|f| f[0] == 0.) {
                moves.push(vec![[0., 0.]; n]);
                continue;
            }
            let measure = Measure::of(ring);
            let mut swing = vec![0.; n];
            let mut size = vec![0.; n];
            for i in 0..n {
                self.weights(ring.course, ring.home[i], &mut weights);
                let mut f = [0.; 7];
                for (w, g) in weights.iter().zip(&figures) {
                    for (x, y) in f.iter_mut().zip(g) {
                        *x += w * y;
                    }
                }
                let p = ring.points[i];
                // Grain bearings blend as doubled angles; where stretches disagree the
                // stretch along the grain fades with their agreement.
                let coherence = f[5].hypot(f[6]);
                let q = if coherence > 0. {
                    let (s, c) = (f[6].atan2(f[5]) / 2.).sin_cos();
                    let along = 1. + (f[4] - 1.) * coherence;
                    [(p[0] * c + p[1] * s) / along, -p[0] * s + p[1] * c]
                } else {
                    p
                };
                let v = noise.signed(q);
                let shaped = (1. - f[1]) * v + f[1] * (1. - 2. * v.abs());
                swing[i] = shaped + f[2] * shaped * shaped - moments.swing(f[1], f[2]);
                let ends = if ring.closed {
                    1.
                } else {
                    let s = measure.arcs[i];
                    smooth(s.min(measure.total - s) / lambda)
                };
                size[i] = f[0] * lambda * (f[3] * patches.signed(p)).exp() * ends;
            }
            let normals = |i: usize| {
                let before = if ring.closed {
                    (i + n - 1) % n
                } else {
                    i.saturating_sub(1)
                };
                let after = if ring.closed {
                    (i + 1) % n
                } else {
                    (i + 1).min(n - 1)
                };
                left_of(ring.points[before], ring.points[after])
            };
            moves.push(
                (0..n)
                    .map(|i| {
                        let d = -size[i] * swing[i];
                        let l = normals(i);
                        [l[0] * d, l[1] * d]
                    })
                    .collect(),
            );
        }
        self.apply(rings, &moves, (lambda / self.spacing).ceil() as isize);
    }

    /// Draw each run of line as long as the octave along the two facet bearings that
    /// bracket the run's own direction, its corner on the side the run already bends
    /// to, so facets drawn at broader octaves stand and each octave splits them again.
    /// A run that doubles back on itself, round the head of an inlet or a cape, is left
    /// as it is.
    fn facet(&self, rings: &mut [Ring], k: u32, lambda: f64) {
        let mut weights = Vec::new();
        let moves: Vec<Vec<Point>> = rings
            .iter()
            .map(|ring| {
                let course = &self.courses[ring.course];
                let n = ring.points.len();
                let mut moves = vec![[0., 0.]; n];
                let strength: Vec<f64> = course
                    .stretches
                    .iter()
                    .map(|st| {
                        let r = &st.character.roughness;
                        if r.facets.is_empty() {
                            0.
                        } else {
                            r.facet.at(lambda).clamp(0., 1.)
                        }
                    })
                    .collect();
                if strength.iter().all(|&s| s == 0.) || n < 3 {
                    return moves;
                }
                let measure = Measure::of(ring);
                if measure.total < 2. * lambda {
                    return moves;
                }
                let runs = (measure.total / lambda).round().max(1.) as usize;
                let step = measure.total / runs as f64;
                // Each ring and octave starts its runs at its own place along the line,
                // so the runs of one octave do not end where the last octave's did.
                let start = if ring.closed {
                    step * (mix(ring.key ^ (u64::from(k) << 40)) as f64 / u64::MAX as f64)
                } else {
                    0.
                };
                for run in 0..runs {
                    let (sa, sb) = (start + run as f64 * step, start + (run + 1) as f64 * step);
                    let (a, _, home) = measure.at(ring, sa);
                    let (b, _, _) = measure.at(ring, sb);
                    let chord = distance(a, b);
                    if chord < 1e-9 || step > 1.5 * chord {
                        continue;
                    }
                    self.weights(ring.course, home, &mut weights);
                    let s: f64 = weights.iter().zip(&strength).map(|(w, s)| w * s).sum();
                    // Where stretches meet the run takes the bearings of the one that
                    // weighs most there: a line runs along one set of joints or another.
                    let strongest = weights
                        .iter()
                        .enumerate()
                        .max_by(|x, y| x.1.total_cmp(y.1))
                        .map(|(i, _)| i);
                    let (Some(i), true) = (strongest, s > 0.) else {
                        continue;
                    };
                    let st = &course.stretches[i];
                    let bearing = st.grain.unwrap_or(0.);
                    let inside = measure.between(sa, sb);
                    if inside.is_empty() {
                        continue;
                    }
                    // Which side of the chord the run bends to now.
                    let across = left_of(a, b);
                    let bend: f64 = inside
                        .iter()
                        .map(|&i| {
                            let p = ring.points[i];
                            (p[0] - a[0]) * across[0] + (p[1] - a[1]) * across[1]
                        })
                        .sum();
                    let side = if bend.abs() > 1e-9 * chord {
                        bend.signum()
                    } else if mix(ring.key ^ (u64::from(k) << 40) ^ (run as u64) << 8) & 1 == 0 {
                        1.
                    } else {
                        -1.
                    };
                    let Some(corner) =
                        facet_corner(a, b, bearing, &st.character.roughness.facets, side)
                    else {
                        continue;
                    };
                    let (first, second) = (distance(a, corner), distance(corner, b));
                    let path = first + second;
                    let ends = |s: f64| {
                        if ring.closed {
                            1.
                        } else {
                            smooth(s.min(measure.total - s) / lambda)
                        }
                    };
                    for &i in &inside {
                        let mut at = measure.arcs[i] - sa;
                        if ring.closed {
                            at = at.rem_euclid(measure.total);
                        }
                        let u = (at / step).clamp(0., 1.) * path;
                        let target = if u <= first {
                            let t = u / first.max(1e-12);
                            [a[0] + (corner[0] - a[0]) * t, a[1] + (corner[1] - a[1]) * t]
                        } else {
                            let t = (u - first) / second.max(1e-12);
                            [
                                corner[0] + (b[0] - corner[0]) * t,
                                corner[1] + (b[1] - corner[1]) * t,
                            ]
                        };
                        let p = ring.points[i];
                        let w = s * ends(measure.arcs[i]);
                        moves[i] = [(target[0] - p[0]) * w, (target[1] - p[1]) * w];
                    }
                }
                moves
            })
            .collect();
        self.apply(rings, &moves, (lambda / self.spacing).ceil() as isize);
    }

    /// Settle each line below the coarsest length: the corners and kinks of its sampling
    /// are no organisation of the coast, so the line follows its course smoothed along
    /// its length. Open lines keep their ends; a loop too short to hold the coarsest
    /// length settles over a third of its own radius, so it keeps its size. No point
    /// moves past half its distance to another line, so nothing is passed over whole.
    fn settle(&self, rings: &mut [Ring]) {
        let widest = self.setting.coarsest / 6.;
        let reach = (3. * widest / self.spacing).ceil() as isize;
        let others = Occupied::of(rings, self.fences).standing;
        let moves: Vec<Vec<Point>> = rings
            .iter()
            .enumerate()
            .map(|(r, ring)| {
                let n = ring.points.len() as isize;
                let measure = Measure::of(ring);
                let sigma = if ring.closed {
                    widest.min(measure.total / (6. * PI))
                } else {
                    widest
                };
                (0..n)
                    .map(|i| {
                        let mut sum = [0., 0.];
                        let mut weight = 0.;
                        let s = measure.arcs[i as usize];
                        for j in i - reach..=i + reach {
                            let q = if ring.closed {
                                j.rem_euclid(n)
                            } else if (0..n).contains(&j) {
                                j
                            } else {
                                continue;
                            } as usize;
                            let gap = measure.apart(s, measure.arcs[q]);
                            let w = (-0.5 * (gap / sigma).powi(2)).exp();
                            sum = [
                                sum[0] + w * ring.points[q][0],
                                sum[1] + w * ring.points[q][1],
                            ];
                            weight += w;
                        }
                        let p = ring.points[i as usize];
                        let ends = if ring.closed {
                            1.
                        } else {
                            smooth(s.min(measure.total - s) / self.setting.coarsest)
                        };
                        let d = [
                            (sum[0] / weight - p[0]) * ends,
                            (sum[1] / weight - p[1]) * ends,
                        ];
                        let length = d[0].hypot(d[1]);
                        let room = others
                            .nearest(p, 2. * length, |s| s.owner == r)
                            .map_or(f64::INFINITY, |(gap, _)| gap / 2.);
                        let keep = if length > room { room / length } else { 1. };
                        [d[0] * keep, d[1] * keep]
                    })
                    .collect()
            })
            .collect();
        self.apply(rings, &moves, reach);
    }

    /// Move each line's points by `moves`, withholding a move over `reach` points about
    /// wherever it would make lines cross or cross a fence.
    fn apply(&self, rings: &mut [Ring], moves: &[Vec<Point>], reach: isize) {
        let mut scale: Vec<Vec<f64>> = rings.iter().map(|r| vec![1.; r.points.len()]).collect();
        let moved = |scale: &[Vec<f64>]| -> Vec<Vec<Point>> {
            rings
                .iter()
                .zip(moves)
                .zip(scale)
                .map(|((r, m), s)| {
                    r.points
                        .iter()
                        .zip(m)
                        .zip(s)
                        .map(|((p, d), s)| [p[0] + d[0] * s, p[1] + d[1] * s])
                        .collect()
                })
                .collect()
        };
        // Where a swing would make lines cross, it is halved over a wavelength about the
        // crossing, then halved again, then withheld; only the segments it touched are
        // tested again. Each pass withholds more, and the lines before the move did not
        // cross, so the passes end with lines that do not cross.
        let mut check: Option<Vec<(usize, usize)>> = None;
        for pass in 0..64 {
            let candidate = moved(&scale);
            let index = Segments::of(
                candidate
                    .iter()
                    .zip(rings.iter())
                    .map(|(p, r)| (&p[..], r.closed))
                    .chain(self.fences.iter().map(|f| (&f.points[..], f.closed))),
            );
            let crossings = match &check {
                None => index.crossings(),
                Some(list) => index.crossings_of(list),
            };
            if crossings.is_empty() {
                for (ring, points) in rings.iter_mut().zip(candidate) {
                    ring.points = points;
                }
                return;
            }

            let mut marked = std::collections::BTreeSet::new();
            for s in crossings
                .iter()
                .flat_map(|(x, y)| [x, y])
                .filter(|s| s.owner < rings.len())
            {
                let n = rings[s.owner].points.len() as isize;
                for v in s.order as isize - reach..=s.order as isize + reach + 1 {
                    if rings[s.owner].closed {
                        marked.insert((s.owner, v.rem_euclid(n) as usize));
                    } else if (0..n).contains(&v) {
                        marked.insert((s.owner, v as usize));
                    }
                }
            }
            let mut list = Vec::with_capacity(marked.len() * 2);
            for &(o, v) in &marked {
                scale[o][v] = if pass < 2 { scale[o][v] * 0.5 } else { 0. };
                let n = rings[o].points.len();
                let segments = if rings[o].closed { n } else { n - 1 };
                if v < segments {
                    list.push((o, v));
                }
                if v > 0 {
                    list.push((o, v - 1));
                } else if rings[o].closed {
                    list.push((o, n - 1));
                }
            }
            list.sort_unstable();
            list.dedup();
            check = Some(list);
        }
    }

    fn detach(&self, rings: &mut Vec<Ring>, k: u32, lambda: f64) {
        let mut occupied = Occupied::of(rings, self.fences);
        let standing = rings.len();
        let mut born = Vec::new();
        let mut weights = Vec::new();
        for ring in rings.iter().take(self.courses.len()) {
            let course = &self.courses[ring.course];
            let measure = Measure::of(ring);
            for (j, st) in course.stretches.iter().enumerate() {
                let d = &st.character.detached;
                let v = st.character.variation;
                let rate = d.rate.at(lambda)
                    * st.realization
                        .trait_factor("detached", v.spread, v.coupling)
                    / lambda;
                if rate.is_nan() || rate <= 0. {
                    continue;
                }
                let chance = st
                    .realization
                    .part("detached")
                    .about(&ring.key.to_le_bytes())
                    .nth(k as i32);
                let mut s = 0.;
                for i in 0.. {
                    let draw = chance.nth(i);
                    s += draw.wait([0., 0.], rate);
                    if s >= measure.total {
                        break;
                    }
                    let (_, _, home) = measure.at(ring, s);
                    self.weights(ring.course, home, &mut weights);
                    if draw.unit([1., 0.]) >= weights[j] {
                        continue;
                    }
                    let length = lambda * (draw.unit([2., 0.]) - 0.5).exp2();
                    let offset = d.offset.at(length) * length;
                    let parallel = d.parallel.at(length).clamp(0., 1.);
                    let along = d.spread.at(length) * length;
                    let across = along * (1. - parallel);
                    let extra = d.members.at(length) - 1.;
                    let mut members = 1;
                    if extra > 0. {
                        let mut u = 0.;
                        loop {
                            u += draw.nth(members).wait([6., 0.], extra);
                            if u >= 1. {
                                break;
                            }
                            members += 1;
                        }
                    }
                    for m in 0..members {
                        let member = draw.about(&(m as u32).to_le_bytes());
                        let (a, b) = (member.bell([7., 0.]), member.bell([8., 0.]));
                        let long = length * (member.unit([9., 0.]) - 0.5).exp2();
                        let wide = long / d.elongation.at(length).max(1.);
                        // A member keeps to its own stretch of shore, and to the shore's
                        // run over its length rather than the bends finer than it.
                        let at = s + along * a;
                        let (c, _, home) = measure.at(ring, at);
                        let (before, _, _) = measure.at(ring, at - long / 2.);
                        let (after, _, _) = measure.at(ring, at + long / 2.);
                        let t = direction(before, after);
                        let sea = [t[1], -t[0]];
                        let along_shore = t[1].atan2(t[0]);
                        let theta =
                            along_shore + (1. - parallel) * FRAC_PI_2 * member.signed([10., 0.]);
                        let theta = follow(theta, st.grain, d.grain.at(length));
                        // Each body stands clear of the shore by its own extent across it.
                        let turn = theta - along_shore;
                        let reach_out = (turn.sin().abs() * long + turn.cos().abs() * wide) / 2.;
                        let out = offset + reach_out + across * b.abs();
                        let pos = [c[0] + sea[0] * out, c[1] + sea[1] * out];
                        let outline = ellipse(pos, long, wide, theta, self.spacing);
                        let reach = 2. * (offset + length + 3. * along);
                        if occupied
                            .standing
                            .right_of_owners(pos, reach, wide, |o| o < standing)
                            != Some(true)
                            || occupied
                                .standing
                                .right_of_owners(pos, reach, wide, |o| o >= standing)
                                == Some(true)
                            || occupied.placed.right_of(pos, wide * 4., wide) == Some(false)
                            || !clear(&outline, wide / 2., &occupied)
                        {
                            continue;
                        }
                        occupied.placed.add(&outline, true);
                        born.push(Ring {
                            home: vec![home; outline.len()],
                            points: outline,
                            course: ring.course,
                            closed: true,
                            key: mix(ring.key
                                ^ mix(u64::from(k) << 48
                                    | (j as u64) << 40
                                    | (i as u64) << 12
                                    | m as u64)),
                        });
                    }
                }
            }
        }
        rings.extend(born);
    }
}

/// Whether a closed outline crosses nothing, keeps `clear` from every line and swallows none.
fn clear(outline: &[Point], clear: f64, occupied: &Occupied) -> bool {
    let (near_world, near_pending) = occupied.near(ring_bounds(outline, clear));
    let n = outline.len();
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        if crosses_any(&near_world, a, b, |_| false)
            || crosses_any(&near_pending, a, b, |_| false)
            || within_reach(&near_world, a, clear, |_| false)
            || within_reach(&near_pending, a, clear, |_| false)
        {
            return false;
        }
    }
    !(near_world.iter().any(|s| inside(outline, s.a))
        || near_pending.iter().any(|s| inside(outline, s.a)))
}

/// What one octave of the field averages to, so that sharpened and skewed swings can be
/// centred on the line without reading the rest of the line.
struct Moments {
    v: f64,
    abs: f64,
    square: f64,
    signed_abs: f64,
}

impl Moments {
    fn of(noise: &crate::chance::Noise, lambda: f64) -> Self {
        let (mut v, mut abs, mut square, mut signed_abs) = (0., 0., 0., 0.);
        let n = 64;
        for i in 0..n {
            for j in 0..n {
                let x = noise.signed([
                    lambda * (i as f64 * std::f64::consts::SQRT_2 + 0.31),
                    lambda * (j as f64 * std::f64::consts::E + 0.73),
                ]);
                v += x;
                abs += x.abs();
                square += x * x;
                signed_abs += x * x.abs();
            }
        }
        let count = f64::from(n * n);
        Self {
            v: v / count,
            abs: abs / count,
            square: square / count,
            signed_abs: signed_abs / count,
        }
    }
    /// The mean of a swing sharpened by `cusp` and skewed by `skew`.
    fn swing(&self, cusp: f64, skew: f64) -> f64 {
        let c = cusp;
        let ridge = 1. - 2. * self.abs;
        let shaped = (1. - c) * self.v + c * ridge;
        let shaped_square = (1. - c).powi(2) * self.square
            + 2. * c * (1. - c) * (self.v - 2. * self.signed_abs)
            + c * c * (1. - 4. * self.abs + 4. * self.square);
        shaped + skew * shaped_square
    }
}

/// A left-handed ellipse `long` by `wide` about `centre`, its long axis at `theta`.
fn ellipse(centre: Point, long: f64, wide: f64, theta: f64, spacing: f64) -> Vec<Point> {
    let around = PI * (long + wide) / 2.;
    let n = ((around / spacing).ceil() as usize).max(8);
    let (s, c) = theta.sin_cos();
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            let (x, y) = (long / 2. * a.cos(), wide / 2. * a.sin());
            [centre[0] + x * c - y * s, centre[1] + x * s + y * c]
        })
        .collect()
}

/// Replace each cut's stretch of the ring with its outline.
fn splice(ring: &mut Ring, mut cuts: Vec<Cut>) {
    let measure = Measure::of(ring);
    let n = ring.points.len();
    let total = measure.total;
    for cut in &mut cuts {
        if ring.closed {
            cut.from = cut.from.rem_euclid(total);
            cut.to = cut.to.rem_euclid(total);
        }
    }
    let dropped = |s: f64| {
        cuts.iter().any(|c| {
            if c.from <= c.to {
                s > c.from && s < c.to
            } else {
                s > c.from || s < c.to
            }
        })
    };
    let mut points = Vec::with_capacity(n);
    let mut home = Vec::with_capacity(n);
    for i in 0..n {
        let s = measure.arcs[i];
        if !dropped(s) {
            points.push(ring.points[i]);
            home.push(ring.home[i]);
        }
        let next = if i + 1 < n {
            measure.arcs[i + 1]
        } else {
            total
        };
        for c in cuts.iter().filter(|c| c.from >= s && c.from < next) {
            points.extend_from_slice(&c.outline);
            home.extend(std::iter::repeat_n(c.home, c.outline.len()));
        }
    }
    ring.points = points;
    ring.home = home;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{describe, Detached, Roughness, ScaleCurve, Shore, Variation};

    fn flat(v: f64) -> ScaleCurve {
        ScaleCurve::flat(v)
    }

    fn rough(amplitude: f64, cusp: f64) -> Character {
        Character {
            roughness: Roughness {
                amplitude: flat(amplitude),
                cusp: flat(cusp),
                ..Roughness::none()
            },
            ..Character::plain()
        }
    }

    fn inlets(rate: ScaleCurve, aspect: f64) -> Motif {
        Motif {
            rate,
            aspect: flat(aspect),
            spread: flat(0.3),
            taper: flat(0.5),
            wander: flat(0.1),
            ..Motif::none()
        }
    }

    fn fjord() -> Character {
        Character {
            inlets: inlets(flat(0.12), 4.),
            ..rough(0.04, 0.)
        }
    }

    fn barrier() -> Character {
        Character {
            detached: Detached {
                rate: flat(0.5),
                members: flat(3.),
                offset: flat(0.3),
                spread: flat(1.),
                elongation: flat(8.),
                parallel: flat(1.),
                grain: flat(0.),
            },
            ..rough(0.02, 0.)
        }
    }

    fn headland() -> Character {
        Character {
            capes: inlets(flat(0.1), 0.8),
            ..rough(0.15, 0.9)
        }
    }

    fn line() -> Vec<Point> {
        (0..=30).map(|i| [i as f64 * 1_000., 0.]).collect()
    }

    fn setting(seed: i32) -> Setting {
        Setting {
            finest: 200.,
            coarsest: 8_000.,
            blend: 2_000.,
            field: Chance::named(seed, "test.field"),
        }
    }

    fn run(character: &Character, seed: i32) -> Shaped {
        run_on(line(), false, character, seed)
    }

    fn run_on(points: Vec<Point>, closed: bool, character: &Character, seed: i32) -> Shaped {
        let course = Course {
            points,
            closed,
            stretches: vec![Stretch {
                from: f64::MIN,
                to: f64::MAX,
                character,
                realization: Realization::new(Chance::named(seed, "test.feature")),
                grain: None,
            }],
        };
        let shaped = shape(&[course], &[], &setting(seed));
        assert_valid(&shaped, closed);
        shaped
    }

    fn assert_valid(shaped: &Shaped, closed: bool) {
        let lines = shaped
            .courses
            .iter()
            .map(|c| (&c[..], closed))
            .chain(shaped.bodies.iter().map(|b| (&b.ring[..], true)));
        let crossings = Segments::of(lines).crossings();
        assert!(crossings.is_empty(), "{} crossings", crossings.len());
    }

    fn shore(shaped: &Shaped) -> Shore {
        Shore {
            courses: shaped.courses.clone(),
            rings: shaped
                .bodies
                .iter()
                .map(|b| {
                    let mut r = b.ring.clone();
                    r.push(r[0]);
                    r
                })
                .collect(),
        }
    }

    fn length(line: &[Point]) -> f64 {
        line.windows(2).map(|w| distance(w[0], w[1])).sum()
    }

    #[test]
    fn a_distant_course_cannot_reroll_a_features_inlets_or_islets() {
        let character = Character {
            detached: barrier().detached,
            ..fjord()
        };
        let course = |id, y| Course {
            points: line().into_iter().map(|[x, _]| [x, y]).collect(),
            closed: false,
            stretches: vec![Stretch {
                from: 0.,
                to: 30_000.,
                character: &character,
                realization: Realization::new(Chance::named(id, "test.feature")),
                grain: None,
            }],
        };
        let a = course(1, 0.);
        let b = course(2, 1_000_000.);
        let first = shape(&[a.clone(), b.clone()], &[], &setting(1));
        let last = shape(&[b, a], &[], &setting(1));
        let islets = |s: &Shaped, index| {
            s.bodies
                .iter()
                .filter(|b| b.course == index)
                .map(|b| b.home)
                .collect::<Vec<_>>()
        };
        assert!(!islets(&first, 0).is_empty());
        assert_eq!(islets(&first, 0), islets(&last, 1));
        assert_eq!(first.courses[0], last.courses[1]);
    }

    #[test]
    fn keeps_its_ends_and_the_shape_above_its_band() {
        let base: Vec<Point> = (0..=40)
            .map(|i| {
                let x = i as f64 * 1_000.;
                [x, 3_000. * (x / 40_000. * std::f64::consts::TAU).sin()]
            })
            .collect();
        let shaped = run_on(base.clone(), false, &rough(0.1, 0.3), 1);
        let line = &shaped.courses[0];
        assert_eq!(line[0], base[0]);
        assert_eq!(line[line.len() - 1], base[base.len() - 1]);
        let index = Segments::of([(&base[..], false)]);
        let farthest = line
            .iter()
            .map(|&p| index.nearest(p, 1e7, |_| false).map_or(1e7, |(d, _)| d))
            .fold(0., f64::max);
        assert!(farthest > 100., "the band adds detail: {farthest}");
        assert!(farthest < 2_000., "parent shape kept: {farthest}");
    }

    #[test]
    fn a_faceted_line_runs_along_its_facet_bearings_at_every_length() {
        // A line slanting 20° from east, between facet bearings of 0°, 60° and 120°.
        let slant = 20_f64.to_radians();
        let slanted: Vec<Point> = (0..=30)
            .map(|i| {
                let s = f64::from(i) * 1_000.;
                [s * slant.cos(), s * slant.sin()]
            })
            .collect();
        let faceted = Character {
            roughness: Roughness {
                facet: flat(1.),
                facets: vec![0., PI / 3., 2. * PI / 3.],
                ..Roughness::none()
            },
            ..Character::plain()
        };
        // The share of the line's length running within 5° of a facet bearing.
        let on_facets = |line: &[Point]| {
            let (mut on, mut all) = (0., 0.);
            for w in line.windows(2) {
                let l = distance(w[0], w[1]);
                let heading = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]);
                let off = [0., PI / 3., 2. * PI / 3.]
                    .iter()
                    .map(|f| {
                        let d = (heading - f).rem_euclid(PI);
                        d.min(PI - d)
                    })
                    .fold(f64::INFINITY, f64::min);
                if off < 5_f64.to_radians() {
                    on += l;
                }
                all += l;
            }
            (on / all, all)
        };
        let (plain, _) =
            on_facets(&run_on(slanted.clone(), false, &Character::plain(), 1).courses[0]);
        assert!(plain < 0.05, "{plain}");
        for seed in 1..=3 {
            let shaped = run_on(slanted.clone(), false, &faceted, seed);
            let (share, length) = on_facets(&shaped.courses[0]);
            assert!(share > 0.7, "seed {seed}: {share}");
            assert!(length > 32_000., "{length}");
        }
        // A line that also swings is drawn back onto the facets at each finer octave, so
        // its swings of every length run along them.
        let swinging = |facet: f64| Character {
            roughness: Roughness {
                amplitude: flat(0.12),
                facet: flat(facet),
                ..faceted.roughness.clone()
            },
            ..Character::plain()
        };
        for seed in 1..=3 {
            let line =
                |f: f64| run_on(slanted.clone(), false, &swinging(f), seed).courses[0].clone();
            let ((rough, _), (cut, _)) = (on_facets(&line(0.)), on_facets(&line(1.)));
            assert!(cut > rough + 0.25, "seed {seed}: {cut} against {rough}");
        }
    }

    #[test]
    fn the_sampling_below_the_band_leaves_no_corners() {
        // A staircase with steps at half the coarsest length, as a grid of cells leaves,
        // shaped by a smooth character: its right-angled corners are no coast.
        let step = setting(1).coarsest / 2.;
        let mut stairs = vec![[0., 0.]];
        for i in 0..16 {
            let [x, y] = stairs[stairs.len() - 1];
            stairs.push(if i % 2 == 0 {
                [x + step, y]
            } else {
                [x, y - step]
            });
        }
        let line = &run_on(stairs, false, &rough(0., 0.), 1).courses[0];
        // The sharpest turn between chords a tenth of the coarsest length long, away from
        // the ends, which an open line keeps.
        let chord = step / 5.;
        let (first, last) = (line[0], line[line.len() - 1]);
        let mut points: Vec<Point> = Vec::new();
        for &p in line {
            if distance(p, first).min(distance(p, last)) < 2. * step {
                continue;
            }
            if points.last().is_none_or(|&q| distance(p, q) >= chord) {
                points.push(p);
            }
        }
        assert!(points.len() > 20, "{}", points.len());
        let sharpest = points
            .windows(3)
            .map(|w| {
                let (a, b) = (direction(w[0], w[1]), direction(w[1], w[2]));
                (a[0] * b[1] - a[1] * b[0])
                    .atan2(a[0] * b[0] + a[1] * b[1])
                    .abs()
            })
            .fold(0., f64::max);
        assert!(sharpest < 0.6, "sharpest turn {sharpest}");
    }

    #[test]
    fn one_character_shows_different_organisation_in_different_bands() {
        let banded = |fine: f64, coarse: f64| Character {
            roughness: Roughness {
                amplitude: ScaleCurve::new(&[(700., fine), (1_400., coarse)]),
                ..Roughness::none()
            },
            ..Character::plain()
        };
        let dimensions = |c: &Character| {
            let d = describe(&shore(&run(c, 2)), &[250., 2_000.]);
            [d.bands[0].dimension, d.bands[1].dimension]
        };
        let fine = dimensions(&banded(0.6, 0.));
        let coarse = dimensions(&banded(0., 0.6));
        assert!(
            fine[0] > coarse[0] + 0.04,
            "fine-rough {fine:?} coarse-rough {coarse:?}"
        );
        assert!(
            coarse[1] > fine[1] + 0.08,
            "fine-rough {fine:?} coarse-rough {coarse:?}"
        );
    }

    #[test]
    fn characters_separate_under_the_same_anchors() {
        let rulers = [500., 1_000., 2_000.];
        let f = describe(&shore(&run(&fjord(), 3)), &rulers);
        let b = describe(&shore(&run(&barrier(), 3)), &rulers);
        let h = describe(&shore(&run(&headland(), 3)), &rulers);
        let deep = |d: &crate::profile::Description| {
            d.bands
                .iter()
                .map(|b| b.inlets.per_km * b.inlets.aspect.max(0.))
                .sum::<f64>()
        };
        assert!(
            deep(&f) > 2. * deep(&b).max(deep(&h)),
            "{} {} {}",
            deep(&f),
            deep(&b),
            deep(&h)
        );
        assert!(b.bodies.count >= 4, "{}", b.bodies.count);
        assert!(
            b.bodies.elongation > 3. && b.bodies.parallel > 0.7,
            "{:?}",
            b.bodies
        );
        assert!(h.bodies.count <= 1 && f.bodies.count <= 1);
        let line_only = |c: &Character| {
            let s = run(c, 3);
            describe(
                &Shore {
                    courses: s.courses,
                    rings: Vec::new(),
                },
                &[500.],
            )
            .bands[0]
                .dimension
        };
        let (dh, db) = (line_only(&headland()), line_only(&barrier()));
        assert!(dh > db + 0.05, "{dh} vs {db}");
    }

    #[test]
    fn seeds_vary_the_realization_but_not_its_kind() {
        let one = run(&fjord(), 4);
        let two = run(&fjord(), 5);
        assert_ne!(one.courses[0], two.courses[0]);
        let growth = |s: &Shaped| length(&s.courses[0]) / 30_000.;
        let (a, b) = (growth(&one), growth(&two));
        assert!(a > 1.3 && b > 1.3 && a / b < 1.6 && b / a < 1.6, "{a} {b}");
    }

    #[test]
    fn a_blend_falls_between_its_characters() {
        let (a, b) = (fjord(), headland());
        let growth = |c: &Character| {
            (4..6).map(|s| length(&run(c, s).courses[0])).sum::<f64>() / (2. * 30_000.)
        };
        let (ga, gm, gb) = (growth(&a), growth(&a.mix(&b, 0.5)), growth(&b));
        let (low, high) = (ga.min(gb), ga.max(gb));
        assert!(gm > low * 0.95 && gm < high * 1.05, "{ga} {gm} {gb}");
    }

    #[test]
    fn a_stretch_changes_only_its_own_part_of_the_line() {
        let first = fjord();
        let one = |second: &Character| {
            let course = Course {
                points: line(),
                closed: false,
                stretches: vec![
                    Stretch {
                        from: f64::MIN,
                        to: 15_000.,
                        character: &first,
                        realization: Realization::new(Chance::named(6, "first")),
                        grain: None,
                    },
                    Stretch {
                        from: 15_000.,
                        to: f64::MAX,
                        character: second,
                        realization: Realization::new(Chance::named(6, "second")),
                        grain: None,
                    },
                ],
            };
            shape(&[course], &[], &setting(6)).courses.remove(0)
        };
        let (x, y) = (one(&headland()), one(&barrier()));
        let early = |l: &[Point]| {
            l.iter()
                .take_while(|p| p[0] < 9_000.)
                .copied()
                .collect::<Vec<_>>()
        };
        assert!(early(&x).len() > 20);
        assert_eq!(early(&x), early(&y));
        assert_ne!(x, y);
    }

    #[test]
    fn coupled_traits_rise_and_fall_together() {
        let correlation = |coupling: f64| {
            let character = Character {
                variation: Variation {
                    spread: 0.8,
                    coupling,
                },
                detached: barrier().detached,
                ..rough(0.12, 0.)
            };
            let (x, y): (Vec<f64>, Vec<f64>) = (0..16)
                .map(|i| {
                    let course = Course {
                        points: line(),
                        closed: false,
                        stretches: vec![Stretch {
                            from: f64::MIN,
                            to: f64::MAX,
                            character: &character,
                            realization: Realization::new(Chance::named(7, "feature").nth(i)),
                            grain: None,
                        }],
                    };
                    let s = shape(&[course], &[], &setting(7));
                    (
                        (length(&s.courses[0]) / 30_000.).ln(),
                        (s.bodies.len() as f64 + 1.).ln(),
                    )
                })
                .unzip();
            let n = x.len() as f64;
            let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
            let c: f64 = x.iter().zip(&y).map(|(a, b)| (a - mx) * (b - my)).sum();
            let vx: f64 = x.iter().map(|a| (a - mx).powi(2)).sum();
            let vy: f64 = y.iter().map(|b| (b - my).powi(2)).sum();
            c / (vx * vy).sqrt()
        };
        let (coupled, free) = (correlation(1.), correlation(0.));
        assert!(coupled > 0.5 && coupled > free + 0.3, "{coupled} vs {free}");
    }

    #[test]
    fn barrier_bodies_lie_along_a_rough_shore_close_off_it() {
        // A roughened shore, straight and curving: its local bends turn every short
        // segment, but a barrier island follows the shore's run over its own length,
        // where it stands, however far along the shore its cluster spreads.
        let radius = 12_000.;
        let bend: Vec<Point> = (0..=40)
            .map(|i| {
                let a = -1.4 + 2.8 * f64::from(i) / 40.;
                [radius * a.cos(), radius * a.sin()]
            })
            .collect();
        barriers_follow(line(), |p| (0., -p[1]));
        barriers_follow(bend, |p| {
            (p[1].atan2(p[0]) + FRAC_PI_2, p[0].hypot(p[1]) - radius)
        });
    }

    /// Barrier bodies drawn on `shore` lie along it and close off it: `off` gives the
    /// shore's bearing and the distance off it at a point out to sea.
    fn barriers_follow(shore: Vec<Point>, off: impl Fn(Point) -> (f64, f64)) {
        let character = Character {
            detached: barrier().detached,
            ..rough(0.12, 0.5)
        };
        let (mut turns, mut offsets, mut lengths) = (Vec::new(), Vec::new(), Vec::new());
        for seed in 1..4 {
            for body in run_on(shore.clone(), false, &character, seed).bodies {
                let (mut a, mut b, mut far) = (body.ring[0], body.ring[0], 0.);
                for &p in &body.ring {
                    for &q in &body.ring {
                        let d = distance(p, q);
                        if d > far {
                            (a, b, far) = (p, q, d);
                        }
                    }
                }
                let n = body.ring.len() as f64;
                let mid = body
                    .ring
                    .iter()
                    .fold([0., 0.], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n]);
                let (bearing, away) = off(mid);
                let turn = ((b[1] - a[1]).atan2(b[0] - a[0]) - bearing).rem_euclid(PI);
                turns.push(turn.min(PI - turn));
                offsets.push(away.abs());
                lengths.push(far);
            }
        }
        assert!(turns.len() > 10, "{}", turns.len());
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let worst = turns.iter().copied().fold(0., f64::max);
        assert!(
            mean(&turns) < 0.2,
            "mean turn from the shore {}",
            mean(&turns)
        );
        assert!(worst < 0.6, "worst turn from the shore {worst}");
        assert!(
            mean(&offsets) < 0.6 * mean(&lengths),
            "offset {} length {}",
            mean(&offsets),
            mean(&lengths)
        );
    }

    #[test]
    fn nothing_crosses_or_stands_beyond_a_fence() {
        let fence = Fence {
            points: vec![
                [3_000., -6_000.],
                [27_000., -6_000.],
                [27_000., 6_000.],
                [3_000., 6_000.],
            ],
            closed: true,
        };
        let points: Vec<Point> = (3..=27).map(|i| [i as f64 * 1_000., 0.]).collect();
        let character = Character {
            detached: barrier().detached,
            ..headland()
        };
        let course = Course {
            points,
            closed: false,
            stretches: vec![Stretch {
                from: f64::MIN,
                to: f64::MAX,
                character: &character,
                realization: Realization::new(Chance::named(9, "test.feature")),
                grain: None,
            }],
        };
        let shaped = shape(&[course], std::slice::from_ref(&fence), &setting(9));
        assert!(!shaped.bodies.is_empty());
        let lines = shaped
            .courses
            .iter()
            .map(|c| (&c[..], false))
            .chain(shaped.bodies.iter().map(|b| (&b.ring[..], true)))
            .chain([(&fence.points[..], true)]);
        assert!(Segments::of(lines).crossings().is_empty());
        for p in shaped
            .courses
            .iter()
            .flatten()
            .chain(shaped.bodies.iter().flat_map(|b| &b.ring))
        {
            assert!(inside(&fence.points, *p) || p[0] == 3_000. || p[0] == 27_000.);
        }
    }

    #[test]
    fn a_closed_outline_stays_closed_and_its_bodies_stand_outside_it() {
        let ring: Vec<Point> = (0..48)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 48.;
                [12_000. * a.cos(), 9_000. * a.sin()]
            })
            .collect();
        let character = Character {
            detached: barrier().detached,
            ..headland()
        };
        let shaped = run_on(ring, true, &character, 8);
        let outline = &shaped.courses[0];
        assert!(outline.len() > 48);
        assert!(!shaped.bodies.is_empty());
        for body in &shaped.bodies {
            assert!(!inside(outline, body.ring[0]));
        }
    }
}
