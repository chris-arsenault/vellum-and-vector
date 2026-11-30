//! Random Fourier approximation to an anisotropic squared-exponential covariance.
//! Conditional simulation uses the actual finite feature covariance throughout.
use crate::chance::Chance;

#[derive(Clone, Copy)]
pub struct Observation {
    pub point: [f64; 2],
    pub value: f64,
    /// Independent observation error in the same standardized units as value.
    /// Zero means exact.
    pub deviation: f64,
}

pub struct GaussianSpectrum {
    frequencies: Vec<[f64; 2]>,
}
pub struct GaussianField {
    waves: Vec<([f64; 2], [f64; 2])>,
}

fn phase(w: [f64; 2], p: [f64; 2]) -> f64 {
    w[0] * p[0] + w[1] * p[1]
}

impl GaussianSpectrum {
    /// One unit of prior variance. Correlation lengths follow the axis at
    /// bearing radians and its perpendicular. Keep the spectrum for many rolls.
    pub fn new(
        basis: Chance,
        lengths: [f64; 2],
        bearing: f64,
        modes: usize,
    ) -> Result<Self, &'static str> {
        if !bearing.is_finite() || modes == 0 || lengths.iter().any(|x| !x.is_finite() || *x <= 0.)
        {
            return Err(
                "Supply positive correlation lengths, a finite bearing and at least one mode",
            );
        }
        let (s, c) = bearing.sin_cos();
        let frequencies = (0..modes)
            .map(|k| {
                let [u, v] = basis.stream(k as u64).normal_pair();
                let (u, v) = (u / lengths[0], v / lengths[1]);
                [c * u - s * v, s * u + c * v]
            })
            .collect();
        Ok(Self { frequencies })
    }

    /// The covariance for this finite spectrum, including its far-field sampling error.
    pub fn covariance(&self, a: [f64; 2], b: [f64; 2]) -> f64 {
        let d = [a[0] - b[0], a[1] - b[1]];
        self.frequencies
            .iter()
            .map(|w| phase(*w, d).cos())
            .sum::<f64>()
            / self.frequencies.len() as f64
    }

    /// Draw one realization conditional on all observations together. Sampling
    /// many points afterward costs O(modes) per point regardless of pin count.
    pub fn draw(
        &self,
        roll: Chance,
        observations: &[Observation],
    ) -> Result<GaussianField, &'static str> {
        if observations.iter().any(|o| {
            !o.value.is_finite()
                || !o.point.iter().all(|v| v.is_finite())
                || !o.deviation.powi(2).is_finite()
                || o.deviation < 0.
        }) {
            return Err("Observations require finite positions, values and nonnegative error");
        }
        let mut pins = observations.to_vec();
        pins.sort_by(|a, b| {
            a.point[0]
                .total_cmp(&b.point[0])
                .then(a.point[1].total_cmp(&b.point[1]))
                .then(a.deviation.total_cmp(&b.deviation))
                .then(a.value.total_cmp(&b.value))
        });
        let n = self.frequencies.len() as f64;
        let coefficients = roll.about(b"spectral amplitudes");
        let mut field = GaussianField {
            waves: self
                .frequencies
                .iter()
                .enumerate()
                .map(|(i, w)| {
                    (
                        *w,
                        coefficients
                            .stream(i as u64)
                            .normal_pair()
                            .map(|v| v / n.sqrt()),
                    )
                })
                .collect(),
        };
        let errors = roll.about(b"observation errors");
        let mut residual: Vec<_> = pins
            .iter()
            .enumerate()
            .map(|(i, o)| {
                o.value
                    - field.sample(o.point)
                    - o.deviation * errors.stream(i as u64).normal_pair()[0]
            })
            .collect();
        solve_covariance(&mut residual, |i, j| {
            self.covariance(pins[i].point, pins[j].point)
                + if i == j {
                    pins[i].deviation.powi(2)
                } else {
                    0.
                }
        })?;
        for (w, ab) in &mut field.waves {
            for (o, weight) in pins.iter().zip(&residual) {
                let (s, c) = phase(*w, o.point).sin_cos();
                ab[0] += weight * c / n;
                ab[1] += weight * s / n;
            }
        }
        Ok(field)
    }
}
impl GaussianField {
    pub fn sample(&self, point: [f64; 2]) -> f64 {
        self.waves
            .iter()
            .map(|(w, [a, b])| {
                let (s, c) = phase(*w, point).sin_cos();
                a * c + b * s
            })
            .sum()
    }
}

/// Dense lower Cholesky for the small point-observation system. Unresolved
/// hard constraints are an error; silently regularizing would move exact pins.
fn solve_covariance(
    rhs: &mut [f64],
    entry: impl Fn(usize, usize) -> f64,
) -> Result<(), &'static str> {
    let n = rhs.len();
    let mut lower = vec![0.; n.checked_mul(n).ok_or("Observation matrix too large")?];
    for i in 0..n {
        for j in 0..=i {
            let sum: f64 = (0..j).map(|k| lower[i * n + k] * lower[j * n + k]).sum();
            let value = entry(i, j) - sum;
            lower[i * n + j] = if i == j {
                if !value.is_finite() || value <= f64::EPSILON * n as f64 * entry(i, i) {
                    return Err("Singular observation system: merge coincident hard pins, increase modes or supply measured uncertainty");
                }
                value.sqrt()
            } else {
                value / lower[j * n + j]
            };
        }
        let back: f64 = (0..i).map(|j| lower[i * n + j] * rhs[j]).sum();
        rhs[i] = (rhs[i] - back) / lower[i * n + i];
    }
    for i in (0..n).rev() {
        let back: f64 = (i + 1..n).map(|j| lower[j * n + i] * rhs[j]).sum();
        rhs[i] = (rhs[i] - back) / lower[i * n + i];
    }
    Ok(())
}
