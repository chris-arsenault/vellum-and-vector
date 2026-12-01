use super::*;
use crate::spatial::xy;
use atlas_map::{spatial::SpatialIndex, Bounds};

#[derive(Clone, Copy, Debug, Default)]
pub struct EarlyForcing {
    pub fire_warming_c: f64,
    pub fire_source: Option<Id>,
    pub pressure_upwelling: f64,
    pub pressure_wake: f64,
    pub pressure_storm: f64,
    pub pressure_source: Option<Id>,
    pub pressure_direction: Point,
    pub aurora_supply: f64,
    pub aurora_source: Option<Id>,
}
struct Support {
    source: usize,
    ray: usize,
    direction: Point,
}
pub struct SourceForcing<'a> {
    product: &'a MagicSources,
    index: Box<dyn SpatialIndex + 'a>,
    parts: Vec<Support>,
    radius: f64,
}
impl MagicSources {
    pub fn forcing<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<SourceForcing<'a>, String> {
        let mut shapes = vec![];
        let mut parts = vec![];
        let mut radius: f64 = 0.;
        for (source, s) in self.records.iter().enumerate() {
            radius = radius.max(s.radius_m);
            let mut add = |ray, direction, shape| {
                shapes.push(shape);
                parts.push(Support {
                    source,
                    ray,
                    direction,
                });
            };
            match &s.body {
                SourceBody::DeepWater { .. } => {
                    for (ray, path) in crate::spatial::trace_paths(&s.geometry).iter().enumerate() {
                        for pair in path.windows(2) {
                            let a = xy(pair[0]);
                            let b = xy(pair[1]);
                            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                            if len > 0. {
                                add(
                                    ray,
                                    [(b[0] - a[0]) / len, (b[1] - a[1]) / len],
                                    line([a, b]),
                                );
                            }
                        }
                    }
                }
                SourceBody::FracturedRock { relict: false, .. }
                | SourceBody::SkyDeposition { .. } => {
                    add(0, [0., 0.], s.geometry.clone());
                }
                _ => (),
            }
        }
        Ok(SourceForcing {
            product: self,
            index: k.index(&shapes)?,
            parts,
            radius,
        })
    }
}
impl SourceForcing<'_> {
    /// Query a terrain point. Pressure reinforces where distinct rays meet. Cryospheric
    /// charge is bound by the ice owner and remains distinct from atmospheric supply.
    pub fn at(&self, p: Point, elevation_m: f64) -> Result<EarlyForcing, String> {
        let mut out = EarlyForcing::default();
        let r = self.radius;
        let mut nearest = Vec::<(usize, usize, f64, Point)>::new();
        let mut query = |x| {
            let [x, y] = [x, p[1]];
            for (i, d) in self
                .index
                .distances(Bounds(x - r, y - r, x + r, y + r), Position::xy(x, y))?
            {
                let part = &self.parts[i];
                let s = &self.product.records[part.source];
                if d >= s.radius_m {
                    continue;
                }
                let weight = (1. - d / s.radius_m).powi(2);
                match &s.body {
                    SourceBody::FracturedRock { warming_c, .. } if elevation_m >= 0. => {
                        let warmth = warming_c * weight;
                        if warmth > out.fire_warming_c {
                            out.fire_warming_c = warmth;
                            out.fire_source = Some(s.id);
                        }
                    }
                    SourceBody::SkyDeposition { supply } => {
                        let local = weight * supply;
                        if local > out.aurora_supply {
                            out.aurora_supply = local;
                            out.aurora_source = Some(s.id);
                        }
                    }
                    SourceBody::DeepWater { pressure, .. } if elevation_m <= 0. => {
                        let strength = pressure * weight;
                        if let Some(old) = nearest
                            .iter_mut()
                            .find(|v| v.0 == part.source && v.1 == part.ray)
                        {
                            if strength > old.2 {
                                old.2 = strength;
                                old.3 = part.direction;
                            }
                        } else {
                            nearest.push((part.source, part.ray, strength, part.direction));
                        }
                    }
                    _ => (),
                }
            }
            Ok::<_, String>(())
        };
        query(p[0])?;
        if let Some(w) = self.product.periodic_width {
            query(p[0] - w)?;
            query(p[0] + w)?;
        }
        let mut strongest = 0.;
        let shelf = 1. / (1. + elevation_m.abs() / 450.);
        for (source, _, strength, dir) in nearest {
            out.pressure_wake += strength;
            out.pressure_upwelling += strength * shelf;
            out.pressure_storm += strength * (0.35 + 0.65 * shelf);
            if strength > strongest {
                strongest = strength;
                out.pressure_source = Some(self.product.records[source].id);
                out.pressure_direction = dir;
            }
        }
        Ok(out)
    }
}
