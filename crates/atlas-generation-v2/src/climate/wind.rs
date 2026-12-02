use super::{anchors_valid, grid::Field, unit, ClimateAnchor, ClimateDomain};
use crate::{
    chance::{Chance, Noise},
    spatial::{mix, span, Point},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WindControls {
    /// Bearing towards which air travels, counterclockwise from east.
    pub bearing_degrees: Option<f64>,
    pub strength: f64,
    pub variability: f64,
    pub monsoon: f64,
    pub bearings: Vec<ClimateAnchor>,
}
impl Default for WindControls {
    fn default() -> Self {
        Self {
            bearing_degrees: None,
            strength: 1.,
            variability: 0.4,
            monsoon: 0.6,
            bearings: vec![],
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct WindSample {
    pub vector: Point,
    pub shelter: f64,
    pub seasonal_reversal: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wind {
    field: Field<4>,
}
impl Wind {
    /// Wind at a point of the ground, or none beyond it.
    pub fn sample(&self, p: Point) -> Option<WindSample> {
        self.field.at(p).map(Self::read)
    }
    /// Wind at a point, read from the nearest edge of the ground beyond it, for owners
    /// that trace along the air's travel.
    pub fn near(&self, p: Point) -> WindSample {
        Self::read(self.field.clamped(p))
    }
    fn read([x, y, shelter, seasonal_reversal]: [f64; 4]) -> WindSample {
        WindSample {
            vector: [x, y],
            shelter,
            seasonal_reversal,
        }
    }
}
/// Wind runs first in climate. Uneven heating by sunlight, land and height drives it,
/// so it reads that heating directly rather than any later temperature product.
pub fn wind(
    d: &ClimateDomain,
    seed: u64,
    c: &WindControls,
    parent: Option<&Wind>,
) -> Result<Wind, String> {
    if ![c.strength, c.variability, c.monsoon]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.)
        || c.bearing_degrees.is_some_and(|v| !v.is_finite())
        || !anchors_valid(&c.bearings)
    {
        return Err("Invalid wind controls".into());
    }
    let variation = Noise::new(
        Chance::for_seed(seed, "climate.wind.meanders"),
        span(d.world.bounds) * 0.29,
        2,
    );
    let step = d.step();
    let field = Field::from_fn(&d.topo.grid, |_, p| {
        let [h, coast, fade] = d.topo(p);
        let lat = d.lat(p).to_radians();
        let noise = d.world.sample(p, |q| variation.signed(q));
        let grad = |axis: usize| {
            let mut a = p;
            let mut b = p;
            a[axis] -= step;
            b[axis] += step;
            let tgrad = d.heating(b) - d.heating(a);
            let cgrad = (d.topo(b)[1] - d.topo(a)[1]) / (2. * step);
            (tgrad, cgrad.clamp(-1., 1.))
        };
        let (tx, cx) = grad(0);
        let (ty, cy) = grad(1);
        let maritime = (-coast.abs() / 180_000.).exp();
        let monsoon = maritime * (d.heating(p) / 26.).clamp(0., 1.) * c.monsoon;
        let old = parent.and_then(|v| v.sample(p));
        let mut axis = old.map_or_else(
            || {
                unit([
                    -(lat * 6.).cos() + 0.025 * tx + cx * monsoon,
                    -(lat * 3.).sin() * 0.36
                        + 0.025 * ty
                        + cy * monsoon
                        + noise * c.variability * 0.55,
                ])
            },
            |w| unit(w.vector),
        );
        if let Some(a) = c.bearing_degrees {
            let (y, x) = a.to_radians().sin_cos();
            axis = [x, y];
        }
        for a in &c.bearings {
            let (y, x) = a.value.to_radians().sin_cos();
            let f = a.weight(p, d.world.width());
            axis = unit([mix(axis[0], x, f), mix(axis[1], y, f)]);
        }
        let look = |factor: f64| {
            d.topo([
                p[0] + axis[0] * step * factor,
                p[1] + axis[1] * step * factor,
            ])[0]
                .max(0.)
        };
        let barrier = ((look(1.5) - h.max(0.)) / 1200.).clamp(0., 1.);
        let shelter = ((look(-2.) - h.max(0.)) / 1200.).clamp(0., 0.88);
        let left = [-axis[1], axis[0]];
        let side = d.topo([p[0] - left[0] * step, p[1] - left[1] * step])[0]
            - d.topo([p[0] + left[0] * step, p[1] + left[1] * step])[0];
        axis = unit([
            axis[0] + left[0] * barrier * (side / 600.).tanh(),
            axis[1] + left[1] * barrier * (side / 600.).tanh(),
        ]);
        let speed = c.strength
            * (0.68 + 0.32 * (lat * 6.).cos().abs())
            * (1. - shelter)
            * (1. - 0.38 * barrier);
        let local = [
            axis[0] * speed,
            axis[1] * speed,
            shelter,
            monsoon.clamp(0., 1.),
        ];
        old.map_or(local, |w| {
            let base = [w.vector[0], w.vector[1], w.shelter, w.seasonal_reversal];
            std::array::from_fn(|j| mix(base[j], local[j], fade))
        })
    });
    Ok(Wind {
        field: field.inherit(d, parent.map(|v| &v.field)),
    })
}
