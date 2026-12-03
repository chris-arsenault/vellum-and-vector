//! Fire: heat held in stone. Vein cores form where geothermal heat rises through
//! fractures beneath land, and warm the ground while the conduits stay open; fallen cores
//! arrive in impacts as a finite stock, scattered downwind of the crater and carried down
//! the rivers as gravel. Warmth conducts through rock, more along faults and through
//! rock that holds heat, and the rivers carry it on; where it reaches ice the ice melts.
use super::{
    lattice::{Lattice, Region},
    *,
};
use crate::{
    chance::{Chance, Front, Noise, Stride, Walker, Whims},
    climate::Wind,
    geography::Upstream,
    hydrology::{IceGeography, WaterNetwork},
    magic_foundations::{MagicSources, SourceBody},
    structure::Material,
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
/// The chance a fracture forks at a step of a third of a station, how much of its
/// remaining reach a fork takes with it, and the most fractures one vein opens.
const FORK_CHANCE: f64 = 0.06;
const FORK_REACH: f64 = 0.6;
const MOST_FRACTURES: usize = 24;
/// Metres warmth carries through ordinary rock before it falls to a third; faults and
/// heat-holding rock carry it further.
const WARMTH_REACH_M: f64 = 20_000.;
/// How unevenly warmth advances: toward one it runs ahead along open rock and hangs back
/// elsewhere, leaving tongues and pockets.
const WARMTH_ROUGHNESS: f64 = 0.6;
/// Degrees of warming that make ground a vein's warm ground, an ember ground about a
/// core, bake the rock hard, and melt ice outright.
const WARM_GROUND_C: f64 = 0.8;
const EMBER_C: f64 = 3.5;
const BAKE_C: f64 = 2.;
const MELT_C: f64 = 2.5;
/// Degrees of warming a spent vein still leaves in its baked ground.
const SPENT_RESIDUE: f64 = 0.35;
/// Metres a river carries warmth before it falls to a third, per square root of its
/// discharge in cubic metres a second.
const WARM_WATER_M: f64 = 12_000.;
/// Particles of impact debris thrown from a crater, and how far downwind they fall in
/// crater radii.
const DEBRIS_PARTICLES: usize = 48;
const DEBRIS_REACH: [f64; 2] = [2., 7.];
/// River length, in crater radii, along which fragments of fallen cores stay in the
/// gravel.
const GRAVEL_REACH: f64 = 9.;

pub(super) fn realize(
    g: &Ground<'_>,
    terrain: &crate::elevation::Terrain,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let k = g.d.kernel;
    let s = &terrain.structure;
    let provinces = k.index(
        &s.provinces
            .iter()
            .map(|p| p.geometry.clone())
            .collect::<Vec<_>>(),
    )?;
    let material = |p: Point| {
        Ok(provinces
            .nearest(Position::XY(p))?
            .map(|n| s.provinces[n].material))
    };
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
            material: &material,
            faults: &faults,
        },
        c,
    )
}
/// What Fire reads of the world: the sources, the water and ice it warms, the wind that
/// carries impact debris, the rock at a point and the faults with their widths.
pub(super) struct Inputs<'a> {
    pub sources: &'a [crate::magic_foundations::Source],
    pub water: &'a WaterNetwork,
    pub ice: &'a IceGeography,
    pub wind: &'a dyn Fn(Point) -> Option<Point>,
    pub material: &'a dyn Fn(Point) -> Result<Option<Material>, String>,
    pub faults: &'a [(Geometry, f64)],
}
pub(super) fn burn(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let l = Lattice::new(g);
    let rock = Rock::new(g, i)?;
    let mut out = CraftProduct::default();
    let mut heat = Heat {
        warmth: vec![0.; l.len()],
        spent: vec![0.; l.len()],
    };
    for src in i.sources {
        match src.body {
            SourceBody::FracturedRock { .. } => {
                out.bindings.extend(heat.vein(&l, &rock, src, c)?);
            }
            SourceBody::ImpactDebris { stock_kg } => {
                heat.core(&l, &rock, src, stock_kg * c.strength);
            }
            _ => {}
        }
    }
    let ice_cover = IceCover::new(g, &l, i.ice)?;
    landscapes(&l, &heat, &ice_cover, &mut out)?;
    warm_rivers(g, &l, i.water, &heat.warmth, &mut out)?;
    for src in i.sources {
        if let SourceBody::ImpactDebris { stock_kg } = src.body {
            fallen(&l, i, src, stock_kg * c.strength, &mut out)?;
        }
    }
    out.field = Some(l.field(&heat.warmth));
    out.air = Some(l.air(&heat.warmth, &vec![0.; l.len()]));
    Ok(out)
}

/// The warmth live veins and fallen cores put into each station's ground, and the
/// residue spent veins leave in it.
struct Heat {
    warmth: Vec<f64>,
    spent: Vec<f64>,
}
impl Heat {
    /// Open a vein's fractures and conduct its warmth from them; a spent vein leaves
    /// only its residue. The vein is bound to the fractures it opened.
    fn vein(
        &mut self,
        l: &Lattice<'_, '_>,
        rock: &Rock,
        src: &crate::magic_foundations::Source,
        c: &CraftControls,
    ) -> Result<Option<crate::magic_foundations::Source>, String> {
        let SourceBody::FracturedRock { warming_c, relict } = src.body else {
            return Ok(None);
        };
        let heat = warming_c * c.strength;
        let courses = fractures(l, rock, src, heat.max(1.) * c.extent)?;
        if courses.is_empty() {
            return Ok(None);
        }
        let field = conduct(l, rock, &stations_on(l, &courses), src.id);
        let (target, level) = if relict {
            (&mut self.spent, 1.)
        } else {
            (&mut self.warmth, heat)
        };
        for (t, f) in target.iter_mut().zip(&field) {
            *t += level * f;
        }
        Ok(Some(crate::magic_foundations::Source {
            geometry: Geometry::MultiLineString {
                coordinates: courses
                    .iter()
                    .map(|c| c.iter().copied().map(Position::XY).collect())
                    .collect(),
            },
            ..src.clone()
        }))
    }
    /// A fallen core warms the ground about its crater for as long as its stock lasts.
    fn core(
        &mut self,
        l: &Lattice<'_, '_>,
        rock: &Rock,
        src: &crate::magic_foundations::Source,
        stock: f64,
    ) {
        let Some(i) = l.station(src.origin) else {
            return;
        };
        let heat = (stock / 500.).ln_1p() * 0.6;
        for (t, f) in self.warmth.iter_mut().zip(conduct(l, rock, &[i], src.id)) {
            *t += heat * f;
        }
    }
}

/// What the rock is at each station: how well it carries heat, and how near a fault.
struct Rock {
    conduct: Vec<f64>,
    fault: Vec<f64>,
    noise: Noise,
    /// Each fault's course and width.
    courses: Vec<(Vec<Point>, f64)>,
}
impl Rock {
    /// The strike of the fault nearest `p` and how near it lies, from one on it to
    /// nought far off.
    fn strike(&self, p: Point, spacing: f64) -> Option<(f64, f64)> {
        let mut best: Option<(f64, f64, f64)> = None;
        for (course, width) in &self.courses {
            for w in course.windows(2) {
                let [a, b] = [w[0], w[1]];
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let length2 = (dx * dx + dy * dy).max(1.);
                let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length2).clamp(0., 1.);
                let d = (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy);
                if best.is_none_or(|(near, _, _)| d < near) {
                    best = Some((d, dy.atan2(dx), width.max(spacing)));
                }
            }
        }
        best.map(|(d, heading, width)| (heading, (-(d / width).powi(2)).exp()))
    }
    fn new(g: &Ground<'_>, inputs: &Inputs<'_>) -> Result<Self, String> {
        let k = g.d.kernel;
        let lines: Vec<_> = inputs.faults.iter().map(|(g, _)| g.clone()).collect();
        let faults = k.index(&lines)?;
        let mut conduct = vec![0.; g.m.points.len()];
        let mut fault = vec![0.; g.m.points.len()];
        for i in (0..g.m.points.len()).filter(|&i| g.m.active.has(i)) {
            let p = g.m.points[i];
            conduct[i] = match (inputs.material)(p)? {
                Some(Material::Volcanic) => 1.5,
                Some(Material::Metamorphic) => 1.25,
                Some(Material::Sedimentary) => 0.85,
                Some(Material::Shield) => 0.7,
                _ => 1.,
            };
            let here = Geometry::Point {
                coordinates: Position::XY(p),
            };
            if let Some(n) = faults.nearest(Position::XY(p))? {
                let d = k.distance(&lines[n], &here)?;
                let width = inputs.faults[n].1.max(g.d.spacing);
                fault[i] = (-(d / width).powi(2)).exp();
            }
        }
        Ok(Self {
            conduct,
            fault,
            noise: Noise::new(Chance::for_seed(g.seed, "fire rock"), g.d.spacing * 2., 5),
            courses: inputs
                .faults
                .iter()
                .map(|(line, width)| {
                    let course = crate::spatial::trace_paths(line)
                        .into_iter()
                        .flatten()
                        .map(crate::spatial::xy)
                        .collect();
                    (course, *width)
                })
                .collect(),
        })
    }
    /// How readily warmth passes into a station: rock, faults and the rock's own grain.
    fn pace(&self, g: &Ground<'_>, i: usize) -> f64 {
        self.conduct[i] * (1. + 1.6 * self.fault[i]) * (0.4 + 1.2 * self.noise.unit(g.m.points[i]))
    }
}

/// The fractures a vein opens: walkers set out along the vein's arms, seek faults and
/// heat-holding rock, keep to land and fork as they go.
fn fractures(
    l: &Lattice<'_, '_>,
    rock: &Rock,
    src: &crate::magic_foundations::Source,
    heat: f64,
) -> Result<Vec<Vec<Point>>, String> {
    let draw = Chance::for_seed(l.g.seed, "fire fractures").about(&src.id.to_bytes());
    let reach = l.spacing() / 3.;
    let budget = heat * FRACTURE_REACH_PER_C / reach;
    let stride = Stride {
        fan: &FRACTURE_FAN,
        whim: 0.6,
        drift: 0.12,
        span: l.spacing() * 2.,
    };
    let whims = Whims {
        turn: draw.nth(1),
        drift: draw.nth(2),
    };
    let worth = |p: Point| -> std::io::Result<Option<f64>> {
        Ok(l.station(p)
            .filter(|&i| l.land(i))
            .map(|i| 0.8 * rock.fault[i] + 0.3 * (rock.conduct[i] - 1.)))
    };
    // Near a fault the vein opens along its strike, both ways; elsewhere along its arms.
    let headings = match rock.strike(src.origin, l.spacing()) {
        Some((strike, near)) if near > 0.25 => {
            vec![strike, strike + std::f64::consts::PI]
        }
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
        // Each step may open a fork that carries on with part of what is left.
        for (s, p) in course.iter().enumerate().skip(1) {
            if draw.happens([n, s as f64], FORK_CHANCE) {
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
fn arms(src: &crate::magic_foundations::Source, draw: &Chance) -> Vec<f64> {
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
fn stations_on(l: &Lattice<'_, '_>, courses: &[Vec<Point>]) -> Vec<usize> {
    let mut seen = std::collections::BTreeSet::new();
    courses
        .iter()
        .flatten()
        .filter_map(|&p| l.station(p))
        .filter(|&i| l.land(i) && seen.insert(i))
        .collect()
}
/// How much of a source's warmth reaches each station: whole at the fractures, falling
/// off with the time a rough front takes to carry it through the rock.
fn conduct(l: &Lattice<'_, '_>, rock: &Rock, from: &[usize], id: Id) -> Vec<f64> {
    let reach = WARMTH_REACH_M;
    let front = Front {
        chance: Chance::for_seed(l.g.seed, "fire warmth").about(&id.to_bytes()),
        roughness: WARMTH_ROUGHNESS,
    };
    let arrival = front.arrivals(l, from, reach * 6., |_, j| {
        l.land(j).then(|| rock.pace(l.g, j))
    });
    arrival
        .iter()
        .map(|&t| {
            if t.is_finite() {
                (-t / reach).exp()
            } else {
                0.
            }
        })
        .collect()
}

/// Which stations lie under which ice.
struct IceCover {
    under: Vec<Option<Id>>,
}
impl IceCover {
    fn new(g: &Ground<'_>, l: &Lattice<'_, '_>, ice: &IceGeography) -> Result<Self, String> {
        let k = g.d.kernel;
        let points: Vec<_> = g.m.points.iter().copied().map(Position::XY).collect();
        let mut under = vec![None; l.len()];
        for r in ice
            .records
            .iter()
            .filter(|r| matches!(r.kind.as_str(), "ice-cap" | "glacier" | "snowfield"))
        {
            let Some(area) = k
                .buffer(&r.geometry, 0.)?
                .and_then(atlas_map::regions::polygon)
            else {
                continue;
            };
            for (i, inside) in k.covers_points(&area, &points)?.into_iter().enumerate() {
                if inside && g.m.active.has(i) {
                    under[i] = Some(r.id);
                }
            }
        }
        Ok(Self { under })
    }
    /// Ice-free land beside ice.
    fn margin(&self, l: &Lattice<'_, '_>, i: usize) -> bool {
        self.under[i].is_none() && l.neighbors(i).any(|(j, _)| self.under[j].is_some())
    }
}

/// The ground the warmth gathered on: the vein's warm ground and the ember ground at its
/// heart, ground spent veins baked, ice the warmth melted and the thaw belt beside it.
fn landscapes(
    l: &Lattice<'_, '_>,
    heat: &Heat,
    ice: &IceCover,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let (warmth, spent) = (&heat.warmth, &heat.spent);
    let above = |threshold: f64| -> Vec<f64> {
        (0..l.len())
            .map(|i| {
                if l.land(i) {
                    warmth[i] - threshold
                } else {
                    -1.
                }
            })
            .collect()
    };
    let spent_ground: Vec<f64> = (0..l.len())
        .map(|i| {
            if l.land(i) {
                spent[i] - SPENT_RESIDUE
            } else {
                -1.
            }
        })
        .collect();
    let thaw: Vec<f64> = (0..l.len())
        .map(|i| {
            if l.land(i) && ice.margin(l, i) {
                warmth[i] - 0.5
            } else {
                -1.
            }
        })
        .collect();
    let melt: Vec<f64> = (0..l.len())
        .map(|i| {
            if ice.under[i].is_some() {
                warmth[i] - MELT_C
            } else {
                -1.
            }
        })
        .collect();
    let kinds = [
        (
            LandscapeKind::ActiveVein,
            above(WARM_GROUND_C),
            WARM_GROUND_C,
        ),
        (LandscapeKind::EmberGround, above(EMBER_C), EMBER_C),
        (LandscapeKind::SpentVein, spent_ground, SPENT_RESIDUE),
        (LandscapeKind::ThawBelt, thaw, 0.5),
    ];
    let reach = WARMTH_REACH_M;
    for (kind, values, floor) in kinds {
        for Region { cells, geometry } in l.regions(&values, true)? {
            let mean = cells.iter().map(|&i| values[i] + floor).sum::<f64>() / cells.len() as f64;
            let id = Id::v5(l.g.d.id("fire", cells[0]), format!("{kind:?}").as_bytes());
            if kind == LandscapeKind::SpentVein {
                out.changes.push(WorldChange::Rock {
                    cause: id,
                    geometry: geometry.clone(),
                    alteration: GroundAlteration::BakedRock,
                });
            }
            out.landscapes.push(Landscape {
                id,
                source: id,
                carrier: id,
                kind,
                geometry,
                strength: (mean / EMBER_C).clamp(0.05, 1.),
                reach_m: reach,
            });
        }
    }
    // Rock a live vein keeps hot is baked hard.
    for Region { cells, geometry } in l.regions(&above(BAKE_C), true)? {
        out.changes.push(WorldChange::Rock {
            cause: Id::v5(l.g.d.id("fire", cells[0]), b"baked rock"),
            geometry,
            alteration: GroundAlteration::BakedRock,
        });
    }
    for Region { cells, geometry } in l.regions(&melt, false)? {
        let Some(target) = cells.iter().find_map(|&i| ice.under[i]) else {
            continue;
        };
        out.changes.push(WorldChange::MeltIce {
            cause: Id::v5(target, format!("fire melt {}", cells[0]).as_bytes()),
            ice: target,
            geometry,
        });
    }
    Ok(())
}

/// Rivers that cross warm ground carry the warmth downstream, losing it over a distance
/// that grows with the river's size.
fn warm_rivers(
    g: &Ground<'_>,
    l: &Lattice<'_, '_>,
    water: &WaterNetwork,
    warmth: &[f64],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let field = l.field(warmth);
    let index: BTreeMap<Id, usize> = water
        .reaches
        .iter()
        .enumerate()
        .map(|(n, r)| (r.id, n))
        .collect();
    let mut carried = vec![0f64; water.reaches.len()];
    for (n, r) in water.reaches.iter().enumerate() {
        let own = crate::spatial::trace_paths(&r.geometry)
            .iter()
            .flatten()
            .map(|&p| field.at(crate::spatial::xy(p)))
            .fold(0., f64::max);
        if own < WARM_GROUND_C {
            continue;
        }
        // Follow the water down, keeping the warmest it arrives with at each reach.
        let (mut at, mut heat) = (Some(n), own);
        while let Some(k) = at {
            if heat <= carried[k] || heat < 0.3 {
                break;
            }
            carried[k] = heat;
            let reach = &water.reaches[k];
            let length = g.d.kernel.length(&reach.geometry)?;
            heat *= (-length / (WARM_WATER_M * reach.runoff_m3_s.max(0.1).sqrt())).exp();
            at = reach.downstream.and_then(|id| index.get(&id).copied());
        }
    }
    for (r, &heat) in water.reaches.iter().zip(&carried) {
        if heat < 0.3 {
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

/// A fallen core's debris fan, thrown downwind of its crater and lobed by the wind's
/// turns, and the river gravel downstream that keeps its fragments.
fn fallen(
    l: &Lattice<'_, '_>,
    i: &Inputs<'_>,
    src: &crate::magic_foundations::Source,
    stock: f64,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let (g, wind, water) = (l.g, i.wind, i.water);
    if stock <= 0. {
        return Ok(());
    }
    let draw = Chance::for_seed(g.seed, "fallen debris").about(&src.id.to_bytes());
    let radius = src.radius_m.max(l.spacing() * 0.3);
    let step = l.spacing() / 3.;
    let mut debris = vec![0.; l.len()];
    for n in 0..DEBRIS_PARTICLES {
        let key = [n as f64, 0.];
        let a = draw.angle(key);
        let mut p = [
            src.origin[0] + a.cos() * radius * draw.unit([n as f64, 1.]),
            src.origin[1] + a.sin() * radius * draw.unit([n as f64, 2.]),
        ];
        let length = radius * draw.between([n as f64, 3.], DEBRIS_REACH);
        let mut travelled = 0.;
        let mut veer = 0.;
        while travelled < length {
            let Some(w) = wind(p) else { break };
            // Each fragment's course wanders off the wind as it falls.
            veer += draw.signed([n as f64, travelled / step]) * 0.35;
            let heading = w[1].atan2(w[0]) + veer.clamp(-1.2, 1.2);
            p = [p[0] + heading.cos() * step, p[1] + heading.sin() * step];
            travelled += step;
            if let Some(i) = l.station(p).filter(|&i| l.land(i)) {
                debris[i] += 1. - travelled / length;
            }
        }
    }
    if let Some(i) = l.station(src.origin) {
        debris[i] += DEBRIS_PARTICLES as f64 * 0.5;
    }
    let least = DEBRIS_PARTICLES as f64 * 0.04;
    let values: Vec<f64> = debris.iter().map(|&v| v - least).collect();
    let mut fan = vec![];
    for Region { cells, geometry } in l.regions(&values, true)? {
        let id = Id::v5(src.id, format!("debris {}", cells[0]).as_bytes());
        fan.push(geometry.clone());
        out.landscapes.push(Landscape {
            id,
            source: src.id,
            carrier: src.evidence,
            kind: LandscapeKind::FallenDebris,
            geometry,
            strength: (stock / 5_000.).ln_1p().clamp(0.05, 1.),
            reach_m: radius,
        });
    }
    gravel(g, water, src, radius, &fan, out)
}
fn gravel(
    g: &Ground<'_>,
    water: &WaterNetwork,
    src: &crate::magic_foundations::Source,
    radius: f64,
    fan: &[Geometry],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let k = g.d.kernel;
    let index: BTreeMap<Id, usize> = water
        .reaches
        .iter()
        .enumerate()
        .map(|(n, r)| (r.id, n))
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    for (n, r) in water.reaches.iter().enumerate() {
        let touches = fan
            .iter()
            .map(|f| {
                k.overlay(&r.geometry, f, Overlay::Intersection)
                    .map(|x| x.is_some())
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .any(|x| x);
        if !touches {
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
