use crate::chance::{sampled_band, Chance, Fractal, FractalShape};
use crate::scale::{Scale, WorldFrame};
use crate::spatial::{at, edge_distance, span, xy, LineIndex, Point};
use atlas_map::{
    spatial::{AreaMask, Overlay, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{f64::consts::TAU, rc::Rc, sync::Arc};
mod body;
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
            land_fraction: 0.46,
            fragmentation: 0.36,
            roughness: 0.55,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Landmass {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(default)]
    pub origin: LandOrigin,
    #[serde(with = "crate::store::compact_geometry")]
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
pub(crate) fn lobe(center: Point, radii: Point, angle: f64, seed: u64, roughness: f64) -> Geometry {
    lobe_at_scale(center, radii, angle, seed, roughness, 0.)
}

pub(crate) fn lobe_at_scale(
    center: Point,
    radii: Point,
    angle: f64,
    seed: u64,
    roughness: f64,
    finest_m: f64,
) -> Geometry {
    let (s, c) = angle.sin_cos();
    let max_r = radii[0].max(radii[1]);
    let samples = if finest_m > 0. && max_r > 0. {
        ((TAU * max_r / finest_m.max(50.)).ceil() as usize).clamp(192, 1536)
    } else {
        192
    };
    let octaves = if samples > 192 { 8 } else { 5 };
    let coast = Fractal::new(
        Chance::for_seed(seed, "coast.lobe"),
        1.,
        octaves,
        2.,
        0.75,
        FractalShape::Fbm,
    )
    .expect("fixed positive coast spectrum");
    let step = TAU / samples as f64;
    let mut ring: Vec<_> = (0..samples)
        .map(|i| {
            let t = step * i as f64;
            let q = [t.cos(), t.sin()];
            let k = 1. + roughness * coast.sample(q, step);
            let (x, y) = (k * radii[0] * q[0], k * radii[1] * q[1]);
            Position::xy(center[0] + c * x - s * y, center[1] + s * x + c * y)
        })
        .collect();
    ring.push(ring[0]);
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}

impl Landmass {
    pub fn coastline(
        &self,
        k: &dyn SpatialKernel,
        world: WorldFrame,
    ) -> Result<Option<Geometry>, String> {
        let mut coast = k.boundary(&self.geometry)?;
        // Land on a chart's northern or southern edge is cut there, at a pole or at the
        // chart's latitude limit, and has no shore along it.
        if world.geography.is_some() {
            let b = k.bounds(&self.geometry)?;
            for y in [world.bounds.1, world.bounds.3] {
                if y < b.1 || y > b.3 {
                    continue;
                }
                let face = Geometry::LineString {
                    coordinates: vec![Position::xy(b.0, y), Position::xy(b.2, y)],
                };
                if let Some(line) = coast.take() {
                    coast = k.overlay(&line, &face, Overlay::Difference)?;
                }
            }
        }
        Ok(coast)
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
        Self::at_scale(
            kernel,
            WorldFrame {
                bounds: frame,
                geography: None,
            },
            seed,
            controls,
            pins,
            Scale::default(),
        )
    }
    pub fn at_scale(
        kernel: &dyn SpatialKernel,
        world: WorldFrame,
        seed: u64,
        controls: &CoastControls,
        pins: &[Arc<Landmass>],
        scale: Scale,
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
        // A chart is a band of a planet: land grows over the whole globe, pole to pole,
        // and the chart's latitude limits cut it wherever it reaches them.
        let chart = world;
        let world = match world.geography {
            Some(g) if g.south > -90. || g.north < 90. => {
                let (bounds, geography) = g.globe(world.bounds);
                WorldFrame {
                    bounds,
                    geography: Some(geography),
                }
            }
            _ => world,
        };
        let growth::Assembled {
            continents: mut result,
            ocean,
            triggers,
        } = growth::assemble(kernel, world, scale, seed, controls, pins)?;
        if result.land.iter().any(|p| !p.pinned) {
            breakup::islands(
                kernel,
                (world, scale),
                seed,
                controls,
                &mut result,
                ocean.as_ref(),
            )?;
        }
        growth::finish(
            kernel,
            world,
            scale,
            &mut result,
            seed,
            controls.roughness,
            ocean.as_ref(),
            &triggers,
        )?;
        if world.bounds != chart.bounds {
            result.chop(kernel, chart)?;
        }
        result.adopt_in(kernel, pins, world.width())?;
        Ok(result)
    }
    /// Cut grown land to the chart's latitude band; what lies beyond it is dropped.
    fn chop(&mut self, k: &dyn SpatialKernel, chart: WorldFrame) -> Result<(), String> {
        let b = chart.bounds;
        let clip = chart
            .width()
            .map_or(b, |w| Bounds(b.0 - w, b.1, b.2 + w, b.3));
        let mut kept = vec![];
        for mass in &self.land {
            if mass.pinned {
                kept.push(mass.clone());
                continue;
            }
            if let Some(geometry) = k
                .clip_by_rect(&mass.geometry, clip)?
                .and_then(atlas_map::regions::polygon)
            {
                kept.push(Arc::new(Landmass {
                    geometry,
                    ..(**mass).clone()
                }));
            }
        }
        self.land = kept;
        Ok(())
    }
    pub fn adopt(&mut self, k: &dyn SpatialKernel, pins: &[Arc<Landmass>]) -> Result<(), String> {
        self.adopt_in(k, pins, None)
    }
    pub fn adopt_in(
        &mut self,
        k: &dyn SpatialKernel,
        pins: &[Arc<Landmass>],
        width: Option<f64>,
    ) -> Result<(), String> {
        for pin in pins {
            let mut next = vec![];
            for m in &self.land {
                if m.id == pin.id {
                    continue;
                }
                let mask = atlas_publication::features::chart::working(
                    &pin.geometry,
                    k.bounds(&m.geometry)?,
                    width,
                    k,
                )?;
                if !k.relation(
                    &m.geometry,
                    &mask,
                    atlas_map::spatial::Predicate::Intersects,
                )? {
                    next.push(m.clone());
                    continue;
                }
                if m.pinned {
                    return Err("The new coast overlaps another pinned landmass".into());
                }
                if let Some(shape) = k
                    .overlay(&m.geometry, &mask, Overlay::Difference)?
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
        self.waters_in(
            k,
            WorldFrame {
                bounds: frame,
                geography: None,
            },
        )
    }
    pub fn waters_in(
        &self,
        k: &dyn SpatialKernel,
        world: WorldFrame,
    ) -> Result<Vec<WaterBody>, String> {
        let frame = world.bounds;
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
        if let Some(width) = world.width() {
            join_marine_components(k, frame, width, &mut bodies)?;
        }
        Ok(bodies)
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "Refinement needs the child's frame and outline, its seed, coast roughness and sampling scale; none derives from another"
    )]
    pub fn region(
        &self,
        kernel: &dyn SpatialKernel,
        frame: Bounds,
        footprint: Option<&atlas_map::RegionGeometry>,
        seed: u64,
        roughness: f64,
        scale: Scale,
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
                *ring = refine_ring(ring, frame, boundary.as_ref(), seed, roughness, scale)?;
            }
            if let Some(island) = coastal_island(
                &parts,
                frame,
                boundary.as_ref(),
                &coast,
                seed ^ (mass.id.0 as u64 >> 2),
                (roughness, scale),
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
        self.index_in(kernel, None)
    }
    pub fn index_for(
        &self,
        k: &dyn SpatialKernel,
        world: WorldFrame,
        target: Bounds,
    ) -> Result<CoastIndex, String> {
        let images = world
            .width()
            .map(|w| self.in_chart(k, target, w, true))
            .transpose()?;
        images.as_ref().unwrap_or(self).index_in(k, Some(world))
    }
    pub fn index_in(
        &self,
        kernel: &dyn SpatialKernel,
        world: Option<WorldFrame>,
    ) -> Result<CoastIndex, String> {
        let mut segments = vec![];
        for mass in &self.land {
            if let Some(world) = world.filter(|w| w.geography.is_some()) {
                if let Some(coast) = mass.coastline(kernel, world)? {
                    for line in crate::spatial::trace_paths(&coast) {
                        segments.extend(line.windows(2).map(|w| (mass.id, xy(w[0]), xy(w[1]))));
                    }
                }
                continue;
            }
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
fn join_marine_components(
    k: &dyn SpatialKernel,
    frame: Bounds,
    width: f64,
    bodies: &mut Vec<WaterBody>,
) -> Result<(), String> {
    let mut groups = atlas_hpc::UnionFind::new(bodies.len());
    let bounds = bodies
        .iter()
        .map(|b| k.bounds(&b.geometry))
        .collect::<Result<Vec<_>, _>>()?;
    for i in 0..bodies.len() {
        groups.make(i);
    }
    let tolerance = width * 1e-8;
    for (i, a) in bounds
        .iter()
        .enumerate()
        .filter(|(_, b)| b.0 <= frame.0 + tolerance)
    {
        let east = atlas_map::regions::translate(&bodies[i].geometry, width);
        for (j, _) in bounds
            .iter()
            .enumerate()
            .filter(|(j, b)| *j != i && b.2 >= frame.2 - tolerance && b.1 < a.3 && b.3 > a.1)
        {
            if let Some(contact) = k.overlay(&east, &bodies[j].geometry, Overlay::Intersection)? {
                if k.length(&contact)? > tolerance {
                    groups.union(i, j);
                }
            }
        }
    }
    let mut parts = std::collections::BTreeMap::<usize, Vec<Geometry>>::new();
    for (i, b) in bodies.drain(..).enumerate() {
        parts.entry(groups.find(i)).or_default().push(b.geometry);
    }
    let mut largest = None;
    for (id, parts) in parts {
        let geometry = k.union_all(&parts)?.ok_or("Empty marine component")?;
        let area = k.area(&geometry)?;
        if largest.is_none_or(|(_, a)| area > a) {
            largest = Some((bodies.len(), area));
        }
        bodies.push(WaterBody {
            id: Id::v5(
                Id::from_name("V2 marine topology"),
                &(id as u64).to_be_bytes(),
            ),
            geometry,
            open: false,
        });
    }
    if let Some((i, _)) = largest {
        bodies[i].open = true;
    }
    Ok(())
}
fn coastal_island(
    parts: &[Vec<Vec<Position>>],
    frame: Bounds,
    border: Option<&crate::spatial::Boundary>,
    coast: &CoastIndex,
    seed: u64,
    (roughness, scale): (f64, Scale),
) -> Result<Option<Vec<Vec<Position>>>, String> {
    let radius = span(frame) * 0.009 * roughness;
    if radius <= 0. {
        return Ok(None);
    }
    let finest_m = if scale.adaptive_multiplier(None) > 1 {
        scale.measures(frame, None).finest_spacing()
    } else {
        0.
    };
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
                    let shape = lobe_at_scale(
                        p,
                        [radius * 1.35, radius * 0.62],
                        (b[1] - a[1]).atan2(b[0] - a[0]),
                        seed,
                        roughness,
                        finest_m,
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
    scale: Scale,
) -> Result<Vec<Position>, String> {
    let mult = f64::from(scale.adaptive_multiplier(None));
    let finest_m = scale.measures(frame, None).finest_spacing().max(25.);
    let target_step = (scale.trace_step(span(frame), 120.) / mult.sqrt()).max(finest_m * 0.75);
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
                ((cut[1] - cut[0]) * len / target_step).ceil().max(1.) as usize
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
                if inside && room > 0. {
                    let reach = span(frame) / 45.;
                    let amplitude = room.min(reach * 0.28) * roughness;
                    let offset = |key| {
                        let base = sampled_band(key, p, reach, 1.);
                        let fine = if mult > 1. {
                            0.32 * sampled_band(key ^ 0x51a7, p, reach * 0.34, finest_m)
                                + 0.11 * sampled_band(key ^ 0x9c43, p, reach * 0.12, finest_m)
                                + 0.04 * sampled_band(key ^ 0xd2f1, p, reach * 0.045, finest_m)
                        } else {
                            0.
                        };
                        amplitude * (base + fine)
                    };
                    p = [p[0] + offset(seed), p[1] + offset(seed ^ 0xa39f)];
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
    fn inherited_shore_bends_even_when_every_parent_segment_is_shorter_than_a_cell() {
        let frame = Bounds(0., 0., 100_000., 80_000.);
        let shore: Vec<_> = (0..=800)
            .map(|i| Position::xy(10_000. + 100. * f64::from(i), 40_000.))
            .collect();
        for quality in [
            crate::scale::Quality::Draft,
            crate::scale::Quality::Standard,
            crate::scale::Quality::Fine,
        ] {
            let scale = Scale {
                quality,
                level: 1,
                adaptive: None,
            };
            let refined = refine_ring(&shore, frame, None, 42, 0.8, scale).unwrap();
            let bends = refined
                .iter()
                .filter(|p| (xy(**p)[1] - 40_000.).abs() > 20.)
                .count();
            assert!(
                bends > shore.len() / 4,
                "{quality:?}: {bends} displaced vertices"
            );
        }
    }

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

#[cfg(test)]
mod chart_band {
    use super::*;
    use crate::scale::{Geography, Quality};
    use atlas_gis::geometry::NativeGeos;

    /// A chart is a band of a globe: its high latitudes take land in some proportion to
    /// their area, and its latitude limit cuts land without making a shore of the cut.
    #[test]
    fn land_reaches_high_latitudes_and_the_chart_limit_cuts_it() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 4e6, 2e6);
        let geography = Geography::default();
        let world = WorldFrame {
            bounds: frame,
            geography: Some(geography),
        };
        let width = frame.2 - frame.0;
        let band = |south: f64, north: f64| {
            Bounds(
                frame.0 - width,
                geography.northing(frame, south),
                frame.2 + width,
                geography.northing(frame, north),
            )
        };
        let area_in = |g: &Geometry, b| {
            k.clip_by_rect(g, b)
                .unwrap()
                .map_or(0., |g| k.area(&g).unwrap())
        };
        let (mut poleward, mut total, mut cut) = (0., 0., 0);
        for seed in [7, 42, 713, 2024] {
            let land = Continents::at_scale(
                &k,
                world,
                seed,
                &CoastControls::default(),
                &[],
                Scale {
                    quality: Quality::Draft,
                    level: 0,
                    adaptive: None,
                },
            )
            .unwrap();
            for mass in &land.land {
                let g = &mass.geometry;
                total += k.area(g).unwrap();
                poleward += area_in(g, band(50., 70.)) + area_in(g, band(-70., -50.));
                let b = k.bounds(g).unwrap();
                assert!(b.1 >= frame.1 - 1. && b.3 <= frame.3 + 1.);
                if b.1 <= frame.1 + 1. || b.3 >= frame.3 - 1. {
                    cut += 1;
                    let shore = mass.coastline(&k, world).unwrap().unwrap();
                    let outline = k.boundary(g).unwrap().unwrap();
                    assert!(k.length(&shore).unwrap() < k.length(&outline).unwrap() - 1e4);
                }
            }
        }
        // Poleward of 50° is under a fifth of a ±70° equal-area chart.
        let share = poleward / total;
        assert!(share > 0.06, "land poleward of 50°: {share:.3}");
        assert!(cut > 0, "no land reached the chart's latitude limits");
    }
}
