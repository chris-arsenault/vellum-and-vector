//! Scalar field sockets. Bind the sources once, then evaluate in map coordinates.
use std::{collections::BTreeMap, sync::Arc};

/// Coordinates outside a sampled axis either hold its last value or wrap by the tile width.
#[derive(Clone, Copy)]
pub enum Edge {
    Clamp,
    Repeat,
}

/// A scalar function of a point in a shared coordinate frame. A clone shares the source.
#[derive(Clone)]
pub struct Field<'a>(Arc<dyn Fn([f64; 2]) -> f64 + Send + Sync + 'a>);

impl<'a> Field<'a> {
    pub fn new(f: impl Fn([f64; 2]) -> f64 + Send + Sync + 'a) -> Self {
        Self(Arc::new(f))
    }
    pub fn sample(&self, point: [f64; 2]) -> f64 {
        (self.0)(point)
    }

    /// Row-major finite values at grid points, with origin at the first sample centre.
    /// Borrow a slice or move the backing buffer into the field.
    pub fn raster(
        values: impl AsRef<[f64]> + Send + Sync + 'a,
        size: [usize; 2],
        origin: [f64; 2],
        spacing: [f64; 2],
        edges: [Edge; 2],
    ) -> Result<Self, &'static str> {
        let [w, h] = size;
        if w == 0
            || h == 0
            || w.checked_mul(h) != Some(values.as_ref().len())
            || !values.as_ref().iter().all(|v| v.is_finite())
            || !origin.iter().all(|v| v.is_finite())
            || !spacing.iter().all(|v| v.is_finite() && *v > 0.)
        {
            return Err(
                "Raster needs a finite rectangular grid, finite origin and positive spacing",
            );
        }
        Ok(Self::new(move |p| {
            let at = |k: usize| {
                let n = size[k];
                let t = (p[k] - origin[k]) / spacing[k];
                let t = match edges[k] {
                    Edge::Clamp => t.clamp(0., (n - 1) as f64),
                    Edge::Repeat => {
                        let r = t.rem_euclid(n as f64);
                        if r == n as f64 {
                            0.
                        } else {
                            r
                        }
                    }
                };
                let i = (t.floor() as usize).min(n - 1);
                let j = match edges[k] {
                    Edge::Clamp => (i + 1).min(n - 1),
                    Edge::Repeat => (i + 1) % n,
                };
                (i, j, t - t.floor())
            };
            let (x, xx, u) = at(0);
            let (y, yy, v) = at(1);
            let data = values.as_ref();
            let row = |j: usize| (1. - u) * data[j * w + x] + u * data[j * w + xx];
            (1. - v) * row(y) + v * row(yy)
        }))
    }

    /// Bias plus an arbitrary number of weighted sources in their common coordinates.
    pub fn weighted(bias: f64, terms: impl IntoIterator<Item = (f64, Self)>) -> Self {
        let terms: Vec<_> = terms.into_iter().collect();
        Self::new(move |p| {
            terms
                .iter()
                .fold(bias, |v, (w, f)| w.mul_add(f.sample(p), v))
        })
    }
    pub fn product(self, other: Self) -> Self {
        Self::new(move |p| self.sample(p) * other.sample(p))
    }
    /// Central difference in direction `axis` (0 = x, 1 = y), in value per map unit.
    pub fn derivative(self, axis: usize, step: f64) -> Result<Self, &'static str> {
        if axis > 1 || !step.is_finite() || step <= 0. {
            return Err("Use axis 0 or 1 and positive finite difference spacing");
        }
        Ok(Self::new(move |p| {
            let mut lo = p;
            let mut hi = p;
            lo[axis] -= step;
            hi[axis] += step;
            (self.sample(hi) - self.sample(lo)) / (2. * step)
        }))
    }
    /// Sample this field at a displacement supplied by two other fields, in map units.
    pub fn displaced(self, offset: [Self; 2]) -> Self {
        Self::new(move |[x, y]| {
            self.sample([x + offset[0].sample([x, y]), y + offset[1].sample([x, y])])
        })
    }
}
impl From<f64> for Field<'_> {
    fn from(value: f64) -> Self {
        Self::new(move |_| value)
    }
}

/// A dataset collection with caller-defined names. Resolving a socket clones a handle once.
#[derive(Default)]
pub struct FieldInputs<'a>(BTreeMap<String, Field<'a>>);
impl<'a> FieldInputs<'a> {
    pub fn new<K: Into<String>>(
        inputs: impl IntoIterator<Item = (K, Field<'a>)>,
    ) -> Result<Self, String> {
        let mut fields = BTreeMap::new();
        for (name, field) in inputs {
            let name = name.into();
            if fields.contains_key(&name) {
                return Err(format!("Duplicate field {name}"));
            }
            fields.insert(name, field);
        }
        Ok(Self(fields))
    }
    pub fn get(&self, name: &str) -> Result<Field<'a>, String> {
        self.0
            .get(name)
            .cloned()
            .ok_or_else(|| format!("Missing field {name}"))
    }
}
