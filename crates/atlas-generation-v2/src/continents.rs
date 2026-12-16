use crate::chance::{sampled_band, Chance, Fractal, FractalShape};
use crate::past::GreatCold;
use crate::scale::{Scale, ScaleContext, WorldFrame};
use crate::spatial::{at, span, xy, LineIndex, Point};
use atlas_chance::forms::body;
use atlas_map::{
    spatial::{AreaMask, Overlay, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{f64::consts::TAU, rc::Rc, sync::Arc};

impl body::Surface for WorldFrame {
    fn dx(&self, x: f64) -> f64 {
        (*self).dx(x)
    }
    fn sample(&self, p: Point, f: impl Fn(Point) -> f64) -> f64 {
        (*self).sample(p, f)
    }
}
pub use atlas_chance::forms::{body_form, chain, chain_form, coast_form};
mod breakup;
mod coast;
#[cfg(test)]
mod coast_form_tests;
mod growth;
mod islands;
pub use coast::{
    CoastCauses, CoastContext, CoastReach, CraftShores, ParentCauses, ShoreForms, ShoreMargin,
    WorldCauses,
};
pub use islands::{
    IslandContext, IslandDomain, IslandForm, IslandFormFacts, IslandSetting, ISLAND_FORMS,
};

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
    /// The reaches its coast is cut into where a region refined it, each with its form
    /// and the causes it was drawn for.
    #[serde(default)]
    pub reaches: Vec<CoastReach>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Continents {
    pub land: Vec<Arc<Landmass>>,
    #[serde(default)]
    pub islands: crate::resolution::SubjectSet<IslandDomain>,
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
    let (s, c) = angle.sin_cos();
    let samples = 192;
    let coast = Fractal::new(
        Chance::for_seed(seed, "coast.lobe"),
        1.,
        5,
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
            &GreatCold::default(),
        )
    }
    /// The land of a world grown at `scale`, its coasts shaped by the forms their
    /// causes favour, among them `great_cold`.
    #[expect(
        clippy::too_many_arguments,
        reason = "A world reads its frame, seed, authored coasts and pins, scale and the great cold its shores knew; none derives from another"
    )]
    pub fn at_scale(
        kernel: &dyn SpatialKernel,
        world: WorldFrame,
        seed: u64,
        controls: &CoastControls,
        pins: &[Arc<Landmass>],
        scale: Scale,
        great_cold: &GreatCold,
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
            cell_m,
        } = growth::assemble(kernel, world, scale, seed, controls, pins)?;
        if result.land.iter().any(|p| !p.pinned) {
            breakup::islands(
                kernel,
                (world, scale),
                seed,
                controls,
                &mut result,
                (ocean.as_ref(), great_cold),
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
        )?;
        let causes = WorldCauses { world, great_cold };
        result = result.shaped_world(
            kernel,
            &causes,
            scale,
            seed,
            controls,
            ocean.as_ref(),
            cell_m,
        )?;
        if world.bounds != chart.bounds {
            result.chop(kernel, chart)?;
        }
        result.adopt_in(kernel, pins, world.width())?;
        let world_ctx = ScaleContext::of(chart.bounds, scale, None, false, None);
        let chart_causes = WorldCauses {
            world: chart,
            great_cold,
        };
        result.resolve_islands(IslandContext {
            kernel,
            world: chart,
            boundary: None,
            parent: None,
            scale: world_ctx,
            seed,
            world_seed: seed,
            roughness: controls.roughness,
            fragmentation: controls.fragmentation,
            has_parent: false,
            causes: &chart_causes,
        })?;
        Ok(result)
    }
    /// The grown coasts shaped by the forms of their reaches, from the world's finest
    /// length up to two growth cells, below which the flood does not organise them.
    /// Straits stay open.
    #[expect(
        clippy::too_many_arguments,
        reason = "World shaping reads the grown land, its causes and scale, the seed, the authored roughness, the straits and the growth cell; none derives from another"
    )]
    fn shaped_world(
        &self,
        kernel: &dyn SpatialKernel,
        causes: &WorldCauses<'_>,
        scale: Scale,
        seed: u64,
        controls: &CoastControls,
        straits: Option<&Geometry>,
        cell_m: f64,
    ) -> Result<Self, String> {
        let world = causes.world;
        let b = world.bounds;
        let frame = world
            .width()
            .map_or(b, |w| Bounds(b.0 - w, b.1, b.2 + w, b.3));
        let mut water = Vec::new();
        if let Some(straits) = straits {
            for poly in polygons(straits)? {
                for (i, ring) in poly.iter().enumerate() {
                    water.push(coast::sea_left(ring, i == 0));
                }
            }
        }
        let context = CoastContext {
            world_seed: seed,
            roughness: controls.roughness,
            scale: crate::scale::ScaleContext::of(b, scale, None, false, None),
            coarsest_m: 2. * cell_m,
            causes,
        };
        self.shape_coasts(kernel, frame, None, water, seed, &context)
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
    /// The coasts of a region inside `frame` and, if given, its `footprint`, refined
    /// from these: each reach shaped by its form in the band the parent could not show.
    pub fn region(
        &self,
        kernel: &dyn SpatialKernel,
        frame: Bounds,
        footprint: Option<&atlas_map::RegionGeometry>,
        seed: u64,
        context: &CoastContext<'_>,
    ) -> Result<Self, String> {
        let boundary = footprint
            .map(|b| crate::spatial::Boundary::new(kernel, b))
            .transpose()?;
        let mut refined =
            self.shape_coasts(kernel, frame, boundary.as_ref(), Vec::new(), seed, context)?;
        refined.resolve_islands(IslandContext {
            kernel,
            world: WorldFrame {
                bounds: frame,
                geography: None,
            },
            boundary: boundary.as_ref(),
            parent: Some(&self.islands),
            scale: context.scale,
            seed,
            world_seed: context.world_seed,
            roughness: context.roughness,
            fragmentation: context.roughness,
            has_parent: true,
            causes: context.causes,
        })?;
        Ok(refined)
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
    fn world_coasts_take_their_forms_by_latitude_and_leave_straits_open() {
        let k = atlas_spatial::geometry::NativeGeos::new(0.01).unwrap();
        let km = 1_000.;
        // A chart from the equator to 80 degrees north: a cold mass in the north, a
        // warm one in the south, and a strait between two blocks of the cold one.
        let world = WorldFrame {
            bounds: Bounds(0., 0., 600. * km, 600. * km),
            geography: Some(crate::scale::Geography {
                cylindrical: false,
                south: 0.,
                north: 80.,
                projection: crate::scale::Projection::EvenDegrees,
            }),
        };
        let block = |name: &str, x0: f64, y0: f64, x1: f64, y1: f64| {
            Arc::new(Landmass {
                id: Id::from_name(name),
                origin: LandOrigin::Continental,
                geometry: atlas_map::regions::rectangle(Bounds(x0 * km, y0 * km, x1 * km, y1 * km)),
                pinned: false,
                reaches: Vec::new(),
            })
        };
        let grown = Continents {
            land: vec![
                block("north-west", 100., 420., 290., 560.),
                block("north-east", 310., 420., 500., 560.),
                block("south", 100., 40., 500., 180.),
            ],
            ..Default::default()
        };
        let strait =
            atlas_map::regions::rectangle(Bounds(293. * km, 400. * km, 307. * km, 580. * km));
        let shaped = grown
            .shaped_world(
                &k,
                &WorldCauses {
                    world,
                    great_cold: &GreatCold::default(),
                },
                Scale::default(),
                4,
                &CoastControls::default(),
                Some(&strait),
                20. * km,
            )
            .unwrap();
        let forms = |i: usize| {
            shaped.land[i]
                .reaches
                .iter()
                .map(|r| r.form)
                .collect::<Vec<_>>()
        };
        let (north, south) = ([forms(0), forms(1)].concat(), forms(2));
        assert!(!north.is_empty() && !south.is_empty());
        let fjords = |f: &[coast_form::CoastForm]| {
            f.iter()
                .filter(|&&x| x == coast_form::CoastForm::Fjord)
                .count() as f64
                / f.len() as f64
        };
        assert!(fjords(&north) > 0.5, "{north:?}");
        assert_eq!(fjords(&south), 0., "{south:?}");
        for (before, after) in grown.land.iter().zip(&shaped.land) {
            let length = |g: &Geometry| k.length(&k.boundary(g).unwrap().unwrap()).unwrap();
            assert!(length(&after.geometry) > 1.2 * length(&before.geometry));
            let wet = k
                .intersection_areas(&strait, std::slice::from_ref(&after.geometry))
                .unwrap();
            assert!(wet[0] < 1., "{} m2 of land in the strait", wet[0]);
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
    use atlas_spatial::geometry::NativeGeos;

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
                &GreatCold::default(),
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
                    // The cut is no shore: an island grazing the limit loses a short one.
                    let outline = k.length(&outline).unwrap();
                    assert!(k.length(&shore).unwrap() < outline * 0.999);
                }
            }
        }
        // Poleward of 50° is under a fifth of a ±70° equal-area chart.
        let share = poleward / total;
        assert!(share > 0.06, "land poleward of 50°: {share:.3}");
        assert!(cut > 0, "no land reached the chart's latitude limits");
    }
}
