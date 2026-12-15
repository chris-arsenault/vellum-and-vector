use super::*;
use crate::chance::{Stride, Walker, Whims};
use crate::continents::{polygons, Landmass};
use atlas_materials as materials;

// Cut a belt from the still-unassigned rock, retaining both sides of the contact.
fn carve(
    k: &dyn SpatialKernel,
    remaining: &mut Option<Geometry>,
    belt: &Geometry,
) -> Result<Option<Geometry>, String> {
    let Some(rock) = remaining.as_ref() else {
        return Ok(None);
    };
    let cut = k
        .overlay(rock, belt, Overlay::Intersection)?
        .and_then(polygon);
    if cut.is_some() {
        *remaining = k
            .overlay(rock, belt, Overlay::Difference)?
            .and_then(polygon);
    }
    Ok(cut)
}

struct Crust<'a> {
    kernel: &'a dyn SpatialKernel,
    mass: &'a Landmass,
    bearing: f64,
    scale: f64,
    draw: Chance,
    controls: StructureControls,
    sampling: crate::scale::Scale,
}
impl Crust<'_> {
    fn province(
        &self,
        slot: u64,
        geometry: Geometry,
        crust: materials::Crust,
        corridors: Graph<Corridor>,
        bearing: f64,
    ) -> Result<Arc<Province>, String> {
        let center = xy(self.kernel.interior_position(&geometry)?);
        let length = self.kernel.area(&geometry)?.sqrt() * 0.43;
        Ok(Arc::new(Province {
            id: Id::v5(self.mass.id, &slot.to_be_bytes()),
            parent: self.mass.id,
            pinned: false,
            geometry,
            center,
            crust,
            bearing,
            length,
            corridors,
        }))
    }
}

// Follow a portion of the *inset shoreline*. A volcanic margin then curves with
// its continent and influences both the onshore arc and the offshore trench.
fn arc_trace(
    k: &dyn SpatialKernel,
    inner: &Geometry,
    start: f64,
    draw: Chance,
    id: Id,
) -> Result<Graph<Corridor>, String> {
    let mut longest = None;
    for ring in polygons(inner)?.iter().filter_map(|p| p.first()) {
        let line = Geometry::LineString {
            coordinates: ring.clone(),
        };
        let length = k.length(&line)?;
        if longest.as_ref().is_none_or(|(best, _)| length > *best) {
            longest = Some((length, line));
        }
    }
    let (_, line) = longest.ok_or("Empty continental interior")?;
    let span = draw.between([1., 0.], [0.12, 0.43]);
    let points = (0..=20)
        .map(|i| {
            k.line_at(&line, (start + span * i as f64 / 20.).fract())
                .map(xy)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Graph::drawn(id, &points, Corridor::Margin)
}

pub(super) fn crustal_trace(
    mask: &dyn atlas_map::spatial::AreaMask,
    root: Node,
    bearing: f64,
    reach: f64,
    draw: Chance,
    kind: Corridor,
) -> Result<Graph<Corridor>, String> {
    let stride = Stride {
        fan: &[-0.65, -0.30, 0., 0.30, 0.65],
        whim: 0.22,
        drift: 0.18,
        span: reach * 2.,
    };
    let mut graph = Graph::default();
    let mut arms = vec![(root.clone(), bearing), (root, bearing + PI)];
    let field = draw.noise(reach * 4., 3);
    for arm in 0..3 {
        let Some((mut last, heading)) = arms.get(arm).cloned() else {
            break;
        };
        let mut walker = Walker {
            point: last.position,
            heading,
        };
        let winds = Whims {
            turn: draw.nth(arm as i32),
            drift: draw.nth(arm as i32 + 3),
        };
        let base_steps = match kind {
            Corridor::Suture => 9 + draw.one_of([arm as f64, 4.], 13),
            _ => 4 + draw.one_of([arm as f64, 4.], 9),
        };
        for i in 0..base_steps {
            let advanced = walker
                .step(&stride, winds, arm as f64, reach * i as f64, reach, |p| {
                    let segment = Geometry::LineString {
                        coordinates: vec![Position::XY(last.position), Position::XY(p)],
                    };
                    Ok(mask
                        .covers(&segment)
                        .map_err(std::io::Error::other)?
                        .then(|| 1.4 * field.signed(p)))
                })
                .map_err(|e| e.to_string())?;
            if !advanced {
                break;
            }
            let next = Node {
                id: Id::v5(last.id, &[arm as u8, i as u8]),
                position: walker.point,
            };
            graph.connect(last, next.clone(), kind);
            if arm == 0 && i == 1 {
                arms.push((
                    next.clone(),
                    walker.heading + draw.between([2., 2.], [0.65, 1.45]),
                ));
            }
            last = next;
        }
    }
    Ok(graph)
}

pub(super) fn compose(
    k: &dyn SpatialKernel,
    mass: &Landmass,
    seed: u64,
    controls: StructureControls,
    sampling: crate::scale::Scale,
    provinces: &mut Vec<Arc<Province>>,
) -> Result<(), String> {
    let draw = Chance::for_seed(seed, "crustal setting").about(&mass.id.to_bytes());
    let scale = k.area(&mass.geometry)?.sqrt();
    let bearing = controls.orientation + draw.signed([1., 0.]) * PI * 0.5;
    let crust = Crust {
        kernel: k,
        mass,
        bearing,
        scale,
        draw,
        controls,
        sampling,
    };
    let bounds = k.bounds(&mass.geometry)?;
    let detail_m = if sampling.adaptive_multiplier(None) > 1 {
        sampling.measures(bounds, None).finest_spacing()
    } else {
        0.
    };
    let width = scale * draw.between([0., 0.], [0.028, 0.09]);
    if matches!(
        mass.origin,
        crate::continents::LandOrigin::OceanicIsland { .. }
            | crate::continents::LandOrigin::ShelfChain { .. }
    ) {
        let material = if matches!(
            mass.origin,
            crate::continents::LandOrigin::OceanicIsland { .. }
        ) {
            materials::Crust::Volcanic
        } else {
            materials::Crust::Shield
        };
        provinces.push(crust.province(
            0,
            mass.geometry.clone(),
            material,
            Graph::default(),
            bearing,
        )?);
        return Ok(());
    }
    // The margin is as broad as its basins and accreted wedges make it: wide along
    // one reach of coast, thin or missing where older interior rock reaches the sea.
    let zone = ragged::band(
        k,
        &ragged::rings(&mass.geometry)?,
        ragged::Reach {
            base: width,
            spread: 0.8,
            detail_m,
            chance: draw.nth(7),
        },
    )?;
    let (margin, interior) = match zone {
        Some(zone) => (
            k.overlay(&mass.geometry, &zone, Overlay::Intersection)?
                .and_then(polygon),
            k.overlay(&mass.geometry, &zone, Overlay::Difference)?
                .and_then(polygon),
        ),
        None => (None, Some(mass.geometry.clone())),
    };
    crust.margin(margin, interior.as_ref(), width, detail_m, provinces)?;
    crust.interior(interior, detail_m, provinces)
}
impl Crust<'_> {
    fn margin(
        &self,
        mut margin: Option<Geometry>,
        interior: Option<&Geometry>,
        width: f64,
        detail_m: f64,
        provinces: &mut Vec<Arc<Province>>,
    ) -> Result<(), String> {
        let Crust {
            kernel: k,
            mass,
            draw,
            controls,
            bearing,
            ..
        } = *self;
        // An arc stands off its coast at a steady distance above the subducting slab,
        // so its guide is the shore set in by half the margin's typical width.
        let guide = k.buffer(&mass.geometry, -0.5 * width)?.and_then(polygon);
        if let (Some(inside), Some(_)) = (guide.as_ref(), interior) {
            for i in 0..2 {
                let arc = draw.nth(i + 10);
                let active = arc.unit([2., 0.]) < controls.activity * (1.15 - 0.58 * f64::from(i));
                let graph = arc_trace(
                    k,
                    inside,
                    draw.unit([8., 0.]) + f64::from(i) * 0.5,
                    arc,
                    Id::v5(mass.id, &[i as u8, 1]),
                )?;
                let reach = ragged::Reach {
                    base: width * arc.between([5., 0.], [0.65, 1.55]),
                    spread: 0.55,
                    detail_m,
                    chance: arc.nth(9),
                };
                if let Some(belt) = ragged::band(k, &ragged::paths(&graph.geometry()), reach)? {
                    if let Some(shape) = carve(k, &mut margin, &belt)? {
                        provinces.push(self.province(
                            i as u64,
                            shape,
                            if active {
                                materials::Crust::Volcanic
                            } else {
                                materials::Crust::Sedimentary
                            },
                            if active { graph } else { Graph::default() },
                            bearing,
                        )?);
                    }
                }
            }
        }
        if let Some(shape) = margin {
            provinces.push(self.province(
                2,
                shape,
                materials::Crust::Sedimentary,
                Graph::default(),
                bearing,
            )?);
        }

        Ok(())
    }
    fn interior(
        &self,
        mut interior: Option<Geometry>,
        detail_m: f64,
        provinces: &mut Vec<Arc<Province>>,
    ) -> Result<(), String> {
        let Crust {
            kernel: k,
            mass,
            draw,
            controls,
            bearing,
            scale,
            ..
        } = *self;
        let belts = (2.1 / controls.spacing).ceil() as usize;
        for i in 0..belts {
            let Some(rock) = interior.as_ref() else { break };
            let local = draw.nth(i as i32 + 20);
            let bounds = k.bounds(rock)?;
            let center = interior_site(k, rock, bounds, local)?;
            let strain = draw.noise(scale * 0.65, 2).signed(center) + local.signed([0., 3.]) * 0.65;
            let (kind, material) = if strain > 0.03 {
                (Corridor::Suture, materials::Crust::Metamorphic)
            } else if strain < -0.18 {
                (Corridor::Rift, materials::Crust::Sedimentary)
            } else {
                (Corridor::Fault, materials::Crust::Shield)
            };
            let axis = bearing + 1.8 * strain;
            let root = Node {
                id: Id::v5(mass.id, &(i as u64 + 10).to_be_bytes()),
                position: center,
            };
            let reach = scale * controls.spacing.sqrt() * local.between([3., 2.], [0.038, 0.072]);
            let mask = k.prepare_area(rock)?;
            let graph = crustal_trace(&*mask, root, axis, reach, local, kind)?;
            if graph.edges.is_empty() {
                continue;
            }
            let width_factor = match kind {
                Corridor::Suture => local.between([4., 2.], [0.85, 3.60]),
                Corridor::Rift => local.between([4., 2.], [0.65, 2.10]),
                _ => local.between([4., 2.], [0.50, 1.65]),
            };
            let band = ragged::Reach {
                base: reach * width_factor,
                spread: 0.65,
                detail_m,
                chance: local.nth(9),
            };
            if let Some(belt) = ragged::band(k, &ragged::paths(&graph.geometry()), band)? {
                if let Some(shape) = carve(k, &mut interior, &belt)? {
                    let rock = if local.indexed(19) < controls.diversity {
                        material
                    } else {
                        materials::Crust::Shield
                    };
                    let active_prob = if kind == Corridor::Suture {
                        (controls.activity * 1.60).min(0.88)
                    } else {
                        (controls.activity * 1.15).min(0.75)
                    };
                    let active = local.indexed(21) < active_prob;
                    provinces.push(self.province(
                        i as u64 + 10,
                        shape,
                        rock,
                        if active { graph } else { Graph::default() },
                        axis,
                    )?);
                }
            }
        }
        self.blocks(interior, provinces)
    }
    fn blocks(
        &self,
        mut interior: Option<Geometry>,
        provinces: &mut Vec<Arc<Province>>,
    ) -> Result<(), String> {
        let Crust {
            kernel: k,
            draw,
            bearing,
            controls,
            scale,
            sampling,
            ..
        } = *self;
        let Some(rock) = interior.take() else {
            return Ok(());
        };
        // The rest of the interior is an assembly of terranes. The largest are old
        // shield; the others take the rock their history left, as diversity allows.
        // Their contacts stay in place as material diversity or activity changes.
        let count = 3 + (4. / controls.spacing).round() as usize;
        let bounds = k.bounds(&rock)?;
        let octaves = sampling.adaptive_multiplier(None).ilog2().min(5) as usize;
        let floor_m = sampling
            .measures(bounds, None)
            .finest_spacing()
            .max(if sampling.level == 0 { 1_200. } else { 80. });
        let terranes = terranes::partition(
            k,
            &rock,
            terranes::TerraneSpec {
                bearing,
                scale,
                count,
                octaves,
                floor_m,
            },
            draw.nth(100),
        )?;
        if terranes.is_empty() {
            provinces.push(self.province(
                u64::MAX,
                rock,
                materials::Crust::Shield,
                Graph::default(),
                bearing,
            )?);
            return Ok(());
        }
        for (i, t) in terranes.into_iter().enumerate() {
            let roll = draw.nth(i as i32 + 100);
            let material = if t.share > 0.2 || roll.indexed(3) > controls.diversity {
                materials::Crust::Shield
            } else if roll.indexed(4) < 0.55 {
                materials::Crust::Sedimentary
            } else {
                materials::Crust::Metamorphic
            };
            provinces.push(self.province(
                i as u64 + 1000,
                t.geometry,
                material,
                Graph::default(),
                t.strike,
            )?);
        }
        Ok(())
    }
}

fn interior_site(
    k: &dyn SpatialKernel,
    rock: &Geometry,
    bounds: Bounds,
    local: Chance,
) -> Result<Point, String> {
    let candidates: Vec<_> = (0..10)
        .map(|j| {
            Position::XY(at(
                bounds,
                local.unit([j as f64, 0.]),
                local.unit([j as f64, 1.]),
            ))
        })
        .collect();
    let eligible = k.covers_points(rock, &candidates)?;
    Ok(
        match candidates.iter().zip(eligible).find(|(_, inside)| *inside) {
            Some((&p, _)) => xy(p),
            None => xy(k.interior_position(rock)?),
        },
    )
}
