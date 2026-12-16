use super::mesh::Mesh;
use super::*;
use crate::geography::Upstream;
use atlas_hpc::{BitSet, CellQueue, Direction, MultiKeyHeap};
#[path = "water_adaptive.rs"]
mod adaptive;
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
    /// The land rivers spread over, read once for every plain cut to it.
    dry_land: Option<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    scoured: BitSet,
}
impl<'d, 'a> Drainage<'d, 'a> {
    fn over(
        d: &'d Domain<'a>,
        ice: &'d IceGeography,
        seed: u64,
        water: &mut WaterNetwork,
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
        mask_drowned_stations(d, &mut m, ice)?;
        let bed: Box<dyn Fn(Point) -> Result<f64, String> + 'd> =
            Box::new(move |p| -> Result<f64, String> {
                let h = match &d.bed_height {
                    Some(h) => h(p)?,
                    None => (d.sample)(p)?.height,
                };
                Ok(h + shaped(p)?)
            });
        // Refine inherited parent reaches along actual valley floors BEFORE watershed routing
        // so regional/local tributaries terminate exactly on the terrain-hugging parent course.
        // Process trunks largest-first; check against all non-tributary siblings so no river
        // jumps across another, and only truncate against already-settled larger trunks.
        if d.detail != Detail::World {
            let refine_bends = crate::chance::Noise::new(
                crate::chance::Chance::for_seed(seed, "region river refine"),
                d.spacing * 1.4,
                3,
            );
            let mut refined_placed: Vec<(Id, Bounds, Geometry)> = water
                .reaches
                .iter()
                .map(|r| Ok((r.id, d.kernel.bounds(&r.geometry)?, r.geometry.clone())))
                .collect::<Result<_, String>>()?;
            let mut order: Vec<usize> = (0..water.reaches.len()).collect();
            order.sort_by(|&a, &b| {
                water.reaches[b]
                    .runoff_m3_s
                    .total_cmp(&water.reaches[a].runoff_m3_s)
            });
            let mut settled_mask = vec![false; water.reaches.len()];
            for idx in order {
                let my_id = water.reaches[idx].id;
                let others: Vec<(Id, Bounds, Geometry)> = refined_placed
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| j != idx && !is_upstream_reach(&water.reaches, j, my_id))
                    .map(|(_, e)| e.clone())
                    .collect();
                let settled_only: Vec<(Id, Bounds, Geometry)> = refined_placed
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| {
                        settled_mask[j] && !is_upstream_reach(&water.reaches, j, my_id)
                    })
                    .map(|(_, e)| e.clone())
                    .collect();
                let geom = refine_parent_reach(
                    d,
                    &m,
                    &*bed,
                    &water.reaches[idx],
                    &refine_bends,
                    &others,
                    &settled_only,
                )?;
                let b = d.kernel.bounds(&geom)?;
                water.reaches[idx].geometry = geom.clone();
                refined_placed[idx] = (my_id, b, geom);
                settled_mask[idx] = true;
            }
        }
        let scoured = scoured_stations(&m, ice);
        // Re-contour inherited lakes onto the fine regional/local elevation surface before
        // watershed routing so shores hug elevation contours and tributaries meet them.
        if d.detail != Detail::World && !water.lakes.is_empty() {
            refine_parent_lakes(d, &m, &*bed, &mut water.lakes)?;
        }
        let f = Watershed::route(d, &m, seed, &water.reaches, &water.lakes)?;
        let dry_land = dry_land_outline(d, &m)?
            .map(|land| d.kernel.prepare_area(&land))
            .transpose()?;
        Ok(Self {
            d,
            m,
            f,
            bed,
            dry_land,
            scoured,
        })
    }
}
fn mask_drowned_stations(d: &Domain<'_>, m: &mut Mesh, ice: &IceGeography) -> Result<(), String> {
    let drowned: Vec<&Geometry> = ice
        .records
        .iter()
        .filter(|f| f.kind == "drowned-ground")
        .map(|f| &f.geometry)
        .collect();
    if drowned.is_empty() {
        return Ok(());
    }
    let land_ids: Vec<usize> = (0..m.sites.len())
        .filter(|&i| m.active.has(i) && m.sites[i].coast >= 0.)
        .collect();
    let probes: Vec<Position> = land_ids
        .iter()
        .map(|&i| Position::XY(m.points[i]))
        .collect();
    for shape in drowned {
        for (&i, covered) in land_ids.iter().zip(d.kernel.covers_points(shape, &probes)?) {
            if covered {
                m.sites[i].coast = -1.;
            }
        }
    }
    Ok(())
}
fn scoured_stations(m: &Mesh, ice: &IceGeography) -> BitSet {
    let mut scoured = BitSet::new(m.sites.len());
    let Some(r) = ice.reshaping.as_deref() else {
        return scoured;
    };
    for i in 0..m.sites.len() {
        if !m.active.has(i) {
            continue;
        }
        if r.grid.around(m.points[i]).is_some_and(|around| {
            around
                .into_iter()
                .any(|(idx, w)| w > 0.1 && r.texture[idx] == Texture::Scour)
        }) {
            scoured.add(i);
        }
    }
    scoured
}
fn dry_land_outline(d: &Domain<'_>, m: &Mesh) -> Result<Option<Geometry>, String> {
    let land_cells: Vec<usize> = (0..m.sites.len())
        .filter(|&i| m.active.has(i) && m.sites[i].coast >= 0.)
        .collect();
    if land_cells.is_empty() {
        return Ok(None);
    }
    m.field_outline(d, &land_cells, &|i| m.sites[i].coast, None)
}
/// Share of open ground where water crosses a flat or filled hollow easily; elsewhere
/// it finds the going several times harder, so routes wind along easy corridors.
const OPEN_CORRIDORS: f64 = 0.37;
/// How strongly a station's flow is drawn toward a neighbour that already gathers water,
/// per doubling of that neighbour's catchment in station cells.
const CAPTURE: f64 = 0.75;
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
        let parent_reshaping = parent.and_then(|p| p.reshaping.clone());
        let mut water = Self::default();
        if let Some(p) = parent {
            water.capture(d, p)?;
        }
        let inherited = water.reaches.len();
        let mut net = Drainage::over(d, ice, seed, &mut water)?;
        // Water reaching each hollow decides whether it holds a lake, how full, and
        // what spills on; the rivers then carry what the lakes let pass.
        let inflow = net
            .f
            .accumulate(d, &net.m, ice, &[], &water.reaches[..inherited])?;
        let past = up.optional::<crate::past::WorldPast>()?;
        let pluvial = past
            .and_then(|p| p.episode(crate::past::EpisodeKind::Pluvial))
            .map(Era::of);
        let losses = water.basins(c, &mut net, &inflow, pluvial)?;
        let passed = net
            .f
            .accumulate(d, &net.m, ice, &losses, &water.reaches[..inherited])?;
        let (mut field, forms) = reshape::reshape(&net, c, &passed, seed)?;
        if d.detail == Detail::Metric {
            // On City/Ground maps, smooth vector ChannelBed earthworks carve creeks at full
            // raster resolution; zero out coarse watershed-grid elevation deltas so 100 m
            // watershed cells never stamp stair-step blocks onto the 4 m terrain raster.
            field.moved.fill(0.);
            field.relief.fill(0.);
            field.texture.fill(Texture::None);
        }
        water.reshaping = Some(std::sync::Arc::new(field));
        if d.detail != Detail::Metric {
            water.push_dedup_landforms(d, forms)?;
        }
        water.emit_channels(c, &net, ice, passed, seed)?;
        if d.detail != Detail::Metric {
            if let Some(past) = past {
                water.past_shores(d, &net.m, past)?;
            }
        }
        let dry_land = net.dry_land.take();
        water.pin_courses(d, c)?;
        water.realize_rivers(d, seed, declarations)?;
        adaptive::refine_network(d, ice, c, (seed, inherited), &mut water)?;
        if let Some(pr) = parent_reshaping.as_deref() {
            if let Some(local_field) = water.reshaping.take() {
                water.reshaping = Some(std::sync::Arc::new(Reshaping::compose_over(
                    pr,
                    std::sync::Arc::unwrap_or_clone(local_field),
                )));
            }
        }
        let before_twigs = water.reaches.len();
        if d.adaptive > 1 && d.detail != Detail::Metric {
            for i in inherited..before_twigs {
                if !water.reaches[i].pinned {
                    let reach = water.reaches[i].clone();
                    for raw in crate::spatial::trace_paths(&reach.geometry) {
                        let pts: Vec<Point> = raw.into_iter().map(xy).collect();
                        water.twigs(d, seed, &reach, &pts)?;
                    }
                }
            }
        }
        water.resolve_waterfalls_and_rapids(d, ice, c, seed)?;
        for i in 0..water.reaches.len() {
            if i >= inherited || d.detail == Detail::Metric {
                water.reach_forms(d, c, i, dry_land.as_deref())?;
            }
        }
        water.resolve_mouths_lakes_and_karst(d, ice, c, seed, parent)?;
        for requirement in &c.requirements {
            if !water.satisfies(d.kernel, requirement)? {
                return Err(format!("Unmet water requirement: {requirement:?}"));
            }
        }
        Ok(water)
    }
    /// Append newly carved/deposited water landforms while skipping duplicates already
    /// covered by an inherited parent landform of the same kind.
    fn push_dedup_landforms(
        &mut self,
        d: &Domain<'_>,
        forms: Vec<HydroFeature>,
    ) -> Result<(), String> {
        if d.detail == Detail::World || self.landforms.is_empty() {
            self.landforms.extend(forms);
            return Ok(());
        }
        let mut by_kind: BTreeMap<&str, Vec<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>> =
            BTreeMap::new();
        for f in &self.landforms {
            if matches!(
                f.geometry,
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
            ) {
                by_kind
                    .entry(f.kind.as_str())
                    .or_default()
                    .push(d.kernel.prepare_area(&f.geometry)?);
            }
        }
        let mut keep = Vec::with_capacity(forms.len());
        for f in forms {
            let dup = if let Some(masks) = by_kind.get(f.kind.as_str()) {
                let mut covered = false;
                for m in masks {
                    if m.covers(&f.geometry)? {
                        covered = true;
                        break;
                    }
                }
                covered
            } else {
                false
            };
            if !dup {
                keep.push(f);
            }
        }
        self.landforms.extend(keep);
        Ok(())
    }
    pub(super) fn capture(&mut self, d: &Domain<'_>, p: &Self) -> Result<(), String> {
        // A region stands on ground its world's water already reshaped; crop to this window.
        let window = crate::store::ledger::refinement_slice_bounds(d.bounds);
        self.reshaping = p
            .reshaping
            .as_deref()
            .map(|r| std::sync::Arc::new(r.cropped(window)));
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
        self.cascades = p.cascades.scoped(d.bounds);
        *self.lake_subjects = p.lake_subjects.scoped(d.bounds);
        *self.mouths = p.mouths.scoped(d.bounds);
        *self.karst = p.karst.scoped(d.bounds);
        for f in &p.landforms {
            // Reach-derived channel surfaces and floodplains are regenerated along the child's
            // thalweg-aligned courses rather than carried as coarse unaligned parent strips.
            if matches!(f.kind.as_str(), "channel-surface" | "floodplain") {
                continue;
            }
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
        let Drainage {
            d,
            m,
            f,
            bed,
            scoured,
            ..
        } = net;
        let (d, m, bed_height) = (*d, &*m, &**bed);
        let mut losses = vec![0.; m.points.len()];
        if c.lakes == 0. {
            return Ok(losses);
        }
        // Scale minimum hollow depth with scale and landform origin so terrain noise
        // dimples do not fragment continental trunks or scatter Region lake confetti.
        // Craters always keep the fine threshold.
        let fine_depth = 0.4 + (1. - c.lakes) * 2.;
        let min_depth = plain_min_depth(d, c, fine_depth);
        let labels: Vec<_> = m
            .sites
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let depth_req =
                    hollow_depth_req(d, c, fine_depth, min_depth, s.crater, scoured.has(i));
                u8::from(
                    m.active.has(i)
                        && s.coast >= 0.
                        && f.spill[i].is_finite()
                        && f.spill[i] - s.height > depth_req,
                )
            })
            .collect();
        let mut member = BitSet::new(m.sites.len());
        for (_, cells) in m.groups(&labels) {
            if skip_micro_hollow(d, m, f, scoured, &cells) {
                continue;
            }
            for &i in &cells {
                member.add(i);
            }
            let hollow = Hollow {
                cells: &cells,
                member: &member,
            };
            if let Some(mut fill) = Fill::of(c, Era::TODAY, m, f, inflow, &hollow) {
                let wet = pluvial.and_then(|era| Fill::of(c, era, m, f, inflow, &hollow));
                if breach_open_basin(d, m, c, inflow, scoured, &mut fill) {
                    if let Some(lip) = (!fill.closed).then_some(fill.lip) {
                        losses[lip] += fill.evaporation;
                    }
                    self.lake(d, m, f, &fill, bed_height)?;
                    if let Some(wet) = wet {
                        self.pluvial(d, m, &fill, &wet, bed_height)?;
                    }
                } else {
                    self.drained_flat(d, m, &cells, &fill, bed_height)?;
                }
            }
            for &i in &cells {
                member.clear(i);
            }
        }
        Ok(losses)
    }
    fn drained_flat(
        &mut self,
        d: &Domain<'_>,
        m: &Mesh,
        cells: &[usize],
        fill: &Fill<'_>,
        bed_height: &CoastDistance<'_>,
    ) -> Result<(), String> {
        if cells.len() < 3 {
            return Ok(());
        }
        if let Some(flat) = m.lake_outline(d, cells, fill.level, bed_height)? {
            self.landforms.push(HydroFeature::new(
                d.id("drained basin", fill.bed),
                "geology",
                "lake-flat",
                flat,
                d.id("lake", fill.bed),
            ));
        }
        Ok(())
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
                if d.detail != Detail::Region || pan.len() >= 2 {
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
                crater: fill.crater_basin,
            });
            if closed {
                f.close_basin(m, bed, member, end);
            }
        }
        Ok(())
    }
}
fn plain_min_depth(d: &Domain<'_>, c: &WaterControls, fine_depth: f64) -> f64 {
    if d.detail == Detail::Region {
        7.0 + (1. - c.lakes) * 10.0
    } else {
        let coarse = ((d.spacing - 15_000.) / 40_000.).clamp(0., 1.);
        fine_depth + coarse * (4. + (1. - c.lakes) * 6.)
    }
}

fn hollow_depth_req(
    d: &Domain<'_>,
    c: &WaterControls,
    fine_depth: f64,
    min_depth: f64,
    crater: bool,
    scoured: bool,
) -> f64 {
    if crater {
        fine_depth
    } else if scoured {
        if d.detail == Detail::Region {
            6.0 + (1. - c.lakes) * 8.0
        } else if d.spacing >= 20_000. {
            4.5 + (1. - c.lakes) * 5.0
        } else {
            fine_depth
        }
    } else {
        min_depth
    }
}

fn crater_dominated(m: &Mesh, cells: &[usize]) -> bool {
    !cells.is_empty() && cells.iter().filter(|&&i| m.sites[i].crater).count() * 2 > cells.len()
}

fn skip_micro_hollow(
    d: &Domain<'_>,
    m: &Mesh,
    f: &Watershed,
    _scoured: &BitSet,
    cells: &[usize],
) -> bool {
    if crater_dominated(m, cells) {
        return false;
    }
    if d.detail == Detail::Region {
        if cells.len() >= 3 {
            return false;
        }
        let max_depth = cells
            .iter()
            .map(|&i| f.spill[i] - m.sites[i].height)
            .fold(0., f64::max);
        return max_depth < 18.;
    }
    cells.len() < 2 && d.spacing >= 20_000.
}

/// Outflow rivers incise the spillway sill of open exorheic basins over geological time,
/// and coastal or humid oversized closed hollows breach to the ocean instead of drowning
/// continents. Genuine arid endorheic basins stay closed, capped to a proportionate core.
fn breach_open_basin(
    d: &Domain<'_>,
    m: &Mesh,
    c: &WaterControls,
    inflow: &Runoff,
    scoured: &BitSet,
    fill: &mut Fill<'_>,
) -> bool {
    if fill.flooded.is_empty() || fill.crater_basin {
        return true;
    }
    if d.detail != Detail::Region && d.spacing < 20_000. {
        return true;
    }
    let max_cells = if d.detail == Detail::Region { 10 } else { 4 };
    // Never drain a sub-sea-level inland depression into an exposed ocean-colored pit:
    // keep a proportionate lake covering its deepest core so rivers stop at its shore.
    if m.sites[fill.bed].height <= 0. {
        return cap_closed_basin(m, c, max_cells, fill);
    }
    // Never let a broad coastal lowland right next to the ocean become a blocked mega-lake.
    let near_coast = fill
        .flooded
        .iter()
        .any(|&i| m.sites[i].coast < d.spacing * 2.0);
    if near_coast && fill.flooded.len() > 2 {
        return false;
    }
    if fill.closed {
        return cap_closed_basin(m, c, max_cells, fill);
    }
    let spill_q = (inflow.runoff[fill.lip] - fill.evaporation).max(0.);
    let rim_drop = (fill.level - m.sites[fill.bed].height).max(0.);
    let stream_cut = (25. + 95. * c.incision) * (spill_q / 100.).powf(0.45);
    let max_cut = rim_drop * (0.45 + 0.50 * c.incision);
    let incised = (fill.level - stream_cut.min(max_cut)).max(m.sites[fill.bed].height);
    // Humid overflowing tectonic troughs (such as parallel fold-belt grooves) incise a
    // water gap through their down-valley sill over geological time instead of filling
    // wall-to-wall; crater bowls, glacial scours, and closed arid basins remain intact.
    let humid_overflow = spill_q > fill.evaporation * 1.5 && spill_q >= 8.;
    if !scoured.has(fill.bed)
        && fill.flooded.len() >= 3
        && (stream_cut >= rim_drop * 0.55 || (humid_overflow && fill.flooded.len() >= 4))
    {
        return false;
    }
    fill.level = incised;
    fill.flooded.retain(|&i| m.sites[i].height < fill.level);
    if fill.flooded.len() > max_cells {
        return false;
    }
    if fill.flooded.is_empty()
        || (fill.flooded.len() < 2
            && !scoured.has(fill.bed)
            && fill.level - m.sites[fill.bed].height < 6.)
    {
        return false;
    }
    fill.evaporation = fill
        .flooded
        .iter()
        .map(|&i| m.area() * open_water_loss(&m.sites[i], c.closure, Era::TODAY))
        .sum::<f64>()
        / SECONDS_YEAR;
    true
}

fn cap_closed_basin(m: &Mesh, c: &WaterControls, max_cells: usize, fill: &mut Fill<'_>) -> bool {
    if fill.flooded.len() <= max_cells {
        return true;
    }
    // Humid continental basins breach into rivers rather than forming continent-swallowing
    // temperate closed seas; arid endorheic basins keep a proportionate deep core.
    if m.sites[fill.bed].climate.rainfall_mm_year > 350. {
        return false;
    }
    let mut allowed = BitSet::new(m.points.len());
    for &i in &fill.flooded {
        allowed.add(i);
    }
    if !allowed.has(fill.bed) {
        return false;
    }
    // Grow the capped core contiguously from `fill.bed` by lowest-height frontier so the
    // retained lake is always one connected topographic bowl rather than scattered cells.
    let mut kept = Vec::with_capacity(max_cells);
    let mut visited = BitSet::new(m.points.len());
    let mut frontier = vec![fill.bed];
    visited.add(fill.bed);
    while kept.len() < max_cells && !frontier.is_empty() {
        let best_pos = (0..frontier.len())
            .min_by(|&a, &b| {
                m.sites[frontier[a]]
                    .height
                    .total_cmp(&m.sites[frontier[b]].height)
            })
            .unwrap();
        let cell = frontier.swap_remove(best_pos);
        kept.push(cell);
        for nb in m.neighbors(cell) {
            if allowed.has(nb) && !visited.has(nb) {
                visited.add(nb);
                frontier.push(nb);
            }
        }
    }
    let top = kept
        .iter()
        .map(|&i| m.sites[i].height)
        .fold(f64::NEG_INFINITY, f64::max);
    let above = frontier
        .iter()
        .map(|&i| m.sites[i].height)
        .fold(f64::INFINITY, f64::min);
    if !above.is_finite() || above <= top || above - m.sites[fill.bed].height < 1.5 {
        return false;
    }
    fill.flooded = kept;
    fill.level = 0.5 * (top + above);
    fill.evaporation = fill
        .flooded
        .iter()
        .map(|&i| m.area() * open_water_loss(&m.sites[i], c.closure, Era::TODAY))
        .sum::<f64>()
        / SECONDS_YEAR;
    true
}

/// Re-contour inherited World lakes against the Region's fine terrain surface so coarse
/// World mesh chords resolve into true regional elevation contours (`bed == stage_m`).
fn refine_parent_lakes(
    d: &Domain<'_>,
    m: &Mesh,
    bed: &CoastDistance<'_>,
    lakes: &mut [Lake],
) -> Result<(), String> {
    for lake in lakes {
        refine_one_parent_lake(d, m, bed, lake)?;
    }
    Ok(())
}

fn refine_one_parent_lake(
    d: &Domain<'_>,
    m: &Mesh,
    bed: &CoastDistance<'_>,
    lake: &mut Lake,
) -> Result<(), String> {
    let k = d.kernel;
    let parent_area = k.area(&lake.geometry)?;
    if parent_area <= 0. {
        return Ok(());
    }
    let lb = k.bounds(&lake.geometry)?;
    let pad = d.spacing * 1.5;
    let reach = Bounds(lb.0 - pad, lb.1 - pad, lb.2 + pad, lb.3 + pad);
    let seeds = collect_lake_seeds(m, &*k.prepare_area(&lake.geometry)?, lb, lake.stage_m)?;
    if seeds.is_empty() {
        return Ok(());
    }
    let flooded = grow_lake_cells(m, seeds, reach, lake.stage_m);
    let Some(refined) = m.lake_outline(d, &flooded, lake.stage_m, bed)? else {
        return Ok(());
    };
    let clipped = match k.buffer(&lake.geometry, pad)? {
        Some(limit) => k
            .overlay(&refined, &limit, Overlay::Intersection)?
            .and_then(atlas_map::regions::polygon),
        None => Some(refined),
    };
    if let Some(geom) = clipped {
        if k.area(&geom)? >= parent_area * 0.1 {
            lake.geometry = geom;
        }
    }
    Ok(())
}

fn collect_lake_seeds(
    m: &Mesh,
    mask: &dyn atlas_map::spatial::AreaMask,
    lb: Bounds,
    stage_m: f64,
) -> Result<Vec<usize>, String> {
    let mut seeds = Vec::new();
    for i in 0..m.points.len() {
        if !m.active.has(i) || m.sites[i].coast < 0. || m.sites[i].height >= stage_m {
            continue;
        }
        let p = m.points[i];
        if contains(lb, p) && mask.covers(&point(p))? {
            seeds.push(i);
        }
    }
    Ok(seeds)
}

fn grow_lake_cells(m: &Mesh, mut stack: Vec<usize>, reach: Bounds, stage_m: f64) -> Vec<usize> {
    let mut flooded = Vec::new();
    let mut seen = BitSet::new(m.points.len());
    for &c in &stack {
        seen.add(c);
    }
    while let Some(c) = stack.pop() {
        flooded.push(c);
        for nb in m.neighbors(c) {
            if !seen.has(nb)
                && m.active.has(nb)
                && m.sites[nb].coast >= 0.
                && m.sites[nb].height < stage_m
                && contains(reach, m.points[nb])
            {
                seen.add(nb);
                stack.push(nb);
            }
        }
    }
    flooded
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
    /// True when the topographic depression itself is predominantly a crater/caldera bowl.
    crater_basin: bool,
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
    let evaporation = (t.temperature_c - era.cooling_c + 8.).max(1.) * 40.;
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
        // wetter/cooler pluvial era, nonlinear Turc-Pike runoff rises much faster than rain.
        let era_scale = if (era.rain - 1.).abs() > 1e-6 || era.cooling_c.abs() > 1e-6 {
            let s = m.sites[bed];
            let today_y = turc_pike_excess(s.climate.rainfall_mm_year, s.climate.temperature_c);
            let era_y = turc_pike_excess(
                s.climate.rainfall_mm_year * era.rain,
                s.climate.temperature_c - era.cooling_c,
            );
            (era_y / today_y.max(1.0)).clamp(era.rain.powf(1.5), 12.0)
        } else {
            1.0
        };
        let arriving =
            cells.iter().map(|&i| inflow.runoff[i]).fold(0., f64::max) * SECONDS_YEAR * era_scale;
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
            crater_basin: crater_dominated(m, cells),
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
    /// up before passing the rest on (an open lake's evaporation at its outlet), and
    /// `parent_reaches` injects inherited upstream trunk discharge along parent river
    /// corridors so gorges, floodplains, and deltas keep their real physical scale.
    fn accumulate(
        &self,
        d: &Domain<'_>,
        m: &Mesh,
        ice: &IceGeography,
        losses: &[f64],
        parent_reaches: &[Reach],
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
        if !parent_reaches.is_empty() {
            let by_id: BTreeMap<Id, (f64, f64)> = parent_reaches
                .iter()
                .map(|r| (r.id, (r.runoff_m3_s, r.contributing_area_m2)))
                .collect();
            for (i, drain) in f.drains.iter().enumerate() {
                if let Some((q, a)) = drain
                    .as_ref()
                    .and_then(|dr| dr.joins)
                    .and_then(|id| by_id.get(&id).copied())
                {
                    runoff[i] = runoff[i].max(q);
                    area[i] = area[i].max(a);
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
        ice: &IceGeography,
        water: Runoff,
        seed: u64,
    ) -> Result<(), String> {
        let channels = Channels::select(net, c, &self.lakes, ice, &water);
        // Each course rises where no river flows in and runs down its main line to the
        // sea, a lake or where it joins a larger river.
        let mut drafts = vec![];
        for &head in &water.order {
            if channels.active.has(head) && channels.donors[head] == 0 {
                drafts.extend(draft_course(net, c, &channels, &water, head)?);
            }
        }
        self.draw_courses(net, seed, drafts)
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
/// Local resistance to surface channelization at station `i`:
/// - Hard crystalline or porous/fractured rock (granite, basalt, karst) resists incision
///   and disperses rain as sheetwash or groundwater, whereas soft impermeable rock channels
///   readily.
/// - Convex divergent topography (volcanic cones, caldera flanks, domes) spreads water
///   radially instead of focusing it; concave valley troughs concentrate flow.
/// - Persistent point sources (crater-lake spills, glacier termini) bypass divergence
///   resistance and carve concentrated outflow channels.
fn channel_resistance(d: &Domain<'_>, m: &Mesh, i: usize, point_source: bool) -> f64 {
    if point_source {
        return 0.65;
    }
    let s = m.sites[i];
    let rock_res =
        (1.0 + 0.95 * (s.hardness - 0.5) + 1.15 * (s.permeability - 0.35)).clamp(0.45, 2.8);
    let mut sum_h = 0.;
    let mut count = 0usize;
    for j in m.neighbors(i) {
        if m.active.has(j) && m.sites[j].coast >= 0. {
            sum_h += m.sites[j].height;
            count += 1;
        }
    }
    let topo_res = if count >= 3 {
        let dh = s.height - sum_h / count as f64;
        let relief_scale = (d.spacing * 0.015).max(4.);
        if dh > 0. {
            1.0 + 2.2 * crate::spatial::smooth(dh / relief_scale)
        } else {
            1.0 - 0.35 * crate::spatial::smooth(-dh / relief_scale)
        }
    } else {
        1.0
    };
    let crater_res = if s.crater { 1.6 } else { 1.0 };
    rock_res * topo_res * crater_res
}
impl Channels {
    fn select(
        net: &Drainage<'_, '_>,
        c: &WaterControls,
        lakes: &[Lake],
        ice: &IceGeography,
        water: &Runoff,
    ) -> Self {
        let Drainage { d, m, f, .. } = net;
        let n = m.points.len();
        let mut ends = vec![None; n];
        let mut active = BitSet::new(n);
        let mut point_sources = BitSet::new(n);
        for lake in lakes {
            if let Some(p) = lake.spill {
                if let Some(idx) = m.station(p) {
                    point_sources.add(idx);
                }
            }
        }
        for mw in &ice.meltwater {
            if let Some(idx) = m.station(mw.point) {
                point_sources.add(idx);
            }
        }
        let mut under_ice = BitSet::new(n);
        for rec in &ice.records {
            if !matches!(rec.kind.as_str(), "glacier" | "ice-cap" | "snowfield") {
                continue;
            }
            let Ok(b) = d.kernel.bounds(&rec.geometry) else {
                continue;
            };
            for (i, &p) in m.points.iter().enumerate() {
                if !m.active.has(i) || under_ice.has(i) {
                    continue;
                }
                if p[0] >= b.0
                    && p[0] <= b.2
                    && p[1] >= b.1
                    && p[1] <= b.3
                    && d.kernel
                        .relation(&rec.geometry, &point(p), Predicate::Covers)
                        .unwrap_or(false)
                {
                    under_ice.add(i);
                }
            }
        }
        for (i, &to) in f.toward.iter().enumerate() {
            if under_ice.has(i) {
                if let Some(j) = to {
                    if !under_ice.has(j) {
                        point_sources.add(j);
                    }
                }
            }
        }
        // Scale stream initiation continuously with physical station spacing so World keeps
        // full continental main stems, Country/Province resolve valley tributaries, and
        // City/Ground initiate real valley creeks/brooks rather than hillside sheetwash.
        let fine_t = crate::spatial::smooth((20_000. - d.spacing) / 19_500.);
        let local_t = crate::spatial::smooth((1_500. - d.spacing) / 1_350.);
        let base_mult = crate::spatial::mix(0.45, 3.2, fine_t) + 12.0 * local_t;
        let density_mult = crate::spatial::mix(5.0, 14.0, fine_t) + 26.0 * local_t;
        let scale_coeff = if d.detail == Detail::World && d.spacing >= 20_000. {
            0.28
        } else {
            0.40
        };
        let minimum =
            m.area() * (base_mult + (1. - c.density).powi(2) * density_mult) * scale_coeff
                / SECONDS_YEAR;
        for &i in water.order.iter().rev() {
            ends[i] = f.toward[i]
                .and_then(|j| ends[j])
                .or_else(|| f.drains[i].as_ref().map(|_| i));
            let res = channel_resistance(d, m, i, point_sources.has(i));
            let flows = f.toward[i].is_some()
                && ends[i].is_some()
                && !under_ice.has(i)
                && water.runoff[i] >= minimum * res
                && m.sites[i].coast >= 0.;
            if flows {
                active.add(i);
            }
        }
        propagate_active_downstream(net, water, &ends, &under_ice, minimum, &mut active);
        let mut main = compute_main(f, water, &active, n);
        if (d.detail == Detail::World && d.spacing >= 20_000.) || d.detail == Detail::Region {
            active = select_basins(net, c, water, &active, &main, &ends);
            main = compute_main(f, water, &active, n);
        }
        let mut donors = vec![0usize; n];
        for (i, &to) in f.toward.iter().enumerate() {
            if active.has(i) {
                if let Some(j) = to {
                    donors[j] += 1;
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

/// Once a river initiates upstream, keep it flowing downstream to its sea or lake outlet
/// unless extreme desert seepage removes >92% of initiation flow, preventing mid-land
/// dangling trunks.
fn propagate_active_downstream(
    net: &Drainage<'_, '_>,
    water: &Runoff,
    ends: &[Option<usize>],
    under_ice: &BitSet,
    minimum: f64,
    active: &mut BitSet,
) {
    let Drainage { m, f, .. } = net;
    let sustain = minimum * 0.08;
    for &i in &water.order {
        if !active.has(i) {
            continue;
        }
        if let Some(j) = f.toward[i] {
            if f.toward[j].is_some()
                && ends[j].is_some()
                && !under_ice.has(j)
                && m.sites[j].coast >= 0.
                && water.runoff[j] > sustain
            {
                active.add(j);
            }
        }
    }
}

fn compute_main(f: &Watershed, water: &Runoff, active: &BitSet, n: usize) -> Vec<Option<usize>> {
    let mut main = vec![None::<usize>; n];
    for &i in &water.order {
        if let Some(j) = f.toward[i].filter(|_| active.has(i)) {
            if main[j].is_none_or(|k| water.runoff[k] < water.runoff[i]) {
                main[j] = Some(i);
            }
        }
    }
    main
}

/// On World and Regional maps, select whole coherent drainage trees by basin catchment so
/// each chosen trunk keeps its full main stem plus meaningful tributaries while pruning
/// scattered 2-cell coastal/hillside dangles.
fn select_basins(
    net: &Drainage<'_, '_>,
    c: &WaterControls,
    water: &Runoff,
    active: &BitSet,
    main: &[Option<usize>],
    ends: &[Option<usize>],
) -> BitSet {
    let Drainage { d, m, f, .. } = net;
    let is_region = d.detail == Detail::Region;
    let min_basin = if is_region {
        m.area() * (5.0 + (1. - c.density) * 10.)
    } else {
        m.area() * (3. + (1. - c.density) * 8.)
    };
    let min_trib = if is_region {
        m.area() * (2.5 + (1. - c.density) * 4.5)
    } else {
        m.area() * (1.5 + (1. - c.density) * 3.)
    };
    let mut kept = BitSet::new(m.points.len());
    let trace_stem = |start: usize, kept: &mut BitSet| {
        let mut cur = Some(start);
        while let Some(u) = cur {
            if !active.has(u) || !kept.add(u) {
                break;
            }
            cur = main[u];
        }
    };
    for &i in water.order.iter().rev() {
        if !active.has(i) || kept.has(i) {
            continue;
        }
        let Some(end) = ends[i] else {
            continue;
        };
        let at_mouth = f.toward[i].is_some_and(|j| f.drains[j].is_some());
        let drain = f.drains[end].as_ref();
        let closed = drain.is_some_and(|dr| dr.outlet.kind == OutletKind::ClosedBasin);
        let joins_parent = drain.is_some_and(|dr| dr.joins.is_some());
        if at_mouth
            && (water.area[end] >= min_basin
                || (joins_parent && water.area[i] >= min_trib)
                || (closed && water.area[end] >= m.area() * 2.))
        {
            trace_stem(i, &mut kept);
        }
    }
    // Walk downstream-to-upstream so second-order major tributaries feeding kept first-order
    // tributaries are also preserved with their full headwaters.
    for &i in water.order.iter().rev() {
        if !active.has(i) || kept.has(i) {
            continue;
        }
        if f.toward[i].is_some_and(|j| kept.has(j)) && water.area[i] >= min_trib {
            trace_stem(i, &mut kept);
        }
    }
    kept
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
    let start_stage = f.spill[head].max(0.);
    let to_sea = i == end
        && drain.joins.is_none()
        && matches!(drain.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea);
    let end_stage = if to_sea {
        0.
    } else {
        f.spill[i].min(start_stage).max(0.)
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
        metric: d.detail == Detail::Metric,
    };
    Ok(Some((reach, stations, joins)))
}
/// Land at the edge of a crop, where water may leave by ground the crop does not show.
fn open_edge(m: &Mesh, i: usize) -> bool {
    m.active.has(i) && m.sites[i].coast >= 0. && (m.edge(i) || m.neighbors(i).count() < 8)
}
struct Corridors {
    macro_field: crate::chance::Noise,
    local_field: crate::chance::Noise,
}

impl Corridors {
    fn step(&self, d: &Domain<'_>, m: &Mesh, [i, j]: [usize; 2]) -> f64 {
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
        let ground = 0.55 * self.macro_field.unit(mid) + 0.45 * self.local_field.unit(mid);
        let resistance = if ground < OPEN_CORRIDORS {
            1.
        } else {
            4. + 10. * (ground - OPEN_CORRIDORS) / (1. - OPEN_CORRIDORS)
        };
        step * resistance
    }
}
fn turc_pike_excess(rainfall_mm: f64, temp_c: f64) -> f64 {
    let p = rainfall_mm.max(0.);
    let pet = (temp_c + 6.).max(1.) * 28.;
    let ratio = p / pet;
    let evap = p / (1. + ratio * ratio).sqrt();
    (p - evap).max(0.)
}

/// Cubic metres a second a station's ground yields to its streams: Turc-Pike climate
/// water balance (rainfall against temperature-driven potential evapotranspiration), less
/// what infiltrates permeable rock. Hot deserts yield near zero while cool or wet mountains
/// stay productive.
fn station_yield(m: &Mesh, i: usize) -> f64 {
    let s = m.sites[i];
    let excess = turc_pike_excess(s.climate.rainfall_mm_year, s.climate.temperature_c);
    m.area() * (excess / 1000.) * (1. - 0.68 * s.permeability) / SECONDS_YEAR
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
    /// Draw each course winding organically over dry land, larger rivers before the
    /// tributaries that join them, damping meanders where needed so no two rivers cross
    /// and trimming strokes cleanly at lake shores.
    fn draw_courses(
        &mut self,
        net: &Drainage<'_, '_>,
        seed: u64,
        drafts: Vec<(Reach, Vec<Point>, Option<usize>)>,
    ) -> Result<(), String> {
        let d = net.d;
        let macro_bends = crate::chance::Noise::new(
            crate::chance::Chance::for_seed(seed, "river bends"),
            d.spacing * 3.5,
            4,
        );
        let fine_bends = crate::chance::Noise::new(
            crate::chance::Chance::for_seed(seed, "river meanders"),
            d.spacing * 1.15,
            3,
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
        sequence.sort_by(|&a, &b| {
            depth(a)
                .cmp(&depth(b))
                .then_with(|| drafts[b].0.runoff_m3_s.total_cmp(&drafts[a].0.runoff_m3_s))
        });
        let mut drawn: Vec<Option<Vec<Point>>> = vec![None; drafts.len()];
        // Track all placed reaches (including inherited parent reaches) with bounding boxes
        // to reject any lateral meander swing that would create a river-to-river crossing.
        let mut placed: Vec<(Id, Bounds, Geometry)> =
            Vec::with_capacity(self.reaches.len() + drafts.len());
        for existing in &self.reaches {
            placed.push((
                existing.id,
                d.kernel.bounds(&existing.geometry)?,
                existing.geometry.clone(),
            ));
        }
        let lake_bounds: Vec<(Bounds, Geometry)> = self
            .lakes
            .iter()
            .map(|l| Ok((d.kernel.bounds(&l.geometry)?, l.geometry.clone())))
            .collect::<Result<_, String>>()?;
        for k in sequence {
            let (reach, stations, _) = &drafts[k];
            let mut stations = stations.clone();
            if let Some(line) = parent(k).and_then(|p| drawn[p].as_ref()) {
                snap_confluence(d, &mut stations, line);
            }
            let Some((course, raw)) = choose_course(
                d,
                &net.m,
                reach,
                &stations,
                &(&macro_bends, &fine_bends),
                &placed,
            )?
            else {
                continue;
            };
            let Some(geometry) = trim_river_at_lakes(d.kernel, raw, &lake_bounds)? else {
                continue;
            };
            let min_len = d.spacing * 0.45;
            if d.kernel.length(&geometry)? > min_len {
                let gb = d.kernel.bounds(&geometry)?;
                placed.push((reach.id, gb, geometry.clone()));
                self.reaches.push(Reach {
                    geometry,
                    ..reach.clone()
                });
                if d.adaptive <= 1 && d.detail != Detail::Metric {
                    self.twigs(d, seed, reach, &course)?;
                }
            }
            drawn[k] = Some(course);
        }
        let present: std::collections::BTreeSet<Id> = self.reaches.iter().map(|r| r.id).collect();
        for r in &mut self.reaches {
            if r.downstream.is_some_and(|dn| !present.contains(&dn)) {
                r.downstream = None;
            }
        }
        Ok(())
    }
}

fn snap_confluence(d: &Domain<'_>, stations: &mut [Point], line: &[Point]) {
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

type ChosenCourse = (Vec<Point>, Geometry);

fn choose_course(
    d: &Domain<'_>,
    m: &Mesh,
    reach: &Reach,
    stations: &[Point],
    bends: &(&crate::chance::Noise, &crate::chance::Noise),
    placed: &[(Id, Bounds, Geometry)],
) -> Result<Option<ChosenCourse>, String> {
    let mut fallback: Option<Vec<Point>> = None;
    for swing_scale in [1.0, 0.5, 0.25, 0.0] {
        let meander = Meander {
            slope: reach.slope,
            macro_bends: bends.0,
            fine_bends: bends.1,
            swing_scale,
        };
        let candidate = untangle_loops(&winding(d, m, stations, &meander)?);
        if candidate.len() < 2 || has_self_intersection(&candidate) {
            continue;
        }
        let Some(geom) = d.clip(&trace(&candidate))? else {
            continue;
        };
        if !geom_has_self_intersection(&geom) && !crosses_any(d.kernel, reach.id, &geom, placed)? {
            return Ok(Some((candidate, geom)));
        }
        if fallback.is_none() {
            fallback = Some(candidate);
        }
    }
    let base = fallback.as_deref().unwrap_or(stations);
    let trimmed = truncate_at_first_crossing(base, reach.id, placed);
    if trimmed.len() < 2 || has_self_intersection(&trimmed) {
        let raw_trimmed = truncate_at_first_crossing(stations, reach.id, placed);
        if raw_trimmed.len() < 2 || has_self_intersection(&raw_trimmed) {
            return Ok(None);
        }
        return Ok(d.clip(&trace(&raw_trimmed))?.and_then(|geom| {
            (!geom_has_self_intersection(&geom)
                && !crosses_any(d.kernel, reach.id, &geom, placed).unwrap_or(true))
            .then_some((raw_trimmed, geom))
        }));
    }
    Ok(d.clip(&trace(&trimmed))?.and_then(|geom| {
        (!geom_has_self_intersection(&geom)
            && !crosses_any(d.kernel, reach.id, &geom, placed).unwrap_or(true))
        .then_some((trimmed, geom))
    }))
}

fn segment_intersection(a: Point, b: Point, c: Point, d: Point) -> Option<(f64, Point)> {
    let (rx, ry) = (b[0] - a[0], b[1] - a[1]);
    let (sx, sy) = (d[0] - c[0], d[1] - c[1]);
    let denom = rx * sy - ry * sx;
    if denom.abs() < 1e-9 {
        return None;
    }
    let (qx, qy) = (c[0] - a[0], c[1] - a[1]);
    let t = (qx * sy - qy * sx) / denom;
    let u = (qx * ry - qy * rx) / denom;
    if (0. ..=1.).contains(&t) && (0. ..=1.).contains(&u) {
        Some((t, [a[0] + t * rx, a[1] + t * ry]))
    } else {
        None
    }
}

/// If a candidate course still crosses an already-placed river after meander damping,
/// terminate it cleanly at its earliest crossing point to form an exact T-junction.
pub(super) fn truncate_at_first_crossing(
    pts: &[Point],
    id: Id,
    placed: &[(Id, Bounds, Geometry)],
) -> Vec<Point> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let pb = pts.iter().fold(
        Bounds(
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ),
        |Bounds(x0, y0, x1, y1), p| Bounds(x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1])),
    );
    let other_segs: Vec<(Point, Point)> = placed
        .iter()
        .filter(|(oid, ob, _)| *oid != id && crate::spatial::intersects(pb, *ob))
        .flat_map(|(_, _, g)| crate::spatial::trace_paths(g))
        .flat_map(|path| {
            path.windows(2)
                .map(|w| (xy(w[0]), xy(w[1])))
                .collect::<Vec<_>>()
        })
        .collect();
    let start = pts[0];
    let mut out = vec![start];
    for w in pts.windows(2) {
        let [a, b] = [w[0], w[1]];
        let mut best: Option<(f64, Point)> = None;
        for &(c, d) in &other_segs {
            if let Some((t, hit)) = segment_intersection(a, b, c, d) {
                if (hit[0] - start[0]).hypot(hit[1] - start[1]) < 0.5 {
                    continue;
                }
                if best.is_none_or(|(bt, _)| t < bt) {
                    best = Some((t, hit));
                }
            }
        }
        if let Some((t, _)) = best {
            let seg_len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-6);
            let t_safe = (t - 0.5 / seg_len).max(0.);
            let stop = [a[0] + t_safe * (b[0] - a[0]), a[1] + t_safe * (b[1] - a[1])];
            if (stop[0] - a[0]).hypot(stop[1] - a[1]) > 0.1 {
                out.push(stop);
            }
            return out;
        }
        out.push(b);
    }
    out
}

#[inline]
fn segs_aabb_overlap(a: Point, b: Point, c: Point, d: Point) -> bool {
    a[0].max(b[0]) >= c[0].min(d[0])
        && c[0].max(d[0]) >= a[0].min(b[0])
        && a[1].max(b[1]) >= c[1].min(d[1])
        && c[1].max(d[1]) >= a[1].min(b[1])
}

/// Shortcut any folded self-intersection loops (oxbow cutoffs) so a polyline is
/// guaranteed simple without discarding valid valley routing elsewhere along the course.
pub(super) fn untangle_loops(pts: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(pts.len());
    for &p in pts {
        if out
            .last()
            .is_none_or(|&prev| (p[0] - prev[0]).hypot(p[1] - prev[1]) > 1e-3)
        {
            out.push(p);
        }
    }
    while out.len() >= 4 {
        let segs = out.len() - 1;
        let mut cut: Option<(usize, usize, Point)> = None;
        'outer: for i in 0..segs {
            let (a, b) = (out[i], out[i + 1]);
            for j in (i + 2)..segs {
                let (c, d) = (out[j], out[j + 1]);
                if !segs_aabb_overlap(a, b, c, d) {
                    continue;
                }
                if let Some((_, hit)) = segment_intersection(a, b, c, d) {
                    if i == 0
                        && j + 1 == segs
                        && (hit[0] - out[0][0]).hypot(hit[1] - out[0][1]) < 1e-6
                    {
                        continue;
                    }
                    cut = Some((i, j, hit));
                    break 'outer;
                }
            }
        }
        let Some((i, j, hit)) = cut else {
            break;
        };
        let mut next = Vec::with_capacity(out.len() - (j - i) + 1);
        next.extend_from_slice(&out[..=i]);
        if (hit[0] - out[i][0]).hypot(hit[1] - out[i][1]) > 1e-3
            && (hit[0] - out[j + 1][0]).hypot(hit[1] - out[j + 1][1]) > 1e-3
        {
            next.push(hit);
        }
        next.extend_from_slice(&out[j + 1..]);
        out = next;
    }
    out
}

/// Untangle any folded self-loops on every path of a line geometry.
pub(super) fn untangle_geometry(geom: &Geometry) -> Option<Geometry> {
    match geom {
        Geometry::LineString { coordinates } => {
            let pts: Vec<Point> = coordinates.iter().copied().map(xy).collect();
            let clean = untangle_loops(&pts);
            (clean.len() >= 2).then(|| trace(&clean))
        }
        Geometry::MultiLineString { coordinates } => {
            let parts: Vec<Vec<Position>> = coordinates
                .iter()
                .filter_map(|c| {
                    let pts: Vec<Point> = c.iter().copied().map(xy).collect();
                    let clean = untangle_loops(&pts);
                    (clean.len() >= 2).then(|| clean.into_iter().map(Position::XY).collect())
                })
                .collect();
            match parts.len() {
                0 => None,
                1 => Some(Geometry::LineString {
                    coordinates: parts.into_iter().next().unwrap(),
                }),
                _ => Some(Geometry::MultiLineString { coordinates: parts }),
            }
        }
        other => Some(other.clone()),
    }
}

/// True if any two non-adjacent segments of `pts` intersect (including folded loops).
pub(super) fn has_self_intersection(pts: &[Point]) -> bool {
    let n = pts.len();
    if n < 4 {
        return false;
    }
    let segs = n - 1;
    for i in 0..segs {
        let (a, b) = (pts[i], pts[i + 1]);
        if (b[0] - a[0]).hypot(b[1] - a[1]) < 1e-6 {
            continue;
        }
        for j in (i + 2)..segs {
            let (c, d) = (pts[j], pts[j + 1]);
            if (d[0] - c[0]).hypot(d[1] - c[1]) < 1e-6 || !segs_aabb_overlap(a, b, c, d) {
                continue;
            }
            if let Some((_, hit)) = segment_intersection(a, b, c, d) {
                // Allow a closed ring's exact start==end touch only if nothing else meets.
                if i == 0 && j + 1 == segs {
                    let s = pts[0];
                    if (hit[0] - s[0]).hypot(hit[1] - s[1]) < 1e-6 {
                        continue;
                    }
                }
                return true;
            }
        }
    }
    false
}

/// True if any path of `geom` self-intersects or two parts of a multi-line cross internally.
pub(super) fn geom_has_self_intersection(geom: &Geometry) -> bool {
    let paths: Vec<Vec<Point>> = crate::spatial::trace_paths(geom)
        .into_iter()
        .map(|p| p.into_iter().map(xy).collect())
        .collect();
    for path in &paths {
        if has_self_intersection(path) {
            return true;
        }
    }
    for (i, pa) in paths.iter().enumerate() {
        for pb in &paths[i + 1..] {
            if paths_cross_internally(pa, pb) {
                return true;
            }
        }
    }
    false
}

/// True if two polylines cross at any point other than an endpoint of either line.
pub(super) fn paths_cross_internally(pa: &[Point], pb: &[Point]) -> bool {
    if pa.len() < 2 || pb.len() < 2 {
        return false;
    }
    let ends = [pa[0], *pa.last().unwrap(), pb[0], *pb.last().unwrap()];
    for wa in pa.windows(2) {
        let (a, b) = (wa[0], wa[1]);
        for wb in pb.windows(2) {
            let (c, d) = (wb[0], wb[1]);
            if !segs_aabb_overlap(a, b, c, d) {
                continue;
            }
            if let Some((_, hit)) = segment_intersection(a, b, c, d) {
                let at_end = ends
                    .iter()
                    .any(|&e| (hit[0] - e[0]).hypot(hit[1] - e[1]) < 0.05);
                if !at_end {
                    return true;
                }
            }
        }
    }
    false
}

pub(super) fn crosses_any(
    k: &dyn SpatialKernel,
    id: Id,
    geom: &Geometry,
    placed: &[(Id, Bounds, Geometry)],
) -> Result<bool, String> {
    let cb = k.bounds(geom)?;
    let my_paths: Vec<Vec<Point>> = crate::spatial::trace_paths(geom)
        .into_iter()
        .map(|p| p.into_iter().map(xy).collect())
        .collect();
    if my_paths.is_empty() {
        return Ok(false);
    }
    for (oid, ob, og) in placed {
        if *oid == id || !crate::spatial::intersects(cb, *ob) {
            continue;
        }
        let other_paths: Vec<Vec<Point>> = crate::spatial::trace_paths(og)
            .into_iter()
            .map(|p| p.into_iter().map(xy).collect())
            .collect();
        for pa in &my_paths {
            for pb in &other_paths {
                if paths_cross_internally(pa, pb) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

struct Meander<'a> {
    slope: f64,
    macro_bends: &'a crate::chance::Noise,
    fine_bends: &'a crate::chance::Noise,
    swing_scale: f64,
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
            if !d.holds(course[k]) {
                continue;
            }
            let base = (d.sample)(course[k])?.height;
            for (b, branch) in branches.into_iter().enumerate() {
                let tip = *branch.last().unwrap();
                if !d.holds(tip) {
                    continue;
                }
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
/// Trim the portion of a river that crosses inside a published lake polygon so blue
/// river strokes enter and leave at the lake shore rather than crisscrossing open water.
fn trim_river_at_lakes(
    k: &dyn SpatialKernel,
    mut geom: Geometry,
    lakes: &[(Bounds, Geometry)],
) -> Result<Option<Geometry>, String> {
    if lakes.is_empty() {
        return Ok(Some(geom));
    }
    let gb = k.bounds(&geom)?;
    for (lb, lake) in lakes {
        if !crate::spatial::intersects(gb, *lb) {
            continue;
        }
        if !k.relation(&geom, lake, Predicate::Intersects)? {
            continue;
        }
        let Some(diff) = k.overlay(&geom, lake, Overlay::Difference)? else {
            return Ok(None);
        };
        match &diff {
            Geometry::LineString { coordinates } if coordinates.len() >= 2 => geom = diff,
            Geometry::MultiLineString { coordinates }
                if coordinates.iter().any(|c| c.len() >= 2) =>
            {
                geom = diff;
            }
            _ => return Ok(None),
        }
    }
    Ok(Some(geom))
}

/// Fast dry-land test for meander displacement: uses the O(1) post-ice station mask
/// inland and only queries the exact coast distance within one station of the shoreline.
fn on_dry_land(d: &Domain<'_>, m: &Mesh, q: Point) -> Result<bool, String> {
    let Some(idx) = m.station(q) else {
        return Ok(false);
    };
    if !m.active.has(idx) || m.sites[idx].coast < 0. {
        return Ok(false);
    }
    if m.sites[idx].coast >= d.spacing * 1.2 {
        return Ok(true);
    }
    Ok(d.coast(q)? >= 0.)
}

fn is_upstream_reach(reaches: &[Reach], start: usize, target: Id) -> bool {
    let mut cur = reaches[start].downstream;
    let mut hops = 0;
    while let Some(next_id) = cur {
        if next_id == target {
            return true;
        }
        hops += 1;
        if hops > reaches.len() {
            break;
        }
        cur = reaches
            .iter()
            .find(|r| r.id == next_id)
            .and_then(|r| r.downstream);
    }
    false
}

/// Refine an inherited parent river polyline onto the child's higher-resolution terrain
/// using a continuous dynamic-programming valley-ribbon solver (keeping endpoints anchored
/// and enforcing zero self-intersections or crossings against already-placed reaches).
#[allow(clippy::too_many_arguments)]
fn refine_parent_reach(
    d: &Domain<'_>,
    m: &Mesh,
    bed: &dyn Fn(Point) -> Result<f64, String>,
    reach: &Reach,
    bends: &crate::chance::Noise,
    placed: &[(Id, Bounds, Geometry)],
    settled_larger: &[(Id, Bounds, Geometry)],
) -> Result<Geometry, String> {
    const NODES: usize = 11;
    const CENTER: usize = NODES / 2;
    let step = (d.spacing * 0.45).max(1.);
    let meander_amp = d.spacing * 0.14 * (1. - reach.slope / 0.01).clamp(0.25, 1.);

    let refine_line = |coords: &[Position]| -> Result<Vec<Position>, String> {
        if coords.len() < 2 {
            return Ok(coords.to_vec());
        }
        let raw_pts: Vec<Point> = coords.iter().copied().map(xy).collect();
        let seg_sum: f64 = raw_pts
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum();
        let mean_parent_seg = seg_sum / (raw_pts.len() - 1).max(1) as f64;
        let base_corridor = if d.detail == Detail::Metric {
            // City/Ground inherits coarse Province rivers whose vertices may lie hundreds of
            // metres off the local valley floor; widen the search corridor proportionally.
            (d.spacing * 1.4)
                .max(mean_parent_seg * 0.45)
                .min(d.spacing * 5.0)
        } else {
            (d.spacing * 0.85).max(step * 1.5)
        };

        // Resample to uniform arc-length spacing `step` and gently round coarse parent corners
        // WITHOUT exploding vertex counts on already-dense parent polylines.
        let fine = resample_uniform(&raw_pts, step);
        let n = fine.len();
        if n < 3 {
            return Ok(coords.to_vec());
        }
        let mut along = vec![0.; n];
        for k in 1..n {
            along[k] =
                along[k - 1] + (fine[k][0] - fine[k - 1][0]).hypot(fine[k][1] - fine[k - 1][1]);
        }
        let total = *along.last().unwrap();
        let fade = (base_corridor * 1.35).min(total * 0.25).max(step);
        let z0 = bed(fine[0])?;
        let z1 = bed(fine[n - 1])?;

        for scale in [1.0, 0.5, 0.25] {
            let corridor = base_corridor * scale;
            let anchor_cost = (d.spacing * 0.0012).clamp(0.15, 10.0);
            let mut grid_pts = vec![[[0., 0.]; NODES]; n];
            let mut node_pot = vec![[f64::INFINITY; NODES]; n];
            grid_pts[0][CENTER] = fine[0];
            node_pot[0][CENTER] = 0.;
            grid_pts[n - 1][CENTER] = fine[n - 1];
            node_pot[n - 1][CENTER] = 0.;

            for k in 1..n - 1 {
                let [a, b] = [fine[k - 1], fine[k + 1]];
                let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
                let normal = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
                let edge = (along[k].min(total - along[k]) / fade).clamp(0., 1.);
                let ease = edge * edge * (3. - 2. * edge);
                let ref_z = z0 + (z1 - z0) * (along[k] / total.max(1e-6));
                let prefer_frac =
                    (bends.signed(fine[k]) * meander_amp / corridor.max(1.)).clamp(-0.35, 0.35);
                let mut raw_z = [f64::INFINITY; NODES];
                let mut row_min = f64::INFINITY;
                for l in 0..NODES {
                    let frac = (l as f64 - CENTER as f64) / CENTER as f64;
                    let shift = frac * corridor * ease;
                    let q = [
                        fine[k][0] + normal[0] * shift,
                        fine[k][1] + normal[1] * shift,
                    ];
                    grid_pts[k][l] = q;
                    if l != CENTER && (!d.holds(q) || !on_dry_land(d, m, q)?) {
                        continue;
                    }
                    let h = bed(q)?;
                    raw_z[l] = h;
                    row_min = row_min.min(h);
                }
                for l in 0..NODES {
                    let z = raw_z[l];
                    if !z.is_finite() {
                        continue;
                    }
                    let frac = (l as f64 - CENTER as f64) / CENTER as f64;
                    let dz = (z - row_min).max(0.);
                    let barrier = (z - ref_z).max(0.);
                    node_pot[k][l] =
                        90. * dz + 140. * barrier + anchor_cost * (frac - prefer_frac).powi(2);
                }
            }

            // Dynamic-programming shortest smooth path down the valley ribbon (max ±1 lane step
            // per uniform station keeps lateral angles gentle and eliminates 90° staircases).
            let mut dp = vec![[f64::INFINITY; NODES]; n];
            let mut prev = vec![[CENTER; NODES]; n];
            dp[0][CENTER] = 0.;
            for k in 1..n {
                for l in 0..NODES {
                    let pot = node_pot[k][l];
                    if !pot.is_finite() {
                        continue;
                    }
                    let lo = l.saturating_sub(1);
                    let hi = (l + 1).min(NODES - 1);
                    let mut best = (f64::INFINITY, CENTER);
                    for p_l in lo..=hi {
                        let pc = dp[k - 1][p_l];
                        if !pc.is_finite() {
                            continue;
                        }
                        let a = grid_pts[k - 1][p_l];
                        let b = grid_pts[k][l];
                        let seg_len = (b[0] - a[0]).hypot(b[1] - a[1]);
                        let dl = (l as f64 - p_l as f64).abs();
                        let cost = pc + pot + 0.08 * seg_len + 45. * dl * dl;
                        if cost < best.0 {
                            best = (cost, p_l);
                        }
                    }
                    if best.0.is_finite() {
                        dp[k][l] = best.0;
                        prev[k][l] = best.1;
                    }
                }
            }

            if !dp[n - 1][CENTER].is_finite() {
                continue;
            }
            let mut out = vec![[0., 0.]; n];
            let mut cur = CENTER;
            for k in (0..n).rev() {
                out[k] = grid_pts[k][cur];
                cur = prev[k][cur];
            }
            // Two gentle Laplacian passes on interior vertices for organic river curves.
            for _ in 0..2 {
                let snap = out.clone();
                for k in 1..n - 1 {
                    let c = [
                        0.25 * snap[k - 1][0] + 0.5 * snap[k][0] + 0.25 * snap[k + 1][0],
                        0.25 * snap[k - 1][1] + 0.5 * snap[k][1] + 0.25 * snap[k + 1][1],
                    ];
                    if d.holds(c) && on_dry_land(d, m, c)? {
                        out[k] = c;
                    }
                }
            }
            let out = untangle_loops(&out);
            if out.len() < 2 || has_self_intersection(&out) {
                continue;
            }
            let candidate_geom = trace(&out);
            if !crosses_any(d.kernel, reach.id, &candidate_geom, placed)? {
                return Ok(out.into_iter().map(Position::XY).collect());
            }
        }
        let smooth_fallback = untangle_loops(&fine);
        if smooth_fallback.len() >= 2 && !has_self_intersection(&smooth_fallback) {
            let smooth_geom = trace(&smooth_fallback);
            if !crosses_any(d.kernel, reach.id, &smooth_geom, placed)? {
                return Ok(smooth_fallback.into_iter().map(Position::XY).collect());
            }
            // If an inherited neighbor already crossed a larger settled trunk, trim cleanly at
            // the first intersection to form a T-junction confluence rather than braiding.
            if !settled_larger.is_empty()
                && crosses_any(d.kernel, reach.id, &smooth_geom, settled_larger)?
            {
                let trimmed =
                    truncate_at_first_crossing(&smooth_fallback, reach.id, settled_larger);
                if trimmed.len() >= 2 && !has_self_intersection(&trimmed) {
                    let trim_geom = trace(&trimmed);
                    if !crosses_any(d.kernel, reach.id, &trim_geom, settled_larger)? {
                        return Ok(trimmed.into_iter().map(Position::XY).collect());
                    }
                }
            } else {
                return Ok(smooth_fallback.into_iter().map(Position::XY).collect());
            }
        }
        let fallback = untangle_loops(&raw_pts);
        Ok(fallback.into_iter().map(Position::XY).collect())
    };
    match &reach.geometry {
        Geometry::LineString { coordinates } => Ok(Geometry::LineString {
            coordinates: refine_line(coordinates)?,
        }),
        Geometry::MultiLineString { coordinates } => Ok(Geometry::MultiLineString {
            coordinates: coordinates
                .iter()
                .map(|c| refine_line(c))
                .collect::<Result<_, _>>()?,
        }),
        other => Ok(other.clone()),
    }
}

fn resample_uniform(pts: &[Point], step: f64) -> Vec<Point> {
    if pts.len() < 2 || step <= 0. {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    let mut carry = 0.0;
    for w in pts.windows(2) {
        let [a, b] = [w[0], w[1]];
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if len < 1e-6 {
            continue;
        }
        let mut d = step - carry;
        while d <= len {
            let t = d / len;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            d += step;
        }
        carry = len - (d - step);
    }
    let last = *pts.last().unwrap();
    if out
        .last()
        .is_none_or(|p| (p[0] - last[0]).hypot(p[1] - last[1]) > step * 0.2)
    {
        out.push(last);
    } else if let Some(tail) = out.last_mut() {
        *tail = last;
    }
    // Two gentle Laplacian passes round coarse parent corners without exploding point count.
    if out.len() >= 3 {
        for _ in 0..2 {
            let snap = out.clone();
            for k in 1..out.len() - 1 {
                out[k] = [
                    0.25 * snap[k - 1][0] + 0.5 * snap[k][0] + 0.25 * snap[k + 1][0],
                    0.25 * snap[k - 1][1] + 0.5 * snap[k][1] + 0.25 * snap[k + 1][1],
                ];
            }
        }
    }
    out
}

fn chaikin_resample(stations: &[Point], step: f64) -> Vec<Point> {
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
    fine
}

/// A course between stations: rounded into a curve, then bent sideways by two-octave
/// meander noise over dry ground. Steep courses run straighter, and ends stay put so
/// each river still meets its confluence, lake or sea.
fn winding(
    d: &Domain<'_>,
    mesh: &Mesh,
    stations: &[Point],
    m: &Meander<'_>,
) -> Result<Vec<Point>, String> {
    let fine = chaikin_resample(stations, d.spacing / 6.);
    if m.swing_scale <= 0. {
        return Ok(fine);
    }
    let mut along = vec![0.; fine.len()];
    for k in 1..fine.len() {
        along[k] = along[k - 1] + (fine[k][0] - fine[k - 1][0]).hypot(fine[k][1] - fine[k - 1][1]);
    }
    let total = *along.last().unwrap();
    let swing = d.spacing * 0.55 * m.swing_scale * (1. - m.slope / 0.01).clamp(0.45, 1.);
    let fade = (d.spacing * 0.7).min(total * 0.18).max(1.);
    let mut out = fine.clone();
    for k in 1..fine.len().saturating_sub(1) {
        let [a, b] = [fine[k - 1], fine[k + 1]];
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
        let normal = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
        let edge = (along[k].min(total - along[k]) / fade).clamp(0., 1.);
        let ease = edge * edge * (3. - 2. * edge);
        let noise =
            (0.65 * m.macro_bends.signed(fine[k]) + 0.35 * m.fine_bends.signed(fine[k])) / 0.74;
        let shift = noise * swing * ease;
        if shift.abs() < 1. {
            continue;
        }
        for frac in [1.0, 0.5, 0.25, 0.0] {
            let q = [
                fine[k][0] + normal[0] * shift * frac,
                fine[k][1] + normal[1] * shift * frac,
            ];
            if frac == 0.0 || on_dry_land(d, mesh, q)? {
                out[k] = q;
                break;
            }
        }
    }
    Ok(out)
}
fn shore(d: &Domain<'_>, land: Point, mut sea: Point) -> Result<Point, String> {
    if let Some(w) = d.wrap {
        sea[0] -= ((sea[0] - land[0]) / w).round() * w;
    }
    let mut a = land;
    let mut b = sea;
    for _ in 0..15 {
        let p = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        if d.coast(p)? >= 0. {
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
            } else if (d.detail != Detail::World || d.wrap.is_none()) && m.edge(i) {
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
            }
        }
        let gateways = seed_drain_queue(d, m, &drains, &mut spill, &mut queue, seed);
        let mut watershed = Self {
            toward,
            drains,
            spill,
            rank: vec![u32::MAX; n],
        };
        let corridors = Corridors {
            macro_field: crate::chance::Noise::new(
                crate::chance::Chance::for_seed(seed, "continental corridors"),
                d.spacing * 8.,
                3,
            ),
            local_field: crate::chance::Noise::new(
                crate::chance::Chance::for_seed(seed, "drainage corridors"),
                d.spacing * 4.,
                4,
            ),
        };
        watershed.flood(d, m, &corridors, &mut distance, &mut queue);
        watershed.consolidate(d, m, seed);
        watershed.recompute_tree_spill(m, gateways.active);
        Ok(watershed)
    }
    /// Recompute true monotonic minimax spill elevations along the finalized drainage tree
    /// so temporary continental gateway barriers never leak into lakes or river stages.
    fn recompute_tree_spill(&mut self, m: &Mesh, active: bool) {
        if !active {
            return;
        }
        let mut by_rank: Vec<usize> = (0..m.points.len())
            .filter(|&i| self.rank[i] != u32::MAX)
            .collect();
        by_rank.sort_unstable_by_key(|&i| self.rank[i]);
        for i in by_rank {
            self.spill[i] = match self.toward[i] {
                Some(j) => m.sites[i].height.max(self.spill[j]),
                None => m.sites[i].height.max(0.),
            };
        }
    }
    fn consolidate(&mut self, d: &Domain<'_>, m: &Mesh, seed: u64) {
        let passes = if d.detail == Detail::World && d.spacing >= 20_000. {
            2
        } else {
            1
        };
        for pass in 0..passes {
            self.capture(d, m, seed.wrapping_add(pass * 997));
        }
    }
    /// Choose each station's downstream neighbour among those the flood reached before
    /// it and no higher on the filled surface: drawn by fall, and toward neighbours that
    /// already gather much water, so streams converge into continental trunks rather than
    /// running in parallel to the sea. Runs two passes and forbids 2x2 diagonal crossings.
    fn capture(&mut self, d: &Domain<'_>, m: &Mesh, seed: u64) {
        let n = m.points.len();
        let mut by_rank: Vec<usize> = (0..n).filter(|&i| self.rank[i] != u32::MAX).collect();
        by_rank.sort_unstable_by_key(|&i| std::cmp::Reverse(self.rank[i]));
        let draw = crate::chance::Chance::for_seed(seed, "stream capture");
        let width = d.bounds.2 - d.bounds.0;
        let mut cells = vec![0f64; n];
        for &i in &by_rank {
            cells[i] += 1.;
            if let Some(j) = self.toward[i] {
                cells[j] += cells[i];
            }
        }
        for &i in &by_rank {
            if self.toward[i].is_none() {
                continue;
            }
            let here = m.sites[i].height;
            let options: Vec<usize> = m
                .neighbors(i)
                .filter(|&j| {
                    self.rank[j] < self.rank[i]
                        && self.spill[j] <= self.spill[i]
                        && m.sites[j].coast >= 0.
                        && !crosses_diagonal(m, &self.toward, i, j)
                        && !is_hairpin(m, width, &self.toward, i, j)
                })
                .collect();
            let score = |&j: &usize| {
                let mut dx = m.points[j][0] - m.points[i][0];
                if m.wrap {
                    dx -= (dx / width).round() * width;
                }
                let step = dx.hypot(m.points[j][1] - m.points[i][1]).max(1.);
                let fall = (self.spill[i] - self.spill[j] + (here - m.sites[j].height).max(0.))
                    / step
                    / SLOPE_UNIT;
                let pull = CAPTURE * (1. + cells[j]).log2();
                (fall.min(4.) + pull).exp()
            };
            if let Some(&j) =
                draw.weighted(options.iter(), |&&j| [i as f64, j as f64], |&&j| score(&j))
            {
                self.toward[i] = Some(j);
            }
        }
    }
    fn flood(
        &mut self,
        d: &Domain<'_>,
        m: &Mesh,
        corridors: &Corridors,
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
                    if crosses_diagonal(m, toward, j, i) {
                        continue;
                    }
                    let candidate = z.max(m.sites[j].height);
                    let length = length + corridors.step(d, m, [i, j]);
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

/// True when routing `from -> to` diagonally across a 2x2 cell quad would cross the
/// perpendicular diagonal edge already present in `toward`.
fn crosses_diagonal(m: &Mesh, toward: &[Option<usize>], from: usize, to: usize) -> bool {
    let (fx, fy) = ((from % m.nx) as isize, (from / m.nx) as isize);
    let (tx, ty) = ((to % m.nx) as isize, (to / m.nx) as isize);
    let dy = ty - fy;
    if dy == 0 {
        return false;
    }
    let mut dx = tx - fx;
    if m.wrap {
        let nx = m.nx as isize;
        if dx > 1 {
            dx -= nx;
        } else if dx < -1 {
            dx += nx;
        }
    }
    if dx == 0 {
        return false;
    }
    let nx = m.nx as isize;
    let col_a = if m.wrap {
        (fx + dx).rem_euclid(nx)
    } else {
        fx + dx
    };
    let a = fy as usize * m.nx + col_a as usize;
    let b = ty as usize * m.nx + fx as usize;
    toward[a] == Some(b) || toward[b] == Some(a)
}

struct Gateways {
    active: bool,
    barrier: BitSet,
}

fn seed_drain_queue(
    d: &Domain<'_>,
    m: &Mesh,
    drains: &[Option<Drain>],
    spill: &mut [f64],
    queue: &mut MultiKeyHeap<2>,
    seed: u64,
) -> Gateways {
    let gateways = continental_gateways(d, m, drains, seed);
    for (i, drain) in drains.iter().enumerate() {
        if drain.is_some() {
            if gateways.barrier.has(i) {
                spill[i] += 160.;
            }
            queue.push(i as u32, [spill[i], 0.]);
        }
    }
    gateways
}

/// On planetary World maps, select 1-3 well-spaced low-gradient coastal gateways on each
/// large continent (>= 40 cells) and assign a coastal rim barrier to other shore cells on
/// that continent so interior plains drain trans-continentally into major embayments.
fn continental_gateways(d: &Domain<'_>, m: &Mesh, drains: &[Option<Drain>], seed: u64) -> Gateways {
    let n = m.points.len();
    let mut barrier = BitSet::new(n);
    if d.detail != Detail::World || d.spacing < 20_000. {
        return Gateways {
            active: false,
            barrier,
        };
    }
    let land: Vec<u8> = (0..n)
        .map(|i| u8::from(m.active.has(i) && m.sites[i].coast >= 0.))
        .collect();
    let draw = crate::chance::Chance::for_seed(seed, "continental gateways");
    let mut active = false;
    for (_, cells) in m.groups(&land) {
        if pick_continent_gateways(d, m, drains, &draw, &cells, &mut barrier) {
            active = true;
        }
    }
    Gateways { active, barrier }
}

fn pick_continent_gateways(
    d: &Domain<'_>,
    m: &Mesh,
    drains: &[Option<Drain>],
    draw: &crate::chance::Chance,
    cells: &[usize],
    barrier: &mut BitSet,
) -> bool {
    let width = d.bounds.2 - d.bounds.0;
    if cells.len() < 40 {
        return false;
    }
    let mut coasts: Vec<usize> = cells
        .iter()
        .copied()
        .filter(|&i| drains[i].is_some())
        .collect();
    if coasts.len() < 6 {
        return false;
    }
    let span_est = (cells.len() as f64).sqrt() * d.spacing * 1.4;
    let want = if cells.len() >= 350 {
        3
    } else if cells.len() >= 130 {
        2
    } else {
        1
    };
    let min_sep = span_est * 0.48;
    coasts.sort_by(|&a, &b| {
        let cost = |i: usize| {
            let inland_h: f64 = m
                .neighbors(i)
                .filter(|&j| m.sites[j].coast >= 0.)
                .map(|j| m.sites[j].height)
                .fold(0., f64::max);
            m.sites[i].height + 0.5 * inland_h + draw.unit([i as f64, 0.]) * 60.
        };
        cost(a).total_cmp(&cost(b))
    });
    let mut chosen: Vec<usize> = Vec::with_capacity(want);
    for &c in &coasts {
        if chosen.len() >= want {
            break;
        }
        let far_enough = chosen.iter().all(|&g| {
            let mut dx = m.points[g][0] - m.points[c][0];
            if m.wrap {
                dx -= (dx / width).round() * width;
            }
            dx.hypot(m.points[g][1] - m.points[c][1]) >= min_sep
        });
        if far_enough {
            chosen.push(c);
        }
    }
    for c in coasts {
        if !chosen.contains(&c) {
            barrier.add(c);
        }
    }
    true
}

/// True when routing `from -> to` would immediately reverse direction (`> 120°` hairpin
/// turn) into `toward[to]`, preventing sharp U-turn lattice elbows during capture.
fn is_hairpin(m: &Mesh, width: f64, toward: &[Option<usize>], from: usize, to: usize) -> bool {
    let Some(next) = toward[to] else {
        return false;
    };
    let delta = |a: usize, b: usize| {
        let mut dx = m.points[b][0] - m.points[a][0];
        if m.wrap {
            dx -= (dx / width).round() * width;
        }
        [dx, m.points[b][1] - m.points[a][1]]
    };
    let v1 = delta(from, to);
    let v2 = delta(to, next);
    let l1 = v1[0].hypot(v1[1]);
    let l2 = v2[0].hypot(v2[1]);
    l1 > 0. && l2 > 0. && (v1[0] * v2[0] + v1[1] * v2[1]) / (l1 * l2) < -0.5
}
#[cfg(test)]
#[path = "water_tests.rs"]
mod tests;
