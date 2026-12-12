use crate::chance::{sampled_band, Chance, Fractal, FractalShape};
use crate::scale::{Scale, ScaleContext, WorldFrame};
use crate::spatial::{at, edge_distance, span, xy, LineIndex, Point};
use atlas_map::{
    spatial::{AreaMask, Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{f64::consts::TAU, rc::Rc, sync::Arc};
mod body;
mod breakup;
mod coast_profile;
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
        reason = "Refinement needs the child's frame, outline, seed, roughness, ScaleContext and parent finest spacing; none derives from another"
    )]
    pub fn region(
        &self,
        kernel: &dyn SpatialKernel,
        frame: Bounds,
        footprint: Option<&atlas_map::RegionGeometry>,
        seed: u64,
        roughness: f64,
        ctx: ScaleContext,
        parent_finest_m: f64,
    ) -> Result<Self, String> {
        let mut land: Vec<Arc<Landmass>> = vec![];
        let boundary = footprint
            .map(|b| crate::spatial::Boundary::new(kernel, b))
            .transpose()?;
        let coast = self.index(kernel)?;
        let profile = coast_profile::CoastProfile::new(seed)?;
        let other_bounds: Vec<Bounds> = self
            .land
            .iter()
            .map(|m| kernel.bounds(&m.geometry))
            .collect::<Result<_, _>>()?;

        for (idx, mass) in self.land.iter().enumerate() {
            if mass.pinned || !crate::spatial::intersects(other_bounds[idx], frame) {
                land.push(mass.clone());
                continue;
            }
            let base_parts = polygons(&mass.geometry)?.to_vec();
            let mut refined_parts = Vec::with_capacity(base_parts.len() + 4);
            for poly in &base_parts {
                let mut refined_poly = Vec::with_capacity(poly.len());
                for ring in poly {
                    let next_ring = refine_ring_safe(
                        kernel,
                        ring,
                        frame,
                        boundary.as_ref(),
                        &profile,
                        roughness,
                        ctx,
                        parent_finest_m,
                    )?;
                    refined_poly.push(next_ring);
                }
                let candidate = Geometry::Polygon {
                    coordinates: refined_poly.clone(),
                };
                if kernel.canonical(&candidate).is_ok() {
                    refined_parts.push(refined_poly);
                } else {
                    refined_parts.push(poly.clone());
                }
            }

            // Ensure refined continent does not encroach across a narrow strait onto a neighbour.
            let mut candidate_shape = Geometry::MultiPolygon {
                coordinates: refined_parts.clone(),
            };
            let mut accepted = kernel.canonical(&candidate_shape).ok().filter(|geom| {
                !encroaches_neighbor(kernel, geom, idx, &self.land, &land, &other_bounds)
            });
            if accepted.is_none() {
                // Fall back to halved global amplitude across rings before giving up on this mass.
                for &scale_amp in &[0.5, 0.25] {
                    let mut fallback_parts = Vec::with_capacity(base_parts.len());
                    for poly in &base_parts {
                        let mut fallback_poly = Vec::with_capacity(poly.len());
                        for ring in poly {
                            fallback_poly.push(refine_ring(
                                ring,
                                frame,
                                boundary.as_ref(),
                                &profile,
                                roughness * scale_amp,
                                ctx,
                                parent_finest_m,
                            )?);
                        }
                        fallback_parts.push(fallback_poly);
                    }
                    candidate_shape = Geometry::MultiPolygon {
                        coordinates: fallback_parts.clone(),
                    };
                    if let Some(geom) = kernel.canonical(&candidate_shape).ok().filter(|geom| {
                        !encroaches_neighbor(kernel, geom, idx, &self.land, &land, &other_bounds)
                    }) {
                        refined_parts = fallback_parts;
                        accepted = Some(geom);
                        break;
                    }
                }
            }

            let mut final_parts = match accepted {
                Some(ref g) => polygons(g)?.to_vec(),
                None => base_parts,
            };
            let extra_islands = coastal_islands(
                kernel,
                &final_parts,
                frame,
                boundary.as_ref(),
                &coast,
                &profile,
                seed ^ (mass.id.0 as u64 >> 2),
                roughness,
                ctx,
            )?;
            for island in extra_islands {
                let mut with_island = final_parts.clone();
                with_island.push(island);
                let test = Geometry::MultiPolygon {
                    coordinates: with_island.clone(),
                };
                if kernel.canonical(&test).is_ok_and(|g| {
                    !encroaches_neighbor(kernel, &g, idx, &self.land, &land, &other_bounds)
                }) {
                    final_parts = with_island;
                }
            }

            let shape = Geometry::MultiPolygon {
                coordinates: final_parts,
            };
            match kernel.canonical(&shape) {
                Ok(geometry) => land.push(Arc::new(Landmass {
                    geometry,
                    ..(**mass).clone()
                })),
                Err(_) => land.push(mass.clone()),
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
fn encroaches_neighbor(
    kernel: &dyn SpatialKernel,
    candidate: &Geometry,
    self_idx: usize,
    all: &[Arc<Landmass>],
    already_refined: &[Arc<Landmass>],
    all_bounds: &[Bounds],
) -> bool {
    let Ok(cb) = kernel.bounds(candidate) else {
        return true;
    };
    for (j, b) in all_bounds.iter().enumerate() {
        if j == self_idx || !crate::spatial::intersects(cb, *b) {
            continue;
        }
        let other = if j < already_refined.len() {
            &already_refined[j].geometry
        } else {
            &all[j].geometry
        };
        if kernel
            .relation(candidate, other, Predicate::Intersects)
            .unwrap_or(true)
        {
            return true;
        }
    }
    false
}

#[expect(
    clippy::too_many_arguments,
    reason = "Ring refinement requires spatial kernel, frame, boundary, coast profile, roughness, scale context and parent spacing"
)]
fn refine_ring_safe(
    kernel: &dyn SpatialKernel,
    ring: &[Position],
    frame: Bounds,
    boundary: Option<&crate::spatial::Boundary>,
    profile: &coast_profile::CoastProfile,
    roughness: f64,
    ctx: ScaleContext,
    parent_finest_m: f64,
) -> Result<Vec<Position>, String> {
    for &factor in &[1.0, 0.5, 0.25, 0.0] {
        let refined = refine_ring(
            ring,
            frame,
            boundary,
            profile,
            roughness * factor,
            ctx,
            parent_finest_m,
        )?;
        let poly = Geometry::Polygon {
            coordinates: vec![refined.clone()],
        };
        if factor == 0.0 || kernel.canonical(&poly).is_ok() {
            return Ok(refined);
        }
    }
    Ok(ring.to_vec())
}

#[expect(
    clippy::too_many_arguments,
    reason = "Island placement checks existing rings, frame, boundary, coast index, profile, seed, roughness and scale context"
)]
fn coastal_islands(
    kernel: &dyn SpatialKernel,
    parts: &[Vec<Vec<Position>>],
    frame: Bounds,
    border: Option<&crate::spatial::Boundary>,
    coast: &CoastIndex,
    profile: &coast_profile::CoastProfile,
    seed: u64,
    roughness: f64,
    ctx: ScaleContext,
) -> Result<Vec<Vec<Vec<Position>>>, String> {
    let base_r = span(frame) * 0.008 * roughness;
    if base_r <= 25. || roughness <= 0. {
        return Ok(vec![]);
    }
    let finest_m = if ctx.adaptive > 1 { ctx.finest_m } else { 0. };
    // Estimate coastline length inside frame to budget islands proportionally.
    let mut coast_in_frame = 0.;
    for ring in parts.iter().filter_map(|p| p.first()) {
        for w in ring.windows(2) {
            let (a, b) = (xy(w[0]), xy(w[1]));
            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            if edge_distance(frame, mid) > 0. {
                coast_in_frame += (b[1] - a[1]).hypot(b[0] - a[0]);
            }
        }
    }
    let budget = ((coast_in_frame / (span(frame) * 0.35)).ceil() as usize).clamp(2, 12);
    let mut islands: Vec<Vec<Vec<Position>>> = Vec::new();
    let mut centers: Vec<(Point, f64)> = Vec::new();
    let draw = Chance::for_seed(seed, "coast.regional.island");

    for (ri, ring) in parts.iter().filter_map(|p| p.first()).enumerate() {
        let mut walked = 0.;
        let stride = (span(frame) * 0.05).max(base_r * 6.);
        let mut next_check = stride * 0.5;
        for (i, w) in ring.windows(2).enumerate() {
            if islands.len() >= budget {
                break;
            }
            let (a, b) = (xy(w[0]), xy(w[1]));
            let len = (b[1] - a[1]).hypot(b[0] - a[0]);
            if len <= 1e-3 {
                continue;
            }
            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            if edge_distance(frame, mid) <= 0. {
                continue;
            }
            walked += len;
            if walked < next_check {
                continue;
            }
            next_check = walked + stride * (0.7 + 0.6 * draw.unit([ri as f64, i as f64]));

            let rugged = profile.character_at(mid);
            let odds = 0.24 + 0.36 * rugged;
            if draw.unit([i as f64, ri as f64 + 17.]) > odds {
                continue;
            }

            let bearing = (b[1] - a[1]).atan2(b[0] - a[0]);
            let nx = (b[1] - a[1]) / len;
            let ny = -(b[0] - a[0]) / len;
            // Rugged coasts spawn clustered skerries/islets; smooth coasts spawn thin barrier islands.
            let cluster = if rugged > 0.45 {
                1 + usize::from(draw.unit([i as f64, 3.]) < 0.65)
                    + usize::from(draw.unit([i as f64, 4.]) < 0.30)
            } else {
                1
            };

            for side in [-1., 1.] {
                let mut placed_any = false;
                for c in 0..cluster {
                    if islands.len() >= budget {
                        break;
                    }
                    let u = draw.unit([i as f64 * 13. + c as f64, side + 9.]);
                    let v = draw.unit([i as f64 * 19. + c as f64, side + 23.]);
                    let (rx, ry, offset) = if rugged > 0.45 {
                        let r = base_r * (0.45 + 0.95 * u) * (if c == 0 { 1.0 } else { 0.62 });
                        (
                            r * (1.2 + 0.7 * v),
                            r * (0.45 + 0.35 * u),
                            r * (2.8 + 2.4 * v),
                        )
                    } else {
                        // Barrier island / sandspit elongated parallel to shore.
                        let r_long = base_r * (1.5 + 1.2 * u);
                        let r_short = base_r * (0.24 + 0.16 * v);
                        (r_long, r_short, r_short * (4.5 + 2.5 * u))
                    };
                    let along_jitter = (v - 0.5) * rx * 2.8 * (c as f64);
                    let p = [
                        mid[0] + side * nx * offset + (b[0] - a[0]) / len * along_jitter,
                        mid[1] + side * ny * offset + (b[1] - a[1]) / len * along_jitter,
                    ];
                    let max_r = rx.max(ry);
                    let room = match border {
                        Some(bd) => bd.inside_distance(p)?,
                        None => edge_distance(frame, p),
                    };
                    let clear_others = centers
                        .iter()
                        .all(|&(q, qr)| (p[0] - q[0]).hypot(p[1] - q[1]) > (max_r + qr) * 1.45);
                    if room > max_r * 2.2 && clear_others && coast.distance(p)? < -max_r * 1.6 {
                        let shape = lobe_at_scale(
                            p,
                            [rx, ry],
                            bearing + (u - 0.5) * if rugged > 0.45 { 0.55 } else { 0.12 },
                            seed ^ ((i as u64) << 12) ^ (c as u64 * 0x9e37),
                            roughness,
                            finest_m,
                        );
                        if kernel.canonical(&shape).is_ok() {
                            islands.push(polygons(&shape)?[0].clone());
                            centers.push((p, max_r));
                            placed_any = true;
                        }
                    }
                }
                if placed_any {
                    break;
                }
            }
        }
    }
    Ok(islands)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Ring subdivision reads ring, frame, boundary, coast profile, roughness, scale context and parent spacing"
)]
fn refine_ring(
    ring: &[Position],
    frame: Bounds,
    boundary: Option<&crate::spatial::Boundary>,
    profile: &coast_profile::CoastProfile,
    roughness: f64,
    ctx: ScaleContext,
    parent_finest_m: f64,
) -> Result<Vec<Position>, String> {
    let finest_m = ctx.finest_m.max(8.);
    let target_step = (finest_m * 0.9).max(10.);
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
            let seg_step = (cut[1] - cut[0]) * len / steps as f64;
            for i in 0..steps {
                let t = i as f64 / steps as f64;
                let mut p = pos(cut[0] + (cut[1] - cut[0]) * t);
                // Leave both endpoints of a segment crossing an irregular regional border on
                // the parent course. Adjacent independently refined regions share that crossing.
                let room = match boundary {
                    Some(b) => b.inside_distance(p)? - seg_step,
                    None => edge_distance(frame, p),
                };
                if inside && room > 0. && roughness > 0. {
                    let [dx, dy] = profile.displacement(p, parent_finest_m, finest_m, roughness);
                    let mag = dx.hypot(dy);
                    let limit = room * 0.35;
                    let scale = if mag > limit && mag > 0. {
                        limit / mag
                    } else {
                        1.
                    };
                    p = [p[0] + dx * scale, p[1] + dy * scale];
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
            let ctx = ScaleContext::of(frame, scale, None, true, Some(20_000.));
            let profile = coast_profile::CoastProfile::new(42).unwrap();
            let refined = refine_ring(&shore, frame, None, &profile, 0.8, ctx, 2_000.).unwrap();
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
    fn regional_coast_refines_narrow_bay_without_rollback_and_emits_coastal_islands() {
        let k = atlas_gis::geometry::NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 900_000., 900_000.);
        // Mainland with a narrow 25 km fjord-like bay along its eastern shore.
        let ring = vec![
            Position::xy(50_000., 100_000.),
            Position::xy(420_000., 100_000.),
            Position::xy(420_000., 430_000.),
            Position::xy(260_000., 440_000.),
            Position::xy(420_000., 465_000.),
            Position::xy(420_000., 800_000.),
            Position::xy(50_000., 800_000.),
            Position::xy(50_000., 100_000.),
        ];
        let parent = Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("mainland"),
                origin: LandOrigin::default(),
                geometry: Geometry::Polygon {
                    coordinates: vec![ring],
                },
                pinned: false,
            })],
        };
        let scale = Scale {
            quality: crate::scale::Quality::Standard,
            level: 1,
            adaptive: None,
        };
        let ctx = ScaleContext::of(frame, scale, None, true, Some(20_000.));
        let refined = parent
            .region(&k, frame, None, 77, 0.85, ctx, 2_000.)
            .unwrap();
        let main_len = k
            .length(&k.boundary(&refined.land[0].geometry).unwrap().unwrap())
            .unwrap();
        let orig_len = k
            .length(&k.boundary(&parent.land[0].geometry).unwrap().unwrap())
            .unwrap();
        assert!(
            main_len > orig_len * 1.03,
            "refined coast ({main_len:.0} m) should gain detail over parent ({orig_len:.0} m) without rolling back"
        );
        let total_parts: usize = refined
            .land
            .iter()
            .map(|m| polygons(&m.geometry).unwrap().len())
            .sum();
        assert!(
            total_parts >= 2,
            "expected coastal islands along 700 km regional coast, got {total_parts} polygon parts"
        );
        for m in &refined.land {
            assert!(
                k.area(&m.geometry).unwrap() > 0.,
                "refined landmass must have positive valid area"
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
