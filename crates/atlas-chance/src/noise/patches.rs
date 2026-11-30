//! Exemplar-conditioned scalar raster synthesis using overlapping patch scores.
use crate::chance::Chance;

/// Equal-weight Gaussian mixture centred on actual patches from a supplied
/// raster. Each noise level sets the isotropic standard deviation of the mixture.
pub struct PatchPrior {
    side: usize,
    samples: Vec<Vec<f64>>,
    mean: f64,
}
impl PatchPrior {
    /// Learn a patch dictionary from a row-major raster in the caller's units.
    /// Stride controls which windows of the exemplar enter the dictionary.
    pub fn from_exemplar(
        data: &[f64],
        width: usize,
        side: usize,
        stride: usize,
    ) -> Result<Self, &'static str> {
        if width == 0
            || !data.len().is_multiple_of(width)
            || side == 0
            || side > width
            || side > data.len() / width
            || stride == 0
            || data.iter().any(|x| !x.is_finite())
        {
            return Err("Use a finite rectangular exemplar containing at least one complete patch");
        }
        let height = data.len() / width;
        let mut samples = Vec::new();
        for y in (0..=height - side).step_by(stride) {
            for x in (0..=width - side).step_by(stride) {
                let mut sample = Vec::with_capacity(side * side);
                for row in y..y + side {
                    sample.extend_from_slice(&data[row * width + x..row * width + x + side]);
                }
                samples.push(sample);
            }
        }
        Ok(Self {
            side,
            samples,
            mean: data.iter().map(|v| v / data.len() as f64).sum(),
        })
    }

    /// Soft assignments in log space. The mixture score is
    /// (posterior mean patch - noisy patch) / sigma².
    fn posterior_mean(
        &self,
        patch: &[f64],
        inv_variance: f64,
        weights: &mut [f64],
        mean: &mut [f64],
    ) -> Result<(), &'static str> {
        let mut best = f64::NEG_INFINITY;
        for (sample, log_p) in self.samples.iter().zip(weights.iter_mut()) {
            let distance: f64 = patch.iter().zip(sample).map(|(a, b)| (a - b).powi(2)).sum();
            *log_p = -0.5 * inv_variance * distance;
            best = best.max(*log_p);
        }
        if !best.is_finite() {
            return Err("Patch distances overflowed; rescale the input and noise levels together");
        }
        mean.fill(0.);
        let mut total = 0.;
        for (sample, log_p) in self.samples.iter().zip(weights.iter()) {
            let weight = (log_p - best).exp();
            total += weight;
            for (m, v) in mean.iter_mut().zip(sample) {
                *m += weight * v;
            }
        }
        mean.iter_mut().for_each(|m| *m /= total);
        Ok(())
    }

    /// Sample all free pixels together. Some(value) fixes a pixel through every
    /// step. Decreasing positive sigmas and sweeps per level control annealing.
    /// Finite-step Langevin gives an approximate draw, not a converged guarantee.
    pub fn inpaint(
        &self,
        chance: Chance,
        width: usize,
        known: &[Option<f64>],
        sigmas: &[f64],
        sweeps: usize,
    ) -> Result<Vec<f64>, &'static str> {
        if width < self.side
            || !known.len().is_multiple_of(width)
            || known.len() / width < self.side
            || known.iter().flatten().any(|x| !x.is_finite())
        {
            return Err("Use a finite rectangular target at least one patch wide and high");
        }
        if sigmas.is_empty()
            || sweeps == 0
            || sigmas
                .iter()
                .any(|s| *s <= 0. || !s.powi(2).is_finite() || !s.powi(-2).is_finite())
            || sigmas.windows(2).any(|s| s[1] >= s[0])
        {
            return Err("Use descending positive noise levels and positive sweeps");
        }

        let mut draws = chance.stream(0);
        let mut field: Vec<_> = known
            .iter()
            .map(|v| v.unwrap_or_else(|| self.mean + sigmas[0] * draws.normal_pair()[0]))
            .collect();
        let offsets: Vec<_> = (0..self.side)
            .flat_map(|y| (0..self.side).map(move |x| y * width + x))
            .collect();
        let starts: Vec<_> = (0..=known.len() / width - self.side)
            .flat_map(|y| (0..=width - self.side).map(move |x| y * width + x))
            .collect();
        let mut overlap = vec![0.; known.len()];
        for &start in &starts {
            for &off in &offsets {
                overlap[start + off] += 1.;
            }
        }
        let mut forces = vec![0.; known.len()];
        let mut patch = vec![0.; offsets.len()];
        let mut mean = patch.clone();
        let mut weights = vec![0.; self.samples.len()];
        // Log prior is the sum of patch log densities divided by patch area.
        // Diagonal mobility area/overlap gives the same drift step in the interior
        // and at the boundary. The diffusion term uses that same mobility.
        const STEP: f64 = 0.15;
        for &sigma in sigmas {
            for _ in 0..sweeps {
                forces.fill(0.);
                for &start in &starts {
                    for (v, off) in patch.iter_mut().zip(&offsets) {
                        *v = field[start + off];
                    }
                    self.posterior_mean(&patch, sigma.powi(-2), &mut weights, &mut mean)?;
                    for ((off, m), v) in offsets.iter().zip(&mean).zip(&patch) {
                        forces[start + off] += m - v;
                    }
                }
                for (i, value) in field.iter_mut().enumerate() {
                    if known[i].is_none() {
                        let mobility = offsets.len() as f64 / overlap[i];
                        *value += STEP * forces[i] / overlap[i]
                            + sigma * (2. * STEP * mobility).sqrt() * draws.normal_pair()[0];
                    }
                }
            }
        }
        if field.iter().any(|x| !x.is_finite()) {
            return Err("Synthesis overflowed; rescale the inputs");
        }
        Ok(field)
    }
}
