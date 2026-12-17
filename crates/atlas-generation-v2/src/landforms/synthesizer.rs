//! Physically motivated 3-axis style-space synthesizers for Mountains (`Orogens`),
//! Plateaus/Escarpments/Cuestas (`Escarpments`), and Volcanoes/Calderas (`Volcanics`).
//!
//! Each synthesizer evaluates a multi-stage physical composition
//! (base field -> draped/sapping structure -> discrete landmarks/collapse -> rock hardness `R`
//! resisting weathering `W` -> MFD stream-power incision + hillslope diffusion + talus aprons)
//! in deterministic world-coordinate Rust backed by [`crate::chance`] and [`super::physical_grid`].
use super::{
    construction::wear,
    crater_form::CraterForm,
    edifice_form::EdificeForm,
    fields::FootprintZone,
    mountain_form::MountainForm,
    physical_grid::{
        evolve_stream_power, exact_edt_2d, gaussian_blur_2d, lerp, norm01_active, norm01_into,
        profile_max_edt, rasterize_segments, sample_bilinear, smoothstep, talus_relax,
        vector_ridge_hardness, GridScratch, PhysicalPatch,
    },
    rim_form::RimForm,
    Form, Shape,
};
use crate::{
    chance::{dla_tree, Cellular, Chance, Fractal, FractalShape},
    scale::WorldFrame,
    spatial::{Edge, Graph, Node, Point},
};
use atlas_map::{Bounds, Id};
use std::{collections::BTreeMap, f64::consts::PI};

/// Planform organization of a mountain belt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MountainPlan {
    Spine,
    Massif,
    Folds,
    SpreadingRidge,
    SubductionTrench,
}

/// 3-axis continuous style parameters for an `Orogen`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MountainStyle {
    pub plan: MountainPlan,
    /// Cross-section asymmetry (`0.0` symmetric .. `0.72` steep fault-block scarp).
    pub asym: f64,
    /// Surface erosion age (`0.0` peaked alpine/Rockies .. `1.0` rounded old Appalachians).
    pub smooth: f64,
    pub tilt_sign: f64,
    pub max_gen: usize,
}

impl MountainStyle {
    pub fn from_orogen(
        kind: Shape,
        mf: MountainForm,
        tilt: f64,
        asymmetry: f64,
        branching: u8,
        roughness: f64,
    ) -> Self {
        let plan = match mf {
            MountainForm::SpreadingRidge => MountainPlan::SpreadingRidge,
            MountainForm::SubductionTrench => MountainPlan::SubductionTrench,
            MountainForm::FoldThrustBelt => MountainPlan::Folds,
            MountainForm::WornMassif => MountainPlan::Massif,
            MountainForm::AlpineGlaciated
            | MountainForm::CordilleranDissected
            | MountainForm::FaultBlockFront => {
                if matches!(kind, Shape::StructuralDome | Shape::Hill) {
                    MountainPlan::Massif
                } else if kind == Shape::FoldBelt {
                    MountainPlan::Folds
                } else {
                    MountainPlan::Spine
                }
            }
        };
        let base_asym = match mf {
            MountainForm::FaultBlockFront => 0.52 + 0.22 * asymmetry.clamp(0.0, 1.0),
            MountainForm::FoldThrustBelt => 0.18 + 0.34 * tilt.abs().max(asymmetry * 0.6),
            MountainForm::AlpineGlaciated => 0.06 + 0.24 * tilt.abs(),
            MountainForm::CordilleranDissected => 0.12 + 0.28 * tilt.abs(),
            MountainForm::WornMassif => 0.08 + 0.22 * asymmetry.clamp(0.0, 1.0),
            MountainForm::SpreadingRidge => 0.05,
            MountainForm::SubductionTrench => 0.45,
        };
        let base_smooth: f64 = match mf {
            MountainForm::AlpineGlaciated => 0.04,
            MountainForm::FaultBlockFront => 0.12,
            MountainForm::CordilleranDissected => 0.20,
            MountainForm::FoldThrustBelt => 0.36,
            MountainForm::WornMassif => 0.78,
            MountainForm::SpreadingRidge => 0.22,
            MountainForm::SubductionTrench => 0.45,
        };
        let hill_shift = if kind == Shape::Hill { 0.28 } else { 0.0 };
        let rough_shift = (0.65 - roughness.clamp(0.15, 1.25)) * 0.18;
        Self {
            plan,
            asym: base_asym.clamp(0.0, 0.72),
            smooth: (base_smooth + hill_shift + rough_shift).clamp(0.0, 1.0),
            tilt_sign: if tilt >= 0.0 { 1.0 } else { -1.0 },
            max_gen: (branching as usize).clamp(1, 4),
        }
    }
}

/// World-coordinate axis frame for an elongated or curved landform.
struct AxisFrame {
    center: Point,
    cos_b: f64,
    sin_b: f64,
    half_len: f64,
    half_wid: f64,
    spine: Vec<Point>,
    spine_cum: Vec<f64>,
    spine_total: f64,
}

impl AxisFrame {
    fn new(center: Point, bearing: f64, half_len: f64, half_wid: f64, spine: &[Point]) -> Self {
        let (sin_b, cos_b) = bearing.sin_cos();
        let mut spine_cum = Vec::with_capacity(spine.len());
        let mut total = 0.0;
        for (i, &pt) in spine.iter().enumerate() {
            if i > 0 {
                total += (pt[0] - spine[i - 1][0]).hypot(pt[1] - spine[i - 1][1]);
            }
            spine_cum.push(total);
        }
        Self {
            center,
            cos_b,
            sin_b,
            half_len: half_len.max(20.0),
            half_wid: half_wid.max(15.0),
            spine: spine.to_vec(),
            spine_cum,
            spine_total: total,
        }
    }

    /// Convert world point `p` to normalized `(u, da)` where `u in [-0.55..0.55]` along range
    /// and `da in [-0.5..0.5]` signed across range (`0` on wandering axis).
    fn to_uv(&self, p: Point, phase: f64) -> (f64, f64, [f64; 2]) {
        if self.spine.len() >= 2 && self.spine_total > 1.0 {
            let mut best_d2 = f64::INFINITY;
            let mut best_s = 0.0;
            let mut best_signed = 0.0;
            let mut best_nx = -self.sin_b;
            let mut best_ny = self.cos_b;
            for i in 0..(self.spine.len() - 1) {
                let a = self.spine[i];
                let b = self.spine[i + 1];
                let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
                let l2 = vx * vx + vy * vy;
                let t = if l2 > 1e-9 {
                    (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let qx = a[0] + t * vx;
                let qy = a[1] + t * vy;
                let (rx, ry) = (p[0] - qx, p[1] - qy);
                let d2 = rx * rx + ry * ry;
                if d2 < best_d2 {
                    best_d2 = d2;
                    let seg_l = l2.sqrt().max(1e-9);
                    let (nx, ny) = (-vy / seg_l, vx / seg_l);
                    best_s = self.spine_cum[i] + t * seg_l;
                    best_signed = rx * nx + ry * ny;
                    best_nx = nx;
                    best_ny = ny;
                }
            }
            let u = (best_s / self.spine_total - 0.5) * 0.96;
            let wander = 0.04 * (2.0 * PI * 0.9 * u + phase).sin()
                + 0.02 * (2.0 * PI * 2.1 * u + 1.7 * phase).sin();
            let da = (best_signed / (2.2 * self.half_wid)) - wander;
            (u, da, [best_nx, best_ny])
        } else {
            let dx = p[0] - self.center[0];
            let dy = p[1] - self.center[1];
            let u = (dx * self.cos_b + dy * self.sin_b) / (2.2 * self.half_len);
            let v = (-dx * self.sin_b + dy * self.cos_b) / (2.2 * self.half_wid);
            let wander = 0.06 * (2.0 * PI * 0.85 * u + phase).sin()
                + 0.025 * (2.0 * PI * 2.2 * u + 2.0 + phase).sin();
            (u, v - wander, [-self.sin_b, self.cos_b])
        }
    }

    fn from_uv(&self, u: f64, da: f64, phase: f64) -> Point {
        if self.spine.len() >= 2 && self.spine_total > 1.0 {
            let wander = 0.04 * (2.0 * PI * 0.9 * u + phase).sin()
                + 0.02 * (2.0 * PI * 2.1 * u + 1.7 * phase).sin();
            let frac = (u / 0.96 + 0.5).clamp(0.0, 1.0);
            let target_s = frac * self.spine_total;
            let idx = self
                .spine_cum
                .partition_point(|&c| c < target_s)
                .saturating_sub(1)
                .min(self.spine.len() - 2);
            let a = self.spine[idx];
            let b = self.spine[idx + 1];
            let seg_l = (self.spine_cum[idx + 1] - self.spine_cum[idx]).max(1e-9);
            let t = ((target_s - self.spine_cum[idx]) / seg_l).clamp(0.0, 1.0);
            let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
            let len = vx.hypot(vy).max(1e-9);
            let (nx, ny) = (-vy / len, vx / len);
            let off = (da + wander) * (2.2 * self.half_wid);
            [a[0] + t * vx + off * nx, a[1] + t * vy + off * ny]
        } else {
            let wander = 0.06 * (2.0 * PI * 0.85 * u + phase).sin()
                + 0.025 * (2.0 * PI * 2.2 * u + 2.0 + phase).sin();
            let along = u * (2.2 * self.half_len);
            let across = (da + wander) * (2.2 * self.half_wid);
            [
                self.center[0] + along * self.cos_b - across * self.sin_b,
                self.center[1] + along * self.sin_b + across * self.cos_b,
            ]
        }
    }
}

/// Geometric dimensions of an `Orogen` passed to [`build_draped_orogen_graph`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct OrogenDims {
    pub center: Point,
    pub bearing: f64,
    pub half_len: f64,
    pub half_wid: f64,
    pub height_m: f64,
}

/// Characteristic single-ridge flank half-width (in metres) derived from physical relief `height_m`
/// and mountain slope grade rather than stretching one ridge across total feature width `hw`.
pub(crate) fn physical_ridge_flank_m(height_m: f64, hw: f64, style: MountainStyle) -> f64 {
    let grade = match style.plan {
        MountainPlan::Folds => lerp(0.36, 0.20, style.smooth),
        MountainPlan::Massif => lerp(0.28, 0.15, style.smooth),
        _ => lerp(0.34, 0.18, style.smooth),
    };
    let raw = height_m.abs().max(180.0) / grade;
    raw.clamp((0.065 * hw).max(220.0), (0.40 * hw).max(320.0))
}

/// Build the field-draped mountain ridge graph (`Graph<f64>` + `stations`) during `Orogens::articulate`,
/// filling the belt's `length × width` extent with sub-ranges, dendritic branches, fold lanes,
/// summits, and sagging passes at physical scale `r0_phys`.
pub(crate) fn build_draped_orogen_graph(
    place_id: Id,
    seed: u64,
    dims: OrogenDims,
    spine: &[Point],
    style: MountainStyle,
    mut keep_pt: impl FnMut(Point) -> Result<bool, String>,
) -> Result<(Graph<f64>, BTreeMap<Id, [f64; 2]>), String> {
    let OrogenDims {
        center,
        bearing,
        half_len,
        half_wid,
        height_m,
    } = dims;
    let draw = Chance::for_seed(seed, "orogen.draped.skeleton").about(&place_id.to_bytes());
    let phase = draw.unit([0.0, 0.0]) * PI * 2.0;
    let axis = AxisFrame::new(center, bearing, half_len, half_wid, spine);
    let r0_phys = physical_ridge_flank_m(height_m, half_wid.max(20.0), style);

    // Base uplift grid scaled to physical ridge spacing so wide cordilleras resolve multiple sub-ranges
    let nc = ((2.2 * half_len.max(half_wid) / (0.34 * r0_phys)).round() as usize).clamp(96, 192);
    let pad_l = half_len * 1.35;
    let pad_w = half_wid * 1.45;
    let reach = pad_l.max(pad_w);
    let bounds = if spine.len() >= 2 {
        let mut b = Bounds(
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        for &pt in spine {
            b.0 = b.0.min(pt[0] - pad_w);
            b.1 = b.1.min(pt[1] - pad_w);
            b.2 = b.2.max(pt[0] + pad_w);
            b.3 = b.3.max(pt[1] + pad_w);
        }
        b
    } else {
        Bounds(
            center[0] - reach,
            center[1] - reach,
            center[0] + reach,
            center[1] + reach,
        )
    };
    let cell_m = ((bounds.2 - bounds.0).max(bounds.3 - bounds.1) / nc as f64).max(1.0);

    let wl_base = (1.55 * r0_phys).max(120.0);
    let rid_f = Fractal::new(
        draw.nth(1),
        wl_base,
        6,
        2.0,
        0.85,
        FractalShape::SignalRidges {
            offset: 1.0,
            gain: 1.6,
        },
    )
    .map_err(String::from)?;
    let soft_f = Fractal::new(draw.nth(2), wl_base * 0.9, 5, 2.0, 0.88, FractalShape::Fbm)
        .map_err(String::from)?;
    let warp_f = Fractal::new(draw.nth(3), wl_base * 1.3, 3, 2.0, 0.90, FractalShape::Fbm)
        .map_err(String::from)?;

    let sigma0 = match style.plan {
        MountainPlan::Spine | MountainPlan::SpreadingRidge | MountainPlan::SubductionTrench => 0.22,
        MountainPlan::Massif => 0.27,
        MountainPlan::Folds => 0.32,
    };
    let u_end = match style.plan {
        MountainPlan::Massif => 0.44,
        _ => 0.54,
    };
    let v_div = -0.10 * style.asym * style.tilt_sign;
    let ridged_w = lerp(0.75, 0.15, style.smooth);

    let mut env_grid = vec![0.0_f64; nc * nc];
    let mut active_env = vec![false; nc * nc];
    let mut rid_raw = vec![0.0_f64; nc * nc];
    let mut soft_raw = vec![0.0_f64; nc * nc];
    let mut u_grid = vec![0.0_f64; nc * nc];

    for r in 0..nc {
        let py = bounds.1 + (bounds.3 - bounds.1) * ((r as f64 + 0.5) / nc as f64);
        for c in 0..nc {
            let px = bounds.0 + (bounds.2 - bounds.0) * ((c as f64 + 0.5) / nc as f64);
            let (u, da0, _) = axis.to_uv([px, py], phase);
            let dap = da0 - v_div;
            let sig = sigma0 * (1.0 + style.asym * ((dap * style.tilt_sign) / 0.035).tanh());
            let m = (-(dap / sig.max(0.04)).powi(2)).exp()
                * smoothstep(-u_end, -u_end + 0.22, u)
                * (1.0 - smoothstep(u_end - 0.22, u_end, u));
            let idx = r * nc + c;
            env_grid[idx] = m;
            u_grid[idx] = u;
            if m > 1e-4 {
                active_env[idx] = true;
                let wx = warp_f.sample([px, py], 0.0) * wl_base * 0.22;
                let wy = warp_f.sample([px + 1730.0, py - 910.0], 0.0) * wl_base * 0.22;
                rid_raw[idx] = rid_f.sample([px + wx, py + wy], 0.0);
                soft_raw[idx] = soft_f.sample([px + wx, py + wy], 0.0);
            }
        }
    }
    let mut q_scratch = Vec::new();
    let mut rid_n = vec![0.0_f64; nc * nc];
    let mut soft_n = vec![0.0_f64; nc * nc];
    norm01_active(&rid_raw, &active_env, 1.0, 99.0, &mut q_scratch, &mut rid_n);
    norm01_active(
        &soft_raw,
        &active_env,
        1.0,
        99.0,
        &mut q_scratch,
        &mut soft_n,
    );
    let mut b_raw = vec![0.0_f64; nc * nc];
    for idx in 0..(nc * nc) {
        if active_env[idx] {
            b_raw[idx] = env_grid[idx].powf(0.92)
                * (0.24 + 0.76 * (ridged_w * rid_n[idx] + (1.0 - ridged_w) * soft_n[idx]));
        }
    }
    let mut b_grid = vec![0.0_f64; nc * nc];
    norm01_into(&b_raw, 0.0, 100.0, &mut q_scratch, &mut b_grid);

    let to_world = |gx: f64, gy: f64| -> Point {
        [
            bounds.0 + (gx / nc as f64) * (bounds.2 - bounds.0),
            bounds.1 + (gy / nc as f64) * (bounds.3 - bounds.1),
        ]
    };
    let to_grid = |pt: Point| -> [f64; 2] {
        [
            ((pt[0] - bounds.0) / (bounds.2 - bounds.0).max(1.0)) * nc as f64,
            ((pt[1] - bounds.1) / (bounds.3 - bounds.1).max(1.0)) * nc as f64,
        ]
    };

    // Segments in world coordinates: (p0, p1, hier0, hier1, chain_group)
    let mut raw_segs: Vec<(Point, Point, f64, f64, i64)> = Vec::new();

    match style.plan {
        MountainPlan::Massif => {
            let stick: Vec<f64> = b_grid.iter().map(|&b| 0.04 + 0.96 * b.powf(2.1)).collect();
            let spawn: Vec<f64> = env_grid.iter().map(|&m| m.powf(1.4)).collect();
            let n_roots = ((1.35 * half_len / r0_phys).round() as usize).clamp(1, 9);
            let mut roots = Vec::with_capacity(n_roots);
            for rk in 0..n_roots {
                let u_t = if n_roots == 1 {
                    0.0
                } else {
                    lerp(-0.30, 0.30, rk as f64 / (n_roots - 1) as f64)
                };
                let band = (0.34 / n_roots as f64).max(0.05);
                if let Some(best) = (0..(nc * nc))
                    .filter(|&i| (u_grid[i] - u_t).abs() <= band && env_grid[i] > 0.25)
                    .max_by(|&a, &b| b_grid[a].total_cmp(&b_grid[b]))
                {
                    if !roots.contains(&best) {
                        roots.push(best);
                    }
                }
            }
            if roots.is_empty() {
                roots.push((nc * nc) / 2);
            }
            let particles = ((nc * nc) / 7).clamp(320, 3200);
            if let Ok(tree) = dla_tree(draw.nth(10), nc, &stick, &spawn, &roots, particles, 18_000)
            {
                for (k, &par) in tree.parent.iter().enumerate() {
                    if let Some(p) = par {
                        if tree.hierarchy[k] < 0.14 && k % 2 == 1 {
                            continue;
                        }
                        let a = to_world(
                            tree.positions[p][0] * nc as f64,
                            tree.positions[p][1] * nc as f64,
                        );
                        let b = to_world(
                            tree.positions[k][0] * nc as f64,
                            tree.positions[k][1] * nc as f64,
                        );
                        raw_segs.push((a, b, tree.hierarchy[p], tree.hierarchy[k], 0));
                    }
                }
            }
        }
        MountainPlan::SpreadingRidge => {
            let n_seg = ((1.6 * half_len / r0_phys).round() as usize).clamp(4, 14);
            let mut rng = draw.stream(0x592EAD);
            for s_idx in 0..n_seg {
                let u0 = -0.45 + 0.90 * (s_idx as f64 / n_seg as f64);
                let u1 = -0.45 + 0.90 * ((s_idx + 1) as f64 / n_seg as f64) - 0.015;
                let off = ((s_idx as f64 % 2.0) - 0.5) * 0.14 + (rng.uniform() - 0.5) * 0.06;
                let mut prev = axis.from_uv(u0, off, phase);
                for k in 1..=5 {
                    let u = lerp(u0, u1, k as f64 / 5.0);
                    let cur = axis.from_uv(u, off, phase);
                    raw_segs.push((prev, cur, 0.92, 0.92, s_idx as i64));
                    prev = cur;
                }
            }
        }
        MountainPlan::SubductionTrench => {
            let mut prev = axis.from_uv(-0.46, 0.0, phase);
            for k in 1..=14 {
                let u = lerp(-0.46, 0.46, k as f64 / 14.0);
                let cur = axis.from_uv(u, 0.0, phase);
                raw_segs.push((prev, cur, 0.95, 0.95, 0));
                prev = cur;
            }
        }
        MountainPlan::Spine | MountainPlan::Folds => {
            let mut rng = draw.stream(0x5914E);
            let is_folds = style.plan == MountainPlan::Folds;
            // (u_start, u_stop, lane_da, trunk_weight, chain_group)
            let lanes: Vec<(f64, f64, f64, f64, i64)> = if is_folds {
                let n_lanes = ((1.85 * half_wid / (1.28 * r0_phys)).round() as usize).clamp(5, 15);
                let mut v = Vec::new();
                let mut grp = 1_i64;
                for k in 0..n_lanes {
                    let t = -1.0 + 2.0 * (k as f64 / (n_lanes - 1).max(1) as f64);
                    let lane = t
                        * 0.92
                        * sigma0
                        * (1.0 + 0.42 * style.asym * t.signum() * style.tilt_sign);
                    let w_fold = (1.0 - 0.28 * t.abs()).clamp(0.62, 1.0);
                    let u0 = -0.46 + rng.uniform() * 0.14;
                    let u1 = 0.32 + rng.uniform() * 0.14;
                    if k % 3 == 1 && half_len > 1.2 * half_wid {
                        let um = -0.10 + 0.26 * rng.uniform();
                        v.push((u0, um - 0.032, lane, w_fold, grp));
                        grp += 1;
                        v.push((um + 0.032, u1, lane + 0.024, w_fold, grp));
                        grp += 1;
                    } else {
                        v.push((u0, u1, lane, w_fold, grp));
                        grp += 1;
                    }
                }
                v
            } else {
                // Primary divide trunk + flanking sub-range trunks when the mountain belt is multiple physical ridges wide!
                let mut v = vec![(-0.45, 0.45, 0.0, 1.0, 0_i64)];
                let belt_ratio = (half_wid / r0_phys).max(1.0);
                let n_flank = (((belt_ratio - 1.35) / 1.45).floor().max(0.0) as usize).min(3);
                for fk in 1..=n_flank {
                    for &sgn in &[-1.0_f64, 1.0_f64] {
                        let lane_m = sgn
                            * fk as f64
                            * 1.45
                            * r0_phys
                            * (1.0 + 0.32 * style.asym * sgn * style.tilt_sign);
                        let lane_da = (lane_m / (2.2 * half_wid.max(20.0))).clamp(-0.34, 0.34);
                        let w_sub = (1.0 - 0.18 * fk as f64).clamp(0.52, 0.88);
                        // Split long flanking sub-ranges into staggered en-echelon segments separated by water gaps
                        let n_chunks = ((half_len / (4.5 * r0_phys)).round() as usize).clamp(1, 4);
                        let span_u = 0.84 / n_chunks as f64;
                        for ck in 0..n_chunks {
                            let u0 = -0.42 + ck as f64 * span_u + 0.04 * rng.uniform();
                            let u1 = (u0 + span_u - 0.045 - 0.03 * rng.uniform()).min(0.43);
                            if u1 > u0 + 0.08 {
                                v.push((u0, u1, lane_da + (rng.uniform() - 0.5) * 0.025, w_sub, 0));
                            }
                        }
                    }
                }
                v
            };

            let step_g = 2.0_f64;
            let max_gen = if is_folds { 0 } else { style.max_gen.min(3) };
            let spacing_phys_g = (0.78 * r0_phys / cell_m).clamp(5.0, 20.0);
            let spur_phys_g = (1.40 * r0_phys / cell_m).clamp(9.0, 38.0);

            for (u_start, u_stop, lane, w_trunk, grp) in lanes {
                let p0_w = axis.from_uv(u_start, lane, phase);
                let mut p = to_grid(p0_w);
                let p1_w = axis.from_uv(u_start + 0.04, lane, phase);
                let p1_g = to_grid(p1_w);
                let mut heading = (p1_g[1] - p[1]).atan2(p1_g[0] - p[0]);
                let mut s = 0.0;
                let spacing0 = if is_folds {
                    spacing_phys_g * 1.35
                } else {
                    spacing_phys_g
                };
                let mut next_b = spacing0 * (0.55 + 0.70 * rng.uniform());
                let mut side = if rng.uniform() < 0.5 { -1.0 } else { 1.0 };
                let mut spur_queue: Vec<([f64; 2], f64, f64, usize, f64)> = Vec::new();

                while s < (nc as f64) * 1.85 {
                    let w_here = to_world(p[0], p[1]);
                    let (u_here, da_here, _) = axis.to_uv(w_here, phase);
                    if u_here > u_stop {
                        break;
                    }
                    let target_pt = to_grid(axis.from_uv(u_here + 0.04, lane, phase));
                    let lane_ang = (target_pt[1] - p[1]).atan2(target_pt[0] - p[0]);
                    let mut d_ang = (lane_ang - heading + PI).rem_euclid(2.0 * PI) - PI;
                    d_ang = d_ang.clamp(-0.6, 0.6);
                    let perp = heading + 0.5 * PI;
                    let drape = sample_bilinear(
                        &b_grid,
                        nc,
                        nc,
                        p[0] + 3.2 * perp.cos(),
                        p[1] + 3.2 * perp.sin(),
                    ) - sample_bilinear(
                        &b_grid,
                        nc,
                        nc,
                        p[0] - 3.2 * perp.cos(),
                        p[1] - 3.2 * perp.sin(),
                    );
                    let gain = if is_folds { 0.34 } else { 0.24 };
                    let drape_w = if is_folds { 0.30 } else { 1.25 };
                    heading += gain * d_ang + drape_w * drape + (rng.uniform() - 0.5) * 0.09;
                    let q = [p[0] + step_g * heading.cos(), p[1] + step_g * heading.sin()];
                    if q[0] < 3.0 || q[0] > (nc - 4) as f64 || q[1] < 3.0 || q[1] > (nc - 4) as f64
                    {
                        break;
                    }
                    raw_segs.push((
                        to_world(p[0], p[1]),
                        to_world(q[0], q[1]),
                        w_trunk,
                        w_trunk,
                        grp,
                    ));
                    p = q;
                    s += step_g;

                    if max_gen > 0 && s >= next_b {
                        let ang_deg = 48.0 + 28.0 * rng.uniform();
                        let s_ang = heading + side * ang_deg.to_radians();
                        let ahead_w = to_world(p[0] + 4.0 * s_ang.cos(), p[1] + 4.0 * s_ang.sin());
                        let (_, da_ahead, _) = axis.to_uv(ahead_w, phase);
                        let gentle = (da_ahead - da_here) * style.tilt_sign > 0.0;
                        let mut len_g =
                            spur_phys_g * (0.72 + 0.65 * rng.uniform()) * (0.55 + 0.45 * w_trunk);
                        len_g *= if gentle {
                            1.0 + 0.50 * style.asym
                        } else {
                            1.0 - 0.40 * style.asym
                        };
                        spur_queue.push((p, s_ang, len_g, 1, w_trunk * 0.74));
                        if rng.uniform() < 0.85 {
                            side = -side;
                        }
                        next_b = s + spacing0 * (0.65 + 0.70 * rng.uniform());
                    }
                }

                // Grow queued spurs and sub-spurs draped onto B
                let mut q_idx = 0;
                while q_idx < spur_queue.len() {
                    let (mut sp, mut sang, slen, gen, w0) = spur_queue[q_idx];
                    q_idx += 1;
                    let h0 = sang;
                    let n_steps = ((slen / step_g).round() as usize).max(2);
                    let mut w_prev = w0;
                    let mut forked = false;
                    for step_i in 0..n_steps {
                        let perp = sang + 0.5 * PI;
                        let dr = sample_bilinear(
                            &b_grid,
                            nc,
                            nc,
                            sp[0] + 2.8 * perp.cos(),
                            sp[1] + 2.8 * perp.sin(),
                        ) - sample_bilinear(
                            &b_grid,
                            nc,
                            nc,
                            sp[0] - 2.8 * perp.cos(),
                            sp[1] - 2.8 * perp.sin(),
                        );
                        sang += 0.75 * dr + 0.12 * (h0 - sang) + (rng.uniform() - 0.5) * 0.11;
                        let sq = [sp[0] + step_g * sang.cos(), sp[1] + step_g * sang.sin()];
                        if sq[0] < 3.0
                            || sq[0] > (nc - 4) as f64
                            || sq[1] < 3.0
                            || sq[1] > (nc - 4) as f64
                        {
                            break;
                        }
                        if !is_folds && sample_bilinear(&env_grid, nc, nc, sq[0], sq[1]) < 0.04 {
                            break;
                        }
                        let frac = (step_i + 1) as f64 / n_steps as f64;
                        let w_cur = (w0 * (1.0 - 0.72 * frac)).max(0.14);
                        raw_segs.push((
                            to_world(sp[0], sp[1]),
                            to_world(sq[0], sq[1]),
                            w_prev,
                            w_cur,
                            grp,
                        ));
                        if gen < max_gen
                            && !forked
                            && frac > 0.34
                            && frac < 0.72
                            && n_steps >= 5
                            && rng.uniform() < 0.72
                        {
                            forked = true;
                            let f_side = if rng.uniform() < 0.5 { 1.0 } else { -1.0 };
                            let f_ang = sang + f_side * (48.0 + 24.0 * rng.uniform()).to_radians();
                            spur_queue.push((
                                sq,
                                f_ang,
                                slen * (0.40 + 0.20 * rng.uniform()),
                                gen + 1,
                                w_cur * 0.74,
                            ));
                        }
                        sp = sq;
                        w_prev = w_cur;
                    }
                }
            }
        }
    }

    // Build Graph<f64> with Poisson-disk summit accordance & sagging-col station heights at physical spacing!
    let is_marine = matches!(
        style.plan,
        MountainPlan::SpreadingRidge | MountainPlan::SubductionTrench
    );
    let col_delta = lerp(0.32, 0.08, style.smooth);
    let lam0_m = ((if style.plan == MountainPlan::Folds {
        1.45
    } else {
        0.92
    }) * r0_phys)
        .max(160.0);

    // Smooth B for summit accordance envelope
    let mut b_smooth_raw = vec![0.0_f64; nc * nc];
    let mut b_tmp = Vec::new();
    gaussian_blur_2d(&b_grid, &mut b_smooth_raw, &mut b_tmp, nc, nc, 2.8);
    let mut b_smooth = vec![0.0_f64; nc * nc];
    norm01_into(&b_smooth_raw, 0.0, 100.0, &mut q_scratch, &mut b_smooth);

    // Greedy Poisson-disk summit sites along high-hierarchy vertices
    let mut cand_pts: Vec<(Point, f64, f64)> = Vec::new();
    let mut deg_counts: BTreeMap<(i64, i64, i64), usize> = BTreeMap::new();
    for &(a, b, h0, h1, grp) in &raw_segs {
        if h0 >= 0.30 {
            *deg_counts
                .entry((
                    grp,
                    (a[0] * 2.0).round() as i64,
                    (a[1] * 2.0).round() as i64,
                ))
                .or_default() += 1;
        }
        if h1 >= 0.30 {
            *deg_counts
                .entry((
                    grp,
                    (b[0] * 2.0).round() as i64,
                    (b[1] * 2.0).round() as i64,
                ))
                .or_default() += 1;
        }
    }
    let mut s_rng = draw.stream(0x5A11_7001);
    for &(a, b, h0, h1, grp) in &raw_segs {
        for (pt, h) in [(a, h0), (b, h1)] {
            let gp = to_grid(pt);
            let bs = sample_bilinear(&b_smooth, nc, nc, gp[0], gp[1]).max(0.10);
            let w = bs.powf(0.80) * (0.45 + 0.55 * h);
            if w > 0.22 {
                let deg = deg_counts
                    .get(&(
                        grp,
                        (pt[0] * 2.0).round() as i64,
                        (pt[1] * 2.0).round() as i64,
                    ))
                    .copied()
                    .unwrap_or(1);
                let pri = if deg >= 3 {
                    2.0 + w
                } else {
                    w * (0.72 + 0.28 * s_rng.uniform())
                };
                cand_pts.push((pt, w, pri));
            }
        }
    }
    // hpc-exempt: small (~300-1800 vertex) summit candidate ordering during feature articulation.
    cand_pts.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut summits: Vec<(Point, f64)> = Vec::new();
    for (pt, w, _) in cand_pts {
        if summits.len() >= 384 {
            break;
        }
        let lam = lam0_m * (0.55 + 0.45 * w);
        if summits
            .iter()
            .any(|&(sp, sl)| (sp[0] - pt[0]).hypot(sp[1] - pt[1]) < 0.5 * (sl + lam))
        {
            continue;
        }
        summits.push((pt, lam));
    }
    let crest_sag_at = |pt: Point, w_acc: f64| -> f64 {
        if summits.is_empty() {
            return w_acc.clamp(0.12, 1.15);
        }
        let mut best_d = f64::INFINITY;
        let mut best_lam = lam0_m;
        for &(sp, sl) in &summits {
            let d = (sp[0] - pt[0]).hypot(sp[1] - pt[1]);
            if d < best_d {
                best_d = d;
                best_lam = sl;
            }
        }
        (w_acc * (1.0 - col_delta * smoothstep(0.0, 0.5 * best_lam, best_d))).clamp(0.10, 1.15)
    };

    let mut graph = Graph::default();
    let mut stations = BTreeMap::new();
    let mut vertex_ids: BTreeMap<(i64, i64, i64), Id> = BTreeMap::new();
    let mut next_vid = 0usize;
    let mut node_for = |grp: i64, pt: Point, graph: &mut Graph<f64>| -> Id {
        let key = (
            grp,
            (pt[0] * 10.0).round() as i64,
            (pt[1] * 10.0).round() as i64,
        );
        if let Some(&id) = vertex_ids.get(&key) {
            id
        } else {
            let id = Id::v5(place_id, format!("vn-{next_vid}").as_bytes());
            next_vid += 1;
            vertex_ids.insert(key, id);
            graph.nodes.insert(id, pt);
            id
        }
    };
    for (idx, &(a, b, h0, h1, grp)) in raw_segs.iter().enumerate() {
        if (a[0] - b[0]).hypot(a[1] - b[1]) <= 0.2 {
            continue;
        }
        if is_marine && (!keep_pt(a)? || !keep_pt(b)?) {
            continue;
        }
        let ga = to_grid(a);
        let gb = to_grid(b);
        let ba = sample_bilinear(&b_smooth, nc, nc, ga[0], ga[1]).max(0.12);
        let bb = sample_bilinear(&b_smooth, nc, nc, gb[0], gb[1]).max(0.12);
        let wa = crest_sag_at(a, ba.powf(0.80) * (0.45 + 0.55 * h0));
        let wb = crest_sag_at(b, bb.powf(0.80) * (0.45 + 0.55 * h1));

        let na = node_for(grp, a, &mut graph);
        let nb = node_for(grp, b, &mut graph);
        if na == nb {
            continue;
        }
        let eid = Id::v5(place_id, format!("e-{idx}").as_bytes());
        graph.edges.push(Edge {
            id: eid,
            from: na,
            to: nb,
            attribute: (0.5 * (h0 + h1)).clamp(0.16, 1.0),
        });
        stations.insert(eid, [wa, wb]);
    }
    if graph.edges.is_empty() && !is_marine {
        let a = axis.from_uv(-0.35, 0.0, phase);
        let b = axis.from_uv(0.35, 0.0, phase);
        let na = Node {
            id: Id::v5(place_id, b"fallback-a"),
            position: a,
        };
        let nb = Node {
            id: Id::v5(place_id, b"fallback-b"),
            position: b,
        };
        let eid = Id::v5(place_id, b"fallback-e");
        graph.nodes.insert(na.id, na.position);
        graph.nodes.insert(nb.id, nb.position);
        graph.edges.push(Edge {
            id: eid,
            from: na.id,
            to: nb.id,
            attribute: 1.0,
        });
        stations.insert(eid, [0.85, 0.80]);
    }

    Ok((graph, stations))
}

/// Choose grid dimensions `(cols, rows, padded_bounds)` covering the active map window at native
/// pixel spacing (`finest_m`, up to `608 × 608` cells) so features are never stretched from a
/// coarser feature-wide buffer, while preserving full horizontal `support` on cylindrical worlds
/// so periodic images across the longitude seam remain identical.
fn patch_grid_for(
    support: Bounds,
    active_frame: Bounds,
    world: WorldFrame,
    finest_m: f64,
    parent_resolved_m: Option<f64>,
) -> Option<(Bounds, usize, usize, f64)> {
    let active_span = (active_frame.2 - active_frame.0).max(active_frame.3 - active_frame.1);
    let margin = (finest_m * 24.0)
        .max(parent_resolved_m.unwrap_or(0.0) * 1.6)
        .min(active_span * 0.25)
        .max(finest_m * 4.0);
    let full_wrap_x = world.width().is_some_and(|ww| {
        (active_frame.2 - active_frame.0) >= ww * 0.9 && (support.2 - support.0) <= ww * 1.5
    });
    let win = Bounds(
        if full_wrap_x {
            support.0
        } else {
            support.0.max(active_frame.0 - margin)
        },
        support.1.max(active_frame.1 - margin),
        if full_wrap_x {
            support.2
        } else {
            support.2.min(active_frame.2 + margin)
        },
        support.3.min(active_frame.3 + margin),
    );
    let w = win.2 - win.0;
    let h = win.3 - win.1;
    if w <= 1.0 || h <= 1.0 {
        return None;
    }
    let long_m = w.max(h);
    let ideal_step = finest_m.max(2.0);
    let long_n = ((long_m / ideal_step).round() as usize).clamp(48, 608);
    let step_m = long_m / (long_n - 1) as f64;
    let cols = ((w / step_m).round() as usize + 1).clamp(36, 608);
    let rows = ((h / step_m).round() as usize + 1).clamp(36, 608);
    let exact_bounds = Bounds(
        win.0,
        win.1,
        win.0 + (cols - 1) as f64 * step_m,
        win.1 + (rows - 1) as f64 * step_m,
    );
    Some((exact_bounds, cols, rows, step_m))
}

fn build_coarse_band(
    heights: &[f64],
    rows: usize,
    cols: usize,
    step_m: f64,
    parent_resolved_m: Option<f64>,
    scratch: &mut GridScratch,
) -> Option<Vec<f32>> {
    let parent_m = parent_resolved_m?;
    if parent_m <= step_m * 1.15 {
        return None;
    }
    let sigma_px = (0.55 * parent_m / step_m).max(0.8);
    let mut blurred = vec![0.0_f64; rows * cols];
    let mut tmp = Vec::new();
    let _ = scratch;
    gaussian_blur_2d(heights, &mut blurred, &mut tmp, rows, cols, sigma_px);
    Some(blurred.into_iter().map(|v| v as f32).collect())
}

/// Synthesize a 3D physical relief patch for an `Orogen` (`Spine`, `Massif`, `Folds`,
/// `SpreadingRidge`, or `SubductionTrench`), including generative child spur/arête sprouting
/// when zoomed into a regional or local sub-window.
#[expect(
    clippy::too_many_arguments,
    reason = "Orogen patch synthesis reads Form, MountainForm, cross-strike tilt, stations, world frame, map window, seed, roughness, sampling resolution, parent floor, and reusable HPC scratch"
)]
pub(crate) fn synthesize_orogen_patch(
    f: &Form,
    (mf, tilt, branching): (MountainForm, f64, u8),
    stations: &BTreeMap<Id, [f64; 2]>,
    world: WorldFrame,
    active_frame: Bounds,
    seed: u64,
    roughness: f64,
    finest_m: f64,
    parent_resolved_m: Option<f64>,
    scratch: &mut GridScratch,
) -> Result<Option<PhysicalPatch>, String> {
    let hw = f.width.max(20.0);
    let hl = f.length.max(hw);
    let support = f.support();
    let Some((bounds, cols, rows, step_m)) =
        patch_grid_for(support, active_frame, world, finest_m, parent_resolved_m)
    else {
        return Ok(None);
    };
    let n = rows * cols;
    let draw = Chance::for_seed(seed, "synth.orogen").about(&f.id.to_bytes());
    let style = MountainStyle::from_orogen(f.kind, mf, tilt, f.asymmetry, branching, roughness);
    let phase = draw.unit([0.0, 0.0]) * PI * 2.0;

    // Reconstruct ordered axis spine if edges exist
    let axis = AxisFrame::new(f.center, f.bearing, hl, hw, &[]);

    // Submarine Subduction Trench: deep asymmetric foredeep (< 0) + outer flexural rise!
    if style.plan == MountainPlan::SubductionTrench {
        let turb = Fractal::new(
            draw.nth(2),
            (hw * 0.75).max(80.0),
            8,
            2.0,
            0.80,
            FractalShape::Turbulence,
        )
        .map_err(String::from)?;
        let fbm = Fractal::new(
            draw.nth(3),
            (hw * 1.1).max(120.0),
            7,
            2.0,
            0.82,
            FractalShape::Fbm,
        )
        .map_err(String::from)?;
        let spine_idx = f.ridge_index();
        let mut h_buf = vec![0.0_f64; n];
        for r in 0..rows {
            let py = bounds.1 + r as f64 * step_m;
            for c in 0..cols {
                let px = bounds.0 + c as f64 * step_m;
                let p = [px, py];
                let d_signed = if !f.ridges.edges.is_empty() {
                    spine_idx
                        .sections_with_ridge_meta(p, hw * 1.8)
                        .into_iter()
                        .min_by(|a, b| a.3.abs().total_cmp(&b.3.abs()))
                        .map_or(hw * 2.0, |s| s.5)
                } else {
                    let (_, da, _) = axis.to_uv(p, phase);
                    da * 2.2 * hw
                };
                let u = d_signed / hw;
                if u.abs() >= 1.55 {
                    continue;
                }
                let tv = world.sample(p, |q| turb.sample(q, step_m));
                let fv = world.sample(p, |q| fbm.sample(q, step_m));
                let foredeep = (1.0 - smoothstep(0.15, 1.15, (u + 0.12).abs()))
                    * (0.72 + 0.34 * tv + 0.16 * fv);
                let outer_rise = 0.16 * (1.0 - smoothstep(0.0, 0.45, (u - 0.82).abs()));
                h_buf[r * cols + c] = f.height * (outer_rise - foredeep);
            }
        }
        let coarse = build_coarse_band(&h_buf, rows, cols, step_m, parent_resolved_m, scratch);
        return Ok(Some(PhysicalPatch::new(
            bounds,
            cols,
            rows,
            h_buf.into_iter().map(|v| v as f32).collect(),
            None,
            coarse,
        )));
    }

    // 1. World-coordinate base uplift field B(x, y) keyed to physical ridge scale `r0_phys`!
    let r0_phys = physical_ridge_flank_m(f.height, hw, style);
    let wl_base = (1.55 * r0_phys).max(60.0);
    let rid_f = Fractal::new(
        draw.nth(1),
        wl_base,
        12,
        2.0,
        0.85,
        FractalShape::SignalRidges {
            offset: 1.0,
            gain: 1.7,
        },
    )
    .map_err(String::from)?;
    let soft_f = Fractal::new(
        draw.nth(2),
        wl_base * 0.88,
        11,
        2.0,
        0.90,
        FractalShape::Fbm,
    )
    .map_err(String::from)?;
    let warp_f = Fractal::new(draw.nth(3), wl_base * 1.35, 8, 2.0, 0.88, FractalShape::Fbm)
        .map_err(String::from)?;
    let lith_f = Fractal::new(
        draw.nth(4),
        (0.72 * r0_phys).max(28.0),
        10,
        2.0,
        0.88,
        FractalShape::Fbm,
    )
    .map_err(String::from)?;
    let weath_f = Fractal::new(
        draw.nth(5),
        (0.68 * r0_phys).max(24.0),
        11,
        2.0,
        0.84,
        FractalShape::Turbulence,
    )
    .map_err(String::from)?;

    let sigma0 = match style.plan {
        MountainPlan::Massif => 0.27,
        MountainPlan::Folds => 0.32,
        _ => 0.22,
    };
    let u_end = if style.plan == MountainPlan::Massif {
        0.44
    } else {
        0.54
    };
    let v_div = -0.10 * style.asym * style.tilt_sign;
    let ridged_w = lerp(0.75, 0.15, style.smooth);
    let spine_idx = f.ridge_index();
    let auto_fold_graph = if style.plan == MountainPlan::Folds && f.ridges.edges.len() <= 2 {
        Some(build_draped_orogen_graph(
            f.id,
            seed,
            OrogenDims {
                center: f.center,
                bearing: f.bearing,
                half_len: hl,
                half_wid: hw,
                height_m: f.height,
            },
            &[],
            style,
            |_| Ok(true),
        )?)
    } else {
        None
    };
    let active_ridges = auto_fold_graph.as_ref().map_or(&f.ridges, |(g, _)| g);
    let active_stations = auto_fold_graph.as_ref().map_or(stations, |(_, st)| st);
    let active_spine_idx = if auto_fold_graph.is_some() {
        active_ridges.index()
    } else {
        spine_idx
    };
    let has_edges = !active_ridges.edges.is_empty();
    let env_reach = (1.65 * r0_phys).min(0.92 * hw).max(0.32 * hw);

    let mut m_env = vec![0.0_f64; n];
    let mut active_m = vec![false; n];
    let mut rid_raw = vec![0.0_f64; n];
    let mut soft_raw = vec![0.0_f64; n];
    let mut nx_grid = vec![-f.bearing.sin() * style.tilt_sign; n];
    let mut ny_grid = vec![f.bearing.cos() * style.tilt_sign; n];

    for r in 0..rows {
        let py = bounds.1 + r as f64 * step_m;
        for c in 0..cols {
            let px = bounds.0 + c as f64 * step_m;
            let p = [px, py];
            let idx = r * cols + c;
            let m = if has_edges {
                let near_d = active_spine_idx.nearest(p).map_or(hw * 3.0, |(_, d)| d);
                (1.0 - smoothstep(0.08 * r0_phys, env_reach, near_d)).powf(1.05)
            } else {
                let (u, da0, nvec) = axis.to_uv(p, phase);
                nx_grid[idx] = nvec[0] * style.tilt_sign;
                ny_grid[idx] = nvec[1] * style.tilt_sign;
                let dap = da0 - v_div;
                let sig = sigma0 * (1.0 + style.asym * ((dap * style.tilt_sign) / 0.035).tanh());
                (-(dap / sig.max(0.04)).powi(2)).exp()
                    * smoothstep(-u_end, -u_end + 0.22, u)
                    * (1.0 - smoothstep(u_end - 0.22, u_end, u))
            };
            if m <= 1e-4 {
                continue;
            }
            m_env[idx] = m;
            active_m[idx] = true;
            let wx = world.sample(p, |q| warp_f.sample(q, step_m)) * wl_base * 0.22;
            let wy = world.sample([p[0] + 1913.0, p[1] - 877.0], |q| warp_f.sample(q, step_m))
                * wl_base
                * 0.22;
            let pw = [p[0] + wx, p[1] + wy];
            rid_raw[idx] = world.sample(pw, |q| rid_f.sample(q, step_m));
            soft_raw[idx] = world.sample(pw, |q| soft_f.sample(q, step_m));
        }
    }

    let mut q_scratch = Vec::new();
    let mut rid_n = vec![0.0_f64; n];
    let mut soft_n = vec![0.0_f64; n];
    norm01_active(&rid_raw, &active_m, 1.0, 99.0, &mut q_scratch, &mut rid_n);
    norm01_active(&soft_raw, &active_m, 1.0, 99.0, &mut q_scratch, &mut soft_n);

    let mut b_raw = vec![0.0_f64; n];
    for idx in 0..n {
        if active_m[idx] {
            b_raw[idx] = m_env[idx].powf(0.95)
                * (0.22 + 0.78 * (ridged_w * rid_n[idx] + (1.0 - ridged_w) * soft_n[idx]));
        }
    }
    let mut b_grid = vec![0.0_f64; n];
    norm01_active(&b_raw, &active_m, 0.0, 99.6, &mut q_scratch, &mut b_grid);

    // 2. Inherit persisted vector skeleton + subdivide & drape onto fine B + sprout scale-native child spurs!
    let reach_pad = (1.35 * r0_phys).max(step_m * 6.0);
    let mut world_segs: Vec<(Point, Point, f64, f64)> = Vec::new();
    for e in &active_ridges.edges {
        let (Some(&a), Some(&b)) = (
            active_ridges.nodes.get(&e.from),
            active_ridges.nodes.get(&e.to),
        ) else {
            continue;
        };
        if a[0].max(b[0]) < bounds.0 - reach_pad
            || a[0].min(b[0]) > bounds.2 + reach_pad
            || a[1].max(b[1]) < bounds.1 - reach_pad
            || a[1].min(b[1]) > bounds.3 + reach_pad
        {
            continue;
        }
        let [wa, wb] = active_stations.get(&e.id).copied().unwrap_or([0.82, 0.76]);
        world_segs.push((a, b, wa, wb));
    }

    let to_px =
        |pt: Point| -> [f64; 2] { [(pt[0] - bounds.0) / step_m, (pt[1] - bounds.1) / step_m] };
    let b_at_world = |pt: Point| -> f64 {
        let px = (pt[0] - bounds.0) / step_m;
        let py = (pt[1] - bounds.1) / step_m;
        if px < 1.0 || px > (cols - 2) as f64 || py < 1.0 || py > (rows - 2) as f64 {
            0.0
        } else {
            sample_bilinear(&b_grid, rows, cols, px, py)
        }
    };
    let detail_ratio = (r0_phys / (step_m * 7.0)).max(1.0);
    let max_seg_m = (step_m * 6.0).max(0.08 * r0_phys).max(20.0);
    let probe_m = max_seg_m * 0.9;

    let mut refined_segs: Vec<(Point, Point, f64, f64)> = Vec::with_capacity(world_segs.len() * 3);
    let mut rng = draw.stream(0x77A1_C0DE);

    for &(a, b, wa, wb) in &world_segs {
        let in_halo = a[0].max(b[0]) >= bounds.0 - max_seg_m * 3.0
            && a[0].min(b[0]) <= bounds.2 + max_seg_m * 3.0
            && a[1].max(b[1]) >= bounds.1 - max_seg_m * 3.0
            && a[1].min(b[1]) <= bounds.3 + max_seg_m * 3.0;
        let dist_m = (b[0] - a[0]).hypot(b[1] - a[1]);
        if !in_halo || dist_m <= max_seg_m * 1.25 {
            refined_segs.push((a, b, wa, wb));
            continue;
        }
        let mut chain = vec![(a, wa), (b, wb)];
        let rounds = ((dist_m / max_seg_m).log2().ceil() as usize).clamp(1, 3);
        for rd in 0..rounds {
            let mut nxt = Vec::with_capacity(chain.len() * 2);
            nxt.push(chain[0]);
            let jitter = 0.13 * 0.54_f64.powi(rd as i32);
            for k in 0..(chain.len() - 1) {
                let (p0, w0) = chain[k];
                let (p1, w1) = chain[k + 1];
                let mut mid = [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1])];
                let (dx, dy) = (p1[0] - p0[0], p1[1] - p0[1]);
                let sl = dx.hypot(dy);
                if sl > 1.0 {
                    let (nx, ny) = (-dy / sl, dx / sl);
                    let grad_n = b_at_world([mid[0] + probe_m * nx, mid[1] + probe_m * ny])
                        - b_at_world([mid[0] - probe_m * nx, mid[1] - probe_m * ny]);
                    let off = (sl * (0.36 * grad_n + (rng.uniform() - 0.5) * 2.0 * jitter))
                        .clamp(-0.26 * sl, 0.26 * sl);
                    mid[0] += off * nx;
                    mid[1] += off * ny;
                }
                let mw = 0.5 * (w0 + w1) * (0.94 + 0.10 * rng.uniform());
                nxt.push((mid, mw));
                nxt.push((p1, w1));
            }
            chain = nxt;
        }
        for k in 0..(chain.len() - 1) {
            refined_segs.push((chain[k].0, chain[k + 1].0, chain[k].1, chain[k + 1].1));
        }
    }

    // Generatively sprout scale-native 1st-order lateral spurs and 2nd-order cirque ribs whenever
    // the map pixel spacing resolves finer detail than the persisted macro ridge skeleton!
    let mut peaks_world: Vec<[f64; 3]> = Vec::new();
    let mut child_segs: Vec<(Point, Point, f64, f64)> = Vec::new();
    let mut child_peaks: Vec<[f64; 3]> = Vec::new();
    let summit_f = lerp(0.24, 0.05, style.smooth);
    let branch_spacing_m = (0.58 * r0_phys / detail_ratio.powf(0.65)).max(step_m * 6.0);

    if detail_ratio > 1.15 && style.plan != MountainPlan::SpreadingRidge {
        let base_count = refined_segs.len();
        let mut carry_m = 0.0_f64;
        let spur_len_base_m = (0.92 * r0_phys / detail_ratio.powf(0.52)).max(step_m * 10.0);
        let step_spur_m = (step_m * 2.2).max(10.0);
        let inside_halo = |pt: Point| -> bool {
            let m = 2.5 * step_m;
            pt[0] > bounds.0 + m
                && pt[0] < bounds.2 - m
                && pt[1] > bounds.1 + m
                && pt[1] < bounds.3 - m
        };
        let mut side = 1.0_f64;

        for idx_s in 0..base_count {
            let (p0, p1, w0, w1) = refined_segs[idx_s];
            let wm = 0.5 * (w0 + w1);
            if wm < 0.16 {
                continue;
            }
            let sl = (p1[0] - p0[0]).hypot(p1[1] - p0[1]);
            carry_m += sl;
            if carry_m < branch_spacing_m * (0.70 + 0.65 * rng.uniform()) {
                continue;
            }
            carry_m = 0.0;
            let mut sp = [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1])];
            if !inside_halo(sp) {
                continue;
            }
            let tang = (p1[1] - p0[1]).atan2(p1[0] - p0[0]);
            if rng.uniform() < 0.82 {
                side = -side;
            }
            let mut sang = tang + side * (50.0 + 26.0 * rng.uniform()).to_radians();
            let gp = to_px(sp);
            let idx_here = (gp[1].round().clamp(0.0, (rows - 1) as f64) as usize) * cols
                + (gp[0].round().clamp(0.0, (cols - 1) as f64) as usize);
            let gentle = sang.cos() * nx_grid[idx_here] + sang.sin() * ny_grid[idx_here] > 0.0;
            let mut s_len = spur_len_base_m * (0.72 + 0.58 * rng.uniform()) * (0.45 + 0.55 * wm);
            s_len *= if gentle {
                1.0 + 0.45 * style.asym
            } else {
                1.0 - 0.35 * style.asym
            };

            if style.smooth < 0.84 && rng.uniform() < 0.52 {
                child_peaks.push([
                    sp[0],
                    sp[1],
                    wm * (0.95 + summit_f * rng.uniform().powf(1.3)),
                ]);
            }

            let h0 = sang;
            let n_steps = ((s_len / step_spur_m).round() as usize).clamp(3, 28);
            let mut w_prev = (wm * 0.86).clamp(0.20, 1.0);
            let mut forked = false;
            for st_i in 0..n_steps {
                let perp = sang + 0.5 * PI;
                let pr = 2.4 * step_m;
                let dr = b_at_world([sp[0] + pr * perp.cos(), sp[1] + pr * perp.sin()])
                    - b_at_world([sp[0] - pr * perp.cos(), sp[1] - pr * perp.sin()]);
                sang += 1.05 * dr + 0.12 * (h0 - sang) + (rng.uniform() - 0.5) * 0.13;
                let sq = [
                    sp[0] + step_spur_m * sang.cos(),
                    sp[1] + step_spur_m * sang.sin(),
                ];
                if !inside_halo(sq) {
                    break;
                }
                let frac = (st_i + 1) as f64 / n_steps as f64;
                let w_cur = (wm * 0.86) * (1.0 - 0.72 * frac);
                child_segs.push((sp, sq, w_prev, w_cur));

                // 2nd-order sub-spur / cirque divide
                if !forked && frac > 0.30 && frac < 0.66 && n_steps >= 6 && rng.uniform() < 0.72 {
                    forked = true;
                    if style.smooth < 0.82 && rng.uniform() < 0.55 {
                        child_peaks.push([sq[0], sq[1], w_cur * (0.92 + summit_f * rng.uniform())]);
                    }
                    let sub_side = if rng.uniform() < 0.7 { -side } else { side };
                    let mut sub_ang = sang + sub_side * (46.0 + 26.0 * rng.uniform()).to_radians();
                    let sub_steps = (n_steps * 48 / 100).max(2);
                    let mut sx_pt = sq;
                    let mut sw_prev = w_cur * 0.78;
                    for sk in 0..sub_steps {
                        let sperp = sub_ang + 0.5 * PI;
                        let sdr =
                            b_at_world([sx_pt[0] + pr * sperp.cos(), sx_pt[1] + pr * sperp.sin()])
                                - b_at_world([
                                    sx_pt[0] - pr * sperp.cos(),
                                    sx_pt[1] - pr * sperp.sin(),
                                ]);
                        sub_ang += 0.80 * sdr + (rng.uniform() - 0.5) * 0.14;
                        let sq_sub = [
                            sx_pt[0] + step_spur_m * sub_ang.cos(),
                            sx_pt[1] + step_spur_m * sub_ang.sin(),
                        ];
                        if !inside_halo(sq_sub) {
                            break;
                        }
                        let sw_cur =
                            (w_cur * 0.78) * (1.0 - 0.76 * ((sk + 1) as f64 / sub_steps as f64));
                        child_segs.push((sx_pt, sq_sub, sw_prev, sw_cur));
                        sx_pt = sq_sub;
                        sw_prev = sw_cur;
                    }
                }
                sp = sq;
                w_prev = w_cur;
            }
        }
    }

    // 2b. Poisson-disk discrete summit pyramids along high-weight macro crest vertices inside the patch!
    if style.plan != MountainPlan::SpreadingRidge {
        let peak_lam0_m = ((if style.plan == MountainPlan::Folds {
            1.35
        } else {
            0.88
        }) * r0_phys)
            .max(step_m * 6.0);
        let mut p_cands: Vec<(Point, f64, f64)> = Vec::new();
        for &(a, b, wa, wb) in &refined_segs {
            for (pt, w) in [(a, wa), (b, wb)] {
                if w > 0.26
                    && pt[0] >= bounds.0 - peak_lam0_m
                    && pt[0] <= bounds.2 + peak_lam0_m
                    && pt[1] >= bounds.1 - peak_lam0_m
                    && pt[1] <= bounds.3 + peak_lam0_m
                {
                    let bw = b_at_world(pt);
                    p_cands.push((pt, w, w * (0.65 + 0.35 * bw + 0.18 * rng.uniform())));
                }
            }
        }
        // hpc-exempt: small (~400-1800 vertex) summit candidate ordering per active mountain patch.
        p_cands.sort_by(|a, b| b.2.total_cmp(&a.2));
        for (pt, w, _) in p_cands {
            if peaks_world.len() >= 320 {
                break;
            }
            let lam = peak_lam0_m * (0.55 + 0.45 * w);
            if peaks_world
                .iter()
                .any(|pk| (pk[0] - pt[0]).hypot(pk[1] - pt[1]) < 0.52 * lam)
            {
                continue;
            }
            peaks_world.push([pt[0], pt[1], w * (1.0 + summit_f * rng.uniform().powf(1.3))]);
        }
    }

    // 3. Exact continuous world-coordinate cross-ridge profile S + summit pyramids + hardness Rh!
    let r0_world = r0_phys.max(step_m * 3.2);
    let rp0_world = r0_world * 0.90;
    let lam_world = (r0_world * 0.28).max(step_m * 1.6);
    let asym_r = 0.80 * style.asym;
    let mut s_grid = vec![0.0_f64; n];
    let mut rh_grid = vec![0.0_f64; n];

    vector_ridge_hardness(
        (bounds.0, bounds.1, bounds.2, bounds.3),
        rows,
        cols,
        &refined_segs,
        &peaks_world,
        &nx_grid,
        &ny_grid,
        (r0_world, rp0_world, lam_world),
        (style.smooth, asym_r),
        &mut s_grid,
        &mut rh_grid,
    );

    if !child_segs.is_empty() {
        let r0_child = (0.70 * branch_spacing_m).max(step_m * 3.2);
        let rp0_child = r0_child * 0.88;
        let lam_child = (r0_child * 0.30).max(step_m * 1.5);
        let mut s_child = vec![0.0_f64; n];
        let mut rh_child = vec![0.0_f64; n];
        vector_ridge_hardness(
            (bounds.0, bounds.1, bounds.2, bounds.3),
            rows,
            cols,
            &child_segs,
            &child_peaks,
            &nx_grid,
            &ny_grid,
            (r0_child, rp0_child, lam_child),
            (style.smooth, asym_r * 0.65),
            &mut s_child,
            &mut rh_child,
        );
        for idx in 0..n {
            let env_s = smoothstep(0.01, 0.14, s_grid[idx].max(b_grid[idx]));
            s_grid[idx] = s_grid[idx] * (0.76 + 0.36 * s_child[idx]) + 0.16 * s_child[idx] * env_s;
            rh_grid[idx] = rh_grid[idx].max(0.92 * rh_child[idx]);
        }
    }

    // 4. Rock hardness R + normalized differential weathering W + MFD stream-power channel incision!
    let mut s_blur = vec![0.0_f64; n];
    let mut blur_tmp = Vec::new();
    gaussian_blur_2d(&s_grid, &mut s_blur, &mut blur_tmp, rows, cols, 0.85);

    let weather_k = lerp(0.60, 0.35, style.smooth) * (0.78 + 0.32 * roughness.clamp(0.2, 1.2));
    let weath_warp_m = 0.32 * r0_phys;
    let mut uplift_grid = vec![0.0_f64; n];
    let mut active_up = vec![false; n];
    let mut r_hard = vec![0.0_f64; n];
    let mut bill_raw = vec![0.0_f64; n];
    let mut lith_raw = vec![0.0_f64; n];

    for r in 0..rows {
        let py = bounds.1 + r as f64 * step_m;
        for c in 0..cols {
            let px = bounds.0 + c as f64 * step_m;
            let idx = r * cols + c;
            let up = if style.plan == MountainPlan::Folds {
                (0.22 + 0.88 * b_grid[idx]) * s_blur[idx] + 0.06 * b_grid[idx]
            } else {
                0.36 * b_grid[idx] + 0.92 * s_blur[idx]
            };
            if up <= 1e-4 {
                continue;
            }
            uplift_grid[idx] = up;
            active_up[idx] = true;
            let p = [px, py];
            lith_raw[idx] = world.sample(p, |q| lith_f.sample(q, step_m));
            if style.plan != MountainPlan::SpreadingRidge {
                let wx = world.sample(p, |q| warp_f.sample(q, step_m)) * weath_warp_m;
                let wy = world.sample([p[0] + 977.0, p[1] + 1511.0], |q| warp_f.sample(q, step_m))
                    * weath_warp_m;
                bill_raw[idx] = world.sample([p[0] + wx, p[1] + wy], |q| weath_f.sample(q, step_m));
            }
        }
    }

    let mut bill_norm = vec![0.0_f64; n];
    let mut lith_norm = vec![0.0_f64; n];
    norm01_active(
        &bill_raw,
        &active_up,
        1.0,
        99.0,
        &mut q_scratch,
        &mut bill_norm,
    );
    norm01_active(
        &lith_raw,
        &active_up,
        2.0,
        98.0,
        &mut q_scratch,
        &mut lith_norm,
    );

    let mut h_work = vec![0.0_f64; n];
    for idx in 0..n {
        if !active_up[idx] {
            continue;
        }
        let hard = (rh_grid[idx] + 0.22 * (2.0 * lith_norm[idx] - 1.0)).clamp(0.0, 1.0);
        r_hard[idx] = hard;
        let up = uplift_grid[idx];
        if style.plan == MountainPlan::SpreadingRidge {
            let graben = 0.42 * smoothstep(0.68, 0.96, rh_grid[idx]);
            h_work[idx] = (up - graben).max(0.0);
        } else {
            let w_val = (1.0 - bill_norm[idx]).clamp(0.0, 1.0);
            h_work[idx] = up * (1.0 - weather_k * w_val * (1.0 - hard));
        }
    }

    if style.plan != MountainPlan::SpreadingRidge {
        let kappa = 0.052 * lerp(1.0, 0.58, style.smooth) / detail_ratio.powf(0.18);
        let diff_scale = if style.plan == MountainPlan::Folds {
            0.22
        } else {
            1.0
        };
        let diff = diff_scale * lerp(0.0, 0.46, style.smooth) / detail_ratio.powf(0.16);
        evolve_stream_power(&mut h_work, &r_hard, rows, cols, kappa, diff, 8, scratch);
    }

    let mut h_final = vec![0.0_f64; n];
    gaussian_blur_2d(&h_work, &mut h_final, &mut blur_tmp, rows, cols, 0.35);

    // Calibrate peak prominence so weathering/incision doesn't flatten summits below target relief,
    // while worn ranges (style.smooth -> 1) genuinely stand lower than young peaked ranges.
    let mut peak_norm = 0.0_f64;
    for &v in &h_final {
        if v > peak_norm {
            peak_norm = v;
        }
    }
    let age_relief = lerp(1.0, 0.68, style.smooth);
    let gain_h = if peak_norm > 0.22 {
        (0.96 * age_relief / peak_norm).clamp(0.75, 1.55)
    } else {
        age_relief
    };
    let scale_h = f.height * gain_h;
    for r in 0..rows {
        let ey = (r.min(rows - 1 - r) as f64 / 4.0).clamp(0.0, 1.0);
        for c in 0..cols {
            let ex = (c.min(cols - 1 - c) as f64 / 4.0).clamp(0.0, 1.0);
            let edge = if bounds.0 > support.0 + step_m && c < 4
                || bounds.2 < support.2 - step_m && c > cols - 5
                || bounds.1 > support.1 + step_m && r < 4
                || bounds.3 < support.3 - step_m && r > rows - 5
            {
                1.0
            } else {
                smoothstep(0.0, 1.0, ex.min(ey))
            };
            h_final[r * cols + c] = h_final[r * cols + c].max(0.0) * scale_h * edge;
        }
    }

    let coarse = build_coarse_band(&h_final, rows, cols, step_m, parent_resolved_m, scratch);
    Ok(Some(PhysicalPatch::new(
        bounds,
        cols,
        rows,
        h_final.into_iter().map(|v| v as f32).collect(),
        None,
        coarse,
    )))
}

/// Stratigraphic architecture of a plateau, escarpment, cuesta, hogback, or mesa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlateauBedding {
    Massive,
    Stepped,
    Friable,
}

/// Synthesize a 3D physical relief + occupancy-weight patch for `Escarpments` (`Plateau`,
/// `LavaPlateau`, `Escarpment`, `Cuesta`, `Mesa`, `Inselberg`, `Outcrop`, `Ledge`, `Basin`).
#[expect(
    clippy::too_many_arguments,
    reason = "Platform patch synthesis reads Form, shoulder/tilt/steps/rim parameters, world frame, map window, seed, roughness, sampling resolution, parent floor, and reusable HPC scratch"
)]
pub(crate) fn synthesize_platform_patch(
    f: &Form,
    (shoulder, tilt, steps, rim_form): (f64, f64, f64, Option<RimForm>),
    zone: Option<&FootprintZone>,
    world: WorldFrame,
    active_frame: Bounds,
    seed: u64,
    roughness: f64,
    finest_m: f64,
    parent_resolved_m: Option<f64>,
    scratch: &mut GridScratch,
) -> Result<Option<PhysicalPatch>, String> {
    if f.kind == Shape::Basin {
        return Ok(None);
    }
    let hw = f.width.max(shoulder * 1.5).max(16.0);
    let hl = f.length.max(hw);
    let support = f.support();
    let Some((bounds, cols, rows, step_m)) =
        patch_grid_for(support, active_frame, world, finest_m, parent_resolved_m)
    else {
        return Ok(None);
    };
    let n = rows * cols;
    let draw = Chance::for_seed(seed, "synth.platform").about(&f.id.to_bytes());

    // Map 3 continuous style axes (dip x retreat x bedding) from Form & province stratigraphy!
    let dip: f64 = match f.kind {
        Shape::Plateau | Shape::LavaPlateau => (0.08 * tilt.abs()).clamp(0.0, 0.12),
        Shape::Escarpment | Shape::Cuesta => {
            (0.30 + 0.38 * tilt.abs().max(f.asymmetry * 0.7)).clamp(0.28, 0.75)
        }
        Shape::Mesa | Shape::Inselberg => (0.14 * tilt.abs()).clamp(0.0, 0.22),
        _ => (0.25 * tilt.abs() + 0.20 * f.asymmetry).clamp(0.0, 0.65),
    };
    let retreat: f64 = match f.kind {
        Shape::LavaPlateau => 0.08,
        Shape::Plateau => match rim_form {
            Some(RimForm::LobateFlowFront) => 0.10,
            Some(RimForm::MesaAndButte) => 0.62,
            _ => 0.42,
        },
        Shape::Escarpment | Shape::Cuesta => match rim_form {
            Some(RimForm::MesaAndButte) => 0.68,
            _ => 0.35,
        },
        Shape::Mesa | Shape::Inselberg => 0.82,
        _ => 0.88,
    };
    let bedding = if matches!(f.kind, Shape::LavaPlateau | Shape::Inselberg) || steps <= 1.25 {
        PlateauBedding::Massive
    } else if steps >= 4.2 || matches!(rim_form, Some(RimForm::SagRim)) {
        PlateauBedding::Friable
    } else {
        PlateauBedding::Stepped
    };

    let r_joint =
        (2.6 * f.height.max(180.0)).clamp((0.055 * hw).max(380.0), (0.30 * hw).max(550.0));
    let wl = (2.4 * r_joint).max(30.0);
    let warp_f = Fractal::new(draw.nth(1), wl * 1.1, 7, 2.0, 0.88, FractalShape::Fbm)
        .map_err(String::from)?;
    let j1_f = Fractal::new(
        draw.nth(2),
        (0.85 * r_joint).max(18.0),
        8,
        2.0,
        0.82,
        FractalShape::SignalRidges {
            offset: 1.0,
            gain: 1.5,
        },
    )
    .map_err(String::from)?;
    let swell_f = Fractal::new(draw.nth(3), wl * 1.6, 6, 2.0, 0.92, FractalShape::Fbm)
        .map_err(String::from)?;
    let weath_f = Fractal::new(
        draw.nth(4),
        (0.95 * r_joint).max(16.0),
        9,
        2.0,
        0.85,
        FractalShape::Turbulence,
    )
    .map_err(String::from)?;
    let cells = Cellular::new(draw.nth(5), (1.05 * r_joint).max(20.0)).map_err(String::from)?;

    let (sin_b, cos_b) = f.bearing.sin_cos();
    let tilt_sign = if tilt >= 0.0 { 1.0 } else { -1.0 };
    let base_hog = if bedding == PlateauBedding::Friable {
        1.25
    } else {
        0.95
    };
    let n_hog = (base_hog * (1.6 * hw / r_joint)).clamp(3.2, 12.0);
    let phys_ramp_m = (1.45 * f.height.max(150.0))
        .min(shoulder.min(0.16 * hw))
        .max(step_m * 2.3);

    let mut plateau_mask = vec![0.0_f64; n];
    let mut active_pm = vec![false; n];
    let mut z_cap = vec![0.0_f64; n];
    let mut j1_raw = vec![0.0_f64; n];
    let mut weath_raw = vec![0.0_f64; n];
    let mut worley_b = vec![0.0_f64; n];
    let mut daw_grid = vec![0.0_f64; n];

    for r in 0..rows {
        let py = bounds.1 + r as f64 * step_m;
        for c in 0..cols {
            let px = bounds.0 + c as f64 * step_m;
            let p = [px, py];
            let dx = px - f.center[0];
            let dy = py - f.center[1];
            let u = (dx * cos_b + dy * sin_b) / (2.1 * hl);
            let v = (-dx * sin_b + dy * cos_b) * tilt_sign / (2.1 * hw);
            let scarp_w = 0.06 * (2.0 * PI * 0.85 * u + 0.6).sin();
            let da0 = v - scarp_w;

            let wx = world.sample(p, |q| warp_f.sample(q, step_m)) * 2.2;
            let wy =
                world.sample([p[0] + 1310.0, p[1] - 790.0], |q| warp_f.sample(q, step_m)) * 2.2;
            let daw = da0 + 0.08 * wx + 0.04 * wy;
            let uw = u + 0.08 * wy - 0.03 * wx;
            let swell = world.sample(p, |q| swell_f.sample(q, step_m)) * 2.0;

            let (pm, zc) = if dip < 0.16 {
                if let Some(z) = zone {
                    let inw = z.inward(p);
                    let mask = smoothstep(0.0, phys_ramp_m, inw + 0.16 * phys_ramp_m * wx);
                    (mask, (0.90 + 0.06 * swell).clamp(0.2, 1.0))
                } else {
                    let rad = (uw / 0.38).hypot(daw / 0.34) - 0.16 * wx;
                    (
                        (1.0 - smoothstep(0.78, 0.92, rad)),
                        (0.90 + 0.06 * swell).clamp(0.2, 1.0),
                    )
                }
            } else if dip < 0.56 {
                // Asymmetric Cuesta: sharp front scarp + continuous back dip-slope grading to 0 (no back cliff!)
                let scarp_w_norm = (phys_ramp_m / (2.1 * hw)).clamp(0.015, 0.07);
                let along_env = 1.0 - smoothstep(0.32, 0.47, uw.abs() - 0.08 * wx);
                let scarp_front = smoothstep(-0.14 - scarp_w_norm, -0.14, daw + 0.04 * wy);
                let dip_back = (1.0 - (daw + 0.14) / 0.54).clamp(0.0, 1.0).powf(1.15);
                (
                    along_env * scarp_front * dip_back,
                    ((0.94 + 0.06 * swell) * dip_back).clamp(0.0, 1.0),
                )
            } else {
                // Tilted Hogback / Flatiron strike ridges scaled to physical extent
                let along_env = 1.0 - smoothstep(0.30, 0.46, uw.abs() - 0.08 * wx);
                let s_c = (daw + 0.24) * n_hog / 0.54;
                let in_belt = smoothstep(-0.12, 0.10, s_c)
                    * (1.0 - smoothstep(n_hog - 0.15, n_hog + 0.25, s_c));
                let fr = s_c - s_c.floor();
                let saw = smoothstep(0.0, 0.16, fr) * (1.0 - 0.88 * smoothstep(0.16, 0.98, fr));
                let st_env = 0.65 + 0.35 * (PI * (s_c / n_hog).clamp(0.0, 1.0)).sin();
                (
                    along_env * in_belt * saw * st_env,
                    ((0.90 + 0.08 * swell) * st_env).clamp(0.0, 1.0),
                )
            };

            let idx = r * cols + c;
            plateau_mask[idx] = pm;
            z_cap[idx] = zc;
            daw_grid[idx] = daw;
            if pm > 0.005 {
                active_pm[idx] = true;
                j1_raw[idx] = world.sample([p[0] + wx * wl * 0.12, p[1] + wy * wl * 0.12], |q| {
                    j1_f.sample(q, step_m)
                });
                weath_raw[idx] = world.sample(p, |q| weath_f.sample(q, step_m));
                let wb = world.sample([p[0] + wx * wl * 0.15, p[1] + wy * wl * 0.15], |q| {
                    let cs = cells.sample(q);
                    1.0 - ((cs.second - cs.nearest) / (0.24 * r_joint).max(4.0)).clamp(0.0, 1.0)
                });
                worley_b[idx] = wb;
            }
        }
    }

    let mut q_scratch = Vec::new();
    let mut j1_norm = vec![0.0_f64; n];
    let mut weath_norm = vec![0.0_f64; n];
    norm01_active(&j1_raw, &active_pm, 1.0, 99.0, &mut q_scratch, &mut j1_norm);
    norm01_active(
        &weath_raw,
        &active_pm,
        1.0,
        99.0,
        &mut q_scratch,
        &mut weath_norm,
    );
    let mut joints = vec![0.0_f64; n];
    for idx in 0..n {
        if active_pm[idx] {
            joints[idx] = (0.62 * j1_norm[idx] + 0.38 * worley_b[idx]).clamp(0.0, 1.0);
        }
    }

    // Perimeter-wide headward canyon sapping + joint-corridor angular mesa/butte isolation at physical canyon spacing!
    let mut up_x = vec![0.0_f64; n];
    let mut up_y = vec![0.0_f64; n];
    let mut rim_candidates: Vec<(usize, usize)> = Vec::new();
    for r in 1..(rows - 1) {
        for c in 1..(cols - 1) {
            let idx = r * cols + c;
            let gx = 0.5 * (plateau_mask[idx + 1] - plateau_mask[idx - 1]);
            let gy = 0.5 * (plateau_mask[idx + cols] - plateau_mask[idx - cols]);
            let gm = gx.hypot(gy);
            if gm > 1e-6 {
                up_x[idx] = gx / gm;
                up_y[idx] = gy / gm;
            }
            if gm > 0.025 && plateau_mask[idx] > 0.14 && plateau_mask[idx] < 0.72 {
                rim_candidates.push((c, r));
            }
        }
    }

    let mut rng = draw.stream(0xCA47_0455);
    let mut canyon_segs: Vec<([f64; 2], [f64; 2], f64, f64)> = Vec::new();
    if !rim_candidates.is_empty() {
        let rim_len_m = (rim_candidates.len() as f64 * step_m * 0.55).max(r_joint);
        let canyon_spacing_m = (1.25 * r_joint * lerp(1.35, 0.72, retreat)).max(step_m * 7.0);
        let target_seeds = ((rim_len_m / canyon_spacing_m).round() as usize).clamp(8, 88);
        let min_sep = (0.72 * canyon_spacing_m / step_m).max(4.5);
        let max_reach_m = (r_joint * lerp(1.6, 4.4, retreat)).min(0.75 * hw);
        let base_c_len_px = (max_reach_m / step_m).clamp(8.0, cols.min(rows) as f64 * 0.48);
        let mut chosen: Vec<[f64; 2]> = Vec::new();
        let cand_len = rim_candidates.len();
        for _ in 0..(cand_len.min(target_seeds * 14)) {
            if chosen.len() >= target_seeds {
                break;
            }
            let pick = ((rng.uniform() * cand_len as f64) as usize).min(cand_len - 1);
            let (cx, cy) = rim_candidates[pick];
            let pt = [cx as f64, cy as f64];
            if chosen
                .iter()
                .any(|o| (o[0] - pt[0]).hypot(o[1] - pt[1]) < min_sep)
            {
                continue;
            }
            chosen.push(pt);
            let idx = cy * cols + cx;
            let in_ang = up_y[idx].atan2(up_x[idx]) + (rng.uniform() - 0.5) * 0.35;
            let c_len = base_c_len_px * (0.75 + 0.50 * rng.uniform());
            let mut queue = vec![(pt, in_ang, c_len, 0usize, 1.0_f64)];
            let max_g = if retreat < 0.3 { 2 } else { 3 };
            let mut qi = 0;
            while qi < queue.len() {
                let (mut cp, mut cang, clen, gen, w0) = queue[qi];
                qi += 1;
                let h0 = cang;
                let steps_c = ((clen / 1.8).round() as usize).max(2);
                let mut w_prev = w0;
                let mut next_b = 7.0 + 6.0 * rng.uniform();
                let mut dist_acc = 0.0;
                let mut side = if rng.uniform() < 0.5 { -1.0 } else { 1.0 };
                for si in 0..steps_c {
                    let perp = cang + 0.5 * PI;
                    let jp = sample_bilinear(
                        &joints,
                        rows,
                        cols,
                        cp[0] + 3.0 * perp.cos(),
                        cp[1] + 3.0 * perp.sin(),
                    ) - sample_bilinear(
                        &joints,
                        rows,
                        cols,
                        cp[0] - 3.0 * perp.cos(),
                        cp[1] - 3.0 * perp.sin(),
                    );
                    cang += 0.90 * jp + 0.08 * (h0 - cang) + (rng.uniform() - 0.5) * 0.12;
                    let cq = [cp[0] + 1.8 * cang.cos(), cp[1] + 1.8 * cang.sin()];
                    if cq[0] < 3.0
                        || cq[0] > (cols - 4) as f64
                        || cq[1] < 3.0
                        || cq[1] > (rows - 4) as f64
                    {
                        break;
                    }
                    if si > 5 && sample_bilinear(&plateau_mask, rows, cols, cq[0], cq[1]) < 0.04 {
                        break;
                    }
                    let frac = (si + 1) as f64 / steps_c as f64;
                    let w_cur = w0 * (1.0 - 0.65 * frac.powf(1.45));
                    canyon_segs.push((cp, cq, w_prev, w_cur));
                    dist_acc += 1.8;
                    if gen < max_g && dist_acc >= next_b && frac < 0.85 {
                        let bang = cang + side * (54.0 + 30.0 * rng.uniform()).to_radians();
                        queue.push((
                            cq,
                            bang,
                            clen * (0.38 + 0.20 * rng.uniform()),
                            gen + 1,
                            w_cur * 0.76,
                        ));
                        side = -side;
                        next_b = dist_acc + 8.0 + 7.0 * rng.uniform();
                    }
                    cp = cq;
                    w_prev = w_cur;
                }
            }
        }
    }

    let mut canyon_sk = vec![0.0_f64; n];
    rasterize_segments(&canyon_segs, &mut canyon_sk, rows, cols);
    let canyon_w_m = (0.55 * r_joint * lerp(0.65, 1.25, retreat)).max(step_m * 2.8);
    let canyon_w_px = (canyon_w_m / step_m).clamp(2.8, 28.0);
    let mut canyon_cut = vec![0.0_f64; n];
    profile_max_edt(
        &canyon_sk,
        &up_x,
        &up_y,
        rows,
        cols,
        8,
        scratch,
        &mut canyon_cut,
        |d, w, _| {
            let rad = canyon_w_px * (0.28 + 0.72 * w);
            if d >= rad {
                0.0
            } else {
                w * (1.0 - smoothstep(0.18, 1.0, d / rad))
            }
        },
    );

    // Inward distance from original plateau rim for joint-corridor mesa/butte isolation
    let outside_mask: Vec<bool> = plateau_mask.iter().map(|&v| v <= 0.22).collect();
    let has_out = exact_edt_2d(&outside_mask, rows, cols, scratch);
    let max_inward = if has_out {
        scratch
            .edt_dist
            .iter()
            .copied()
            .fold(4.0_f64, f64::max)
            .max(4.0)
    } else {
        8.0
    };
    let retreat_reach = max_inward * lerp(0.14, 0.88, retreat);

    let (cap_armor, shale_hard, n_beds, bench_sharp) = match bedding {
        PlateauBedding::Massive => (0.96, 0.16, 1.0, 0.0),
        PlateauBedding::Stepped => (0.90, 0.22, steps.clamp(2.5, 6.5), 0.76),
        PlateauBedding::Friable => (0.32, 0.13, 9.0, 0.20),
    };
    let weather_k = match bedding {
        PlateauBedding::Friable => 0.60,
        _ => 0.42,
    } * (0.75 + 0.35 * roughness.clamp(0.2, 1.2));

    let mut h_work = vec![0.0_f64; n];
    let mut r_hard = vec![0.15_f64; n];

    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            let pm = plateau_mask[idx];
            if pm <= 0.005 {
                continue;
            }
            let d_in = if has_out {
                scratch.edt_dist[idx]
            } else {
                max_inward
            };
            let margin_exp = (1.0 - d_in / retreat_reach.max(1.0)).clamp(0.0, 1.0);
            let wv = weath_norm[idx];
            let attack = 0.52 * joints[idx] + 0.30 * worley_b[idx] + 0.20 * wv;
            let j_breach = smoothstep(
                lerp(0.95, 0.56, retreat),
                lerp(1.15, 0.80, retreat),
                attack + 0.44 * margin_exp,
            );
            let cw =
                canyon_cut[idx] * (if dip > 0.6 { 0.55 } else { 1.0 }) * lerp(0.85, 1.0, retreat);
            let mut surv = (1.0 - cw.max(j_breach)).clamp(0.0, 1.0);
            if bedding != PlateauBedding::Friable {
                surv = smoothstep(0.20, 0.58, surv);
            } else {
                surv = 0.22 * (1.0 - 0.65 * attack).max(0.0) + 0.78 * surv;
            }
            let above = 0.94 * pm * surv;
            if above <= 1e-4 {
                continue;
            }

            let zeta = above + 0.42 * dip * (daw_grid[idx] + 0.22);
            let (h_st, mut rh) = match bedding {
                PlateauBedding::Massive => {
                    let cap_t = 0.54 * z_cap[idx].max(0.28);
                    let in_cap = smoothstep(cap_t - 0.05, cap_t + 0.03, above);
                    let ped = cap_t * (above / (cap_t + 1e-9)).clamp(0.0, 1.0).powf(1.65);
                    let top = cap_t + (above - cap_t) * 0.25;
                    (
                        (1.0 - in_cap) * ped + in_cap * ped.max(top),
                        shale_hard + (cap_armor - shale_hard) * in_cap,
                    )
                }
                PlateauBedding::Stepped => {
                    let ph = (zeta * n_beds).max(0.0);
                    let fl = ph.floor();
                    let fr = ph - fl;
                    let riser = 0.84 * smoothstep(0.0, 0.34, fr) + 0.16 * smoothstep(0.34, 1.0, fr);
                    let stepped_z = (fl + riser) / n_beds;
                    let ratio = (stepped_z / (zeta + 1e-9)).clamp(0.45, 1.30);
                    let ws = bench_sharp * smoothstep(0.03, 0.14, above);
                    let bed_h = (-((fr - 0.34) / 0.19).powi(2)).exp();
                    let top_c = smoothstep(0.70, 0.84, above / (z_cap[idx].max(0.28) + 1e-9));
                    (
                        above * ((1.0 - ws) + ws * ratio),
                        shale_hard + (cap_armor - shale_hard) * (0.86 * bed_h).max(top_c),
                    )
                }
                PlateauBedding::Friable => {
                    let ph = (zeta * n_beds).max(0.0);
                    let fr = ph - ph.floor();
                    let micro = 0.012 * (2.0 * PI * fr).sin() * smoothstep(0.04, 0.18, above);
                    (
                        above + micro,
                        shale_hard + 0.17 * (0.5 + 0.5 * (2.0 * PI * fr).cos()),
                    )
                }
            };
            rh = (rh * (1.0 - 0.28 * joints[idx] * (1.0 - 0.55 * rh))).clamp(0.05, 0.98);
            r_hard[idx] = rh;
            h_work[idx] = h_st * (1.0 - weather_k * (1.0 - wv) * (1.0 - rh).powf(1.4));
        }
    }

    let kappa = match bedding {
        PlateauBedding::Friable => 0.072,
        _ => 0.038,
    };
    let diff = match bedding {
        PlateauBedding::Friable => 0.11,
        _ => 0.03,
    };
    evolve_stream_power(&mut h_work, &r_hard, rows, cols, kappa, diff, 8, scratch);
    talus_relax(
        &mut h_work,
        &r_hard,
        rows,
        cols,
        0.014,
        4.6,
        0.36,
        10,
        scratch,
    );

    let mut h_final = vec![0.0_f64; n];
    let mut blur_tmp = Vec::new();
    gaussian_blur_2d(&h_work, &mut h_final, &mut blur_tmp, rows, cols, 0.28);

    let mut w_out = Vec::with_capacity(n);
    for i in 0..n {
        let h_norm = h_final[i].max(0.0);
        // Smooth apron weight covers both the uplifted tableland/mesas and incised canyon floors inside the massif
        let occ = smoothstep(0.015, 0.12, h_norm.max(0.35 * plateau_mask[i]));
        h_final[i] = h_norm * f.height;
        w_out.push(occ as f32);
    }

    let coarse = build_coarse_band(&h_final, rows, cols, step_m, parent_resolved_m, scratch);
    Ok(Some(PhysicalPatch::new(
        bounds,
        cols,
        rows,
        h_final.into_iter().map(|v| v as f32).collect(),
        Some(w_out),
        coarse,
    )))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VolcanicBuild {
    Stratocone,
    Shield,
    Fissure,
}

/// Synthesize a 3D physical relief patch for `Volcanics` (`Stratovolcano`, `ShieldVolcano`,
/// `Caldera`, `CinderCone`, `Seamount`, `FissureRow`), including coalescing lava aprons,
/// exhumed dike/plug skeletons, horseshoe sector breaches, and true roof-subsidence calderas.
#[expect(
    clippy::too_many_arguments,
    reason = "Volcanic patch synthesis reads Form, EdificeForm, vent/collapse/eruption state, world frame, map window, seed, roughness, sampling resolution, parent floor, and reusable HPC scratch"
)]
pub(crate) fn synthesize_edifice_patch(
    f: &Form,
    ef: Option<EdificeForm>,
    (summit, apron_bearing, last_eruption_years): (f64, f64, f64),
    world: WorldFrame,
    active_frame: Bounds,
    seed: u64,
    roughness: f64,
    finest_m: f64,
    parent_resolved_m: Option<f64>,
    scratch: &mut GridScratch,
) -> Result<Option<PhysicalPatch>, String> {
    if f.kind == Shape::Crater {
        return Ok(None);
    }
    // `sculpt_edifice_form` stores full diameter (`2 * radius_m`) in `f.width` and `f.length`.
    let hw = (0.5 * f.width).max(18.0);
    let hl = (0.5 * f.length).max(hw);
    let support = f.support();
    let Some((bounds, cols, rows, step_m)) =
        patch_grid_for(support, active_frame, world, finest_m, parent_resolved_m)
    else {
        return Ok(None);
    };
    let n = rows * cols;
    let draw = Chance::for_seed(seed, "synth.edifice").about(&f.id.to_bytes());

    let age = wear(last_eruption_years);
    let build = match (f.kind, ef) {
        (Shape::ShieldVolcano, _) | (_, Some(EdificeForm::LobateShield)) => VolcanicBuild::Shield,
        (_, Some(EdificeForm::FissureRow)) if hl > 1.25 * hw => VolcanicBuild::Fissure,
        _ if hl > 1.75 * hw => VolcanicBuild::Fissure,
        _ => VolcanicBuild::Stratocone,
    };
    let collapse: f64 = if f.kind == Shape::Caldera || ef == Some(EdificeForm::CollapseScalloped) {
        1.0
    } else if ef == Some(EdificeForm::ScoriaCone) || (f.asymmetry > 0.56 && summit > 0.26) {
        0.5
    } else {
        0.0
    };

    let r_gully =
        (0.85 * f.height.max(150.0)).clamp((0.08 * hw).max(180.0), (0.34 * hw).max(320.0));
    let wl = (2.1 * r_gully).max(24.0);
    let warp_f = Fractal::new(draw.nth(1), wl * 1.1, 6, 2.0, 0.88, FractalShape::Fbm)
        .map_err(String::from)?;
    let tex_f = Fractal::new(
        draw.nth(2),
        (1.45 * r_gully).max(24.0),
        8,
        2.0,
        0.85,
        FractalShape::SignalRidges {
            offset: 1.0,
            gain: 1.5,
        },
    )
    .map_err(String::from)?;
    let lith_f = Fractal::new(
        draw.nth(3),
        (0.95 * r_gully).max(20.0),
        8,
        2.0,
        0.88,
        FractalShape::Fbm,
    )
    .map_err(String::from)?;
    let weath_f = Fractal::new(
        draw.nth(4),
        (0.80 * r_gully).max(18.0),
        9,
        2.0,
        0.85,
        FractalShape::Turbulence,
    )
    .map_err(String::from)?;
    let cells = Cellular::new(draw.nth(5), (0.42 * r_gully).max(12.0)).map_err(String::from)?;

    let (sin_b, cos_b) = f.bearing.sin_cos();
    let mut rng = draw.stream(0x701C_A400);

    // Vent list in normalized local coordinates `(u, v, weight, is_primary)`
    let mut vents: Vec<(f64, f64, f64, bool)> = Vec::new();
    match build {
        VolcanicBuild::Stratocone => vents.push((0.0, 0.0, 1.0, true)),
        VolcanicBuild::Shield => {
            vents.push((0.0, 0.0, 1.0, true));
            vents.push((-0.26, 0.0, 0.55, false));
            vents.push((0.28, 0.0, 0.55, false));
        }
        VolcanicBuild::Fissure => {
            let n_fiss = ((2.4 * hl / hw).round() as usize).clamp(5, 14);
            let prim_idx = n_fiss / 2;
            for k in 0..n_fiss {
                let u0 = -0.60
                    + 1.20 * (k as f64 / (n_fiss - 1).max(1) as f64)
                    + (rng.uniform() - 0.5) * 0.05;
                let v0 = 0.05 * (2.4 * PI * u0).sin() + (rng.uniform() - 0.5) * 0.04;
                let w = 0.68 + 0.32 * (PI * (k as f64 + 0.7) / (n_fiss as f64 + 0.4)).sin();
                vents.push((u0, v0, w, k == prim_idx));
            }
        }
    }

    let mut edifice = vec![0.0_f64; n];
    let mut uw_grid = vec![0.0_f64; n];
    let mut vw_grid = vec![0.0_f64; n];

    for r in 0..rows {
        let py = bounds.1 + r as f64 * step_m;
        for c in 0..cols {
            let px = bounds.0 + c as f64 * step_m;
            let p = [px, py];
            let dx = px - f.center[0];
            let dy = py - f.center[1];
            let wx = world.sample(p, |q| warp_f.sample(q, step_m)) * 0.08;
            let wy =
                world.sample([p[0] + 1190.0, p[1] - 630.0], |q| warp_f.sample(q, step_m)) * 0.08;
            let u = (dx * cos_b + dy * sin_b) / hl.max(1.0) + wx;
            let v = (-dx * sin_b + dy * cos_b) / hw.max(1.0) + wy;
            let tex = 0.07 * world.sample(p, |q| tex_f.sample(q, step_m)).clamp(0.0, 1.2);

            let val = match build {
                VolcanicBuild::Stratocone => {
                    let rad = u.hypot(v * 1.04) / 0.92;
                    let cone = (1.0 - rad).clamp(0.0, 1.0).powf(1.85);
                    let apron = 0.22 * (1.0 - rad * 0.80).clamp(0.0, 1.0).powf(2.5);
                    (cone + apron) * (0.92 + tex)
                }
                VolcanicBuild::Shield => {
                    let rad = (u * 0.84).hypot(v) / 0.98;
                    let dome = (1.0 - rad.powf(1.65)).clamp(0.0, 1.0).powf(0.82);
                    let rift = (-(u / 0.68).powi(2)).exp() * (-(v / 0.26).powi(2)).exp();
                    (0.78 * dome + 0.26 * rift) * (0.93 + tex) * smoothstep(1.08, 0.24, rad)
                }
                VolcanicBuild::Fissure => {
                    let mut acc = 0.0_f64;
                    for &(vu, vv, vw, _) in &vents {
                        let rc = (u - vu).hypot(v - vv) / (0.34 + 0.12 * vw);
                        acc = acc.max(vw * (1.0 - rc).clamp(0.0, 1.0).powf(1.45));
                    }
                    let sheet = 0.32
                        * (-(v / 0.48).powi(2)).exp()
                        * (1.0 - smoothstep(0.55, 0.96, u.abs()));
                    acc.max(sheet) + 0.08 * sheet
                }
            };
            let idx = r * cols + c;
            edifice[idx] = val.clamp(0.0, 1.0);
            uw_grid[idx] = u;
            vw_grid[idx] = v;
        }
    }

    // Downslope unit gradients for lava-lobe & radial-dike draping
    let mut down_x = vec![0.0_f64; n];
    let mut down_y = vec![0.0_f64; n];
    for r in 1..(rows - 1) {
        for c in 1..(cols - 1) {
            let idx = r * cols + c;
            let gx = -0.5 * (edifice[idx + 1] - edifice[idx - 1]);
            let gy = -0.5 * (edifice[idx + cols] - edifice[idx - cols]);
            let gm = gx.hypot(gy);
            if gm > 1e-8 {
                down_x[idx] = gx / gm;
                down_y[idx] = gy / gm;
            }
        }
    }

    let vent_to_px = |vu: f64, vv: f64| -> [f64; 2] {
        let wx = f.center[0] + (vu * hl) * cos_b - (vv * hw) * sin_b;
        let wy = f.center[1] + (vu * hl) * sin_b + (vv * hw) * cos_b;
        [(wx - bounds.0) / step_m, (wy - bounds.1) / step_m]
    };

    // Coalescing downslope lava aprons (cool & halt on lower edifice apron) + subsurface radial dikes!
    let radial_density = (hw / r_gully).clamp(1.0, 2.6);
    let base_lobes = match build {
        VolcanicBuild::Shield => 36.0,
        VolcanicBuild::Fissure => 30.0,
        VolcanicBuild::Stratocone => 24.0,
    };
    let lobe_count = ((base_lobes * radial_density).round() as usize).clamp(24, 72);
    let min_stop = if build == VolcanicBuild::Stratocone {
        0.07
    } else {
        0.035
    };
    let mut lobe_segs: Vec<([f64; 2], [f64; 2], f64, f64)> = Vec::new();
    let max_lobe_steps = (cols.min(rows) / 3).clamp(14, 72);

    for _ in 0..lobe_count {
        let &(vu, vv, vw, _) =
            &vents[((rng.uniform() * vents.len() as f64) as usize).min(vents.len() - 1)];
        let ang0 = rng.uniform() * 2.0 * PI;
        let mut p = vent_to_px(vu + 0.05 * ang0.cos(), vv + 0.05 * ang0.sin());
        if p[0] < 4.0 || p[0] > (cols - 5) as f64 || p[1] < 4.0 || p[1] > (rows - 5) as f64 {
            continue;
        }
        let mut heading = ang0;
        let steps_l = ((max_lobe_steps as f64 * (0.45 + 0.55 * rng.uniform())) as usize).max(4);
        let w0 = vw * (0.45 + 0.50 * rng.uniform());
        let mut w_prev = w0 * 0.55;
        for k in 0..steps_l {
            let dx_b = sample_bilinear(&down_x, rows, cols, p[0], p[1]);
            let dy_b = sample_bilinear(&down_y, rows, cols, p[0], p[1]);
            if dx_b.hypot(dy_b) > 0.1 {
                let d_ang = (dy_b.atan2(dx_b) - heading + PI).rem_euclid(2.0 * PI) - PI;
                heading += 0.34 * d_ang;
            }
            heading += (rng.uniform() - 0.5) * 0.22;
            let q = [p[0] + 1.8 * heading.cos(), p[1] + 1.8 * heading.sin()];
            if q[0] < 4.0
                || q[0] > (cols - 5) as f64
                || q[1] < 4.0
                || q[1] > (rows - 5) as f64
                || sample_bilinear(&edifice, rows, cols, q[0], q[1]) < min_stop
            {
                break;
            }
            let frac = (k + 1) as f64 / steps_l as f64;
            let w_cur =
                w0 * (0.55 + 0.45 * (PI * frac.powf(0.8)).sin()) * (1.0 - 0.55 * frac.powi(3));
            lobe_segs.push((p, q, w_prev, w_cur));
            p = q;
            w_prev = w_cur;
        }
    }

    let mut dike_segs: Vec<([f64; 2], [f64; 2], f64, f64)> = Vec::new();
    let mut plug_grid = vec![0.0_f64; n];
    let prim_dk = ((7.0 * radial_density.sqrt()).round() as usize).clamp(7, 15);
    for &(vu, vv, vw, is_prim) in &vents {
        let pc = vent_to_px(vu, vv);
        if pc[0] >= 2.0 && pc[0] <= (cols - 3) as f64 && pc[1] >= 2.0 && pc[1] <= (rows - 3) as f64
        {
            let idx = (pc[1].round() as usize) * cols + (pc[0].round() as usize);
            plug_grid[idx] = plug_grid[idx].max(if is_prim { vw } else { 0.65 * vw });
            let n_dk = if is_prim { prim_dk } else { 3 };
            for k in 0..n_dk {
                let mut ang = if build == VolcanicBuild::Fissure {
                    f.bearing + (k % 2) as f64 * PI + (rng.uniform() - 0.5) * 0.4
                } else {
                    2.0 * PI * (k as f64 / n_dk as f64) + (rng.uniform() - 0.5) * 0.4
                };
                let mut p = pc;
                let dk_steps = (cols.min(rows) / 5).clamp(6, 48);
                let mut w_prev = vw;
                for si in 0..dk_steps {
                    ang += (rng.uniform() - 0.5) * 0.09;
                    let q = [p[0] + 2.0 * ang.cos(), p[1] + 2.0 * ang.sin()];
                    if q[0] < 3.0
                        || q[0] > (cols - 4) as f64
                        || q[1] < 3.0
                        || q[1] > (rows - 4) as f64
                        || sample_bilinear(&edifice, rows, cols, q[0], q[1]) < 0.04
                    {
                        break;
                    }
                    let w_cur = vw * (1.0 - 0.78 * ((si + 1) as f64 / dk_steps as f64));
                    dike_segs.push((p, q, w_prev, w_cur));
                    p = q;
                    w_prev = w_cur;
                }
            }
        }
    }

    let mut lobe_sk = vec![0.0_f64; n];
    rasterize_segments(&lobe_segs, &mut lobe_sk, rows, cols);
    let lobe_w_px =
        ((0.44 * r_gully) / step_m).clamp(3.0, (cols.min(rows) as f64 * 0.065).max(3.5));
    let mut lobes = vec![0.0_f64; n];
    profile_max_edt(
        &lobe_sk,
        &down_x,
        &down_y,
        rows,
        cols,
        6,
        scratch,
        &mut lobes,
        |d, w, _| {
            let rad = lobe_w_px * (0.35 + 0.65 * w);
            if d >= rad {
                0.0
            } else {
                w * (1.0 - smoothstep(0.15, 1.0, d / rad)).powf(0.85)
            }
        },
    );

    let mut dike_sk = vec![0.0_f64; n];
    rasterize_segments(&dike_segs, &mut dike_sk, rows, cols);
    let mut dike_hard = vec![0.0_f64; n];
    profile_max_edt(
        &dike_sk,
        &down_x,
        &down_y,
        rows,
        cols,
        6,
        scratch,
        &mut dike_hard,
        |d, w, _| w * (-d / (2.6 * (0.4 + 0.6 * w))).exp(),
    );
    let mut plug_hard = vec![0.0_f64; n];
    let plug_r_px = (cols.min(rows) as f64 * 0.032).max(2.5);
    profile_max_edt(
        &plug_grid,
        &down_x,
        &down_y,
        rows,
        cols,
        4,
        scratch,
        &mut plug_hard,
        |d, w, _| {
            let rad = plug_r_px * w;
            if d >= rad {
                0.0
            } else {
                w * (1.0 - smoothstep(0.25, 1.0, d / rad))
            }
        },
    );

    // Ring-fault caldera arcs (drawn deterministically when collapse >= 0.8)
    let mut cal_rings: Vec<(f64, f64, f64)> = Vec::new();
    if collapse >= 0.8 {
        let n_rings = if build == VolcanicBuild::Fissure {
            5
        } else {
            4
        };
        let r_base = summit.clamp(0.22, 0.42);
        for k in 0..n_rings {
            if build == VolcanicBuild::Fissure {
                let u_off = lerp(-0.34, 0.34, k as f64 / (n_rings - 1) as f64);
                cal_rings.push((u_off, (rng.uniform() - 0.5) * 0.04, r_base * 0.75));
            } else {
                let ang_r = 2.0 * PI * (k as f64 / n_rings as f64) + (rng.uniform() - 0.5) * 0.4;
                let off_r = 0.08 + 0.06 * rng.uniform();
                cal_rings.push((
                    off_r * ang_r.cos(),
                    off_r * ang_r.sin(),
                    r_base * (0.85 + 0.25 * rng.uniform()),
                ));
            }
        }
    }

    let lobe_relief = match build {
        VolcanicBuild::Stratocone => 0.075,
        _ => 0.115,
    } * lerp(1.0, 0.32, age);
    let breach_local = apron_bearing - f.bearing;
    let (bx_d, by_d) = (breach_local.cos(), breach_local.sin());
    let weather_k = lerp(0.24, 0.76, age) * (0.78 + 0.32 * roughness.clamp(0.2, 1.2));

    let mut h_pre = vec![0.0_f64; n];
    let mut collapse_w = vec![0.0_f32; n];
    let mut active_ed = vec![false; n];
    let mut r_hard = vec![0.14_f64; n];
    let mut weath_raw = vec![0.0_f64; n];

    for r in 0..rows {
        let py = bounds.1 + r as f64 * step_m;
        for c in 0..cols {
            let px = bounds.0 + c as f64 * step_m;
            let idx = r * cols + c;
            let p = [px, py];
            let u = uw_grid[idx];
            let v = vw_grid[idx];
            let mut h =
                edifice[idx] + lobe_relief * lobes[idx] * smoothstep(0.01, 0.12, edifice[idx]);
            if h <= 1e-4 && collapse < 0.25 {
                continue;
            }

            let mut rim_h = 0.0_f64;
            let mut erase_plug = 0.0_f64;

            if collapse < 0.25 {
                let pit_keep = 1.0 - 0.85 * smoothstep(0.55, 1.0, age);
                if pit_keep > 0.02 {
                    for &(vu, vv, vw, is_prim) in &vents {
                        let r_pit = if !is_prim && build == VolcanicBuild::Shield {
                            0.04
                        } else {
                            0.08 * (0.65 + 0.35 * vw)
                        };
                        let dp = (u - vu).hypot(v - vv) / r_pit;
                        let in_pit = (1.0 - smoothstep(0.30, 1.0, dp)) * pit_keep;
                        let rim = (-((dp - 1.08) / 0.26).powi(2)).exp() * pit_keep;
                        h = h - 0.16 * vw * in_pit + 0.026 * vw * rim;
                        rim_h = rim_h.max(0.55 * rim);
                    }
                }
            } else if collapse < 0.75 {
                let along_b = u * bx_d + v * by_d;
                let across_b = -u * by_d + v * bx_d;
                let chute_hw = 0.15 + 0.48 * (along_b + 0.12).clamp(0.0, 0.9);
                let in_head =
                    smoothstep(-0.16, -0.06, along_b) * (1.0 - smoothstep(0.45, 0.78, along_b));
                let in_walls = 1.0 - smoothstep(0.74, 1.02, across_b.abs() / chute_hw);
                let amph = in_head * in_walls;
                let sole = (0.34 - 0.38 * (along_b + 0.08)).clamp(0.05, 0.38);
                let d_dome = (along_b - 0.03).hypot(across_b) / 0.085;
                let dome = 0.11 * (1.0 - d_dome).clamp(0.0, 1.0).powf(1.3) * (1.0 - 0.5 * age);
                h = (1.0 - amph) * h + amph * h.min(sole + dome);
                erase_plug = amph;
                collapse_w[idx] = amph as f32;
                let wall_e = in_head * (-((across_b.abs() / chute_hw - 0.90) / 0.14).powi(2)).exp();
                rim_h = 0.85 * wall_e;

                let fan_env =
                    smoothstep(0.12, 0.34, along_b) * (1.0 - smoothstep(0.68, 0.98, along_b));
                if fan_env > 0.01 {
                    let fan_lat = (-(across_b / (0.20 + 0.55 * along_b.max(0.0))).powi(2)).exp();
                    let hum = world.sample(p, |q| {
                        let cs = cells.sample(q);
                        (1.0 - (cs.nearest / (0.26 * r_gully).max(6.0)).clamp(0.0, 1.0)).powf(1.6)
                    });
                    h += fan_env * fan_lat * (0.04 + 0.11 * hum) * (1.0 - 0.45 * age);
                }
            } else {
                let mut cal_m = 0.0_f64;
                for &(cu, cv, cr) in &cal_rings {
                    let dr = (u - cu).hypot(v - cv) / cr.max(0.05);
                    cal_m = cal_m.max(1.0 - smoothstep(0.80, 1.00, dr));
                }
                let rim_collar =
                    smoothstep(0.01, 0.18, cal_m) * (1.0 - smoothstep(0.22, 0.58, cal_m));
                let interior = smoothstep(0.18, 0.78, cal_m);
                let z_floor = 0.22 + 0.025 * world.sample(p, |q| lith_f.sample(q, step_m));
                let d_wiz = (u - 0.09).hypot(v + 0.06) / 0.085;
                let wizard = (0.16 * (1.0 - d_wiz).clamp(0.0, 1.0).powf(1.35)
                    - 0.04 * (1.0 - smoothstep(0.0, 0.30, d_wiz)))
                .max(0.0);
                let cal_surf = z_floor + wizard * smoothstep(0.55, 0.90, cal_m);
                let h_rim = h + 0.065 * rim_collar;
                h = (1.0 - interior) * h_rim + interior * h_rim.min(cal_surf);
                erase_plug = interior;
                collapse_w[idx] = (interior + 0.65 * rim_collar).clamp(0.0, 1.0) as f32;
                rim_h = 0.94 * rim_collar;
            }

            let surv_plug = plug_hard[idx] * (1.0 - 0.90 * erase_plug);
            let surv_dike = dike_hard[idx] * (1.0 - 0.70 * erase_plug);
            h = (h + age * (0.22 * surv_plug + 0.12 * surv_dike)).max(0.0);
            if h <= 1e-4 {
                continue;
            }

            let lith = 0.5 + world.sample(p, |q| lith_f.sample(q, step_m));
            let rh = (0.12
                + 0.44 * lobes[idx] * (1.0 - 0.45 * age)
                + 0.84 * surv_dike
                + 0.95 * surv_plug
                + 0.88 * rim_h
                + 0.14 * lith.clamp(0.0, 1.0))
            .clamp(0.06, 0.98);
            r_hard[idx] = rh;
            h_pre[idx] = h;
            active_ed[idx] = true;
            weath_raw[idx] = world.sample(p, |q| weath_f.sample(q, step_m));
        }
    }

    let mut q_scratch = Vec::new();
    let mut weath_norm = vec![0.0_f64; n];
    norm01_active(
        &weath_raw,
        &active_ed,
        1.0,
        99.0,
        &mut q_scratch,
        &mut weath_norm,
    );

    let mut h_work = vec![0.0_f64; n];
    for idx in 0..n {
        if active_ed[idx] {
            let wv = (1.0 - weath_norm[idx]).clamp(0.0, 1.0);
            h_work[idx] = h_pre[idx] * (1.0 - weather_k * wv * (1.0 - r_hard[idx]).powf(1.3));
        }
    }

    let kappa = lerp(0.024, 0.074, age)
        * if build == VolcanicBuild::Stratocone {
            1.15
        } else {
            0.88
        };
    let diff = lerp(0.015, 0.10, age);
    evolve_stream_power(&mut h_work, &r_hard, rows, cols, kappa, diff, 8, scratch);
    talus_relax(
        &mut h_work,
        &r_hard,
        rows,
        cols,
        0.016,
        4.0,
        0.36,
        8,
        scratch,
    );

    let mut h_final = vec![0.0_f64; n];
    let mut blur_tmp = Vec::new();
    gaussian_blur_2d(&h_work, &mut h_final, &mut blur_tmp, rows, cols, 0.28);

    for r in 0..rows {
        let ey = (r.min(rows - 1 - r) as f64 / 4.0).clamp(0.0, 1.0);
        for c in 0..cols {
            let ex = (c.min(cols - 1 - c) as f64 / 4.0).clamp(0.0, 1.0);
            let edge = smoothstep(0.0, 1.0, ex.min(ey));
            h_final[r * cols + c] = h_final[r * cols + c].max(0.0) * f.height * edge;
        }
    }

    let weights = (collapse >= 0.25).then_some(collapse_w);
    let coarse = build_coarse_band(&h_final, rows, cols, step_m, parent_resolved_m, scratch);
    Ok(Some(PhysicalPatch::new(
        bounds,
        cols,
        rows,
        h_final.into_iter().map(|v| v as f32).collect(),
        weights,
        coarse,
    )))
}

/// Synthesize a signed 3D physical relief patch (`> 0` raised rim, ballistic ejecta blanket,
/// central peak / peak-ring, `< 0` excavated bowl/basin floor) for `Impacts` across four
/// physically distinct crater generators (`FreshEjecta`, `TerracedComplex`, `PeakRingBasin`,
/// `ErodedAstrobleme`), with continuous stochastic per-crater variety and cavity override weights.
#[expect(
    clippy::too_many_arguments,
    reason = "Impact patch synthesis reads Form, CraterForm, impact parameters, world frame, map window, seed, roughness, sampling resolution, parent floor, and reusable HPC scratch"
)]
pub(crate) fn synthesize_impact_patch(
    f: &Form,
    cf: Option<CraterForm>,
    (fill, complex, preservation): (f64, bool, f64),
    world: WorldFrame,
    active_frame: Bounds,
    seed: u64,
    roughness: f64,
    finest_m: f64,
    parent_resolved_m: Option<f64>,
    scratch: &mut GridScratch,
) -> Result<Option<PhysicalPatch>, String> {
    let r_rim = f.width.max(24.0);
    let r_long = f.length.max(r_rim);
    let support = f.support();
    let Some((bounds, cols, rows, step_m)) =
        patch_grid_for(support, active_frame, world, finest_m, parent_resolved_m)
    else {
        return Ok(None);
    };
    let n = rows * cols;
    let draw = Chance::for_seed(seed, "synth.impact").about(&f.id.to_bytes());
    let mut rng = draw.stream(0x41B0_11DE);

    let crater_form = cf.unwrap_or(if complex && r_rim >= 16_000.0 {
        CraterForm::PeakRingBasin
    } else if complex {
        CraterForm::TerracedComplex
    } else {
        CraterForm::FreshEjecta
    });
    let pres = preservation.clamp(0.05, 1.0);
    let age = (1.0 - pres).clamp(0.0, 0.95);
    let fill_u = fill.clamp(0.0, 0.85);

    // Continuous per-crater stochastic variety: obliquity, polygonal fault facets, slump bites,
    // downslope drainage breaches, and optional superposed younger rim craterlet.
    let obliq_az = f.bearing + (rng.uniform() - 0.5) * 0.65;
    let (sin_o, cos_o) = obliq_az.sin_cos();
    let ecc = (r_long / r_rim).clamp(1.0, 1.38) * (0.96 + 0.12 * rng.uniform());
    let n_facets = 5.0 + (rng.uniform() * 4.0).floor();
    let facet_phase = rng.uniform() * 2.0 * PI;
    let facet_amp = match crater_form {
        CraterForm::FreshEjecta => 0.032 + 0.038 * rng.uniform(),
        CraterForm::TerracedComplex | CraterForm::PeakRingBasin => 0.018 + 0.025 * rng.uniform(),
        CraterForm::ErodedAstrobleme => 0.024 + 0.035 * rng.uniform(),
    };

    // Arcuate listric slump-bite scallops along complex/peak-ring rims
    let n_bites = match crater_form {
        CraterForm::TerracedComplex | CraterForm::PeakRingBasin => {
            6 + (rng.uniform() * 7.0) as usize
        }
        CraterForm::ErodedAstrobleme => 4 + (rng.uniform() * 4.0) as usize,
        CraterForm::FreshEjecta => 2 + (rng.uniform() * 3.0) as usize,
    };
    let mut bites: Vec<(f64, f64, f64)> = Vec::with_capacity(n_bites);
    for k in 0..n_bites {
        let b_az = 2.0 * PI * (k as f64 / n_bites.max(1) as f64) + (rng.uniform() - 0.5) * 0.45;
        let b_hw = 0.22 + 0.26 * rng.uniform();
        let b_amp = match crater_form {
            CraterForm::FreshEjecta => 0.015 + 0.020 * rng.uniform(),
            _ => 0.045 + 0.055 * rng.uniform(),
        };
        bites.push((b_az, b_hw, b_amp));
    }

    // Fish-scale arcuate slump terrace blocks on TerracedComplex & PeakRingBasin inner walls
    let mut terraces: Vec<(f64, f64, f64, f64)> = Vec::new();
    if matches!(
        crater_form,
        CraterForm::TerracedComplex | CraterForm::PeakRingBasin
    ) {
        let tiers = if crater_form == CraterForm::PeakRingBasin {
            4
        } else {
            3
        };
        for t in 0..tiers {
            let r_tier = lerp(0.66, 0.92, t as f64 / (tiers - 1).max(1) as f64);
            let arcs = 4 + t * 2;
            for a in 0..arcs {
                let t_az = 2.0 * PI * ((a as f64 + 0.5 * (t % 2) as f64) / arcs as f64)
                    + (rng.uniform() - 0.5) * 0.30;
                let t_span = (PI / arcs as f64) * (0.85 + 0.45 * rng.uniform());
                let t_drop = lerp(0.18, 0.76, t as f64 / tiers as f64);
                terraces.push((r_tier + (rng.uniform() - 0.5) * 0.035, t_az, t_span, t_drop));
            }
        }
    }

    // Downslope drainage rim-breach gorges (strong on ErodedAstrobleme, occasional on aged craters)
    let mut breaches: Vec<(f64, f64, f64)> = Vec::new();
    let n_breaches = match crater_form {
        CraterForm::ErodedAstrobleme => 2 + (rng.uniform() * 2.0) as usize,
        _ if age > 0.42 && rng.uniform() < 0.55 => 1,
        _ => 0,
    };
    for b in 0..n_breaches {
        let br_az = rng.uniform() * 2.0 * PI + b as f64 * 2.3;
        let br_hw = 0.12 + 0.12 * rng.uniform();
        let br_depth = match crater_form {
            CraterForm::ErodedAstrobleme => 0.78 + 0.22 * rng.uniform(),
            _ => 0.52 + 0.35 * rng.uniform(),
        };
        breaches.push((br_az, br_hw, br_depth));
    }

    // Optional superposed younger small craterlet punching the rim/wall (~32% of craters)
    let sub_crater = (rng.uniform() < 0.32).then(|| {
        let saz = rng.uniform() * 2.0 * PI;
        let sr = 0.78 + 0.38 * rng.uniform();
        let srad = 0.13 + 0.09 * rng.uniform();
        ([sr * saz.cos(), sr * saz.sin()], srad)
    });

    // Craggy central-peak uplift segments (`TerracedComplex`) or ragged unequal peak-ring arcs (`PeakRingBasin`)
    let mut uplift_segs: Vec<(Point, Point, f64, f64)> = Vec::new();
    let mut uplift_peaks: Vec<[f64; 3]> = Vec::new();
    match crater_form {
        CraterForm::TerracedComplex => {
            let cx_p = f.center[0] + (rng.uniform() - 0.5) * 0.10 * r_rim;
            let cy_p = f.center[1] + (rng.uniform() - 0.5) * 0.10 * r_rim;
            uplift_peaks.push([cx_p, cy_p, 1.0]);
            let arms = 3 + (rng.uniform() * 2.0) as usize;
            let arm_len = r_rim * (0.16 + 0.09 * rng.uniform());
            for k in 0..arms {
                let mut ang = 2.0 * PI * (k as f64 / arms as f64) + (rng.uniform() - 0.5) * 0.5;
                let p0 = [cx_p, cy_p];
                let pm = [
                    cx_p + 0.55 * arm_len * ang.cos(),
                    cy_p + 0.55 * arm_len * ang.sin(),
                ];
                ang += (rng.uniform() - 0.5) * 0.55;
                let p1 = [
                    pm[0] + 0.50 * arm_len * ang.cos(),
                    pm[1] + 0.50 * arm_len * ang.sin(),
                ];
                let w0 = 0.75 + 0.25 * rng.uniform();
                uplift_segs.push((p0, pm, w0, w0 * 0.68));
                uplift_segs.push((pm, p1, w0 * 0.68, w0 * 0.28));
                uplift_peaks.push([pm[0], pm[1], 0.72 + 0.22 * rng.uniform()]);
            }
        }
        CraterForm::PeakRingBasin => {
            let n_arcs = 3 + (rng.uniform() * 2.0) as usize;
            let r_pr = r_rim * (0.43 + 0.07 * rng.uniform());
            let base_a = rng.uniform() * 2.0 * PI;
            for k in 0..n_arcs {
                let a0 =
                    base_a + 2.0 * PI * (k as f64 / n_arcs as f64) + (rng.uniform() - 0.5) * 0.22;
                let span_a = (2.0 * PI / n_arcs as f64) * (0.52 + 0.30 * rng.uniform());
                let steps_a = 6usize;
                let amp_arc = 0.62 + 0.38 * rng.uniform();
                let mut prev = [f.center[0] + r_pr * a0.cos(), f.center[1] + r_pr * a0.sin()];
                for s in 1..=steps_a {
                    let frac = s as f64 / steps_a as f64;
                    let ang = a0 + frac * span_a;
                    let rad_j = r_pr * (0.94 + 0.12 * ((s * 3 + k) as f64).sin());
                    let cur = [
                        f.center[0] + rad_j * ang.cos(),
                        f.center[1] + rad_j * ang.sin(),
                    ];
                    let taper = (PI * frac).sin().powf(0.55) * amp_arc;
                    uplift_segs.push((prev, cur, taper.max(0.25), taper.max(0.25)));
                    if s == steps_a / 2 {
                        uplift_peaks.push([cur[0], cur[1], amp_arc]);
                    }
                    prev = cur;
                }
            }
        }
        _ => {}
    }

    let r_scale = (0.22 * r_rim).clamp(120.0, 12_000.0);
    let warp_f = Fractal::new(
        draw.nth(1),
        (1.8 * r_scale).max(24.0),
        6,
        2.0,
        0.84,
        FractalShape::Fbm,
    )
    .map_err(String::from)?;
    let ray_f = Fractal::new(
        draw.nth(2),
        (1.15 * r_scale).max(20.0),
        7,
        2.0,
        0.82,
        FractalShape::SignalRidges {
            offset: 1.0,
            gain: 1.6,
        },
    )
    .map_err(String::from)?;
    let lith_f = Fractal::new(
        draw.nth(3),
        (0.95 * r_scale).max(18.0),
        7,
        2.0,
        0.85,
        FractalShape::Fbm,
    )
    .map_err(String::from)?;
    let weath_f = Fractal::new(
        draw.nth(4),
        (0.75 * r_scale).max(16.0),
        8,
        2.0,
        0.82,
        FractalShape::Turbulence,
    )
    .map_err(String::from)?;
    let cells = Cellular::new(draw.nth(5), (0.48 * r_scale).max(14.0)).map_err(String::from)?;

    let mut uplift_s = vec![0.0_f64; n];
    let mut uplift_rh = vec![0.0_f64; n];
    if !uplift_segs.is_empty() || !uplift_peaks.is_empty() {
        let zero_n = vec![0.0_f64; n];
        let r0_up = (r_rim * 0.16).max(step_m * 2.5);
        vector_ridge_hardness(
            (bounds.0, bounds.1, bounds.2, bounds.3),
            rows,
            cols,
            &uplift_segs,
            &uplift_peaks,
            &zero_n,
            &zero_n,
            (r0_up, r0_up * 1.15, r0_up * 0.45),
            (0.14 + 0.45 * age, 0.0),
            &mut uplift_s,
            &mut uplift_rh,
        );
    }

    // Signed relief is shifted above 0 around a neutral datum `datum = 1.25` during stream-power
    // and talus relaxation so inner crater walls and ejecta flanks incise radial gullies cleanly!
    let datum = 1.25_f64;
    let mut h_work = vec![datum; n];
    let mut r_hard = vec![0.24_f64; n];
    let mut collapse_w = vec![0.0_f32; n];
    let mut env_fade = vec![0.0_f64; n];

    let (rim_gain, depth_gain, ejecta_gain) = match crater_form {
        CraterForm::FreshEjecta => (
            0.48 * lerp(1.0, 0.65, age),
            0.58 * (1.0 - 0.70 * fill_u),
            0.25 * lerp(1.0, 0.25, age),
        ),
        CraterForm::TerracedComplex => (
            0.46 * lerp(1.0, 0.60, age),
            0.35 * (1.0 - 0.68 * fill_u),
            0.17 * lerp(1.0, 0.20, age),
        ),
        CraterForm::PeakRingBasin => (
            0.44 * lerp(1.0, 0.58, age),
            0.31 * (1.0 - 0.65 * fill_u),
            0.15 * lerp(1.0, 0.18, age),
        ),
        CraterForm::ErodedAstrobleme => (
            0.34 * lerp(0.88, 0.46, age),
            0.18 * (1.0 - 0.75 * fill_u),
            0.03,
        ),
    };

    for r in 0..rows {
        let py = bounds.1 + r as f64 * step_m;
        for c in 0..cols {
            let px = bounds.0 + c as f64 * step_m;
            let idx = r * cols + c;
            let p = [px, py];
            let dx = px - f.center[0];
            let dy = py - f.center[1];
            let wx = world.sample(p, |q| warp_f.sample(q, step_m)) * 0.065;
            let wy =
                world.sample([p[0] + 970.0, p[1] - 530.0], |q| warp_f.sample(q, step_m)) * 0.065;
            let u = (dx * cos_o + dy * sin_o) / (r_rim * ecc) + wx;
            let v = (-dx * sin_o + dy * cos_o) / r_rim + wy;
            let rad_raw = u.hypot(v);
            if rad_raw > 1.92 {
                continue;
            }
            let theta = v.atan2(u);

            // Polygonal fault-faceted + slump-scalloped local rim radius R(theta)
            let poly = (n_facets * theta + facet_phase).cos();
            let mut bite_shift = 0.0_f64;
            for &(bite_az, bhw, bamp) in &bites {
                let da = ((theta - bite_az + PI).rem_euclid(2.0 * PI) - PI).abs();
                if da < bhw {
                    let s = 1.0 - (da / bhw).powi(2);
                    bite_shift = bite_shift.max(bamp * s * s);
                }
            }
            let r_theta = (1.0 + facet_amp * poly + bite_shift).max(0.75);
            let rn = rad_raw / r_theta;
            let outer_fade = 1.0 - smoothstep(1.55, 1.88, rn);
            if outer_fade <= 1e-4 {
                continue;
            }
            env_fade[idx] = outer_fade;

            let lith = world.sample(p, |q| lith_f.sample(q, step_m));
            let weath = world.sample(p, |q| weath_f.sample(q, step_m)).abs();

            // Seam-free 2D radial ballistic rays (evaluated on unit direction + compressed radius, zero atan2 seam!)
            let dir_x = u / rad_raw.max(1e-4);
            let dir_y = v / rad_raw.max(1e-4);
            let ray_q = [
                f.center[0] + dir_x * r_scale * 2.2 + 0.18 * dx,
                f.center[1] + dir_y * r_scale * 2.2 + 0.18 * dy,
            ];
            let ray_tex = world
                .sample(ray_q, |q| ray_f.sample(q, step_m))
                .clamp(0.0, 1.2);
            let hummock = world.sample(p, |q| {
                let cs = cells.sample(q);
                (1.0 - (cs.nearest / (0.38 * r_scale).max(10.0)).clamp(0.0, 1.0)).powf(1.5)
            });

            // Oblique Butterfly / Downrange Ejecta Asymmetry (+cos(theta) = downrange)
            let obliq_boost = 1.0 + 0.24 * (ecc - 1.0) * 3.0 * theta.cos();

            // 1. Raised Rim Crest + Continuous & Discontinuous Ballistic Ejecta Blanket
            let rim_bell = (-((rn - 1.0) / 0.115).powi(2)).exp();
            let ejecta_env = smoothstep(0.92, 1.04, rn) * (1.0 - smoothstep(1.12, 1.72, rn));
            let mut dh = rim_gain * rim_bell * (0.82 + 0.28 * ray_tex)
                + ejecta_gain * ejecta_env * obliq_boost * (0.45 + 0.42 * ray_tex + 0.30 * hummock);

            // 2. Interior Cavity Excavation & Generator-Specific Wall / Terrace / Floor / Uplift Anatomy
            let mut rh = 0.24 + 0.58 * rim_bell;
            match crater_form {
                CraterForm::FreshEjecta => {
                    // Uninterrupted parabolic simple-crater bowl + breccia lens floor
                    let in_bowl = 1.0 - smoothstep(0.0, 1.02, rn);
                    let bowl_prof = 1.0 - (rn / 1.02).min(1.0).powf(1.85);
                    dh -= depth_gain * bowl_prof * (0.94 + 0.08 * lith) * (1.0 + 0.15 * in_bowl);
                }
                CraterForm::TerracedComplex | CraterForm::PeakRingBasin => {
                    // Flat impact-melt / sediment floor + fish-scale arcuate listric slump terraces!
                    let r_floor = if crater_form == CraterForm::PeakRingBasin {
                        0.64
                    } else {
                        0.58
                    };
                    let wall_u = ((1.0 - rn) / (1.0 - r_floor)).clamp(0.0, 1.0);
                    let mut drop = smoothstep(0.0, 1.0, wall_u);
                    for &(rt, taz, tspan, tdrop) in &terraces {
                        let da = ((theta - taz + PI).rem_euclid(2.0 * PI) - PI).abs();
                        if da < tspan {
                            let arc_w = smoothstep(1.0, 0.55, da / tspan);
                            let bench_w = (-((rn - rt) / 0.055).powi(2)).exp();
                            drop = lerp(drop, tdrop, 0.72 * arc_w * bench_w);
                            rh = rh.max(0.68 * arc_w * bench_w);
                        }
                    }
                    let floor_rough = 0.035 * lith * smoothstep(r_floor + 0.06, r_floor - 0.08, rn);
                    dh -= depth_gain * drop - floor_rough;

                    // Craggy Central Peak or Ragged Peak-Ring Uplift emerging well above the flat crater floor
                    let up_gain = if crater_form == CraterForm::PeakRingBasin {
                        0.50 * lerp(1.0, 0.58, age)
                    } else {
                        0.56 * lerp(1.0, 0.60, age)
                    };
                    dh += up_gain * uplift_s[idx] * (0.82 + 0.28 * ray_tex);
                    rh = rh.max(0.90 * uplift_rh[idx]);
                }
                CraterForm::ErodedAstrobleme => {
                    // Ancient shock-hardened differential ring hills + shallow eroded basin
                    let shock_ring = (-((rn - 0.92) / 0.16).powi(2)).exp()
                        + 0.55 * (-((rn - 0.48) / 0.12).powi(2)).exp();
                    let ring_gaps = (0.42 + 0.65 * ray_tex + 0.35 * lith).clamp(0.0, 1.15);
                    dh = rim_gain * shock_ring * ring_gaps
                        - depth_gain * (1.0 - smoothstep(0.25, 0.96, rn));
                    rh = (0.22 + 0.72 * shock_ring * ring_gaps).clamp(0.12, 0.94);
                }
            }

            // 3. Downslope Drainage Rim-Breach Gorges slicing across the rim crest
            for &(braz, brhw, brdep) in &breaches {
                let da = ((theta - braz + PI).rem_euclid(2.0 * PI) - PI).abs();
                if da < brhw && rn > 0.45 && rn < 1.48 {
                    let lat = 1.0 - smoothstep(0.25, 1.0, da / brhw);
                    let rad_w = smoothstep(0.45, 0.75, rn) * (1.0 - smoothstep(1.22, 1.48, rn));
                    let cut = lat * rad_w * brdep;
                    let gorge_floor = -0.75 * depth_gain;
                    dh = lerp(dh, dh.min(gorge_floor), cut.clamp(0.0, 0.95));
                    rh *= 1.0 - 0.65 * cut;
                }
            }

            // 4. Optional Superposed Younger Rim Craterlet
            if let Some(([scx, scy], srad)) = sub_crater {
                let d_sub = ((u - scx).hypot(v - scy)) / srad;
                if d_sub < 1.45 {
                    let sub_rim = 0.16 * (-((d_sub - 1.0) / 0.18).powi(2)).exp();
                    let sub_bowl = 0.32
                        * (1.0 - d_sub.min(1.0).powf(1.8))
                        * (1.0 - smoothstep(0.85, 1.05, d_sub));
                    dh += sub_rim - sub_bowl;
                    rh = rh.max(0.75 * (-((d_sub - 1.0) / 0.18).powi(2)).exp());
                }
            }

            // Differential weathering on softer breccia/ejecta
            let w_loss = lerp(0.08, 0.32, age)
                * (0.7 + 0.3 * roughness.clamp(0.2, 1.2))
                * weath
                * (1.0 - rh);
            dh -= w_loss * dh.max(0.0);

            h_work[idx] = (datum + dh * outer_fade).max(0.05);
            r_hard[idx] = rh.clamp(0.08, 0.96);

            // Cavity override suppresses underlying mountain spines inside the crater bowl & inner rim!
            let cav_w = (1.0 - smoothstep(0.90, 1.14, rn))
                * lerp(
                    1.0,
                    0.55,
                    (crater_form == CraterForm::ErodedAstrobleme) as u8 as f64,
                );
            collapse_w[idx] = (cav_w * outer_fade).clamp(0.0, 1.0) as f32;
        }
    }

    let kappa = lerp(0.018, 0.056, age);
    let diff = lerp(0.012, 0.065, age);
    evolve_stream_power(&mut h_work, &r_hard, rows, cols, kappa, diff, 6, scratch);
    talus_relax(
        &mut h_work,
        &r_hard,
        rows,
        cols,
        0.016,
        4.2,
        0.34,
        6,
        scratch,
    );

    let mut h_blur = vec![datum; n];
    let mut blur_tmp = Vec::new();
    gaussian_blur_2d(&h_work, &mut h_blur, &mut blur_tmp, rows, cols, 0.28);

    let mut h_final = vec![0.0_f64; n];
    for r in 0..rows {
        let ey = (r.min(rows - 1 - r) as f64 / 4.0).clamp(0.0, 1.0);
        for c in 0..cols {
            let idx = r * cols + c;
            let ex = (c.min(cols - 1 - c) as f64 / 4.0).clamp(0.0, 1.0);
            let edge = smoothstep(0.0, 1.0, ex.min(ey)) * env_fade[idx];
            h_final[idx] = (h_blur[idx] - datum) * f.height * edge;
            collapse_w[idx] *= edge as f32;
        }
    }

    let coarse = build_coarse_band(&h_final, rows, cols, step_m, parent_resolved_m, scratch);
    Ok(Some(PhysicalPatch::new(
        bounds,
        cols,
        rows,
        h_final.into_iter().map(|v| v as f32).collect(),
        Some(collapse_w),
        coarse,
    )))
}
