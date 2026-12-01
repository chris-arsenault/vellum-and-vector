use super::*;
use atlas_map::regions::polygon;
use std::collections::BinaryHeap;

// Delaunay neighbours give each Voronoi site its growth front.
struct Mesh {
    world: WorldFrame,
    cells: Vec<Option<Geometry>>,
    links: Vec<atlas_hpc::CellList>,
    sites: Vec<Point>,
    owners: Vec<usize>,
    // Distance in metres to the nearest reserved ocean margin.
    ocean_room: atlas_hpc::FloatList,
    cell_area: f64,
}
const FREE: usize = usize::MAX;
const OCEAN: usize = FREE - 1;
fn mesh_dimensions(width: f64, height: f64, scale: Scale) -> Result<(usize, usize), String> {
    let spacing = scale
        .measures(Bounds(0., 0., width, height), None)
        .spacing
        .min(width.min(height) / 20.);
    // Keep the existing minimum partition on worlds narrower than three cells.
    let cols = (width / spacing).ceil().max(3.) as usize;
    let rows = (height / spacing).ceil().max(3.) as usize;
    if cols
        .checked_mul(rows)
        .and_then(|n| u32::try_from(n).ok())
        .is_none()
    {
        return Err("World growth mesh exceeds the cell index range".into());
    }
    Ok((cols, rows))
}

#[test]
fn world_growth_uses_the_selected_cell_spacing() {
    use crate::scale::Quality;
    for (width, height) in [(1e6, 750_000.), (6e6, 3e6), (12e6, 6e6)] {
        for quality in [Quality::Draft, Quality::Standard, Quality::Fine] {
            let scale = Scale { quality, level: 0 };
            let expected = scale.measures(Bounds(0., 0., width, height), None).spacing;
            let (cols, rows) = mesh_dimensions(width, height, scale).unwrap();
            assert_eq!(
                (cols, rows),
                (
                    (width / expected).ceil() as usize,
                    (height / expected).ceil() as usize
                )
            );
        }
    }
}

fn mesh_links(
    k: &dyn SpatialKernel,
    positions: &[Position],
    source: &[usize],
    count: usize,
    dx: f64,
    dy: f64,
) -> Result<Vec<atlas_hpc::CellList>, String> {
    let mut links = vec![vec![]; count];
    for [a, b] in k.delaunay_edges(positions)? {
        if a >= count && b >= count {
            continue;
        }
        let (pa, pb) = (xy(positions[a]), xy(positions[b]));
        // Hull chords at a closed polar face do not make distant longitudes neighbours.
        if (pa[0] - pb[0]).abs() > 3. * dx || (pa[1] - pb[1]).abs() > 3. * dy {
            continue;
        }
        let (a, b) = (source[a], source[b]);
        if a != b && !links[a].contains(&(b as u32)) {
            links[a].push(b as u32);
            links[b].push(a as u32);
        }
    }
    Ok(links)
}
impl Mesh {
    fn new(
        k: &dyn SpatialKernel,
        world: WorldFrame,
        draw: Chance,
        (cols, rows): (usize, usize),
    ) -> Result<Self, String> {
        let frame = world.bounds;
        let width = frame.2 - frame.0;
        let height = frame.3 - frame.1;
        let sites: Vec<_> = (0..cols * rows)
            .map(|i| {
                let x = (i % cols) as f64;
                let y = (i / cols) as f64;
                at(
                    frame,
                    (x + draw.between([x, y], [0.06, 0.94])) / cols as f64,
                    (y + draw.between([x, y + 631.], [0.06, 0.94])) / rows as f64,
                )
            })
            .collect();
        let mut positions: Vec<_> = sites.iter().copied().map(Position::XY).collect();
        let mut source: Vec<_> = (0..sites.len()).collect();
        let mut envelope = frame;
        if world.width().is_some() {
            let padding = 2. * width / cols as f64;
            envelope = Bounds(frame.0 - padding, frame.1, frame.2 + padding, frame.3);
            for (i, &[x, y]) in sites.iter().enumerate() {
                if x < frame.0 + padding {
                    positions.push(Position::xy(x + width, y));
                    source.push(i);
                }
                if x > frame.2 - padding {
                    positions.push(Position::xy(x - width, y));
                    source.push(i);
                }
            }
        }
        if let Some(g) = world.geography {
            let pad = height / rows as f64;
            if g.south == -90. {
                envelope.1 -= pad;
            }
            if g.north == 90. {
                envelope.3 += pad;
            }
        }
        let mut cells = k.voronoi_cells(&positions, envelope)?;
        cells.truncate(sites.len());
        let links = mesh_links(
            k,
            &positions,
            &source,
            sites.len(),
            width / cols as f64,
            height / rows as f64,
        )?;
        let owners = cells
            .iter()
            .map(|cell| if cell.is_some() { FREE } else { OCEAN })
            .collect();
        Ok(Self {
            world,
            ocean_room: sites.iter().map(|&p| world.ocean_margin(p)).collect(),
            cells,
            links,
            sites,
            owners,
            cell_area: width * height / (cols * rows) as f64,
        })
    }
    fn neighbours(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.links[i].iter().map(|&n| n as usize)
    }
    fn connected_ground(&self) -> (Vec<usize>, Vec<f64>) {
        let mut sets = atlas_hpc::UnionFind::new(self.sites.len());
        for (i, &owner) in self.owners.iter().enumerate() {
            if owner == FREE {
                sets.make(i);
                for n in self.neighbours(i) {
                    if n < i && sets.active(n) {
                        sets.union(i, n);
                    }
                }
            }
        }
        let mut capacity = vec![0.; self.sites.len()];
        let groups = (0..self.sites.len())
            .map(|i| {
                if !sets.active(i) {
                    return OCEAN;
                }
                let root = sets.find(i);
                capacity[root] += 1.;
                root
            })
            .collect();
        (groups, capacity)
    }
    fn exclude_pins(
        &mut self,
        k: &dyn SpatialKernel,
        pins: &[Arc<Landmass>],
    ) -> Result<(), String> {
        if pins.is_empty() {
            return Ok(());
        }
        let positions: Vec<_> = self.sites.iter().copied().map(Position::XY).collect();
        for pin in pins {
            for (owner, covered) in self
                .owners
                .iter_mut()
                .zip(k.covers_points(&pin.geometry, &positions)?)
            {
                if covered {
                    *owner = OCEAN;
                }
            }
        }
        Ok(())
    }
    fn reserve(
        &mut self,
        k: &dyn SpatialKernel,
        frame: Bounds,
        draw: Chance,
        fraction: f64,
        pins: &[Arc<Landmass>],
    ) -> Result<Option<Geometry>, String> {
        self.exclude_pins(k, pins)?;
        // Open lanes span the frame, meandering between the two facing ocean ends.
        let boundary = draw.noise(span(frame) * 0.31, 3);
        for (i, &p) in self.sites.iter().enumerate() {
            let inset = span(frame)
                * (0.06 + 0.065 * self.world.sample(p, |q| boundary.signed(q)))
                * (1. - fraction);
            self.ocean_room[i] -= inset;
            if self.ocean_room[i] < 0. {
                self.owners[i] = OCEAN;
            }
        }
        let lanes = 1 + draw.one_of([1., 0.], 3);
        let mut channels = vec![];
        for lane in 0..lanes {
            let roll = draw.nth(lane as i32);
            let horizontal = roll.indexed(0) < 0.5;
            let mid = (lane as f64 + roll.between([2., 0.], [0.2, 0.8])) / lanes as f64;
            let route = ocean_route(
                frame,
                roll,
                horizontal,
                mid,
                horizontal && self.world.width().is_some(),
            );
            let width = span(frame) * (1. - fraction) * roll.between([3., 0.], [0.045, 0.105])
                / lanes as f64;
            if width <= 0. {
                continue;
            }
            let routes = self.world.copies(&route);
            let axis = LineIndex::new(routes.iter().flat_map(|r| {
                let Geometry::LineString { coordinates } = r else {
                    unreachable!()
                };
                coordinates
                    .windows(2)
                    .map(|w| (Id::NIL, xy(w[0]), xy(w[1])))
            }));
            let banks = roll.noise(span(frame) * 0.22, 4);
            for (i, &p) in self.sites.iter().enumerate() {
                let (_, distance) = axis.nearest(p).expect("ocean route has segments");
                let room =
                    distance - width * (1. + 0.6 * self.world.sample(p, |q| banks.signed(q)));
                self.ocean_room[i] = self.ocean_room[i].min(room);
                if room < 0. {
                    self.owners[i] = OCEAN;
                }
            }
            if let Some(channel) = k.buffer(&route, width * 0.35)? {
                channels.extend(self.world.copies(&channel));
            }
        }
        if channels.is_empty() {
            Ok(None)
        } else {
            k.union_all(&channels)
        }
    }
}

struct Front {
    id: Id,
    key: u64,
    core: Point,
    target: f64,
    cells: atlas_hpc::CellList,
    candidates: BinaryHeap<(i64, usize)>,
    heading: f64,
    stretch: f64,
    radius: f64,
    ocean_weight: f64,
    grain: crate::chance::Noise,
    margin: crate::chance::Noise,
}
impl Front {
    fn annex(&mut self, mesh: &mut Mesh, i: usize, owner: usize) {
        mesh.owners[i] = owner;
        self.cells.push(i as u32);
        let (s, c) = self.heading.sin_cos();
        for n in mesh.neighbours(i).filter(|&n| mesh.owners[n] == FREE) {
            let [x, y] = [
                mesh.world.dx(mesh.sites[n][0] - self.core[0]),
                mesh.sites[n][1] - self.core[1],
            ];
            let contact = mesh
                .neighbours(n)
                .filter(|&j| mesh.owners[j] == owner)
                .count();
            let along = (c * x + s * y) / self.stretch;
            let across = (-s * x + c * y) * self.stretch;
            // One additional contact can advance a front by about one cell width.
            let join = contact as f64 * mesh.cell_area.sqrt() / self.radius;
            let room = (mesh.ocean_room[n] / self.radius).clamp(0., 1.);
            let score = join
                + self.grain.signed([along, across])
                + 0.65 * mesh.world.sample(mesh.sites[n], |p| self.margin.signed(p))
                - along.hypot(across) / self.radius
                - self.ocean_weight * (1. - room).powi(2);
            self.candidates.push(((score * 1e6) as i64, n));
        }
    }
}

pub(super) fn assemble(
    k: &dyn SpatialKernel,
    world: WorldFrame,
    scale: Scale,
    seed: u64,
    c: &CoastControls,
    pins: &[Arc<Landmass>],
) -> Result<(Continents, Option<Geometry>), String> {
    let draw = Chance::for_seed(seed, "continental allocation");
    let frame = world.bounds;
    let dimensions = mesh_dimensions(frame.2 - frame.0, frame.3 - frame.1, scale)?;
    let mut mesh = Mesh::new(k, world, draw, dimensions)?;
    let pin_images = world
        .width()
        .map(|w| {
            Continents {
                land: pins.to_vec(),
            }
            .in_chart(k, frame, w, true)
        })
        .transpose()?;
    let chart_pins = pin_images.as_ref().map_or(pins, |p| p.land.as_slice());
    let ocean = mesh.reserve(k, frame, draw, c.land_fraction, chart_pins)?;
    let frame_area = scale.measures(frame, None).area(1.);
    let budget = available_cells(
        k,
        frame,
        chart_pins,
        c.land_fraction * frame_area,
        mesh.cell_area,
    )?;
    let fronts = grow(&mut mesh, seed, c, pins, budget);
    let mut land = pins.to_vec();
    let mut occupied = if pins.is_empty() {
        None
    } else {
        k.union_all(
            &pins
                .iter()
                .flat_map(|p| world.copies(&p.geometry))
                .collect::<Vec<_>>(),
        )?
    };
    if let Some(channel) = &ocean {
        occupied = match occupied {
            Some(prior) => k.union_all(&[prior, channel.clone()])?,
            None => Some(channel.clone()),
        };
    }
    for f in fronts {
        let cells: Vec<_> = f
            .cells
            .iter()
            .filter_map(|&i| {
                let i = i as usize;
                let x = mesh.sites[i][0] - f.core[0];
                mesh.cells[i]
                    .as_ref()
                    .map(|g| atlas_map::regions::translate(g, world.dx(x) - x))
            })
            .collect();
        let Some(outline) = k.union_all(&cells)? else {
            continue;
        };
        let inset = mesh.cell_area.sqrt() * 0.09;
        // Round the cell fronts and reserve narrow passages between neighbouring groups.
        let Some(inner) = k.buffer(&outline, -2. * inset)?.and_then(polygon) else {
            continue;
        };
        let Some(outline) = k.buffer(&inner, 1.65 * inset)?.and_then(polygon) else {
            continue;
        };
        let cut = super::breakup::embayment(k, &outline, f.key, c.fragmentation)?;
        let (shape, origin) = super::breakup::rift(k, cut, f.key, c.fragmentation)?;
        let clip = if let Some(w) = world.width() {
            Bounds(frame.0 - w, frame.1, frame.2 + w, frame.3)
        } else {
            frame
        };
        let Some(mut shape) = k.clip_by_rect(&shape, clip)?.and_then(polygon) else {
            continue;
        };
        if let Some(other) = &occupied {
            let Some(g) = k
                .overlay(&shape, other, Overlay::Difference)?
                .and_then(polygon)
            else {
                continue;
            };
            shape = g;
        }
        let mut obstacles = world.copies(&shape);
        obstacles.extend(occupied.take());
        occupied = k.union_all(&obstacles)?;
        land.push(Arc::new(Landmass {
            id: f.id,
            origin,
            geometry: shape,
            pinned: false,
        }));
    }
    Ok((Continents { land }, ocean))
}

fn grow(
    mesh: &mut Mesh,
    seed: u64,
    c: &CoastControls,
    pins: &[Arc<Landmass>],
    budget: f64,
) -> Vec<Front> {
    let draw = Chance::for_seed(seed, "continental allocation");
    let concentration = draw.between([2., 1.], [2.4, 5.8]) * c.size_variation;
    let shares: Vec<_> = (0..c.count)
        .map(|i| (draw.indexed(u64::from(i) + 19) * concentration).exp())
        .collect();
    let identity = |i: usize| {
        Id::v5(
            Id::from_name("V2 landmass"),
            &[seed.to_be_bytes(), (i as u64).to_be_bytes()].concat(),
        )
    };
    let mut free: Vec<_> = shares
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !pins.iter().any(|p| p.id == identity(*i)))
        .collect();
    let total: f64 = free.iter().map(|(_, w)| w).sum();
    // Place the largest areas first. A narrow strip on the other side of a
    // passage cannot supply a whole continent even if its best site is free.
    free.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (groups, capacity) = mesh.connected_ground();
    let mut assigned = vec![0.; capacity.len()];
    let mut fronts: Vec<Front> = Vec::new();
    for (group, weight) in free {
        let id = identity(group);
        if budget < 0.5 {
            continue;
        }
        let roll = draw.about(&id.to_bytes());
        let target = budget * weight / total;
        let radius = (target.max(1.) * mesh.cell_area).sqrt();
        let grain = roll.noise(radius * 0.64, 5);
        // Regional embayments and promontories keep their physical reach as
        // the continent's overall area and the number of growth sites change.
        let margin = roll
            .nth(1)
            .noise(roll.between([5., 8.], [140_000., 320_000.]), 3);
        let ocean_weight = 3. * (1. - c.land_fraction);
        let core = (0..mesh.sites.len())
            .filter(|&i| mesh.owners[i] == FREE)
            .max_by_key(|&i| {
                let p = mesh.sites[i];
                let clearance = fronts
                    .iter()
                    .map(|f| {
                        mesh.world.dx(p[0] - f.core[0]).hypot(p[1] - f.core[1])
                            / (radius + f.radius)
                    })
                    .fold(1.5, f64::min);
                let room = (mesh.ocean_room[i] / radius).clamp(0., 1.);
                let group = groups[i];
                let committed = (assigned[group] + target) / capacity[group];
                ((clearance
                    + ocean_weight * room
                    + mesh
                        .world
                        .sample(p, |q| grain.signed(q) + 0.65 * margin.signed(q))
                    - 4. * committed * committed)
                    * 1e6) as i64
            });
        let Some(core) = core else { break };
        assigned[groups[core]] += target;
        let mut front = Front {
            id,
            key: seed.wrapping_add(7981 * (group as u64 + 1)),
            core: mesh.sites[core],
            target,
            cells: vec![],
            candidates: BinaryHeap::new(),
            heading: roll.angle([1., 2.]),
            stretch: roll.between([2., 2.], [0.8, 2.4]),
            radius,
            ocean_weight,
            grain,
            margin,
        };
        front.annex(mesh, core, fronts.len());
        fronts.push(front);
    }
    while let Some((owner, f)) = fronts
        .iter_mut()
        .enumerate()
        .filter(|(_, f)| !f.candidates.is_empty() && (f.cells.len() as f64) < f.target)
        .min_by(|(_, a), (_, b)| {
            (a.cells.len() as f64 / a.target).total_cmp(&(b.cells.len() as f64 / b.target))
        })
    {
        let (_, next) = f.candidates.pop().unwrap();
        if mesh.owners[next] == FREE {
            f.annex(mesh, next, owner);
        }
    }
    fronts
}

pub(super) fn finish(
    k: &dyn SpatialKernel,
    (coord, scale): (WorldFrame, Scale),
    world: &mut Continents,
    seed: u64,
    roughness: f64,
    passages: Option<&Geometry>,
) -> Result<(), String> {
    let frame = coord.bounds;
    for i in 0..world.land.len() {
        let m = &world.land[i];
        if m.pinned {
            continue;
        }
        let wavelength = (span(frame) * 0.07).min(215_000.);
        let warp = |p: Point| {
            // All reaches share this smooth displacement, including both sides
            // of an opening. Fix the frame and limit shorter wavelength shifts.
            let cap = coord.margin(p).clamp(0., wavelength * 0.16) * roughness;
            let bend = |key| {
                coord.sample(p, |p| {
                    sampled_band(key, p, wavelength, 1.)
                        + 0.28 * sampled_band(key ^ 39, p, wavelength * 0.31, 1.)
                        + 0.07 * sampled_band(key ^ 71, p, wavelength * 0.10, 1.)
                })
            };
            let x = p[0] + cap * bend(seed ^ 177);
            [
                if coord.width().is_some() {
                    x
                } else {
                    x.clamp(frame.0, frame.2)
                },
                (p[1] + cap * bend(seed ^ 973)).clamp(frame.1, frame.3),
            ]
        };
        let mut rings = polygons(&m.geometry)?.to_vec();
        for ring in rings.iter_mut().flatten() {
            let line = Geometry::LineString {
                coordinates: std::mem::take(ring),
            };
            // Sample the shortest displacement band along the whole shore, including
            // vertices already present in densely tessellated parts of the same ring.
            let Geometry::LineString { coordinates } =
                k.resample_trace(&line, 0., Some(scale.trace_step(wavelength, 20.)))?
            else {
                return Err("Resampling a shore requires a line".into());
            };
            *ring = coordinates
                .into_iter()
                .map(|p| Position::XY(warp(xy(p))))
                .collect();
        }
        let Ok(candidate) = k.canonical(&Geometry::MultiPolygon { coordinates: rings }) else {
            continue;
        };
        if !polygons(&candidate)?
            .iter()
            .map(Vec::len)
            .eq(polygons(&m.geometry)?.iter().map(Vec::len))
        {
            continue;
        }
        let clear = has_clearance(k, m.id, &candidate, world, passages, coord)?;
        if clear {
            world.land[i] = Arc::new(Landmass {
                origin: warped_origin(&m.origin, warp),
                geometry: candidate,
                ..(**m).clone()
            });
        }
    }
    Ok(())
}

fn ocean_route(
    frame: Bounds,
    draw: Chance,
    horizontal: bool,
    middle: f64,
    closed: bool,
) -> Geometry {
    const STATIONS: usize = 13;
    const ROWS: usize = 15;
    let mut back = [[0usize; ROWS]; STATIONS];
    let mut cost = [f64::INFINITY; ROWS];
    let start = (middle * (ROWS - 1) as f64).round() as usize;
    cost[start] = 0.;
    let noise = draw.noise(span(frame) * 0.43, 2);
    let station = |i: usize, j: usize| {
        let u = i as f64 / (STATIONS - 1) as f64;
        let v = (j as f64
            + draw.signed([
                if closed && i == STATIONS - 1 {
                    0.
                } else {
                    i as f64
                },
                j as f64,
            ]) * 0.26)
            / (ROWS - 1) as f64;
        if horizontal {
            at(frame, u, v)
        } else {
            at(frame, v, u)
        }
    };
    for (i, links) in back.iter_mut().enumerate().skip(1) {
        let mut next = [0.; ROWS];
        for j in 0..ROWS {
            let p = station(i, j);
            let (parent, value) = (j.saturating_sub(2)..=(j + 2).min(ROWS - 1))
                .map(|from| (from, cost[from] + 0.14 * j.abs_diff(from) as f64))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            links[j] = parent;
            next[j] = value
                + 0.8 * noise.signed(p)
                + 0.75 * (j as f64 / (ROWS - 1) as f64 - middle).abs();
        }
        cost = next;
    }
    let end = (middle + draw.signed([4., 2.]) * 0.30).clamp(0.08, 0.92);
    let mut j = if closed {
        start
    } else {
        (end * (ROWS - 1) as f64).round() as usize
    };
    let mut path = vec![];
    for i in (0..STATIONS).rev() {
        path.push(Position::XY(station(i, j)));
        j = back[i][j];
    }
    path.reverse();
    Geometry::LineString { coordinates: path }
}

fn available_cells(
    k: &dyn SpatialKernel,
    frame: Bounds,
    pins: &[Arc<Landmass>],
    target: f64,
    cell_area: f64,
) -> Result<f64, String> {
    let mut fixed_area = 0.;
    for p in pins {
        if let Some(g) = k.clip_by_rect(&p.geometry, frame)? {
            fixed_area += k.area(&g)?;
        }
    }
    Ok(((target - fixed_area).max(0.) / cell_area) * 0.99)
}

fn warped_origin(origin: &LandOrigin, warp: impl Fn(Point) -> Point) -> LandOrigin {
    match origin {
        LandOrigin::Rifted { axis, half_opening } => {
            let mut paths = crate::spatial::trace_paths(axis);
            for p in paths.iter_mut().flatten() {
                *p = Position::XY(warp(xy(*p)));
            }
            LandOrigin::Rifted {
                axis: Geometry::MultiLineString { coordinates: paths },
                half_opening: *half_opening,
            }
        }
        LandOrigin::OceanicIsland { track, radius } => LandOrigin::OceanicIsland {
            track: track.iter().copied().map(warp).collect(),
            radius: *radius,
        },
        other => other.clone(),
    }
}

fn has_clearance(
    k: &dyn SpatialKernel,
    id: Id,
    candidate: &Geometry,
    world: &Continents,
    passages: Option<&Geometry>,
    coord: WorldFrame,
) -> Result<bool, String> {
    let bounds = k.bounds(candidate)?;
    if let Some(channel) = passages {
        if k.overlay(candidate, channel, Overlay::Intersection)?
            .and_then(polygon)
            .is_some()
        {
            return Ok(false);
        }
    }
    let mut clear = true;
    let images = coord
        .width()
        .map(|w| world.in_chart(k, bounds, w, true))
        .transpose()?;
    for other in &images.as_ref().unwrap_or(world).land {
        if id != other.id
            && crate::spatial::intersects(bounds, k.bounds(&other.geometry)?)
            && k.relation(
                candidate,
                &other.geometry,
                atlas_map::spatial::Predicate::Intersects,
            )?
        {
            clear = false;
            break;
        }
    }
    Ok(clear)
}

#[cfg(test)]
mod resolution {
    use super::*;
    use atlas_gis::geometry::NativeGeos;

    #[test]
    fn growth_allocates_the_requested_land_fraction_at_both_site_densities() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 1e6, 500_000.);
        let controls = CoastControls {
            count: 2,
            ..Default::default()
        };
        let land = |dimensions| {
            let seed = 42;
            let draw = Chance::for_seed(seed, "continental allocation");
            let mut mesh = Mesh::new(
                &k,
                WorldFrame {
                    bounds: frame,
                    geography: None,
                },
                draw,
                dimensions,
            )
            .unwrap();
            mesh.reserve(&k, frame, draw, controls.land_fraction, &[])
                .unwrap();
            let budget = available_cells(
                &k,
                frame,
                &[],
                frame.2 * frame.3 * controls.land_fraction,
                mesh.cell_area,
            )
            .unwrap();
            grow(&mut mesh, seed, &controls, &[], budget)
                .into_iter()
                .map(|f| {
                    let cells: Vec<_> = f
                        .cells
                        .iter()
                        .map(|&i| mesh.cells[i as usize].take().unwrap())
                        .collect();
                    k.union_all(&cells).unwrap().unwrap()
                })
                .collect::<Vec<_>>()
        };
        for dimensions in [(40, 20), (80, 40)] {
            let continents = land(dimensions);
            assert_eq!(continents.len(), 2);
            let area: f64 = continents.iter().map(|g| k.area(g).unwrap()).sum();
            let fraction = area / (frame.2 * frame.3);
            assert!(
                (fraction - controls.land_fraction).abs() < 0.05,
                "land fraction {fraction}"
            );
        }
    }

    #[test]
    fn world_shore_displacement_survives_denser_input_vertices() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 2e6, 1e6);
        let original =
            atlas_map::regions::rectangle(Bounds(400_000., 200_000., 1_400_000., 800_000.));
        let finish_at = |spacing| {
            let line = Geometry::LineString {
                coordinates: polygons(&original).unwrap()[0][0].clone(),
            };
            let Geometry::LineString { coordinates } =
                k.resample_trace(&line, 0., spacing).unwrap()
            else {
                unreachable!()
            };
            let mass = Landmass {
                id: Id::NIL,
                geometry: Geometry::Polygon {
                    coordinates: vec![coordinates],
                },
                pinned: false,
                origin: LandOrigin::Continental,
            };
            let mut world = Continents {
                land: vec![Arc::new(mass)],
            };
            finish(
                &k,
                (
                    WorldFrame {
                        bounds: frame,
                        geography: None,
                    },
                    Scale::default(),
                ),
                &mut world,
                713,
                0.8,
                None,
            )
            .unwrap();
            world.land[0].geometry.clone()
        };
        let coarse = finish_at(None);
        let dense = finish_at(Some(5_000.));
        let changed_area = |a, b| {
            k.overlay(a, b, Overlay::Difference)
                .unwrap()
                .map_or(0., |g| k.area(&g).unwrap())
        };
        let moved = changed_area(&original, &coarse);
        assert!(moved > 0.001 * k.area(&original).unwrap());
        assert!(changed_area(&coarse, &dense) + changed_area(&dense, &coarse) < 0.1 * moved);
    }
}
