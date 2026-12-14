//! 3D `atlas-chance` spatial-field relief evaluation for shaped geological landforms.
//!
//! Every geological family shapes its 2D footprint (`AreaMask` + boundary `LineIndex`) through
//! [`atlas_chance::profile::shape`] (`MOUNTAIN_FORMS`, `RIM_FORMS`, `EDIFICE_FORMS`,
//! `CRATER_FORMS`) and evaluates its 3D vertical relief from [`crate::chance`] spatial fields
//! (`Fractal`, `Gabor`, `Cellular`, `Noise`) conditioned on that shaped footprint and structural
//! spine, rolling off cleanly with sampling `fidelity`.
use super::{
    construction::wear, crater_form::CraterForm, edifice_form::EdificeForm,
    mountain_form::MountainForm, Form, Framework, Shape,
};
use crate::{
    chance::{Cellular, Chance, Fractal, FractalShape, Gabor, GaborControl},
    continents::polygons,
    scale::WorldFrame,
    spatial::{intersects, mix, smooth, xy, LineIndex, Point},
};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id};
use std::{collections::BTreeMap, sync::Arc};

fn smooth_max(a: f64, b: f64, k: f64) -> f64 {
    let h = (k - (a - b).abs()).max(0.) / k.max(1e-9);
    a.max(b) + h * h * k * 0.25
}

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
    pub fn new(outline: &Geometry) -> Result<Option<Self>, String> {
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

        let w = (max_x - min_x).max(1.);
        let h = (max_y - min_y).max(1.);
        let max_dim = w.max(h);
        let target = 96.0_f64;
        let inner_cols = ((target * (w / max_dim)).round() as usize).clamp(28, 96);
        let inner_rows = ((target * (h / max_dim)).round() as usize).clamp(28, 96);
        let dx = (w / (inner_cols - 1) as f64).max(1e-3);
        let dy = (h / (inner_rows - 1) as f64).max(1e-3);
        let cols = inner_cols + 2;
        let rows = inner_rows + 2;
        let bounds = Bounds(
            min_x - dx,
            min_y - dy,
            min_x - dx + (cols - 1) as f64 * dx,
            min_y - dy + (rows - 1) as f64 * dy,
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

/// Pre-constructed `atlas-chance` 3D spatial fields and prepared footprint zones for a map's
/// `Landforms`, shared across all pixel samples of an `elevation::Evaluator`.
pub(crate) struct LandformFields {
    ridges: Fractal,
    fbm: Fractal,
    turbulence: Fractal,
    strata: Fractal,
    warp_x: Fractal,
    warp_y: Fractal,
    intermittency: Fractal,
    cells_coarse: Cellular,
    cells_mid: Cellular,
    cells_fine: Cellular,
    zones: Vec<Option<FootprintZone>>,
    fold_gabors: BTreeMap<Id, (Gabor, f64)>,
}

impl LandformFields {
    pub fn new(
        _k: &dyn SpatialKernel,
        seed: u64,
        frame: Bounds,
        forms: &[Arc<Form>],
    ) -> Result<Self, String> {
        let draw = Chance::for_seed(seed, "landform.3d.fields");
        let ridges = Fractal::new(draw.nth(1), 48_000., 14, 2., 0.76, FractalShape::Ridges)?;
        let fbm = Fractal::new(draw.nth(2), 56_000., 14, 2., 0.74, FractalShape::Fbm)?;
        let turbulence =
            Fractal::new(draw.nth(3), 36_000., 14, 2., 0.74, FractalShape::Turbulence)?;
        let strata = Fractal::new(draw.nth(4), 24_000., 13, 2., 0.78, FractalShape::Fbm)?;
        let warp_x = Fractal::new(draw.nth(5), 32_000., 12, 2., 0.72, FractalShape::Fbm)?;
        let warp_y = Fractal::new(draw.nth(6), 32_000., 12, 2., 0.72, FractalShape::Fbm)?;
        let intermittency =
            Fractal::new(draw.nth(7), 28_000., 10, 2., 0.72, FractalShape::Fbm)?;
        let cells_coarse = Cellular::new(draw.nth(8), 9_600.)?;
        let cells_mid = Cellular::new(draw.nth(9), 2_200.)?;
        let cells_fine = Cellular::new(draw.nth(10), 360.)?;

        let pad = ((frame.2 - frame.0).max(frame.3 - frame.1) * 0.25).max(8_000.);
        let active_frame = Bounds(frame.0 - pad, frame.1 - pad, frame.2 + pad, frame.3 + pad);

        let mut zones = Vec::with_capacity(forms.len());
        let mut fold_gabors = BTreeMap::new();
        for f in forms {
            if !intersects(f.support(), active_frame) {
                zones.push(None);
                continue;
            }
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
                Some(g) => FootprintZone::new(g)?,
                None => None,
            };
            zones.push(zone);

            // Build strike-conditioned Gabor wave-packet field for FoldThrustBelt ranges
            // intersecting `frame`, giving interfering, plunging anticlinal ridges & synclines.
            if let Some(Framework::Orogen {
                bounds,
                form: MountainForm::FoldThrustBelt,
                ..
            }) = &f.framework
            {
                if intersects(*bounds, frame) {
                    if let Some(gabor_pair) = Self::build_fold_gabor(seed, f, *bounds, frame) {
                        fold_gabors.insert(f.id, gabor_pair);
                    }
                }
            }
        }

        Ok(Self {
            ridges,
            fbm,
            turbulence,
            strata,
            warp_x,
            warp_y,
            intermittency,
            cells_coarse,
            cells_mid,
            cells_fine,
            zones,
            fold_gabors,
        })
    }

    fn build_fold_gabor(
        seed: u64,
        f: &Form,
        form_bounds: Bounds,
        frame: Bounds,
    ) -> Option<(Gabor, f64)> {
        let clip = Bounds(
            form_bounds.0.max(frame.0 - f.width),
            form_bounds.1.max(frame.1 - f.width),
            form_bounds.2.min(frame.2 + f.width),
            form_bounds.3.min(frame.3 + f.width),
        );
        if clip.2 <= clip.0 || clip.3 <= clip.1 {
            return None;
        }
        let span_xy = (clip.2 - clip.0).max(clip.3 - clip.1);
        // Bound impulse count cleanly across scales while keeping 3-7 interfering folds across width.
        let sigma = (f.width * 0.24).max(span_xy / 42.).max(30.);
        let base_wavelength = sigma * 1.82;
        let density = 1.15 / (sigma * sigma);
        let pad = 2.5 * sigma;
        let window = Bounds(clip.0 - pad, clip.1 - pad, clip.2 + pad, clip.3 + pad);
        let edge_strikes: Vec<(Point, f64)> = f
            .ridges
            .edges
            .iter()
            .filter_map(|e| {
                let a = *f.ridges.nodes.get(&e.from)?;
                let b = *f.ridges.nodes.get(&e.to)?;
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                (dx.hypot(dy) > 1.).then_some(([0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])], dy.atan2(dx)))
            })
            .collect();
        let base_bearing = f.bearing;
        let draw = Chance::for_seed(seed, "orogen.fold.gabor").about(&f.id.to_bytes());
        let jitter = Chance::for_seed(seed, "orogen.fold.gabor.jitter").about(&f.id.to_bytes());
        let gabor = Gabor::window(draw, window, sigma, density, |p| {
            let local_strike = edge_strikes
                .iter()
                .min_by(|(pa, _), (pb, _)| {
                    let da = (pa[0] - p[0]).powi(2) + (pa[1] - p[1]).powi(2);
                    let db = (pb[0] - p[0]).powi(2) + (pb[1] - p[1]).powi(2);
                    da.total_cmp(&db)
                })
                .map_or(base_bearing, |&(_, strike)| strike);
            let q = [p[0] / sigma, p[1] / sigma];
            GaborControl {
                bearing: local_strike + std::f64::consts::FRAC_PI_2 + jitter.signed(q) * 0.18,
                amplitude: jitter.between([q[0], q[1] + 19.], [0.60, 1.28]),
                wavelength: base_wavelength * jitter.between([q[0] + 13., q[1]], [0.78, 1.30]),
            }
        })
        .ok()?;
        Some((gabor, base_wavelength))
    }

    pub fn has_platform(&self, idx: usize, f: &Form) -> bool {
        matches!(f.framework, Some(Framework::Platform { .. }))
            && self.zones.get(idx).and_then(Option::as_ref).is_some()
    }

    fn warped(&self, world: WorldFrame, p: Point, scale_m: f64, fidelity: f64) -> Point {
        let amp = (scale_m * 0.16).max(fidelity * 0.5);
        let wx = world.sample(p, |q| self.warp_x.sample(q, fidelity));
        let wy = world.sample(p, |q| self.warp_y.sample(q, fidelity));
        [p[0] + amp * wx * 2.4, p[1] + amp * wy * 2.4]
    }

    fn burst(&self, world: WorldFrame, p: Point, fidelity: f64) -> f64 {
        let s = world.sample(p, |q| self.intermittency.sample(q, fidelity.max(40.)));
        (2.1 * s).clamp(-0.75, 0.85).exp()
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
            let qw = [q[0] + 0.44 * spacing * wx * 2.4, q[1] + 0.44 * spacing * wy * 2.4];
            let c = cell.sample(qw);
            smooth((1. - ((c.second - c.nearest) / (spacing * 0.38)).clamp(0., 1.)).clamp(0., 1.))
        });
        fade * scale_share * border
    }

    /// Evaluate a `RIM_FORMS`-shaped platform, plateau, basin, escarpment, mesa, or outcrop
    /// using `atlas-chance` `Fractal` + `Warp` + `Cellular` spatial fields.
    pub fn evaluate_platform(
        &self,
        idx: usize,
        f: &Form,
        world: WorldFrame,
        p: Point,
        base: f64,
        fidelity: f64,
    ) -> Result<Option<PlatformEval>, String> {
        let Some(Framework::Platform {
            shoulder,
            tilt,
            steps,
            fill_metres,
            ..
        }) = &f.framework
        else {
            return Ok(None);
        };
        let Some(zone) = self.zones.get(idx).and_then(Option::as_ref) else {
            return Ok(None);
        };
        let inward = zone.inward(p);
        if inward <= 0. {
            return Ok(None);
        }

        let q = self.warped(world, p, shoulder.max(40.), fidelity);
        let wall_turb = world.sample(q, |x| self.turbulence.sample(x, fidelity));
        let bed_field = world.sample(q, |x| self.strata.sample(x, fidelity));
        let divide = self.cell_divide(world, q, f.width, fidelity);

        let (s, c) = f.bearing.sin_cos();
        let (dx, dy) = (p[0] - f.center[0], p[1] - f.center[1]);
        let along = (dx * c + dy * s) / f.length.max(1.);
        let across = (-dx * s + dy * c) / f.width.max(1.);

        // Asymmetric scarp vs dip-slope modulation for linear escarpments and cuestas:
        // one side rises as a steep cliff wall while the opposite side grades as a tilted dip slope.
        let linear_scarp = matches!(f.kind, Shape::Escarpment | Shape::Cuesta);
        let asym_shoulder = if linear_scarp {
            let side = (across * tilt.signum()).clamp(-1.2, 1.2);
            shoulder * (0.32 + 0.95 * smooth(0.5 - 0.45 * side))
        } else {
            *shoulder
        };
        // Modulate cliff-wall width & talus apron with spatial turbulence so walls form alcoves and buttresses.
        let local_shoulder =
            (asym_shoulder * (0.72 + 0.68 * (wall_turb + 0.5))).max(fidelity * 0.8).max(2.);
        let rim_offset = local_shoulder * (0.10 + 0.14 * wall_turb.abs());
        let mut w = smooth((inward - rim_offset) / (local_shoulder * 0.68).max(1.));
        if w <= 0. {
            return Ok(None);
        }

        // Spatial strata benches whose riser positions undulate with `bed_field` rather than
        // forming uniform Euclidean contour rings.
        if *steps > 1. {
            let phase = (w * steps + 0.28 * bed_field).max(0.);
            let bench = (phase.floor() + smooth(phase.fract().powf(1.7))) / steps;
            w = mix(w, bench.clamp(0., 1.), 0.46);
        }

        let dip_grade = if linear_scarp {
            -tilt.abs() * (0.5 + 0.5 * across * tilt.signum()).clamp(0., 1.4) * f.height * 0.58
        } else {
            tilt * along.clamp(-2., 2.) * f.height
        };
        // Rim cliff-zone cragginess tapers into a genuinely flat caprock tableland interior.
        let rim_zone = (1. - w).max(0.) * 4. * w;
        let cap_texture = f.height * rim_zone * (0.14 * bed_field + 0.08 * (divide - 0.35))
            + (f.height * 0.015).min(6.) * bed_field;

        let is_uplift = !matches!(f.kind, Shape::Basin);
        let floor = if matches!(f.kind, Shape::Plateau | Shape::LavaPlateau) {
            220. + f.height + dip_grade + cap_texture
        } else if is_uplift {
            base + f.height + dip_grade + cap_texture
        } else {
            36. + dip_grade.abs() * 0.25 + cap_texture * 0.35
        };
        let target = mix(base, floor, w);
        Ok(Some(PlatformEval {
            weight: w,
            level: target,
            fill: (f.kind == Shape::Basin).then_some(*fill_metres),
        }))
    }

    /// Evaluate signed 3D relief (`> 0` uplift, `< 0` trench/pit/crater excavation) for
    /// `Orogen`, `Edifice`, `Impact`, or author-drawn `Form`s using `atlas-chance` spatial fields.
    pub fn evaluate_relief(
        &self,
        idx: usize,
        f: &Form,
        spine: &LineIndex,
        world: WorldFrame,
        p: Point,
        fidelity: f64,
    ) -> Result<f64, String> {
        let zone = self.zones.get(idx).and_then(Option::as_ref);
        match &f.framework {
            Some(Framework::Orogen {
                form: mf,
                tilt,
                stations,
                ..
            }) => self.evaluate_orogen(f, *mf, *tilt, stations, zone, spine, world, p, fidelity),
            Some(Framework::Edifice {
                form: ef,
                summit,
                apron_bearing,
                last_eruption_years,
                ..
            }) => self.evaluate_edifice(
                f,
                *ef,
                (*summit, *apron_bearing, *last_eruption_years),
                zone,
                world,
                p,
                fidelity,
            ),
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
        reason = "Orogen 3D field evaluator reads form, MountainForm profile, cross-strike tilt, crest stations, prepared footprint zone, spine index, world coordinates, point, and sampling fidelity"
    )]
    fn evaluate_orogen(
        &self,
        f: &Form,
        mf: MountainForm,
        tilt: f64,
        stations: &BTreeMap<Id, [f64; 2]>,
        zone: Option<&FootprintZone>,
        spine: &LineIndex,
        world: WorldFrame,
        p: Point,
        fidelity: f64,
    ) -> Result<f64, String> {
        let inward = match zone {
            Some(z) => {
                let d = z.inward(p);
                if d <= 0. {
                    return Ok(0.);
                }
                d
            }
            None => 0.,
        };
        let hw = f.width.max(10.);
        let q = self.warped(world, p, hw * 0.28, fidelity);

        // Smooth footprint margin weight from the shaped `MOUNTAIN_FORMS` outline.
        let margin_span = (hw * 0.34).max(fidelity * 1.3).max(4.);
        let footprint_env = if zone.is_some() {
            smooth((inward / margin_span).clamp(0., 1.))
        } else {
            1.
        };

        let (base_flank_share, flank_exp) = match mf {
            MountainForm::AlpineGlaciated => (0.34, 1.82),
            MountainForm::CordilleranDissected => (0.38, 1.48),
            MountainForm::FaultBlockFront => (0.44, 1.30),
            MountainForm::FoldThrustBelt => (0.42, 1.08),
            MountainForm::WornMassif => (0.70, 0.82),
            MountainForm::SpreadingRidge => (0.50, 1.15),
            MountainForm::SubductionTrench => (0.64, 1.10),
        };

        let (station, spine_u, signed_across) = if !f.ridges.edges.is_empty() {
            let reach = hw * 1.65;
            let mut combined_s = 0.0_f64;
            let mut best_single = 0.0_f64;
            let mut best_u = 0.0_f64;
            let mut best_norm = 0.0_f64;
            for (edge, stored_st, width_share, d, t, normal, _) in
                spine.sections_with_ridge_meta(q, reach)
            {
                let [a, b] = stored_st
                    .or_else(|| stations.get(&edge).copied())
                    .unwrap_or([0.82, 0.76]);
                let st = mix(a, b, smooth(t)).max(0.06);
                let flank_scale = if mf == MountainForm::FaultBlockFront && tilt.abs() > 0.05 {
                    mix(0.42, 1.45, smooth(0.5 + (normal * tilt.signum()) / (hw * 0.40)))
                } else {
                    1.0
                };
                let branch_hw = (hw
                    * base_flank_share
                    * (0.36 + 0.64 * width_share.clamp(0.18, 1.15))
                    * flank_scale)
                    .max(fidelity * 1.15)
                    .max(4.);
                let prox = (1. - (d.abs() / branch_hw).clamp(0., 1.)).max(0.);
                if prox <= 0. {
                    continue;
                }
                let shaped = if mf == MountainForm::FoldThrustBelt || mf == MountainForm::WornMassif {
                    smooth(prox).powf(flank_exp)
                } else {
                    prox.powf(flank_exp)
                };
                let score = st * shaped;
                combined_s = smooth_max(combined_s, score, 0.065);
                if score > best_single {
                    best_single = score;
                    best_u = prox;
                    best_norm = normal / hw;
                }
            }
            if zone.is_none() && best_u <= 0. {
                return Ok(0.);
            }
            (combined_s + 0.045 * footprint_env, best_u, best_norm)
        } else {
            let (s, c) = f.bearing.sin_cos();
            let (dx, dy) = (q[0] - f.center[0], q[1] - f.center[1]);
            let along = (dx * c + dy * s) / f.length.max(1.);
            let across = (-dx * s + dy * c) / hw;
            let u = (1. - along.hypot(across)).clamp(0., 1.);
            (0.88 * smooth(u), u, across)
        };

        let env = footprint_env.clamp(0., 1.);
        if env <= 0. {
            return Ok(0.);
        }

        let ridge_f = world.sample(q, |x| self.ridges.sample(x, fidelity));
        let fbm_f = world.sample(q, |x| self.fbm.sample(x, fidelity));
        let turb_f = world.sample(q, |x| self.turbulence.sample(x, fidelity));
        let burst = self.burst(world, q, fidelity);
        let flank_band = (4. * spine_u * (1. - spine_u)).clamp(0., 1.);

        let field_val = match mf {
            MountainForm::AlpineGlaciated => {
                // Sharp knife-edge arêtes + deep glacial cirques/troughs between spurs + multi-octave couloirs.
                let divide = self.cell_divide(world, q, hw, fidelity);
                let couloir_cut = 0.28 * flank_band * (0.62 - ridge_f).max(0.);
                let crag = (0.74 + 0.48 * ridge_f + 0.18 * divide - couloir_cut)
                    * (0.82 + 0.22 * burst);
                env * (station * crag.max(0.08)).max(0.02 * env)
            }
            MountainForm::CordilleranDissected => {
                // Multi-order dendritic ridges + multi-octave V-gully incision on flanks, leaving valley floors carved deep.
                let gully_cut = 0.32 * flank_band * (0.64 - ridge_f).max(0.);
                let crest = (0.76 + 0.44 * ridge_f + 0.16 * fbm_f - gully_cut)
                    * (0.84 + 0.18 * burst);
                env * (station * crest.max(0.08)).max(0.02 * env)
            }
            MountainForm::FaultBlockFront => {
                // Asymmetric fault-scarp face on one flank and tilted dissected dip-slope on the other.
                let scarp_bias = (1. + 0.44 * (signed_across * tilt.signum()).tanh() * tilt.abs())
                    .clamp(0.48, 1.36);
                let gully_cut = 0.24 * flank_band * (0.58 - ridge_f).max(0.);
                let blocks = 0.72 + 0.44 * ridge_f + 0.18 * turb_f - gully_cut;
                env * station * scarp_bias * blocks.max(0.06)
            }
            MountainForm::FoldThrustBelt => {
                // Strike-aligned Gabor wave packets producing interfering, plunging anticlines
                // and breached synclinal valleys across the entire thrust belt footprint.
                let gabor_fold = self
                    .fold_gabors
                    .get(&f.id)
                    .and_then(|(g, wl)| {
                        let lo = (*wl / (2. * fidelity) - 0.6).clamp(0., 1.);
                        (lo > 0.).then(|| smooth(lo) * g.sample(q).unwrap_or(0.))
                    })
                    .unwrap_or_else(|| {
                        (signed_across * 5.2 + 2.4 * fbm_f).cos() * 0.45
                    });
                let fold_env = (footprint_env * (0.62 + 0.38 * smooth(spine_u))).clamp(0., 1.);
                let fold_station = station.max(0.68 * footprint_env);
                let anticline = (0.42 + 0.48 * gabor_fold + 0.26 * ridge_f + 0.14 * fbm_f).max(0.03);
                fold_station * fold_env * anticline
            }
            MountainForm::WornMassif => {
                // Rounded crystalline swell with residual cellular tors and gentle swells.
                let tors = self.cell_divide(world, q, hw, fidelity);
                let swell = 0.58 + 0.52 * fbm_f + 0.24 * tors;
                station * env * swell.max(0.06)
            }
            MountainForm::SpreadingRidge => {
                // Abyssal-hill faulted ridge flanks split by a median axial rift graben.
                let axial_trough = 0.38 * smooth((spine_u - 0.72) / 0.28);
                let abyssal_blocks = 0.62 + 0.58 * ridge_f + 0.22 * fbm_f - axial_trough;
                station * env * abyssal_blocks.max(0.05)
            }
            MountainForm::SubductionTrench => {
                // Deep asymmetric submarine trench depression (< 0) with outer flexural rise.
                let asymmetry_shift = (signed_across + 0.18).clamp(-1.2, 1.2);
                let outer_rise = 0.18 * smooth(1. - ((asymmetry_shift - 0.65) / 0.38).abs());
                let foredeep = (0.68 + 0.44 * turb_f + 0.22 * fbm_f.abs()) * env;
                return Ok(f.height * (outer_rise * footprint_env - foredeep));
            }
        };

        Ok(f.height * field_val)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Edifice 3D field evaluator reads form, EdificeForm profile, vent parameters, prepared footprint zone, world coordinates, point, and sampling fidelity"
    )]
    fn evaluate_edifice(
        &self,
        f: &Form,
        ef: Option<EdificeForm>,
        (summit, apron_bearing, last_eruption_years): (f64, f64, f64),
        zone: Option<&FootprintZone>,
        world: WorldFrame,
        p: Point,
        fidelity: f64,
    ) -> Result<f64, String> {
        let inward = match zone {
            Some(z) => {
                let d = z.inward(p);
                if d <= 0. {
                    return Ok(0.);
                }
                d
            }
            None => return Ok(f.sample_profile(p, &LineIndex::default(), fidelity)),
        };
        let r_ref = (0.5 * f.width.min(f.length)).max(10.);
        let u = (inward / r_ref).clamp(0., 1.35);
        let q = self.warped(world, p, r_ref * 0.35, fidelity);
        let ridge_f = world.sample(q, |x| self.ridges.sample(x, fidelity));
        let fbm_f = world.sample(q, |x| self.fbm.sample(x, fidelity));
        let turb_f = world.sample(q, |x| self.turbulence.sample(x, fidelity));
        let cells = self.cell_divide(world, q, r_ref, fidelity);
        let worn = wear(last_eruption_years);

        // Negative summit collapse pit (`Shape::Crater` inside `Volcanics`).
        if f.kind == Shape::Crater {
            let pit_floor = smooth((u / 0.42).clamp(0., 1.)) * (0.78 + 0.24 * fbm_f + 0.18 * cells);
            return Ok(-f.height * pit_floor);
        }

        let (dx, dy) = (p[0] - f.center[0], p[1] - f.center[1]);
        let dir = dy.atan2(dx);
        let outflow = (dir - apron_bearing).cos().max(0.).powi(2);

        let form = ef.unwrap_or(match f.kind {
            Shape::ShieldVolcano => EdificeForm::LobateShield,
            Shape::Caldera => EdificeForm::CollapseScalloped,
            Shape::CinderCone => EdificeForm::ScoriaCone,
            _ => EdificeForm::GulliedCone,
        });

        let profile = match form {
            EdificeForm::LobateShield => {
                // Broad convex basalt dome with stacked cellular flow-lobe benches and summit pit.
                let dome_env = smooth((u * 1.15).clamp(0., 1.)) * (0.82 + 0.18 * u.min(1.));
                let lobes = 1. + 0.14 * fbm_f + 0.09 * cells;
                let pit = 0.10 * smooth(((u - 0.84) / 0.14).clamp(0., 1.));
                (dome_env * lobes - pit).max(0.)
            }
            EdificeForm::GulliedCone => {
                // Steep ash-and-lava stratocone dissected by radial `Ridges` barrancos and crags.
                let rise = smooth((u * 0.95).clamp(0., 1.)) * (0.35 + 0.78 * u.min(1.15));
                let gullies = 1. + (0.22 + 0.24 * worn) * (ridge_f - 0.35) + 0.16 * turb_f;
                (1. - 0.34 * worn) * rise * gullies.max(0.25)
            }
            EdificeForm::CollapseScalloped => {
                // Raised scalloped caldera rim wall surrounding a collapsed interior floor.
                let rim_band = summit.clamp(0.28, 0.72);
                let outer_rise = smooth((u / rim_band).clamp(0., 1.));
                let collapse = smooth(((u - rim_band) / 0.18).clamp(0., 1.));
                let breach = 1. - 0.26 * outflow;
                let wall = outer_rise * (0.85 + 0.32 * ridge_f + 0.18 * cells) * breach;
                let hollow = collapse * (0.68 - 0.32 * worn) * (0.9 + 0.15 * fbm_f);
                (wall - hollow).max(-0.25)
            }
            EdificeForm::FissureRow => {
                // Elongate spatter rampart beaded by turbulent vent mounds along strike.
                let rampart = smooth((u * 1.25).clamp(0., 1.)) * (0.68 + 0.46 * turb_f + 0.28 * ridge_f);
                rampart.max(0.)
            }
            EdificeForm::ScoriaCone => {
                // Steep scoria cone with breached crater rim and outflow basalt apron.
                let cone = smooth((u * 1.1).clamp(0., 1.)) * (0.55 + 0.58 * u.min(1.))
                    * (0.88 + 0.24 * turb_f + 0.16 * ridge_f);
                let crater = 0.42 * (1. - 0.55 * outflow) * smooth(((u - 0.68) / 0.22).clamp(0., 1.));
                let apron = 0.18 * outflow * smooth((u * 2.4).clamp(0., 1.)) * (1. - 0.6 * u.min(1.));
                (cone + apron - crater).max(0.)
            }
        };

        Ok(f.height * profile)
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
                let d = z.inward(p);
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
                // Hummocky turbulent ejecta apron outside `u = 0.34`, sharp raised `Ridges` rim
                // near `u = 0.34`, and deep excavated bowl inside.
                let ejecta = smooth((u / 0.26).clamp(0., 1.))
                    * (1. - smooth(((u - 0.26) / 0.16).clamp(0., 1.)))
                    * (0.18 + 0.22 * turb_f.abs());
                let rim_peak = (1. - ((u - 0.34) / 0.11).abs().clamp(0., 1.)).powi(2)
                    * (0.48 + 0.34 * ridge_f)
                    * (0.45 + 0.55 * preservation);
                let bowl = smooth(((u - 0.38) / 0.30).clamp(0., 1.))
                    * (1. - fill)
                    * (0.86 + 0.16 * fbm_f);
                ejecta + rim_peak - bowl
            }
            CraterForm::TerracedComplex => {
                // Scalloped rim crest, cellular slump-terrace fault steps on the inner wall,
                // flat melt-sheet floor, and central rebound uplift.
                let rim_peak = (1. - ((u - 0.26) / 0.10).abs().clamp(0., 1.)).powi(2)
                    * (0.42 + 0.28 * ridge_f)
                    * (0.40 + 0.60 * preservation);
                let wall_band = smooth(((u - 0.26) / 0.14).clamp(0., 1.))
                    * (1. - smooth(((u - 0.56) / 0.14).clamp(0., 1.)));
                let slump_steps = wall_band * (0.22 * cells + 0.12 * turb_f);
                let floor_cut = smooth(((u - 0.34) / 0.24).clamp(0., 1.))
                    * (1. - fill)
                    * (0.72 + 0.12 * fbm_f);
                let central_uplift =
                    smooth(((u - 0.80) / 0.18).clamp(0., 1.)) * (0.34 + 0.26 * ridge_f);
                rim_peak + slump_steps + central_uplift - floor_cut
            }
            CraterForm::ErodedAstrobleme => {
                // Discontinuous breached ring remnants modulated by `Ridges` + `Cellular` gaps,
                // with a shallow sediment-filled interior basin.
                let gap_mask = (0.35 + 0.85 * ridge_f + 0.35 * fbm_f).clamp(0., 1.2);
                let ring_remnant = (1. - ((u - 0.30) / 0.16).abs().clamp(0., 1.))
                    * gap_mask
                    * (0.28 + 0.42 * preservation)
                    * (0.75 + 0.35 * cells);
                let shallow_basin =
                    smooth(((u - 0.42) / 0.32).clamp(0., 1.)) * (1. - fill) * 0.36;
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
        edifice_form::oval,
        orogens::{build_mountain_ridge_splines, OrogenDomain, OrogenForm},
        rim_form::RimForm,
        rims::{corridor_ring, shape_closed_ring},
    };
    use super::*;
    use crate::{figures::Figured, spatial::Graph};
    use atlas_catalogue::Closed;
    use atlas_gis::geometry::NativeGeos;
    use serde_json::json;

    #[test]
    fn fast_footprint_zones_and_3d_fields_sculpt_distinct_landforms() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(-65_000., -48_000., 65_000., 48_000.);
        let world = WorldFrame {
            bounds: Bounds(-500_000., -500_000., 500_000., 500_000.),
            geography: None,
        };
        let base_spine = vec![
            [-36_000., -2_000.],
            [-18_000., 3_200.],
            [0., -1_600.],
            [18_000., 2_800.],
            [36_000., 800.],
        ];

        let make_mountain = |mf: MountainForm, seed_off: u64| -> Arc<Form> {
            let (oform, shape, hl, hw, h, tilt) = match mf {
                MountainForm::AlpineGlaciated => {
                    (OrogenForm::Cordillera, Shape::Range, 36_000., 16_000., 2_600., 0.15)
                }
                MountainForm::CordilleranDissected => {
                    (OrogenForm::Cordillera, Shape::Range, 38_000., 16_500., 2_200., 0.12)
                }
                MountainForm::FaultBlockFront => {
                    (OrogenForm::FaultBlock, Shape::FaultBlocks, 36_000., 15_000., 1_900., 0.72)
                }
                MountainForm::FoldThrustBelt => {
                    (OrogenForm::FoldRidge, Shape::FoldBelt, 38_000., 18_000., 1_450., 0.18)
                }
                MountainForm::WornMassif => {
                    (OrogenForm::UplandDome, Shape::StructuralDome, 22_000., 20_000., 950., 0.05)
                }
                MountainForm::SpreadingRidge => {
                    (OrogenForm::SpreadingRidge, Shape::SpreadingRidge, 38_000., 16_000., 1_300., 0.)
                }
                MountainForm::SubductionTrench => {
                    (OrogenForm::SubductionTrench, Shape::Trench, 40_000., 15_000., 3_400., 0.35)
                }
            };
            let id = Id::from_name(&format!("swatch-{mf:?}"));
            let spine = if mf == MountainForm::WornMassif {
                vec![[0., 0.]]
            } else {
                base_spine.clone()
            };
            let dom = OrogenDomain {
                form: oform,
                profile: mf,
                shape,
                half_length_m: hl,
                half_width_m: hw,
                height_m: h,
                bearing_rad: 0.04,
                asymmetry: 0.45,
                wall_steepness: 0.75,
                flat_share: 0.12,
                tilt,
                steps: 2,
                spine: spine.clone(),
            };
            let finest_m = 420.;
            let coarsest_m = hw * 0.85;
            let base_ring = if spine.len() < 2 {
                oval([0., 0.], (hl, hw), 0.04, 210.)
            } else {
                corridor_ring(&k, &spine, hw, 210.).unwrap().unwrap()
            };
            let outline = shape_closed_ring(
                &base_ring,
                &mf.item().character(1.),
                77 + seed_off,
                id,
                0.04,
                (finest_m, coarsest_m),
                "swatch.mountain",
            );
            let bounds = k.bounds(&outline).unwrap();
            let (ridges, stations) =
                build_mountain_ridge_splines(id, 77 + seed_off, [0., 0.], &spine, &dom, |_| {
                    Ok(true)
                })
                .unwrap();
            Arc::new(Form {
                framework: Some(Framework::Orogen {
                    outline,
                    bounds,
                    form: mf,
                    coarsest_m,
                    tilt,
                    stations,
                }),
                id,
                kind: shape,
                center: [0., 0.],
                bearing: 0.04,
                length: hl,
                width: hw,
                asymmetry: 0.45,
                height: h,
                ridges,
                pinned: false,
            })
        };

        let alpine = make_mountain(MountainForm::AlpineGlaciated, 1);
        let trench = make_mountain(MountainForm::SubductionTrench, 7);
        let forms = vec![alpine.clone(), trench.clone()];
        let fields = LandformFields::new(&k, 77, frame, &forms).unwrap();
        let alpine_peak = fields
            .evaluate_relief(0, &alpine, &alpine.ridge_index(), world, [0., 0.], 250.)
            .unwrap();
        let trench_floor = fields
            .evaluate_relief(1, &trench, &trench.ridge_index(), world, [0., 3_000.], 250.)
            .unwrap();
        assert!(alpine_peak > 400., "expected positive alpine relief, got {alpine_peak}");
        assert!(trench_floor < -400., "expected negative trench foredeep, got {trench_floor}");

        if let Some(topo_path) = std::env::var_os("ATLAS_TOPO_OUT") {
            let long_spine = vec![
                [-105_000., -8_000.],
                [-72_000., 5_500.],
                [-36_000., 11_000.],
                [0., 2_500.],
                [38_000., -6_500.],
                [74_000., 3_500.],
                [106_000., 9_000.],
            ];
            let build_chain = |mf: MountainForm, seed_val: u64, h_m: f64| -> (Arc<Form>, Vec<Point>) {
                let id = Id::from_name(&format!("long-chain-{mf:?}"));
                let hl = 108_000.;
                let hw = 22_000.;
                let dom = OrogenDomain {
                    form: OrogenForm::Cordillera,
                    profile: mf,
                    shape: Shape::Range,
                    half_length_m: hl,
                    half_width_m: hw,
                    height_m: h_m,
                    bearing_rad: 0.06,
                    asymmetry: 0.45,
                    wall_steepness: 0.78,
                    flat_share: 0.06,
                    tilt: 0.15,
                    steps: 2,
                    spine: long_spine.clone(),
                };
                let ring = corridor_ring(&k, &long_spine, hw, 320.).unwrap().unwrap();
                let outline = shape_closed_ring(
                    &ring,
                    &mf.item().character(1.),
                    seed_val,
                    id,
                    0.06,
                    (500., hw * 0.85),
                    "topo.chain",
                );
                let bounds = k.bounds(&outline).unwrap();
                let (ridges, stations) = build_mountain_ridge_splines(
                    id,
                    seed_val,
                    [0., 0.],
                    &long_spine,
                    &dom,
                    |_| Ok(true),
                )
                .unwrap();
                // Reconstruct ordered main divide polyline from consecutive trunk nodes.
                let trunk_tag = match mf {
                    MountainForm::AlpineGlaciated => Id::v5(id, b"alpine-divide"),
                    _ => Id::v5(id, b"cordillera-trunk"),
                };
                let mut divide_pts = Vec::new();
                for idx in 0..40u64 {
                    let nid = Id::v5(trunk_tag, &idx.to_be_bytes());
                    if let Some(&pt) = ridges.nodes.get(&nid) {
                        divide_pts.push(pt);
                    }
                }
                (
                    Arc::new(Form {
                        framework: Some(Framework::Orogen {
                            outline,
                            bounds,
                            form: mf,
                            coarsest_m: hw * 0.85,
                            tilt: 0.15,
                            stations,
                        }),
                        id,
                        kind: Shape::Range,
                        center: [0., 0.],
                        bearing: 0.06,
                        length: hl,
                        width: hw,
                        asymmetry: 0.45,
                        height: h_m,
                        ridges,
                        pinned: false,
                    }),
                    divide_pts,
                )
            };

            let wide_box = Bounds(-128_000., -46_000., 128_000., 48_000.);
            let sample_grid = |form: &Arc<Form>, b: Bounds, cols: usize, rows: usize, fid: f64, seed_v: u64| -> Vec<f64> {
                let single = vec![form.clone()];
                let lf = LandformFields::new(&k, seed_v, b, &single).unwrap();
                let r_idx = form.ridge_index();
                let mut out = Vec::with_capacity(cols * rows);
                for r in 0..rows {
                    let y = b.1 + (b.3 - b.1) * (r as f64 / (rows - 1) as f64);
                    for c in 0..cols {
                        let x = b.0 + (b.2 - b.0) * (c as f64 / (cols - 1) as f64);
                        let h = lf.evaluate_relief(0, form, &r_idx, world, [x, y], fid).unwrap();
                        out.push((h * 10.).round() / 10.);
                    }
                }
                out
            };

            let (cord, cord_divide) = build_chain(MountainForm::CordilleranDissected, 313, 2_850.);
            let (alp, alp_divide) = build_chain(MountainForm::AlpineGlaciated, 419, 3_150.);

            let cord_grid = sample_grid(&cord, wide_box, 448, 168, 220., 313);
            let alp_grid = sample_grid(&alp, wide_box, 448, 168, 220., 419);

            // Sample exact longitudinal elevation profile along the 220-km main divide (400 stations).
            let lf_cord = LandformFields::new(&k, 313, wide_box, std::slice::from_ref(&cord)).unwrap();
            let cord_ridx = cord.ridge_index();
            let mut divide_profile = Vec::new();
            let mut cum_km = 0.0_f64;
            let mut best_peak = ([0.0_f64, 0.0_f64], 0.0_f64);
            for w in cord_divide.windows(2) {
                let seg_len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                let steps = ((seg_len / 450.).ceil() as usize).max(2);
                for s in 0..steps {
                    let t = s as f64 / steps as f64;
                    let pt = [w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])];
                    let dist_km = cum_km + (t * seg_len) / 1_000.;
                    let h = lf_cord.evaluate_relief(0, &cord, &cord_ridx, world, pt, 120.).unwrap();
                    if h > best_peak.1 {
                        best_peak = (pt, h);
                    }
                    divide_profile.push([dist_km, h, pt[0], pt[1]]);
                }
                cum_km += seg_len / 1_000.;
            }

            // Zoom-in Province/Local (42 x 42 km at 65 m fidelity) and City/Ground (14 x 14 km at 18 m fidelity)
            // around the highest dendritic massif junction!
            let [px, py] = best_peak.0;
            let prov_box = Bounds(px - 22_000., py - 22_000., px + 22_000., py + 22_000.);
            let city_box = Bounds(px - 7_500., py - 7_500., px + 7_500., py + 7_500.);
            let prov_grid = sample_grid(&cord, prov_box, 300, 300, 65., 313);
            let city_grid = sample_grid(&cord, city_box, 300, 300, 18., 313);

            let extract_splines = |form: &Arc<Form>| -> Vec<([f64; 2], [f64; 2], f64)> {
                form.ridges
                    .edges
                    .iter()
                    .filter_map(|e| {
                        Some((
                            *form.ridges.nodes.get(&e.from)?,
                            *form.ridges.nodes.get(&e.to)?,
                            e.attribute,
                        ))
                    })
                    .collect()
            };

            let payload = json!({
                "cordillera": {
                    "bounds": [wide_box.0, wide_box.1, wide_box.2, wide_box.3],
                    "cols": 448,
                    "rows": 168,
                    "heights": cord_grid,
                    "splines": extract_splines(&cord),
                    "divide": cord_divide,
                },
                "alpine": {
                    "bounds": [wide_box.0, wide_box.1, wide_box.2, wide_box.3],
                    "cols": 448,
                    "rows": 168,
                    "heights": alp_grid,
                    "splines": extract_splines(&alp),
                    "divide": alp_divide,
                },
                "divideProfile": divide_profile,
                "peakCenter": [px, py, best_peak.1],
                "provinceZoom": {
                    "bounds": [prov_box.0, prov_box.1, prov_box.2, prov_box.3],
                    "cols": 300,
                    "rows": 300,
                    "heights": prov_grid,
                    "splines": extract_splines(&cord),
                },
                "cityZoom": {
                    "bounds": [city_box.0, city_box.1, city_box.2, city_box.3],
                    "cols": 300,
                    "rows": 300,
                    "heights": city_grid,
                    "splines": extract_splines(&cord),
                }
            });
            std::fs::write(topo_path, serde_json::to_vec(&payload).unwrap()).unwrap();
        }

        let Some(out_path) = std::env::var_os("ATLAS_SWATCH_OUT") else {
            return;
        };

        let mut all_forms: Vec<(&str, Arc<Form>)> = vec![
            ("1. Glaciated Alpine Massif", make_mountain(MountainForm::AlpineGlaciated, 11)),
            ("2. Canyon-Dissected Cordillera", make_mountain(MountainForm::CordilleranDissected, 23)),
            ("3. Faceted Fault-Block Range", make_mountain(MountainForm::FaultBlockFront, 37)),
            ("4. Fold-and-Thrust Belt (Gabor + Plunging Arcs)", make_mountain(MountainForm::FoldThrustBelt, 53)),
            ("5. Worn Upland Massif & Tors", make_mountain(MountainForm::WornMassif, 67)),
            ("6. Submarine Spreading Ridge (Transform Steps)", make_mountain(MountainForm::SpreadingRidge, 83)),
            ("7. Subduction Trench (Oceanic Foredeep)", make_mountain(MountainForm::SubductionTrench, 97)),
        ];

        // 8. RimForm plateau/escarpment
        let rim_id = Id::from_name("swatch-canyon-plateau");
        let rim_base = oval([0., 0.], (30_000., 19_000.), 0.15, 220.);
        let rim_outline = shape_closed_ring(
            &rim_base,
            &RimForm::MesaAndButte.item().character(1.),
            113,
            rim_id,
            0.15,
            (420., 18_000.),
            "swatch.rim",
        );
        let rim_bounds = k.bounds(&rim_outline).unwrap();
        all_forms.push((
            "8. Mesa & Escarpment Tableland (RimForm)",
            Arc::new(Form {
                framework: Some(Framework::Platform {
                    outline: rim_outline,
                    bounds: rim_bounds,
                    shoulder: 5_200.,
                    tilt: 0.18,
                    steps: 3.,
                    fill_metres: 0.,
                    rim: Some(Rim {
                        form: RimForm::MesaAndButte,
                        coarsest_m: 18_000.,
                    }),
                }),
                id: rim_id,
                kind: Shape::Plateau,
                center: [0., 0.],
                bearing: 0.15,
                length: 30_000.,
                width: 19_000.,
                asymmetry: 0.5,
                height: 1_100.,
                ridges: Graph::default(),
                pinned: false,
            }),
        ));

        // 9. EdificeForm caldera/stratovolcano
        let ed_id = Id::from_name("swatch-caldera");
        let ed_base = oval([0., 0.], (22_000., 19_000.), 0.2, 180.);
        let ed_outline = shape_closed_ring(
            &ed_base,
            &EdificeForm::CollapseScalloped.item().character(1.),
            131,
            ed_id,
            0.2,
            (360., 19_000.),
            "swatch.edifice",
        );
        let ed_bounds = k.bounds(&ed_outline).unwrap();
        all_forms.push((
            "9. Scalloped Collapse Caldera (EdificeForm)",
            Arc::new(Form {
                framework: Some(Framework::Edifice {
                    outline: Some(ed_outline),
                    bounds: Some(ed_bounds),
                    form: Some(EdificeForm::CollapseScalloped),
                    coarsest_m: 19_000.,
                    summit: 0.48,
                    apron_bearing: 0.6,
                    last_eruption_years: 2_500.,
                }),
                id: ed_id,
                kind: Shape::Caldera,
                center: [0., 0.],
                bearing: 0.2,
                length: 22_000.,
                width: 19_000.,
                asymmetry: 0.3,
                height: 1_850.,
                ridges: Graph::default(),
                pinned: false,
            }),
        ));

        // 10-12. Impact CraterForms
        for (title, cf, seed_c, pres, complex) in [
            ("10. Fresh Ejecta Impact Crater", CraterForm::FreshEjecta, 149u64, 0.92, false),
            ("11. Terraced Complex Impact Crater", CraterForm::TerracedComplex, 163u64, 0.65, true),
            ("12. Eroded Astrobleme Impact Ring", CraterForm::ErodedAstrobleme, 179u64, 0.18, true),
        ] {
            let cid = Id::from_name(title);
            let c_base = oval([0., 0.], (22_000., 21_000.), 0.1, 180.);
            let c_coarsest = if cf == CraterForm::TerracedComplex {
                9_600.
            } else {
                21_000.
            };
            let c_outline = shape_closed_ring(
                &c_base,
                &cf.item().character(1.),
                seed_c,
                cid,
                0.1,
                (360., c_coarsest),
                "swatch.crater",
            );
            let c_bounds = k.bounds(&c_outline).unwrap();
            all_forms.push((
                title,
                Arc::new(Form {
                    framework: Some(Framework::Impact {
                        outline: Some(c_outline),
                        bounds: Some(c_bounds),
                        crater_form: Some(cf),
                        coarsest_m: c_coarsest,
                        fill: 0.15,
                        complex,
                        preservation: pres,
                    }),
                    id: cid,
                    kind: Shape::Crater,
                    center: [0., 0.],
                    bearing: 0.1,
                    length: 22_000.,
                    width: 21_000.,
                    asymmetry: 0.2,
                    height: 950.,
                    ridges: Graph::default(),
                    pinned: false,
                }),
            ));
        }

        let mut panels = Vec::new();
        let cols = 160usize;
        let rows = 120usize;
        for (title, form) in all_forms {
            let single = vec![form.clone()];
            let lf = LandformFields::new(&k, 91, frame, &single).unwrap();
            let r_idx = form.ridge_index();
            let mut grid = Vec::with_capacity(cols * rows);
            for r in 0..rows {
                let y = frame.1 + (frame.3 - frame.1) * (r as f64 / (rows - 1) as f64);
                for c in 0..cols {
                    let x = frame.0 + (frame.2 - frame.0) * (c as f64 / (cols - 1) as f64);
                    let h = if lf.has_platform(0, &form) {
                        lf.evaluate_platform(0, &form, world, [x, y], 220., 350.)
                            .unwrap()
                            .map_or(0., |pe| pe.level - 220.)
                    } else {
                        lf.evaluate_relief(0, &form, &r_idx, world, [x, y], 350.)
                            .unwrap()
                    };
                    grid.push((h * 10.).round() / 10.);
                }
            }
            let outline_geom = match &form.framework {
                Some(Framework::Orogen { outline, .. } | Framework::Platform { outline, .. }) => {
                    Some(outline)
                }
                Some(
                    Framework::Edifice {
                        outline: Some(outline),
                        ..
                    }
                    | Framework::Impact {
                        outline: Some(outline),
                        ..
                    },
                ) => Some(outline),
                _ => None,
            };
            let rings: Vec<Vec<[f64; 2]>> = outline_geom
                .and_then(|g| polygons(g).ok())
                .map(|polys| {
                    polys
                        .iter()
                        .flatten()
                        .map(|ring| ring.iter().copied().map(xy).collect())
                        .collect()
                })
                .unwrap_or_default();
            let splines: Vec<([f64; 2], [f64; 2], f64)> = form
                .ridges
                .edges
                .iter()
                .filter_map(|e| {
                    Some((
                        *form.ridges.nodes.get(&e.from)?,
                        *form.ridges.nodes.get(&e.to)?,
                        e.attribute,
                    ))
                })
                .collect();
            panels.push(json!({
                "title": title,
                "bounds": [frame.0, frame.1, frame.2, frame.3],
                "cols": cols,
                "rows": rows,
                "heights": grid,
                "rings": rings,
                "splines": splines,
            }));
        }
        std::fs::write(out_path, serde_json::to_vec(&panels).unwrap()).unwrap();
    }
}
