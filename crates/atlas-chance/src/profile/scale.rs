//! A quantity that depends on physical length.

/// A value given at a few lengths in metres and read at any length between them, linear in
/// the logarithm of length and constant beyond the first and last. A profile states every
/// scale-dependent figure this way, so a world and a region read the same curve at
/// their own lengths and see the organisation each scale should show.
#[derive(Clone, Debug, PartialEq)]
pub struct ScaleCurve {
    /// (log₂ metres, value), in increasing length.
    knots: Vec<(f64, f64)>,
}

impl ScaleCurve {
    /// From (metres, value) pairs in any order. Lengths must be positive.
    pub fn new(points: &[(f64, f64)]) -> Self {
        let mut knots: Vec<(f64, f64)> = points
            .iter()
            .filter(|(m, v)| *m > 0. && m.is_finite() && v.is_finite())
            .map(|&(m, v)| (m.log2(), v))
            .collect();
        knots.sort_by(|a, b| a.0.total_cmp(&b.0));
        knots.dedup_by(|a, b| a.0 == b.0);
        Self { knots }
    }
    /// The same value at every length.
    pub fn flat(value: f64) -> Self {
        Self {
            knots: vec![(0., value)],
        }
    }
    /// The value at `metres`.
    pub fn at(&self, metres: f64) -> f64 {
        let x = metres.max(f64::MIN_POSITIVE).log2();
        let k = &self.knots;
        match k.len() {
            0 => 0.,
            1 => k[0].1,
            _ if x <= k[0].0 => k[0].1,
            n if x >= k[n - 1].0 => k[n - 1].1,
            _ => {
                let i = k.partition_point(|p| p.0 <= x);
                let (a, b) = (k[i - 1], k[i]);
                a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0)
            }
        }
    }
    /// `t` of the way from `self` to `other` at every length either names.
    pub fn mix(&self, other: &Self, t: f64) -> Self {
        let mut lengths: Vec<f64> = self.knots.iter().chain(&other.knots).map(|k| k.0).collect();
        lengths.sort_by(f64::total_cmp);
        lengths.dedup();
        let points: Vec<(f64, f64)> = lengths
            .into_iter()
            .map(|l| {
                let m = l.exp2();
                (m, self.at(m) + (other.at(m) - self.at(m)) * t)
            })
            .collect();
        Self::new(&points)
    }
    /// Every value multiplied by `factor`.
    pub fn scaled(&self, factor: f64) -> Self {
        Self {
            knots: self.knots.iter().map(|&(l, v)| (l, v * factor)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_between_knots_in_log_length_and_holds_beyond_them() {
        let c = ScaleCurve::new(&[(1_000., 1.), (4_000., 3.)]);
        assert_eq!(c.at(100.), 1.);
        assert!((c.at(2_000.) - 2.).abs() < 1e-12);
        assert_eq!(c.at(1e6), 3.);
    }

    #[test]
    fn a_mix_lies_between_its_curves_at_every_length() {
        let a = ScaleCurve::new(&[(1_000., 0.), (8_000., 4.)]);
        let b = ScaleCurve::flat(2.);
        let m = a.mix(&b, 0.25);
        for l in [500., 1_000., 3_000., 8_000., 20_000.] {
            let want = a.at(l) * 0.75 + b.at(l) * 0.25;
            assert!((m.at(l) - want).abs() < 1e-9, "{l}: {} vs {want}", m.at(l));
        }
    }
}
