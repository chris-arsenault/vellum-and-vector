//! Oriented planar outlines sampled at a caller-supplied spacing.
use std::f64::consts::PI;

type Point = [f64; 2];

pub fn oval(centre: Point, (rx, ry): (f64, f64), bearing: f64, spacing: f64) -> Vec<Point> {
    let around = std::f64::consts::TAU * (0.5 * (rx * rx + ry * ry)).sqrt();
    let n = (around / spacing.max(f64::MIN_POSITIVE)).ceil().max(3.) as usize;
    let (s, c) = bearing.sin_cos();
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            let (lx, ly) = (rx * a.cos(), ry * a.sin());
            [centre[0] + c * lx - s * ly, centre[1] + s * lx + c * ly]
        })
        .collect()
}

pub fn bowed_oval(
    center: Point,
    (rx, ry): (f64, f64),
    bearing: f64,
    step: f64,
    [bend, taper_side, notch]: [f64; 3],
) -> Vec<Point> {
    let (sin_b, cos_b) = bearing.sin_cos();
    let bend_amp = ry * bend;
    // Trace both flanks towards the same local tip, then reflect the entire
    // outline. Reflecting the notch alone would cut across the opposite end.
    let direction = taper_side.signum();
    let n_half = ((2.2 * rx / step.max(8.)).ceil() as usize).clamp(18, 96);
    let to_world = |u: f64, v: f64| -> Point {
        let bow = bend_amp * (1. - u * u);
        let x = u * rx * direction;
        let y = v * ry + bow;
        [
            center[0] + x * cos_b - y * sin_b,
            center[1] + x * sin_b + y * cos_b,
        ]
    };
    let mut ring = Vec::with_capacity(n_half * 4 + 8);
    // Leave room for the two tips on either side of the opening.
    let end = if notch > 0. { 0.86 } else { 1. };

    for i in 0..=n_half {
        let u = -1.0 + (1. + end) * (i as f64 / n_half as f64);
        let env = (1. - u * u).max(0.).sqrt();
        let taper = 1.0 - 0.18 * u.max(0.);
        ring.push(to_world(u, env * taper));
    }
    if notch > 0. {
        let n_bay = (n_half / 3).max(8);
        for j in 0..=n_bay {
            let s = j as f64 / n_bay as f64;
            let ang = PI * s;
            let u_fork = 1.0 - notch * ang.sin();
            let v_fork = 0.42 * ang.cos();
            ring.push(to_world(u_fork, v_fork));
        }
    }

    for i in (0..=n_half).rev() {
        let u = -1.0 + (1. + end) * (i as f64 / n_half as f64);
        let env = (1. - u * u).max(0.).sqrt();
        let taper = 1.0 - 0.14 * u.max(0.);
        ring.push(to_world(u, -env * taper));
    }
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    ring
}

/// A tapered segment of an elliptical annulus.
pub fn arc(
    center: Point,
    (rx, ry): (f64, f64),
    bearing: f64,
    [mid, span, width]: [f64; 3],
    segments: usize,
) -> Vec<Point> {
    let (sin, cos) = bearing.sin_cos();
    let point = |i: usize, side: f64| {
        let t = i as f64 / segments as f64;
        let angle = mid + span * (t - 0.5);
        let r = 1. + side * width * 0.5 * (1. - 0.35 * (2. * t - 1.).powi(4));
        let (x, y) = (rx * r * angle.cos(), ry * r * angle.sin());
        [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos]
    };
    (0..=segments)
        .map(|i| point(i, 1.))
        .chain((0..=segments).rev().map(|i| point(i, -1.)))
        .collect()
}

/// Vary the radius of an ellipse with a caller-supplied fractal field.
pub fn rough_oval(
    center: Point,
    radii: Point,
    angle: f64,
    strength: f64,
    samples: usize,
    field: &crate::chance::Fractal,
) -> Vec<Point> {
    let step = std::f64::consts::TAU / samples as f64;
    let (s, c) = angle.sin_cos();
    (0..samples)
        .map(|i| {
            let t = step * i as f64;
            let q = [t.cos(), t.sin()];
            let k = 1. + strength * field.sample(q, step);
            let (x, y) = (k * radii[0] * q[0], k * radii[1] * q[1]);
            [center[0] + c * x - s * y, center[1] + s * x + c * y]
        })
        .collect()
}
