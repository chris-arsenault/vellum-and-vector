//! Pointwise fields in planar coordinates. Positions and lengths use the same units.
use super::mix_bits;
use crate::chance::Chance;

fn lattice(seed: Chance, x: i64, y: i64) -> u64 {
    mix_bits(mix_bits(x as u64 ^ (u64::from(seed.seed() as u32) << 32)) ^ y as u64)
}

fn positive(n: f64) -> bool {
    n.is_finite() && n > 0.
}

#[derive(Clone, Copy)]
pub struct Gradient {
    stream: Chance,
    length: f64,
}
/// Value and its analytic partial derivatives per map unit.
#[derive(Debug, Clone, Copy)]
pub struct GradientSample {
    pub value: f64,
    pub derivative: [f64; 2],
}
impl GradientSample {
    /// Divergence-free vector field obtained by rotating the potential's gradient.
    pub fn curl(self) -> [f64; 2] {
        [self.derivative[1], -self.derivative[0]]
    }
}
impl Gradient {
    pub fn new(stream: Chance, length: f64) -> Result<Self, &'static str> {
        if !positive(length) {
            return Err("Gradient spacing must be finite and positive");
        }
        Ok(Self { stream, length })
    }
    pub fn sample(&self, point: [f64; 2]) -> GradientSample {
        let [x, y] = point.map(|v| v / self.length);
        let [i, j] = [x, y].map(|v| v.floor() as i64);
        let [u, v] = [x - x.floor(), y - y.floor()];
        let fade = |t: f64| t * t * t * (t * (6. * t - 15.) + 10.);
        let slope = |t: f64| 30. * t * t * (t - 1.).powi(2);
        let (a, b) = (fade(u), fade(v));
        let mut value = 0.;
        let mut dx = 0.;
        let mut dy = 0.;
        for (oy, wy, dwy) in [(0, 1. - b, -slope(v)), (1, b, slope(v))] {
            for (ox, wx, dwx) in [(0, 1. - a, -slope(u)), (1, a, slope(u))] {
                let bits = lattice(self.stream, i.wrapping_add(ox), j.wrapping_add(oy));
                let angle = (bits >> 11) as f64 * (std::f64::consts::TAU / (1u64 << 53) as f64);
                let (gy, gx) = angle.sin_cos();
                let dot = gx * (u - ox as f64) + gy * (v - oy as f64);
                value += wx * wy * dot;
                dx += wy * (dwx * dot + wx * gx);
                dy += wx * (dwy * dot + wy * gy);
            }
        }
        GradientSample {
            value,
            derivative: [dx / self.length, dy / self.length],
        }
    }
}

/// Euclidean distances F1 and F2 in map units, and the nearest site's lattice ID.
/// F2-F1 vanishes on a Voronoi boundary. It is not the metric distance to that edge.
pub struct CellSample {
    pub nearest: f64,
    pub second: f64,
    pub cell: [i64; 2],
    pub site: [f64; 2],
}
pub struct Cellular {
    stream: Chance,
    spacing: f64,
}
impl Cellular {
    pub fn new(stream: Chance, spacing: f64) -> Result<Self, &'static str> {
        if !positive(spacing) {
            return Err("Cell spacing must be finite and positive");
        }
        Ok(Self { stream, spacing })
    }
    /// One independently jittered site per square. The containing square and
    /// the nearest face neighbour both have a site within sqrt(3.25) spacings.
    /// A square beyond the 5-by-5 stencil starts at least two spacings away.
    pub fn sample(&self, point: [f64; 2]) -> CellSample {
        let [x, y] = point.map(|v| v / self.spacing);
        let [i, j] = [x, y].map(|v| v.floor() as i64);
        let (u, v) = (x - x.floor(), y - y.floor());
        let mut result = CellSample {
            nearest: f64::INFINITY,
            second: f64::INFINITY,
            cell: [0; 2],
            site: [0.; 2],
        };
        for dy in -2..=2 {
            for dx in -2..=2 {
                let cell = [i.wrapping_add(dx), j.wrapping_add(dy)];
                let mut draws = self.stream.stream(lattice(self.stream, cell[0], cell[1]));
                let jitter = [draws.uniform(), draws.uniform()];
                let d = (dx as f64 + jitter[0] - u).powi(2) + (dy as f64 + jitter[1] - v).powi(2);
                if d < result.nearest {
                    result.second = result.nearest;
                    result.nearest = d;
                    result.cell = cell;
                    result.site = [
                        (cell[0] as f64 + jitter[0]) * self.spacing,
                        (cell[1] as f64 + jitter[1]) * self.spacing,
                    ];
                } else if d < result.second {
                    result.second = d;
                }
            }
        }
        result.nearest = result.nearest.sqrt() * self.spacing;
        result.second = result.second.sqrt() * self.spacing;
        result
    }
}

#[derive(Clone, Copy)]
pub enum FractalShape {
    Fbm,
    Turbulence,
    Ridges,
    /// Musgrave signal-weighted ridged multifractal: finer octaves are attenuated in valleys
    /// and amplified along high crests (`weight = clamp(prev_signal * gain, 0, 1)`).
    SignalRidges {
        offset: f64,
        gain: f64,
    },
}
struct Octave {
    field: Gradient,
    weight: f64,
    rotation: (f64, f64),
    offset: [f64; 2],
}
/// Finite fBm-style spectrum of rotated independent gradient fields.
pub struct Fractal {
    octaves: Vec<Octave>,
    weight_sum: f64,
    shape: FractalShape,
}
impl Fractal {
    /// Supply octave noise as a scalar input to another generator.
    pub fn field(self, pixel_span: f64) -> super::Field<'static> {
        super::Field::new(move |point| self.sample(point, pixel_span))
    }
    /// Length is the coarsest lattice spacing. Lacunarity is the frequency ratio.
    /// At each octave amplitude falls by lacunarity raised to minus Hurst exponent.
    pub fn new(
        chance: Chance,
        length: f64,
        count: usize,
        lacunarity: f64,
        hurst: f64,
        shape: FractalShape,
    ) -> Result<Self, &'static str> {
        if count == 0
            || !positive(length)
            || !positive(hurst)
            || !lacunarity.is_finite()
            || lacunarity <= 1.
        {
            return Err("Use at least one octave, positive spacing and Hurst exponent, and lacunarity above one");
        }
        let mut octaves = Vec::new();
        let mut weight_sum = 0.;
        let (mut spacing, mut weight) = (length, 1.);
        let gain = lacunarity.powf(-hurst);
        for i in 0..count {
            let stream = chance.nth(i as i32);
            let angle = stream.angle([1., 0.]);
            octaves.push(Octave {
                field: Gradient::new(stream, spacing)?,
                weight,
                rotation: angle.sin_cos(),
                offset: [stream.unit([2., 0.]), stream.unit([3., 0.])].map(|u| u * spacing),
            });
            weight_sum += weight;
            spacing /= lacunarity;
            weight *= gain;
        }
        Ok(Self {
            octaves,
            weight_sum,
            shape,
        })
    }
    /// Attenuate octave spacings between two and four pixel spans. This is a
    /// smooth level-of-detail roll-off, not an exact low-pass convolution.
    pub fn sample(&self, point: [f64; 2], pixel_span: f64) -> f64 {
        let [x, y] = point;
        let mut sum = 0.;
        let mut signal_weight = 1.;
        for o in &self.octaves {
            let pass = if pixel_span == 0. {
                1.
            } else {
                (o.field.length / (2. * pixel_span) - 1.).clamp(0., 1.)
            };
            if pass == 0. {
                break;
            }
            let (s, c) = o.rotation;
            let v = o
                .field
                .sample([c * x - s * y + o.offset[0], s * x + c * y + o.offset[1]])
                .value;
            let value = match self.shape {
                FractalShape::Fbm => v,
                FractalShape::Turbulence => v.abs(),
                FractalShape::Ridges => (1. - v.abs()).max(0.).powi(2),
                FractalShape::SignalRidges { offset, gain } => {
                    let sig = (offset - (v * std::f64::consts::SQRT_2).abs())
                        .max(0.)
                        .powi(2)
                        * signal_weight;
                    signal_weight = (sig * gain).clamp(0., 1.);
                    sig
                }
            };
            sum += value * o.weight * pass * pass * (3. - 2. * pass);
        }
        sum / self.weight_sum
    }
    /// Exact band-pass difference `sample(point, fine_span) - sample(point, coarse_span)`,
    /// skipping octaves whose roll-off weights are identical at both spans.
    pub fn sample_band(&self, point: [f64; 2], fine_span: f64, coarse_span: f64) -> f64 {
        if coarse_span <= fine_span {
            return 0.;
        }
        let [x, y] = point;
        let mut sum = 0.;
        let mut signal_weight = 1.;
        for o in &self.octaves {
            let p_fine = if fine_span == 0. {
                1.
            } else {
                (o.field.length / (2. * fine_span) - 1.).clamp(0., 1.)
            };
            if p_fine == 0. {
                break;
            }
            let p_coarse = (o.field.length / (2. * coarse_span) - 1.).clamp(0., 1.);
            let w_diff =
                p_fine * p_fine * (3. - 2. * p_fine) - p_coarse * p_coarse * (3. - 2. * p_coarse);
            let is_signal = matches!(self.shape, FractalShape::SignalRidges { .. });
            if w_diff == 0. && !is_signal {
                continue;
            }
            let (s, c) = o.rotation;
            let v = o
                .field
                .sample([c * x - s * y + o.offset[0], s * x + c * y + o.offset[1]])
                .value;
            let value = match self.shape {
                FractalShape::Fbm => v,
                FractalShape::Turbulence => v.abs(),
                FractalShape::Ridges => (1. - v.abs()).max(0.).powi(2),
                FractalShape::SignalRidges { offset, gain } => {
                    let sig = (offset - (v * std::f64::consts::SQRT_2).abs())
                        .max(0.)
                        .powi(2)
                        * signal_weight;
                    signal_weight = (sig * gain).clamp(0., 1.);
                    sig
                }
            };
            sum += value * o.weight * w_diff;
        }
        sum / self.weight_sum
    }

    /// Zero-mean band-pass contribution across `[fine_span, coarse_span]`, subtracting each
    /// octave's spatial expectation (`0.1626` for `Turbulence`, `0.7163` for `Ridges`) so
    /// adding child-unlocked octaves onto a parent baseline never introduces a positive DC bias.
    pub fn sample_band_centered(&self, point: [f64; 2], fine_span: f64, coarse_span: f64) -> f64 {
        if coarse_span <= fine_span {
            return 0.;
        }
        let [x, y] = point;
        let mut sum = 0.;
        let mut signal_weight = 1.;
        for o in &self.octaves {
            let p_fine = if fine_span == 0. {
                1.
            } else {
                (o.field.length / (2. * fine_span) - 1.).clamp(0., 1.)
            };
            if p_fine == 0. {
                break;
            }
            let p_coarse = (o.field.length / (2. * coarse_span) - 1.).clamp(0., 1.);
            let w_diff =
                p_fine * p_fine * (3. - 2. * p_fine) - p_coarse * p_coarse * (3. - 2. * p_coarse);
            let is_signal = matches!(self.shape, FractalShape::SignalRidges { .. });
            if w_diff == 0. && !is_signal {
                continue;
            }
            let (s, c) = o.rotation;
            let v = o
                .field
                .sample([c * x - s * y + o.offset[0], s * x + c * y + o.offset[1]])
                .value;
            let centered = match self.shape {
                FractalShape::Fbm => v,
                FractalShape::Turbulence => v.abs() - 0.1626,
                FractalShape::Ridges => (1. - v.abs()).max(0.).powi(2) - 0.7163,
                FractalShape::SignalRidges { offset, gain } => {
                    let sig = (offset - (v * std::f64::consts::SQRT_2).abs())
                        .max(0.)
                        .powi(2)
                        * signal_weight;
                    let mean = (offset - 0.23).max(0.).powi(2) * signal_weight;
                    signal_weight = (sig * gain).clamp(0., 1.);
                    sig - mean
                }
            };
            sum += centered * o.weight * w_diff;
        }
        sum / self.weight_sum
    }
}

#[cfg(test)]
mod centered_band_tests {
    use super::*;

    #[test]
    fn sample_band_centered_has_near_zero_spatial_mean_across_all_shapes() {
        let base = Chance::of(77, 0x4c19);
        for (label, shape) in [
            ("fbm", FractalShape::Fbm),
            ("turbulence", FractalShape::Turbulence),
            ("ridges", FractalShape::Ridges),
        ] {
            let f = Fractal::new(base, 16_000., 10, 2., 0.75, shape).unwrap();
            let mut sum = 0.0;
            let n = 40;
            for j in 0..n {
                for i in 0..n {
                    let p = [i as f64 * 1_750., j as f64 * 1_750.];
                    sum += f.sample_band_centered(p, 120., 2_400.);
                }
            }
            let mean = sum / (n * n) as f64;
            assert!(
                mean.abs() < 0.015,
                "{label} sample_band_centered drifted from zero mean: {mean:.4}"
            );
        }
    }
}
