//! The ground between landforms. One relief field in metres covers the world; a map
//! reads it down to its own sampling distance, so a region shows its parent's hills
//! with the finer ones the parent could not resolve. Height and texture follow the
//! rock beneath, blended across a reach so that contacts leave no seams: worn knobs
//! on old shield, rugged ridged country on metamorphic rock, gentle swells on beds.
use super::*;

/// Base height above the shore datum, the height of broad swells and of hills in
/// metres, and the share of the swells that is ridged rather than rolling.
fn character(material: Material) -> [f64; 4] {
    match material {
        Material::Shield => [290., 180., 110., 0.35],
        Material::Volcanic => [380., 220., 150., 0.45],
        Material::Metamorphic => [340., 300., 230., 0.75],
        Material::Sedimentary => [130., 90., 55., 0.15],
        Material::ShelfSediment | Material::MarineSediment | Material::OceanBasalt => {
            [90., 40., 20., 0.1]
        }
    }
}

/// Typical spreads of the rolling fractals, measured; they hold at any sampling
/// distance because every octave averages nought.
const ROLLING_SPREAD: f64 = 0.09;
const HILL_SPREAD: f64 = 0.11;
/// The sampling distance at which the ridge network is drawn on every map.
const RIDGE_SAMPLING: f64 = 12_000.;
/// How far the rock is blended about a point, in metres.
const BLEND: f64 = 35_000.;

pub(super) struct Relief {
    /// Regional swells, 320 km down to about 20 km.
    rolling: Fractal,
    ridged: Fractal,
    /// Hills and their spurs, 40 km down to under a kilometre.
    hills: Fractal,
    broad: crate::chance::Noise,
}
impl Relief {
    pub fn new(seed: u64) -> Result<Self, String> {
        let draw = Chance::for_seed(seed, "ground relief");
        Ok(Self {
            rolling: Fractal::new(draw.nth(1), 320_000., 5, 2., 0.55, FractalShape::Fbm)?,
            ridged: Fractal::new(draw.nth(2), 240_000., 4, 2., 0.62, FractalShape::Fbm)?,
            hills: Fractal::new(draw.nth(4), 40_000., 7, 2., 0.4, FractalShape::Fbm)?,
            broad: draw.nth(3).noise(900_000., 2),
        })
    }
    /// The blended character of the rock about `p`, read at the point and at four
    /// points a reach away.
    fn blended(
        p: Point,
        rock: impl Fn(Point) -> Result<Option<Material>, String>,
    ) -> Result<[f64; 4], String> {
        let mut sum = [0.; 4];
        let mut weight = 0.;
        for (k, w) in [(0, 2.), (1, 1.), (2, 1.), (3, 1.), (4, 1.)] {
            let q = if k == 0 {
                p
            } else {
                let a = f64::from(k) * std::f64::consts::FRAC_PI_2 + 0.4;
                [p[0] + BLEND * a.cos(), p[1] + BLEND * a.sin()]
            };
            if let Some(m) = rock(q)? {
                let c = character(m);
                for i in 0..4 {
                    sum[i] += w * c[i];
                }
                weight += w;
            }
        }
        Ok(if weight > 0. {
            sum.map(|s| s / weight)
        } else {
            character(Material::Sedimentary)
        })
    }
    /// Ground height above the shore datum before landforms.
    pub fn height(
        &self,
        world: crate::scale::WorldFrame,
        p: Point,
        fidelity: f64,
        roughness: f64,
        rock: impl Fn(Point) -> Result<Option<Material>, String>,
    ) -> Result<f64, String> {
        let [trend, swells, hilly, ridged] = Self::blended(p, rock)?;
        let rolling = world.sample(p, |q| self.rolling.sample(q, fidelity)) / ROLLING_SPREAD;
        let hills = world.sample(p, |q| self.hills.sample(q, fidelity)) / HILL_SPREAD;
        // Crests stand where a second rolling field crosses nought: sharp ridges between
        // broad hollows. A standard normal's magnitude has mean 0.8 and spread 0.6.
        // The ridge network is the same on every map; finer maps add rolling detail.
        let z = world.sample(p, |q| self.ridged.sample(q, RIDGE_SAMPLING)) / ROLLING_SPREAD;
        let crests = (0.8 - z.abs()) / 0.6;
        let broad = world.sample(p, |q| self.broad.signed(q));
        // Hills stand taller where the swell lifts the ground.
        let lift = (1. + 0.35 * rolling).max(0.3);
        Ok(trend * (1. + 0.5 * broad)
            + roughness * (swells * 0.5 * (rolling + ridged * crests) + hilly * lift * hills))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> crate::scale::WorldFrame {
        crate::scale::WorldFrame {
            bounds: Bounds(0., 0., 4e6, 2e6),
            geography: None,
        }
    }
    fn spread(values: &[f64]) -> f64 {
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / values.len() as f64).sqrt()
    }

    #[test]
    fn a_finer_map_adds_detail_to_the_same_hills() {
        let relief = Relief::new(4).unwrap();
        let rock = |_| Ok(Some(Material::Metamorphic));
        // Along a 60 km transect: the world's coarse sampling and a region's fine one.
        let line = |fidelity| {
            (0..600)
                .map(|i| {
                    let p = [1_000_000. + f64::from(i) * 100., 900_000.];
                    relief.height(world(), p, fidelity, 1., rock).unwrap()
                })
                .collect::<Vec<_>>()
        };
        let coarse = line(14_000.);
        let fine = line(1_000.);
        // The region keeps the world's broad shape...
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        assert!((mean(&coarse) - mean(&fine)).abs() < 0.5 * spread(&fine));
        // ...and adds relief the world could not resolve.
        let roughness = |v: &[f64]| v.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>();
        assert!(
            roughness(&fine) > 2. * roughness(&coarse),
            "{} vs {}",
            roughness(&fine),
            roughness(&coarse)
        );
    }

    #[test]
    fn hard_rock_is_more_rugged_than_bedded_rock_and_contacts_blend() {
        let relief = Relief::new(4).unwrap();
        let sample = |m: Material| {
            (0..400)
                .map(|i| {
                    let p = [f64::from(i % 20) * 9_000., f64::from(i / 20) * 9_000.];
                    relief
                        .height(world(), p, 1_000., 1., |_| Ok(Some(m)))
                        .unwrap()
                })
                .collect::<Vec<_>>()
        };
        let hard = spread(&sample(Material::Metamorphic));
        let soft = spread(&sample(Material::Sedimentary));
        assert!(hard > 2. * soft, "metamorphic {hard} vs sedimentary {soft}");
        // Across a straight contact the base height changes over tens of kilometres,
        // not in one step.
        let rock = |q: Point| {
            Ok(Some(if q[0] < 2_000_000. {
                Material::Shield
            } else {
                Material::Sedimentary
            }))
        };
        let at = |x: f64| Relief::blended([x, 1e6], rock).unwrap()[0];
        let step = at(2_000_100.) - at(1_999_900.);
        assert!(step.abs() < 0.5 * (at(1_900_000.) - at(2_100_000.)).abs());
    }
}
