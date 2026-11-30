//! Sparse convolution of locally oriented, random-phase Gabor kernels.
use crate::{chance::Chance, noise::mix_bits};
use atlas_map::Bounds;
use std::{
    collections::BTreeMap,
    f64::consts::{PI, TAU},
};

/// Direction of wave propagation in radians (normal to the bands), peak scale
/// multiplier, and wavelength. Evaluated at each impulse in map coordinates.
pub struct GaborControl<T = f64> {
    pub bearing: T,
    pub amplitude: T,
    pub wavelength: T,
}
struct Impulse {
    p: [f64; 2],
    wave: [f64; 2],
    phase: f64,
    amplitude: f64,
}
pub struct Gabor {
    frame: Bounds,
    radius: f64,
    cells: BTreeMap<[i64; 2], Vec<Impulse>>,
}
impl Gabor {
    /// Sample the bound control fields at each impulse, including the halo.
    pub fn conditioned(
        chance: Chance,
        frame: Bounds,
        sigma: f64,
        density: f64,
        fields: GaborControl<super::Field<'_>>,
    ) -> Result<Self, &'static str> {
        Self::window(chance, frame, sigma, density, |p| GaborControl {
            bearing: fields.bearing.sample(p),
            amplitude: fields.amplitude.sample(p),
            wavelength: fields.wavelength.sample(p),
        })
    }
    /// Build only the impulses needed for this window, including its halo.
    /// Call the guide on the halo too. Independent windows agree in their overlap.
    /// Density is expected impulses per square map unit. Sigma is the Gaussian
    /// envelope width in map units. A unit-amplitude guide gives nearly unit RMS.
    pub fn window(
        chance: Chance,
        frame: Bounds,
        sigma: f64,
        density: f64,
        guide: impl Fn([f64; 2]) -> GaborControl,
    ) -> Result<Self, &'static str> {
        let Bounds(w, s, e, n) = frame;
        let radius = 3. * sigma;
        let mass = density * sigma * sigma;
        if ![w, s, e, n, radius, mass * 9.]
            .iter()
            .all(|x| x.is_finite())
            || e <= w
            || n <= s
            || sigma <= 0.
            || mass <= 0.
        {
            return Err("Use finite bounds, positive envelope width and positive impulse density");
        }
        let indices = [w, s, e, n].map(|v| (v / radius).floor());
        if indices.iter().any(|v| v.abs() >= 2f64.powi(52)) {
            return Err("Window exceeds representable cell coordinates");
        }
        let [west, south, east, north] = indices.map(|v| v as i64);
        let mut cells = BTreeMap::new();
        let gain = (2. / (PI * mass)).sqrt();
        for j in south - 1..=north + 1 {
            for i in west - 1..=east + 1 {
                let key = mix_bits(i as u64) ^ (j as u64);
                let mut draws = chance.stream(key);
                let mut impulses = Vec::new();
                let mut time = -draws.uniform().ln();
                while time < mass * 9. {
                    let p = [
                        (i as f64 + draws.uniform()) * radius,
                        (j as f64 + draws.uniform()) * radius,
                    ];
                    let c = guide(p);
                    if !c.bearing.is_finite()
                        || !c.amplitude.is_finite()
                        || !c.wavelength.is_finite()
                        || c.wavelength <= 0.
                    {
                        return Err("Gabor controls need a finite bearing and amplitude and a positive wavelength");
                    }
                    let (sin, cos) = c.bearing.sin_cos();
                    impulses.push(Impulse {
                        p,
                        wave: [cos, sin].map(|v| v * TAU / c.wavelength),
                        phase: TAU * draws.uniform(),
                        amplitude: c.amplitude * gain,
                    });
                    time -= draws.uniform().ln();
                }
                cells.insert([i, j], impulses);
            }
        }
        Ok(Self {
            frame,
            radius,
            cells,
        })
    }

    pub fn sample(&self, p: [f64; 2]) -> Option<f64> {
        let Bounds(w, s, e, n) = self.frame;
        if !(w..=e).contains(&p[0]) || !(s..=n).contains(&p[1]) {
            return None;
        }
        let [i, j] = p.map(|v| (v / self.radius).floor() as i64);
        let mut sum = 0.;
        for y in j - 1..=j + 1 {
            for x in i - 1..=i + 1 {
                for impulse in &self.cells[&[x, y]] {
                    let (dx, dy) = (p[0] - impulse.p[0], p[1] - impulse.p[1]);
                    let r2 = (dx / self.radius).powi(2) + (dy / self.radius).powi(2);
                    if r2 >= 1. {
                        continue;
                    }
                    // C1 taper across the final half sigma makes compact support continuous.
                    let t = (6. * (1. - r2.sqrt())).min(1.);
                    let window = t * t * (3. - 2. * t) * (-4.5 * r2).exp();
                    sum += impulse.amplitude
                        * window
                        * (impulse.wave[0] * dx + impulse.wave[1] * dy + impulse.phase).cos();
                }
            }
        }
        Some(sum)
    }
}
