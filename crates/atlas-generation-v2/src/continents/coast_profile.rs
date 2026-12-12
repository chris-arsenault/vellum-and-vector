//! Extensible coastal roughness & morphology profile seam.
//!
//! Computes world-fixed, band-pass coastal displacement strictly in the newly unlocked
//! wavelength band `[child_finest_m, parent_finest_m]` so regional refinements add fine
//! coves, headlands, and rocky notches without re-displacing parent wavelengths or creating
//! seams between independently refined adjacent regions.
//!
//! Backed by `atlas-chance` `Fractal` (`Fbm` + `Ridges`) with smooth lognormal intermittency;
//! designed as a clean seam for future distilled morphological profiles.
use crate::chance::{Chance, Fractal, FractalShape};
use crate::spatial::{mix, Point};

const TOP_WAVELENGTH_M: f64 = 64_000.;
const FBM_HURST: f64 = 0.62;
const RIDGE_HURST: f64 = 0.65;
const OCTAVES: usize = 15; // 64 km down to ~4 m

pub(crate) struct CoastProfile {
    character: Fractal,
    intermittency: Fractal,
    fbm_x: Fractal,
    fbm_y: Fractal,
    ridge_x: Fractal,
    ridge_y: Fractal,
}

impl CoastProfile {
    pub fn new(seed: u64) -> Result<Self, String> {
        let draw = Chance::for_seed(seed, "coast.regional.profile");
        Ok(Self {
            character: Fractal::new(draw.nth(1), 48_000., 4, 2., 0.58, FractalShape::Fbm)?,
            intermittency: Fractal::new(draw.nth(2), 28_000., 4, 2., 0.55, FractalShape::Fbm)?,
            fbm_x: Fractal::new(
                draw.nth(3),
                TOP_WAVELENGTH_M,
                OCTAVES,
                2.,
                FBM_HURST,
                FractalShape::Fbm,
            )?,
            fbm_y: Fractal::new(
                draw.nth(4),
                TOP_WAVELENGTH_M,
                OCTAVES,
                2.,
                FBM_HURST,
                FractalShape::Fbm,
            )?,
            ridge_x: Fractal::new(
                draw.nth(5),
                TOP_WAVELENGTH_M,
                OCTAVES,
                2.,
                RIDGE_HURST,
                FractalShape::Ridges,
            )?,
            ridge_y: Fractal::new(
                draw.nth(6),
                TOP_WAVELENGTH_M,
                OCTAVES,
                2.,
                RIDGE_HURST,
                FractalShape::Ridges,
            )?,
        })
    }

    /// Coastal roughness character at `p` in `[0, 1]`: low = smooth bays/beaches,
    /// high = rugged rocky headlands and skerries.
    pub fn character_at(&self, p: Point) -> f64 {
        (0.5 + 2.4 * self.character.sample(p, 250.)).clamp(0., 1.)
    }

    /// Band-limited world-coordinate displacement `[dx, dy]` in metres strictly within the
    /// newly unlocked scale band `[child_finest_m, parent_finest_m]`.
    pub fn displacement(
        &self,
        p: Point,
        parent_finest_m: f64,
        child_finest_m: f64,
        roughness: f64,
    ) -> [f64; 2] {
        if roughness <= 0. {
            return [0., 0.];
        }
        let child_cut = child_finest_m.max(4.);
        let parent_cut = (parent_finest_m * 0.9).max(child_cut * 2.2);
        let fbm_norm = (TOP_WAVELENGTH_M / parent_cut).powf(FBM_HURST).min(240.);
        let ridge_norm = (TOP_WAVELENGTH_M / parent_cut).powf(RIDGE_HURST).min(280.);

        let fx = (self.fbm_x.sample(p, child_cut) - self.fbm_x.sample(p, parent_cut)) * fbm_norm;
        let fy = (self.fbm_y.sample(p, child_cut) - self.fbm_y.sample(p, parent_cut)) * fbm_norm;

        // Ridges are in [0, 1]; subtracting parent_cut centers the newly unlocked band near 0.
        let rx = (self.ridge_x.sample(p, child_cut) - self.ridge_x.sample(p, parent_cut))
            * ridge_norm
            * 1.4;
        let ry = (self.ridge_y.sample(p, child_cut) - self.ridge_y.sample(p, parent_cut))
            * ridge_norm
            * 1.4;

        let rugged = self.character_at(p);
        let intermittent = (3.0 * self.intermittency.sample(p, child_cut.max(120.)))
            .exp()
            .clamp(0.35, 2.2);

        // Scale displacement physically to the newly unlocked band so coasts never fold
        // over parent-scale straits while still adding crisp coves and headlands.
        let band_scale = parent_finest_m.min(child_finest_m * 10.).max(child_cut);
        let amp = band_scale * 0.52 * roughness * intermittent;
        [
            amp * mix(fx, rx, rugged * 0.65),
            amp * mix(fy, ry, rugged * 0.65),
        ]
    }
}
