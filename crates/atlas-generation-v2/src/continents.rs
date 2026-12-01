use crate::chance::{sampled_band, Chance, Fractal, FractalShape};
use crate::spatial::{at, edge_distance, span, xy, LineIndex, Point};
use atlas_map::{
    spatial::{AreaMask, Overlay, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{f64::consts::TAU, rc::Rc, sync::Arc};
mod breakup;
mod growth;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub enum LandOrigin {
    #[default]
    Continental,
    Rifted {
        axis: Geometry,
        half_opening: f64,
    },
    ShelfChain {
        mainland: Id,
    },
    OceanicIsland {
        track: Vec<Point>,
        radius: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CoastControls {
    pub count: u16,
    pub size_variation: f64,
    pub land_fraction: f64,
    pub fragmentation: f64,
    pub roughness: f64,
}
impl Default for CoastControls {
    fn default() -> Self {
        Self {
            count: 5,
            size_variation: 0.65,
            land_fraction: 0.36,
            fragmentation: 0.45,
            roughness: 0.55,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Landmass {
    pub id: Id,
    #[serde(default)]
    pub origin: LandOrigin,
    pub geometry: Geometry,
    pub pinned: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Continents {
    pub land: Vec<Arc<Landmass>>,
}

pub struct WaterBody {
    pub id: Id,
    pub geometry: Geometry,
    pub open: bool,
}
pub fn polygons(shape: &Geometry) -> Result<&[Vec<Vec<Position>>], String> {
    match shape {
        Geometry::Polygon { coordinates } => Ok(std::slice::from_ref(coordinates)),
        Geometry::MultiPolygon { coordinates } => Ok(coordinates),
        _ => Err("Land requires polygon geometry".into()),
    }
}
fn lobe(center: Point, radii: Point, angle: f64, seed: u64, roughness: f64) -> Geometry {
    let (s, c) = angle.sin_cos();
    let coast = Fractal::new(
        Chance::for_seed(seed, "coast.lobe"),
        1.,
        5,
        2.,
        0.75,
        FractalShape::Fbm,
    )
    .expect("fixed positive coast spectrum");
    let mut ring: Vec<_> = (0..192)
        .map(|i| {
            let t = TAU * i as f64 / 192.;
            let q = [t.cos(), t.sin()];
            let k = 1. + roughness * coast.sample(q, TAU / 192.);
            let (x, y) = (k * radii[0] * q[0], k * radii[1] * q[1]);
            Position::xy(center[0] + c * x - s * y, center[1] + s * x + c * y)
        })
        .collect();
    ring.push(ring[0]);
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}

impl Continents {
    pub fn world(
        kernel: &dyn SpatialKernel,
        frame: Bounds,
        seed: u64,
        controls: &CoastControls,
        pins: &[Arc<Landmass>],
    ) -> Result<Self, String> {
        if controls.count == 0
            || ![
                controls.land_fraction,
                controls.size_variation,
                controls.fragmentation,
                controls.roughness,
            ]
            .iter()
            .all(|n| (0.0..=1.).contains(n))
        {
            return Err("Continents need a positive count and fractional coast controls".into());
        }
        let (mut result, ocean) = growth::assemble(kernel, frame, seed, controls, pins)?;
        if result.land.iter().any(|p| !p.pinned) {
            breakup::islands(kernel, frame, seed, controls, &mut result, ocean.as_ref())?;
        }
        growth::finish(
            kernel,
            frame,
            &mut result,
            seed,
            controls.roughness,
            ocean.as_ref(),
        )?;
        result.adopt(kernel, pins)?;
        Ok(result)
    }
    pub fn adopt(&mut self, k: &dyn SpatialKernel, pins: &[Arc<Landmass>]) -> Result<(), String> {
        for pin in pins {
            let mut next = vec![];
            for m in &self.land {
                if m.id == pin.id {
                    continue;
                }
                if !k.relation(
                    &m.geometry,
                    &pin.geometry,
                    atlas_map::spatial::Predicate::Intersects,
                )? {
                    next.push(m.clone());
                    continue;
                }
                if m.pinned {
                    return Err("The new coast overlaps another pinned landmass".into());
                }
                if let Some(shape) = k
                    .overlay(&m.geometry, &pin.geometry, Overlay::Difference)?
                    .and_then(atlas_map::regions::polygon)
                {
                    next.push(Arc::new(Landmass {
                        geometry: shape,
                        ..(**m).clone()
                    }));
                }
            }
            next.push(pin.clone());
            self.land = next;
        }
        Ok(())
    }
    pub fn water(
        &self,
        kernel: &dyn SpatialKernel,
        domain: &Geometry,
    ) -> Result<Option<Geometry>, String> {
        if self.land.is_empty() {
            return Ok(Some(domain.clone()));
        }
        let shapes = self
            .land
            .iter()
            .map(|p| p.geometry.clone())
            .collect::<Vec<_>>();
        let land = kernel
            .union_all(&shapes)?
            .ok_or("Empty continent geometry")?;
        kernel.overlay(domain, &land, Overlay::Difference)
    }
    pub fn waters(&self, k: &dyn SpatialKernel, frame: Bounds) -> Result<Vec<WaterBody>, String> {
        let domain = atlas_map::regions::rectangle(frame);
        let border = k.boundary(&domain)?.ok_or("Empty world frame")?;
        let mut bodies = vec![];
        if let Some(water) = self.water(k, &domain)? {
            for (i, poly) in polygons(&water)?.iter().enumerate() {
                let geometry = Geometry::Polygon {
                    coordinates: poly.clone(),
                };
                let open = k.relation(
                    &geometry,
                    &border,
                    atlas_map::spatial::Predicate::Intersects,
                )?;
                bodies.push(WaterBody {
                    id: Id::v5(
                        Id::from_name("V2 marine topology"),
                        &(i as u64).to_be_bytes(),
                    ),
                    geometry,
                    open,
                });
            }
        }
        Ok(bodies)
    }
    pub fn region(
        &self,
        kernel: &dyn SpatialKernel,
        frame: Bounds,
        footprint: Option<&atlas_map::RegionGeometry>,
        seed: u64,
        roughness: f64,
    ) -> Result<Self, String> {
        let mut land = vec![];
        let boundary = footprint
            .map(|b| crate::spatial::Boundary::new(kernel, b))
            .transpose()?;
        let coast = self.index(kernel)?;
        for mass in &self.land {
            if mass.pinned || !crate::spatial::intersects(kernel.bounds(&mass.geometry)?, frame) {
                land.push(mass.clone());
                continue;
            }
            let mut parts = polygons(&mass.geometry)?.to_vec();
            for ring in parts.iter_mut().flatten() {
                *ring = refine_ring(ring, frame, boundary.as_ref(), seed, roughness)?;
            }
            if let Some(island) = coastal_island(
                &parts,
                frame,
                boundary.as_ref(),
                &coast,
                seed ^ (mass.id.0 as u64 >> 2),
                roughness,
            )? {
                parts.push(island);
            }
            let shape = Geometry::MultiPolygon { coordinates: parts };
            match kernel.canonical(&shape) {
                Ok(geometry) => land.push(Arc::new(Landmass {
                    geometry,
                    ..(**mass).clone()
                })),
                Err(_) => land.push(mass.clone()), // A narrow strait can leave no room for a displacement.
            }
        }
        Ok(Self { land })
    }
    pub fn index(&self, kernel: &dyn SpatialKernel) -> Result<CoastIndex, String> {
        let mut segments = vec![];
        for mass in &self.land {
            for ring in polygons(&mass.geometry)?.iter().flatten() {
                segments.extend(ring.windows(2).map(|w| (mass.id, xy(w[0]), xy(w[1]))));
            }
        }
        let shapes = self
            .land
            .iter()
            .map(|p| p.geometry.clone())
            .collect::<Vec<_>>();
        let mask = if shapes.is_empty() {
            None
        } else {
            kernel
                .union_all(&shapes)?
                .map(|g| kernel.prepare_area(&g))
                .transpose()?
        };
        Ok(CoastIndex {
            mask,
            edges: LineIndex::new(segments),
        })
    }
}
fn coastal_island(
    parts: &[Vec<Vec<Position>>],
    frame: Bounds,
    border: Option<&crate::spatial::Boundary>,
    coast: &CoastIndex,
    seed: u64,
    roughness: f64,
) -> Result<Option<Vec<Vec<Position>>>, String> {
    let radius = span(frame) * 0.009 * roughness;
    if radius <= 0. {
        return Ok(None);
    }
    for ring in parts.iter().filter_map(|p| p.first()) {
        for (i, w) in ring.windows(2).enumerate() {
            if Chance::for_seed(seed, "coast.regional.island").indexed(i as u64) > 0.06 {
                continue;
            }
            let (a, b) = (xy(w[0]), xy(w[1]));
            let len = (b[1] - a[1]).hypot(b[0] - a[0]);
            if len == 0. {
                continue;
            }
            for side in [-1., 1.] {
                let d = side * radius * 4. / len;
                let p = [
                    (a[0] + b[0]) * 0.5 + (b[1] - a[1]) * d,
                    (a[1] + b[1]) * 0.5 - (b[0] - a[0]) * d,
                ];
                let room = match border {
                    Some(v) => v.inside_distance(p)?,
                    None => edge_distance(frame, p),
                };
                if room > radius * 3. && coast.distance(p)? < -radius * 2. {
                    let shape = lobe(
                        p,
                        [radius * 1.35, radius * 0.62],
                        (b[1] - a[1]).atan2(b[0] - a[0]),
                        seed,
                        roughness,
                    );
                    return Ok(Some(polygons(&shape)?[0].clone()));
                }
            }
        }
    }
    Ok(None)
}
fn refine_ring(
    ring: &[Position],
    frame: Bounds,
    boundary: Option<&crate::spatial::Boundary>,
    seed: u64,
    roughness: f64,
) -> Result<Vec<Position>, String> {
    let mut result = vec![];
    for pair in ring.windows(2) {
        let (a, b) = (xy(pair[0]), xy(pair[1]));
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        let mut cuts = [0.; 6];
        cuts[1] = 1.;
        let mut count = 2;
        for (axis, edge) in [(0, frame.0), (0, frame.2), (1, frame.1), (1, frame.3)] {
            let t = (edge - a[axis]) / d[axis];
            if t > 0. && t < 1. {
                cuts[count] = t;
                count += 1;
            }
        }
        let cuts = &mut cuts[..count];
        cuts.sort_unstable_by(f64::total_cmp);
        for cut in cuts.windows(2) {
            let pos = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
            let inside = edge_distance(frame, pos((cut[0] + cut[1]) / 2.)) > 0.;
            let steps = if inside {
                ((cut[1] - cut[0]) * len / (span(frame) / 120.))
                    .ceil()
                    .max(1.) as usize
            } else {
                1
            };
            for i in 0..steps {
                let t = i as f64 / steps as f64;
                let mut p = pos(cut[0] + (cut[1] - cut[0]) * t);
                // Leave both endpoints of a segment crossing an irregular regional border on
                // the parent course. Adjacent independently refined regions share that crossing.
                let room = match boundary {
                    Some(b) => b.inside_distance(p)? - len * (cut[1] - cut[0]) / steps as f64,
                    None => edge_distance(frame, p),
                };
                let offset = room.clamp(0., span(frame) / 150.)
                    * roughness
                    * sampled_band(seed, p, span(frame) / 45., 1.)
                    * (std::f64::consts::PI * t).sin();
                if inside && len > 0. {
                    p = [p[0] - offset * d[1] / len, p[1] + offset * d[0] / len];
                }
                result.push(Position::XY(p));
            }
        }
    }
    if let Some(first) = result.first().copied() {
        result.push(first);
    }
    Ok(result)
}
pub struct CoastIndex {
    mask: Option<Rc<dyn AreaMask>>,
    edges: LineIndex,
}
impl CoastIndex {
    pub fn distance(&self, p: Point) -> Result<f64, String> {
        let Some((_, d)) = self.edges.nearest(p) else {
            return Ok(f64::NEG_INFINITY);
        };
        let land = self
            .mask
            .as_ref()
            .ok_or("Missing land topology")?
            .covers(&Geometry::Point {
                coordinates: Position::XY(p),
            })?;
        Ok(if land { d } else { -d })
    }
}

#[cfg(test)]
mod coast_roughness {
    use super::*;

    #[test]
    fn lobe_roughness_changes_the_silhouette_across_rolls() {
        let radii = |seed, roughness| {
            let outline = lobe([0., 0.], [100., 100.], 0., seed, roughness);
            polygons(&outline).unwrap()[0][0]
                .iter()
                .map(|p| {
                    let [x, y] = xy(*p);
                    x.hypot(y)
                })
                .collect::<Vec<_>>()
        };
        let reference = radii(0, 0.8);
        for seed in 1..9 {
            let curved = radii(seed, 0.8);
            let difference = curved
                .iter()
                .zip(&reference)
                .map(|(a, b)| (a - b).abs())
                .sum::<f64>()
                / curved.len() as f64;
            assert!(difference > 3., "mean radial difference {difference}");
            assert!(radii(seed, 0.).iter().all(|r| (r - 100.).abs() < 1e-8));
        }
    }
}
