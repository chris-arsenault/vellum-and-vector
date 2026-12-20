//! The ground between landforms. One world-fixed relief field in metres covers the
//! world from 320 km swells down to ~4 m rock texture; a map reads it down to its
//! own sampling distance, or samples a band-pass slice `[child_fidelity, parent_cut]`
//! over the native parent surface so nested chains and direct jumps share the same
//! physical spectrum with no spectral hole.
//!
//! Height and texture follow the rock beneath, blended across a scale-appropriate
//! reach so contacts leave no seams: worn knolls on old shield, strike-aligned
//! metamorphic ribs and sharp ridges, turbulent volcanic crags, and gently benched
//! sedimentary swells.
use super::*;
use crate::chance::{Cellular, Gabor, GaborControl};
use crate::materials::SettingRelief;

/// Typical spreads of the rolling fractals, measured; they hold at any sampling
/// distance because every octave averages nought.
const ROLLING_SPREAD: f64 = 0.09;
const HILL_SPREAD: f64 = 0.11;
/// Base macro ridge backbone sampling distance; finer ridge networks unlock below it.
const MACRO_RIDGE_SAMPLING: f64 = 12_000.;
/// How far the rock is blended about a point on a continental map, in metres.
#[cfg(test)]
const BLEND: f64 = 35_000.;

/// Context passed into [`ReliefProfile`] for a single ground evaluation.
#[derive(Clone, Copy, Debug)]
pub(super) struct ReliefSampleCtx {
    pub rock_relief: SettingRelief,
    pub crust: Crust,
    pub fidelity: f64,
    pub band_max_m: Option<f64>,
    pub roughness: f64,
}

/// Extensible terrain relief profile seam. Currently backed by `atlas-chance`
/// `Fractal`, `Gabor`, and `Cellular` primitives with smooth lognormal intermittency;
/// future morphological distillation profiles plug in behind this type.
pub(super) struct Relief {
    /// Regional swells, 320 km down to 20 km.
    rolling: Fractal,
    /// Macro ridge backbone (240 km down to 12 km).
    ridged: Fractal,
    /// Continuous multi-scale hills, 40 km down to ~4.9 m (14 octaves).
    hills: Fractal,
    broad: crate::chance::Noise,
    /// Crust-conditioned fine octaves (20 km down to ~4 m).
    fine_ridges: Fractal,
    fine_turbulence: Fractal,
    fine_beds: Fractal,
    /// Smooth lognormal intermittency field modulating local ruggedness.
    intermittency: Fractal,
    /// Worn knolls / volcanic hummocks at mid (~2.4 km) and fine (~320 m) spacing.
    knolls_mid: Cellular,
    knolls_fine: Cellular,
    /// Optional frame-scoped strike-aligned Gabor ribs for metamorphic provinces.
    gabor: Option<(Gabor, f64)>,
}

impl Relief {
    pub fn world_only(seed: u64) -> Result<Self, String> {
        Self::build(seed, None)
    }

    #[cfg(test)]
    pub fn new(seed: u64) -> Result<Self, String> {
        Self::build(seed, None)
    }

    /// Build a relief profile with optional frame-conditioned strike-aligned Gabor ribs
    /// for regional and local maps.
    pub fn for_frame(
        seed: u64,
        frame: Bounds,
        strike_at: impl Fn(Point) -> f64,
    ) -> Result<Self, String> {
        let frame_span = span(frame);
        let gabor = if frame_span < 2_500_000. && frame_span > 20. {
            let sigma = (frame_span * 0.055).clamp(24., 6_500.);
            // Keep wavelength > 1.7 * sigma so each packet holds 1-2 organic ribs
            // rather than periodic corduroy stripes, and vary per impulse.
            let base_wavelength = sigma * 1.85;
            let density = 1.1 / (sigma * sigma);
            let pad = 3. * sigma;
            let padded = Bounds(frame.0 - pad, frame.1 - pad, frame.2 + pad, frame.3 + pad);
            let draw = Chance::for_seed(seed, "ground relief gabor");
            let jitter = Chance::for_seed(seed, "ground relief gabor jitter");
            let field = Gabor::window(draw, padded, sigma, density, |p| {
                let q = [p[0] / sigma, p[1] / sigma];
                let bearing = strike_at(p) + std::f64::consts::FRAC_PI_2 + jitter.signed(q) * 0.34;
                let wavelength = base_wavelength * jitter.between([q[0] + 17., q[1]], [0.72, 1.48]);
                let amplitude = jitter.between([q[0], q[1] + 29.], [0.45, 1.25]);
                GaborControl {
                    bearing,
                    amplitude,
                    wavelength,
                }
            })
            .map_err(str::to_owned)?;
            Some((field, base_wavelength))
        } else {
            None
        };
        Self::build(seed, gabor)
    }

    fn build(seed: u64, gabor: Option<(Gabor, f64)>) -> Result<Self, String> {
        let draw = Chance::for_seed(seed, "ground relief");
        Ok(Self {
            rolling: Fractal::new(draw.nth(1), 320_000., 5, 2., 0.55, FractalShape::Fbm)?,
            ridged: Fractal::new(draw.nth(2), 240_000., 4, 2., 0.62, FractalShape::Fbm)?,
            // Self-affine Hurst ~0.74 keeps Province/Country hills crisp while scaling
            // City/Ground micro-relief smoothly down to realistic metre-scale slopes.
            hills: Fractal::new(draw.nth(4), 40_000., 14, 2., 0.74, FractalShape::Fbm)?,
            broad: draw.nth(3).noise(900_000., 2),
            fine_ridges: Fractal::new(draw.nth(5), 20_000., 13, 2., 0.76, FractalShape::Ridges)?,
            fine_turbulence: Fractal::new(
                draw.nth(6),
                16_000.,
                13,
                2.,
                0.74,
                FractalShape::Turbulence,
            )?,
            fine_beds: Fractal::new(draw.nth(7), 18_000., 13, 2., 0.78, FractalShape::Fbm)?,
            intermittency: Fractal::new(draw.nth(8), 30_000., 10, 2., 0.72, FractalShape::Fbm)?,
            knolls_mid: Cellular::new(draw.nth(9), 2_400.)?,
            knolls_fine: Cellular::new(draw.nth(10), 320.)?,
            gabor,
        })
    }

    /// The blended character of the rock about `p`, read at the point and at four
    /// points a reach away.
    #[cfg(test)]
    fn blended(
        p: Point,
        rock: impl Fn(Point) -> Result<Option<Crust>, String>,
    ) -> Result<SettingRelief, String> {
        let mut sum = SettingRelief::NONE;
        let mut weight = 0.;
        for (k, w) in [(0, 2.), (1, 1.), (2, 1.), (3, 1.), (4, 1.)] {
            let q = if k == 0 {
                p
            } else {
                let a = f64::from(k) * std::f64::consts::FRAC_PI_2 + 0.4;
                [p[0] + BLEND * a.cos(), p[1] + BLEND * a.sin()]
            };
            if let Some(m) = rock(q)? {
                sum = sum.plus(m.properties().relief, w);
                weight += w;
            }
        }
        Ok(if weight > 0. {
            SettingRelief::NONE.plus(sum, 1. / weight)
        } else {
            Crust::Sedimentary.properties().relief
        })
    }

    /// Smooth lognormal intermittency factor in `[0.4, 2.6]` that clusters fine ruggedness
    /// into realistic tors, crags, and quiet meadows without dyadic grid seams.
    fn intermittency_at(&self, world: crate::scale::WorldFrame, p: Point, fidelity: f64) -> f64 {
        let s = world.sample(p, |q| self.intermittency.sample(q, fidelity.max(60.)));
        (2.4 * s).clamp(-0.9, 0.95).exp()
    }

    /// Rock-conditioned fine relief (< 20 km down to ~4 m) at a given sampling fidelity.
    /// Zero when `fidelity >= 10_000.` m so macro continental sampling stays untouched.
    fn fine_rock_detail(
        &self,
        world: crate::scale::WorldFrame,
        p: Point,
        fidelity: f64,
        ctx: ReliefSampleCtx,
    ) -> f64 {
        let crust = ctx.crust;
        let SettingRelief {
            hills_m: hilly,
            ridged,
            ..
        } = ctx.rock_relief;
        if fidelity >= 10_000. || crust.properties().marine {
            return 0.;
        }
        // Smooth fade-in below 10 km so World macro scale is unaffected.
        let fade = smooth((10_000. - fidelity) / 6_000.);
        let burst = self.intermittency_at(world, p, fidelity);
        let raw = match crust {
            Crust::Metamorphic => {
                // Sharp secondary ridge networks + subtle organic foliated strike ribs.
                let r = world.sample(p, |q| self.fine_ridges.sample(q, fidelity));
                let centered = (r - 0.34) * 3.4;
                let gabor_term = self.gabor_term(p, fidelity);
                (hilly * 0.65 * centered * (0.55 + 0.45 * ridged) + hilly * 0.09 * gabor_term)
                    * burst
            }
            Crust::Volcanic => {
                // Turbulent flow ridges, sharp crags, and local volcanic hummocks.
                let turb = world.sample(p, |q| self.fine_turbulence.sample(q, fidelity));
                let r = world.sample(p, |q| self.fine_ridges.sample(q, fidelity));
                let knoll = self.cellular_knoll(world, p, fidelity, None);
                (hilly * 0.58 * ((turb - 0.24) * 2.9 + (r - 0.34) * 1.6) + hilly * 0.22 * knoll)
                    * burst
            }
            Crust::Shield => {
                // Worn ancient knobs and rounded crags on old shield rock.
                let knoll = self.cellular_knoll(world, p, fidelity, None);
                let beds = world.sample(p, |q| self.fine_beds.sample(q, fidelity)) / HILL_SPREAD;
                (hilly * 0.38 * knoll + hilly * 0.34 * beds) * (0.65 + 0.35 * burst)
            }
            Crust::Sedimentary => {
                // Gently benched layered beds — calmer than metamorphic/volcanic rock,
                // yet clearly readable in hillshade at Country and Province scale.
                let beds = world.sample(p, |q| self.fine_beds.sample(q, fidelity)) / HILL_SPREAD;
                let benched = beds + 0.16 * (beds * 4.5).sin();
                hilly * 0.36 * benched * (0.75 + 0.25 * burst)
            }
            _ => 0.,
        };
        fade * raw
    }

    /// Band-limited Gabor strike-rib contribution (active when wavelength is resolved by `fidelity`).
    fn gabor_term(&self, p: Point, fidelity: f64) -> f64 {
        let Some((gabor, wavelength)) = &self.gabor else {
            return 0.;
        };
        let lo = (*wavelength / (2. * fidelity) - 1.).clamp(0., 1.);
        if lo <= 0. {
            return 0.;
        }
        smooth(lo) * gabor.sample(p).unwrap_or(0.)
    }

    /// Band-limited worn cellular knolls at 2.4 km and 320 m spacings, scaled proportionally
    /// to their wavelength so City/Ground knolls remain gentle and walkable. When `parent_cut`
    /// is provided, returns only the band-pass difference `[fidelity, parent_cut]` and skips
    /// cells whose weight is identical at both spans.
    fn cellular_knoll(
        &self,
        world: crate::scale::WorldFrame,
        p: Point,
        fidelity: f64,
        parent_cut: Option<f64>,
    ) -> f64 {
        let mut total = 0.;
        for (cell, spacing, weight) in [
            (&self.knolls_mid, 2_400., 0.55),
            (&self.knolls_fine, 320., 0.12),
        ] {
            let lo = (spacing / (2. * fidelity) - 1.).clamp(0., 1.);
            if lo <= 0. {
                continue;
            }
            let w_fine = smooth(lo);
            let w_diff = match parent_cut {
                Some(cut) => w_fine - smooth((spacing / (2. * cut) - 1.).clamp(0., 1.)),
                None => w_fine,
            };
            if w_diff <= 1e-6 {
                continue;
            }
            let sample = world.sample(p, |q| {
                let wx = self.fine_beds.sample(q, spacing * 0.45) / HILL_SPREAD;
                let wy = self
                    .hills
                    .sample([q[0] + 7_300., q[1] - 4_900.], spacing * 0.45)
                    / HILL_SPREAD;
                let qw = [q[0] + 0.24 * spacing * wx, q[1] + 0.24 * spacing * wy];
                let c = cell.sample(qw);
                let inside = smooth(((c.second - c.nearest) / (0.36 * spacing)).clamp(0., 1.));
                let dome = smooth((1. - c.nearest / (0.48 * spacing)).clamp(0., 1.));
                inside * dome - 0.14
            });
            total += weight * w_diff * sample * 2.1;
        }
        total
    }

    /// Full-spectrum ground height above the shore datum before landforms, using pre-blended
    /// province relief parameters from [`ProvinceField`].
    pub fn height_with_ctx(
        &self,
        world: crate::scale::WorldFrame,
        p: Point,
        ctx: ReliefSampleCtx,
    ) -> f64 {
        let SettingRelief {
            base_m: trend,
            swells_m: swells,
            hills_m: hilly,
            ridged,
        } = ctx.rock_relief;
        let rolling = world.sample(p, |q| self.rolling.sample(q, ctx.fidelity)) / ROLLING_SPREAD;
        let hills = world.sample(p, |q| self.hills.sample(q, ctx.fidelity)) / HILL_SPREAD;
        // Macro ridge backbone holds steady at 12 km while finer ridges unlock via fine_rock_detail.
        let z = world.sample(p, |q| self.ridged.sample(q, MACRO_RIDGE_SAMPLING)) / ROLLING_SPREAD;
        let crests = (0.8 - z.abs()) / 0.6;
        let broad = world.sample(p, |q| self.broad.signed(q));
        let lift = (1. + 0.35 * rolling).max(0.3);
        let fine = self.fine_rock_detail(world, p, ctx.fidelity, ctx);
        trend * (1. + 0.5 * broad)
            + ctx.roughness
                * (swells * 0.5 * (rolling + ridged * crests) + hilly * lift * hills + lift * fine)
    }

    /// Band-pass residual over `[ctx.fidelity, parent_cut]` added on top of the native parent
    /// surface (for City/Street/Ground maps, bridging both nested Province -> City and direct
    /// World -> City hops without spectral holes or double-counted macro hills).
    /// Evaluates only the newly unlocked octaves via [`Fractal::sample_band`].
    pub fn band_pass_residual(
        &self,
        world: crate::scale::WorldFrame,
        p: Point,
        ctx: ReliefSampleCtx,
    ) -> f64 {
        let Some(parent_cut) = ctx.band_max_m else {
            return 0.;
        };
        if parent_cut <= ctx.fidelity * 1.05 || ctx.crust.properties().marine {
            return 0.;
        }
        let SettingRelief {
            hills_m: hilly,
            ridged,
            ..
        } = ctx.rock_relief;
        let hills_delta =
            world.sample(p, |q| self.hills.sample_band(q, ctx.fidelity, parent_cut)) / HILL_SPREAD;

        // Band-pass fine rock detail over [ctx.fidelity, min(parent_cut, 10_000.)].
        let fine_hi = parent_cut.min(10_000.);
        let rock_delta = if ctx.fidelity < fine_hi {
            let fade = smooth((10_000. - ctx.fidelity) / 6_000.);
            let burst = if parent_cut > 120. {
                self.intermittency_at(world, p, ctx.fidelity)
            } else {
                1.0
            };
            let raw = match ctx.crust {
                Crust::Metamorphic => {
                    let r_delta = world.sample(p, |q| {
                        self.fine_ridges
                            .sample_band_centered(q, ctx.fidelity, fine_hi)
                    });
                    let g_delta = self.gabor_term(p, ctx.fidelity) - self.gabor_term(p, fine_hi);
                    (hilly * 0.65 * (r_delta * 3.4) * (0.55 + 0.45 * ridged)
                        + hilly * 0.09 * g_delta)
                        * burst
                }
                Crust::Volcanic => {
                    let t_delta = world.sample(p, |q| {
                        self.fine_turbulence
                            .sample_band_centered(q, ctx.fidelity, fine_hi)
                    });
                    let r_delta = world.sample(p, |q| {
                        self.fine_ridges
                            .sample_band_centered(q, ctx.fidelity, fine_hi)
                    });
                    let k_delta = self.cellular_knoll(world, p, ctx.fidelity, Some(fine_hi));
                    (hilly * 0.58 * (t_delta * 2.9 + r_delta * 1.6) + hilly * 0.22 * k_delta)
                        * burst
                }
                Crust::Shield => {
                    let k_delta = self.cellular_knoll(world, p, ctx.fidelity, Some(fine_hi));
                    let b_delta = world.sample(p, |q| {
                        self.fine_beds
                            .sample_band_centered(q, ctx.fidelity, fine_hi)
                    }) / HILL_SPREAD;
                    (hilly * 0.38 * k_delta + hilly * 0.34 * b_delta) * (0.65 + 0.35 * burst)
                }
                Crust::Sedimentary => {
                    let b_delta = world.sample(p, |q| {
                        self.fine_beds
                            .sample_band_centered(q, ctx.fidelity, fine_hi)
                    }) / HILL_SPREAD;
                    hilly * 0.36 * b_delta * (0.75 + 0.25 * burst)
                }
                _ => 0.,
            };
            fade * raw
        } else {
            0.
        };

        ctx.roughness * (hilly * 0.85 * hills_delta + rock_delta)
    }

    /// Ground height above the shore datum before landforms (direct rock-lookup helper).
    #[cfg(test)]
    pub fn height(
        &self,
        world: crate::scale::WorldFrame,
        p: Point,
        fidelity: f64,
        roughness: f64,
        rock: impl Fn(Point) -> Result<Option<Crust>, String>,
    ) -> Result<f64, String> {
        let crust = rock(p)?.unwrap_or(Crust::Sedimentary);
        let rock_relief = Self::blended(p, rock)?;
        Ok(self.height_with_ctx(
            world,
            p,
            ReliefSampleCtx {
                rock_relief,
                crust,
                fidelity,
                band_max_m: None,
                roughness,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> crate::scale::WorldFrame {
        crate::scale::WorldFrame {
            bounds: Bounds(0., 0., 4e6, 2e6),
            geography: None,
        }
    }
    fn spread(values: &[f64]) -> f64 {
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / values.len() as f64).sqrt()
    }

    #[test]
    fn a_finer_map_adds_detail_to_the_same_hills() {
        let relief = Relief::new(4).unwrap();
        let rock = |_| Ok(Some(Crust::Metamorphic));
        // Along a 60 km transect: the world's coarse sampling and a region's fine one.
        let line = |fidelity| {
            (0..600)
                .map(|i| {
                    let p = [1_000_000. + f64::from(i) * 100., 900_000.];
                    relief.height(world(), p, fidelity, 1., rock).unwrap()
                })
                .collect::<Vec<_>>()
        };
        let coarse = line(14_000.);
        let fine = line(1_000.);
        // The region keeps the world's broad shape...
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        assert!((mean(&coarse) - mean(&fine)).abs() < 0.5 * spread(&fine));
        // ...and adds relief the world could not resolve.
        let roughness = |v: &[f64]| v.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>();
        assert!(
            roughness(&fine) > 2. * roughness(&coarse),
            "{} vs {}",
            roughness(&fine),
            roughness(&coarse)
        );
    }

    #[test]
    fn hard_rock_is_more_rugged_than_bedded_rock_and_contacts_blend() {
        let relief = Relief::new(4).unwrap();
        let sample = |m: Crust| {
            (0..400)
                .map(|i| {
                    let p = [f64::from(i % 20) * 9_000., f64::from(i / 20) * 9_000.];
                    relief
                        .height(world(), p, 1_000., 1., |_| Ok(Some(m)))
                        .unwrap()
                })
                .collect::<Vec<_>>()
        };
        let hard = spread(&sample(Crust::Metamorphic));
        let soft = spread(&sample(Crust::Sedimentary));
        assert!(hard > 2. * soft, "metamorphic {hard} vs sedimentary {soft}");
        // Across a straight contact the base height changes over tens of kilometres,
        // not in one step.
        let rock = |q: Point| {
            Ok(Some(if q[0] < 2_000_000. {
                Crust::Shield
            } else {
                Crust::Sedimentary
            }))
        };
        let at = |x: f64| Relief::blended([x, 1e6], rock).unwrap().base_m;
        let step = at(2_000_100.) - at(1_999_900.);
        assert!(step.abs() < 0.5 * (at(1_900_000.) - at(2_100_000.)).abs());
    }

    #[test]
    fn fine_relief_continues_below_625m_and_differentiates_rock_types() {
        let frame = Bounds(1_000_000., 900_000., 1_020_000., 920_000.);
        let relief = Relief::for_frame(19, frame, |_| 0.4).unwrap();
        let transect = |crust: Crust, fidelity: f64| -> Vec<f64> {
            (0..200)
                .map(|i| {
                    let p = [1_000_000. + f64::from(i) * 40., 908_000.];
                    relief.height_with_ctx(
                        world(),
                        p,
                        ReliefSampleCtx {
                            rock_relief: crust.properties().relief,
                            crust,
                            fidelity,
                            band_max_m: None,
                            roughness: 1.0,
                        },
                    )
                })
                .collect()
        };
        let roughness = |v: &[f64]| v.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>();
        let meta_625 = roughness(&transect(Crust::Metamorphic, 625.));
        let meta_40 = roughness(&transect(Crust::Metamorphic, 40.));
        let sed_40 = roughness(&transect(Crust::Sedimentary, 40.));
        assert!(
            meta_40 > meta_625 * 1.4,
            "expected fine octaves below 625 m: 40m={meta_40:.2} vs 625m={meta_625:.2}"
        );
        assert!(
            meta_40 > sed_40 * 1.5,
            "expected metamorphic fine relief ({meta_40:.2}) to exceed sedimentary ({sed_40:.2})"
        );
    }

    #[test]
    fn band_pass_residual_bridges_world_to_city_without_spectral_hole() {
        let frame = Bounds(1_000_000., 900_000., 1_010_000., 910_000.);
        let relief = Relief::for_frame(7, frame, |_| 0.25).unwrap();
        let sample = |fidelity: f64, parent_cut: f64| -> Vec<f64> {
            (0..150)
                .map(|i| {
                    let p = [1_001_000. + f64::from(i) * 50., 905_000.];
                    relief.band_pass_residual(
                        world(),
                        p,
                        ReliefSampleCtx {
                            rock_relief: Crust::Metamorphic.properties().relief,
                            crust: Crust::Metamorphic,
                            fidelity,
                            band_max_m: Some(parent_cut),
                            roughness: 0.85,
                        },
                    )
                })
                .collect()
        };
        let direct_world_to_city = spread(&sample(12., 3_500.));
        let nested_province_to_city = spread(&sample(12., 140.));
        assert!(
            direct_world_to_city > nested_province_to_city * 1.4,
            "World->City band ({direct_world_to_city:.2} m) should bridge more spectrum than Province->City ({nested_province_to_city:.2} m)"
        );
        assert!(
            nested_province_to_city > 1.5,
            "Province->City band ({nested_province_to_city:.2} m) should still add crisp local relief"
        );
    }
}
