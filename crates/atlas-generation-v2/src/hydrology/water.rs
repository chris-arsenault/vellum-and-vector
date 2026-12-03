use super::mesh::Mesh;
use super::*;
use crate::geography::Upstream;
use atlas_hpc::{BitSet, CellQueue, Direction, MultiKeyHeap};
#[path = "instructions.rs"]
mod instructions;
#[path = "water_past.rs"]
mod past;
#[path = "water_reshape.rs"]
mod reshape;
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
    /// The order the flood reached each station from its outlet: a station only ever
    /// drains to one reached before it, so every route ends at an outlet.
    rank: Vec<u32>,
}
/// A map's drainage for one run: its stations on the ground as ice left it, the routes
/// water takes over them, and the bed lakes stand on.
struct Drainage<'d, 'a> {
    d: &'d Domain<'a>,
    m: Mesh,
    f: Watershed,
    bed: Box<dyn Fn(Point) -> Result<f64, String> + 'd>,
}
impl<'d, 'a> Drainage<'d, 'a> {
    fn over(
        d: &'d Domain<'a>,
        ice: &'d IceGeography,
        seed: u64,
        water: &WaterNetwork,
    ) -> Result<Self, String> {
        let mut m = Mesh::sample(d, seed)?;
        // Water runs over the ground as the ice left it.
        let carving = Earthworks::new(d.kernel, &ice.amendments)?;
        let iced = ice
            .reshaping
            .as_deref()
            .map(|r| Reshaped::new(r, d.kernel))
            .transpose()?;
        let shaped = move |p: Point| -> Result<f64, String> {
            Ok(carving.displacement(p)?
                + iced
                    .as_ref()
                    .map_or(Ok(0.), |r| r.displacement(p, d.spacing / 3.))?)
        };
        for i in 0..m.sites.len() {
            if m.active.has(i) {
                m.sites[i].height += shaped(m.points[i])?;
            }
        }
        let f = Watershed::route(d, &m, seed, &water.reaches, &water.lakes)?;
        let bed = Box::new(move |p| -> Result<f64, String> {
            let h = match &d.bed_height {
                Some(h) => h(p)?,
                None => (d.sample)(p)?.height,
            };
            Ok(h + shaped(p)?)
        });
        Ok(Self { d, m, f, bed })
    }
}
/// Share of open ground where water crosses a flat or filled hollow easily; elsewhere
/// it finds the going several times harder, so routes wind along easy corridors.
const OPEN_CORRIDORS: f64 = 0.37;
/// How strongly a station's flow is drawn toward a neighbour that already gathers water,
/// per doubling of that neighbour's catchment in station cells.
const CAPTURE: f64 = 0.45;
/// Slope at which a station's fall counts as much as one doubling of captured catchment.
const SLOPE_UNIT: f64 = 0.002;
/// Water a river loses through each square metre of its bed on fully permeable, fully dry
/// ground, in metres per second.
const BED_SEEPAGE: f64 = 1e-5;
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
            let mut net = Drainage::over(d, ice, seed, &water)?;
            // Water reaching each hollow decides whether it holds a lake, how full, and
            // what spills on; the rivers then carry what the lakes let pass.
            let inflow = net.f.accumulate(d, &net.m, ice, &[])?;
            let past = up.optional::<crate::past::WorldPast>()?;
            let pluvial = past
                .and_then(|p| p.episode(crate::past::EpisodeKind::Pluvial))
                .map(Era::of);
            let losses = water.basins(c, &mut net, &inflow, pluvial)?;
            let passed = net.f.accumulate(d, &net.m, ice, &losses)?;
            let (field, forms) = reshape::reshape(&net, c, &passed, seed)?;
            water.reshaping = Some(std::sync::Arc::new(field));
            water.landforms.extend(forms);
            water.emit_channels(c, &net, passed, seed)?;
            if let Some(past) = past {
                water.past_shores(d, &net.m, past)?;
            }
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
        // A region stands on ground its world's water already reshaped.
        self.reshaping = p.reshaping.clone();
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
    /// Settle every hollow by its water: none, a closed lake, or an open lake full to its
    /// spill. Returns, per station, the water an open lake evaporates before passing on,
    /// in cubic metres per second.
    fn basins(
        &mut self,
        c: &WaterControls,
        net: &mut Drainage<'_, '_>,
        inflow: &Runoff,
        pluvial: Option<Era>,
    ) -> Result<Vec<f64>, String> {
        let Drainage { d, m, f, bed } = net;
        let (d, m, bed_height) = (*d, &*m, &**bed);
        let mut losses = vec![0.; m.points.len()];
        if c.lakes == 0. {
            return Ok(losses);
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
            let hollow = Hollow {
                cells: &cells,
                member: &member,
            };
            if let Some(fill) = Fill::of(c, Era::TODAY, m, f, inflow, &hollow) {
                // The wetter past filled the hollow higher, through the same drainage the
                // lake below then closes.
                let wet = pluvial.and_then(|era| Fill::of(c, era, m, f, inflow, &hollow));
                if let Some(lip) = (!fill.closed).then_some(fill.lip) {
                    losses[lip] += fill.evaporation;
                }
                self.lake(d, m, f, &fill, bed_height)?;
                if let Some(wet) = wet {
                    self.pluvial(d, m, &fill, &wet, bed_height)?;
                }
            }
            for &i in &cells {
                member.clear(i);
            }
        }
        Ok(losses)
    }
    /// Realize the lake a filled depression holds.
    /// What the pluvial left where its lake stood higher than today's: the dry bed it
    /// covered and the shoreline it drew.
    fn pluvial(
        &mut self,
        d: &Domain<'_>,
        m: &Mesh,
        today: &Fill<'_>,
        wet: &Fill<'_>,
        bed_height: &CoastDistance<'_>,
    ) -> Result<(), String> {
        let higher = wet.level > today.level + PLUVIAL_RISE_M || today.flooded.is_empty();
        if wet.flooded.is_empty() || !higher {
            return Ok(());
        }
        let Some(old) = m.lake_outline(d, &wet.flooded, wet.level, bed_height)? else {
            return Ok(());
        };
        let k = d.kernel;
        let lake = d.id("lake", today.bed);
        let bed = match self.lakes.iter().find(|w| w.id == lake) {
            Some(w) => k.overlay(&old, &w.geometry, atlas_map::spatial::Overlay::Difference)?,
            None => Some(old.clone()),
        };
        if let Some(bed) = bed.and_then(atlas_map::regions::polygon) {
            self.landforms.push(HydroFeature::new(
                d.id("pluvial lake bed", today.bed),
                "geology",
                "pluvial-lake-bed",
                bed,
                lake,
            ));
        }
        if let Some(shore) = k.boundary(&old)? {
            self.landforms.push(HydroFeature::new(
                d.id("old shoreline", today.bed),
                "geology",
                "old-shoreline",
                shore,
                lake,
            ));
        }
        Ok(())
    }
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
            ..
        } = fill;
        let rain = m.sites[bed].climate.rainfall_mm_year;
        let id = d.id("lake", bed);
        if flooded.is_empty() {
            // A hollow its water never fills: rivers end in it and dry away, leaving a
            // salt pan where the climate is dry.
            let end = Outlet {
                id,
                kind: OutletKind::ClosedBasin,
                position: m.points[bed],
            };
            if rain < 400. {
                let pan: Vec<usize> = (0..m.sites.len())
                    .filter(|&i| member.has(i))
                    .filter(|&i| {
                        m.sites[i].height
                            <= m.sites[bed].height + (level - m.sites[bed].height).max(1.)
                    })
                    .collect();
                if let Some(geometry) =
                    m.lake_outline(d, &pan, m.sites[bed].height + 1., bed_height)?
                {
                    self.landforms.push(HydroFeature::new(
                        d.id("salt-pan", bed),
                        "geology",
                        "salt-pan",
                        geometry,
                        id,
                    ));
                }
            }
            f.close_basin(m, bed, member, end);
            return Ok(());
        }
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
                saline: closed,
                crater: m.sites[bed].crater,
            });
            if closed {
                f.close_basin(m, bed, member, end);
            }
        }
        Ok(())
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
    /// Its water evaporates before rising to its lip, so it never drains.
    closed: bool,
    /// The cells under water; none where the hollow stays dry.
    flooded: Vec<usize>,
    /// Water the lake's surface loses each second, in cubic metres.
    evaporation: f64,
}
/// Water open water loses in a year, in metres: evaporation rising with warmth, less the
/// rain falling on it, and seepage into its bed; `closure` makes basins hold or lose more.
/// Metres the pluvial lake must stand above today's for its shore to show.
const PLUVIAL_RISE_M: f64 = 2.;
/// The climate a basin fills under: today's, or a past episode's.
#[derive(Clone, Copy)]
pub(super) struct Era {
    /// Rain as a share of today's.
    rain: f64,
    /// Degrees colder than today.
    cooling_c: f64,
}
impl Era {
    const TODAY: Self = Self {
        rain: 1.,
        cooling_c: 0.,
    };
    fn of(e: &crate::past::Episode) -> Self {
        Self {
            rain: e.rain,
            cooling_c: e.summer_cooling_c,
        }
    }
}
/// A hollow's stations, as a list and as a set.
struct Hollow<'a> {
    cells: &'a [usize],
    member: &'a BitSet,
}
fn open_water_loss(s: &Site, closure: f64, era: Era) -> f64 {
    let t = s.climate;
    let evaporation = (t.temperature_c - era.cooling_c + 10.).max(0.) * 45.;
    let net = (evaporation - t.rainfall_mm_year * era.rain).max(0.) / 1000.;
    (net + 0.05 * s.permeability) * (0.6 + 1.2 * closure)
}
impl<'a> Fill<'a> {
    /// How a hollow fills from the water its catchment brings: lowest ground first,
    /// until what the open water loses matches what arrives. Full to its lip, it spills
    /// on; short of it, it is a closed lake; if even its lowest ground loses more than
    /// arrives, it stays dry and its rivers end there.
    fn of(
        c: &WaterControls,
        era: Era,
        m: &Mesh,
        f: &Watershed,
        inflow: &Runoff,
        hollow: &Hollow<'a>,
    ) -> Option<Self> {
        let (cells, member) = (hollow.cells, hollow.member);
        let bed = *cells
            .iter()
            .min_by(|&&a, &&b| m.sites[a].height.total_cmp(&m.sites[b].height))?;
        let lip = cells
            .iter()
            .copied()
            .filter(|&i| f.toward[i].is_some_and(|j| !member.has(j)))
            .min_by(|&a, &b| f.spill[a].total_cmp(&f.spill[b]))?;
        // All the water gathered in the hollow passes the cell it would leave by; in a
        // wetter era more of it, runoff rising faster than rain.
        let arriving = cells.iter().map(|&i| inflow.runoff[i]).fold(0., f64::max)
            * SECONDS_YEAR
            * era.rain.powf(1.5);
        let mut floor: Vec<usize> = cells.to_vec();
        floor.sort_by(|&a, &b| m.sites[a].height.total_cmp(&m.sites[b].height));
        let mut lost = 0.;
        let mut flooded = vec![];
        for &i in &floor {
            let loss = m.area() * open_water_loss(&m.sites[i], c.closure, era);
            if lost + loss > arriving {
                break;
            }
            lost += loss;
            flooded.push(i);
        }
        let closed = flooded.len() < floor.len();
        let level = if closed {
            // The shore lies between the last ground under water and the first above it.
            let above = m.sites[floor[flooded.len()]].height;
            flooded
                .last()
                .map_or(m.sites[bed].height, |&i| 0.5 * (m.sites[i].height + above))
        } else {
            f.spill[lip]
        };
        Some(Self {
            member,
            bed,
            lip,
            level,
            closed,
            flooded,
            evaporation: lost / SECONDS_YEAR,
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
    /// Gather runoff and catchment down the drainage; `losses` is water a station gives
    /// up before passing the rest on (an open lake's evaporation at its outlet).
    fn accumulate(
        &self,
        d: &Domain<'_>,
        m: &Mesh,
        ice: &IceGeography,
        losses: &[f64],
    ) -> Result<Runoff, String> {
        let f = self;
        let n = m.points.len();
        let mut area = vec![0.; n];
        let mut runoff = vec![0.; n];
        let mut donors = vec![0usize; n];
        for i in (0..n).filter(|&i| m.active.has(i) && m.sites[i].coast >= 0.) {
            area[i] = m.area();
            runoff[i] = station_yield(m, i);
            if let Some(j) = f.toward[i] {
                donors[j] += 1;
            }
        }
        add_meltwater(d, m, ice, &mut runoff)?;
        let mut queue: CellQueue = (0..n)
            .filter(|&i| m.active.has(i) && donors[i] == 0 && m.sites[i].coast >= 0.)
            .map(|i| i as u32)
            .collect();
        let mut order = Vec::new();
        while let Some(q) = queue.pop_front() {
            let i = q as usize;
            order.push(i);
            let lake = losses.get(i).copied().unwrap_or(0.);
            runoff[i] = (runoff[i] - lake).max(0.);
            runoff[i] = (runoff[i] - bed_loss(d, &m.sites[i], runoff[i])).max(0.);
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
        c: &WaterControls,
        net: &Drainage<'_, '_>,
        water: Runoff,
        seed: u64,
    ) -> Result<(), String> {
        let channels = Channels::select(net, c, &water);
        // Each course rises where no river flows in and runs down its main line to the
        // sea, a lake or where it joins a larger river.
        let mut drafts = vec![];
        for &head in &water.order {
            if channels.active.has(head) && channels.donors[head] == 0 {
                drafts.extend(draft_course(net, c, &channels, &water, head)?);
            }
        }
        self.draw_courses(net.d, seed, drafts)
    }
}
/// The stations that carry a river, how many rivers flow into each, which inflow
/// continues a river's course at a junction, and the outlet each station drains to.
struct Channels {
    active: BitSet,
    donors: Vec<usize>,
    main: Vec<Option<usize>>,
    ends: Vec<Option<usize>>,
}
impl Channels {
    fn select(net: &Drainage<'_, '_>, c: &WaterControls, water: &Runoff) -> Self {
        let Drainage { m, f, .. } = net;
        let n = m.points.len();
        let mut donors = vec![0usize; n];
        let mut ends = vec![None; n];
        let mut active = BitSet::new(n);
        let mut main = vec![None::<usize>; n];
        // A course rises once it gathers what a couple of stations of wet ground yield, so
        // wet country is laced with rivers and dry country holds few.
        let minimum = m.area() * (0.5 + (1. - c.density).powi(2) * 6.) * 0.45 / SECONDS_YEAR;
        for &i in water.order.iter().rev() {
            ends[i] = f.toward[i]
                .and_then(|j| ends[j])
                .or_else(|| f.drains[i].as_ref().map(|_| i));
            let flows = f.toward[i].filter(|_| {
                ends[i].is_some() && water.runoff[i] >= minimum && m.sites[i].coast >= 0.
            });
            if let Some(j) = flows {
                active.add(i);
                donors[j] += 1;
            }
        }
        for &i in &water.order {
            if let Some(j) = f.toward[i].filter(|_| active.has(i)) {
                if main[j].is_none_or(|k| water.runoff[k] < water.runoff[i]) {
                    main[j] = Some(i);
                }
            }
        }
        Self {
            active,
            donors,
            main,
            ends,
        }
    }
}
/// A course drafted from its source `head`: the reach it publishes, its stations, and
/// the source of the larger river it joins, if it joins one.
type CourseDraft = (Reach, Vec<Point>, Option<usize>);
/// Follow a course down its main line from `head` to the sea, a lake, the larger river
/// it joins, or the station where its water runs out in the ground.
fn draft_course(
    net: &Drainage<'_, '_>,
    c: &WaterControls,
    ch: &Channels,
    water: &Runoff,
    head: usize,
) -> Result<Option<CourseDraft>, String> {
    let Drainage { d, m, f, .. } = net;
    let d = *d;
    let (mut path, mut i, last) = f.course(m, head, &ch.main, &ch.active);
    let end = ch.ends[head].ok_or("Channel lacks an outlet")?;
    let drain = f.drains[end].as_ref().ok_or("Missing drainage endpoint")?;
    let mut outlet = drain.outlet.clone();
    // A course whose water runs out in the ground before it reaches anything ends dry
    // at its last flowing station.
    let withered = !ch.active.has(i) && i != end;
    if withered {
        path.pop();
        i = last;
    }
    let (downstream, joins) = if withered {
        outlet = Outlet {
            id: d.id("dry-end", i),
            kind: OutletKind::ClosedBasin,
            position: m.points[i],
        };
        (None, None)
    } else if i == end {
        if path.last() != Some(&drain.contact) {
            path.push(drain.contact);
        }
        (drain.joins, None)
    } else {
        let stem = upstream_source(i, &ch.main);
        (Some(d.id("river", stem)), Some(stem))
    };
    if path.len() < 2 {
        return Ok(None);
    }
    // The course's own water is what it carries at its last station; the station it ends
    // on belongs to the river or outlet it reaches, which gathers other water too.
    let q = water.runoff[last];
    let catchment = water.area[last];
    let start_stage = f.spill[head];
    let to_sea = i == end
        && drain.joins.is_none()
        && matches!(drain.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea);
    let end_stage = if to_sea {
        0.
    } else {
        f.spill[i].min(start_stage)
    };
    let stations = m.unwrapped(d, &path);
    let run: f64 = stations
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let reach = Reach {
        id: d.id("river", head),
        pinned: false,
        downstream,
        outlet,
        geometry: trace(&stations),
        contributing_area_m2: catchment,
        runoff_m3_s: q,
        perennial: (q / catchment.max(1.)) * SECONDS_YEAR > 0.25 * (1. - c.permanence),
        width_m: (3.2 * q.powf(0.46)).max(0.25),
        depth_m: (0.32 * q.powf(0.31)).max(0.08),
        stages_m: [start_stage, end_stage],
        slope: ((start_stage - end_stage) / run.max(0.1)).max(0.),
        metric: false,
    };
    Ok(Some((reach, stations, joins)))
}
/// Land at the edge of a crop, where water may leave by ground the crop does not show.
fn open_edge(m: &Mesh, i: usize) -> bool {
    m.active.has(i) && m.sites[i].coast >= 0. && (m.edge(i) || m.neighbors(i).count() < 8)
}
/// The cost of the way from one station to the next: its length, several times over
/// where the ground between is hard going rather than an open corridor.
fn corridor_step(
    d: &Domain<'_>,
    m: &Mesh,
    corridors: &crate::chance::Noise,
    [i, j]: [usize; 2],
) -> f64 {
    let mut dx = m.points[j][0] - m.points[i][0];
    if m.wrap {
        let w = d.bounds.2 - d.bounds.0;
        dx -= (dx / w).round() * w;
    }
    let step = dx.hypot(m.points[j][1] - m.points[i][1]);
    let mid = [
        m.points[i][0] + dx * 0.5,
        (m.points[i][1] + m.points[j][1]) * 0.5,
    ];
    let ground = corridors.unit(mid);
    let resistance = if ground < OPEN_CORRIDORS {
        1.
    } else {
        4. + 10. * (ground - OPEN_CORRIDORS) / (1. - OPEN_CORRIDORS)
    };
    step * resistance
}
/// Cubic metres a second a station's ground yields to its streams: rain less what the
/// land evaporates, less what soaks into permeable rock.
fn station_yield(m: &Mesh, i: usize) -> f64 {
    let s = m.sites[i];
    let evap = (s.climate.temperature_c + 8.).max(0.) * 11.;
    m.area() * (s.climate.rainfall_mm_year - evap).max(s.climate.rainfall_mm_year * 0.06) / 1000.
        * (1. - 0.66 * s.permeability)
        / SECONDS_YEAR
}
/// Cubic metres a second a river of `q` leaks through its bed crossing a station: where
/// the ground is permeable and dry, more the wider it is, so rivers shrink through
/// deserts and can die before the sea.
fn bed_loss(d: &Domain<'_>, s: &Site, q: f64) -> f64 {
    let dryness = (1. - s.climate.rainfall_mm_year / 600.).clamp(0., 1.);
    BED_SEEPAGE * s.permeability * dryness * 4.7 * q.sqrt() * d.spacing
}
/// Glacier meltwater joins the station nearest each terminus.
fn add_meltwater(
    d: &Domain<'_>,
    m: &Mesh,
    ice: &IceGeography,
    runoff: &mut [f64],
) -> Result<(), String> {
    if ice.meltwater.is_empty() {
        return Ok(());
    }
    let index = d
        .kernel
        .index(&m.points.iter().copied().map(point).collect::<Vec<_>>())?;
    for melt in &ice.meltwater {
        if let Some(i) = index.nearest(Position::XY(melt.point))? {
            runoff[i] += melt.volume_m3_year / SECONDS_YEAR;
        }
    }
    Ok(())
}
/// The source of the river a station's main line descends from.
fn upstream_source(mut i: usize, main: &[Option<usize>]) -> usize {
    while let Some(up) = main[i] {
        i = up;
    }
    i
}
impl WaterNetwork {
    /// Draw each course winding, larger rivers before the tributaries that join them so
    /// a tributary ends on its river's drawn line.
    fn draw_courses(
        &mut self,
        d: &Domain<'_>,
        seed: u64,
        drafts: Vec<(Reach, Vec<Point>, Option<usize>)>,
    ) -> Result<(), String> {
        let bends = crate::chance::Noise::new(
            crate::chance::Chance::for_seed(seed, "river bends"),
            d.spacing * 3.,
            5,
        );
        let at: BTreeMap<Id, usize> = drafts
            .iter()
            .enumerate()
            .map(|(k, (r, _, _))| (r.id, k))
            .collect();
        let parent = |k: usize| {
            drafts[k]
                .2
                .and_then(|stem| at.get(&d.id("river", stem)).copied())
        };
        let depth = |mut k: usize| {
            let mut n = 0;
            while let Some(p) = parent(k) {
                k = p;
                n += 1;
                if n > drafts.len() {
                    break;
                }
            }
            n
        };
        let mut sequence: Vec<usize> = (0..drafts.len()).collect();
        sequence.sort_by_key(|&k| depth(k));
        let mut drawn: Vec<Option<Vec<Point>>> = vec![None; drafts.len()];
        for k in sequence {
            let (reach, stations, _) = &drafts[k];
            let mut stations = stations.clone();
            if let Some(line) = parent(k).and_then(|p| drawn[p].as_ref()) {
                // The river may be drawn on the far side of a wrapping world's seam: meet
                // the copy of it beside this course's end.
                let end = *stations.last().unwrap();
                let beside = |p: &Point| {
                    let dx = d.wrap.map_or(p[0] - end[0], |w| {
                        let dx = p[0] - end[0];
                        dx - (dx / w).round() * w
                    });
                    [end[0] + dx, p[1]]
                };
                if let Some(near) = line.iter().map(beside).min_by(|a, b| {
                    let dist = |p: &Point| (p[0] - end[0]).hypot(p[1] - end[1]);
                    dist(a).total_cmp(&dist(b))
                }) {
                    *stations.last_mut().unwrap() = near;
                }
            }
            let course = winding(d, &stations, reach.slope, &bends);
            if let Some(geometry) = d.clip(&trace(&course))? {
                self.reaches.push(Reach {
                    geometry,
                    ..reach.clone()
                });
                self.twigs(d, seed, reach, &course)?;
            }
            drawn[k] = Some(course);
        }
        Ok(())
    }
}
impl WaterNetwork {
    /// The streams too small for the drainage stations: fractal trees grown up the
    /// valley sides from a course, as many to a kilometre as its catchment is wet, each
    /// wandering and forking once or twice, and kept only where it climbs real ground.
    fn twigs(
        &mut self,
        d: &Domain<'_>,
        seed: u64,
        reach: &Reach,
        course: &[Point],
    ) -> Result<(), String> {
        // Water the catchment yields, in metres a year: wet country is laced with streams.
        let yield_m = reach.runoff_m3_s * SECONDS_YEAR / reach.contributing_area_m2.max(1.);
        let density = (yield_m / 0.5).clamp(0., 1.);
        if density <= 0. || course.len() < 3 {
            return Ok(());
        }
        let draw = crate::chance::Chance::for_seed(seed, "dendrites").about(&reach.id.to_bytes());
        // Streams bend at their own, finer scale than the rivers they feed.
        let bends = crate::chance::Noise::new(
            crate::chance::Chance::for_seed(seed, "stream bends"),
            d.spacing * 0.4,
            3,
        );
        let every = (d.spacing / 4.).max(1.);
        let mut since = 0.;
        let mut n = 0;
        for k in 1..course.len() - 1 {
            since += (course[k][0] - course[k - 1][0]).hypot(course[k][1] - course[k - 1][1]);
            if since < every {
                continue;
            }
            since = 0.;
            n += 1;
            let key = [n as f64, 0.];
            if !draw.happens(key, 0.85 * density) {
                continue;
            }
            // Up the valley: back toward the course's source, turned off to one side.
            let up = [
                course[k - 1][0] - course[k][0],
                course[k - 1][1] - course[k][1],
            ];
            let side = if draw.happens([n as f64, 1.], 0.5) {
                1.
            } else {
                -1.
            };
            let turn = side * draw.between([n as f64, 2.], [0.6, 1.25]);
            let length =
                d.spacing * draw.between([n as f64, 3.], [0.2, 0.75]) * (0.5 + 0.5 * density);
            let mut branches = vec![];
            let stem = Branch {
                start: course[k],
                heading: up[1].atan2(up[0]) + turn,
                length,
                forks: 3,
            };
            stem.grow(draw.nth(n), &bends, &mut branches);
            let base = (d.sample)(course[k])?.height;
            for (b, branch) in branches.into_iter().enumerate() {
                let tip = *branch.last().unwrap();
                let site = (d.sample)(tip)?;
                if site.coast < 0. || site.height <= base {
                    continue;
                }
                // Streams flow from their tip down to the course they join.
                let mut line = branch;
                line.reverse();
                if let Some(g) = d.clip(&trace(&line))? {
                    let id = Id::v5(reach.id, format!("stream {n} {b}").as_bytes());
                    let mut f = HydroFeature::new(id, "rivers", "stream", g, reach.id);
                    f.attributes
                        .insert("joins".into(), serde_json::json!(reach.id));
                    self.landforms.push(f);
                }
            }
        }
        Ok(())
    }
}
/// One branch of a stream tree: where it leaves its parent, the way it heads, how far it
/// runs and how many more times it may fork.
struct Branch {
    start: Point,
    heading: f64,
    length: f64,
    forks: u32,
}
impl Branch {
    /// Grow the branch, wandering with the noise field as it goes and forking part way
    /// along while it has forks left.
    fn grow(
        self,
        draw: crate::chance::Chance,
        bends: &crate::chance::Noise,
        out: &mut Vec<Vec<Point>>,
    ) {
        let steps = 10;
        let step = self.length / steps as f64;
        let mut heading = self.heading;
        let mut line = vec![self.start];
        let fork_at = (steps as f64 * draw.between([0., 7.], [0.35, 0.7])) as usize;
        for s in 1..=steps {
            let p = *line.last().unwrap();
            heading += bends.signed(p) * 0.6;
            line.push([p[0] + heading.cos() * step, p[1] + heading.sin() * step]);
            if s == fork_at && self.forks > 0 && draw.happens([s as f64, 8.], 0.75) {
                let side = if draw.happens([s as f64, 9.], 0.5) {
                    1.
                } else {
                    -1.
                };
                Branch {
                    start: *line.last().unwrap(),
                    heading: heading + side * draw.between([s as f64, 10.], [0.5, 1.0]),
                    length: self.length * draw.between([s as f64, 11.], [0.4, 0.65]),
                    forks: self.forks - 1,
                }
                .grow(draw.nth(s as i32 + 17), bends, out);
            }
        }
        out.push(line);
    }
}
/// A course between stations: rounded into a curve, then bent sideways by noise along
/// its length at every scale from a few stations down to a sixth of one, as a valley
/// wanders through its ground. Steep courses run straighter. Its ends stay put so it
/// still meets its river, lake or sea.
fn winding(
    d: &Domain<'_>,
    stations: &[Point],
    slope: f64,
    bends: &crate::chance::Noise,
) -> Vec<Point> {
    let mut pts = stations.to_vec();
    for _ in 0..3 {
        if pts.len() < 3 {
            break;
        }
        let mut next = vec![pts[0]];
        for w in pts.windows(2) {
            let [a, b] = [w[0], w[1]];
            next.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
            next.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
        }
        next.push(*pts.last().unwrap());
        pts = next;
    }
    let step = d.spacing / 6.;
    let mut fine = vec![pts[0]];
    for w in pts.windows(2) {
        let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let parts = (len / step).ceil().max(1.) as usize;
        for s in 1..=parts {
            let t = s as f64 / parts as f64;
            fine.push([
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
            ]);
        }
    }
    let mut along = vec![0.; fine.len()];
    for k in 1..fine.len() {
        along[k] = along[k - 1] + (fine[k][0] - fine[k - 1][0]).hypot(fine[k][1] - fine[k - 1][1]);
    }
    let total = *along.last().unwrap();
    let swing = d.spacing * 0.35 * (1. - slope / 0.01).clamp(0.35, 1.);
    let fade = d.spacing * 1.5;
    let mut out = fine.clone();
    for k in 1..fine.len().saturating_sub(1) {
        let [a, b] = [fine[k - 1], fine[k + 1]];
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
        let normal = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
        let edge = (along[k].min(total - along[k]) / fade).clamp(0., 1.);
        let ease = edge * edge * (3. - 2. * edge);
        let shift = bends.signed(fine[k]) * swing * ease;
        out[k] = [
            fine[k][0] + normal[0] * shift,
            fine[k][1] + normal[1] * shift,
        ];
    }
    out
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
    /// A course from its source down its main line, ending at its outlet or at the
    /// station where it joins a river carrying more water.
    fn course(
        &self,
        m: &Mesh,
        head: usize,
        main: &[Option<usize>],
        active: &BitSet,
    ) -> (Vec<Point>, usize, usize) {
        let mut path = vec![m.points[head]];
        let mut i = head;
        while let Some(j) = self.toward[i] {
            path.push(m.points[j]);
            if !active.has(j) || main[j] != Some(i) {
                return (path, j, i);
            }
            i = j;
        }
        (path, i, i)
    }
    fn route(
        d: &Domain<'_>,
        m: &Mesh,
        seed: u64,
        parent: &[Reach],
        lakes: &[Lake],
    ) -> Result<Self, String> {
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
            rank: vec![u32::MAX; n],
        };
        let corridors = crate::chance::Noise::new(
            crate::chance::Chance::for_seed(seed, "drainage corridors"),
            d.spacing * 6.,
            4,
        );
        watershed.flood(d, m, &corridors, &mut distance, &mut queue);
        watershed.capture(d, m, seed);
        Ok(watershed)
    }
    /// Choose each station's downstream neighbour among those the flood reached before
    /// it and no higher on the filled surface: drawn by fall, and toward neighbours that
    /// already gather much water, so streams converge into trunks as water captures
    /// water, rather than running in parallel to the sea.
    fn capture(&mut self, d: &Domain<'_>, m: &Mesh, seed: u64) {
        let n = m.points.len();
        let mut by_rank: Vec<usize> = (0..n).filter(|&i| self.rank[i] != u32::MAX).collect();
        by_rank.sort_unstable_by_key(|&i| std::cmp::Reverse(self.rank[i]));
        let mut cells = vec![0f64; n];
        for &i in &by_rank {
            cells[i] += 1.;
            if let Some(j) = self.toward[i] {
                cells[j] += cells[i];
            }
        }
        let draw = crate::chance::Chance::for_seed(seed, "stream capture");
        let width = d.bounds.2 - d.bounds.0;
        for &i in &by_rank {
            if self.toward[i].is_none() {
                continue;
            }
            let here = m.sites[i].height;
            let options = m.neighbors(i).filter(|&j| {
                self.rank[j] < self.rank[i]
                    && self.spill[j] <= self.spill[i]
                    && m.sites[j].coast >= 0.
            });
            let score = |&j: &usize| {
                let mut dx = m.points[j][0] - m.points[i][0];
                if m.wrap {
                    dx -= (dx / width).round() * width;
                }
                let step = dx.hypot(m.points[j][1] - m.points[i][1]).max(1.);
                let fall = (self.spill[i] - self.spill[j] + (here - m.sites[j].height).max(0.))
                    / step
                    / SLOPE_UNIT;
                (fall.min(4.) + CAPTURE * (1. + cells[j]).log2()).exp()
            };
            if let Some(j) = draw.weighted(options, |&j| [i as f64, j as f64], score) {
                self.toward[i] = Some(j);
            }
        }
    }
    fn flood(
        &mut self,
        d: &Domain<'_>,
        m: &Mesh,
        corridors: &crate::chance::Noise,
        distance: &mut [f64],
        queue: &mut MultiKeyHeap<2>,
    ) {
        let n = m.points.len();
        let mut reached = 0;
        let Self {
            toward,
            drains,
            spill,
            rank,
        } = self;
        // Crops without an inherited outlet still have interior depression and saddle
        // elevations. Their perimeter supplies a spill test, never a published outlet.
        for unknown_edges in [false, true] {
            if unknown_edges {
                let edges: Vec<usize> = (0..n)
                    .filter(|&i| !spill[i].is_finite() && open_edge(m, i))
                    .collect();
                for i in edges {
                    spill[i] = m.sites[i].height;
                    distance[i] = 0.;
                    queue.push(i as u32, [spill[i], 0.]);
                }
            }
            // Minimax spill elevation first; across flats and filled hollows the cost of
            // the way through corridor ground decides, so routes wind instead of ruling
            // straight lines, without altering terrain.
            while let Some((q, [z, length])) = queue.pop() {
                let i = q as usize;
                if z != spill[i] || length != distance[i] {
                    continue;
                }
                if rank[i] == u32::MAX {
                    rank[i] = reached;
                    reached += 1;
                }
                for j in m
                    .neighbors(i)
                    .filter(|&j| drains[j].is_none() && m.sites[j].coast >= 0.)
                {
                    let candidate = z.max(m.sites[j].height);
                    let length = length + corridor_step(d, m, corridors, [i, j]);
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
#[cfg(test)]
#[path = "water_tests.rs"]
mod tests;
