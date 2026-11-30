//! Stationary spatial power spectra and a temporal noise rescheduling primitive.
use super::{Edge, Field};
use crate::chance::Chance;
use rustfft::{num_complex::Complex64, FftPlanner};

/// Two-dimensional Gaussian synthesis with per-mode power proportional to |f|^-beta.
#[derive(Clone, Copy)]
pub struct PowerSpectrum(pub f64);
impl PowerSpectrum {
    pub const WHITE: Self = Self(0.);
    pub const PINK: Self = Self(1.);
    pub const BROWN: Self = Self(2.);
    pub const BLUE: Self = Self(-1.);
    pub const VIOLET: Self = Self(-2.);

    /// A drawn tile as a reusable field input. Between grid points it interpolates
    /// bilinearly. The specified spectrum applies at the original sample spacing.
    pub fn field(
        self,
        chance: Chance,
        size: [usize; 2],
        origin: [f64; 2],
        spacing: [f64; 2],
    ) -> Result<Field<'static>, &'static str> {
        Field::raster(
            self.tile(chance, size, spacing)?,
            size,
            origin,
            spacing,
            [Edge::Repeat; 2],
        )
    }

    /// Draw a periodic rectangular tile in row-major order. Frequencies are cycles per
    /// physical unit. DC takes the power of the lowest nonzero frequency. The ensemble
    /// has unit point variance, including DC. Individual tiles retain their sampled mean.
    pub fn tile(
        self,
        chance: Chance,
        size: [usize; 2],
        spacing: [f64; 2],
    ) -> Result<Vec<f64>, &'static str> {
        let [w, h] = size;
        let count = w
            .checked_mul(h)
            .filter(|&n| n > 0 && n <= isize::MAX as usize / size_of::<Complex64>())
            .ok_or("Spectrum needs a representable nonempty grid")?;
        let fundamental = [1. / (w as f64 * spacing[0]), 1. / (h as f64 * spacing[1])];
        if !self.0.is_finite() || !fundamental.iter().all(|v| v.is_finite() && *v > 0.) {
            return Err("Use finite beta and finite positive physical grid lengths");
        }
        if count == 1 {
            return Ok(vec![chance.stream(0).normal_pair()[0]]);
        }
        let dc = match (w > 1, h > 1) {
            (true, true) => fundamental[0].min(fundamental[1]),
            (true, false) => fundamental[0],
            _ => fundamental[1],
        };
        let peak = ((w / 2) as f64 * fundamental[0]).hypot((h / 2) as f64 * fundamental[1]);
        if !peak.is_finite() {
            return Err("Grid frequency exceeds finite arithmetic");
        }
        let log_reference = if self.0 > 0. { dc } else { peak }.ln();
        let mut spectrum = vec![Complex64::ZERO; count];
        let mut energy = 0.;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let mirror = ((h - y) % h) * w + (w - x) % w;
                if i > mirror {
                    continue;
                }
                let f = (x.min(w - x) as f64 * fundamental[0])
                    .hypot(y.min(h - y) as f64 * fundamental[1])
                    .max(dc);
                let amp = (-0.5 * self.0 * (f.ln() - log_reference)).exp();
                let [a, b] = chance.stream(i as u64).normal_pair();
                if i == mirror {
                    spectrum[i] = Complex64::new(a * amp, 0.);
                    energy += amp * amp;
                } else {
                    spectrum[i] = Complex64::new(a, b) * (amp * std::f64::consts::FRAC_1_SQRT_2);
                    spectrum[mirror] = spectrum[i].conj();
                    energy += 2. * amp * amp;
                }
            }
        }
        Ok(inverse_tile(spectrum, size, energy.sqrt().recip()))
    }
}

/// RustFFT uses an unnormalised inverse. The spectral energy supplies the scale.
fn inverse_tile(mut spectrum: Vec<Complex64>, [w, h]: [usize; 2], scale: f64) -> Vec<f64> {
    let mut planner = FftPlanner::new();
    planner.plan_fft_inverse(w).process(&mut spectrum);
    let column_fft = planner.plan_fft_inverse(h);
    let mut column = vec![Complex64::ZERO; h];
    let mut scratch = vec![Complex64::ZERO; column_fft.get_inplace_scratch_len()];
    let mut result = vec![0.; spectrum.len()];
    for x in 0..w {
        for (y, v) in column.iter_mut().enumerate() {
            *v = spectrum[y * w + x];
        }
        column_fft.process_with_scratch(&mut column, &mut scratch);
        for (y, v) in column.iter().enumerate() {
            result[y * w + x] = scale * v.re;
        }
    }
    result
}

/// FreeNoise shuffle-context schedule. Each index addresses an entire multichannel frame
/// of the original bank. A single schedule can drive several aligned fields.
pub struct FreeNoise(Vec<usize>);
impl FreeNoise {
    pub fn new(
        chance: Chance,
        frames: usize,
        context: usize,
        stride: usize,
    ) -> Result<Self, &'static str> {
        if context == 0 || stride == 0 || stride > context {
            return Err("FreeNoise needs 1 <= stride <= context");
        }
        let mut indices = Vec::with_capacity(frames);
        indices.extend(0..frames.min(context));
        let mut block = Vec::with_capacity(stride.min(frames));
        while indices.len() < frames {
            let end = indices.len();
            let start = end - context;
            block.clear();
            block.extend_from_slice(&indices[start..start + stride]);
            let mut draws = chance.stream(end as u64);
            for i in (1..stride).rev() {
                let j = (draws.uniform() * (i + 1) as f64) as usize;
                block.swap(i, j);
            }
            indices.extend_from_slice(&block[..stride.min(frames - end)]);
        }
        Ok(Self(indices))
    }
    pub fn indices(&self) -> &[usize] {
        &self.0
    }

    /// Replay any bank of complete frames without copying their contents.
    pub fn frames<'a, T>(
        &'a self,
        bank: &'a [T],
    ) -> Result<impl Iterator<Item = &'a T>, &'static str> {
        if self.0.iter().any(|&i| i >= bank.len()) {
            return Err("Missing source frames for FreeNoise schedule");
        }
        Ok(self.0.iter().map(move |&i| &bank[i]))
    }
}
