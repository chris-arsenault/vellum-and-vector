use super::mesh::Mesh;
use super::*;
use crate::geography::Upstream;
use atlas_hpc::{BitSet, CellQueue, Direction, MultiKeyHeap};
#[path = "instructions.rs"]
mod instructions;
pub type RiverDeclarations<'a> = (
    &'a [crate::intent::GeographicIntent],
    &'a dyn Fn(Id) -> Option<Geometry>,
);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WaterControls {
    pub density: f64,
    pub permanence: f64,
    pub lakes: f64,
    pub closure: f64,
    pub incision: f64,
    pub floodplains: f64,
    pub deltas: f64,
    pub shaping: Shaping,
    pub courses: Vec<RiverPin>,
    pub requirements: Vec<WaterRequirement>,
}
impl Default for WaterControls {
    fn default() -> Self {
        Self {
            density: 0.48,
            permanence: 0.6,
            lakes: 0.55,
            closure: 0.35,
            incision: 0.5,
            floodplains: 0.6,
            deltas: 0.5,
            shaping: Default::default(),
            courses: vec![],
            requirements: vec![],
        }
    }
}

#[derive(Clone)]
struct Drain {
    outlet: Outlet,
    joins: Option<Id>,
    contact: Point,
}
struct Watershed {
    toward: Vec<Option<usize>>,
    drains: Vec<Option<Drain>>,
    spill: Vec<f64>,
}
const SECONDS_YEAR: f64 = 365.25 * 86_400.;
struct Runoff {
    area: Vec<f64>,
    runoff: Vec<f64>,
    order: Vec<usize>,
}
impl WaterNetwork {
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &WaterControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        Self::generate_with_intents(d, up, seed, c, parent, (&[], &|_| None))
    }
    /// The stage selects current river declarations. A child captures already
    /// realized bindings from its pinned parent along with the traced reaches.
    pub fn generate_with_intents(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &WaterControls,
        parent: Option<&Self>,
        declarations: RiverDeclarations<'_>,
    ) -> Result<Self, String> {
        let ice = up.get::<IceGeography>()?;
        if [
            c.density,
            c.permanence,
            c.lakes,
            c.closure,
            c.incision,
            c.floodplains,
            c.deltas,
        ]
        .iter()
        .any(|v| !(0. ..=1.).contains(v))
        {
            return Err("Drainage controls must lie between zero and one".into());
        }
        let mut water = Self::default();
        if let Some(p) = parent {
            water.capture(d, p)?;
        }
        let inherited = water.reaches.len();
        if d.detail != Detail::Metric {
            let mut mesh = Mesh::sample(d, seed)?;
            let carving = Earthworks::new(d.kernel, &ice.amendments)?;
            for i in 0..mesh.sites.len() {
                if mesh.active.has(i) {
                    mesh.sites[i].height += carving.displacement(mesh.points[i])?;
                }
            }
            let mut flow = Watershed::route(d, &mesh, &water.reaches, &water.lakes)?;
            let bed = |p| -> Result<f64, String> {
                let h = match &d.bed_height {
                    Some(h) => h(p)?,
                    None => (d.sample)(p)?.height,
                };
                Ok(h + carving.displacement(p)?)
            };
            water.basins(d, c, &mesh, &mut flow, &bed)?;
            water.channels(d, c, &mesh, &flow, ice)?;
        }
        water.pin_courses(d, c)?;
        water.realize_rivers(d, seed, declarations)?;
        for i in 0..water.reaches.len() {
            if i >= inherited || d.detail == Detail::Metric {
                water.reach_forms(d, c, i)?;
            }
        }
        for requirement in &c.requirements {
            if !water.satisfies(d.kernel, requirement)? {
                return Err(format!("Unmet water requirement: {requirement:?}"));
            }
        }
        Ok(water)
    }
    fn capture(&mut self, d: &Domain<'_>, p: &Self) -> Result<(), String> {
        for r in &p.reaches {
            if let Some(geometry) = d.clip(&r.geometry)? {
                let mut local = Reach {
                    geometry,
                    metric: d.detail == Detail::Metric,
                    ..r.clone()
                };
                local.stages_m = r.clipped_stages(d, &local.geometry)?;
                self.reaches.push(local);
            }
        }
        for l in &p.lakes {
            if let Some(geometry) = d.clip(&l.geometry)? {
                self.lakes.push(Lake {
                    geometry,
                    ..l.clone()
                });
            }
        }
        self.capture_bindings(p);
        for f in &p.landforms {
            if let Some(g) = f.capture(d)? {
                self.landforms.push(g);
            }
        }
        for a in &p.amendments {
            if let Some(support) = d.clip(&a.support)? {
                self.amendments.push(Amendment {
                    support,
                    ..a.clone()
                });
            }
        }
        Ok(())
    }
    fn basins(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        m: &Mesh,
        f: &mut Watershed,
        bed_height: &dyn Fn(Point) -> Result<f64, String>,
    ) -> Result<(), String> {
        if c.lakes == 0. {
            return Ok(());
        }
        let labels: Vec<_> = m
            .sites
            .iter()
            .enumerate()
            .map(|(i, s)| {
                u8::from(
                    m.active.has(i)
                        && s.coast >= 0.
                        && f.spill[i].is_finite()
                        && f.spill[i] - s.height > 0.4 + (1. - c.lakes) * 2.,
                )
            })
            .collect();
        let mut member = BitSet::new(m.sites.len());
        for (_, cells) in m.groups(&labels) {
            for &i in &cells {
                member.add(i);
            }
            if let Some(fill) = Fill::of(c, m, f, &cells, &member) {
                self.lake(d, m, f, &fill, bed_height)?;
            }
            for &i in &cells {
                member.clear(i);
            }
        }
        Ok(())
    }
    /// Realize the lake a filled depression holds.
    fn lake(
        &mut self,
        d: &Domain<'_>,
        m: &Mesh,
        f: &mut Watershed,
        fill: &Fill<'_>,
        bed_height: &CoastDistance<'_>,
    ) -> Result<(), String> {
        let &Fill {
            member,
            bed,
            lip,
            level,
            closed,
            ref flooded,
        } = fill;
        let rain = m.sites[bed].climate.rainfall_mm_year;
        let id = d.id("lake", bed);
        let end = if closed {
            Outlet {
                id,
                kind: OutletKind::ClosedBasin,
                position: m.points[bed],
            }
        } else {
            let mut i = lip;
            while let Some(j) = f.toward[i] {
                i = j;
            }
            let Some(drain) = &f.drains[i] else {
                return Ok(());
            };
            drain.outlet.clone()
        };
        if let Some(geometry) = m.lake_outline(d, flooded, level, bed_height)? {
            let spill = if closed {
                None
            } else {
                Some(f.lake_exit(d, m, lip, &geometry)?)
            };
            self.lakes.push(Lake {
                id,
                geometry,
                stage_m: level,
                bed_m: m.sites[bed].height,
                outlet: end.clone(),
                spill,
                saline: closed && rain < 400.,
                crater: m.sites[bed].crater,
            });
            if closed {
                f.close_basin(m, bed, member, end);
            }
        }
        Ok(())
    }
    fn channels(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        m: &Mesh,
        f: &Watershed,
        ice: &IceGeography,
    ) -> Result<(), String> {
        let water = f.accumulate(d, m, ice)?;
        self.emit_channels(d, c, m, f, water)
    }
}
/// A depression on the mesh and the level its water stands at.
struct Fill<'a> {
    /// The depression's cells, as a set.
    member: &'a BitSet,
    /// Its lowest cell.
    bed: usize,
    /// The rim cell it would spill from.
    lip: usize,
    level: f64,
    /// Too dry to rise to its lip, so it never drains.
    closed: bool,
    /// The cells under water.
    flooded: Vec<usize>,
}
impl<'a> Fill<'a> {
    /// How a depression fills: to its lip where rain allows, short of it where the
    /// climate is too dry, or not at all when nothing leads out of it.
    fn of(
        c: &WaterControls,
        m: &Mesh,
        f: &Watershed,
        cells: &[usize],
        member: &'a BitSet,
    ) -> Option<Self> {
        let bed = *cells
            .iter()
            .min_by(|&&a, &&b| m.sites[a].height.total_cmp(&m.sites[b].height))?;
        let lip = cells
            .iter()
            .copied()
            .filter(|&i| f.toward[i].is_some_and(|j| !member.has(j)))
            .min_by(|&a, &b| f.spill[a].total_cmp(&f.spill[b]))?;
        let rain = m.sites[bed].climate.rainfall_mm_year;
        let closed = rain < 150. + 650. * c.closure && c.closure > 0.;
        let level = if closed {
            m.sites[bed].height
                + (f.spill[lip] - m.sites[bed].height)
                    * (0.2 + 0.65 * c.lakes)
                    * (rain / 400.).clamp(0.15, 1.)
        } else {
            f.spill[lip]
        };
        let flooded = cells
            .iter()
            .copied()
            .filter(|&i| m.sites[i].height <= level)
            .collect();
        Some(Self {
            member,
            bed,
            lip,
            level,
            closed,
            flooded,
        })
    }
}
impl Watershed {
    fn lake_exit(
        &self,
        d: &Domain<'_>,
        m: &Mesh,
        lip: usize,
        lake: &Geometry,
    ) -> Result<Point, String> {
        let mut i = lip;
        let mut path = vec![m.points[i]];
        while let Some(j) = self.toward[i] {
            path.push(m.points[j]);
            i = j;
        }
        if let Some(drain) = &self.drains[i] {
            if path.last() != Some(&drain.contact) {
                path.push(drain.contact);
            }
        }
        let boundary = d.kernel.boundary(lake)?.ok_or("Lake needs a shoreline")?;
        for seg in path.windows(2) {
            let Some(route) = m.trace(d, seg)? else {
                continue;
            };
            let crosses = d.kernel.crossings(&route, lake)?;
            if let Some(p) = crosses.into_iter().min_by(|a, b| {
                let dist = |p: Position| {
                    let p = xy(p);
                    (p[0] - seg[0][0]).hypot(p[1] - seg[0][1])
                };
                dist(*a).total_cmp(&dist(*b))
            }) {
                return Ok(xy(p));
            }
        }
        Ok(xy(d
            .kernel
            .nearest_points(&boundary, &point(m.points[lip]))?[0]))
    }
    fn close_basin(&mut self, m: &Mesh, bed: usize, member: &BitSet, outlet: Outlet) {
        let mut seen = BitSet::new(m.sites.len());
        seen.add(bed);
        let mut queue = CellQueue::from([bed as u32]);
        self.toward[bed] = None;
        self.drains[bed] = Some(Drain {
            outlet,
            joins: None,
            contact: m.points[bed],
        });
        while let Some(q) = queue.pop_front() {
            for j in m.neighbors(q as usize) {
                if member.has(j) && seen.add(j) {
                    self.toward[j] = Some(q as usize);
                    queue.push_back(j as u32);
                }
            }
        }
    }
    fn accumulate(&self, d: &Domain<'_>, m: &Mesh, ice: &IceGeography) -> Result<Runoff, String> {
        let f = self;
        let n = m.points.len();
        let mut area = vec![0.; n];
        let mut runoff = vec![0.; n];
        let mut donors = vec![0usize; n];
        for i in 0..n {
            let s = m.sites[i];
            if !m.active.has(i) || s.coast < 0. {
                continue;
            }
            area[i] = m.area();
            let evap = (s.climate.temperature_c + 8.).max(0.) * 11.;
            runoff[i] = m.area()
                * (s.climate.rainfall_mm_year - evap).max(s.climate.rainfall_mm_year * 0.06)
                / 1000.
                * (1. - 0.66 * s.permeability)
                / SECONDS_YEAR;
            if let Some(j) = f.toward[i] {
                donors[j] += 1;
            }
        }
        if !ice.meltwater.is_empty() {
            let index = d
                .kernel
                .index(&m.points.iter().copied().map(point).collect::<Vec<_>>())?;
            for melt in &ice.meltwater {
                if let Some(i) = index.nearest(Position::XY(melt.point))? {
                    runoff[i] += melt.volume_m3_year / SECONDS_YEAR;
                }
            }
        }
        let mut queue: CellQueue = (0..n)
            .filter(|&i| m.active.has(i) && donors[i] == 0 && m.sites[i].coast >= 0.)
            .map(|i| i as u32)
            .collect();
        let mut order = Vec::new();
        while let Some(q) = queue.pop_front() {
            let i = q as usize;
            order.push(i);
            if let Some(j) = f.toward[i] {
                area[j] += area[i];
                runoff[j] += runoff[i];
                donors[j] -= 1;
                if donors[j] == 0 {
                    queue.push_back(j as u32);
                }
            }
        }
        Ok(Runoff {
            area,
            runoff,
            order,
        })
    }
}
impl WaterNetwork {
    fn emit_channels(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        m: &Mesh,
        f: &Watershed,
        water: Runoff,
    ) -> Result<(), String> {
        let Runoff {
            area,
            runoff,
            order,
        } = water;
        let n = m.points.len();
        let mut donors = vec![0usize; n];
        let mut ends = vec![None; n];
        let mut active = BitSet::new(n);
        let minimum = m.area() * (2. + (1. - c.density).powi(2) * 32.) * 0.45 / SECONDS_YEAR;
        for &i in order.iter().rev() {
            ends[i] = f.toward[i]
                .and_then(|j| ends[j])
                .or_else(|| f.drains[i].as_ref().map(|_| i));
            if f.toward[i].is_some()
                && ends[i].is_some()
                && runoff[i] >= minimum
                && m.sites[i].coast >= 0.
            {
                active.add(i);
                donors[f.toward[i].unwrap()] += 1;
            }
        }
        for &head in &order {
            if !active.has(head) || donors[head] == 1 {
                continue;
            }
            let (mut path, i) = f.channel_path(m, head, &donors, &active);
            let end = ends[head].ok_or("Channel lacks an outlet")?;
            let drain = f.drains[end].as_ref().ok_or("Missing drainage endpoint")?;
            let contact = drain.contact;
            let downstream = if i == end {
                if path.last() != Some(&contact) {
                    path.push(contact);
                }
                drain.joins
            } else {
                Some(d.id("river", i))
            };
            if path.len() < 2 {
                continue;
            }
            let Some(geometry) = m.trace(d, &path)? else {
                continue;
            };
            let q = (runoff[head] + runoff[i]) * 0.5;
            let width = (3.2 * q.powf(0.46)).max(0.25);
            let depth = (0.32 * q.powf(0.31)).max(0.08);
            let start_stage = f.spill[head];
            let end_stage = if i == end
                && drain.joins.is_none()
                && matches!(drain.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea)
            {
                0.
            } else {
                f.spill[i].min(start_stage)
            };
            let slope = ((start_stage - end_stage) / d.kernel.length(&geometry)?.max(0.1)).max(0.);
            self.reaches.push(Reach {
                id: d.id("river", head),
                pinned: false,
                downstream,
                outlet: drain.outlet.clone(),
                geometry,
                contributing_area_m2: area[i],
                runoff_m3_s: q,
                perennial: (q / area[i].max(1.)) * SECONDS_YEAR > 0.25 * (1. - c.permanence),
                width_m: width,
                depth_m: depth,
                stages_m: [start_stage, end_stage],
                slope,
                metric: false,
            });
        }
        Ok(())
    }
}
fn shore(d: &Domain<'_>, land: Point, mut sea: Point) -> Result<Point, String> {
    if let Some(w) = d.wrap {
        sea[0] -= ((sea[0] - land[0]) / w).round() * w;
    }
    let mut a = land;
    let mut b = sea;
    for _ in 0..15 {
        let p = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        let distance = match &d.coast_distance {
            Some(coast) => coast(p)?,
            None => (d.sample)(p)?.coast,
        };
        if distance >= 0. {
            a = p;
        } else {
            b = p;
        }
    }
    Ok(a)
}
impl Watershed {
    fn channel_path(
        &self,
        m: &Mesh,
        head: usize,
        donors: &[usize],
        active: &BitSet,
    ) -> (Vec<Point>, usize) {
        let mut path = vec![m.points[head]];
        let mut i = head;
        while let Some(j) = self.toward[i] {
            i = j;
            path.push(m.points[i]);
            if donors[i] != 1 || !active.has(i) {
                break;
            }
        }
        (path, i)
    }
    fn route(d: &Domain<'_>, m: &Mesh, parent: &[Reach], lakes: &[Lake]) -> Result<Self, String> {
        let n = m.points.len();
        let toward = vec![None; n];
        let mut drains = vec![None; n];
        let mut spill = vec![f64::INFINITY; n];
        let mut distance = vec![f64::INFINITY; n];
        let mut queue = MultiKeyHeap::new(
            [Direction::Ascending, Direction::Ascending],
            Direction::Ascending,
        );
        let river_index = d.kernel.index(
            &parent
                .iter()
                .map(|r| r.geometry.clone())
                .collect::<Vec<_>>(),
        )?;
        let lake_index = d
            .kernel
            .index(&lakes.iter().map(|r| r.geometry.clone()).collect::<Vec<_>>())?;
        for i in 0..n {
            if !m.active.has(i) || m.sites[i].coast < 0. {
                continue;
            }
            let p = m.points[i];
            let site = m.sites[i];
            let adjacent = m
                .neighbors(i)
                .filter(|&j| m.sites[j].coast < 0.)
                .max_by(|&a, &b| m.sites[a].coast.total_cmp(&m.sites[b].coast));
            let drain = if let Some(j) = adjacent {
                let q = shore(d, p, m.points[j])?;
                Some(Drain {
                    outlet: Outlet {
                        id: d.id("marine-outlet", i),
                        kind: if m.sites[j].inland_sea {
                            OutletKind::InlandSea
                        } else {
                            OutletKind::Ocean
                        },
                        position: q,
                    },
                    joins: None,
                    contact: q,
                })
            } else if let Some((r, _)) = river_index
                .nearest_with_distance(Position::XY(p))?
                .filter(|(_, dist)| *dist < d.spacing * 0.68)
            {
                let reach = &parent[r];
                let q = xy(d.kernel.nearest_points(&reach.geometry, &point(p))?[0]);
                Some(Drain {
                    outlet: reach.outlet.clone(),
                    joins: Some(reach.id),
                    contact: q,
                })
            } else if let Some((l, _)) = lake_index
                .nearest_with_distance(Position::XY(p))?
                .filter(|(_, dist)| *dist == 0.)
            {
                Some(Drain {
                    outlet: lakes[l].outlet.clone(),
                    joins: None,
                    contact: p,
                })
            } else if d.detail == Detail::World && m.edge(i) {
                let q = m.boundary_point(i);
                Some(Drain {
                    outlet: Outlet {
                        id: d.id("external-outlet", i),
                        kind: OutletKind::External,
                        position: q,
                    },
                    joins: None,
                    contact: q,
                })
            } else {
                None
            };
            if let Some(drain) = drain {
                spill[i] = if site.coast < 0. { 0. } else { site.height };
                distance[i] = 0.;
                drains[i] = Some(drain);
                queue.push(i as u32, [spill[i], 0.]);
            }
        }
        let mut watershed = Self {
            toward,
            drains,
            spill,
        };
        watershed.flood(d, m, &mut distance, &mut queue);
        Ok(watershed)
    }
    fn flood(
        &mut self,
        d: &Domain<'_>,
        m: &Mesh,
        distance: &mut [f64],
        queue: &mut MultiKeyHeap<2>,
    ) {
        let n = m.points.len();
        let Self {
            toward,
            drains,
            spill,
        } = self;
        // Crops without an inherited outlet still have interior depression and saddle
        // elevations. Their perimeter supplies a spill test, never a published outlet.
        for unknown_edges in [false, true] {
            if unknown_edges {
                for i in 0..n {
                    if m.active.has(i)
                        && m.sites[i].coast >= 0.
                        && !spill[i].is_finite()
                        && (m.edge(i) || m.neighbors(i).count() < 8)
                    {
                        spill[i] = m.sites[i].height;
                        distance[i] = 0.;
                        queue.push(i as u32, [spill[i], 0.]);
                    }
                }
            }
            // Minimax spill elevation first; distance resolves flats without altering terrain.
            while let Some((q, [z, length])) = queue.pop() {
                let i = q as usize;
                if z != spill[i] || length != distance[i] {
                    continue;
                }
                for j in m
                    .neighbors(i)
                    .filter(|&j| drains[j].is_none() && m.sites[j].coast >= 0.)
                {
                    let candidate = z.max(m.sites[j].height);
                    let mut dx = m.points[j][0] - m.points[i][0];
                    if m.wrap {
                        let w = d.bounds.2 - d.bounds.0;
                        dx -= (dx / w).round() * w;
                    }
                    let length = length + dx.hypot(m.points[j][1] - m.points[i][1]);
                    if candidate < spill[j] || (candidate == spill[j] && length < distance[j]) {
                        spill[j] = candidate;
                        distance[j] = length;
                        toward[j] = Some(i);
                        queue.push(j as u32, [candidate, length]);
                    }
                }
            }
        }
    }
}
