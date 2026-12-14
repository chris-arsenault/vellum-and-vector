//! Bodies laid along a course, and the measures that tell one chain of bodies from
//! another.
//!
//! A chain is a course, open or closed, with bodies set along it: islands along a
//! volcanic arc or a hotspot track, barrier islands along a shore, islets round an atoll.
//! [`lay`] sets the bodies by a [`Chain`]'s figures, each read at the body length it
//! applies to, so one chain shows its organisation at whatever size it is laid.
//! [`describe_chain`] measures a set of bodies without knowing their course, the same way
//! for a real archipelago and for a laid one.
use super::geometry::{arcs, at_arc, distance, Point};
use super::{Detached, ScaleCurve};
use crate::chance::Chance;
use std::f64::consts::{FRAC_PI_2, PI};

/// The figures of bodies laid along a course.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    /// Clusters per stretch of course as long as one body, bodies per cluster, distance
    /// of a body from the course and the spread of a cluster, both in the course's body
    /// length there and read at it, so a body drawn large stays on the course and gives
    /// way to its neighbours; length over width and how far bodies lie along the course,
    /// read at the body's own length. Grain is not read.
    pub bodies: Detached,
    /// From nought to one: how evenly clusters are spaced along the course, nought a
    /// random scatter and one a fixed step. By body length.
    pub regularity: ScaleCurve,
    /// Spread of the log₂ of a body's length about the course's length there. By body
    /// length.
    pub sizes: ScaleCurve,
    /// Change in the log₂ of body length from the course's start to its end: below
    /// nought, bodies shrink along it. Their spacing keeps to the first's.
    pub taper: f64,
}

/// One body laid along a course.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
    pub centre: Point,
    /// Its long axis, in metres.
    pub long: f64,
    /// Its short axis, in metres.
    pub wide: f64,
    /// The bearing of its long axis, in radians.
    pub bearing: f64,
    /// Where along the course it was set, in metres.
    pub along: f64,
}

impl Laid {
    /// Its distance from its centre to its edge toward `bearing`.
    fn reach(&self, bearing: f64) -> f64 {
        let (a, b) = (self.long / 2., self.wide / 2.);
        let (s, c) = (bearing - self.bearing).sin_cos();
        a * b / ((b * c).powi(2) + (a * s).powi(2)).sqrt().max(1e-12)
    }
    fn overlaps(&self, other: &Self) -> bool {
        let d = [
            other.centre[0] - self.centre[0],
            other.centre[1] - self.centre[1],
        ];
        let toward = d[1].atan2(d[0]);
        d[0].hypot(d[1]) < self.reach(toward) + other.reach(toward + PI)
    }
}

/// Bodies laid along `course` by `chain`, the first as long as `head` metres. A closed
/// course joins its last point to its first. Bodies shorter than `least` metres are not
/// laid, and no body overlaps another.
pub fn lay(
    course: &[Point],
    closed: bool,
    chain: &Chain,
    head: f64,
    least: f64,
    chance: Chance,
) -> Vec<Laid> {
    let mut points = course.to_vec();
    if closed && points.len() > 1 && points.first() != points.last() {
        points.push(points[0]);
    }
    if points.len() < 2 || head.is_nan() || head <= 0. {
        return Vec::new();
    }
    let arc = arcs(&points);
    let total = arc[arc.len() - 1];
    if total <= 0. {
        return Vec::new();
    }
    let wrap = |s: f64| {
        if closed {
            s.rem_euclid(total)
        } else {
            s.clamp(0., total)
        }
    };
    let at = |s: f64| at_arc(&points, &arc, wrap(s)).0;
    let size = |s: f64| head * (chain.taper * wrap(s) / total).exp2();
    let d = &chain.bodies;
    // Clusters are spaced by the first body's length: a taper shrinks bodies along the
    // course, not the steps between them, as a plume raises volcanoes at a steady pace
    // and the older sink.
    let rate = d.rate.at(head);
    if rate.is_nan() || rate <= 0. {
        return Vec::new();
    }
    let regular = chain.regularity.at(head).clamp(0., 1.);
    let mut laid: Vec<Laid> = Vec::new();
    let mut s = 0.;
    for i in 0.. {
        let draw = chance.nth(i);
        let step = head / rate * (regular + (1. - regular) * draw.wait([0., 0.], 1.));
        // An open course starts part of a step in; a closed one anywhere round.
        s += if i == 0 {
            step * draw.unit([1., 0.])
        } else {
            step
        };
        if s >= total {
            break;
        }
        let extra = d.members.at(head) - 1.;
        let mut members = 1;
        if extra > 0. {
            let mut u = 0.;
            loop {
                u += draw.nth(members).wait([2., 0.], extra);
                if u >= 1. {
                    break;
                }
                members += 1;
            }
        }
        for m in 0..members {
            let member = draw.about(&(m as u32).to_le_bytes());
            let length = size(s);
            let long = length * (chain.sizes.at(length) * member.bell([3., 0.])).exp2();
            if long < least {
                continue;
            }
            let spread = d.spread.at(length) * length;
            let parallel = d.parallel.at(long).clamp(0., 1.);
            let here = s + spread * member.bell([4., 0.]);
            if !closed && !(0. ..=total).contains(&here) {
                continue;
            }
            // A body keeps to the course's run over its own length.
            let (before, after) = (at(here - long / 2.), at(here + long / 2.));
            let t = [after[0] - before[0], after[1] - before[1]];
            let run = t[1].atan2(t[0]);
            let normal = [-run.sin(), run.cos()];
            let side = if member.happens([5., 0.], 0.5) {
                1.
            } else {
                -1.
            };
            let across = side * d.offset.at(length) * length
                + spread * (1. - parallel) * member.bell([6., 0.]);
            let c = at(here);
            let body = Laid {
                centre: [c[0] + normal[0] * across, c[1] + normal[1] * across],
                long,
                wide: long / d.elongation.at(long).max(1.),
                bearing: run + (1. - parallel) * FRAC_PI_2 * member.signed([7., 0.]),
                along: wrap(here),
            };
            if laid.iter().any(|o| o.overlaps(&body)) {
                continue;
            }
            laid.push(body);
        }
    }
    laid
}

/// How a set of bodies is arranged, measured without its course.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChainDescription {
    pub count: usize,
    /// Extent along the bodies' principal axis, in metres, with a typical body's length.
    pub length_m: f64,
    /// The body length the chain's size trend gives at its larger end, in metres.
    pub head_m: f64,
    /// Sagitta over chord of the parabola fitted through the bodies along their axis.
    pub bow: f64,
    /// Spread of the bodies about that parabola, over the length.
    pub width: f64,
    /// One less the spread of the bodies' distances from their middle over its mean: near
    /// one for a ring, under a half for a line or a cluster.
    pub ring: f64,
    /// Change in the log₂ of body length from one end of the axis to the other, either
    /// way.
    pub taper: f64,
    /// Spread of the log₂ of body length about that trend.
    pub sizes: f64,
    /// Median distance from a body to its nearest neighbour, over the pair's mean length.
    pub spacing: f64,
    /// One less the spread over its mean of the steps between bodies in order along the
    /// axis, each over the pair's mean length: one for even spacing, near nought for a
    /// random scatter, below nought for clusters and crowds.
    pub regularity: f64,
    /// Median of long axis over short axis.
    pub elongation: f64,
    /// Share of elongated bodies (over 1.5) whose long axis lies within 30° of the line
    /// through their two nearest neighbours.
    pub parallel: f64,
}

/// A ring's area, centroid, long and short axis and the bearing of the long axis, from its
/// polygon moments, the axes those of the ellipse of its area and shape.
fn moments(ring: &[Point]) -> Option<(f64, Point, f64, f64, f64)> {
    let n = ring.len();
    if n < 3 {
        return None;
    }
    let o = ring[0];
    let (mut a, mut cx, mut cy, mut xx, mut yy, mut xy) = (0., 0., 0., 0., 0., 0.);
    for i in 0..n {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        let (x0, y0, x1, y1) = (p[0] - o[0], p[1] - o[1], q[0] - o[0], q[1] - o[1]);
        let w = x0 * y1 - x1 * y0;
        a += w;
        cx += (x0 + x1) * w;
        cy += (y0 + y1) * w;
        xx += (x0 * x0 + x0 * x1 + x1 * x1) * w;
        yy += (y0 * y0 + y0 * y1 + y1 * y1) * w;
        xy += (x0 * y1 + 2. * x0 * y0 + 2. * x1 * y1 + x1 * y0) * w;
    }
    a /= 2.;
    if a.abs() <= 0. {
        return None;
    }
    let (cx, cy) = (cx / (6. * a), cy / (6. * a));
    let (xx, yy, xy) = (
        xx / (12. * a) - cx * cx,
        yy / (12. * a) - cy * cy,
        xy / (24. * a) - cx * cy,
    );
    let tr = (xx + yy) / 2.;
    let det = ((xx - yy) / 2.).hypot(xy);
    let (l1, l2) = (tr + det, (tr - det).max(1e-12 * (tr + det).max(1e-12)));
    let ratio = (l1 / l2).sqrt();
    let area = a.abs();
    let long = 2. * (area * ratio / PI).sqrt();
    Some((
        area,
        [o[0] + cx, o[1] + cy],
        long,
        long / ratio,
        0.5 * (2. * xy).atan2(xx - yy),
    ))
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

fn mean_sd(v: &[f64]) -> (f64, f64) {
    let n = v.len().max(1) as f64;
    let m = v.iter().sum::<f64>() / n;
    (
        m,
        (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n).sqrt(),
    )
}

/// The least-squares line `a + b·x` through the points.
fn line_fit(x: &[f64], y: &[f64]) -> (f64, f64) {
    let (mx, _) = mean_sd(x);
    let (my, _) = mean_sd(y);
    let sxx: f64 = x.iter().map(|v| (v - mx).powi(2)).sum();
    let sxy: f64 = x.iter().zip(y).map(|(u, v)| (u - mx) * (v - my)).sum();
    let b = if sxx > 0. { sxy / sxx } else { 0. };
    (my - b * mx, b)
}

/// The least-squares parabola `a + b·x + c·x²` through the points.
fn parabola_fit(x: &[f64], y: &[f64]) -> [f64; 3] {
    let mut m = [[0.; 4]; 3];
    for (&u, &v) in x.iter().zip(y) {
        let row = [1., u, u * u];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            m[i][3] += row[i] * v;
        }
    }
    // Gaussian elimination with partial pivoting.
    for col in 0..3 {
        let pivot = (col..3)
            .max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))
            .unwrap_or(col);
        m.swap(col, pivot);
        if m[col][col].abs() < 1e-12 {
            return [0.; 3];
        }
        for r in 0..3 {
            if r != col {
                let f = m[r][col] / m[col][col];
                for k in col..4 {
                    m[r][k] -= f * m[col][k];
                }
            }
        }
    }
    [m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]]
}

/// The angle between two axes, from nought to a right angle.
fn axial_gap(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(PI);
    d.min(PI - d)
}

/// Measures the arrangement of closed `rings`, in either orientation.
pub fn describe_chain(rings: &[Vec<Point>]) -> ChainDescription {
    let mut bodies: Vec<(Point, f64, f64, f64)> = Vec::new();
    for r in rings {
        let mut r = r.clone();
        if r.len() > 1 && r.first() == r.last() {
            r.pop();
        }
        if let Some((_, c, long, wide, bearing)) = moments(&r) {
            bodies.push((c, long, long / wide.max(1e-12), bearing));
        }
    }
    let n = bodies.len();
    if n < 3 {
        return ChainDescription {
            count: n,
            ..ChainDescription::default()
        };
    }
    let centres: Vec<Point> = bodies.iter().map(|b| b.0).collect();
    let longs: Vec<f64> = bodies.iter().map(|b| b.1).collect();
    let (mx, _) = mean_sd(&centres.iter().map(|c| c[0]).collect::<Vec<_>>());
    let (my, _) = mean_sd(&centres.iter().map(|c| c[1]).collect::<Vec<_>>());
    let (mut sxx, mut syy, mut sxy) = (0., 0., 0.);
    for c in &centres {
        let (dx, dy) = (c[0] - mx, c[1] - my);
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }
    let theta = 0.5 * (2. * sxy).atan2(sxx - syy);
    let (u, v) = ([theta.cos(), theta.sin()], [-theta.sin(), theta.cos()]);
    let x: Vec<f64> = centres
        .iter()
        .map(|c| (c[0] - mx) * u[0] + (c[1] - my) * u[1])
        .collect();
    let y: Vec<f64> = centres
        .iter()
        .map(|c| (c[0] - mx) * v[0] + (c[1] - my) * v[1])
        .collect();
    let (lo, hi) = x
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    let half = ((hi - lo) / 2.).max(1e-9);
    let mid = (hi + lo) / 2.;
    let length = hi - lo + median(&mut longs.clone());
    let xn: Vec<f64> = x.iter().map(|v| (v - mid) / half).collect();
    let [a, b, c] = parabola_fit(&xn, &y);
    let residual: Vec<f64> = xn
        .iter()
        .zip(&y)
        .map(|(&t, &w)| w - (a + b * t + c * t * t))
        .collect();
    let width = (residual.iter().map(|r| r * r).sum::<f64>() / n as f64).sqrt() / length;
    let radial: Vec<f64> = centres
        .iter()
        .map(|p| (p[0] - mx).hypot(p[1] - my))
        .collect();
    let (rm, rs) = mean_sd(&radial);
    let t: Vec<f64> = x.iter().map(|v| (v - lo) / (2. * half)).collect();
    let log_long: Vec<f64> = longs.iter().map(|l| l.log2()).collect();
    let (ia, ib) = line_fit(&t, &log_long);
    let sizes = mean_sd(
        &t.iter()
            .zip(&log_long)
            .map(|(&s, &l)| l - (ia + ib * s))
            .collect::<Vec<_>>(),
    )
    .1;
    // Each body's two nearest neighbours.
    let mut ratios = Vec::with_capacity(n);
    let mut aligned = (0., 0.);
    for i in 0..n {
        let mut near: Vec<(f64, usize)> = (0..n)
            .filter(|&j| j != i)
            .map(|j| (distance(centres[i], centres[j]), j))
            .collect();
        near.sort_by(|p, q| p.0.total_cmp(&q.0));
        let (d, j) = near[0];
        ratios.push(d / ((longs[i] + longs[j]) / 2.).max(1e-9));
        if bodies[i].2 > 1.5 {
            let (p, q) = (centres[near[0].1], centres[near[1].1]);
            let line = (q[1] - p[1]).atan2(q[0] - p[0]);
            aligned.1 += 1.;
            if axial_gap(bodies[i].3, line) < PI / 6. {
                aligned.0 += 1.;
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| x[i].total_cmp(&x[j]));
    let steps: Vec<f64> = order
        .windows(2)
        .map(|w| (x[w[1]] - x[w[0]]) / ((longs[w[0]] + longs[w[1]]) / 2.).max(1e-9))
        .collect();
    let (sm, ss) = mean_sd(&steps);
    ChainDescription {
        count: n,
        length_m: length,
        head_m: (ia + ib.max(0.)).exp2(),
        bow: c.abs() / length,
        width,
        ring: if rm > 0. { 1. - rs / rm } else { 0. },
        taper: ib.abs(),
        sizes,
        spacing: median(&mut ratios.clone()),
        regularity: if sm > 0. { 1. - ss / sm } else { 0. },
        elongation: median(&mut bodies.iter().map(|b| b.2).collect::<Vec<_>>()),
        parallel: if aligned.1 > 0. {
            aligned.0 / aligned.1
        } else {
            f64::NAN
        },
    }
}

/// The outline of a laid body: an ellipse sampled every `step` metres round it.
pub fn outline(body: &Laid, step: f64) -> Vec<Point> {
    let around = PI * (body.long + body.wide) / 2.;
    let n = ((around / step.max(1e-9)).ceil() as usize).max(12);
    let (s, c) = body.bearing.sin_cos();
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            let (x, y) = (body.long / 2. * a.cos(), body.wide / 2. * a.sin());
            [
                body.centre[0] + x * c - y * s,
                body.centre[1] + x * s + y * c,
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(rate: f64, regularity: f64, sizes: f64, taper: f64) -> Chain {
        Chain {
            bodies: Detached {
                rate: ScaleCurve::flat(rate),
                members: ScaleCurve::flat(1.),
                offset: ScaleCurve::flat(0.),
                spread: ScaleCurve::flat(0.),
                elongation: ScaleCurve::flat(1.5),
                parallel: ScaleCurve::flat(1.),
                grain: ScaleCurve::flat(0.),
            },
            regularity: ScaleCurve::flat(regularity),
            sizes: ScaleCurve::flat(sizes),
            taper,
        }
    }

    fn line(length: f64) -> Vec<Point> {
        (0..=100)
            .map(|i| [length * f64::from(i) / 100., 0.])
            .collect()
    }

    fn measured(laid: &[Laid]) -> ChainDescription {
        describe_chain(&laid.iter().map(|b| outline(b, 200.)).collect::<Vec<_>>())
    }

    #[test]
    fn regular_chains_measure_more_even_than_scattered_ones() {
        let (mut even, mut random) = (0., 0.);
        for seed in 1..=6 {
            let draw = |r| {
                let laid = lay(
                    &line(400_000.),
                    false,
                    &chain(0.3, r, 0.2, 0.),
                    10_000.,
                    0.,
                    Chance::named(seed, "chain.test"),
                );
                measured(&laid).regularity
            };
            even += draw(1.) / 6.;
            random += draw(0.) / 6.;
        }
        assert!(even > random + 0.25, "even {even:.2}, random {random:.2}");
    }

    #[test]
    fn a_tapered_chain_shrinks_along_its_course_and_no_bodies_overlap() {
        let laid = lay(
            &line(400_000.),
            false,
            &chain(0.4, 0.6, 0.1, -4.),
            20_000.,
            500.,
            Chance::named(3, "chain.test"),
        );
        assert!(laid.len() > 4);
        let first = laid.first().map_or(0., |b| b.long);
        let last = laid.last().map_or(0., |b| b.long);
        assert!(first > 4. * last, "{first:.0} m to {last:.0} m");
        assert!(measured(&laid).taper > 2.5);
        for (i, a) in laid.iter().enumerate() {
            assert!(a.long >= 500.);
            for b in &laid[i + 1..] {
                assert!(!a.overlaps(b));
            }
        }
    }

    #[test]
    fn a_ring_of_bodies_measures_as_a_ring_and_a_line_bows_as_laid() {
        let circle: Vec<Point> = (0..200)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 200.;
                [20_000. * a.cos(), 20_000. * a.sin()]
            })
            .collect();
        let ring = lay(
            &circle,
            true,
            &chain(0.5, 0.5, 0.2, 0.),
            3_000.,
            0.,
            Chance::named(5, "chain.test"),
        );
        let arc: Vec<Point> = (0..=100)
            .map(|i| {
                let t = f64::from(i) / 100.;
                [400_000. * t, 60_000. * 4. * t * (1. - t)]
            })
            .collect();
        let bowed = lay(
            &arc,
            false,
            &chain(0.3, 0.8, 0.1, 0.),
            10_000.,
            0.,
            Chance::named(5, "chain.test"),
        );
        let straight = lay(
            &line(400_000.),
            false,
            &chain(0.3, 0.8, 0.1, 0.),
            10_000.,
            0.,
            Chance::named(5, "chain.test"),
        );
        let (r, b, s) = (measured(&ring), measured(&bowed), measured(&straight));
        assert!(
            r.ring > 0.8 && b.ring < 0.6,
            "ring {} line {}",
            r.ring,
            b.ring
        );
        assert!(
            b.bow > 0.1 && s.bow < 0.03,
            "bowed {} straight {}",
            b.bow,
            s.bow
        );
        // Elongated bodies laid along the course lie along their neighbours.
        assert!(s.parallel > 0.8, "{}", s.parallel);
    }
}
