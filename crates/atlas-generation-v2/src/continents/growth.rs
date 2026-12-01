use super::*;
use atlas_map::regions::polygon;
use std::collections::BinaryHeap;

// Delaunay neighbours give each Voronoi site its growth front.
struct Mesh {
    cells: Vec<Option<Geometry>>,
    links: Vec<atlas_hpc::CellList>,
    sites: Vec<Point>,
    owners: Vec<usize>,
    cell_area: f64,
}
const FREE: usize = usize::MAX;
const OCEAN: usize = FREE - 1;
impl Mesh {
    fn new(k: &dyn SpatialKernel, frame: Bounds, draw: Chance, count: u16) -> Result<Self, String> {
        let width = frame.2 - frame.0;
        let height = frame.3 - frame.1;
        let spacing = (width * height / (330. * f64::from(count)))
            .sqrt()
            .min(115_000.)
            .max(width.max(height) / 120.);
        let cols = (width / spacing).ceil().max(3.) as usize;
        let rows = (height / spacing).ceil().max(3.) as usize;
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
        let positions: Vec<_> = sites.iter().copied().map(Position::XY).collect();
        let cells = k.voronoi_cells(&positions, frame)?;
        let mut links = vec![vec![]; sites.len()];
        for [a, b] in k.delaunay_edges(&positions)? {
            links[a].push(b as u32);
            links[b].push(a as u32);
        }
        let owners = cells
            .iter()
            .map(|cell| if cell.is_some() { FREE } else { OCEAN })
            .collect();
        Ok(Self {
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
    fn exclude_pins(
        &mut self,
        k: &dyn SpatialKernel,
        pins: &[Arc<Landmass>],
    ) -> Result<Vec<Position>, String> {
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
        Ok(positions)
    }
    fn reserve(
        &mut self,
        k: &dyn SpatialKernel,
        frame: Bounds,
        draw: Chance,
        fraction: f64,
        pins: &[Arc<Landmass>],
    ) -> Result<Option<Geometry>, String> {
        let positions = self.exclude_pins(k, pins)?;
        // Open lanes span the frame, meandering between the two facing ocean ends.
        let boundary = draw.noise(span(frame) * 0.31, 3);
        for (&p, owner) in self.sites.iter().zip(&mut self.owners) {
            let inset = span(frame) * (0.06 + 0.065 * boundary.signed(p)) * (1. - fraction);
            if edge_distance(frame, p) < inset {
                *owner = OCEAN;
            }
        }
        let lanes = 1 + draw.one_of([1., 0.], 3);
        let mut channels = vec![];
        for lane in 0..lanes {
            let roll = draw.nth(lane as i32);
            let horizontal = draw.indexed(0) < 0.5;
            let mid = (lane as f64 + roll.between([2., 0.], [0.2, 0.8])) / lanes as f64;
            let route = ocean_route(frame, roll, horizontal, mid);
            let width = span(frame) * (1. - fraction) * roll.between([3., 0.], [0.045, 0.105])
                / lanes as f64;
            if width <= 0. {
                continue;
            }
            if let Some(space) = k.buffer(&route, width)? {
                for (owner, wet) in self
                    .owners
                    .iter_mut()
                    .zip(k.covers_points(&space, &positions)?)
                {
                    if wet {
                        *owner = OCEAN;
                    }
                }
            }
            if let Some(channel) = k.buffer(&route, width * 0.35)? {
                channels.push(channel);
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
    grain: crate::chance::Noise,
}
impl Front {
    fn annex(&mut self, mesh: &mut Mesh, i: usize, owner: usize) {
        mesh.owners[i] = owner;
        self.cells.push(i as u32);
        let (s, c) = self.heading.sin_cos();
        for n in mesh.neighbours(i).filter(|&n| mesh.owners[n] == FREE) {
            let [x, y] = [
                mesh.sites[n][0] - self.core[0],
                mesh.sites[n][1] - self.core[1],
            ];
            let contact = mesh
                .neighbours(n)
                .filter(|&j| mesh.owners[j] == owner)
                .count();
            let cost = ((c * x + s * y) / self.stretch).hypot((-s * x + c * y) * self.stretch);
            let score = 0.19 * contact as f64 + self.grain.signed(mesh.sites[n])
                - cost / (mesh.cell_area * self.target.max(1.)).sqrt();
            self.candidates.push(((score * 1e6) as i64, n));
        }
    }
}

pub(super) fn assemble(
    k: &dyn SpatialKernel,
    frame: Bounds,
    seed: u64,
    c: &CoastControls,
    pins: &[Arc<Landmass>],
) -> Result<(Continents, Option<Geometry>), String> {
    let draw = Chance::for_seed(seed, "continental allocation");
    let mut mesh = Mesh::new(k, frame, draw, c.count)?;
    let ocean = mesh.reserve(k, frame, draw, c.land_fraction, pins)?;
    let frame_area = (frame.2 - frame.0) * (frame.3 - frame.1);
    let budget = available_cells(k, frame, pins, c.land_fraction * frame_area, mesh.cell_area)?;
    let mut fronts = allocate(&mut mesh, frame, seed, c, pins, budget);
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
            f.annex(&mut mesh, next, owner);
        }
    }
    let mut land = pins.to_vec();
    let mut occupied = if pins.is_empty() {
        None
    } else {
        k.union_all(&pins.iter().map(|p| p.geometry.clone()).collect::<Vec<_>>())?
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
            .filter_map(|&i| mesh.cells[i as usize].clone())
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
        let Some(mut shape) = k.clip_by_rect(&shape, frame)?.and_then(polygon) else {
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
        occupied = match occupied {
            Some(old) => k.union_all(&[old, shape.clone()])?,
            None => Some(shape.clone()),
        };
        land.push(Arc::new(Landmass {
            id: f.id,
            origin,
            geometry: shape,
            pinned: false,
        }));
    }
    Ok((Continents { land }, ocean))
}

fn allocate(
    mesh: &mut Mesh,
    frame: Bounds,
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
    let free: Vec<_> = shares
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !pins.iter().any(|p| p.id == identity(*i)))
        .collect();
    let total: f64 = free.iter().map(|(_, w)| w).sum();
    let mut fronts: Vec<Front> = Vec::new();
    for (group, weight) in free {
        let id = identity(group);
        if budget < 0.5 {
            continue;
        }
        let roll = draw.about(&id.to_bytes());
        let target = budget * weight / total;
        let radius = (target * mesh.cell_area).sqrt();
        let field = roll.noise(radius.max(mesh.cell_area.sqrt()) * 0.64, 3);
        let grain = field;
        let core = (0..mesh.sites.len())
            .filter(|&i| mesh.owners[i] == FREE)
            .max_by_key(|&i| {
                let p = mesh.sites[i];
                let clearance = fronts
                    .iter()
                    .map(|f| {
                        (p[0] - f.core[0]).hypot(p[1] - f.core[1])
                            / (mesh.cell_area * f.target).sqrt()
                    })
                    .fold(3., f64::min);
                ((clearance
                    + 0.8 * (edge_distance(frame, p) / radius).min(1.)
                    + grain.signed(p)
                    + 0.25 * roll.indexed(i as u64))
                    * 1e6) as i64
            });
        let Some(core) = core else { break };
        let mut front = Front {
            id,
            key: seed.wrapping_add(7981 * (group as u64 + 1)),
            core: mesh.sites[core],
            target,
            cells: vec![],
            candidates: BinaryHeap::new(),
            heading: roll.angle([1., 2.]),
            stretch: roll.between([2., 2.], [0.8, 2.4]),
            grain,
        };
        front.annex(mesh, core, fronts.len());
        fronts.push(front);
    }
    fronts
}

pub(super) fn finish(
    k: &dyn SpatialKernel,
    frame: Bounds,
    world: &mut Continents,
    seed: u64,
    roughness: f64,
    passages: Option<&Geometry>,
) -> Result<(), String> {
    for i in 0..world.land.len() {
        let m = &world.land[i];
        if m.pinned {
            continue;
        }
        let warp = |p: Point| {
            // All reaches share this smooth displacement, including both sides
            // of an opening. Fix the frame and limit shorter wavelength shifts.
            let wavelength = (span(frame) * 0.07).min(215_000.);
            let cap = edge_distance(frame, p).clamp(0., wavelength * 0.16) * roughness;
            let bend = |key| {
                sampled_band(key, p, wavelength, 1.)
                    + 0.28 * sampled_band(key ^ 39, p, wavelength * 0.31, 1.)
                    + 0.07 * sampled_band(key ^ 71, p, wavelength * 0.10, 1.)
            };
            [
                (p[0] + cap * bend(seed ^ 177)).clamp(frame.0, frame.2),
                (p[1] + cap * bend(seed ^ 973)).clamp(frame.1, frame.3),
            ]
        };
        let mut rings = polygons(&m.geometry)?.to_vec();
        for ring in rings.iter_mut().flatten() {
            *ring = refine_ring(ring, frame, None, seed ^ (m.id.0 as u64), roughness)?;
            for station in ring {
                let p = xy(*station);
                *station = Position::XY(warp(p));
            }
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
        let clear = has_clearance(k, m.id, &candidate, world, passages)?;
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

fn ocean_route(frame: Bounds, draw: Chance, horizontal: bool, middle: f64) -> Geometry {
    const STATIONS: usize = 13;
    const ROWS: usize = 15;
    let mut back = [[0usize; ROWS]; STATIONS];
    let mut cost = [f64::INFINITY; ROWS];
    let start = (middle * (ROWS - 1) as f64).round() as usize;
    cost[start] = 0.;
    let noise = draw.noise(span(frame) * 0.43, 2);
    let station = |i: usize, j: usize| {
        let u = i as f64 / (STATIONS - 1) as f64;
        let v = (j as f64 + draw.signed([i as f64, j as f64]) * 0.26) / (ROWS - 1) as f64;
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
    let mut j = (end * (ROWS - 1) as f64).round() as usize;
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
    for other in &world.land {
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
