//! Draw island outlines. The caller places them and unions the component rings.
use super::island_form::IslandForm;
use crate::chance::Chance;
use std::f64::consts::PI;
type Point = [f64; 2];
fn xy(x: f64, y: f64) -> Point {
    [x, y]
}

pub struct Outline {
    pub centre: Point,
    pub radii: (f64, f64),
    pub bearing: f64,
    pub step: f64,
    pub warmth: f64,
    pub ruggedness: f64,
}

impl IslandForm {
    pub fn outline(self, spec: Outline, roll: Chance) -> Vec<Vec<Point>> {
        let Outline {
            centre,
            radii,
            bearing,
            step,
            warmth,
            ruggedness,
        } = spec;
        match self {
            Self::SoundForelandIsle => vec![sound_foreland_polygon(
                centre,
                radii,
                bearing,
                step,
                ruggedness < 0.58 && roll.happens([0., 0.], 0.72),
                roll.nth(1),
            )],
            Self::PeninsulaKeyChain => peninsula_key_chain_geometry(
                centre,
                radii,
                bearing,
                step,
                (warmth, ruggedness),
                roll.nth(2),
            ),
            Self::CoralAtollIsle => atoll_ring_geometry(centre, radii, bearing, step, roll.nth(3)),
            _ => vec![closed_oval(centre, radii, bearing, step)],
        }
    }
}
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

fn closed_oval(center: Point, (rx, ry): (f64, f64), bearing: f64, step: f64) -> Vec<Point> {
    let mut ring = oval(center, (rx, ry), bearing, step);
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    ring
}

/// Organic Long-Island / Euboea sound-enclosing foreland polygon: gently bowed elongated
/// spine that optionally splits at its eastern/distal end into twin North & South Forks
/// enclosing an inner Peconic-style bay.
fn sound_foreland_polygon(
    center: Point,
    (rx, ry): (f64, f64),
    bearing: f64,
    step: f64,
    forked: bool,
    roll: Chance,
) -> Vec<Point> {
    let (sin_b, cos_b) = bearing.sin_cos();
    let bend_amp = ry
        * roll.between([0., 0.], [0.14, 0.34])
        * if roll.happens([0., 1.], 0.5) { 1. } else { -1. };
    let fork_dir = if roll.happens([1., 0.], 0.5) { 1. } else { -1. };
    let n_half = ((2.2 * rx / step.max(8.)).ceil() as usize).clamp(18, 96);
    let to_world = |u: f64, v: f64| -> Point {
        let bow = bend_amp * (1. - u * u);
        let x = u * rx;
        let y = v * ry + bow;
        xy(
            center[0] + x * cos_b - y * sin_b,
            center[1] + x * sin_b + y * cos_b,
        )
    };
    let mut ring = Vec::with_capacity(n_half * 4 + 8);
    // Upper (sound-facing) shore from -1.0 to +1.0
    for i in 0..=n_half {
        let u = -1.0 + 2.0 * (i as f64 / n_half as f64);
        let env = (1. - u * u).max(0.).sqrt();
        let taper = 1.0 - 0.18 * (u * fork_dir).max(0.);
        ring.push(to_world(u, env * taper));
    }
    if forked {
        // Indent an inner Peconic-style bay between North Fork and South Fork on the distal end!
        let n_bay = (n_half / 3).max(8);
        let bay_depth = roll.between([2., 0.], [0.34, 0.54]);
        for j in 1..n_bay {
            let s = j as f64 / n_bay as f64;
            let ang = PI * s; // 0 (North Fork tip) -> pi/2 (bay head) -> pi (South Fork tip)
            let u_fork = 1.0 - bay_depth * ang.sin();
            let v_fork = 0.42 * ang.cos();
            ring.push(to_world(u_fork * fork_dir, v_fork * fork_dir));
        }
    }
    // Lower (ocean-facing) shore back from +1.0 to -1.0
    for i in (0..=n_half).rev() {
        let u = -1.0 + 2.0 * (i as f64 / n_half as f64);
        let env = (1. - u * u).max(0.).sqrt();
        let taper = 1.0 - 0.14 * (u * fork_dir).max(0.);
        ring.push(to_world(u, -env * taper));
    }
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    ring
}

/// Multi-generator peninsula-tip stepping-stone key chain (`Florida Keys` ribbon & cross-bar
/// coral keys in warm seas, `Cape-Shoal` cuspate moraine islands in cool seas, or craggy
/// fault-strait peak islands off rugged mountainous capes).
fn peninsula_key_chain_geometry(
    center: Point,
    (rx, ry): (f64, f64),
    bearing: f64,
    step: f64,
    (warmth, ruggedness): (f64, f64),
    roll: Chance,
) -> Vec<Vec<Point>> {
    let (sin_b, cos_b) = bearing.sin_cos();
    let bow_sign = if roll.happens([0., 0.], 0.5) { 1. } else { -1. };
    let bow_amp = rx * roll.between([0., 1.], [0.22, 0.42]) * bow_sign;
    let mut parts = Vec::new();

    if warmth > 0.52 && ruggedness < 0.62 {
        // Warm-water Florida Keys habit: long shore-parallel Upper Key ribbons + tidal-pass
        // Middle Keys + NW-SE cross-arc oolite Lower Keys!
        let n_keys = 6 + roll.one_of([1., 0.], 5);
        for k in 0..n_keys {
            let kr = roll.nth(20 + k as i32);
            let s = (k as f64 + 0.45) / n_keys as f64;
            let u = -0.92 + 1.84 * s;
            let v_arc = bow_amp * (1. - u * u) / ry.max(1.);
            let tangent_ang = bearing + (-2. * bow_amp * u / rx.max(1.)).atan();
            let cross_bar = s > 0.62;
            let key_ang = if cross_bar {
                tangent_ang + 0.5 * PI + kr.signed([0., 0.]) * 0.16
            } else {
                tangent_ang + kr.signed([0., 0.]) * 0.08
            };
            let c_pt = [
                center[0] + (u * rx) * cos_b - (v_arc * ry) * sin_b,
                center[1] + (u * rx) * sin_b + (v_arc * ry) * cos_b,
            ];
            let k_rx = if cross_bar {
                (ry * kr.between([1., 0.], [0.42, 0.72])).max(step * 2.)
            } else {
                ((rx / n_keys as f64) * kr.between([1., 1.], [0.72, 1.12])).max(step * 2.4)
            };
            let k_ry = (ry * kr.between([2., 0.], [0.16, 0.28])).max(step * 1.4);
            parts.push(closed_oval(c_pt, (k_rx, k_ry), key_ang, step));
        }
    } else if ruggedness < 0.52 {
        // Glaciated / outwash Cape-Shoal habit (Martha's Vineyard, Nantucket & Elizabeth Isles)
        let n_shoal = 3 + roll.one_of([3., 0.], 3);
        for k in 0..n_shoal {
            let kr = roll.nth(40 + k as i32);
            let s = (k as f64 + 0.4) / n_shoal as f64;
            let u = -0.85 + 1.70 * s;
            let v_off = (bow_amp / ry.max(1.)) * (1. - u * u) + kr.signed([0., 0.]) * 0.35;
            let c_pt = [
                center[0] + (u * rx) * cos_b - (v_off * ry) * sin_b,
                center[1] + (u * rx) * sin_b + (v_off * ry) * cos_b,
            ];
            let scale_k = if k + 2 >= n_shoal { 1.15 } else { 0.55 };
            let k_rx = (ry * scale_k * kr.between([1., 0.], [0.75, 1.35])).max(step * 2.2);
            let k_ry = (ry * scale_k * kr.between([1., 1.], [0.45, 0.82])).max(step * 1.6);
            parts.push(closed_oval(
                c_pt,
                (k_rx, k_ry),
                bearing + kr.signed([2., 0.]) * 0.45,
                step,
            ));
        }
    } else {
        // Rugged Tectonic Cape & Fault-Strait Peak Chain (Peloponnese-Kythera / Aleutian cape tail)
        let n_peaks = 4 + roll.one_of([5., 0.], 4);
        for k in 0..n_peaks {
            let kr = roll.nth(60 + k as i32);
            let s = (k as f64 + 0.4) / n_peaks as f64;
            let u = -0.88 + 1.76 * s;
            let v_arc = (bow_amp / ry.max(1.)) * (1. - u * u);
            let c_pt = [
                center[0] + (u * rx) * cos_b - (v_arc * ry) * sin_b,
                center[1] + (u * rx) * sin_b + (v_arc * ry) * cos_b,
            ];
            let taper = 1.12 - 0.52 * s;
            let k_rx =
                ((rx / n_peaks as f64) * taper * kr.between([1., 0.], [0.62, 1.05])).max(step * 2.);
            let k_ry = (ry * 0.48 * taper * kr.between([1., 1.], [0.65, 1.10])).max(step * 1.6);
            parts.push(closed_oval(
                c_pt,
                (k_rx, k_ry),
                bearing + kr.signed([2., 0.]) * 0.25,
                step,
            ));
        }
    }
    parts
}

/// Channel-breached lagoon-ring coral atoll (`3..7` curved motu reef cays enclosing a lagoon).
fn atoll_ring_geometry(
    center: Point,
    (rx, ry): (f64, f64),
    bearing: f64,
    step: f64,
    roll: Chance,
) -> Vec<Vec<Point>> {
    let (sin_b, cos_b) = bearing.sin_cos();
    let n_motu = 4 + roll.one_of([0., 0.], 4);
    let base_a = roll.angle([0., 1.]);
    let mut parts = Vec::with_capacity(n_motu);
    for k in 0..n_motu {
        let mr = roll.nth(80 + k as i32);
        let a_mid = base_a + 2. * PI * (k as f64 / n_motu as f64) + mr.signed([0., 0.]) * 0.16;
        let span_a = (2. * PI / n_motu as f64) * mr.between([1., 0.], [0.44, 0.74]);
        let rim_w = mr.between([1., 1.], [0.16, 0.26]);
        let n_seg = 10usize;
        let mut ring = Vec::with_capacity(n_seg * 2 + 3);
        let to_world = |r_mult: f64, ang: f64| -> Point {
            let lx = rx * r_mult * ang.cos();
            let ly = ry * r_mult * ang.sin();
            xy(
                center[0] + lx * cos_b - ly * sin_b,
                center[1] + lx * sin_b + ly * cos_b,
            )
        };
        for i in 0..=n_seg {
            let f = i as f64 / n_seg as f64;
            let ang = a_mid - 0.5 * span_a + f * span_a;
            let pinch = 1.0 - 0.35 * (2. * f - 1.).powi(4);
            ring.push(to_world(1.0 + 0.5 * rim_w * pinch, ang));
        }
        for i in (0..=n_seg).rev() {
            let f = i as f64 / n_seg as f64;
            let ang = a_mid - 0.5 * span_a + f * span_a;
            let pinch = 1.0 - 0.35 * (2. * f - 1.).powi(4);
            ring.push(to_world((1.0 - 0.5 * rim_w * pinch).max(0.55), ang));
        }
        if let Some(&first) = ring.first() {
            ring.push(first);
        }
        parts.push(ring);
    }
    let _ = step;
    parts
}
