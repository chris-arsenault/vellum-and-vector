//! Polynomial iteration, contractive affine iteration and parametric harmonic curves.
use super::Field;
use crate::chance::Draws;
use rustfft::num_complex::Complex64;

#[derive(Clone, Copy)]
pub enum OrbitPlane {
    /// Start at the supplied complex coordinate (the dynamical plane).
    Julia,
    /// Start at zero and add the coordinate to the constant term (the parameter plane).
    Parameter,
}

/// A monic polynomial of degree d >= 2, with field-valued complex coefficients.
/// Coefficients are ordered from constant through degree d-1. Each is sampled
/// once at the physical point and held throughout its orbit.
pub struct PolynomialFractal<'a> {
    plane: OrbitPlane,
    terms: Vec<[Field<'a>; 2]>,
    iterations: usize,
}
impl<'a> PolynomialFractal<'a> {
    pub fn new(
        plane: OrbitPlane,
        terms: Vec<[Field<'a>; 2]>,
        iterations: usize,
    ) -> Result<Self, &'static str> {
        if terms.len() < 2 || iterations == 0 {
            return Err(
                "Supply a polynomial of degree at least two and a positive iteration budget",
            );
        }
        Ok(Self {
            plane,
            terms,
            iterations,
        })
    }
    pub fn mandelbrot(iterations: usize) -> Result<Self, &'static str> {
        Self::new(
            OrbitPlane::Parameter,
            vec![[0.0.into(), 0.0.into()]; 2],
            iterations,
        )
    }
    pub fn julia(constant: [Field<'a>; 2], iterations: usize) -> Result<Self, &'static str> {
        Self::new(
            OrbitPlane::Julia,
            vec![constant, [0.0.into(), 0.0.into()]],
            iterations,
        )
    }

    /// Expose escape time as another field socket. Coordinates map physical space to
    /// the complex plane. Unescaped samples have value budget + 1, invalid samples NaN.
    pub fn escape_field(self, coordinates: [Field<'a>; 2]) -> Field<'a> {
        Field::new(move |point| {
            let pixel = coordinates.each_ref().map(|f| f.sample(point));
            match self.sampler()(point, pixel) {
                Ok(Some(n)) => n as f64,
                Ok(None) => self.iterations as f64 + 1.,
                Err(_) => f64::NAN,
            }
        })
    }

    /// Reuses one coefficient buffer across points. Result is the first escaping iterate
    /// (possibly zero in the Julia plane), or None when the budget is exhausted.
    pub fn sampler(
        &self,
    ) -> impl FnMut([f64; 2], [f64; 2]) -> Result<Option<usize>, &'static str> + '_ {
        let mut c = Vec::with_capacity(self.terms.len());
        move |point, coordinate| {
            if !point.iter().chain(&coordinate).all(|v| v.is_finite()) {
                return Err("Orbit coordinates must be finite");
            }
            c.clear();
            c.extend(
                self.terms
                    .iter()
                    .map(|[x, y]| Complex64::new(x.sample(point), y.sample(point))),
            );
            let pixel = Complex64::new(coordinate[0], coordinate[1]);
            let mut z = match self.plane {
                OrbitPlane::Parameter => {
                    c[0] += pixel;
                    Complex64::ZERO
                }
                OrbitPlane::Julia => pixel,
            };
            // For r > 1 + sum |a_k|, |P(z)| >= r^(d-1) (r - sum |a_k|) > r.
            let radius = 1. + c.iter().map(|a| a.norm()).sum::<f64>();
            if !radius.is_finite() {
                return Err("Polynomial coefficients exceed finite arithmetic");
            }
            for n in 0..=self.iterations {
                if !z.is_finite() {
                    return Err("Polynomial orbit exceeded finite arithmetic");
                }
                if z.norm() > radius {
                    return Ok(Some(n));
                }
                if n < self.iterations {
                    z = c.iter().rev().fold(Complex64::ONE, |v, a| v * z + a);
                }
            }
            Ok(None)
        }
    }
}

/// Two sinusoidal oscillators. Frequencies are cycles per parameter unit,
/// phases are radians. Rational frequency ratios give closed Lissajous curves.
pub struct Lissajous<'a> {
    pub amplitudes: [Field<'a>; 2],
    pub frequencies: [Field<'a>; 2],
    pub phases: [Field<'a>; 2],
}
impl Lissajous<'_> {
    /// Freeze the local controls at the anchor. Evaluate positions relative to the curve centre.
    pub fn curve(&self, anchor: [f64; 2]) -> Result<impl Fn(f64) -> [f64; 2], &'static str> {
        let controls = |v: &[Field<'_>; 2]| v.each_ref().map(|f| f.sample(anchor));
        let a = controls(&self.amplitudes);
        let f = controls(&self.frequencies);
        let phi = controls(&self.phases);
        if !a.iter().chain(&f).chain(&phi).all(|x| x.is_finite()) {
            return Err("Harmonic controls must be finite");
        }
        Ok(move |t: f64| {
            std::array::from_fn(|i| a[i] * (std::f64::consts::TAU * f[i] * t + phi[i]).sin())
        })
    }
}

/// One map x -> Ax + b, with dataset-conditioned translation and sampling mass.
pub struct AffineBranch<'a> {
    pub matrix: [[f64; 2]; 2],
    pub offset: [Field<'a>; 2],
    pub weight: Field<'a>,
}

/// A finite iterated function system of strict Euclidean contractions.
pub struct AffineSystem<'a>(Vec<AffineBranch<'a>>);
impl<'a> AffineSystem<'a> {
    pub fn new(branches: Vec<AffineBranch<'a>>) -> Result<Self, &'static str> {
        if branches.is_empty() {
            return Err("An affine system needs at least one branch");
        }
        for branch in &branches {
            let [[a, b], [c, d]] = branch.matrix;
            let norm = 0.5 * ((a + d).hypot(c - b) + (a - d).hypot(c + b));
            if !norm.is_finite() || norm >= 1. {
                return Err("Each affine branch must be a strict contraction");
            }
        }
        Ok(Self(branches))
    }
    /// Sample each branch's translation and mass at the anchor, then run the chaos game.
    /// Skip a caller-chosen burn-in before accumulating the invariant measure.
    pub fn orbit(
        &self,
        anchor: [f64; 2],
        start: [f64; 2],
        mut draws: Draws,
    ) -> Result<impl Iterator<Item = [f64; 2]>, &'static str> {
        let mut total = 0.;
        let mut maps = Vec::new();
        if !start.iter().all(|v| v.is_finite()) {
            return Err("The initial point must be finite");
        }
        for b in &self.0 {
            let offset = b.offset.each_ref().map(|f| f.sample(anchor));
            let mass = b.weight.sample(anchor);
            if !mass.is_finite() || mass < 0. || !offset.iter().all(|v| v.is_finite()) {
                return Err("Use finite offsets and nonnegative finite branch masses");
            }
            if mass > 0. {
                total += mass;
                maps.push((total, b.matrix, offset));
            }
        }
        if total == 0. || !total.is_finite() {
            return Err("The system needs positive finite total mass");
        }
        let mut p = start;
        Ok(std::iter::from_fn(move || {
            let cut = draws.uniform() * total;
            let i = maps.partition_point(|m| m.0 <= cut).min(maps.len() - 1);
            let (_, matrix, offset) = maps[i];
            p = std::array::from_fn(|k| matrix[k][0] * p[0] + matrix[k][1] * p[1] + offset[k]);
            Some(p)
        }))
    }
}
