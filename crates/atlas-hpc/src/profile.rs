//! Packed 1D prefix-integral profile for $O(\log n)$ multi-window drop, grade, and
//! local-vs-background contrast queries over sampled courses and corridors.

/// Reusable packed prefix-integral scratch over an ordered sequence of 1D stations.
///
/// Tracks cumulative arc-length, positive monotonic descent (so upstream noise bumps never
/// cancel real drops), and trapezoidal value integrals without per-query heap allocations.
#[derive(Clone, Debug, Default)]
pub struct PrefixProfile {
    arc_m: Vec<f64>,
    values: Vec<f64>,
    prefix_drop: Vec<f64>,
    prefix_integral: Vec<f64>,
}

impl PrefixProfile {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(stations: usize) -> Self {
        Self {
            arc_m: Vec::with_capacity(stations),
            values: Vec::with_capacity(stations),
            prefix_drop: Vec::with_capacity(stations),
            prefix_integral: Vec::with_capacity(stations),
        }
    }

    /// Populate the profile from cumulative station distances `arc_m` and scalar `values`
    /// (typically elevation in metres). Non-decreasing distances are clamped monotonically.
    pub fn rebuild(&mut self, arc_m: &[f64], values: &[f64]) {
        let n = arc_m.len().min(values.len());
        self.arc_m.clear();
        self.values.clear();
        self.prefix_drop.clear();
        self.prefix_integral.clear();
        if n == 0 {
            return;
        }
        self.arc_m.reserve(n);
        self.values.reserve(n);
        self.prefix_drop.reserve(n);
        self.prefix_integral.reserve(n);

        let first_s = arc_m[0].max(0.);
        let first_v = values[0];
        self.arc_m.push(first_s);
        self.values.push(first_v);
        self.prefix_drop.push(0.);
        self.prefix_integral.push(0.);

        let mut cum_drop = 0.;
        let mut cum_int = 0.;
        let mut prev_s = first_s;
        let mut prev_v = first_v;
        for i in 1..n {
            let s = arc_m[i].max(prev_s);
            let v = values[i];
            let ds = s - prev_s;
            if prev_v > v {
                cum_drop += prev_v - v;
            }
            cum_int += 0.5 * (prev_v + v) * ds;
            self.arc_m.push(s);
            self.values.push(v);
            self.prefix_drop.push(cum_drop);
            self.prefix_integral.push(cum_int);
            prev_s = s;
            prev_v = v;
        }
    }

    pub fn len(&self) -> usize {
        self.arc_m.len()
    }

    pub fn is_empty(&self) -> bool {
        self.arc_m.is_empty()
    }

    pub fn start_m(&self) -> f64 {
        self.arc_m.first().copied().unwrap_or(0.)
    }

    pub fn end_m(&self) -> f64 {
        self.arc_m.last().copied().unwrap_or(0.)
    }

    pub fn total_length_m(&self) -> f64 {
        (self.end_m() - self.start_m()).max(0.)
    }

    pub fn arc_slice(&self) -> &[f64] {
        &self.arc_m
    }

    pub fn value_slice(&self) -> &[f64] {
        &self.values
    }

    pub fn arc_at(&self, idx: usize) -> f64 {
        self.arc_m[idx]
    }

    pub fn value_at(&self, idx: usize) -> f64 {
        self.values[idx]
    }

    /// Interpolated scalar value at distance `s_m` along the profile.
    pub fn value_at_distance(&self, s_m: f64) -> f64 {
        Self::interp(&self.arc_m, &self.values, s_m)
    }

    /// Cumulative downward drop over `[start_m, end_m]`, ignoring any upward noise ripples.
    pub fn positive_drop(&self, start_m: f64, end_m: f64) -> f64 {
        if self.arc_m.len() < 2 || end_m <= start_m {
            return 0.;
        }
        let lo = start_m.clamp(self.start_m(), self.end_m());
        let hi = end_m.clamp(lo, self.end_m());
        (Self::interp(&self.arc_m, &self.prefix_drop, hi)
            - Self::interp(&self.arc_m, &self.prefix_drop, lo))
        .max(0.)
    }

    /// Net signed descent `value(start_m) - value(end_m)`.
    pub fn net_drop(&self, start_m: f64, end_m: f64) -> f64 {
        if self.arc_m.is_empty() || end_m <= start_m {
            return 0.;
        }
        let lo = start_m.clamp(self.start_m(), self.end_m());
        let hi = end_m.clamp(lo, self.end_m());
        self.value_at_distance(lo) - self.value_at_distance(hi)
    }

    /// Mean downward grade (`positive_drop / window_span`) over `[start_m, end_m]`.
    pub fn mean_grade(&self, start_m: f64, end_m: f64) -> f64 {
        if self.arc_m.len() < 2 {
            return 0.;
        }
        let lo = start_m.clamp(self.start_m(), self.end_m());
        let hi = end_m.clamp(lo, self.end_m());
        let span = hi - lo;
        if span <= 1e-6 {
            0.
        } else {
            self.positive_drop(lo, hi) / span
        }
    }

    /// Mean scalar value over `[start_m, end_m]` from the trapezoidal prefix integral.
    pub fn mean_value(&self, start_m: f64, end_m: f64) -> f64 {
        if self.arc_m.is_empty() {
            return 0.;
        }
        let lo = start_m.clamp(self.start_m(), self.end_m());
        let hi = end_m.clamp(lo, self.end_m());
        let span = hi - lo;
        if span <= 1e-6 {
            self.value_at_distance(lo)
        } else {
            (Self::interp(&self.arc_m, &self.prefix_integral, hi)
                - Self::interp(&self.arc_m, &self.prefix_integral, lo))
                / span
        }
    }

    /// Ratio of short-window grade around `center_m` to background-window grade around
    /// `center_m`. Distinguishes localized knickpoints (`>> 1.0`) from uniform steep slopes (`~1.0`).
    pub fn grade_contrast(
        &self,
        center_m: f64,
        short_window_m: f64,
        background_window_m: f64,
    ) -> f64 {
        let half_short = 0.5 * short_window_m.max(1e-3);
        let half_bg = 0.5 * background_window_m.max(short_window_m.max(1e-3));
        let short_grade = self.mean_grade(center_m - half_short, center_m + half_short);
        let bg_grade = self.mean_grade(center_m - half_bg, center_m + half_bg);
        if short_grade <= 0. {
            0.
        } else {
            short_grade / bg_grade.max(1e-5)
        }
    }

    fn interp(xs: &[f64], ys: &[f64], x: f64) -> f64 {
        let Some(&first_x) = xs.first() else {
            return 0.;
        };
        if x <= first_x || xs.len() == 1 {
            return ys[0];
        }
        let last = xs.len() - 1;
        if x >= xs[last] {
            return ys[last];
        }
        let hi = xs.partition_point(|&s| s < x);
        if hi == 0 {
            return ys[0];
        }
        let lo = hi - 1;
        let span = xs[hi] - xs[lo];
        if span <= 1e-9 {
            ys[hi]
        } else {
            let t = ((x - xs[lo]) / span).clamp(0., 1.);
            ys[lo] + (ys[hi] - ys[lo]) * t
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_profile_separates_localized_knickpoint_from_uniform_steep_slope() {
        let mut uniform = PrefixProfile::with_capacity(21);
        let arc: Vec<f64> = (0..=20).map(|i| i as f64 * 100.).collect();
        let slope_vals: Vec<f64> = arc.iter().map(|&s| 400. - 0.10 * s).collect();
        uniform.rebuild(&arc, &slope_vals);
        assert!((uniform.positive_drop(0., 2_000.) - 200.).abs() < 1e-6);
        assert!((uniform.grade_contrast(1_000., 200., 1_600.) - 1.0).abs() < 0.05);

        let mut stepped = PrefixProfile::new();
        let step_vals: Vec<f64> = arc
            .iter()
            .map(|&s| {
                let gentle = 400. - 0.008 * s;
                if s >= 1_000. {
                    gentle - 65.
                } else {
                    gentle
                }
            })
            .collect();
        stepped.rebuild(&arc, &step_vals);
        assert!(
            stepped.grade_contrast(950., 200., 1_600.) > 4.5,
            "localized escarpment step must stand out sharply over background grade"
        );
    }
}
