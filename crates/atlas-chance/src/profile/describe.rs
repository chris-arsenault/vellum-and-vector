//! Measures how a shore is organised at each physical scale, the same way for a real
//! coastline and for a generated one.
//!
//! A shore is a set of open courses and closed rings in metres, with land on the left of
//! each course. Every measure is taken per ruler: the shore is walked with dividers of
//! that length, so features shorter than the ruler drop out and features longer than it
//! remain. Comparing rulers shows how a coast's organisation changes with scale.
//!
//! - **Length and dimension.** The divider length at each ruler, and the Richardson
//!   dimension between a ruler and twice it: `1 + log₂(L(r) / L(2r))`. A straight shore
//!   has dimension one at every ruler; a fjord coast is far above one at the rulers its
//!   inlets span.
//! - **Persistence.** The mean cosine of the turn between consecutive divider steps. A
//!   smooth, gently curving shore is near one; a crenulate shore is near nought; a
//!   zigzag is negative.
//! - **Inlets and capes.** Places where the shore comes back within a mouth width of
//!   itself after running at least one and a half times that width. A ruler's band holds
//!   the mouths between half the ruler and the ruler. The loop the shore makes there
//!   with its mouth encloses sea (an inlet) or land (a cape, a peninsula). Only the
//!   outermost loop of each feature counts. Each gives its mouth, its depth (the
//!   farthest point from the mouth) and their ratio. A fjord 500 m wide and 8 km long is
//!   an inlet in the 500 m band with aspect 16. A wide shallow bay is an inlet in the band
//!   of its mouth with an aspect under one.
//! - **Nesting.** How many inlets with mouths from a sixteenth to half the ruler lie
//!   inside an inlet of this band.
//! - **Alignment.** Axial harmonics of the divider steps' bearings, weighted by length:
//!   `|mean e^{ikθ}|` for k = 2, 4 and 6. A shore running one way is high at k = 2; a
//!   shore that keeps to a few fixed bearings is high at the harmonic of their symmetry.
//! - **Bodies.** The closed rings: size, elongation, whether their long axis follows the
//!   nearest shore, how far they lie from it and how clustered they are.

use super::geometry::{Segment, Segments};
use std::f64::consts::PI;

type Point = [f64; 2];

/// Open courses with land on their left, and closed rings of land in either orientation.
#[derive(Clone, Debug, Default)]
pub struct Shore {
    pub courses: Vec<Vec<Point>>,
    pub rings: Vec<Vec<Point>>,
}

/// Runs of the shore to one side of its coarser walk, at one ruler.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Runs {
    /// Runs per kilometre of the coarser walk.
    pub per_km: f64,
    pub mouth_m: f64,
    pub depth_m: f64,
    /// Median of each run's depth over its mouth.
    pub aspect: f64,
}

/// The shore's organisation seen with one ruler.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Band {
    pub ruler_m: f64,
    pub length_m: f64,
    /// Richardson dimension between this ruler and twice it.
    pub dimension: f64,
    pub persistence: f64,
    pub inlets: Runs,
    pub capes: Runs,
    /// Finer inlets (mouths from a sixteenth to half the ruler) per inlet of this band.
    pub nesting: f64,
    /// Axial harmonics k = 2, 4, 6 of the divider bearings.
    pub alignment: [f64; 3],
}

/// The closed rings of a shore: islands, islets, reef rims.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bodies {
    pub count: usize,
    /// Bodies per kilometre of open shore, or of all shore when there is no open course.
    pub per_km: f64,
    /// Mean and spread of the natural log of area in square metres.
    pub log_area: [f64; 2],
    /// Median ratio of long to short axis.
    pub elongation: f64,
    /// Share of elongated bodies (ratio over 1.5) whose long axis lies within 30° of the
    /// nearest other shore.
    pub parallel: f64,
    /// Median distance to the nearest other shore, over the square root of the area.
    pub offset: f64,
    /// Clark–Evans ratio of nearest-neighbour spacing: under one clustered, one random,
    /// over one spaced.
    pub clustering: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Description {
    pub bands: Vec<Band>,
    pub bodies: Bodies,
}

/// Measures a shore with each ruler in metres.
pub fn describe(shore: &Shore, rulers: &[f64]) -> Description {
    let mut lines: Vec<Vec<Point>> = shore.courses.clone();
    lines.extend(shore.rings.iter().map(|r| land_left(r)));
    let rings_from = shore.courses.len();
    let bands = rulers
        .iter()
        .map(|&r| band(&lines, rings_from, r))
        .collect();
    let open: f64 = shore.courses.iter().map(|c| length(c)).sum();
    let all: f64 = lines.iter().map(|c| length(c)).sum();
    Description {
        bands,
        bodies: bodies(shore, if open > 0. { open } else { all }),
    }
}

/// A walk of one course with dividers: the points, and each point's arc position.
struct Walk {
    points: Vec<Point>,
    arcs: Vec<f64>,
}

fn walk(course: &[Point], ruler: f64) -> Walk {
    let mut points = vec![course[0]];
    let mut arcs = vec![0.];
    let mut arc = 0.;
    let mut here = course[0];
    // Where along the current segment the walk last stood, from nought to one.
    let mut start = 0.;
    let mut i = 0;
    while i + 1 < course.len() {
        let (a, b) = (course[i], course[i + 1]);
        // Every point before this one lies within the ruler of `here`, so the walk's next
        // point is where the segment leaves that circle: the larger root.
        let d = [b[0] - a[0], b[1] - a[1]];
        let f = [a[0] - here[0], a[1] - here[1]];
        let qa = d[0] * d[0] + d[1] * d[1];
        let qb = 2. * (f[0] * d[0] + f[1] * d[1]);
        let qc = f[0] * f[0] + f[1] * f[1] - ruler * ruler;
        let disc = qb * qb - 4. * qa * qc;
        let t = if start == 0. && qc >= 0. && points.len() > 1 {
            // Rounding left this segment's first vertex on or just beyond the circle.
            Some(0.)
        } else if qa > 0. && disc >= 0. {
            let t = (-qb + disc.sqrt()) / (2. * qa);
            (t > start + 1e-12 && t <= 1. + 1e-12).then_some(t.min(1.))
        } else {
            None
        };
        match t {
            Some(t) => {
                here = [a[0] + d[0] * t, a[1] + d[1] * t];
                points.push(here);
                arcs.push(arc + qa.sqrt() * t);
                start = t;
            }
            None => {
                arc += qa.sqrt();
                start = 0.;
                i += 1;
            }
        }
    }
    Walk { points, arcs }
}

/// Where `p`, known to lie on [a, b], sits along it from nought to one.
fn arc_on(p: Point, a: Point, b: Point) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let q = d[0] * d[0] + d[1] * d[1];
    if q == 0. {
        return 0.;
    }
    (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / q).clamp(0., 1.)
}

fn length(c: &[Point]) -> f64 {
    c.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

fn signed_area(r: &[Point]) -> f64 {
    r.windows(2)
        .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
        .sum::<f64>()
        / 2.
}

/// A ring turned anticlockwise, so its land lies on the left.
fn land_left(r: &[Point]) -> Vec<Point> {
    let mut ring = r.to_vec();
    if signed_area(&ring) < 0. {
        ring.reverse();
    }
    ring
}

/// Lines from `rings_from` on are closed rings.
fn band(lines: &[Vec<Point>], rings_from: usize, ruler: f64) -> Band {
    // Both rulers walk the same lines: open courses long enough for the coarser ruler,
    // and rings long enough that sixteen of its steps follow their outline rather than
    // cut across their curve.
    let walked: Vec<&Vec<Point>> = lines
        .iter()
        .enumerate()
        .filter(|&(i, c)| length(c) >= if i < rings_from { 4. } else { 32. } * ruler)
        .map(|(_, c)| c)
        .collect();
    let length_at = |r: f64| -> f64 { walked.iter().map(|c| walk_length(c, r)).sum() };
    let (fine, coarse) = (length_at(ruler), length_at(2. * ruler));
    let dimension = if fine > 0. && coarse > 0. {
        1. + (fine / coarse).log2()
    } else {
        f64::NAN
    };
    let mut turns = Moments::default();
    let mut harmonics = [[0.; 2]; 3];
    let mut weight = 0.;
    let mut inlets = Collected::default();
    let mut capes = Collected::default();
    let mut nesting = Moments::default();
    for c in lines.iter().filter(|c| length(c) >= 4. * ruler) {
        let w = walk(c, ruler);
        for s in w.points.windows(3) {
            let (h0, h1) = (heading(s[0], s[1]), heading(s[1], s[2]));
            turns.add((h1 - h0).cos());
        }
        for s in w.points.windows(2) {
            let h = heading(s[0], s[1]);
            let l = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
            for (k, acc) in harmonics.iter_mut().enumerate() {
                let m = 2. * (k + 1) as f64;
                acc[0] += l * (m * h).cos();
                acc[1] += l * (m * h).sin();
            }
            weight += l;
        }
        let baseline_m = walk_length(c, 32. * ruler);
        let here = pinches(c, ruler / 2., ruler);
        let finer = pinches(c, ruler / 16., ruler / 2.);
        for run in here.iter().filter(|r| r.inlet) {
            let inside = finer
                .iter()
                .filter(|f| f.inlet && f.arc[0] >= run.arc[0] && f.arc[1] <= run.arc[1])
                .count();
            nesting.add(inside as f64);
        }
        let (i, k): (Vec<_>, Vec<_>) = here.into_iter().partition(|r| r.inlet);
        inlets.take(i, baseline_m);
        capes.take(k, baseline_m);
    }
    let alignment = harmonics.map(|[c, s]| if weight > 0. { c.hypot(s) / weight } else { 0. });
    Band {
        ruler_m: ruler,
        length_m: fine,
        dimension,
        persistence: turns.mean(),
        inlets: inlets.summary(),
        capes: capes.summary(),
        nesting: nesting.mean(),
        alignment,
    }
}

fn heading(a: Point, b: Point) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0])
}

#[derive(Default)]
struct Moments {
    sum: f64,
    n: usize,
}
impl Moments {
    fn add(&mut self, v: f64) {
        self.sum += v;
        self.n += 1;
    }
    fn mean(&self) -> f64 {
        if self.n == 0 {
            f64::NAN
        } else {
            self.sum / self.n as f64
        }
    }
}

/// The divider length of a course with one ruler.
fn walk_length(c: &[Point], r: f64) -> f64 {
    let w = walk(c, r);
    let last = *w.points.last().unwrap_or(&c[0]);
    let end = c[c.len() - 1];
    (w.points.len() - 1) as f64 * r + (end[0] - last[0]).hypot(end[1] - last[1]).min(r)
}

struct Run {
    arc: [f64; 2],
    mouth: f64,
    depth: f64,
    /// Encloses sea rather than land.
    inlet: bool,
}

/// The shore resampled finely enough to find mouths down to `lo`, with a grid of its
/// points in cells of `hi`, and twice the signed area swept up to each point.
struct Loops {
    pts: Vec<Point>,
    arcs: Vec<f64>,
    grid: std::collections::BTreeMap<(i64, i64), Vec<usize>>,
    cell: f64,
    swept: Vec<f64>,
}
impl Loops {
    fn new(course: &[Point], lo: f64, hi: f64) -> Self {
        let w = walk(course, lo / 8.);
        let mut grid = std::collections::BTreeMap::<(i64, i64), Vec<usize>>::new();
        for (i, &p) in w.points.iter().enumerate() {
            grid.entry(((p[0] / hi).floor() as i64, (p[1] / hi).floor() as i64))
                .or_default()
                .push(i);
        }
        let pts = w.points;
        let mut swept = vec![0.; pts.len()];
        for k in 1..pts.len() {
            swept[k] = swept[k - 1] + pts[k - 1][0] * pts[k][1] - pts[k][0] * pts[k - 1][1];
        }
        Self {
            pts,
            arcs: w.arcs,
            grid,
            cell: hi,
            swept,
        }
    }
    fn chord(&self, i: usize, j: usize) -> f64 {
        (self.pts[j][0] - self.pts[i][0]).hypot(self.pts[j][1] - self.pts[i][1])
    }
    fn arc(&self, i: usize, j: usize) -> f64 {
        self.arcs[j] - self.arcs[i]
    }
    /// The loop from `i` to `j` closed by its mouth encloses sea: it turns clockwise
    /// with the land on the shore's left.
    fn encloses_sea(&self, i: usize, j: usize) -> bool {
        let (a, b) = (self.pts[i], self.pts[j]);
        self.swept[j] - self.swept[i] + b[0] * a[1] - a[0] * b[1] < 0.
    }
    /// The farthest end beyond `i` closing a loop with a mouth in (`lo`, `hi`].
    fn ends(&self, i: usize, lo: f64, hi: f64) -> Option<usize> {
        let p = self.pts[i];
        let (cx, cy) = (
            (p[0] / self.cell).floor() as i64,
            (p[1] / self.cell).floor() as i64,
        );
        let mut far = None;
        for x in cx - 1..=cx + 1 {
            for y in cy - 1..=cy + 1 {
                for &j in self.grid.get(&(x, y)).into_iter().flatten() {
                    let chord = self.chord(i, j);
                    if j > i
                        && far.is_none_or(|f| j > f)
                        && chord > lo
                        && chord <= hi
                        && self.arc(i, j) >= 1.5 * chord
                    {
                        far = Some(j);
                    }
                }
            }
        }
        far
    }
    /// Each kind's outermost loops among `spans`, which are ordered by start.
    fn outermost(&self, spans: &[(usize, usize)]) -> Vec<(usize, usize, bool)> {
        let mut out = vec![];
        for sea in [true, false] {
            let mut end = None;
            for &(i, j) in spans
                .iter()
                .filter(|&&(i, j)| self.encloses_sea(i, j) == sea)
            {
                if end.is_some_and(|e| i < e) {
                    continue;
                }
                end = Some(j);
                out.push((i, j, sea));
            }
        }
        out
    }
}

/// The outermost loops whose own mouths lie in (`lo`, `hi`] and whose shore runs at
/// least one and a half times the mouth. Each loop found is first drawn in to its
/// narrowest mouth, moving its ends inward while that narrows the mouth and the shore
/// still runs one and a half times it. A loop that is a narrower feature padded with
/// plain shore narrows out of the band and belongs to a finer one.
fn pinches(course: &[Point], lo: f64, hi: f64) -> Vec<Run> {
    if length(course) < 1.5 * lo {
        return vec![];
    }
    let l = Loops::new(course, lo, hi);
    let tighten = |(mut i, mut j): (usize, usize)| loop {
        let best = [(i + 1, j), (i, j - 1), (i + 1, j - 1)]
            .into_iter()
            .filter(|&(a, b)| a < b && l.arc(a, b) >= 1.5 * l.chord(a, b))
            .min_by(|x, y| l.chord(x.0, x.1).total_cmp(&l.chord(y.0, y.1)));
        match best {
            Some((a, b)) if l.chord(a, b) < l.chord(i, j) => (i, j) = (a, b),
            _ => return (i, j),
        }
    };
    let mut spans: Vec<_> = (0..l.pts.len())
        .filter_map(|i| l.ends(i, lo, hi).map(|j| tighten((i, j))))
        .filter(|&(i, j)| l.chord(i, j) > lo)
        .collect();
    spans.sort_unstable();
    spans.dedup();
    l.outermost(&spans)
        .into_iter()
        .map(|(i, j, sea)| {
            let (a, b) = (l.pts[i], l.pts[j]);
            let depth = l.pts[i..=j]
                .iter()
                .map(|&q| {
                    let t = arc_on(q, a, b);
                    let m = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                    (q[0] - m[0]).hypot(q[1] - m[1])
                })
                .fold(0., f64::max);
            Run {
                arc: [l.arcs[i], l.arcs[j]],
                mouth: l.chord(i, j),
                depth,
                inlet: sea,
            }
        })
        .collect()
}

#[derive(Default)]
struct Collected {
    mouths: Vec<f64>,
    depths: Vec<f64>,
    aspects: Vec<f64>,
    baseline_m: f64,
}
impl Collected {
    fn take(&mut self, runs: Vec<Run>, baseline_m: f64) {
        for r in runs {
            self.mouths.push(r.mouth);
            self.depths.push(r.depth);
            self.aspects.push(r.depth / r.mouth.max(1e-9));
        }
        self.baseline_m += baseline_m;
    }
    fn summary(mut self) -> Runs {
        Runs {
            per_km: if self.baseline_m > 0. {
                self.mouths.len() as f64 / (self.baseline_m / 1000.)
            } else {
                0.
            },
            mouth_m: median(&mut self.mouths),
            depth_m: median(&mut self.depths),
            aspect: median(&mut self.aspects),
        }
    }
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.
    }
}

fn bodies(shore: &Shore, shore_m: f64) -> Bodies {
    let rings = &shore.rings;
    if rings.is_empty() {
        return Bodies::default();
    }
    let lines = || shore.courses.iter().chain(rings).map(|l| (&l[..], false));
    let extent = bounds(lines().flat_map(|(l, _)| l.iter()));
    let span = (extent[2] - extent[0]).max(extent[3] - extent[1]).max(1.);
    let index = Segments::of(lines());
    let first_ring = shore.courses.len();
    let mut log_areas = vec![];
    let mut elongations = vec![];
    let mut offsets = vec![];
    let mut parallel = Moments::default();
    let mut centres = vec![];
    for (i, r) in rings.iter().enumerate() {
        let area = signed_area(r).abs();
        if area <= 0. {
            continue;
        }
        let (centre, ratio, axis) = shape(r);
        log_areas.push(area.ln());
        elongations.push(ratio);
        centres.push(centre);
        let other = |s: &Segment| s.owner == first_ring + i;
        if let Some((d, s)) = index.nearest_widening(centre, span / 256., span * 2., other) {
            let bearing = heading(s.a, s.b);
            offsets.push(d / area.sqrt());
            if ratio > 1.5 {
                let gap = axial_gap(axis, bearing);
                parallel.add(if gap < PI / 6. { 1. } else { 0. });
            }
        }
    }
    let n = log_areas.len();
    let mean = log_areas.iter().sum::<f64>() / n.max(1) as f64;
    let sd = (log_areas.iter().map(|a| (a - mean).powi(2)).sum::<f64>() / n.max(1) as f64).sqrt();
    let area = ((extent[2] - extent[0]) * (extent[3] - extent[1])).max(1.);
    Bodies {
        count: n,
        per_km: n as f64 / (shore_m / 1000.).max(1e-9),
        log_area: [mean, sd],
        elongation: median(&mut elongations),
        parallel: parallel.mean(),
        offset: median(&mut offsets),
        clustering: clark_evans(&centres, area),
    }
}

fn bounds<'a>(points: impl Iterator<Item = &'a Point>) -> [f64; 4] {
    points.fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        },
    )
}

/// Centroid of the ring's vertices, the ratio of its long to short axis and the long
/// axis's bearing, from the second moments of its vertices.
fn shape(r: &[Point]) -> (Point, f64, f64) {
    let pts = &r[..r.len().saturating_sub(1).max(1)];
    let n = pts.len() as f64;
    let c = [
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
    ];
    let (mut xx, mut yy, mut xy) = (0., 0., 0.);
    for p in pts {
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        xx += dx * dx;
        yy += dy * dy;
        xy += dx * dy;
    }
    let tr = (xx + yy) / 2.;
    let det = ((xx - yy) / 2.).hypot(xy);
    let (l1, l2) = (tr + det, (tr - det).max(1e-12));
    (c, (l1 / l2).sqrt(), 0.5 * (2. * xy).atan2(xx - yy))
}

/// The angle between two axes, from nought to a right angle.
fn axial_gap(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(PI);
    d.min(PI - d)
}

fn clark_evans(centres: &[Point], area: f64) -> f64 {
    if centres.len() < 3 {
        return f64::NAN;
    }
    let mut sum = 0.;
    for (i, p) in centres.iter().enumerate() {
        let nearest = centres
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, q)| (p[0] - q[0]).hypot(p[1] - q[1]))
            .fold(f64::INFINITY, f64::min);
        sum += nearest;
    }
    let observed = sum / centres.len() as f64;
    let expected = 0.5 / (centres.len() as f64 / area).sqrt();
    observed / expected
}

/// Rulers from `finest` to `coarsest` in powers of two.
pub fn dyadic_rulers(finest: f64, coarsest: f64) -> Vec<f64> {
    let mut r = finest;
    let mut out = vec![];
    while r <= coarsest * 1.0001 {
        out.push(r);
        r *= 2.;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn straight(len: f64, step: f64) -> Vec<Point> {
        (0..=(len / step) as usize)
            .map(|i| [i as f64 * step, 0.])
            .collect()
    }

    /// A shore along +x with land to the north (left), cut by rectangular inlets
    /// `depth` deep and `width` wide every `spacing`.
    fn inlets(len: f64, spacing: f64, width: f64, depth: f64) -> Vec<Point> {
        let mut c = vec![[0., 0.]];
        let mut x = spacing / 2.;
        while x + width < len {
            for p in [[x, 0.], [x, depth], [x + width, depth], [x + width, 0.]] {
                c.push(p);
            }
            x += spacing;
        }
        c.push([len, 0.]);
        densify(&c, width / 8.)
    }

    fn densify(c: &[Point], step: f64) -> Vec<Point> {
        let mut out = vec![c[0]];
        for w in c.windows(2) {
            let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let n = (l / step).ceil().max(1.) as usize;
            for i in 1..=n {
                let t = i as f64 / n as f64;
                out.push([
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                ]);
            }
        }
        out
    }

    fn ellipse(c: Point, a: f64, b: f64, angle: f64) -> Vec<Point> {
        let (s, co) = angle.sin_cos();
        let mut r: Vec<Point> = (0..64)
            .map(|i| {
                let t = TAU * i as f64 / 64.;
                let (x, y) = (a * t.cos(), b * t.sin());
                [c[0] + co * x - s * y, c[1] + s * x + co * y]
            })
            .collect();
        r.push(r[0]);
        r
    }

    #[test]
    fn a_straight_shore_has_dimension_one_and_full_persistence() {
        let shore = Shore {
            courses: vec![straight(100_000., 50.)],
            rings: vec![],
        };
        let d = describe(&shore, &[1_000., 4_000.]);
        for b in &d.bands {
            assert!((b.dimension - 1.).abs() < 0.02, "{b:?}");
            assert!(b.persistence > 0.999);
            assert_eq!(b.inlets.per_km, 0.);
            assert!(b.alignment[0] > 0.999);
        }
    }

    #[test]
    fn smooth_islets_of_every_size_leave_a_straight_shore_smooth() {
        // Smooth rings whose perimeters fall between the two rulers are not roughness.
        let rings = (0..40)
            .map(|i| {
                let a = 150. + 30. * f64::from(i);
                ellipse([f64::from(i) * 2_500., -3_000.], a, a / 2., 0.)
            })
            .collect();
        let shore = Shore {
            courses: vec![straight(100_000., 50.)],
            rings,
        };
        for b in describe(&shore, &[250., 500., 1_000.]).bands {
            assert!((b.dimension - 1.).abs() < 0.03, "{b:?}");
        }
    }

    #[test]
    fn deep_narrow_inlets_read_by_their_mouth_and_lengthen_the_shore_at_their_depth() {
        // Inlets 500 m wide and 8 km deep every 4 km, like a fjord coast's troughs.
        let shore = Shore {
            courses: vec![inlets(200_000., 4_000., 500., 8_000.)],
            rings: vec![],
        };
        let d = describe(&shore, &[500., 8_000., 32_000., 4_000.]);
        let (mouth, depth, coarse, wider) = (&d.bands[0], &d.bands[1], &d.bands[2], &d.bands[3]);
        assert!(mouth.inlets.per_km > 0.15, "{mouth:?}");
        assert!(mouth.inlets.aspect > 10., "deep narrow inlets: {mouth:?}");
        assert!(mouth.capes.per_km < mouth.inlets.per_km, "{mouth:?}");
        assert!(depth.dimension > 1.5, "{depth:?}");
        assert!(coarse.dimension < 1.1, "{coarse:?}");
        // Wider bands see the land tongues between troughs, not the troughs' narrow mouths.
        assert!(wider.inlets.aspect < mouth.inlets.aspect / 4., "{wider:?}");
    }

    #[test]
    fn wide_shallow_bays_read_as_low_aspect_inlets() {
        let shore = Shore {
            courses: vec![inlets(200_000., 8_000., 5_000., 1_500.)],
            rings: vec![],
        };
        let b = &describe(&shore, &[8_000.]).bands[0];
        assert!(b.inlets.per_km > 0.08 && b.inlets.aspect < 0.5, "{b:?}");
    }

    #[test]
    fn shore_parallel_elongated_islands_read_as_parallel_and_elongated() {
        let mut rings = vec![];
        for i in 0..20 {
            rings.push(ellipse(
                [5_000. + 10_000. * i as f64, -3_000.],
                4_000.,
                400.,
                0.,
            ));
        }
        let shore = Shore {
            courses: vec![straight(210_000., 100.)],
            rings,
        };
        let b = describe(&shore, &[1_000.]).bodies;
        assert_eq!(b.count, 20);
        assert!(b.elongation > 8., "{b:?}");
        assert!(b.parallel > 0.99, "{b:?}");
        assert!(b.clustering > 1., "evenly spaced chain: {b:?}");
    }

    #[test]
    fn rounded_islands_across_the_shore_read_as_not_parallel() {
        let mut rings = vec![];
        for i in 0..20 {
            rings.push(ellipse(
                [5_000. + 10_000. * i as f64, -6_000.],
                2_000.,
                400.,
                PI / 2.,
            ));
        }
        let shore = Shore {
            courses: vec![straight(210_000., 100.)],
            rings,
        };
        let b = describe(&shore, &[1_000.]).bodies;
        assert!(b.parallel < 0.01, "{b:?}");
    }

    #[test]
    fn a_shore_on_a_few_fixed_bearings_shows_their_harmonic() {
        // A staircase at right angles: high at k = 4, low at k = 2.
        let mut c = vec![[0., 0.]];
        for i in 0..200 {
            let last = c[c.len() - 1];
            c.push(if i % 2 == 0 {
                [last[0] + 1_000., last[1]]
            } else {
                [last[0], last[1] + 1_000.]
            });
        }
        let shore = Shore {
            courses: vec![densify(&c, 50.)],
            rings: vec![],
        };
        let b = &describe(&shore, &[250.]).bands[0];
        assert!(b.alignment[1] > 0.9 && b.alignment[0] < 0.2, "{b:?}");
    }

    #[test]
    fn nested_inlets_are_counted_inside_their_parent() {
        // Inlets 6 km wide and 12 km deep whose head carries three side inlets 1 km wide.
        let mut c = vec![[0., 0.]];
        let mut x = 5_000.;
        while x < 180_000. {
            c.extend([[x, 0.], [x, 12_000.]]);
            for k in 0..3 {
                let sx = x + 500. + 2_000. * k as f64;
                c.extend([
                    [sx, 12_000.],
                    [sx, 15_000.],
                    [sx + 1_000., 15_000.],
                    [sx + 1_000., 12_000.],
                ]);
            }
            c.extend([[x + 6_000., 12_000.], [x + 6_000., 0.]]);
            x += 14_000.;
        }
        c.push([200_000., 0.]);
        let shore = Shore {
            courses: vec![densify(&c, 50.)],
            rings: vec![],
        };
        let b = &describe(&shore, &[8_000.]).bands[0];
        assert!(b.inlets.per_km > 0.03, "{b:?}");
        assert!(b.nesting >= 2., "{b:?}");
    }
}
