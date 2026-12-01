use super::*;
use crate::continents::{CoastIndex, LandOrigin};
use crate::spatial::edge_distance;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BeltKind {
    SpreadingRidge,
    Transform,
    Trench,
    VolcanicArc,
    ContinentalRift,
    OceanicTrack,
}
impl BeltKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::SpreadingRidge => "spreading-ridge",
            Self::Transform => "transform",
            Self::Trench => "trench",
            Self::VolcanicArc => "volcanic-arc",
            Self::ContinentalRift => "continental-rift",
            Self::OceanicTrack => "oceanic-track",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TectonicBelt {
    pub id: Id,
    pub system: Id,
    pub kind: BeltKind,
    pub axis: Vec<Point>,
    pub width: f64,
}
impl TectonicBelt {
    pub fn geometry(&self) -> Geometry {
        Geometry::LineString {
            coordinates: self.axis.iter().copied().map(Position::XY).collect(),
        }
    }
    pub fn support(&self) -> Bounds {
        let r = self.width;
        self.axis.iter().fold(
            Bounds(
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ),
            |b, &[x, y]| {
                Bounds(
                    b.0.min(x - r),
                    b.1.min(y - r),
                    b.2.max(x + r),
                    b.3.max(y + r),
                )
            },
        )
    }
}
struct Routes(Vec<Arc<TectonicBelt>>);
impl Routes {
    fn add(&mut self, system: Id, kind: BeltKind, slot: u64, width: f64, mut axis: Vec<Point>) {
        axis.dedup();
        if axis.len() < 2 || width <= 0. {
            return;
        }
        let id = Id::v5(Id::v5(system, kind.name().as_bytes()), &slot.to_be_bytes());
        self.0.push(Arc::new(TectonicBelt {
            id,
            system,
            kind,
            axis,
            width,
        }));
    }
    fn clipped(
        &mut self,
        k: &dyn SpatialKernel,
        template: &TectonicBelt,
        domain: &Geometry,
    ) -> Result<(), String> {
        if let Some(g) = k.clip_trace(&template.geometry(), domain)? {
            for (i, line) in crate::spatial::trace_paths(&g).iter().enumerate() {
                self.add(
                    template.system,
                    template.kind,
                    (template.id.0 as u64).wrapping_add(i as u64),
                    template.width,
                    line.iter().copied().map(xy).collect(),
                );
            }
        }
        Ok(())
    }
}
// Fit the sweep direction to the water area. The major axis of a narrow basin
// dominates its structural strike, while a round basin admits several strikes.
fn basin_heading(k: &dyn SpatialKernel, basin: &Province, frame: Bounds) -> Result<f64, String> {
    let mut stations = vec![];
    for row in 0..12 {
        for col in 0..12 {
            let p = at(
                frame,
                (f64::from(col) + 0.5) / 12.,
                (f64::from(row) + 0.5) / 12.,
            );
            stations.push(Position::XY(p));
        }
    }
    let inside = k.covers_points(&basin.geometry, &stations)?;
    let points: Vec<_> = stations
        .into_iter()
        .zip(inside)
        .filter_map(|(p, wet)| wet.then_some(xy(p)))
        .collect();
    if points.len() < 3 {
        return Ok(basin.bearing);
    }
    let count = points.len() as f64;
    let mean = points
        .iter()
        .fold([0., 0.], |a, p| [a[0] + p[0] / count, a[1] + p[1] / count]);
    let [xx, yy, xy] = points.iter().fold([0.; 3], |a, p| {
        let (x, y) = (p[0] - mean[0], p[1] - mean[1]);
        [a[0] + x * x, a[1] + y * y, a[2] + x * y]
    });
    let grain = (xx + yy) * 0.6;
    let (s, c) = (2. * basin.bearing).sin_cos();
    Ok(0.5 * (2. * xy + grain * s).atan2(xx - yy + grain * c))
}

// Follow a connected chain of high-clearance stations across the basin. Direction
// changes and short transforms remain explicit, so their bathymetry shares endpoints.
fn spreading(
    k: &dyn SpatialKernel,
    basin: &Province,
    coast: &CoastIndex,
    roll: Chance,
    routes: &mut Routes,
) -> Result<(), String> {
    let frame = k.bounds(&basin.geometry)?;
    let (s, c) = basin_heading(k, basin, frame)?.sin_cos();
    let (w, h) = (frame.2 - frame.0, frame.3 - frame.1);
    let center = at(frame, 0.5, 0.5);
    let along = w * c.abs() + h * s.abs();
    let across = w * s.abs() + h * c.abs();
    let station = |u: f64, v: f64| {
        let a = (u - 0.5) * along;
        let b = (v - 0.5) * across;
        [center[0] + a * c - b * s, center[1] + a * s + b * c]
    };
    let mask = k.prepare_area(&basin.geometry)?;
    let mut guide = Vec::new();
    let mut previous = roll.between([1., 0.], [0.3, 0.7]);
    let mut offset = 0.;
    let mut raw = Routes(vec![]);
    let width = span(frame) * roll.between([2., 1.], [0.035, 0.09]);
    let sweep = roll.noise(0.26, 3);
    let mut next_offset = 3 + roll.one_of([3., 1.], 6) as i32;
    for i in 1..32 {
        let u = f64::from(i) / 32.;
        let mut best = None;
        let bend = sweep.signed([u, 0.]) * 0.055;
        for j in 1..36 {
            let v = f64::from(j) / 36. + bend;
            let p = station(u, v);
            if !mask.covers(&Geometry::Point {
                coordinates: Position::XY(p),
            })? {
                continue;
            }
            let clearance = (-coast.distance(p)?).min(edge_distance(frame, p));
            let score = clearance / span(frame) - 0.65 * (v - previous).abs()
                + 0.06 * roll.noise(0.38, 2).signed([u, v]);
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, v));
            }
        }
        let Some((_, v)) = best else {
            raw.add(
                basin.id,
                BeltKind::SpreadingRidge,
                i as u64,
                width,
                std::mem::take(&mut guide),
            );
            continue;
        };
        let pos = |v| station(u, v);
        if i >= next_offset && !guide.is_empty() {
            next_offset = i + 4 + roll.one_of([f64::from(i), 8.], 6) as i32;
            let end = pos(v + offset);
            guide.push(end);
            raw.add(
                basin.id,
                BeltKind::SpreadingRidge,
                i as u64,
                width,
                std::mem::take(&mut guide),
            );
            offset =
                roll.between([i as f64, 2.], [0.032, 0.073]) * if offset > 0. { -1. } else { 1. };
            raw.add(
                basin.id,
                BeltKind::Transform,
                i as u64,
                width * 0.32,
                vec![end, pos(v + offset)],
            );
        }
        guide.push(pos(v + offset));
        previous = v;
    }
    raw.add(basin.id, BeltKind::SpreadingRidge, 32, width, guide);
    for b in raw.0 {
        routes.clipped(k, &b, &basin.geometry)?;
    }
    Ok(())
}

fn paired_margin(
    k: &dyn SpatialKernel,
    coast: &CoastIndex,
    p: &Province,
    water: &Geometry,
    routes: &mut Routes,
) -> Result<(), String> {
    let mut arc = vec![];
    let mut trench = vec![];
    let mut raw = Routes(vec![]);
    let width = p.length * 0.23;
    for (i, e) in p.corridors.edges.iter().enumerate() {
        let a = p.corridors.nodes[&e.from];
        let b = p.corridors.nodes[&e.to];
        let len = (a[0] - b[0]).hypot(a[1] - b[1]);
        if len == 0. {
            continue;
        }
        let normal = [(a[1] - b[1]) / len, (b[0] - a[0]) / len];
        let offset = |sign: f64| {
            let d = (coast.distance(a)?.abs() + width * 1.65) * sign;
            Ok::<_, String>([a[0] + normal[0] * d, a[1] + normal[1] * d])
        };
        let left = offset(1.)?;
        let right = offset(-1.)?;
        let off = if coast.distance(left)? < coast.distance(right)? {
            left
        } else {
            right
        };
        if coast.distance(off)? < 0. {
            trench.push(off);
            arc.push(a);
        } else {
            raw.add(
                p.id,
                BeltKind::Trench,
                i as u64,
                width,
                std::mem::take(&mut trench),
            );
            routes.add(
                p.id,
                BeltKind::VolcanicArc,
                i as u64,
                width * 1.45,
                std::mem::take(&mut arc),
            );
        }
    }
    raw.add(p.id, BeltKind::Trench, u64::MAX, width, trench);
    routes.add(p.id, BeltKind::VolcanicArc, u64::MAX, width * 1.45, arc);
    for b in raw.0 {
        routes.clipped(k, &b, water)?;
    }
    Ok(())
}

pub(super) fn compose(
    k: &dyn SpatialKernel,
    world: crate::scale::WorldFrame,
    land: &Continents,
    provinces: &mut Vec<Arc<Province>>,
    seed: u64,
    c: StructureControls,
) -> Result<Vec<Arc<TectonicBelt>>, String> {
    let frame = world.bounds;
    let images = world
        .width()
        .map(|w| land.in_chart(k, frame, w, true))
        .transpose()?;
    let chart_land = images.as_ref().unwrap_or(land);
    let coast = chart_land.index_in(k, Some(world))?;
    let mut routes = Routes(vec![]);
    let Some(water) = chart_land
        .water(k, &atlas_map::regions::rectangle(frame))?
        .and_then(polygon)
    else {
        return Ok(routes.0);
    };
    let roll = Chance::for_seed(seed, "ocean crust");
    let water_domain = k.union_all(&world.copies(&water))?.ok_or("Empty ocean")?;
    let bank = shelves(k, world, land, &water_domain, &mut routes)?;
    for p in provinces.iter().filter(|p| {
        p.corridors
            .edges
            .first()
            .is_some_and(|e| e.attribute == Corridor::Margin)
    }) {
        paired_margin(k, &coast, p, &water_domain, &mut routes)?;
    }
    for body in chart_land.waters_in(k, world)? {
        let parent = body.id;
        let zones = marine_domains(k, body, bank.as_ref())?;
        for (material, shape) in zones {
            for (i, part) in crate::continents::polygons(&shape)?.iter().enumerate() {
                let geometry = Geometry::Polygon {
                    coordinates: part.clone(),
                };
                let area = k.area(&geometry)?;
                if area <= 0. {
                    continue;
                }
                let id = Id::v5(Id::v5(parent, &[material as u8]), &(i as u64).to_be_bytes());
                let local = roll.about(&id.to_bytes());
                let p = Province {
                    id,
                    parent,
                    pinned: false,
                    center: xy(k.interior_position(&geometry)?),
                    bearing: c.orientation + local.angle([0., 0.]),
                    length: area.sqrt() * 0.4,
                    geometry,
                    corridors: Graph::default(),
                    material,
                };
                if material == Material::OceanBasalt
                    && area > span(frame).powi(2) * 0.045
                    && local.indexed(2) < c.activity * 1.8
                {
                    spreading(k, &p, &coast, local, &mut routes)?;
                }
                provinces.push(Arc::new(p));
            }
        }
    }
    Ok(routes.0)
}

fn shelves(
    k: &dyn SpatialKernel,
    world: crate::scale::WorldFrame,
    land: &Continents,
    water: &Geometry,
    routes: &mut Routes,
) -> Result<Option<Geometry>, String> {
    let frame = world.bounds;
    let mut banks = vec![];
    for m in &land.land {
        let scale = k.area(&m.geometry)?.sqrt();
        let width = (scale * 0.072).min(190_000.).min(span(frame) * 0.08);
        // A shelf is broad off a passive coast with a wide sedimentary apron and
        // narrow or absent where deep water comes close to shore.
        let reach = |base: f64, spread: f64| super::ragged::Reach {
            base,
            spread,
            chance: Chance::for_seed(m.id.0 as u64, "continental shelf"),
        };
        let bank = super::ragged::band(k, &super::ragged::rings(&m.geometry)?, reach(width, 1.))?;
        if let Some(bank) = bank {
            banks.extend(world.copies(&bank));
        }
        banks.extend(world.copies(&m.geometry));
        match &m.origin {
            LandOrigin::ShelfChain { mainland } => {
                if let Some(parent) = land.land.iter().find(|g| g.id == *mainland) {
                    for rings in crate::continents::polygons(&m.geometry)? {
                        let island = Geometry::Polygon {
                            coordinates: rings.clone(),
                        };
                        let parent = atlas_publication::features::chart::working(
                            &parent.geometry,
                            k.bounds(&island)?,
                            world.width(),
                            k,
                        )?;
                        let points = k.nearest_points(&island, &parent)?;
                        if points[0] != points[1] {
                            let link = vec![points.map(xy).to_vec()];
                            if let Some(bank) = super::ragged::band(k, &link, reach(width, 0.4))? {
                                banks.extend(world.copies(&bank));
                            }
                        }
                    }
                }
            }
            LandOrigin::OceanicIsland { track, radius } => {
                routes.add(m.id, BeltKind::OceanicTrack, 0, radius * 3.4, track.clone())
            }
            LandOrigin::Rifted { axis, half_opening } => {
                for (i, line) in crate::spatial::trace_paths(axis).iter().enumerate() {
                    let belt = TectonicBelt {
                        id: Id::v5(m.id, &(i as u64).to_be_bytes()),
                        system: m.id,
                        kind: BeltKind::ContinentalRift,
                        axis: line.iter().copied().map(xy).collect(),
                        width: *half_opening,
                    };
                    routes.clipped(k, &belt, water)?;
                }
            }
            _ => (),
        }
    }
    Ok(if banks.is_empty() {
        None
    } else {
        k.union_all(&banks)?
    })
}

fn marine_domains(
    k: &dyn SpatialKernel,
    body: crate::continents::WaterBody,
    bank: Option<&Geometry>,
) -> Result<Vec<(Material, Geometry)>, String> {
    let mut zones = vec![];
    if !body.open {
        zones.push((Material::MarineSediment, body.geometry));
    } else if let Some(bank) = bank {
        for (op, material) in [
            (Overlay::Intersection, Material::ShelfSediment),
            (Overlay::Difference, Material::OceanBasalt),
        ] {
            if let Some(g) = k.overlay(&body.geometry, bank, op)?.and_then(polygon) {
                zones.push((material, g));
            }
        }
    } else {
        zones.push((Material::OceanBasalt, body.geometry));
    }
    Ok(zones)
}
