//! What a natural region or a body holds: the earlier products integrated over its shape.
//! The terrain is read at its own sampling over the place's bounds and kept only where
//! the place covers it; its heights give the place's span, its slope and its catena — the
//! share of its ground from floor to crest. The climate is read over each catena
//! position's ground, so a range's crest has its own cold air. Lakes, floodplains, craft
//! landscapes and the coast are measured by exact overlay. Nothing is kept at the reading
//! points once the place is measured.
use super::*;
use crate::structure::Lithology;
use atlas_materials::{Deposit, Rock, SlopePosition};

/// Catena positions, lowest first: the floor, the foot of the slopes, the lower and upper
/// slopes, and the crests. A place's ground falls in the position of its height's fifth
/// between the place's lowest and highest ground.
pub const POSITIONS: [SlopePosition; 5] = [
    SlopePosition::Floor,
    SlopePosition::Footslope,
    SlopePosition::Slope,
    SlopePosition::Slope,
    SlopePosition::Crest,
];
/// Air readings averaged for each catena position: enough that one cold hollow or warm
/// spur moves its position's mean by a few percent.
const AIR_READINGS: usize = 8;
/// Ground readings tallied for dominant rock and deposit: enough that a region's
/// lithology shares converge without querying every terrain pixel of a continent.
const ROCK_READINGS: usize = 128;
/// Maximum sampling grid cells over a sea body: keeps open-ocean depth and air
/// statistics representative without probing hundreds of thousands of ocean pixels.
const SEA_MAX_CELLS: f64 = 4_096.;

fn bounds_overlap(a: Bounds, b: Bounds) -> bool {
    a.2 >= b.0 && b.2 >= a.0 && a.3 >= b.1 && b.3 >= a.1
}

type IndexedShape = (Bounds, Geometry);

fn index_shapes(
    k: &dyn SpatialKernel,
    shapes: impl IntoIterator<Item = Geometry>,
) -> Result<Vec<IndexedShape>, String> {
    shapes.into_iter().map(|g| Ok((k.bounds(&g)?, g))).collect()
}

/// One catena position of a place: its share of the ground, and that ground's mean
/// height, slope and air.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Level {
    pub share: f64,
    pub height_m: f64,
    pub slope: f64,
    pub air: Atmosphere,
}
/// What a place holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conditions {
    /// The air over the place, its positions' air by their shares.
    pub air: Atmosphere,
    pub height_m: f64,
    pub low_m: f64,
    pub high_m: f64,
    /// Metres the ground falls a metre, on average.
    pub slope: f64,
    /// The lowest ground: where water and paths through the place gather.
    pub valley: Point,
    /// The catena, floor to crest.
    pub catena: [Level; 5],
    pub crust: Option<Crust>,
    pub rock: Option<Rock>,
    /// The deposit over most of the place, and its mean depth where it lies.
    pub laid: Option<Deposit>,
    pub laid_m: f64,
    /// Shares of the place under lakes and under a river's floods.
    pub lake: f64,
    pub floodplain: f64,
    pub coast_km: f64,
    /// Whether the place holds or meets water that leaves only by drying: a salt lake, a
    /// salt pan, an old lake bed.
    pub closed: bool,
    /// The share of the place each craft's landscape covers.
    pub crafts: Vec<(SupportKind, f64)>,
    /// Twice the area over the perimeter: how far a slope can run inside the place.
    pub half_width_m: f64,
}
impl Conditions {
    /// The catena position of ground at `height_m` in this place.
    pub fn position_at(&self, height_m: f64) -> usize {
        position(height_m, self.low_m, self.high_m)
    }
    /// The height at which catena position `l` begins: each position holds a fifth of the
    /// place's span of height.
    pub fn level_floor_m(&self, l: usize) -> f64 {
        self.low_m + (self.high_m - self.low_m) * l as f64 / 5.
    }
    /// Metres from the sea of the place's ground on average: half its half-width where
    /// it meets the coast, beyond any sea's reach where it does not.
    pub fn coast_m(&self) -> f64 {
        if self.coast_km > 0. {
            self.half_width_m * 0.5
        } else {
            f64::INFINITY
        }
    }
    /// The share of the place a craft's landscape covers.
    pub fn craft(&self, kind: SupportKind) -> f64 {
        self.crafts.iter().find(|c| c.0 == kind).map_or(0., |c| c.1)
    }
}
fn position(h: f64, low: f64, high: f64) -> usize {
    if high - low <= 0. {
        return 0;
    }
    (((h - low) / (high - low) * 5.).floor() as usize).min(4)
}
/// The earlier products a place is measured from, gathered once for a map.
pub(super) struct Measure<'a> {
    pub d: &'a Domain<'a>,
    terrain: crate::elevation::Evaluator<'a>,
    lithology: Lithology<'a>,
    /// Each landmass's coast buffered by 1 m, indexed by bounds.
    coast_near: Vec<IndexedShape>,
    lakes: Vec<IndexedShape>,
    floodplains: Vec<IndexedShape>,
    crafts: Vec<(SupportKind, Vec<IndexedShape>)>,
    /// Water that leaves only by drying.
    closed: Vec<IndexedShape>,
    crests: Vec<Point>,
}
impl<'a> Measure<'a> {
    pub fn new(d: &'a Domain<'a>, closed: Vec<Geometry>) -> Result<Self, String> {
        let k = d.k;
        let land: Vec<Geometry> = d
            .terrain
            .continents
            .land
            .iter()
            .map(|l| l.geometry.clone())
            .collect();
        let mut coast_near = vec![];
        if let Some(land_union) = union(k, &land)? {
            for poly in parts(land_union) {
                if let Some(edge) = k.boundary(&poly)? {
                    if let Some(near) = k.buffer(&edge, 1.)? {
                        coast_near.push((k.bounds(&near)?, near));
                    }
                }
            }
        }
        let mut closed_shapes = closed;
        closed_shapes.extend(
            d.supports(&[SupportKind::Lake])
                .filter(|s| s.saline)
                .map(|s| s.geometry.clone()),
        );
        let mut crafts = Vec::with_capacity(CRAFTS.len());
        for kind in CRAFTS {
            let indexed = index_shapes(k, d.supports(&[kind]).map(|s| s.geometry.clone()))?;
            if !indexed.is_empty() {
                crafts.push((kind, indexed));
            }
        }
        Ok(Self {
            d,
            terrain: d.terrain.evaluator(k)?,
            lithology: Lithology::new(
                k,
                &d.terrain.structure,
                d.terrain.seed,
                d.terrain.coordinates(),
            )?,
            coast_near,
            lakes: index_shapes(
                k,
                d.supports(&[SupportKind::Lake]).map(|s| s.geometry.clone()),
            )?,
            floodplains: index_shapes(
                k,
                d.supports(&[SupportKind::Floodplain])
                    .map(|s| s.geometry.clone()),
            )?,
            crafts,
            closed: index_shapes(k, closed_shapes)?,
            crests: d
                .terrain
                .forms
                .forms
                .iter()
                .filter(|f| f.kind.crested())
                .flat_map(|f| f.ridges.nodes.values().copied())
                .collect(),
        })
    }
    /// What land place `g` holds.
    pub fn of(&self, g: &Geometry) -> Result<Conditions, String> {
        self.of_place(g, false)
    }
    /// What body `g` of `kind` holds.
    pub fn of_body(&self, g: &Geometry, kind: BodyKind) -> Result<Conditions, String> {
        self.of_place(g, kind.sea())
    }
    fn of_place(&self, g: &Geometry, sea: bool) -> Result<Conditions, String> {
        let k = self.d.k;
        let km2 = k.area(g)? / 1e6;
        let bounds = k.bounds(g)?;
        let edge = k.boundary(g)?;
        let perimeter = match &edge {
            Some(e) => k.length(e)?,
            None => 0.,
        };
        let shape = PlaceShape {
            geometry: g,
            bounds,
            edge: edge.as_ref(),
            km2,
            sea,
        };
        let ground = self.ground(g, bounds, sea)?;
        let mut c = Conditions {
            half_width_m: if perimeter > 0. {
                2. * km2 * 1e6 / perimeter
            } else {
                0.
            },
            ..Conditions::default()
        };
        self.span(&mut c, &shape, &ground)?;
        self.catena(&mut c, &ground)?;
        if !sea {
            self.rock(&mut c, &ground)?;
        }
        self.overlays(&mut c, &shape)?;
        Ok(c)
    }
    /// The place's heights — the span over the ground read, and crests the reading may
    /// fall between — its mean slope, and its lowest ground.
    fn span(
        &self,
        c: &mut Conditions,
        place: &PlaceShape<'_>,
        ground: &[Reading],
    ) -> Result<(), String> {
        let k = self.d.k;
        let g = place.geometry;
        let g_bounds = place.bounds;
        let heights: Vec<f64> = ground.iter().map(|r| r.height).collect();
        c.low_m = heights.iter().copied().fold(f64::INFINITY, f64::min);
        c.high_m = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if !place.sea {
            let near: Vec<Point> = self
                .crests
                .iter()
                .copied()
                .filter(|p| {
                    p[0] >= g_bounds.0
                        && p[0] <= g_bounds.2
                        && p[1] >= g_bounds.1
                        && p[1] <= g_bounds.3
                })
                .collect();
            if !near.is_empty() {
                let probes: Vec<Position> = near.iter().map(|&p| Position::XY(p)).collect();
                for (i, on) in k.covers_points(g, &probes)?.into_iter().enumerate() {
                    if on {
                        let h = self.terrain.height(near[i], self.d.fidelity())?;
                        c.high_m = c.high_m.max(h);
                    }
                }
            }
        }
        let n = ground.len() as f64;
        c.height_m = heights.iter().sum::<f64>() / n;
        c.slope = ground.iter().map(|r| r.slope).sum::<f64>() / n;
        c.valley = ground
            .iter()
            .min_by(|a, b| a.height.total_cmp(&b.height))
            .map(|r| r.at)
            .expect("a place has ground");
        Ok(())
    }
    /// The catena: each level's ground, and the air over it; the place's air, its levels'
    /// by their shares.
    fn catena(&self, c: &mut Conditions, ground: &[Reading]) -> Result<(), String> {
        let n = ground.len() as f64;
        let mut by: [Vec<&Reading>; 5] = Default::default();
        for r in ground {
            by[position(r.height, c.low_m, c.high_m)].push(r);
        }
        for (slot, cells) in by.iter().enumerate().filter(|(_, c)| !c.is_empty()) {
            let m = cells.len() as f64;
            let stride = cells.len().div_ceil(AIR_READINGS);
            let airs = cells
                .iter()
                .step_by(stride)
                .map(|r| {
                    let mut air = (self.d.climate)(r.at)?;
                    if let Some((_, spray)) = self.d.presences.strongest(
                        self.d.k,
                        crate::resolution::EffectMedium::Spray,
                        r.at,
                    )? {
                        air.annual_mm += SPRAY_DRIP_MM * spray;
                        air.fog = (air.fog + SPRAY_FOG_BOOST * spray).clamp(0., 1.);
                    }
                    if let Some((_, aura)) = self.d.presences.strongest(
                        self.d.k,
                        crate::resolution::EffectMedium::CraftAura,
                        r.at,
                    )? {
                        air.fog = (air.fog + 0.06 * aura).clamp(0., 1.);
                    }
                    Ok(air)
                })
                .collect::<Result<Vec<_>, String>>()?;
            c.catena[slot] = Level {
                share: m / n,
                height_m: cells.iter().map(|r| r.height).sum::<f64>() / m,
                slope: cells.iter().map(|r| r.slope).sum::<f64>() / m,
                air: mean_air(&airs),
            };
        }
        let shares: Vec<(f64, Atmosphere)> = c.catena.iter().map(|p| (p.share, p.air)).collect();
        c.air = weighted_air(&shares);
        Ok(())
    }
    /// The rock under most of the place, and the deposit over most of it with its mean
    /// depth where it lies; the first of equals in the order the ground was read.
    fn rock(&self, c: &mut Conditions, ground: &[Reading]) -> Result<(), String> {
        let mut rocks: Vec<Tally<Bedrock>> = vec![];
        let mut laid: Vec<Tally<Option<Deposit>>> = vec![];
        let stride = ground.len().div_ceil(ROCK_READINGS).max(1);
        for r in ground.iter().step_by(stride) {
            let rock = match self.lithology.at(r.at)? {
                Some((c, r)) => (Some(c), Some(r)),
                None => (None, None),
            };
            tally(&mut rocks, rock, 0.);
            let deposit = self
                .d
                .deposits
                .iter()
                .filter_map(|field| field.deposit_at(r.at))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            tally(&mut laid, deposit.map(|x| x.0), deposit.map_or(0., |x| x.1));
        }
        if let Some(t) = most(&rocks) {
            (c.crust, c.rock) = t.key;
        }
        if let Some(t) = most(&laid) {
            c.laid = t.key;
            c.laid_m = if t.key.is_some() {
                t.metres / t.count as f64
            } else {
                0.
            };
        }
        Ok(())
    }
    /// Water, the coast, the crafts and closed hollows, by overlay.
    fn overlays(&self, c: &mut Conditions, place: &PlaceShape<'_>) -> Result<(), String> {
        let (g, b, km2) = (place.geometry, place.bounds, place.km2);
        if !place.sea {
            c.lake = self.overlap_share(g, b, &self.lakes, km2)?;
            c.floodplain = self.overlap_share(g, b, &self.floodplains, km2)?;
            if c.floodplain > 0. && c.laid.is_none() {
                c.laid = Some(Deposit::Alluvium);
            }
        }
        for (kind, indexed) in &self.crafts {
            let s = self.overlap_share(g, b, indexed, km2)?;
            if s > 0. {
                c.crafts.push((*kind, s));
            }
        }
        if !place.sea {
            if let Some(edge) = place.edge {
                c.coast_km = self.coast_length_km(edge, b)?;
            }
            c.closed = self.intersects_any(g, b, &self.closed)?;
        }
        Ok(())
    }
    fn overlap_share(
        &self,
        g: &Geometry,
        g_bounds: Bounds,
        shapes: &[IndexedShape],
        km2: f64,
    ) -> Result<f64, String> {
        if shapes.is_empty() || km2 <= 0. {
            return Ok(0.);
        }
        let hits: Vec<Geometry> = shapes
            .iter()
            .filter(|(b, _)| bounds_overlap(g_bounds, *b))
            .map(|(_, s)| s.clone())
            .collect();
        if hits.is_empty() {
            return Ok(0.);
        }
        Ok((self.d.k.intersection_areas(g, &hits)?.iter().sum::<f64>() / 1e6 / km2).min(1.))
    }
    fn coast_length_km(&self, edge: &Geometry, g_bounds: Bounds) -> Result<f64, String> {
        let k = self.d.k;
        let hits: Vec<Geometry> = self
            .coast_near
            .iter()
            .filter(|(b, _)| bounds_overlap(g_bounds, *b))
            .map(|(_, s)| s.clone())
            .collect();
        let near = match hits.len() {
            0 => return Ok(0.),
            1 => hits.into_iter().next(),
            _ => union(k, &hits)?,
        };
        let Some(near) = near else {
            return Ok(0.);
        };
        match k.overlay(edge, &near, Overlay::Intersection)? {
            Some(s) => Ok(k.length(&s)? / 1e3),
            None => Ok(0.),
        }
    }
    fn intersects_any(
        &self,
        g: &Geometry,
        g_bounds: Bounds,
        shapes: &[IndexedShape],
    ) -> Result<bool, String> {
        let k = self.d.k;
        for (b, w) in shapes {
            if bounds_overlap(g_bounds, *b)
                && k.relation(g, w, atlas_map::spatial::Predicate::Intersects)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// The terrain read at its own sampling over `g`, with each reading's slope derived
    /// from neighbouring grid readings (falling back to local finite differences for
    /// isolated cells).
    fn ground(&self, g: &Geometry, b: Bounds, sea: bool) -> Result<Vec<Reading>, String> {
        let base = self.d.fidelity();
        let step = if sea {
            let cells = ((b.2 - b.0) / base).max(1.) * ((b.3 - b.1) / base).max(1.);
            base * (cells / SEA_MAX_CELLS).sqrt().max(1.)
        } else {
            base
        };
        let cols = (((b.2 - b.0) / step).ceil() as usize).max(1);
        let rows = (((b.3 - b.1) / step).ceil() as usize).max(1);
        let dx_cell = (b.2 - b.0) / cols as f64;
        let dy_cell = (b.3 - b.1) / rows as f64;
        let points: Vec<Point> = (0..rows)
            .flat_map(|r| {
                (0..cols).map(move |c| {
                    [
                        b.0 + (c as f64 + 0.5) * dx_cell,
                        b.1 + (r as f64 + 0.5) * dy_cell,
                    ]
                })
            })
            .collect();
        let probes: Vec<Position> = points.iter().map(|&p| Position::XY(p)).collect();
        let inside = self.d.k.covers_points(g, &probes)?;
        let f = self.d.fidelity();
        let mut heights = vec![f64::NAN; points.len()];
        let mut count = 0usize;
        for (i, &p) in points.iter().enumerate() {
            if inside[i] {
                heights[i] = self.terrain.height(p, f)?;
                count += 1;
            }
        }
        if count == 0 {
            let p = match self.d.k.interior_position(g)? {
                Position::XY(p) => p,
                Position::XYZ([x, y, _]) => [x, y],
            };
            return Ok(vec![self.reading(p, step)?]);
        }
        let grid = HeightGrid {
            cols,
            rows,
            dx_cell,
            dy_cell,
            step,
            inside: &inside,
            heights: &heights,
            points: &points,
        };
        self.readings_from_grid(&grid, count)
    }
    fn readings_from_grid(
        &self,
        grid: &HeightGrid<'_>,
        count: usize,
    ) -> Result<Vec<Reading>, String> {
        let mut out = Vec::with_capacity(count);
        for r in 0..grid.rows {
            for c in 0..grid.cols {
                let idx = r * grid.cols + c;
                if !grid.inside[idx] {
                    continue;
                }
                let p = grid.points[idx];
                let dx = self.axis_grad_x(grid, c, r)?;
                let dy = self.axis_grad_y(grid, c, r)?;
                out.push(Reading {
                    at: p,
                    height: grid.heights[idx],
                    slope: dx.hypot(dy),
                });
            }
        }
        Ok(out)
    }
    fn axis_grad_x(&self, grid: &HeightGrid<'_>, c: usize, r: usize) -> Result<f64, String> {
        let idx = r * grid.cols + c;
        let left = c > 0 && grid.inside[idx - 1];
        let right = c + 1 < grid.cols && grid.inside[idx + 1];
        if left && right {
            return Ok((grid.heights[idx + 1] - grid.heights[idx - 1]) / (2. * grid.dx_cell));
        }
        if right {
            return Ok((grid.heights[idx + 1] - grid.heights[idx]) / grid.dx_cell);
        }
        if left {
            return Ok((grid.heights[idx] - grid.heights[idx - 1]) / grid.dx_cell);
        }
        let p = grid.points[idx];
        let f = self.d.fidelity();
        let half = grid.step * 0.5;
        Ok((self.terrain.height([p[0] + half, p[1]], f)?
            - self.terrain.height([p[0] - half, p[1]], f)?)
            / grid.step)
    }
    fn axis_grad_y(&self, grid: &HeightGrid<'_>, c: usize, r: usize) -> Result<f64, String> {
        let idx = r * grid.cols + c;
        let down = r > 0 && grid.inside[idx - grid.cols];
        let up = r + 1 < grid.rows && grid.inside[idx + grid.cols];
        if down && up {
            return Ok(
                (grid.heights[idx + grid.cols] - grid.heights[idx - grid.cols])
                    / (2. * grid.dy_cell),
            );
        }
        if up {
            return Ok((grid.heights[idx + grid.cols] - grid.heights[idx]) / grid.dy_cell);
        }
        if down {
            return Ok((grid.heights[idx] - grid.heights[idx - grid.cols]) / grid.dy_cell);
        }
        let p = grid.points[idx];
        let f = self.d.fidelity();
        let half = grid.step * 0.5;
        Ok((self.terrain.height([p[0], p[1] + half], f)?
            - self.terrain.height([p[0], p[1] - half], f)?)
            / grid.step)
    }
    fn reading(&self, p: Point, step: f64) -> Result<Reading, String> {
        let f = self.d.fidelity();
        let h = |q: Point| self.terrain.height(q, f);
        let height = h(p)?;
        let half = step * 0.5;
        let dx = (h([p[0] + half, p[1]])? - h([p[0] - half, p[1]])?) / step;
        let dy = (h([p[0], p[1] + half])? - h([p[0], p[1] - half])?) / step;
        Ok(Reading {
            at: p,
            height,
            slope: dx.hypot(dy),
        })
    }
}
struct PlaceShape<'a> {
    geometry: &'a Geometry,
    bounds: Bounds,
    edge: Option<&'a Geometry>,
    km2: f64,
    sea: bool,
}
struct HeightGrid<'a> {
    cols: usize,
    rows: usize,
    dx_cell: f64,
    dy_cell: f64,
    step: f64,
    inside: &'a [bool],
    heights: &'a [f64],
    points: &'a [Point],
}
/// The craft landscapes a place can hold.
pub(super) const CRAFTS: [SupportKind; 7] = [
    SupportKind::Fire,
    SupportKind::Aurora,
    SupportKind::Pressure,
    SupportKind::Greenwood,
    SupportKind::Salt,
    SupportKind::Veil,
    SupportKind::Hallowed,
];
/// The crust and rock under some ground, where the lithology holds it.
type Bedrock = (Option<Crust>, Option<Rock>);
/// How much of a place's ground holds one thing, and how deep it lies there.
#[derive(Clone, Copy)]
struct Tally<K> {
    key: K,
    count: usize,
    metres: f64,
}
fn tally<K: PartialEq>(tallies: &mut Vec<Tally<K>>, key: K, metres: f64) {
    match tallies.iter_mut().find(|t| t.key == key) {
        Some(t) => {
            t.count += 1;
            t.metres += metres;
        }
        None => tallies.push(Tally {
            key,
            count: 1,
            metres,
        }),
    }
}
/// The tally holding most ground, the first of equals.
fn most<K: Copy>(tallies: &[Tally<K>]) -> Option<Tally<K>> {
    (0..tallies.len())
        .max_by_key(|&i| (tallies[i].count, std::cmp::Reverse(i)))
        .map(|i| tallies[i])
}
struct Reading {
    at: Point,
    height: f64,
    slope: f64,
}
fn mean_air(airs: &[Atmosphere]) -> Atmosphere {
    let w = 1. / airs.len().max(1) as f64;
    weighted_air(&airs.iter().map(|a| (w, *a)).collect::<Vec<_>>())
}
/// Air mixed by weights summing to one.
pub(crate) fn weighted_air(parts: &[(f64, Atmosphere)]) -> Atmosphere {
    let total: f64 = parts.iter().map(|p| p.0).sum();
    if total <= 0. {
        return Atmosphere::default();
    }
    let mut a = Atmosphere::default();
    for &(w, x) in parts {
        let w = w / total;
        a.mean_c += w * x.mean_c;
        a.seasonal_range_c += w * x.seasonal_range_c;
        a.annual_mm += w * x.annual_mm;
        a.demand_mm += w * x.demand_mm;
        a.seasonal_contrast += w * x.seasonal_contrast;
        a.fog += w * x.fog;
    }
    a
}

const SPRAY_DRIP_MM: f64 = 320.;
const SPRAY_FOG_BOOST: f64 = 0.65;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        continents::{Continents, LandOrigin, Landmass},
        landforms::Landforms,
        resolution::{Effect, EffectMedium, FamilyKey, Presences, RoleSet, Subject, SubjectSet},
        spatial::Graph,
        structure::{Province, Structure},
    };
    use atlas_map::regions::rectangle;
    use atlas_spatial::geometry::NativeGeos;
    use std::rc::Rc;
    use std::sync::Arc;

    #[test]
    fn spray_presence_additively_raises_fog_and_moisture_inside_gorge_plume() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 2_000., 1_000.);
        let cover = rectangle(Bounds(-500., -500., 2_500., 1_500.));
        let terrain = Terrain {
            earthworks: vec![],
            belt_width: None,
            wavelength: 10_000.,
            sampling_metres: Some(25.),
            adaptive_multiplier: Some(1),
            geography: None,
            constructed: true,
            local: false,
            frame,
            footprint: None,
            seed: 17,
            roughness: 0.05,
            continents: Arc::new(Continents {
                land: vec![Arc::new(Landmass {
                    id: Id::from_name("gorge-land"),
                    origin: LandOrigin::Continental,
                    geometry: cover.clone(),
                    pinned: false,
                    reaches: Vec::new(),
                })],
                ..Default::default()
            }),
            structure: Arc::new(Structure {
                provinces: vec![Arc::new(Province {
                    pinned: false,
                    id: Id::from_name("gorge-prov"),
                    parent: Id::NIL,
                    geometry: cover,
                    center: [1_000., 500.],
                    crust: Crust::Shield,
                    bearing: 0.,
                    length: 3_000.,
                    corridors: Graph::default(),
                })],
                belts: vec![],
            }),
            forms: Arc::new(Landforms::default()),
            anchors: vec![],
            grades: vec![],
            parent: None,
            ..Terrain::default()
        };

        let plume_box = rectangle(Bounds(400., 300., 900., 700.));
        let fall_id = Id::from_name("mist-falls");
        let fall = Subject::new(
            fall_id,
            "waterfall",
            Geometry::Point {
                coordinates: Position::XY([450., 500.]),
            },
            0_u8,
        )
        .with_roles(
            RoleSet::default()
                .with_locus([450., 500.], 10.)
                .with_effect(
                    Effect::new(EffectMedium::Spray, [450., 500.], 450., 0.85)
                        .with_footprint(plume_box),
                ),
        );
        let set = SubjectSet::from_subjects(vec![fall]);
        let presences = Rc::new(Presences::gather([set
            .presences(FamilyKey::Cascades)
            .unwrap()]));

        let climate = |_: Point| {
            Ok(Atmosphere {
                mean_c: 12.,
                seasonal_range_c: 10.,
                annual_mm: 800.,
                demand_mm: 950.,
                seasonal_contrast: 0.2,
                fog: 0.10,
            })
        };
        let dom = Domain::new(
            &k,
            &terrain,
            crate::ecology::Detail::City,
            Lineage::of_world(17),
            &[],
            &climate,
        )
        .unwrap()
        .with_presences(presences);

        let measure = Measure::new(&dom, vec![]).unwrap();
        let misty_gorge = measure
            .of(&rectangle(Bounds(500., 400., 800., 600.)))
            .unwrap();
        let dry_bench = measure
            .of(&rectangle(Bounds(1_300., 400., 1_600., 600.)))
            .unwrap();

        assert!(
            misty_gorge.air.fog > dry_bench.air.fog + 0.25,
            "spray plume must raise gorge fog ({:.2} vs {:.2})",
            misty_gorge.air.fog,
            dry_bench.air.fog
        );
        assert!(
            misty_gorge.air.moisture() > dry_bench.air.moisture() + 0.20,
            "spray drip and fog must raise ecological moisture ({:.2} vs {:.2})",
            misty_gorge.air.moisture(),
            dry_bench.air.moisture()
        );
    }
}
