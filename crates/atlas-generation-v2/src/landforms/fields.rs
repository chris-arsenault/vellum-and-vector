//! 3D physical patch and `atlas-chance` spatial-field evaluation for shaped geological landforms.
//!
//! Mountains (`Orogens`), Plateaus/Escarpments/Cuestas (`Escarpments`), and Volcanoes/Calderas
//! (`Volcanics`) precompute deterministic world-coordinate [`PhysicalPatch`] surfaces (base uplift,
//! draped/sapping structure, discrete summits & sagging cols, rock hardness `R` vs normalized
//! weathering `W`, MFD stream-power channel incision, hillslope diffusion, and angle-of-repose
//! talus aprons) at native map resolution for O(1) bicubic sampling. Impact craters (`Impacts`),
//! closed sedimentary `Basin`s, and `SummitPit` craters evaluate over precomputed [`FootprintZone`]
//! inward-distance fields.
use super::{
    crater_form::CraterForm,
    physical_grid::{GridScratch, PhysicalPatch},
    synthesizer::{
        synthesize_edifice_patch, synthesize_impact_patch, synthesize_orogen_patch,
        synthesize_platform_patch,
    },
    Form, Framework, Shape,
};
use crate::{
    chance::{Cellular, Chance, Fractal, FractalShape},
    continents::polygons,
    scale::WorldFrame,
    spatial::{intersects, mix, smooth, xy, LineIndex, Point},
};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id};
use rayon::prelude::*;
use std::sync::Arc;

/// Precomputed pure-Rust O(1) bilinear inward-distance field for a shaped 2D landform footprint,
/// eliminating per-pixel GEOS FFI and R-tree queries across millions of raster samples.
pub(crate) struct FootprintZone {
    bounds: Bounds,
    inv_dx: f64,
    inv_dy: f64,
    cols: usize,
    rows: usize,
    // hpc-exempt: compact 2D bilinear lookup table per shaped landform footprint.
    inward_m: Vec<f32>,
}

impl FootprintZone {
    #[allow(dead_code)]
    pub fn new(outline: &Geometry) -> Result<Option<Self>, String> {
        Self::new_in(outline, None)
    }

    pub fn new_in(outline: &Geometry, clip_window: Option<Bounds>) -> Result<Option<Self>, String> {
        let polys = polygons(outline)?;
        let mut segments: Vec<(Point, Point)> = Vec::new();
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for ring in polys.iter().flatten() {
            for w in ring.windows(2) {
                let a = xy(w[0]);
                let b = xy(w[1]);
                if (a[0] - b[0]).abs() + (a[1] - b[1]).abs() <= 1e-9 {
                    continue;
                }
                min_x = min_x.min(a[0]).min(b[0]);
                min_y = min_y.min(a[1]).min(b[1]);
                max_x = max_x.max(a[0]).max(b[0]);
                max_y = max_y.max(a[1]).max(b[1]);
                segments.push((a, b));
            }
        }
        if segments.is_empty() || !min_x.is_finite() || max_x <= min_x || max_y <= min_y {
            return Ok(None);
        }

        let (gx0, gy0, gx1, gy1) = match clip_window {
            Some(cw) => (
                min_x.max(cw.0),
                min_y.max(cw.1),
                max_x.min(cw.2),
                max_y.min(cw.3),
            ),
            None => (min_x, min_y, max_x, max_y),
        };
        if gx1 <= gx0 || gy1 <= gy0 {
            return Ok(None);
        }

        let w = (gx1 - gx0).max(1.);
        let h = (gy1 - gy0).max(1.);
        let max_dim = w.max(h);
        let target = 128.0_f64;
        let inner_cols = ((target * (w / max_dim)).round() as usize).clamp(32, 128);
        let inner_rows = ((target * (h / max_dim)).round() as usize).clamp(32, 128);
        let dx = (w / (inner_cols - 1) as f64).max(1e-3);
        let dy = (h / (inner_rows - 1) as f64).max(1e-3);
        let cols = inner_cols + 2;
        let rows = inner_rows + 2;
        let bounds = Bounds(
            gx0 - dx,
            gy0 - dy,
            gx0 - dx + (cols - 1) as f64 * dx,
            gy0 - dy + (rows - 1) as f64 * dy,
        );

        let boundary = LineIndex::new(segments.iter().copied().map(|(a, b)| (Id::NIL, a, b)));
        let mut inward_m = vec![0.0_f32; cols * rows];
        let mut x_ints: Vec<f64> = Vec::with_capacity(32);

        for r in 1..(rows - 1) {
            let y = bounds.1 + (r as f64 + 1e-7) * dy;
            x_ints.clear();
            for &(a, b) in &segments {
                if (a[1] <= y && b[1] > y) || (b[1] <= y && a[1] > y) {
                    x_ints.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                }
            }
            if x_ints.len() < 2 {
                continue;
            }
            x_ints.sort_by(f64::total_cmp);
            let mut k_idx = 0usize;
            let row_off = r * cols;
            for c in 1..(cols - 1) {
                let x = bounds.0 + c as f64 * dx;
                while k_idx < x_ints.len() && x_ints[k_idx] < x {
                    k_idx += 1;
                }
                if k_idx % 2 == 1 {
                    let dist = boundary.nearest([x, y]).map_or(0., |(_, d)| d);
                    inward_m[row_off + c] = dist as f32;
                }
            }
        }

        Ok(Some(Self {
            bounds,
            inv_dx: 1. / dx,
            inv_dy: 1. / dy,
            cols,
            rows,
            inward_m,
        }))
    }

    #[inline]
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    #[inline]
    pub fn inward(&self, p: Point) -> f64 {
        if p[0] <= self.bounds.0
            || p[0] >= self.bounds.2
            || p[1] <= self.bounds.1
            || p[1] >= self.bounds.3
        {
            return 0.;
        }
        let u = (p[0] - self.bounds.0) * self.inv_dx;
        let v = (p[1] - self.bounds.1) * self.inv_dy;
        let c = (u as usize).min(self.cols - 2);
        let r = (v as usize).min(self.rows - 2);
        let fx = u - c as f64;
        let fy = v - r as f64;
        let i0 = r * self.cols + c;
        let i1 = i0 + self.cols;
        let v00 = f64::from(self.inward_m[i0]);
        let v10 = f64::from(self.inward_m[i0 + 1]);
        let v01 = f64::from(self.inward_m[i1]);
        let v11 = f64::from(self.inward_m[i1 + 1]);
        let top = v00 + (v10 - v00) * fx;
        let bot = v01 + (v11 - v01) * fx;
        top + (bot - top) * fy
    }
}

/// Output of evaluating a platform/escarpment/basin landform at `p`.
pub(crate) struct PlatformEval {
    pub weight: f64,
    pub level: f64,
    pub fill: Option<f64>,
}

#[inline]
fn wrap_for_bounds(mut p: Point, b: Bounds, world: WorldFrame) -> Point {
    if world.width().is_some() {
        let mid_x = 0.5 * (b.0 + b.2);
        p[0] = mid_x + world.dx(p[0] - mid_x);
    }
    p
}

/// Prepared physical patches, footprint zones, and `atlas-chance` 3D fields for a map's
/// `Landforms`, shared across all pixel samples of an `elevation::Evaluator`.
pub(crate) struct LandformFields {
    world: WorldFrame,
    ridges: Fractal,
    fbm: Fractal,
    turbulence: Fractal,
    strata: Fractal,
    warp_x: Fractal,
    warp_y: Fractal,
    cells_coarse: Cellular,
    cells_mid: Cellular,
    cells_fine: Cellular,
    zones: Vec<Option<Arc<FootprintZone>>>,
    patches: Vec<Option<Arc<PhysicalPatch>>>,
}

impl LandformFields {
    #[expect(
        clippy::too_many_arguments,
        reason = "LandformFields precomputes physical relief patches for active landforms from kernel, seed, world coordinates, map frame, landforms, roughness, target grid spacing, and optional parent handoff floor"
    )]
    pub fn new(
        _k: &dyn SpatialKernel,
        seed: u64,
        world: WorldFrame,
        frame: Bounds,
        forms: &[Arc<Form>],
        roughness: f64,
        finest_m: f64,
        parent_resolved_m: Option<f64>,
    ) -> Result<Self, String> {
        let draw = Chance::for_seed(seed, "landform.3d.fields");
        let ridges = Fractal::new(draw.nth(1), 48_000., 14, 2., 0.76, FractalShape::Ridges)?;
        let fbm = Fractal::new(draw.nth(2), 56_000., 14, 2., 0.74, FractalShape::Fbm)?;
        let turbulence =
            Fractal::new(draw.nth(3), 36_000., 14, 2., 0.74, FractalShape::Turbulence)?;
        let strata = Fractal::new(draw.nth(4), 24_000., 13, 2., 0.78, FractalShape::Fbm)?;
        let warp_x = Fractal::new(draw.nth(5), 32_000., 12, 2., 0.72, FractalShape::Fbm)?;
        let warp_y = Fractal::new(draw.nth(6), 32_000., 12, 2., 0.72, FractalShape::Fbm)?;
        let cells_coarse = Cellular::new(draw.nth(8), 9_600.)?;
        let cells_mid = Cellular::new(draw.nth(9), 2_200.)?;
        let cells_fine = Cellular::new(draw.nth(10), 360.)?;

        let frame_span = (frame.2 - frame.0).max(frame.3 - frame.1);
        let pad = (finest_m * 24.0)
            .max(parent_resolved_m.unwrap_or(0.) * 1.6)
            .min(frame_span * 0.25)
            .max(finest_m * 4.0);
        let active_frame = Bounds(frame.0 - pad, frame.1 - pad, frame.2 + pad, frame.3 + pad);
        let full_wrap_x = world
            .width()
            .is_some_and(|ww| (frame.2 - frame.0) >= ww * 0.9);
        let zone_clip = (!full_wrap_x).then_some(active_frame);

        // Deduplicate periodic `in_chart` copies sharing the same `Form::id` so seam-crossing
        // features synthesize once on their canonical copy and share the exact same bicubic patch.
        let frame_mid_x = 0.5 * (frame.0 + frame.2);
        let mut canonical_by_id: std::collections::BTreeMap<Id, usize> =
            std::collections::BTreeMap::new();
        for (i, f) in forms.iter().enumerate() {
            if !intersects(f.support(), active_frame) {
                continue;
            }
            let sup = f.support();
            let dist = (0.5 * (sup.0 + sup.2) - frame_mid_x).abs();
            match canonical_by_id.get(&f.id) {
                None => {
                    canonical_by_id.insert(f.id, i);
                }
                Some(&prev) => {
                    let ps = forms[prev].support();
                    let prev_dist = (0.5 * (ps.0 + ps.2) - frame_mid_x).abs();
                    if dist < prev_dist {
                        canonical_by_id.insert(f.id, i);
                    }
                }
            }
        }
        let unique_indices: Vec<usize> = canonical_by_id.values().copied().collect();
        let synthesized: Vec<(Id, Option<Arc<FootprintZone>>, Option<Arc<PhysicalPatch>>)> =
            unique_indices
                .par_iter()
                .map_init(GridScratch::default, |scratch, &idx| {
                    let f = &forms[idx];
                    let outline_opt = match &f.framework {
                        Some(Framework::Platform { outline, .. })
                        | Some(Framework::Orogen { outline, .. }) => Some(outline),
                        Some(Framework::Edifice {
                            outline: Some(outline),
                            ..
                        })
                        | Some(Framework::Impact {
                            outline: Some(outline),
                            ..
                        }) => Some(outline),
                        _ => None,
                    };
                    let zone = match outline_opt {
                        Some(g) => FootprintZone::new_in(g, zone_clip)?.map(Arc::new),
                        None => None,
                    };

                    let patch = match &f.framework {
                        Some(Framework::Orogen {
                            form,
                            tilt,
                            branching,
                            stations,
                            ..
                        }) => synthesize_orogen_patch(
                            f,
                            (*form, *tilt, *branching),
                            stations,
                            world,
                            active_frame,
                            seed,
                            roughness,
                            finest_m,
                            parent_resolved_m,
                            scratch,
                        )?
                        .map(Arc::new),
                        Some(Framework::Platform {
                            shoulder,
                            tilt,
                            steps,
                            rim,
                            ..
                        }) if f.kind != Shape::Basin => synthesize_platform_patch(
                            f,
                            (*shoulder, *tilt, *steps, rim.map(|r| r.form)),
                            zone.as_deref(),
                            world,
                            active_frame,
                            seed,
                            roughness,
                            finest_m,
                            parent_resolved_m,
                            scratch,
                        )?
                        .map(Arc::new),
                        Some(Framework::Edifice {
                            form,
                            summit,
                            apron_bearing,
                            last_eruption_years,
                            ..
                        }) if f.kind != Shape::Crater => synthesize_edifice_patch(
                            f,
                            *form,
                            (*summit, *apron_bearing, *last_eruption_years),
                            world,
                            active_frame,
                            seed,
                            roughness,
                            finest_m,
                            parent_resolved_m,
                            scratch,
                        )?
                        .map(Arc::new),
                        Some(Framework::Impact {
                            crater_form,
                            fill,
                            complex,
                            preservation,
                            ..
                        }) => synthesize_impact_patch(
                            f,
                            *crater_form,
                            (*fill, *complex, *preservation),
                            world,
                            active_frame,
                            seed,
                            roughness,
                            finest_m,
                            parent_resolved_m,
                            scratch,
                        )?
                        .map(Arc::new),
                        _ => None,
                    };

                    Ok((f.id, zone, patch))
                })
                .collect::<Result<Vec<_>, String>>()?;

        let mut by_id: std::collections::BTreeMap<
            Id,
            (Option<Arc<FootprintZone>>, Option<Arc<PhysicalPatch>>),
        > = std::collections::BTreeMap::new();
        for (id, z, p) in synthesized {
            by_id.insert(id, (z, p));
        }
        let mut zones = Vec::with_capacity(forms.len());
        let mut patches = Vec::with_capacity(forms.len());
        for f in forms {
            if intersects(f.support(), active_frame) {
                if let Some((z, p)) = by_id.get(&f.id) {
                    zones.push(z.clone());
                    patches.push(p.clone());
                    continue;
                }
            }
            zones.push(None);
            patches.push(None);
        }

        Ok(Self {
            world,
            ridges,
            fbm,
            turbulence,
            strata,
            warp_x,
            warp_y,
            cells_coarse,
            cells_mid,
            cells_fine,
            zones,
            patches,
        })
    }

    pub fn has_platform(&self, idx: usize, f: &Form) -> bool {
        matches!(f.framework, Some(Framework::Platform { .. }))
            && (self.patches.get(idx).and_then(Option::as_ref).is_some()
                || self.zones.get(idx).and_then(Option::as_ref).is_some())
    }

    #[inline]
    pub fn has_patch(&self, idx: usize) -> bool {
        self.patches.get(idx).and_then(Option::as_ref).is_some()
    }

    #[inline]
    pub fn evaluate_local_residual(&self, idx: usize, p: Point) -> f64 {
        self.patches
            .get(idx)
            .and_then(Option::as_deref)
            .map_or(0.0, |patch| {
                patch.sample_local_residual(wrap_for_bounds(p, patch.bounds, self.world))
            })
    }

    #[inline]
    pub fn evaluate_collapse_weight(&self, idx: usize, p: Point) -> f64 {
        self.patches
            .get(idx)
            .and_then(Option::as_deref)
            .map_or(0.0, |patch| {
                patch.sample_weight(wrap_for_bounds(p, patch.bounds, self.world))
            })
    }

    fn warped(&self, world: WorldFrame, p: Point, scale_m: f64, fidelity: f64) -> Point {
        let amp = (scale_m * 0.16).max(fidelity * 0.5);
        let wx = world.sample(p, |q| self.warp_x.sample(q, fidelity));
        let wy = world.sample(p, |q| self.warp_y.sample(q, fidelity));
        [p[0] + amp * wx * 2.4, p[1] + amp * wy * 2.4]
    }

    fn cell_divide(&self, world: WorldFrame, p: Point, width_m: f64, fidelity: f64) -> f64 {
        let (cell, spacing) = if width_m > 12_000. && fidelity > 550. {
            (&self.cells_coarse, 9_600.)
        } else if width_m > 1_800. && fidelity > 95. {
            (&self.cells_mid, 2_200.)
        } else {
            (&self.cells_fine, 360.)
        };
        let fade = smooth((spacing / (3.4 * fidelity.max(1.)) - 0.5).clamp(0., 1.));
        if fade <= 0. {
            return 0.;
        }
        let scale_share = (spacing / width_m.max(spacing)).sqrt().clamp(0.16, 1.0);
        let border = world.sample(p, |q| {
            let warp_fid = (spacing * 0.28).max(fidelity);
            let wx = self.warp_x.sample(q, warp_fid);
            let wy = self.warp_y.sample(q, warp_fid);
            let qw = [
                q[0] + 0.44 * spacing * wx * 2.4,
                q[1] + 0.44 * spacing * wy * 2.4,
            ];
            let c = cell.sample(qw);
            smooth((1. - ((c.second - c.nearest) / (spacing * 0.38)).clamp(0., 1.)).clamp(0., 1.))
        });
        fade * scale_share * border
    }

    /// Evaluate a platform, plateau, escarpment, cuesta, mesa, outcrop, or sedimentary basin.
    pub fn evaluate_platform(
        &self,
        idx: usize,
        f: &Form,
        world: WorldFrame,
        p: Point,
        base: f64,
        fidelity: f64,
    ) -> Result<Option<PlatformEval>, String> {
        if let Some(patch) = self.patches.get(idx).and_then(Option::as_deref) {
            let qp = wrap_for_bounds(p, patch.bounds, world);
            let dh = patch.sample_height(qp);
            let w = patch
                .sample_weight(qp)
                .max(smooth((dh / 24.0).clamp(0.0, 1.0)));
            if w <= 1e-4 && dh <= 1e-3 {
                return Ok(None);
            }
            return Ok(Some(PlatformEval {
                weight: w,
                level: base + dh,
                fill: None,
            }));
        }

        let Some(Framework::Platform {
            shoulder,
            tilt,
            fill_metres,
            ..
        }) = &f.framework
        else {
            return Ok(None);
        };
        let Some(zone) = self.zones.get(idx).and_then(Option::as_deref) else {
            return Ok(None);
        };
        let qz = wrap_for_bounds(p, zone.bounds(), world);
        let inward = zone.inward(qz);
        if inward <= 0. {
            return Ok(None);
        }

        let q = self.warped(world, p, shoulder.max(40.), fidelity);
        let wall_turb = world.sample(q, |x| self.turbulence.sample(x, fidelity));
        let bed_field = world.sample(q, |x| self.strata.sample(x, fidelity));
        let local_shoulder = (shoulder * (0.72 + 0.68 * (wall_turb + 0.5)))
            .max(fidelity * 0.8)
            .max(2.);
        let rim_offset = local_shoulder * (0.10 + 0.14 * wall_turb.abs());
        let w = smooth((inward - rim_offset) / (local_shoulder * 0.68).max(1.));
        if w <= 0. {
            return Ok(None);
        }

        let (s, c) = f.bearing.sin_cos();
        let (dx, dy) = (p[0] - f.center[0], p[1] - f.center[1]);
        let along = (dx * c + dy * s) / f.length.max(1.);
        let dip_grade = tilt * along.clamp(-2., 2.) * f.height;
        let floor = 36. + dip_grade.abs() * 0.25 + (f.height * 0.02).min(8.) * bed_field;
        let target = mix(base, floor, w);
        Ok(Some(PlatformEval {
            weight: w,
            level: target,
            fill: (f.kind == Shape::Basin).then_some(*fill_metres),
        }))
    }

    /// Evaluate signed 3D relief (`> 0` uplift, `< 0` trench/pit/crater excavation) for
    /// `Orogen`, `Edifice`, `Impact`, or author-drawn `Form`s.
    pub fn evaluate_relief(
        &self,
        idx: usize,
        f: &Form,
        spine: &LineIndex,
        world: WorldFrame,
        p: Point,
        fidelity: f64,
    ) -> Result<f64, String> {
        if let Some(patch) = self.patches.get(idx).and_then(Option::as_deref) {
            return Ok(patch.sample_height(wrap_for_bounds(p, patch.bounds, world)));
        }
        let zone = self.zones.get(idx).and_then(Option::as_deref);
        match &f.framework {
            Some(Framework::Edifice { .. }) if f.kind == Shape::Crater => {
                let Some(z) = zone else {
                    return Ok(f.sample_profile(p, spine, fidelity));
                };
                let inward = z.inward(wrap_for_bounds(p, z.bounds(), world));
                if inward <= 0. {
                    return Ok(0.);
                }
                let r_ref = (0.5 * f.width.min(f.length)).max(10.);
                let u = (inward / r_ref).clamp(0., 1.35);
                let q = self.warped(world, p, r_ref * 0.35, fidelity);
                let fbm_f = world.sample(q, |x| self.fbm.sample(x, fidelity));
                let cells = self.cell_divide(world, q, r_ref, fidelity);
                let pit_floor =
                    smooth((u / 0.42).clamp(0., 1.)) * (0.78 + 0.24 * fbm_f + 0.18 * cells);
                Ok(-f.height * pit_floor)
            }
            Some(Framework::Impact {
                crater_form,
                fill,
                complex,
                preservation,
                ..
            }) => self.evaluate_impact(
                f,
                *crater_form,
                (*fill, *complex, *preservation),
                zone,
                world,
                p,
                fidelity,
            ),
            _ => Ok(f.sample_profile(p, spine, fidelity)),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Impact 3D field evaluator reads form, CraterForm profile, impact parameters, prepared footprint zone, world coordinates, point, and sampling fidelity"
    )]
    fn evaluate_impact(
        &self,
        f: &Form,
        cf: Option<CraterForm>,
        (fill, complex, preservation): (f64, bool, f64),
        zone: Option<&FootprintZone>,
        world: WorldFrame,
        p: Point,
        fidelity: f64,
    ) -> Result<f64, String> {
        let inward = match zone {
            Some(z) => {
                let d = z.inward(wrap_for_bounds(p, z.bounds(), world));
                if d <= 0. {
                    return Ok(0.);
                }
                d
            }
            None => return Ok(f.sample_profile(p, &LineIndex::default(), fidelity)),
        };
        let r_ref = f.width.max(10.);
        let u = (inward / r_ref).clamp(0., 1.35);
        let q = self.warped(world, p, r_ref * 0.25, fidelity);
        let ridge_f = world.sample(q, |x| self.ridges.sample(x, fidelity));
        let fbm_f = world.sample(q, |x| self.fbm.sample(x, fidelity));
        let turb_f = world.sample(q, |x| self.turbulence.sample(x, fidelity));
        let cells = self.cell_divide(world, q, r_ref * 0.65, fidelity);

        let crater_form = cf.unwrap_or(if complex {
            CraterForm::TerracedComplex
        } else {
            CraterForm::FreshEjecta
        });

        let val = match crater_form {
            CraterForm::FreshEjecta => {
                let ejecta = smooth((u / 0.26).clamp(0., 1.))
                    * (1. - smooth(((u - 0.26) / 0.16).clamp(0., 1.)))
                    * (0.18 + 0.22 * turb_f.abs());
                let rim_peak = (1. - ((u - 0.34) / 0.11).abs().clamp(0., 1.)).powi(2)
                    * (0.48 + 0.34 * ridge_f)
                    * (0.45 + 0.55 * preservation);
                let bowl =
                    smooth(((u - 0.38) / 0.30).clamp(0., 1.)) * (1. - fill) * (0.86 + 0.16 * fbm_f);
                ejecta + rim_peak - bowl
            }
            CraterForm::TerracedComplex => {
                let rim_peak = (1. - ((u - 0.26) / 0.10).abs().clamp(0., 1.)).powi(2)
                    * (0.42 + 0.28 * ridge_f)
                    * (0.40 + 0.60 * preservation);
                let wall_band = smooth(((u - 0.26) / 0.14).clamp(0., 1.))
                    * (1. - smooth(((u - 0.56) / 0.14).clamp(0., 1.)));
                let slump_steps = wall_band * (0.22 * cells + 0.12 * turb_f);
                let floor_cut =
                    smooth(((u - 0.34) / 0.24).clamp(0., 1.)) * (1. - fill) * (0.72 + 0.12 * fbm_f);
                let central_uplift =
                    smooth(((u - 0.80) / 0.18).clamp(0., 1.)) * (0.34 + 0.26 * ridge_f);
                rim_peak + slump_steps + central_uplift - floor_cut
            }
            CraterForm::PeakRingBasin => {
                let rim_peak = (1. - ((u - 0.24) / 0.10).abs().clamp(0., 1.)).powi(2)
                    * (0.40 + 0.26 * ridge_f)
                    * (0.40 + 0.60 * preservation);
                let wall_band = smooth(((u - 0.24) / 0.14).clamp(0., 1.))
                    * (1. - smooth(((u - 0.52) / 0.14).clamp(0., 1.)));
                let slump_steps = wall_band * (0.20 * cells + 0.10 * turb_f);
                let floor_cut =
                    smooth(((u - 0.32) / 0.22).clamp(0., 1.)) * (1. - fill) * (0.64 + 0.10 * fbm_f);
                let peak_ring = (1. - ((u - 0.54) / 0.11).abs().clamp(0., 1.)).powi(2)
                    * (0.28 + 0.32 * ridge_f.max(0.));
                rim_peak + slump_steps + peak_ring - floor_cut
            }
            CraterForm::ErodedAstrobleme => {
                let gap_mask = (0.35 + 0.85 * ridge_f + 0.35 * fbm_f).clamp(0., 1.2);
                let ring_remnant = (1. - ((u - 0.30) / 0.16).abs().clamp(0., 1.))
                    * gap_mask
                    * (0.28 + 0.42 * preservation)
                    * (0.75 + 0.35 * cells);
                let shallow_basin = smooth(((u - 0.42) / 0.32).clamp(0., 1.)) * (1. - fill) * 0.36;
                ring_remnant - shallow_basin
            }
        };

        Ok(f.height * val)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        construction::Rim,
        edifice_form::{oval, EdificeForm},
        mountain_form::MountainForm,
        rim_form::RimForm,
        rims::corridor_ring,
        synthesizer::{build_draped_orogen_graph, MountainStyle, OrogenDims},
    };
    use super::*;
    use crate::spatial::Graph;
    use atlas_spatial::geometry::NativeGeos;

    fn close_ring(points: Vec<Point>) -> Geometry {
        let mut ring: Vec<atlas_map::Position> =
            points.into_iter().map(atlas_map::Position::XY).collect();
        if let Some(&first) = ring.first() {
            ring.push(first);
        }
        Geometry::Polygon {
            coordinates: vec![ring],
        }
    }

    #[test]
    fn physical_patches_sculpt_mountains_plateaus_cuestas_and_calderas() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(-70_000., -55_000., 70_000., 55_000.);
        let world = WorldFrame {
            bounds: Bounds(-500_000., -500_000., 500_000., 500_000.),
            geography: None,
        };
        let spine = vec![
            [-36_000., -2_000.],
            [-18_000., 3_200.],
            [0., -1_600.],
            [18_000., 2_800.],
            [36_000., 800.],
        ];

        // 1. Alpine mountain range + Submarine subduction trench
        let alp_id = Id::from_name("test-alpine");
        let alp_style = MountainStyle::from_orogen(
            Shape::Range,
            MountainForm::AlpineGlaciated,
            0.22,
            0.45,
            3,
            0.75,
        );
        let (alp_ridges, alp_stations) = build_draped_orogen_graph(
            alp_id,
            77,
            OrogenDims {
                center: [0., 0.],
                bearing: 0.04,
                half_len: 38_000.,
                half_wid: 16_000.,
                height_m: 2_800.,
            },
            &spine,
            alp_style,
            |_| Ok(true),
        )
        .unwrap();
        let alp_outline = close_ring(corridor_ring(&k, &spine, 16_000., 400.).unwrap().unwrap());
        let alp_bounds = k.bounds(&alp_outline).unwrap();
        let alpine = Arc::new(Form {
            framework: Some(Framework::Orogen {
                outline: alp_outline,
                bounds: alp_bounds,
                form: MountainForm::AlpineGlaciated,
                coarsest_m: 12_000.,
                tilt: 0.22,
                branching: 3,
                stations: alp_stations,
            }),
            id: alp_id,
            kind: Shape::Range,
            center: [0., 0.],
            bearing: 0.04,
            length: 38_000.,
            width: 16_000.,
            asymmetry: 0.45,
            height: 2_800.,
            ridges: alp_ridges,
            pinned: false,
        });

        let tr_id = Id::from_name("test-trench");
        let tr_outline = close_ring(corridor_ring(&k, &spine, 15_000., 400.).unwrap().unwrap());
        let tr_bounds = k.bounds(&tr_outline).unwrap();
        let trench = Arc::new(Form {
            framework: Some(Framework::Orogen {
                outline: tr_outline,
                bounds: tr_bounds,
                form: MountainForm::SubductionTrench,
                coarsest_m: 12_000.,
                tilt: 0.35,
                branching: 1,
                stations: std::collections::BTreeMap::new(),
            }),
            id: tr_id,
            kind: Shape::Trench,
            center: [0., 0.],
            bearing: 0.04,
            length: 40_000.,
            width: 15_000.,
            asymmetry: 0.45,
            height: 3_400.,
            ridges: Graph::drawn(tr_id, &spine, 1.).unwrap(),
            pinned: false,
        });

        // 2. Stepped Caprock Plateau + Dipping Cuesta
        let pl_outline = close_ring(oval([0., 0.], (22_000., 18_000.), 0.1, 400.));
        let pl_bounds = k.bounds(&pl_outline).unwrap();
        let plateau = Arc::new(Form {
            framework: Some(Framework::Platform {
                outline: pl_outline,
                bounds: pl_bounds,
                shoulder: 3_200.,
                tilt: 0.04,
                steps: 4.0,
                fill_metres: 0.,
                rim: Some(Rim {
                    form: RimForm::CanyonCut,
                    coarsest_m: 8_000.,
                }),
            }),
            id: Id::from_name("test-plateau"),
            kind: Shape::Plateau,
            center: [0., 0.],
            bearing: 0.1,
            length: 22_000.,
            width: 18_000.,
            asymmetry: 0.25,
            height: 1_100.,
            ridges: Graph::default(),
            pinned: false,
        });

        // 3. Scalloped Collapse Caldera (`width = 2 * radius_m` matching `sculpt_edifice_form`)
        let cal_outline = close_ring(oval([0., 0.], (14_000., 13_000.), 0.0, 350.));
        let cal_bounds = k.bounds(&cal_outline).unwrap();
        let caldera = Arc::new(Form {
            framework: Some(Framework::Edifice {
                outline: Some(cal_outline),
                bounds: Some(cal_bounds),
                form: Some(EdificeForm::CollapseScalloped),
                coarsest_m: 6_000.,
                summit: 0.34,
                apron_bearing: 0.5,
                last_eruption_years: 25_000.,
            }),
            id: Id::from_name("test-caldera"),
            kind: Shape::Caldera,
            center: [0., 0.],
            bearing: 0.0,
            length: 28_000.,
            width: 26_000.,
            asymmetry: 0.2,
            height: 1_800.,
            ridges: Graph::default(),
            pinned: false,
        });

        let forms = vec![
            alpine.clone(),
            trench.clone(),
            plateau.clone(),
            caldera.clone(),
        ];
        let fields =
            LandformFields::new(&k, 77, world, frame, &forms, 0.72, 320., Some(1_600.)).unwrap();

        // Mountain has multi-peak alpine relief > 1,500 m AND deep incised valleys on its flanks
        let mut alp_max = 0.0_f64;
        for xi in -20..=20 {
            for yi in -8..=8 {
                let h = fields
                    .evaluate_relief(
                        0,
                        &alpine,
                        &alpine.ridge_index(),
                        world,
                        [xi as f64 * 1_500., yi as f64 * 1_500.],
                        320.,
                    )
                    .unwrap();
                alp_max = alp_max.max(h);
            }
        }
        assert!(
            alp_max > 1_600.,
            "expected crisp alpine peak > 1600 m, got {alp_max}"
        );

        // Trench carves deep negative bathymetry
        let trench_floor = fields
            .evaluate_relief(
                1,
                &trench,
                &trench.ridge_index(),
                world,
                [0., -2_000.],
                320.,
            )
            .unwrap();
        assert!(
            trench_floor < -800.,
            "expected negative trench foredeep, got {trench_floor}"
        );

        // Stepped plateau elevates interior tableland cleanly above base
        let plat_center = fields
            .evaluate_platform(2, &plateau, world, [0., 0.], 120., 320.)
            .unwrap()
            .expect("plateau interior should be active");
        assert!(
            plat_center.level > 650.,
            "expected elevated plateau tableland > 650 m, got {}",
            plat_center.level
        );

        // Collapse caldera rim stands substantially higher than its subsided interior floor!
        let mut rim_max = 0.0_f64;
        for k_ang in 0..16 {
            let a = (k_ang as f64 / 16.0) * std::f64::consts::TAU;
            for r_m in [4_000.0, 5_200.0, 6_400.0] {
                let h = fields
                    .evaluate_relief(
                        3,
                        &caldera,
                        &caldera.ridge_index(),
                        world,
                        [r_m * a.cos(), r_m * a.sin()],
                        320.,
                    )
                    .unwrap();
                rim_max = rim_max.max(h);
            }
        }
        let floor_h = fields
            .evaluate_relief(
                3,
                &caldera,
                &caldera.ridge_index(),
                world,
                [-1_800., 900.],
                320.,
            )
            .unwrap();
        assert!(
            rim_max > floor_h + 250.,
            "expected caldera rim ({rim_max:.1} m) well above subsided floor ({floor_h:.1} m)"
        );
    }

    #[test]
    fn multi_generator_impact_patches_build_simple_bowls_central_peaks_and_cavity_overrides() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(-45_000., -45_000., 45_000., 45_000.);
        let world = WorldFrame {
            bounds: Bounds(-500_000., -500_000., 500_000., 500_000.),
            geography: None,
        };
        let make_crater = |name: &str, cf: CraterForm, r_m: f64, h_m: f64, complex: bool| {
            let outline = close_ring(oval([0., 0.], (r_m, r_m), 0.15, 250.));
            let bounds = k.bounds(&outline).unwrap();
            Arc::new(Form {
                framework: Some(Framework::Impact {
                    outline: Some(outline),
                    bounds: Some(bounds),
                    crater_form: Some(cf),
                    coarsest_m: r_m * 0.5,
                    fill: 0.15,
                    complex,
                    preservation: 0.82,
                }),
                id: Id::from_name(name),
                kind: Shape::Crater,
                center: [0., 0.],
                bearing: 0.15,
                length: r_m,
                width: r_m,
                asymmetry: 0.16,
                height: h_m,
                ridges: Graph::default(),
                pinned: false,
            })
        };

        let simple = make_crater(
            "simple-crater",
            CraterForm::FreshEjecta,
            4_500.,
            680.,
            false,
        );
        let complex = make_crater(
            "complex-crater",
            CraterForm::TerracedComplex,
            18_000.,
            1_250.,
            true,
        );
        let forms = vec![simple.clone(), complex.clone()];
        let fields = LandformFields::new(&k, 91, world, frame, &forms, 0.70, 220., None).unwrap();

        // Simple crater excavates a deep central bowl below its raised rim and exports cavity override weight
        let simple_center = fields
            .evaluate_relief(0, &simple, &simple.ridge_index(), world, [0., 0.], 220.)
            .unwrap();
        let mut simple_rim = f64::NEG_INFINITY;
        for ang_i in 0..16 {
            let a = (ang_i as f64 / 16.0) * std::f64::consts::TAU;
            let h = fields
                .evaluate_relief(
                    0,
                    &simple,
                    &simple.ridge_index(),
                    world,
                    [4_500. * a.cos(), 4_500. * a.sin()],
                    220.,
                )
                .unwrap();
            simple_rim = simple_rim.max(h);
        }
        assert!(
            simple_center < -250. && simple_rim > 120.,
            "simple bowl center ({simple_center:.1} m) must excavate deeply below raised rim ({simple_rim:.1} m)"
        );
        assert!(
            fields.evaluate_collapse_weight(0, [0., 0.]) > 0.75,
            "impact cavity must export strong collapse override weight to suppress underlying mountain ridges"
        );

        // Terraced complex crater raises a central peak uplift clearly above its surrounding annular floor!
        let mut central_peak_max = f64::NEG_INFINITY;
        for dx in -4..=4 {
            for dy in -4..=4 {
                let h = fields
                    .evaluate_relief(
                        1,
                        &complex,
                        &complex.ridge_index(),
                        world,
                        [dx as f64 * 450., dy as f64 * 450.],
                        220.,
                    )
                    .unwrap();
                central_peak_max = central_peak_max.max(h);
            }
        }
        let mut moat_sum = 0.0;
        for ang_i in 0..16 {
            let a = (ang_i as f64 / 16.0) * std::f64::consts::TAU;
            moat_sum += fields
                .evaluate_relief(
                    1,
                    &complex,
                    &complex.ridge_index(),
                    world,
                    [8_200. * a.cos(), 8_200. * a.sin()],
                    220.,
                )
                .unwrap();
        }
        let moat_mean = moat_sum / 16.0;
        assert!(
            central_peak_max > moat_mean + 220.,
            "complex central peak ({central_peak_max:.1} m) must stand well above annular crater floor ({moat_mean:.1} m)"
        );
    }
}
