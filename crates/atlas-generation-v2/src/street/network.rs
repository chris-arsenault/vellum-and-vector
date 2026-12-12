//! Metric street-network geometry helpers: flat-array terrain/water/wind/orientation tensor
//! field, style-coupled directional axes, curved corridor traces, style-shaped open squares,
//! and flow-based street hierarchy sizing.

use super::*;
use crate::{
    chance::{Chance, Noise},
    forming::{self, Edge as FormEdge},
};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Compact flat-array metric terrain, slope, wetness, wind, water-tangent, and fixed-road
/// anchor field over the street selection bounds.
pub(super) struct StreetField {
    bounds: Bounds,
    cols: usize,
    rows: usize,
    step_m: f64,
    heights: Vec<f64>,
    grad_x: Vec<f64>,
    grad_y: Vec<f64>,
    wet_drag: Vec<f64>,
    wind_angle: Vec<f64>,
    wind_strength: Vec<f64>,
    water_angle: Vec<f64>,
    water_dist: Vec<f64>,
    anchor_angle: Vec<f64>,
    anchor_dist: Vec<f64>,
}

/// Parameters controlling the local directional tensor for one neighborhood.
pub(super) struct TensorContext<'a> {
    pub style: &'static StreetStyleFacts,
    pub focal: Point,
    pub base_angle: f64,
    pub effective_order: f64,
    pub curl: &'a Noise,
    pub zone: &'a Noise,
}

impl StreetField {
    pub(super) fn build(
        input: &StreetInputs<'_>,
        bounds: Bounds,
        anchors: &[(Point, Point)],
        waters: &[(Id, Geometry, f64)],
        seed: u64,
    ) -> Result<Self, String> {
        let span = (bounds.2 - bounds.0).hypot(bounds.3 - bounds.1).max(40.);
        let step_m = (span / 44.).clamp(10., 28.);
        let cols = (((bounds.2 - bounds.0) / step_m).ceil() as usize + 1).clamp(2, 64);
        let rows = (((bounds.3 - bounds.1) / step_m).ceil() as usize + 1).clamp(2, 64);
        let count = cols * rows;
        let mut heights = vec![0.; count];
        let mut grad_x = vec![0.; count];
        let mut grad_y = vec![0.; count];
        let mut wet_drag = vec![0.; count];
        let mut wind_angle = vec![0.; count];
        let mut wind_strength = vec![0.; count];
        let mut water_angle = vec![0.; count];
        let mut water_dist = vec![f64::INFINITY; count];
        let mut anchor_angle = vec![0.; count];
        let mut anchor_dist = vec![f64::INFINITY; count];
        let water_segs = collect_water_segments(input.urban.kernel, waters);
        let fallback_curl = Noise::new(
            Chance::for_seed(seed, "street base bearing"),
            (span * 0.45).max(90.),
            2,
        );
        for row in 0..rows {
            let y = bounds.1 + row as f64 * step_m;
            for col in 0..cols {
                let x = bounds.0 + col as f64 * step_m;
                let p = [x, y];
                let idx = row * cols + col;
                heights[idx] = (input.urban.height)(p)?;
                let ug = (input.urban.ground)(p)?;
                let sg = (input.ground)(p)?;
                wet_drag[idx] = (2.2 * ug.wetness
                    + 2.0 * ug.hazard.max(sg.hazard)
                    + 0.35 * ug.woodland.max(sg.woodland)
                    + (0.35 - ug.drainage).max(0.) * 1.4)
                    .clamp(0., 6.0);
                let ws = ug.wind[0].hypot(ug.wind[1]);
                wind_strength[idx] = ws;
                wind_angle[idx] = if ws > 1e-4 {
                    ug.wind[1].atan2(ug.wind[0])
                } else {
                    0.
                };
                if let Some((ang, dist)) = nearest_segment_angle(p, anchors) {
                    anchor_angle[idx] = ang;
                    anchor_dist[idx] = dist;
                } else {
                    anchor_angle[idx] = fallback_curl.signed(p) * PI;
                }
                if let Some((ang, dist)) = nearest_segment_angle(p, &water_segs) {
                    water_angle[idx] = ang;
                    water_dist[idx] = dist;
                }
            }
        }
        for row in 0..rows {
            for col in 0..cols {
                let idx = row * cols + col;
                grad_x[idx] = (heights[row * cols + (col + 1).min(cols - 1)]
                    - heights[row * cols + col.saturating_sub(1)])
                    / (2. * step_m);
                grad_y[idx] = (heights[(row + 1).min(rows - 1) * cols + col]
                    - heights[row.saturating_sub(1) * cols + col])
                    / (2. * step_m);
            }
        }
        Ok(Self {
            bounds,
            cols,
            rows,
            step_m,
            heights,
            grad_x,
            grad_y,
            wet_drag,
            wind_angle,
            wind_strength,
            water_angle,
            water_dist,
            anchor_angle,
            anchor_dist,
        })
    }

    fn grid_index(&self, p: Point) -> usize {
        let col = (((p[0] - self.bounds.0) / self.step_m).round() as isize)
            .clamp(0, self.cols as isize - 1) as usize;
        let row = (((p[1] - self.bounds.1) / self.step_m).round() as isize)
            .clamp(0, self.rows as isize - 1) as usize;
        row * self.cols + col
    }

    pub(super) fn drag_at(&self, p: Point) -> f64 {
        self.wet_drag[self.grid_index(p)]
    }

    pub(super) fn gradient_at(&self, p: Point) -> Point {
        let idx = self.grid_index(p);
        [self.grad_x[idx], self.grad_y[idx]]
    }

    pub(super) fn anchor_at(&self, p: Point) -> (f64, f64) {
        let idx = self.grid_index(p);
        (self.anchor_angle[idx], self.anchor_dist[idx])
    }

    pub(super) fn water_at(&self, p: Point) -> (f64, f64) {
        let idx = self.grid_index(p);
        (self.water_angle[idx], self.water_dist[idx])
    }

    pub(super) fn angle_at(&self, p: Point) -> f64 {
        let idx = self.grid_index(p);
        let slope = self.grad_x[idx].hypot(self.grad_y[idx]);
        let base = self.anchor_angle[idx];
        if slope > 0.08 {
            let contour = self.grad_y[idx].atan2(self.grad_x[idx]) + FRAC_PI_2;
            blend_angle_2(base, contour, ((slope - 0.08) / 0.12).clamp(0., 0.85))
        } else {
            base
        }
    }

    /// Measure mean terrain slope, waterfront proximity share, and wind strength across an
    /// area's dry cells so `resolve_street_style` can couple directly to real local geography.
    pub(super) fn site_signals(
        &self,
        k: &dyn SpatialKernel,
        geom: &Geometry,
    ) -> Result<SiteSignals, String> {
        let mask = k.prepare_area(geom)?;
        let Bounds(x0, y0, x1, y1) = k.bounds(geom)?;
        let c0 = (((x0 - self.bounds.0) / self.step_m).floor() as isize)
            .clamp(0, self.cols as isize - 1) as usize;
        let c1 = (((x1 - self.bounds.0) / self.step_m).ceil() as isize)
            .clamp(0, self.cols as isize - 1) as usize;
        let r0 = (((y0 - self.bounds.1) / self.step_m).floor() as isize)
            .clamp(0, self.rows as isize - 1) as usize;
        let r1 = (((y1 - self.bounds.1) / self.step_m).ceil() as isize)
            .clamp(0, self.rows as isize - 1) as usize;
        let mut count = 0usize;
        let mut slope_sum = 0.;
        let mut shore_hits = 0usize;
        let mut wind_sum = 0.;
        for row in r0..=r1 {
            let y = self.bounds.1 + row as f64 * self.step_m;
            for col in c0..=c1 {
                let x = self.bounds.0 + col as f64 * self.step_m;
                if !mask.covers(&pt([x, y]))? {
                    continue;
                }
                let idx = row * self.cols + col;
                if self.heights[idx] <= 0. {
                    continue;
                }
                count += 1;
                slope_sum += self.grad_x[idx].hypot(self.grad_y[idx]);
                if self.water_dist[idx] < 75. {
                    shore_hits += 1;
                }
                wind_sum += self.wind_strength[idx];
            }
        }
        if count == 0 {
            let c = xy(k.interior_position(geom)?);
            let idx = self.grid_index(c);
            return Ok(SiteSignals {
                mean_slope: self.grad_x[idx].hypot(self.grad_y[idx]),
                water_frontage: if self.water_dist[idx] < 75. { 0.4 } else { 0.0 },
                wind_strength: self.wind_strength[idx],
            });
        }
        let n = count as f64;
        Ok(SiteSignals {
            mean_slope: slope_sum / n,
            water_frontage: shore_hits as f64 / n,
            wind_strength: wind_sum / n,
        })
    }

    /// Evaluate the continuous local street orientation tensor `(major_angle, minor_angle)`
    /// at point `p` for one neighborhood's resolved [`StreetStyle`].
    pub(super) fn tensor_axes_at(&self, p: Point, ctx: &TensorContext<'_>) -> (f64, f64) {
        let idx = self.grid_index(p);
        let spec = ctx.style;
        let curl_drift = ctx.curl.signed(p) * 1.85 * (0.28 + 0.72 * (1. - ctx.effective_order));
        let zone_jump = if spec.phase_jump_rad > 1e-4 {
            (ctx.zone.signed(p) * 4.2).round() * spec.phase_jump_rad
        } else {
            0.0
        };
        let major = if spec.anisotropic {
            self.anisotropic_major_angle(idx, p, ctx, curl_drift)
        } else {
            self.isotropic_major_angle(idx, ctx, curl_drift)
        } + zone_jump;
        (major, major + FRAC_PI_2)
    }

    fn anisotropic_major_angle(
        &self,
        idx: usize,
        p: Point,
        ctx: &TensorContext<'_>,
        curl_drift: f64,
    ) -> f64 {
        let spec = ctx.style;
        let slope = self.grad_x[idx].hypot(self.grad_y[idx]);
        let contour = self.grad_y[idx].atan2(self.grad_x[idx]) + FRAC_PI_2;
        let anchor_w = (1. - self.anchor_dist[idx] / 260.).clamp(0., 1.0);
        let water_w = (1. - self.water_dist[idx] / 220.).clamp(0., 1.0);
        let mut sx = 0.0_f64;
        let mut sy = 0.0_f64;
        let mut add2 = |angle: f64, w: f64| {
            if w > 0. {
                sx += w * (2. * angle).cos();
                sy += w * (2. * angle).sin();
            }
        };
        let (dx, dy) = (p[0] - ctx.focal[0], p[1] - ctx.focal[1]);
        let r = dx.hypot(dy);
        if spec.radial_weight > 0. && r > 14. {
            add2(
                dy.atan2(dx) + FRAC_PI_2,
                spec.radial_weight * (r / 42.).clamp(0.35, 1.4),
            );
        }
        if spec.contour_weight > 0. && slope > 0.022 {
            add2(
                contour,
                spec.contour_weight * ((slope - 0.022) / 0.06).clamp(0.25, 1.8),
            );
        }
        if spec.water_weight > 0. && water_w > 0.02 {
            add2(
                self.water_angle[idx],
                spec.water_weight * (0.25 + 1.3 * water_w),
            );
        }
        let ax = if anchor_w > 0.1 {
            self.anchor_angle[idx]
        } else {
            ctx.base_angle
        };
        add2(ax, spec.axial_weight * (0.45 + 0.75 * anchor_w));
        add2(0.0, spec.compass_weight);
        add2(
            self.wind_angle[idx],
            spec.wind_weight * (self.wind_strength[idx] - 0.25).max(0.),
        );
        add2(ctx.base_angle + curl_drift, spec.curl_weight.max(0.05));
        if sx.hypot(sy) > 1e-6 {
            0.5 * sy.atan2(sx)
        } else {
            ctx.base_angle + curl_drift
        }
    }

    fn isotropic_major_angle(&self, idx: usize, ctx: &TensorContext<'_>, curl_drift: f64) -> f64 {
        let spec = ctx.style;
        let slope = self.grad_x[idx].hypot(self.grad_y[idx]);
        let contour = self.grad_y[idx].atan2(self.grad_x[idx]) + FRAC_PI_2;
        let anchor_w = (1. - self.anchor_dist[idx] / 260.).clamp(0., 1.0);
        let water_w = (1. - self.water_dist[idx] / 220.).clamp(0., 1.0);
        let mut sx = 0.0_f64;
        let mut sy = 0.0_f64;
        let mut add4 = |angle: f64, w: f64| {
            if w > 0. {
                sx += w * (4. * angle).cos();
                sy += w * (4. * angle).sin();
            }
        };
        let ax = if anchor_w > 0.1 {
            self.anchor_angle[idx]
        } else {
            ctx.base_angle
        };
        add4(ax, spec.axial_weight * (0.45 + 0.75 * anchor_w));
        add4(0.0, spec.compass_weight);
        add4(
            contour,
            spec.contour_weight * ((slope - 0.06) / 0.10).clamp(0., 1.5),
        );
        add4(self.water_angle[idx], spec.water_weight * water_w);
        add4(
            self.wind_angle[idx],
            spec.wind_weight * (self.wind_strength[idx] - 0.25).max(0.),
        );
        let curl_w = spec.curl_weight * (0.35 + 1.15 * (1. - ctx.effective_order));
        add4(ctx.base_angle + curl_drift, curl_w.max(0.04));
        if sx.hypot(sy) > 1e-6 {
            0.25 * sy.atan2(sx)
        } else {
            ctx.base_angle + curl_drift
        }
    }
}

fn collect_water_segments(
    k: &dyn SpatialKernel,
    waters: &[(Id, Geometry, f64)],
) -> Vec<(Point, Point)> {
    let mut segs = Vec::new();
    for (_, g, _) in waters {
        let boundary = match g {
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => {
                k.boundary(g).ok().flatten()
            }
            _ => Some(g.clone()),
        };
        let Some(b) = boundary else { continue };
        let mut lines = Vec::new();
        traces(&b, &mut lines);
        for line in lines {
            let stride = (line.len() / 48).max(1);
            let mut i = 0;
            while i + stride < line.len() {
                segs.push((line[i], line[i + stride]));
                i += stride;
            }
            if line.len() >= 2 && i < line.len() - 1 {
                segs.push((line[i], *line.last().unwrap()));
            }
        }
    }
    segs
}

fn nearest_segment_angle(p: Point, segs: &[(Point, Point)]) -> Option<(f64, f64)> {
    let mut best_d = f64::INFINITY;
    let mut best_angle = 0.0;
    for &(a, b) in segs {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len2 = dx * dx + dy * dy;
        if len2 < 4. {
            continue;
        }
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.);
        let proj = [a[0] + t * dx, a[1] + t * dy];
        let d = distance(p, proj);
        if d < best_d {
            best_d = d;
            best_angle = dy.atan2(dx);
        }
    }
    best_d.is_finite().then_some((best_angle, best_d))
}

/// Blend two undirected road bearings (modulo pi) cleanly.
fn blend_angle_2(a: f64, b: f64, t: f64) -> f64 {
    let x = (1. - t) * (2. * a).cos() + t * (2. * b).cos();
    let y = (1. - t) * (2. * a).sin() + t * (2. * b).sin();
    0.5 * y.atan2(x)
}

/// Pick the signed direction along an undirected axis `axis_angle` closest to `heading`.
pub(super) fn align_heading_to_axis(heading: f64, axis_angle: f64) -> f64 {
    let d1 = angle_diff(heading, axis_angle).abs();
    let d2 = angle_diff(heading, axis_angle + PI).abs();
    if d1 <= d2 {
        axis_angle
    } else {
        axis_angle + PI
    }
}

/// Blend two directed angles cleanly along the shortest arc.
pub(super) fn blend_directed(a: f64, b: f64, t: f64) -> f64 {
    a + t * angle_diff(a, b)
}

/// Signed shortest angular difference `b - a` in `[-PI, PI]`.
pub(super) fn angle_diff(a: f64, b: f64) -> f64 {
    let mut d = (b - a) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

/// Resample and locally curve a coarse regional approach entering a standalone street map,
/// pinning endpoints and water crossings while curving organically around local contours,
/// wetlands, and `atlas-chance` noise.
pub(super) fn curve_local_approach(
    input: &StreetInputs<'_>,
    piece: &[Point],
    waters: &[(Id, Geometry, f64)],
    order: f64,
    seed: u64,
) -> Result<Vec<Point>, String> {
    if piece.len() < 2 {
        return Ok(piece.to_vec());
    }
    let k = input.urban.kernel;
    let noise = Noise::new(Chance::for_seed(seed, "standalone approach curve"), 95., 3);
    let amp_share = (0.14 * (1. - 0.62 * order)).clamp(0.03, 0.15);
    let mut out = vec![piece[0]];
    for pair in piece.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let len = distance(a, b);
        if len < 34. {
            out.push(b);
            continue;
        }
        let steps = (len / 24.).round().clamp(2., 18.) as usize;
        let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let perp = [-dir[1], dir[0]];
        let max_pull = (len * amp_share).min(11.);
        for s in 1..steps {
            let t = s as f64 / steps as f64;
            let base = between(a, b, t);
            let near_water = waters
                .iter()
                .any(|(_, g, _)| k.distance(&pt(base), g).unwrap_or(99.) < 14.);
            if near_water {
                out.push(base);
                continue;
            }
            let env = (t * PI).sin();
            let h0 = (input.urban.height)(base)?;
            let hp = (input.urban.height)([base[0] + perp[0] * 14., base[1] + perp[1] * 14.])?;
            let hm = (input.urban.height)([base[0] - perp[0] * 14., base[1] - perp[1] * 14.])?;
            let g0 = (input.urban.ground)(base)?;
            let gp = (input.urban.ground)([base[0] + perp[0] * 14., base[1] + perp[1] * 14.])?;
            let gm = (input.urban.ground)([base[0] - perp[0] * 14., base[1] - perp[1] * 14.])?;
            let slope_push = ((hm - h0).abs() - (hp - h0).abs()).clamp(-3., 3.) * 1.5;
            let wet_push = (gm.wetness + gm.hazard - gp.wetness - gp.hazard) * 10.
                + (g0.wetness > 0.45) as u8 as f64 * (gm.wetness - gp.wetness) * 8.;
            let offset = (noise.signed(base) * 2.1 * max_pull + slope_push + wet_push)
                .clamp(-max_pull, max_pull)
                * env;
            let cand = [base[0] + perp[0] * offset, base[1] + perp[1] * offset];
            let keep = k.relation(input.urban.selection, &pt(cand), Predicate::Covers)?
                && (input.urban.height)(cand)? > 0.;
            out.push(if keep { cand } else { base });
        }
        out.push(b);
    }
    Ok(out)
}

/// Trace a curved, terrain- and ecology-guided polyline between two junction points.
/// Modulated by `order`, `curve_share`, and the resolved style's `meander_mult` so planned
/// formal avenues run crisp while organic webs and grove lanes weave visibly.
#[expect(
    clippy::too_many_arguments,
    reason = "Tracing a street corridor balances endpoints, terrain/ecology field, order, style meander, tier curvature, and chance"
)]
pub(super) fn curve_street_trace(
    a: Point,
    b: Point,
    field: &StreetField,
    order: f64,
    curve_share: f64,
    meander_mult: f64,
    bend_noise: &Noise,
    k: &dyn SpatialKernel,
    selection: &Geometry,
) -> Result<Vec<Point>, String> {
    let len = distance(a, b);
    if len < 14. {
        return Ok(vec![a, b]);
    }
    let steps = (len / 13.).round().clamp(2., 7.) as usize;
    let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
    let perp = [-dir[1], dir[0]];
    let organic = (1. - 0.90 * order).clamp(0.04, 1.);
    let max_lateral = (len * curve_share * 1.55 * meander_mult * organic)
        .min(len * 0.18)
        .clamp(0.25, 12.0);
    let raw_bow = (bend_noise.signed(between(a, b, 0.5)) * 3.8).clamp(-1., 1.);
    let min_arch = if meander_mult > 1.0 && order < 0.5 {
        0.32 * (1. - 2. * order)
    } else {
        0.0
    };
    let mid_bow = if raw_bow.abs() < min_arch {
        if raw_bow >= 0. {
            min_arch
        } else {
            -min_arch
        }
    } else {
        raw_bow
    };
    let mut pts = Vec::with_capacity(steps + 1);
    pts.push(a);
    for s in 1..steps {
        let t = s as f64 / steps as f64;
        let base = between(a, b, t);
        let env = (t * PI).sin();
        let grad = field.gradient_at(base);
        let along_grade = (grad[0] * dir[0] + grad[1] * dir[1]).abs();
        let cross_grade = grad[0] * perp[0] + grad[1] * perp[1];
        let switchback = if along_grade > 0.095 {
            let side = if cross_grade >= 0. { -1. } else { 1. };
            side * ((along_grade - 0.095) * 38.).min(max_lateral * 0.95)
        } else {
            0.
        };
        let drag_p = field.drag_at([base[0] + perp[0] * 10., base[1] + perp[1] * 10.]);
        let drag_m = field.drag_at([base[0] - perp[0] * 10., base[1] - perp[1] * 10.]);
        let eco_push = ((drag_m - drag_p) * 3.8).clamp(-max_lateral * 0.65, max_lateral * 0.65);
        let local_wave = (bend_noise.signed(base) * 3.2).clamp(-1., 1.);
        let n_push = (0.64 * mid_bow + 0.36 * local_wave) * max_lateral;
        let offset = (n_push + switchback + eco_push).clamp(-max_lateral, max_lateral) * env;
        let cand = [base[0] + perp[0] * offset, base[1] + perp[1] * offset];
        if k.relation(selection, &pt(cand), Predicate::Covers)? {
            pts.push(cand);
        } else {
            pts.push(base);
        }
    }
    pts.push(b);
    Ok(pts)
}

/// An open space (formal plaza, radial court, village green, grove clearing, or quay apron)
/// framed by streets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenSquare {
    pub id: Id,
    pub settlement: Id,
    pub district: Option<Id>,
    pub center: Point,
    pub geometry: Geometry,
    pub label: String,
    pub cause: String,
}

/// Candidate site fed into style-specific open-square formation.
pub(super) struct SquareCandidate {
    pub id: Id,
    pub settlement: Id,
    pub district: Option<Id>,
    pub center: Point,
    pub radius_m: f64,
    pub bearing: f64,
    pub form: SquareForm,
    pub priority: f64,
    pub label: String,
    pub cause: String,
}

pub(super) type FormedSquare = (OpenSquare, Vec<Point>);

/// Shape style-distinct open squares via `forming::halo`, clipped cleanly away from water
/// and obstacles, returning each accepted square and its perimeter ring points.
pub(super) fn build_convergence_squares(
    input: &StreetInputs<'_>,
    candidates: &[SquareCandidate],
    waters: &[(Id, Geometry, f64)],
    obstacle: Option<&Geometry>,
    seed: u64,
) -> Result<Vec<FormedSquare>, String> {
    let k = input.urban.kernel;
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| candidates[b].priority.total_cmp(&candidates[a].priority));
    let mut accepted: Vec<(OpenSquare, Vec<Point>)> = Vec::new();
    for idx in order {
        let cand = &candidates[idx];
        if !square_site_clear(input, cand, &accepted, waters, obstacle)? {
            continue;
        }
        let Some(poly) = shape_square_polygon(input, cand, waters, obstacle, seed)? else {
            continue;
        };
        if k.area(&poly)? < 200. {
            continue;
        }
        let ring = perimeter_ring_points(&poly, cand.radius_m, cand.form);
        if ring.len() < 4 {
            continue;
        }
        accepted.push((
            OpenSquare {
                id: cand.id,
                settlement: cand.settlement,
                district: cand.district,
                center: cand.center,
                geometry: poly,
                label: cand.label.clone(),
                cause: cand.cause.clone(),
            },
            ring,
        ));
    }
    Ok(accepted)
}

fn square_site_clear(
    input: &StreetInputs<'_>,
    cand: &SquareCandidate,
    accepted: &[(OpenSquare, Vec<Point>)],
    waters: &[(Id, Geometry, f64)],
    obstacle: Option<&Geometry>,
) -> Result<bool, String> {
    let k = input.urban.kernel;
    let min_sep = if cand.form == SquareForm::GroveClearing {
        (cand.radius_m * 3.4).max(95.)
    } else {
        (cand.radius_m * 4.8).max(135.)
    };
    if accepted
        .iter()
        .any(|(sq, _)| distance(sq.center, cand.center) < min_sep)
    {
        return Ok(false);
    }
    if (input.urban.height)(cand.center)? <= 0. || (input.urban.ground)(cand.center)?.hazard > 0.72
    {
        return Ok(false);
    }
    if obstacle
        .is_some_and(|mask| k.distance(&pt(cand.center), mask).unwrap_or(0.) < cand.radius_m * 0.55)
    {
        return Ok(false);
    }
    let water_pad = if cand.form == SquareForm::QuayApron {
        cand.radius_m * 0.20
    } else {
        cand.radius_m * 0.45
    };
    Ok(!waters
        .iter()
        .any(|(_, g, _)| k.distance(&pt(cand.center), g).unwrap_or(0.) < water_pad))
}

fn shape_square_polygon(
    input: &StreetInputs<'_>,
    cand: &SquareCandidate,
    waters: &[(Id, Geometry, f64)],
    obstacle: Option<&Geometry>,
    seed: u64,
) -> Result<Option<Geometry>, String> {
    let k = input.urban.kernel;
    let draw = Chance::for_seed(seed, "convergence square shape").about(&cand.id.to_bytes());
    let p1 = draw.unit([2., 3.]) * TAU;
    let p2 = draw.unit([4., 5.]) * TAU;
    let base_h = (input.urban.height)(cand.center)?;
    let r = cand.radius_m;
    let (aspect, pnorm, lobe2, lobe3, pull_share) = match cand.form {
        SquareForm::FormalRect => (1.28 + 0.25 * draw.unit([0., 1.]), 5.2, 0.02, 0.01, 0.04),
        SquareForm::RadialCircle => (1.03 + 0.05 * draw.unit([0., 1.]), 2.05, 0.03, 0.02, 0.05),
        SquareForm::QuayApron => (2.05 + 0.35 * draw.unit([0., 1.]), 4.4, 0.04, 0.02, 0.06),
        SquareForm::TerracePlaza => (1.85 + 0.30 * draw.unit([0., 1.]), 3.6, 0.06, 0.04, 0.10),
        SquareForm::IrregularGreen => (1.32 + 0.38 * draw.unit([0., 1.]), 2.2, 0.14, 0.11, 0.22),
        SquareForm::GroveClearing => (1.24 + 0.32 * draw.unit([0., 1.]), 2.0, 0.16, 0.14, 0.26),
        SquareForm::WidenedCrossroads => (1.42 + 0.35 * draw.unit([0., 1.]), 2.4, 0.10, 0.18, 0.16),
    };
    let reach = |dir: Point| -> f64 {
        let a = dir[1].atan2(dir[0]);
        let da = a - cand.bearing;
        let box_r = 1.0
            / ((da.cos().abs() / aspect).powf(pnorm) + (da.sin().abs() * aspect).powf(pnorm))
                .powf(1. / pnorm);
        let warp = 1.0 + lobe2 * (2. * da + p1).cos() + lobe3 * (3. * da + p2).sin();
        let probe = [cand.center[0] + dir[0] * r, cand.center[1] + dir[1] * r];
        let grade = (input.urban.height)(probe)
            .map(|h| ((h - base_h).abs() / r.max(1.)).min(1.))
            .unwrap_or(0.);
        (r * box_r * warp / (1. + 3.0 * grade)).clamp(r * 0.38, r * 1.65)
    };
    let edge = FormEdge {
        seed: seed ^ u64::from_le_bytes(cand.id.to_bytes()[..8].try_into().unwrap_or([0; 8])),
        purpose: "convergence square edge",
        pull_m: (r * pull_share).clamp(0.7, 6.5),
        scale_m: (r * 0.85).clamp(10., 40.),
        mesh_m: (r * 0.14).clamp(2.2, 5.5),
        detail: None,
    };
    let Some(mut g) = forming::halo(k, cand.center, &reach, &edge)? else {
        return Ok(None);
    };
    let Some(clipped) = k
        .overlay(&g, input.urban.selection, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };
    g = clipped;
    if let Some(mask) = obstacle {
        let Some(rest) = cut(k, g, mask)? else {
            return Ok(None);
        };
        g = rest;
    }
    for (_, w, _) in waters {
        let Some(rest) = cut(k, g, w)? else {
            return Ok(None);
        };
        g = rest;
    }
    Ok(parts(g)
        .into_iter()
        .max_by(|a, b| k.area(a).unwrap_or(0.).total_cmp(&k.area(b).unwrap_or(0.))))
}

/// Extract evenly spaced perimeter vertices along a square's exterior ring so framing streets
/// match the square's geometry (4-6 corners for formal/quay plazas, 6-10 for radial/greens).
fn perimeter_ring_points(poly: &Geometry, radius_m: f64, form: SquareForm) -> Vec<Point> {
    let exterior = match poly {
        Geometry::Polygon { coordinates } if !coordinates.is_empty() => &coordinates[0],
        _ => return vec![],
    };
    let pts: Vec<Point> = exterior.iter().copied().map(xy).collect();
    if pts.len() < 4 {
        return vec![];
    }
    let total = polyline_length(&pts);
    let (lo, hi) = match form {
        SquareForm::FormalRect | SquareForm::QuayApron | SquareForm::TerracePlaza => (4, 6),
        SquareForm::RadialCircle => (6, 8),
        _ => (5, 8),
    };
    let count = ((total / (radius_m * 0.88).clamp(13., 28.)).round() as usize).clamp(lo, hi);
    let mut ring = Vec::with_capacity(count);
    for i in 0..count {
        let target = total * (i as f64) / (count as f64);
        ring.push(point_along_polyline(&pts, target));
    }
    ring
}

pub(super) fn point_along_polyline(pts: &[Point], dist: f64) -> Point {
    let mut acc = 0.;
    for w in pts.windows(2) {
        let seg = distance(w[0], w[1]);
        if acc + seg >= dist && seg > 1e-6 {
            return between(w[0], w[1], ((dist - acc) / seg).clamp(0., 1.));
        }
        acc += seg;
    }
    *pts.last().unwrap_or(&[0., 0.])
}

/// Scale a regional `Place` in a standalone settlement down to a local building/compound
/// footprint (never copying raw world-scale blobs into `result.reserved`).
pub(super) fn scaled_standalone_place_footprint(
    place: &crate::civilization::Place,
    bearing: f64,
) -> Option<Geometry> {
    let spec = atlas_catalogue::Closed::item(place.kind);
    if spec.urban_role != crate::civilization::catalogues::places::UrbanPlaceRole::MajorWork {
        return None;
    }
    let area = spec.urban_area_m2.low.clamp(180., 2_200.);
    let aspect = 1.35;
    let hw = (area * aspect).sqrt() * 0.5;
    let hh = (area / aspect).sqrt() * 0.5;
    let c = bearing.cos();
    let s = bearing.sin();
    let rot = |[lx, ly]: Point| -> Position {
        Position::XY([
            place.center[0] + lx * c - ly * s,
            place.center[1] + lx * s + ly * c,
        ])
    };
    Some(Geometry::Polygon {
        coordinates: vec![vec![
            rot([-hw, -hh]),
            rot([hw, -hh]),
            rot([hw, hh]),
            rot([-hw, hh]),
            rot([-hw, -hh]),
        ]],
    })
}

/// Assign structural street tiers and metric widths from graph role, degree, resolved
/// `StreetStyle`, and urban/countryside position.
pub(super) fn size_network_hierarchy(
    k: &dyn SpatialKernel,
    links: &mut [Link],
    areas: &[Neighborhood],
    c: &StreetControls,
) -> Result<(), String> {
    if links.is_empty() {
        return Ok(());
    }
    let mut degree: BTreeMap<Id, usize> = BTreeMap::new();
    let mut principal_nodes: BTreeSet<Id> = BTreeSet::new();
    for l in links.iter() {
        *degree.entry(l.from_node).or_default() += 1;
        *degree.entry(l.to_node).or_default() += 1;
        if l.kind == StreetKind::Principal {
            principal_nodes.insert(l.from_node);
            principal_nodes.insert(l.to_node);
        }
    }
    let urban_areas: Vec<&Neighborhood> = areas.iter().filter(|a| a.farm.is_none()).collect();
    let urban_masks: Vec<_> = urban_areas
        .iter()
        .map(|a| k.prepare_area(&a.geometry))
        .collect::<Result<Vec<_>, _>>()?;
    for l in links.iter_mut() {
        if l.inherited || l.source.is_some() {
            continue;
        }
        let mid = point_along_polyline(&l.path, l.length_m() * 0.5);
        let owner = urban_masks
            .iter()
            .zip(&urban_areas)
            .find(|(m, _)| m.covers(&pt(mid)).unwrap_or(false))
            .map(|(_, a)| *a);
        let d_from = degree.get(&l.from_node).copied().unwrap_or(1);
        let d_to = degree.get(&l.to_node).copied().unwrap_or(1);
        let touches_principal =
            principal_nodes.contains(&l.from_node) || principal_nodes.contains(&l.to_node);
        l.kind = classify_link(l, owner, (d_from, d_to), touches_principal, c);
        let tier = atlas_catalogue::Closed::item(l.kind);
        let style_mult = if l.kind == StreetKind::Street {
            owner.map_or(1.0, |a| {
                atlas_catalogue::Closed::item(a.style).collector_width_mult
            })
        } else {
            1.0
        };
        let flow_boost = if l.kind == StreetKind::Street {
            1. + 0.05 * ((d_from + d_to).saturating_sub(4).min(4) as f64)
        } else {
            1.
        };
        l.width_m = (c.width_m * tier.width_share * style_mult * flow_boost).max(1.8);
    }
    Ok(())
}

fn classify_link(
    l: &Link,
    owner: Option<&Neighborhood>,
    (d_from, d_to): (usize, usize),
    touches_principal: bool,
    c: &StreetControls,
) -> StreetKind {
    let Some(area) = owner else {
        return StreetKind::Track;
    };
    if l.stairs {
        return StreetKind::Alley;
    }
    if l.kind == StreetKind::Track {
        return StreetKind::Track;
    }
    if l.kind == StreetKind::Alley {
        return StreetKind::Alley;
    }
    if l.kind == StreetKind::Street {
        return StreetKind::Street;
    }
    if touches_principal
        && d_from.max(d_to) >= 3
        && c.through_traffic >= 0.25
        && area.demand.density >= 0.35
    {
        return StreetKind::Street;
    }
    if (d_from <= 1 || d_to <= 1) && l.length_m() <= 36. && area.district.is_some() {
        return StreetKind::Alley;
    }
    if (d_from <= 1 || d_to <= 1) && area.district.is_none() && area.demand.density < 0.42 {
        return StreetKind::Track;
    }
    StreetKind::Lane
}
