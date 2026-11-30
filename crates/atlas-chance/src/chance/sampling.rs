//! Independent, named streams for a feature, trial or spatial window.
use super::Chance;
use crate::noise::mix_bits;
use atlas_map::Bounds;
use std::collections::BTreeSet;

const STRIDE: u64 = 0x9e3779b97f4a7c15;

/// Local SplitMix64 stream. A variable-length draw only advances this instance.
pub struct Draws {
    state: u64,
}
impl Draws {
    /// Uniform in the open unit interval, including after floating-point rounding.
    pub fn uniform(&mut self) -> f64 {
        self.state = self.state.wrapping_add(STRIDE);
        ((mix_bits(self.state) >> 12) as f64 + 0.5) / 4_503_599_627_370_496.
    }

    /// Two independent standard normal variates by the Box–Muller transform.
    pub fn normal_pair(&mut self) -> [f64; 2] {
        let radius = (-2. * self.uniform().ln()).sqrt();
        let (s, c) = (std::f64::consts::TAU * self.uniform()).sin_cos();
        [radius * c, radius * s]
    }

    /// Exact Ornstein–Uhlenbeck transition. Units of dt and correlation time match.
    /// Deviation is the stationary standard deviation.
    pub fn mean_reverting(
        &mut self,
        current: f64,
        mean: f64,
        deviation: f64,
        dt: f64,
        correlation_time: f64,
    ) -> Result<f64, &'static str> {
        if ![current, mean, deviation, dt, correlation_time]
            .iter()
            .all(|v| v.is_finite())
            || deviation < 0.
            || dt < 0.
            || correlation_time <= 0.
        {
            return Err("Use finite levels, nonnegative time and deviation, and a positive correlation time");
        }
        let lag = dt / correlation_time;
        let lost = -(-lag).exp_m1();
        let innovation = (-(-2. * lag).exp_m1()).sqrt();
        Ok((1. - lost) * current + lost * mean + deviation * innovation * self.normal_pair()[0])
    }
}

impl Chance {
    pub fn stream(self, id: u64) -> Draws {
        Draws {
            state: mix_bits(mix_bits(id) ^ u64::from(self.seed() as u32)),
        }
    }

    /// Plackett–Luce sampling without replacement via Gumbel top-k. Each positive
    /// weight has its own keyed draw, so input order does not enter the sample.
    pub fn weighted_sample(
        self,
        items: impl IntoIterator<Item = (u64, f64)>,
        count: usize,
    ) -> Result<Vec<u64>, &'static str> {
        let mut seen = BTreeSet::new();
        let mut scores = Vec::new();
        for (id, weight) in items {
            if !weight.is_finite() || weight < 0. || !seen.insert(id) {
                return Err("Weights must be finite and nonnegative and item IDs unique");
            }
            if weight > 0. {
                let score = weight.ln() - (-self.stream(id).uniform().ln()).ln();
                scores.push((score, id));
            }
        }
        scores.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        Ok(scores.into_iter().take(count).map(|(_, id)| id).collect())
    }

    /// Inhomogeneous Poisson point process on a rectangle by thinning. Both
    /// intensity and its supplied upper bound are events per square map unit.
    /// The caller supplies a valid envelope everywhere on the rectangle.
    pub fn poisson_points(
        self,
        window: u64,
        Bounds(w, s, e, n): Bounds,
        upper: f64,
        intensity: impl Fn([f64; 2]) -> f64,
    ) -> Result<Vec<[f64; 2]>, &'static str> {
        let area = (e - w) * (n - s);
        let mass = area * upper;
        if ![w, s, e, n, upper, area, mass]
            .iter()
            .all(|x| x.is_finite())
            || w >= e
            || s >= n
            || upper < 0.
        {
            return Err("Use a finite positive rectangle and a finite nonnegative rate bound");
        }
        let mut draws = self.stream(window);
        let mut events = Vec::new();
        let mut time = -draws.uniform().ln();
        while time < mass {
            let p = [w + (e - w) * draws.uniform(), s + (n - s) * draws.uniform()];
            let rate = intensity(p);
            if !(0. ..=upper).contains(&rate) {
                return Err("The intensity lies outside its supplied envelope");
            }
            if draws.uniform() < rate / upper {
                events.push(p);
            }
            time -= draws.uniform().ln();
        }
        Ok(events)
    }
}
