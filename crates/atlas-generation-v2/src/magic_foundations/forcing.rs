use super::*;
use crate::spatial::{xy, LineIndex};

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
/// The sources' early forcing at any point. Veins and pressure rays are segments in one
/// index searched as far as the farthest of them reaches; sky deposition falls from a few
/// points that each reach far, so they are kept apart rather than widening every search.
pub struct SourceForcing<'a> {
    product: &'a MagicSources,
    /// Segments of veins and rays; each segment's identity is its part's position.
    lines: LineIndex,
    parts: Vec<Support>,
    /// Metres the farthest-reaching vein or ray reaches.
    reach: f64,
    /// Sources that fall from the sky, by position in the product.
    skies: Vec<usize>,
}
impl MagicSources {
    pub fn forcing(&self) -> SourceForcing<'_> {
        let mut segments = vec![];
        let mut parts = vec![];
        let mut skies = vec![];
        let mut reach: f64 = 0.;
        for (source, s) in self.records.iter().enumerate() {
            let rays = match &s.body {
                SourceBody::DeepWater { .. } | SourceBody::FracturedRock { relict: false, .. } => {
                    crate::spatial::trace_paths(&s.geometry)
                }
                SourceBody::SkyDeposition { .. } => {
                    skies.push(source);
                    continue;
                }
                _ => continue,
            };
            reach = reach.max(s.radius_m);
            for (ray, path) in rays.iter().enumerate() {
                for pair in path.windows(2) {
                    let (a, b) = (xy(pair[0]), xy(pair[1]));
                    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                    if len > 0. {
                        segments.push((Id(parts.len() as u128), a, b));
                        parts.push(Support {
                            source,
                            ray,
                            direction: [(b[0] - a[0]) / len, (b[1] - a[1]) / len],
                        });
                    }
                }
            }
        }
        SourceForcing {
            product: self,
            lines: LineIndex::new(segments),
            parts,
            reach,
            skies,
        }
    }
}
impl SourceForcing<'_> {
    /// Aurora supply falling at `q` from the sky's sources.
    fn sky_at(&self, q: Point, out: &mut EarlyForcing) {
        for &source in &self.skies {
            let s = &self.product.records[source];
            let d = (s.origin[0] - q[0]).hypot(s.origin[1] - q[1]);
            if let (true, SourceBody::SkyDeposition { supply }) = (d < s.radius_m, &s.body) {
                let local = (1. - d / s.radius_m).powi(2) * supply;
                if local > out.aurora_supply {
                    out.aurora_supply = local;
                    out.aurora_source = Some(s.id);
                }
            }
        }
    }
    /// Warmth from veins near `q` on land, and the force of each pressure ray at sea,
    /// strongest segment per ray.
    fn lines_at(
        &self,
        q: Point,
        elevation_m: f64,
        out: &mut EarlyForcing,
        rays: &mut Vec<(usize, usize, f64, Point)>,
    ) {
        for (id, signed, _, _) in self.lines.sections(q, self.reach) {
            let d = signed.abs();
            let part = &self.parts[id.0 as usize];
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
                SourceBody::DeepWater { pressure, .. } if elevation_m <= 0. => {
                    let strength = pressure * weight;
                    match rays
                        .iter_mut()
                        .find(|v| v.0 == part.source && v.1 == part.ray)
                    {
                        Some(old) if strength > old.2 => {
                            old.2 = strength;
                            old.3 = part.direction;
                        }
                        Some(_) => {}
                        None => rays.push((part.source, part.ray, strength, part.direction)),
                    }
                }
                _ => (),
            }
        }
    }
    /// Query a terrain point. Pressure reinforces where distinct rays meet. Cryospheric
    /// charge is bound by the ice owner and remains distinct from atmospheric supply.
    pub fn at(&self, p: Point, elevation_m: f64) -> Result<EarlyForcing, String> {
        let mut out = EarlyForcing::default();
        let mut nearest = Vec::<(usize, usize, f64, Point)>::new();
        // A wrapping world's sources reach across the seam from its other copies.
        let copies = self
            .product
            .periodic_width
            .map_or(vec![p[0]], |w| vec![p[0], p[0] - w, p[0] + w]);
        for x in copies {
            let q = [x, p[1]];
            self.sky_at(q, &mut out);
            self.lines_at(q, elevation_m, &mut out, &mut nearest);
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
