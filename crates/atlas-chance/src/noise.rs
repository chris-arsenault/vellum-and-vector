//! Spatial noise and conditional simulation for scalar and directional atlas fields.
//!
//! This is the arithmetic beneath [`crate::chance`]. A generation rule does not call it:
//! it takes its draws, fields, choices, spreads and walks from `chance`, and the
//! architecture suite fails a file that adds a call here.
mod basis;
mod cascade;
mod dynamics;
mod fields;
mod gabor;
mod gaussian;
mod patches;
mod pyramid;
mod spectral;
pub use basis::{CellSample, Cellular, Fractal, FractalShape, Gradient, GradientSample};
pub use cascade::LognormalCascade;
pub use dynamics::{AffineBranch, AffineSystem, Lissajous, OrbitPlane, PolynomialFractal};
pub use fields::{Edge, Field, FieldInputs};
pub use gabor::{Gabor, GaborControl};
pub use gaussian::{GaussianField, GaussianSpectrum, Observation};
pub use patches::PatchPrior;
pub use pyramid::PatchPyramid;
pub use spectral::{FreeNoise, PowerSpectrum};

/// Coordinates for sampling a horizontally periodic world or a planar region.
pub trait NoiseSpace {
    fn periodic_width(&self) -> Option<f64>;
    fn origin(&self) -> [f64; 2];
}
impl<S: NoiseSpace> NoiseSpace for std::rc::Rc<S> {
    fn periodic_width(&self) -> Option<f64> {
        self.as_ref().periodic_width()
    }
    fn origin(&self) -> [f64; 2] {
        self.as_ref().origin()
    }
}
/// A periodic frame in physical coordinates.
pub struct PeriodicFrame {
    pub width: f64,
    pub origin: [f64; 2],
}
impl NoiseSpace for PeriodicFrame {
    fn periodic_width(&self) -> Option<f64> {
        Some(self.width)
    }
    fn origin(&self) -> [f64; 2] {
        self.origin
    }
}
fn word(value: f64) -> u32 {
    value.trunc().rem_euclid(4_294_967_296.0) as u32
}
pub fn hash_unit(salt: i32, x: f64, y: f64) -> f64 {
    let coordinates = (u64::from(word(x)) << 32) | u64::from(word(y));
    mixed_unit(coordinates.wrapping_add(u64::from(salt as u32).wrapping_mul(0x9e37_79b9_7f4a_7c15)))
}
pub(crate) fn mix_bits(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}
fn mixed_unit(value: u64) -> f64 {
    (mix_bits(value) >> 11) as f64 / 9_007_199_254_740_992.0
}
pub fn hash_signed(salt: i32, x: f64, y: f64) -> f64 {
    hash_unit(salt, x, y) * 2.0 - 1.0
}
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn smooth(value: f64) -> f64 {
    value * value * (3.0 - 2.0 * value)
}
fn value_noise(x: f64, y: f64, salt: i32) -> f64 {
    let (x0, y0) = (x.floor(), y.floor());
    let (tx, ty) = (smooth(x - x0), smooth(y - y0));
    lerp(
        lerp(
            hash_signed(salt, x0, y0),
            hash_signed(salt, x0 + 1.0, y0),
            tx,
        ),
        lerp(
            hash_signed(salt, x0, y0 + 1.0),
            hash_signed(salt, x0 + 1.0, y0 + 1.0),
            tx,
        ),
        ty,
    )
}
pub fn fractal_noise(x: f64, y: f64, salt: i32, mut scale: f64, octaves: usize) -> f64 {
    let (mut amplitude, mut total, mut value, mut cos, mut sin) = (1.0, 0.0, 0.0, 1.0, 0.0);
    let (rotation_sin, rotation_cos) = 2.399_963_229_728_653_5f64.sin_cos();
    for octave in 0..octaves {
        value += value_noise(
            (x * cos - y * sin) / scale,
            (x * sin + y * cos) / scale,
            salt.wrapping_add((octave as i32).wrapping_mul(7919)),
        ) * amplitude;
        total += amplitude;
        amplitude *= 0.5;
        scale *= 0.5;
        let next_cos = cos * rotation_cos - sin * rotation_sin;
        sin = cos * rotation_sin + sin * rotation_cos;
        cos = next_cos;
    }
    value / total
}
pub fn unit_noise(x: f64, y: f64, salt: i32, scale: f64, octaves: usize) -> f64 {
    (fractal_noise(x, y, salt, scale, octaves) + 1.0) * 0.5
}
pub fn mesh_noise(
    mesh: &impl NoiseSpace,
    x: f64,
    y: f64,
    salt: i32,
    scale: f64,
    octaves: usize,
) -> f64 {
    let Some(width) = mesh.periodic_width() else {
        return fractal_noise(x, y, salt, scale, octaves);
    };
    let phase = x.rem_euclid(width);
    lerp(
        fractal_noise(phase, y, salt, scale, octaves),
        fractal_noise(phase - width, y, salt, scale, octaves),
        smooth(phase / width),
    )
}
pub fn world_noise(
    mesh: &impl NoiseSpace,
    x: f64,
    y: f64,
    salt: i32,
    scale: f64,
    octaves: usize,
) -> f64 {
    if mesh.periodic_width().is_some() {
        let [ox, oy] = mesh.origin();
        mesh_noise(mesh, x - ox, y - oy, salt, scale, octaves)
    } else {
        fractal_noise(x, y, salt, scale, octaves)
    }
}

fn indexed_hash(seed: u64, index: u64) -> f64 {
    mixed_unit(seed.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)))
}

/// Smooth value noise with a physical wavelength. Suppress wavelengths below the sampling fidelity.
pub fn sampled_band(seed: u64, p: [f64; 2], wavelength: f64, fidelity: f64) -> f64 {
    let weight = smooth((wavelength / fidelity - 1.).clamp(0., 1.));
    if weight == 0. {
        return 0.;
    }
    let [x, y] = p.map(|v| v / wavelength);
    let sample = |i: i64, j: i64| {
        indexed_hash(
            seed,
            (i as u64).wrapping_mul(0xd6e8feb86659fd93) ^ (j as u64),
        )
    };
    let (i, j) = (x.floor() as i64, y.floor() as i64);
    let (u, v) = (smooth(x - x.floor()), smooth(y - y.floor()));
    weight
        * (2.
            * lerp(
                lerp(sample(i, j), sample(i + 1, j), u),
                lerp(sample(i, j + 1), sample(i + 1, j + 1), u),
                v,
            )
            - 1.)
}
