//! Fire: heat held in stone. Vein cores form where geothermal heat rises through
//! fractures beneath land, and warm the ground while the conduits stay open; fallen cores
//! arrive in impacts as a finite stock, scattered downwind of the crater and carried down
//! the rivers as gravel. Warmth conducts out from the fractures through rock, further
//! along faults and through rock that holds heat, and the rivers carry it on; where it
//! reaches ice the ice melts.
//!
//! Each landscape takes the form its cause gives it. A vein's warm ground and ember ground
//! are corridors along its fractures, as wide at each point as warmth carries there before
//! falling below their warmth; a fallen core's are a halo about its crater; its debris is
//! a plume downwind, its gravel the rivers below. The thaw belt is the shore just outside
//! the ice that the warmth reaches.
use super::*;
use crate::{
    chance::{Chance, Stride, Walker, Whims},
    climate::Wind,
    forming::{corridor, halo, plume, shore, Carry},
    geography::Upstream,
    hydrology::{IceGeography, WaterNetwork},
    magic_foundations::{MagicSources, Source, SourceBody},
};
use atlas_map::{spatial::Overlay, Position};
#[cfg(test)]
#[path = "fire_tests.rs"]
mod tests;

/// Metres a fracture grows from its vein per degree of the vein's warming, before the
/// extent control.
const FRACTURE_REACH_PER_C: f64 = 15_000.;
/// The turns a growing fracture weighs at each step, in radians.
const FRACTURE_FAN: [f64; 5] = [-0.6, -0.3, 0., 0.3, 0.6];
/// Expected forks per physical metre of fracture (scale-invariant across zoom levels),
/// share of remaining reach a fork takes, and a safety ceiling on fracture branches.
const FORK_RATE_PER_M: f64 = 0.06 / 10_000.;
const FORK_REACH: f64 = 0.6;
const MOST_FRACTURES: usize = 24;
/// Metres warmth carries out from a fracture through ordinary rock before it falls to a
/// third; how much further a fault carries it, at its line.
const WARMTH_REACH_M: f64 = 20_000.;
const FAULT_CARRIES: f64 = 1.6;
/// Degrees of warming that make ground a vein's warm ground, an ember ground about a
/// core, bake the rock hard, melt ice outright, and keep the ground beside ice thawed.
const WARM_GROUND_C: f64 = 0.8;
const EMBER_C: f64 = 3.5;
const BAKE_C: f64 = 2.;
const MELT_C: f64 = 2.5;
const THAW_C: f64 = 0.5;
/// Metres beside the ice its meltwater keeps the warmed ground soaked and thawed.
const THAW_BELT_M: f64 = 8_000.;
/// Degrees of warming a spent vein still leaves in its baked ground, out of the one it
/// held.
const SPENT_RESIDUE: f64 = 0.35;
/// Metres a river carries warmth before it falls to a third, per square root of its
/// discharge in cubic metres a second; warmth below which a river is not warm.
const WARM_WATER_M: f64 = 12_000.;
const WARM_WATER_C: f64 = 0.3;
/// How far downwind a fallen core's debris falls, in crater radii, and how much its fan
/// widens over that distance, as fragments wander off the wind.
const DEBRIS_REACH: f64 = 7.;
const DEBRIS_SPREAD: f64 = 0.35;
/// River length, in crater radii, along which fragments of fallen cores stay in the
/// gravel.
const GRAVEL_REACH: f64 = 9.;

/// Degrees warmer and millimetres wetter a Fire landscape makes the air over it.
pub(super) fn air(kind: LandscapeKind, _strength: f64) -> (f64, f64) {
    match kind {
        LandscapeKind::ActiveVein => (WARM_GROUND_C, 0.),
        LandscapeKind::EmberGround => (EMBER_C, 0.),
        _ => (0., 0.),
    }
}

pub(super) fn realize(
    g: &Ground<'_>,
    terrain: &crate::elevation::Terrain,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let k = g.k();
    let s = &terrain.structure;
    let lithology = crate::structure::Lithology::new(k, s, terrain.seed, terrain.coordinates())?;
    let rock = |p: Point| Ok(lithology.at(p)?.map(|(_, rock)| rock));
    let faults: Vec<_> = s.belts.iter().map(|b| (b.geometry(), b.width)).collect();
    let wind = up.get::<Wind>()?;
    let wind = |p: Point| wind.sample(p).map(|w| w.vector);
    burn(
        g,
        &Inputs {
            sources: &up.get::<MagicSources>()?.records,
            water: up.get()?,
            ice: up.get()?,
            wind: &wind,
            rock: &rock,
            faults: &faults,
        },
        c,
    )
}
/// What Fire reads of the world: the sources, the water and ice it warms, the wind that
/// carries impact debris, the rock at a point and the faults with their widths.
pub(super) struct Inputs<'a> {
    pub sources: &'a [Source],
    pub water: &'a WaterNetwork,
    pub ice: &'a IceGeography,
    pub wind: &'a dyn Fn(Point) -> Option<Point>,
    pub rock: &'a dyn Fn(Point) -> Result<Option<crate::materials::Rock>, String>,
    pub faults: &'a [(Geometry, f64)],
}
pub(super) fn burn(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let rock = Rock::new(g, i)?;
    let mut out = CraftProduct::default();
    let mut heats = vec![];
    for src in i.sources {
        match src.body {
            SourceBody::FracturedRock { warming_c, relict } => {
                let heat = warming_c * c.strength;
                let courses = fractures(g, &rock, src, heat.max(1.) * c.extent)?;
                if courses.is_empty() {
                    continue;
                }
                let line = Geometry::MultiLineString {
                    coordinates: courses
                        .iter()
                        .map(|c| c.iter().copied().map(Position::XY).collect())
                        .collect(),
                };
                // The vein is bound to the fractures it opened.
                out.bindings.push(Source {
                    geometry: line.clone(),
                    ..src.clone()
                });
                heats.push(Heater {
                    source: src.id,
                    at: Seat::Fractures(line),
                    // A spent vein keeps only the residue it baked into its ground.
                    heat: if relict { 1. } else { heat },
                    live: !relict,
                });
            }
            SourceBody::ImpactDebris { stock_kg } => {
                let stock = stock_kg * c.strength;
                if stock > 0. {
                    heats.push(Heater {
                        source: src.id,
                        at: Seat::Crater(src.origin),
                        heat: (stock / 500.).ln_1p() * 0.6,
                        live: true,
                    });
                }
            }
            _ => {}
        }
    }
    let warm = Warmth {
        g,
        rock: &rock,
        heats: &heats,
    };
    landscapes(&warm, i.ice, &mut out)?;
    warm_rivers(&warm, i.water, &mut out)?;
    for src in i.sources {
        if let SourceBody::ImpactDebris { stock_kg } = src.body {
            fallen(g, i, src, stock_kg * c.strength, &mut out)?;
        }
    }
    Ok(out)
}

/// What the rock is at a point: how well it carries heat, and how near a fault.
struct Rock<'a> {
    g: &'a Ground<'a>,
    rock: &'a dyn Fn(Point) -> Result<Option<crate::materials::Rock>, String>,
    faults: &'a [(Geometry, f64)],
    index: Box<dyn atlas_map::spatial::SpatialIndex + 'a>,
}
impl<'a> Rock<'a> {
    fn new(g: &'a Ground<'a>, i: &'a Inputs<'a>) -> Result<Self, String> {
        let lines: Vec<Geometry> = i.faults.iter().map(|(g, _)| g.clone()).collect();
        Ok(Self {
            g,
            rock: i.rock,
            faults: i.faults,
            index: g.k().index(&lines)?,
        })
    }
    /// The nearest fault to `p`: which, and how near, from one on it to nought far off.
    fn fault(&self, p: Point) -> Result<Option<(usize, f64)>, String> {
        let Some((n, d)) = self.index.nearest_with_distance(Position::XY(p))? else {
            return Ok(None);
        };
        let width = self.faults[n].1.max(self.g.mesh_m());
        Ok(Some((n, (-(d / width).powi(2)).exp())))
    }
    /// How far warmth carries through the rock at `p` against ordinary rock.
    fn conduct(&self, p: Point) -> Result<f64, String> {
        Ok((self.rock)(p)?.map_or(1., |r| r.properties().carries_fire))
    }
    /// The strike of the fault nearest `p`, where one lies near.
    fn strike(&self, p: Point) -> Result<Option<(f64, f64)>, String> {
        let Some((n, near)) = self.fault(p)? else {
            return Ok(None);
        };
        let k = self.g.k();
        let line = &self.faults[n].0;
        let length = k.length(line)?.max(1.);
        let at = k.line_fraction(line, Position::XY(p))?;
        let step = (self.g.mesh_m() / length).min(0.5);
        let a = crate::spatial::xy(k.line_at(line, (at - step).max(0.))?);
        let b = crate::spatial::xy(k.line_at(line, (at + step).min(1.))?);
        Ok(Some(((b[1] - a[1]).atan2(b[0] - a[0]), near)))
    }
}

/// Where a heat source sits: a vein's fractures or a fallen core's crater.
enum Seat {
    Fractures(Geometry),
    Crater(Point),
}
impl Seat {
    fn geometry(&self) -> Geometry {
        match self {
            Seat::Fractures(g) => g.clone(),
            Seat::Crater(p) => Geometry::Point {
                coordinates: Position::XY(*p),
            },
        }
    }
}
/// A source of warmth: the source it came from, where it sits, the degrees it warms its
/// seat by, and whether it still burns.
struct Heater {
    source: Id,
    at: Seat,
    heat: f64,
    live: bool,
}
/// The warmth the heat sources put into the ground.
struct Warmth<'a> {
    g: &'a Ground<'a>,
    rock: &'a Rock<'a>,
    heats: &'a [Heater],
}
impl Warmth<'_> {
    /// Metres from its seat at which `heat` falls to `floor`, through rock that carries
    /// it `pace` times as far as ordinary rock.
    fn reach(heat: f64, floor: f64, pace: f64) -> f64 {
        if heat <= floor {
            0.
        } else {
            WARMTH_REACH_M * pace * (heat / floor).ln()
        }
    }
    /// The ground `h` warms at least `floor`: a corridor along a vein's fractures as wide
    /// at each point as the rock there carries the warmth across, with a tongue along each
    /// fault the warmth reaches; a halo about a crater.
    fn shape(&self, h: &Heater, floor: f64) -> Result<Option<Geometry>, String> {
        let k = self.g.k();
        let edge = self.g.edge("fire warmth");
        let conduct = |p: Point| self.rock.conduct(p).unwrap_or(1.);
        match &h.at {
            Seat::Fractures(line) => {
                let width = |p: Point, _: f64| Self::reach(h.heat, floor, conduct(p));
                let mut shapes: Vec<Geometry> =
                    corridor(k, line, &width, &edge)?.into_iter().collect();
                for (fault, _) in self.rock.faults {
                    if k.distance(fault, line)? > WARMTH_REACH_M {
                        continue;
                    }
                    // Along the fault the warmth runs further than across the rock, and
                    // spreads from it as far as the rock beside carries what reaches it.
                    let tongue = |p: Point, _: f64| {
                        let here = Geometry::Point {
                            coordinates: Position::XY(p),
                        };
                        let d = k.distance(line, &here).unwrap_or(f64::INFINITY);
                        let along = WARMTH_REACH_M * conduct(p) * (1. + FAULT_CARRIES);
                        Self::reach(h.heat * (-d / along).exp(), floor, conduct(p))
                    };
                    shapes.extend(corridor(k, fault, &tongue, &edge)?);
                }
                union(k, &shapes)
            }
            Seat::Crater(at) => {
                let reach_m = Self::reach(h.heat, floor, self.rock.conduct(*at)?);
                halo(k, *at, &|_| reach_m, &edge)
            }
        }
    }
    /// The land each live or spent heat source warms at least `floor`.
    fn ground(&self, floor: f64, live: bool) -> Result<Vec<(&Heater, Geometry)>, String> {
        let mut out = vec![];
        for h in self
            .heats
            .iter()
            .filter(|h| h.live == live && h.heat > floor)
        {
            if let Some(ashore) = self
                .shape(h, floor)?
                .map(|s| self.g.ashore(&s))
                .transpose()?
            {
                out.extend(ashore.map(|g| (h, g)));
            }
        }
        Ok(out)
    }
    /// The warmth `heater` puts into ground `d` metres from its seat, where rock carries
    /// it `pace` times as far as ordinary rock.
    fn at(heater: &Heater, d: f64, pace: f64) -> f64 {
        heater.heat * (-d / (WARMTH_REACH_M * pace.max(1e-3))).exp()
    }
}

/// The fractures a vein opens: walkers set out along the vein's arms, seek faults and
/// heat-holding rock, keep to land and fork as they go.
fn fractures(
    g: &Ground<'_>,
    rock: &Rock<'_>,
    src: &Source,
    heat: f64,
) -> Result<Vec<Vec<Point>>, String> {
    let draw = Chance::for_seed(g.seed, "fire fractures").about(&src.id.to_bytes());
    let reach = g.mesh_m() / 3.;
    let budget = heat * FRACTURE_REACH_PER_C / reach;
    let stride = Stride {
        fan: &FRACTURE_FAN,
        whim: 0.6,
        drift: 0.12,
        span: g.mesh_m() * 2.,
    };
    let whims = Whims {
        turn: draw.nth(1),
        drift: draw.nth(2),
    };
    let worth = |p: Point| -> std::io::Result<Option<f64>> {
        let read = || -> Result<Option<f64>, String> {
            if !g.on_land(p)? {
                return Ok(None);
            }
            let fault = rock.fault(p)?.map_or(0., |(_, near)| near);
            let conduct = (rock.rock)(p)?.map_or(1., |r| r.properties().carries_fire);
            Ok(Some(0.8 * fault + 0.3 * (conduct - 1.)))
        };
        read().map_err(std::io::Error::other)
    };
    // Near a fault the vein opens along its strike, both ways; elsewhere along its arms.
    let headings = match rock.strike(src.origin)? {
        Some((strike, near)) if near > 0.25 => vec![strike, strike + std::f64::consts::PI],
        _ => arms(src, &draw),
    };
    // The vein's own arms grow first, then their forks in the order they opened.
    let mut growing: std::collections::VecDeque<(Walker, f64)> = headings
        .into_iter()
        .map(|heading| {
            (
                Walker {
                    point: src.origin,
                    heading,
                },
                budget,
            )
        })
        .collect();
    let fork_prob = 1. - (-reach * FORK_RATE_PER_M).exp();
    let mut courses = vec![];
    let mut n = 0.;
    while let Some((mut walker, steps)) = growing.pop_front() {
        if steps < 1. || courses.len() >= MOST_FRACTURES {
            continue;
        }
        n += 1.;
        let course = walker
            .walk(&stride, whims, n, steps, reach, worth)
            .map_err(|e| e.to_string())?;
        // Each step may open a fork at a constant physical rate per kilometre regardless of
        // mesh spacing, carrying on with part of the remaining reach.
        for (s, p) in course.iter().enumerate().skip(1) {
            if draw.happens([n, s as f64], fork_prob) {
                let side = if draw.happens([s as f64, n], 0.5) {
                    1.
                } else {
                    -1.
                };
                let turn = side * draw.between([n, s as f64], [0.45, 1.0]);
                let mut fork = walker.fork(turn);
                fork.point = *p;
                growing.push_back((fork, (steps - s as f64) * FORK_REACH));
            }
        }
        if course.len() > 1 {
            courses.push(course);
        }
    }
    Ok(courses)
}
/// The headings of a vein's arms, from the vein's own course where it has one.
fn arms(src: &Source, draw: &Chance) -> Vec<f64> {
    let heading = |a: Point, b: Point| (b[1] - a[1]).atan2(b[0] - a[0]);
    let xy = crate::spatial::xy;
    let from_line = |line: &[Position]| (line.len() > 1).then(|| heading(xy(line[0]), xy(line[1])));
    let found: Vec<f64> = match &src.geometry {
        Geometry::MultiLineString { coordinates } => {
            coordinates.iter().filter_map(|c| from_line(c)).collect()
        }
        Geometry::LineString { coordinates } => from_line(coordinates).into_iter().collect(),
        _ => vec![],
    };
    if found.is_empty() {
        let first = draw.angle(src.origin);
        (0..3)
            .map(|k| first + std::f64::consts::TAU * f64::from(k) / 3.)
            .collect()
    } else {
        found
    }
}

/// The ice Fire can melt: caps, glaciers and snowfields.
fn ice_bodies(ice: &IceGeography) -> Vec<&crate::hydrology::HydroFeature> {
    ice.records
        .iter()
        .filter(|r| matches!(r.kind.as_str(), "ice-cap" | "glacier" | "snowfield"))
        .collect()
}
/// The ground the warmth gathered on: the vein's warm ground and the ember ground at its
/// heart, ground spent veins baked, ice the warmth melted and the thaw belt beside it.
fn landscapes(w: &Warmth<'_>, ice: &IceGeography, out: &mut CraftProduct) -> Result<(), String> {
    let k = w.g.k();
    let kinds = [
        (LandscapeKind::ActiveVein, WARM_GROUND_C, true),
        (LandscapeKind::EmberGround, EMBER_C, true),
        (LandscapeKind::SpentVein, SPENT_RESIDUE, false),
    ];
    for (kind, floor, live) in kinds {
        for (h, geometry) in w.ground(floor, live)? {
            let id = Id::v5(h.source, format!("{kind:?}").as_bytes());
            if kind == LandscapeKind::SpentVein {
                out.changes.push(WorldChange::Rock {
                    cause: id,
                    geometry: geometry.clone(),
                    alteration: GroundAlteration::BakedRock,
                });
            }
            out.landscapes.push(Landscape {
                id,
                source: h.source,
                carrier: h.source,
                kind,
                geometry,
                strength: (h.heat / EMBER_C).clamp(0.05, 1.),
                reach_m: WARMTH_REACH_M,
            });
        }
    }
    // Rock a live vein keeps hot is baked hard.
    for (h, geometry) in w.ground(BAKE_C, true)? {
        out.changes.push(WorldChange::Rock {
            cause: Id::v5(h.source, b"baked rock"),
            geometry,
            alteration: GroundAlteration::BakedRock,
        });
    }
    let bodies = ice_bodies(ice);
    if bodies.is_empty() {
        return Ok(());
    }
    // Ice over ground warm enough melts away.
    for (h, warm) in w.ground_beneath(MELT_C)? {
        for body in &bodies {
            let Some(geometry) = areal_overlay(k, &body.geometry, &warm, Overlay::Intersection)?
            else {
                continue;
            };
            out.changes.push(WorldChange::MeltIce {
                cause: Id::v5(body.id, format!("fire melt {}", h.source).as_bytes()),
                ice: body.id,
                geometry,
            });
        }
    }
    // Beside the ice, ground the warmth reaches stays thawed by its meltwater.
    let caps: Vec<Geometry> = bodies.iter().map(|b| b.geometry.clone()).collect();
    let Some(caps) = union(k, &caps)? else {
        return Ok(());
    };
    let Some(beside) = shore(
        k,
        &caps,
        &|_, _| THAW_BELT_M,
        false,
        &w.g.edge("thaw belts"),
    )?
    else {
        return Ok(());
    };
    for (h, warm) in w.ground(THAW_C, true)? {
        let Some(geometry) = areal_overlay(k, &warm, &beside, Overlay::Intersection)? else {
            continue;
        };
        out.landscapes.push(Landscape {
            id: Id::v5(h.source, b"thaw belt"),
            source: h.source,
            carrier: h.source,
            kind: LandscapeKind::ThawBelt,
            geometry,
            strength: (h.heat / EMBER_C).clamp(0.05, 1.),
            reach_m: THAW_BELT_M,
        });
    }
    Ok(())
}
impl Warmth<'_> {
    /// As `ground`, for live sources, including the ground under the sea and the ice: what
    /// a melt reads, since ice stands on land the coast may not show.
    fn ground_beneath(&self, floor: f64) -> Result<Vec<(&Heater, Geometry)>, String> {
        let mut out = vec![];
        for h in self.heats.iter().filter(|h| h.live && h.heat > floor) {
            out.extend(self.shape(h, floor)?.map(|s| (h, s)));
        }
        Ok(out)
    }
}

/// Rivers that cross warm ground carry the warmth downstream, losing it over a distance
/// that grows with the river's size.
fn warm_rivers(w: &Warmth<'_>, water: &WaterNetwork, out: &mut CraftProduct) -> Result<(), String> {
    let k = w.g.k();
    let index: BTreeMap<Id, usize> = water
        .reaches
        .iter()
        .enumerate()
        .map(|(n, r)| (r.id, n))
        .collect();
    let mut carried = vec![0f64; water.reaches.len()];
    for (n, r) in water.reaches.iter().enumerate() {
        // The warmth where the river passes nearest each live source.
        let mut own: f64 = 0.;
        for h in w.heats.iter().filter(|h| h.live) {
            let seat = h.at.geometry();
            let d = k.distance(&r.geometry, &seat)?;
            let [_, on_seat] = k.nearest_points(&r.geometry, &seat)?;
            let pace = w.rock.conduct(crate::spatial::xy(on_seat))?;
            own = own.max(Warmth::at(h, d, pace));
        }
        if own < WARM_GROUND_C {
            continue;
        }
        // Follow the water down, keeping the warmest it arrives with at each reach.
        let (mut at, mut heat) = (Some(n), own);
        while let Some(j) = at {
            if heat <= carried[j] || heat < WARM_WATER_C {
                break;
            }
            carried[j] = heat;
            let reach = &water.reaches[j];
            let length = k.length(&reach.geometry)?;
            heat *= (-length / (WARM_WATER_M * reach.runoff_m3_s.max(0.1).sqrt())).exp();
            at = reach.downstream.and_then(|id| index.get(&id).copied());
        }
    }
    for (r, &heat) in water.reaches.iter().zip(&carried) {
        if heat < WARM_WATER_C {
            continue;
        }
        let id = Id::v5(r.id, b"warm river");
        out.landscapes.push(Landscape {
            id,
            source: id,
            carrier: r.id,
            kind: LandscapeKind::WarmRiver,
            geometry: r.geometry.clone(),
            strength: (heat / EMBER_C).clamp(0.05, 1.),
            reach_m: r.width_m,
        });
        out.changes.push(WorldChange::WarmWater {
            cause: id,
            reach: r.id,
            geometry: r.geometry.clone(),
            warming_c: heat,
        });
    }
    Ok(())
}

/// A fallen core's debris fan, carried downwind of its crater and lobed by the wind's
/// turns, and the river gravel downstream that keeps its fragments.
fn fallen(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    src: &Source,
    stock: f64,
    out: &mut CraftProduct,
) -> Result<(), String> {
    if stock <= 0. {
        return Ok(());
    }
    let k = g.k();
    let radius = src.radius_m.max(g.mesh_m() * 0.3);
    let downwind = |p: Point| Ok(downwind(i.wind, p));
    let carry = Carry {
        reach_m: radius * DEBRIS_REACH,
        step_m: g.mesh_m() / 3.,
        width_m: 2. * radius,
        spread: DEBRIS_SPREAD,
    };
    let Some(fan) = plume(k, &[src.origin], &downwind, carry, &g.edge("fallen debris"))? else {
        return Ok(());
    };
    let Some(fan) = g.ashore(&fan)? else {
        return Ok(());
    };
    out.landscapes.push(Landscape {
        id: Id::v5(src.id, b"debris"),
        source: src.id,
        carrier: src.evidence,
        kind: LandscapeKind::FallenDebris,
        geometry: fan.clone(),
        strength: (stock / 5_000.).ln_1p().clamp(0.05, 1.),
        reach_m: radius,
    });
    gravel(g, i.water, src, radius, &fan, out)
}
/// The rivers that cross a debris fan keep its fragments in their gravel, downstream as
/// far as `GRAVEL_REACH` crater radii.
fn gravel(
    g: &Ground<'_>,
    water: &WaterNetwork,
    src: &Source,
    radius: f64,
    fan: &Geometry,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let k = g.k();
    let index: BTreeMap<Id, usize> = water
        .reaches
        .iter()
        .enumerate()
        .map(|(n, r)| (r.id, n))
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    for (n, r) in water.reaches.iter().enumerate() {
        if !k.relation(&r.geometry, fan, atlas_map::spatial::Predicate::Intersects)? {
            continue;
        }
        let (mut at, mut travelled) = (Some(n), 0.);
        while let Some(i) = at {
            let reach = &water.reaches[i];
            if travelled > radius * GRAVEL_REACH || !seen.insert(reach.id) {
                break;
            }
            let id = Id::v5(src.id, format!("gravel {}", reach.id).as_bytes());
            out.landscapes.push(Landscape {
                id,
                source: src.id,
                carrier: reach.id,
                kind: LandscapeKind::CoreGravel,
                geometry: reach.geometry.clone(),
                strength: (1. - travelled / (radius * GRAVEL_REACH)).clamp(0.05, 1.),
                reach_m: reach.width_m,
            });
            travelled += k.length(&reach.geometry)?;
            at = reach.downstream.and_then(|id| index.get(&id).copied());
        }
    }
    Ok(())
}
