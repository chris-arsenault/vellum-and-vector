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
    strait_gap: f64,
    dimensions: (usize, usize),
}
const FREE: usize = usize::MAX;
const OCEAN: usize = FREE - 1;
// Ground under a pinned coast: land that growth never takes.
const PINNED: usize = FREE - 2;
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
            let scale = Scale {
                quality,
                level: 0,
                adaptive: None,
            };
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
            strait_gap: (span(frame) * 0.0045).clamp(4_000., 36_000.),
            dimensions: (cols, rows),
        })
    }
    fn neighbours(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.links[i].iter().map(|&n| n as usize)
    }
    /// Whether ground another front has taken lies adjacent or within physical strait clearance.
    fn near_other(&self, i: usize, owner: usize) -> bool {
        let other = |j: usize| self.owners[j] < PINNED && self.owners[j] != owner;
        let p = self.sites[i];
        let mut queue = Vec::with_capacity(16);
        let mut seen = Vec::with_capacity(16);
        seen.push(i);
        for n in self.neighbours(i) {
            if other(n) {
                return true;
            }
            if self.within_strait(p, n) {
                seen.push(n);
                queue.push(n);
            }
        }
        self.search_strait_conflict(p, owner, &mut queue, &mut seen)
    }
    fn within_strait(&self, origin: Point, j: usize) -> bool {
        let q = self.sites[j];
        self.world.dx(q[0] - origin[0]).hypot(q[1] - origin[1]) <= self.strait_gap
    }
    fn search_strait_conflict(
        &self,
        origin: Point,
        owner: usize,
        queue: &mut Vec<usize>,
        seen: &mut Vec<usize>,
    ) -> bool {
        while let Some(cur) = queue.pop() {
            for n in self.neighbours(cur) {
                if self.owners[n] < PINNED && self.owners[n] != owner {
                    return true;
                }
                if self.within_strait(origin, n) && !seen.contains(&n) {
                    seen.push(n);
                    queue.push(n);
                }
            }
        }
        false
    }
    /// The room to open water in metres at the site whose jittered lattice cell holds
    /// `p`, where that site is still free.
    fn ground(&self, [x, y]: Point) -> Option<f64> {
        let (cols, rows) = self.dimensions;
        let frame = self.world.bounds;
        let u = (x - frame.0) / (frame.2 - frame.0);
        let u = if self.world.width().is_some() {
            u.rem_euclid(1.)
        } else {
            u
        };
        let v = (y - frame.1) / (frame.3 - frame.1);
        if !(0.0..1.).contains(&u) || !(0.0..1.).contains(&v) {
            return None;
        }
        let i = (v * rows as f64) as usize * cols + (u * cols as f64) as usize;
        (self.owners[i] == FREE).then(|| self.ocean_room[i])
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
                    *owner = PINNED;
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
    ) -> Result<(), String> {
        self.exclude_pins(k, pins)?;
        // The open margin repels growth over its whole width but reserves only its
        // outer part, so a coast near the map edge is shaped by the continent's own
        // field rather than ruled parallel to the frame. Passages between ocean
        // basins are cut after growth, where the land allows (`passages`).
        let boundary = draw.noise(span(frame) * 0.31, 3);
        // Reserved water has a ragged edge in metres, so a coast that reaches it is
        // as broken as any other rather than ruled along a smooth margin. The
        // raggedness only widens the margin.
        let ragged = super::body::detail(draw.nth(9), 180_000.);
        let cell = self.cell_area.sqrt();
        let edges: Vec<f64> = self
            .sites
            .iter()
            .map(|&p| {
                (30_000. * self.world.sample(p, |q| ragged.sample(q, cell))
                    / super::body::DETAIL_SPREAD)
                    .abs()
            })
            .collect();
        for (i, &p) in self.sites.iter().enumerate() {
            let inset = span(frame)
                * (0.06 + 0.065 * self.world.sample(p, |q| boundary.signed(q)))
                * (1. - fraction)
                + edges[i];
            self.ocean_room[i] -= inset;
            if self.ocean_room[i] + 0.7 * inset < 0. {
                self.owners[i] = OCEAN;
            }
        }
        Ok(())
    }
}

struct Front {
    id: Id,
    key: u64,
    core: Point,
    target: f64,
    cells: atlas_hpc::CellList,
    // Ranked by the whole score; the second term is the body's own score.
    candidates: BinaryHeap<(i64, i64, usize)>,
    radius: f64,
    ocean_weight: f64,
    body: super::body::Body,
    // Its best remaining ground lies beyond its body; it takes no more.
    spent: bool,
}
impl Front {
    /// Whether the front can still take ground.
    fn open(&self) -> bool {
        !self.spent && !self.candidates.is_empty()
    }
    fn annex(&mut self, mesh: &mut Mesh, i: usize, owner: usize) {
        mesh.owners[i] = owner;
        self.cells.push(i as u32);
        for n in mesh.neighbours(i).filter(|&n| mesh.owners[n] == FREE) {
            let contact = mesh
                .neighbours(n)
                .filter(|&j| mesh.owners[j] == owner)
                .count();
            // One additional contact can advance a front by about one cell width.
            let join = contact as f64 * mesh.cell_area.sqrt() / self.radius;
            let room = (mesh.ocean_room[n] / self.radius).clamp(0., 1.);
            let body = self.body.score(mesh.world, self.core, mesh.sites[n]);
            let score = join + body - self.ocean_weight * (1. - room).powi(2);
            self.candidates
                .push(((score * 1e6) as i64, (body * 1e6) as i64, n));
        }
    }
}

pub(super) struct Assembled {
    pub continents: Continents,
    pub ocean: Option<Geometry>,
    pub triggers: Vec<crate::detail::DetailTrigger>,
}

pub(super) fn assemble(
    k: &dyn SpatialKernel,
    world: WorldFrame,
    scale: Scale,
    seed: u64,
    c: &CoastControls,
    pins: &[Arc<Landmass>],
) -> Result<Assembled, String> {
    let draw = Chance::for_seed(seed, "continental allocation");
    let frame = world.bounds;
    let dimensions = mesh_dimensions(frame.2 - frame.0, frame.3 - frame.1, scale)?;
    let mut mesh = Mesh::new(k, world, draw, dimensions)?;
    let pin_images = world
        .width()
        .map(|w| {
            Continents {
                land: pins.to_vec(),
                ..Default::default()
            }
            .in_chart(k, frame, w, true)
        })
        .transpose()?;
    let chart_pins = pin_images.as_ref().map_or(pins, |p| p.land.as_slice());
    mesh.reserve(k, frame, draw, c.land_fraction, chart_pins)?;
    let frame_area = scale.measures(frame, None).area(1.);
    let budget = available_cells(
        k,
        frame,
        chart_pins,
        c.land_fraction * frame_area,
        mesh.cell_area,
    )?;
    let mut fronts = grow(&mut mesh, seed, c, pins, budget);
    let courses = passages::open(&mut mesh, draw.nth(70));
    for (owner, f) in fronts.iter_mut().enumerate() {
        f.cells.retain(|&i| mesh.owners[i as usize] == owner);
    }
    let cell_m = mesh.cell_area.sqrt();
    let ocean = straits(k, world, &courses, cell_m)?;
    let mut triggers = strait_triggers(frame, &courses);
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
    let mut outlines = fronts
        .iter()
        .map(|f| outline(k, &mesh, world, scale, c.roughness, f))
        .collect::<Result<Vec<_>, _>>()?;
    let gap = 2. * cell_m;
    for (i, f) in fronts.iter().enumerate() {
        let Some(outline) = outlines[i].take() else {
            continue;
        };
        let cut = super::breakup::embayment(k, &outline, f.key, c.fragmentation)?;
        // A detached block may only drift where no other continent lies or will lie.
        let mut others: Vec<_> = outlines[i + 1..]
            .iter()
            .flatten()
            .flat_map(|g| world.copies(g))
            .collect();
        others.extend(occupied.clone());
        let obstacle = if others.is_empty() {
            None
        } else {
            k.union_all(&others)?
        };
        let room = |moved: &Geometry| -> Result<bool, String> {
            let b = k.bounds(moved)?;
            if world.margin([b.0, b.1]) < gap || world.margin([b.2, b.3]) < gap {
                return Ok(false);
            }
            match &obstacle {
                Some(o) => Ok(k.distance(moved, o)? > gap),
                None => Ok(true),
            }
        };
        let (shape, origin) = super::breakup::rift(k, cut, f.key, c.fragmentation, &room)?;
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
        if scale.adaptive_multiplier(None) > 1 && c.roughness > 0.05 {
            triggers.extend(jagged_triggers_of(&shape, world, &f.body, cell_m)?);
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
    Ok(Assembled {
        continents: Continents {
            land,
            ..Default::default()
        },
        ocean,
        triggers,
    })
}

fn strait_triggers(frame: Bounds, courses: &[Vec<Point>]) -> Vec<crate::detail::DetailTrigger> {
    let half_w = (span(frame) * 0.008).clamp(15_000., 55_000.);
    courses
        .iter()
        .filter(|c| c.len() >= 2)
        .map(|c| crate::detail::DetailTrigger::path(c.clone(), half_w))
        .collect()
}

fn jagged_triggers_of(
    shape: &Geometry,
    world: WorldFrame,
    body: &super::body::Body,
    cell_m: f64,
) -> Result<Vec<crate::detail::DetailTrigger>, String> {
    let mut out = Vec::new();
    let half_w = 1.25 * cell_m;
    for poly in polygons(shape)? {
        for ring in poly {
            let mut run: Vec<Point> = Vec::new();
            for w in ring.windows(2) {
                let (a, b) = (xy(w[0]), xy(w[1]));
                let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                if body.jaggedness(world, mid) > 0.30 {
                    if run.is_empty() {
                        run.push(a);
                    }
                    run.push(b);
                } else if run.len() >= 2 {
                    out.push(crate::detail::DetailTrigger::path(
                        std::mem::take(&mut run),
                        half_w,
                    ));
                } else {
                    run.clear();
                }
            }
            if run.len() >= 2 {
                out.push(crate::detail::DetailTrigger::path(run, half_w));
            }
        }
    }
    Ok(out)
}

/// A front's cells joined into one shore, rounded at the cell corners, and carved with
/// dyadic fjords and skerries along jagged reaches when adaptive detail is active.
fn outline(
    k: &dyn SpatialKernel,
    mesh: &Mesh,
    world: WorldFrame,
    scale: Scale,
    roughness: f64,
    f: &Front,
) -> Result<Option<Geometry>, String> {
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
        return Ok(None);
    };
    let cell_m = mesh.cell_area.sqrt();
    let inset = cell_m * 0.09;
    // Round the cell fronts and reserve narrow passages between neighbouring groups.
    let Some(inner) = k.buffer(&outline, -2. * inset)?.and_then(polygon) else {
        return Ok(None);
    };
    let Some(base) = k.buffer(&inner, 1.65 * inset)?.and_then(polygon) else {
        return Ok(None);
    };
    if scale.adaptive_multiplier(None) <= 1 || roughness <= 0.05 {
        return Ok(Some(base));
    }
    refine_jagged_outline(k, world, scale, f, base, cell_m).map(Some)
}

struct FastRing {
    bounds: Bounds,
    pts: Vec<Point>,
}

struct FastCoast {
    rings: Vec<FastRing>,
    edges: crate::spatial::LineIndex,
}

impl FastCoast {
    fn of(shape: &Geometry) -> Result<Self, String> {
        let mut rings = Vec::new();
        let mut segs = Vec::new();
        for poly in polygons(shape)? {
            for ring in poly {
                if ring.len() < 4 {
                    continue;
                }
                let pts: Vec<Point> = ring.iter().copied().map(xy).collect();
                let mut b = Bounds(pts[0][0], pts[0][1], pts[0][0], pts[0][1]);
                for p in &pts[1..] {
                    b.0 = b.0.min(p[0]);
                    b.1 = b.1.min(p[1]);
                    b.2 = b.2.max(p[0]);
                    b.3 = b.3.max(p[1]);
                }
                segs.extend(pts.windows(2).map(|w| (Id::NIL, w[0], w[1])));
                rings.push(FastRing { bounds: b, pts });
            }
        }
        Ok(Self {
            rings,
            edges: crate::spatial::LineIndex::new(segs),
        })
    }

    fn signed_distance(&self, p: Point) -> f64 {
        let Some((_, d)) = self.edges.nearest(p) else {
            return f64::NEG_INFINITY;
        };
        if self.contains(p) {
            d
        } else {
            -d
        }
    }

    fn contains(&self, p: Point) -> bool {
        let mut inside = false;
        for r in &self.rings {
            if p[0] < r.bounds.0 || p[0] > r.bounds.2 || p[1] < r.bounds.1 || p[1] > r.bounds.3 {
                continue;
            }
            for w in r.pts.windows(2) {
                let ([x0, y0], [x1, y1]) = (w[0], w[1]);
                if (y0 > p[1]) != (y1 > p[1]) && p[0] < x0 + (p[1] - y0) / (y1 - y0) * (x1 - x0) {
                    inside = !inside;
                }
            }
        }
        inside
    }
}

fn refine_jagged_outline(
    k: &dyn SpatialKernel,
    world: WorldFrame,
    scale: Scale,
    f: &Front,
    base: Geometry,
    cell_m: f64,
) -> Result<Geometry, String> {
    let triggers = jagged_triggers_of(&base, world, &f.body, cell_m)?;
    if triggers.is_empty() {
        return Ok(base);
    }
    let m = scale.adaptive_multiplier(None).min(8);
    let h_fine = (cell_m / f64::from(m)).max(1_200.);
    let tracer_base = cell_m.max(12_000.);
    let tracer_mult = ((2. * tracer_base / h_fine).round() as u8)
        .next_power_of_two()
        .clamp(2, 8);
    let b = k.bounds(&base)?;
    let pad = 1.6 * cell_m;
    let frame = world.bounds;
    let trace_b = Bounds(
        b.0 - pad,
        (b.1 - pad).max(frame.1),
        b.2 + pad,
        (b.3 + pad).min(frame.3),
    );
    let detail =
        crate::detail::DetailMap::build(world, trace_b, tracer_base, tracer_mult, triggers);
    let coast = FastCoast::of(&base)?;
    let trace_rect = atlas_map::regions::rectangle(trace_b);
    let tracer = crate::forming::FieldTracer::over(k, trace_b, &trace_rect, None, &detail, f.key)?;
    let field = |p: Point| -> Result<f64, String> {
        let d = coast.signed_distance(p);
        let local_h = detail.at(p);
        if local_h >= tracer_base * 0.98 || d.abs() > 1.8 * cell_m {
            return Ok(d);
        }
        let gate = crate::spatial::smooth((world.margin(p) / (1.5 * cell_m)).clamp(0., 1.));
        Ok(d + 0.55 * gate * f.body.fine_shore_shift(world, p, cell_m, local_h))
    };
    let Some(traced) = tracer.above(trace_b, &field, 0.)? else {
        return Ok(base);
    };
    let base_area = k.area(&base)?;
    let traced_area = k.area(&traced)?;
    if (traced_area - base_area).abs() > 0.22 * base_area {
        return Ok(base);
    }
    Ok(k.canonical(&traced).unwrap_or(base))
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
        let site = roll.noise(radius * 0.64, 3);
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
                // A core needs room for about half its continent from the open margin;
                // beyond that, room is no reason to prefer a site, so cores spread over
                // latitude instead of lining up along the middle of the map.
                let room = (mesh.ocean_room[i] / (0.5 * radius)).clamp(0., 1.);
                let group = groups[i];
                let committed = (assigned[group] + target) / capacity[group];
                // A new core keeps well clear of the bodies already planned.
                let claimed: f64 = fronts
                    .iter()
                    .map(|f| (2.5 - f.body.reach(mesh.world, f.core, p)).max(0.).powi(2))
                    .sum();
                ((clearance + ocean_weight * room + mesh.world.sample(p, |q| site.signed(q))
                    - 4. * committed * committed
                    - 4. * claimed)
                    * 1e6) as i64
            });
        let Some(core) = core else { break };
        assigned[groups[core]] += target;
        let body = super::body::plan(
            mesh.sites[core],
            target * mesh.cell_area,
            roll,
            mesh.cell_area.sqrt(),
            c.roughness,
            |p| {
                mesh.ground(p).filter(|_| {
                    fronts
                        .iter()
                        .all(|f| f.body.reach(mesh.world, f.core, p) > 1.3)
                })
            },
        );
        fronts.push(Front {
            id,
            key: seed.wrapping_add(7981 * (group as u64 + 1)),
            core: mesh.sites[core],
            target,
            cells: vec![],
            candidates: BinaryHeap::new(),
            radius,
            ocean_weight,
            body,
            spent: false,
        });
        let owner = fronts.len() - 1;
        fronts[owner].annex(mesh, core, owner);
    }
    flood(mesh, &mut fronts);
    fronts
}

/// The body score below which a front's best remaining ground lies well outside its
/// body: the front is spent and stops rather than fill ground its plan does not hold.
const SPENT: f64 = -1.5;
/// How far past their bodies spent fronts may reach, a step at a time, while the
/// world still lacks the land its controls ask for.
const RELAXED: [f64; 2] = [-3., 0.25];

/// Each front in turn, the one furthest from its share first, takes its most
/// favourable free site until it has its share, is spent or has nothing left to take.
/// The share a spent front could not place passes to the fronts that still have room;
/// when every front is spent, all reach a step further past their bodies.
fn flood(mesh: &mut Mesh, fronts: &mut [Front]) {
    let mut floor = SPENT;
    loop {
        take(mesh, fronts, floor);
        if !pass_on(fronts, &mut floor) {
            break;
        }
    }
}

/// The fronts take ground in turn until each has its share or cannot go on.
fn take(mesh: &mut Mesh, fronts: &mut [Front], floor: f64) {
    while let Some((owner, f)) = fronts
        .iter_mut()
        .enumerate()
        .filter(|(_, f)| f.open() && (f.cells.len() as f64) < f.target)
        .min_by(|(_, a), (_, b)| {
            (a.cells.len() as f64 / a.target).total_cmp(&(b.cells.len() as f64 / b.target))
        })
    {
        let top = f.candidates.pop().unwrap();
        // Continents that meet leave a strait of at least two cells between them, so
        // each keeps the size its share gives it. Composite continents come from the
        // blocks of one plan.
        if mesh.near_other(top.2, owner) {
            continue;
        }
        if (top.1 as f64) < floor * 1e6 {
            f.candidates.push(top);
            f.spent = true;
        } else if mesh.owners[top.2] == FREE {
            f.annex(mesh, top.2, owner);
        }
    }
}

/// Passes the share stopped fronts could not place to the fronts still open, first
/// letting every front reach a step further when none is. False when nothing is left
/// to place or no front can take it.
fn pass_on(fronts: &mut [Front], floor: &mut f64) -> bool {
    let mut unplaced = 0.;
    for f in fronts.iter_mut().filter(|f| !f.open()) {
        unplaced += (f.target - f.cells.len() as f64).max(0.);
        f.target = f.target.min(f.cells.len() as f64);
    }
    if unplaced < 1. {
        return false;
    }
    if !fronts.iter().any(Front::open) {
        *floor -= RELAXED[1];
        if *floor < RELAXED[0] {
            return false;
        }
        for f in fronts.iter_mut() {
            f.spent = false;
        }
    }
    let open: f64 = fronts
        .iter()
        .filter(|f| f.open())
        .map(|f| f.radius * f.radius)
        .sum();
    if open <= 0. {
        return false;
    }
    for f in fronts.iter_mut().filter(|f| f.open()) {
        f.target += unplaced * f.radius * f.radius / open;
    }
    true
}

#[expect(
    clippy::too_many_arguments,
    reason = "Shore finishing needs the world frame and sampling scale, the continents, seed, roughness, straits and adaptive coastal triggers"
)]
pub(super) fn finish(
    k: &dyn SpatialKernel,
    coord: WorldFrame,
    scale: Scale,
    world: &mut Continents,
    seed: u64,
    roughness: f64,
    passages: Option<&Geometry>,
    extra_triggers: &[crate::detail::DetailTrigger],
) -> Result<(), String> {
    let frame = coord.bounds;
    let wavelength = (span(frame) * 0.07).min(215_000.);
    let base_step = scale.trace_step(wavelength, 20.);
    let adaptive = scale.adaptive_multiplier(None) > 1;
    let detail = coast_detail_map(coord, scale, world, passages, extra_triggers);
    for i in 0..world.land.len() {
        let m = &world.land[i];
        if m.pinned {
            continue;
        }
        let base_rings = polygons(&m.geometry)?.to_vec();
        let mut resampled_rings = Vec::with_capacity(base_rings.len());
        for poly in &base_rings {
            let mut out_poly = Vec::with_capacity(poly.len());
            for ring in poly {
                let line = Geometry::LineString {
                    coordinates: ring.clone(),
                };
                let Geometry::LineString { coordinates } =
                    k.resample_trace(&line, 0., Some(base_step))?
                else {
                    return Err("Resampling a shore requires a line".into());
                };
                let pts = if adaptive {
                    adaptive_resample_ring(&coordinates, base_step, &detail)
                } else {
                    coordinates.into_iter().map(xy).collect()
                };
                out_poly.push(pts);
            }
            resampled_rings.push(out_poly);
        }
        let scales: &[f64] = if adaptive { &[1.0, 0.5, 0.0] } else { &[0.0] };
        for &fine_scale in scales {
            let warp = |p: Point| {
                // All reaches share this smooth displacement, including both sides
                // of an opening. Fine dyadic octaves roll in smoothly inside DetailMap bands.
                let cap = coord.margin(p).clamp(0., wavelength * 0.16) * roughness;
                let local_fidelity = detail.at(p);
                let bend = |key| shore_bend(key, coord, p, wavelength, local_fidelity, fine_scale);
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
            let rings: Vec<Vec<Vec<Position>>> = resampled_rings
                .iter()
                .map(|poly| {
                    poly.iter()
                        .map(|pts| pts.iter().map(|&p| Position::XY(warp(p))).collect())
                        .collect()
                })
                .collect();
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
                break;
            }
        }
    }
    Ok(())
}

fn shore_bend(
    key: u64,
    coord: WorldFrame,
    p: Point,
    wavelength: f64,
    local_fidelity: f64,
    fine_scale: f64,
) -> f64 {
    coord.sample(p, |q| {
        let coarse = sampled_band(key, q, wavelength, 1.)
            + 0.28 * sampled_band(key ^ 39, q, wavelength * 0.31, 1.)
            + 0.07 * sampled_band(key ^ 71, q, wavelength * 0.10, 1.);
        if fine_scale <= 0. {
            return coarse;
        }
        let fine = 0.036 * sampled_band(key ^ 0x13b, q, wavelength * 0.045, local_fidelity)
            + 0.018 * sampled_band(key ^ 0x29d, q, wavelength * 0.020, local_fidelity)
            + 0.009 * sampled_band(key ^ 0x47f, q, wavelength * 0.009, local_fidelity)
            + 0.0045 * sampled_band(key ^ 0x6c1, q, wavelength * 0.004, local_fidelity)
            + 0.0022 * sampled_band(key ^ 0x8e3, q, wavelength * 0.0018, local_fidelity);
        coarse + fine_scale * fine
    })
}

fn coast_detail_map(
    coord: WorldFrame,
    scale: Scale,
    world: &Continents,
    passages: Option<&Geometry>,
    extra: &[crate::detail::DetailTrigger],
) -> crate::detail::DetailMap {
    use crate::detail::{DetailMap, DetailTrigger, MAX_ADAPTIVE_OCTAVES};
    let frame = coord.bounds;
    let measures = scale.measures(frame, None);
    let base_m = measures.spacing;
    let mult = measures.adaptive;
    if mult <= 1 {
        return DetailMap::uniform(frame, base_m);
    }
    let mut triggers = extra.to_vec();
    if let Some(channel) = passages {
        triggers.extend(DetailTrigger::from_geometry(
            channel,
            1.5 * base_m,
            MAX_ADAPTIVE_OCTAVES,
        ));
    }
    for m in &world.land {
        if m.pinned {
            continue;
        }
        match &m.origin {
            LandOrigin::Rifted { axis, half_opening } => {
                triggers.extend(DetailTrigger::from_geometry(
                    axis,
                    (*half_opening * 1.35).max(1.5 * base_m),
                    MAX_ADAPTIVE_OCTAVES,
                ));
            }
            LandOrigin::ShelfChain { .. } | LandOrigin::OceanicIsland { .. } => {
                triggers.extend(DetailTrigger::from_geometry(
                    &m.geometry,
                    base_m,
                    MAX_ADAPTIVE_OCTAVES,
                ));
            }
            LandOrigin::Continental => {
                triggers.extend(DetailTrigger::from_geometry(
                    &m.geometry,
                    0.5 * base_m,
                    MAX_ADAPTIVE_OCTAVES,
                ));
            }
        }
    }
    DetailMap::build(coord, frame, base_m, mult, triggers)
}

fn adaptive_resample_ring(
    ring: &[Position],
    base_step: f64,
    detail: &crate::detail::DetailMap,
) -> Vec<Point> {
    if ring.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(ring.len());
    for w in ring.windows(2) {
        let (a, b) = (xy(w[0]), xy(w[1]));
        let seg_len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        let local_step = base_step.min((detail.at(mid) * 0.75).max(180.));
        let n = (seg_len / local_step).ceil().max(1.) as usize;
        for s in 0..n {
            let t = s as f64 / n as f64;
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    out.push(xy(*ring.last().expect("non-empty ring")));
    out
}

/// The cut straits as water that later shore displacement and land must leave open.
fn straits(
    k: &dyn SpatialKernel,
    world: WorldFrame,
    courses: &[Vec<Point>],
    cell: f64,
) -> Result<Option<Geometry>, String> {
    let min_half = (span(world.bounds) * 0.0014)
        .clamp(4_000., 14_000.)
        .max(0.3 * cell);
    let mut channels = vec![];
    for course in courses.iter().filter(|c| c.len() > 1) {
        // Follow the course across the longitude seam without jumping back.
        let mut line = vec![course[0]];
        for p in &course[1..] {
            let last = line[line.len() - 1];
            line.push([last[0] + world.dx(p[0] - last[0]), p[1]]);
        }
        let route = Geometry::LineString {
            coordinates: line.into_iter().map(Position::XY).collect(),
        };
        if let Some(channel) = k.buffer(&route, min_half)? {
            channels.extend(world.copies(&channel));
        }
    }
    if channels.is_empty() {
        Ok(None)
    } else {
        k.union_all(&channels)
    }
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
                ..Default::default()
            };
            finish(
                &k,
                WorldFrame {
                    bounds: frame,
                    geography: None,
                },
                Scale::default(),
                &mut world,
                713,
                0.8,
                None,
                &[],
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

    #[test]
    fn adaptive_coastal_refinement_sharpens_jagged_shores_and_keeps_land_fraction_across_qualities()
    {
        use crate::scale::Quality;
        let k = NativeGeos::new(0.01).unwrap();
        let world = WorldFrame {
            bounds: Bounds(0., 0., 1_200_000., 600_000.),
            geography: None,
        };
        let controls = CoastControls {
            count: 2,
            roughness: 0.75,
            ..Default::default()
        };
        let shore_len = |adaptive| {
            let c = Continents::at_scale(
                &k,
                world,
                91,
                &controls,
                &[],
                Scale {
                    quality: Quality::Standard,
                    level: 0,
                    adaptive: Some(adaptive),
                },
            )
            .unwrap();
            c.land
                .iter()
                .map(|m| {
                    let b = k.boundary(&m.geometry).unwrap().unwrap();
                    k.length(&b).unwrap()
                })
                .sum::<f64>()
        };
        let len_1x = shore_len(1);
        let len_8x = shore_len(8);
        assert!(
            len_8x > len_1x * 1.08,
            "8x adaptive coast perimeter ({len_8x:.0} m) must exceed 1x ({len_1x:.0} m)"
        );
        for quality in [Quality::Draft, Quality::Standard, Quality::Fine] {
            let c = Continents::at_scale(
                &k,
                world,
                91,
                &controls,
                &[],
                Scale {
                    quality,
                    level: 0,
                    adaptive: Some(4),
                },
            )
            .unwrap();
            let area: f64 = c.land.iter().map(|m| k.area(&m.geometry).unwrap()).sum();
            let share = area / (1_200_000. * 600_000.);
            assert!(
                (share - controls.land_fraction).abs() < 0.09,
                "{quality:?} land fraction {share:.3} drifted from target {}",
                controls.land_fraction
            );
        }
    }
}

mod passages;
#[cfg(test)]
mod shape;
