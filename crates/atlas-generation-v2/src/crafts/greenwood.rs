//! Greenwood: a life-sustaining force carried in sap and groundwater. It rises at springs
//! and lives on in old dense vegetation and deep peat, and spreads from root to root
//! through ground that can carry growth; bare rock, open water and ice stop it. Across dry
//! country it runs along the rivers in chains of oases. The ground decides how far it
//! goes: deep, moist, mild soil carries it furthest.
use super::{
    lattice::{Lattice, Region},
    meeting::meet,
    *,
};
use crate::{
    chance::{Chance, Front, Noise},
    ecology::{SoilKind, SoilSample, Soils},
    geography::Upstream,
    hydrology::{IceGeography, WaterNetwork},
};
use atlas_map::Position;
#[cfg(test)]
#[path = "greenwood_tests.rs"]
mod tests;

/// Soil, in metres, deep enough for growth to root fully, and rain, in millimetres a year,
/// wet enough.
const ROOTING_DEPTH_M: f64 = 1.;
const ROOTING_RAIN_MM: f64 = 900.;
/// The vitality a spring gives the ground about it, old wet growth, and peat.
const SPRING: f64 = 1.;
const OLD_GROWTH: f64 = 0.5;
const PEAT: f64 = 0.7;
/// Rooting ground and rain that mark old dense growth.
const OLD_GROWTH_ROOTING: f64 = 0.8;
const OLD_GROWTH_RAIN_MM: f64 = 1_300.;
/// How well a perennial river carries roots through ground that otherwise could not.
const RIVERSIDE_ROOTING: f64 = 0.5;
/// Metres vitality carries through fully rooting ground before falling to a third, and
/// how unevenly its front advances.
const REACH_M: f64 = 60_000.;
const ROUGHNESS: f64 = 0.55;
/// Vitality that marks Greenwood ground, soil drainage below which it is fen, rain below
/// which a living spring stands as a well meadow or oasis.
const LIVING: f64 = 0.2;
const FEN_DRAINAGE: f64 = 0.28;
const DRY_RAIN_MM: f64 = 400.;
/// What another craft must hold to meet Greenwood: Fire's warmth, Aurora's charge,
/// Pressure's force at a coast, and Salt's brine.
const ROTTING_WARMTH_C: f64 = 0.6;
const FREEZING_CHARGE: f64 = 0.08;
const SALTING_FORCE: f64 = 0.1;
const KILLING_BRINE: f64 = 0.12;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let soils = up.get::<Soils>()?.query(g.d.kernel)?;
    let soil = |p: Point| soils.at(p);
    grow(
        g,
        &Inputs {
            water: up.get()?,
            ice: up.get()?,
            soil: &soil,
            fire: up.optional::<FireCraft>()?.map(|x| &x.0),
            aurora: up.optional::<AuroraCraft>()?.map(|x| &x.0),
            pressure: up.optional::<PressureCraft>()?.map(|x| &x.0),
            salt: up.optional::<SaltCraft>()?.map(|x| &x.0),
        },
        c,
    )
}
/// What Greenwood reads of the world: the springs and rivers, the ice that stops it, the
/// soil at a point, and the crafts it meets.
pub(super) struct Inputs<'a> {
    pub water: &'a WaterNetwork,
    pub ice: &'a IceGeography,
    pub soil: &'a dyn Fn(Point) -> Result<Option<SoilSample>, String>,
    pub fire: Option<&'a CraftProduct>,
    pub aurora: Option<&'a CraftProduct>,
    pub pressure: Option<&'a CraftProduct>,
    pub salt: Option<&'a CraftProduct>,
}
pub(super) fn grow(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let l = Lattice::new(g);
    let ground = Rooting::new(&l, i)?;
    let vitality = spread(&l, &ground, c);
    let living = Living { ground, vitality };
    let mut out = CraftProduct::default();
    landscapes(&l, &living, &mut out)?;
    banks(&l, i.water, &living.vitality, &mut out)?;
    let met: [(Option<&CraftProduct>, Reaction, f64); 4] = [
        (i.fire, Reaction::RotHalo, ROTTING_WARMTH_C),
        (i.aurora, Reaction::FrozenForest, FREEZING_CHARGE),
        (i.pressure, Reaction::SaltedSpring, SALTING_FORCE),
        (i.salt, Reaction::DyingTrees, KILLING_BRINE),
    ];
    for (other, reaction, least) in met {
        if let Some(other) = other {
            living.meets(&l, other, reaction, least, &mut out)?;
        }
    }
    out.field = Some(l.field(&living.vitality));
    Ok(out)
}
/// Greenwood as it lives on the ground: the ground that roots it and its vitality there.
struct Living {
    ground: Rooting,
    vitality: Vec<f64>,
}

/// Stations under ice or open water, which Greenwood cannot cross.
fn blocked(l: &Lattice<'_, '_>, i: &Inputs<'_>) -> Result<Vec<bool>, String> {
    let k = l.g.d.kernel;
    let points: Vec<_> = l.g.m.points.iter().copied().map(Position::XY).collect();
    let mut blocked = vec![false; l.len()];
    let ice = i
        .ice
        .records
        .iter()
        .filter(|r| matches!(r.kind.as_str(), "ice-cap" | "glacier" | "snowfield"));
    for area in ice
        .map(|r| &r.geometry)
        .chain(i.water.lakes.iter().map(|w| &w.geometry))
    {
        let Some(area) = k.buffer(area, 0.)?.and_then(atlas_map::regions::polygon) else {
            continue;
        };
        for (n, inside) in k.covers_points(&area, &points)?.into_iter().enumerate() {
            blocked[n] |= inside;
        }
    }
    Ok(blocked)
}
/// How well each station's ground carries growth, and where Greenwood rises.
struct Rooting {
    root: Vec<f64>,
    drainage: Vec<f64>,
    springs: Vec<bool>,
    sources: Vec<(usize, f64)>,
}
impl Rooting {
    fn new(l: &Lattice<'_, '_>, i: &Inputs<'_>) -> Result<Self, String> {
        let blocked = blocked(l, i)?;
        let mut ground = Self {
            root: vec![0.; l.len()],
            drainage: vec![1.; l.len()],
            springs: vec![false; l.len()],
            sources: vec![],
        };
        ground.soil(l, i, &blocked)?;
        // A perennial river carries roots through dry ground: the oasis chains.
        for r in i.water.reaches.iter().filter(|r| r.perennial) {
            for n in l.along(&r.geometry).into_iter().filter(|&n| !blocked[n]) {
                ground.root[n] = ground.root[n].max(RIVERSIDE_ROOTING);
            }
        }
        for f in i.water.landforms.iter().filter(|f| f.kind == "spring") {
            let at = crate::spatial::xy(l.g.d.kernel.interior_position(&f.geometry)?);
            if let Some(n) = l.station(at).filter(|&n| !blocked[n]) {
                ground.springs[n] = true;
                // A spring on bare ground roots the ground about it: an oasis.
                ground.root[n] = ground.root[n].max(RIVERSIDE_ROOTING);
                ground.sources.push((n, SPRING));
            }
        }
        Ok(ground)
    }
    /// How well each station's soil roots growth in its climate, and the peat and old
    /// wet growth that hold Greenwood already. Bare rock carries no growth.
    fn soil(
        &mut self,
        l: &Lattice<'_, '_>,
        i: &Inputs<'_>,
        blocked: &[bool],
    ) -> Result<(), String> {
        let g = l.g;
        let grain = Noise::new(
            Chance::for_seed(g.seed, "greenwood ground"),
            l.spacing() * 2.,
            4,
        );
        for n in (0..l.len()).filter(|&n| l.land(n) && !blocked[n]) {
            let p = g.m.points[n];
            let Some(soil) = (i.soil)(p)?.filter(|s| s.kind != SoilKind::Rock) else {
                continue;
            };
            let s = g.m.sites[n].climate;
            let warm = ((s.temperature_c - 2.) / 10.).clamp(0., 1.);
            let wet = (s.rainfall_mm_year / ROOTING_RAIN_MM).clamp(0., 1.);
            let deep = (soil.depth_m / ROOTING_DEPTH_M).clamp(0., 1.);
            self.root[n] = deep * wet * warm * (0.6 + 0.8 * grain.unit(p)).min(1.);
            self.drainage[n] = soil.drainage;
            if matches!(
                soil.kind,
                SoilKind::Peat | SoilKind::Fen | SoilKind::Organic
            ) && wet > 0.6
            {
                self.sources.push((n, PEAT));
            } else if self.root[n] > OLD_GROWTH_ROOTING && s.rainfall_mm_year > OLD_GROWTH_RAIN_MM {
                self.sources.push((n, OLD_GROWTH));
            }
        }
        Ok(())
    }
}
/// Vitality from each source, carried from root to root: a rough front crossing rooting
/// ground the faster the better it roots, the vitality falling with the time it takes.
fn spread(l: &Lattice<'_, '_>, ground: &Rooting, c: &CraftControls) -> Vec<f64> {
    let reach = REACH_M * c.extent;
    // Vitality falls as e^(-t/reach) from a source's level, so the strongest source at a
    // station is the one whose front, setting out reach·ln(1/level) late, arrives first:
    // one front from every source at once.
    let starts: Vec<(usize, f64)> = ground
        .sources
        .iter()
        .map(|&(at, level)| (at, reach * (1. / level.max(1e-9)).ln()))
        .collect();
    let front = Front {
        chance: Chance::for_seed(l.g.seed, "greenwood front"),
        roughness: ROUGHNESS,
    };
    let arrival = front.arrivals_from(l, &starts, reach * 5., |_, j| {
        (ground.root[j] > 0.).then_some(ground.root[j])
    });
    arrival
        .into_iter()
        .map(|t| {
            if t.is_finite() {
                c.strength * (-t / reach).exp()
            } else {
                0.
            }
        })
        .collect()
}

fn landscapes(l: &Lattice<'_, '_>, living: &Living, out: &mut CraftProduct) -> Result<(), String> {
    let (ground, vitality) = (&living.ground, &living.vitality);
    let sites = &l.g.m.sites;
    let dry = |n: usize| sites[n].climate.rainfall_mm_year < DRY_RAIN_MM;
    let near_spring =
        |n: usize| ground.springs[n] || l.neighbors(n).any(|(j, _)| ground.springs[j]);
    let class = |n: usize| -> LandscapeKind {
        if dry(n) && near_spring(n) {
            LandscapeKind::WellMeadow
        } else if dry(n) {
            LandscapeKind::OasisChain
        } else if ground.drainage[n] < FEN_DRAINAGE {
            LandscapeKind::WendingFen
        } else {
            LandscapeKind::Deepwood
        }
    };
    for kind in [
        LandscapeKind::Deepwood,
        LandscapeKind::WendingFen,
        LandscapeKind::WellMeadow,
        LandscapeKind::OasisChain,
    ] {
        let values: Vec<f64> = (0..l.len())
            .map(|n| {
                if l.land(n) && class(n) == kind {
                    vitality[n] - LIVING
                } else {
                    -1.
                }
            })
            .collect();
        for Region { cells, geometry } in l.regions(&values, true)? {
            let mean = cells.iter().map(|&n| vitality[n]).sum::<f64>() / cells.len() as f64;
            let id = Id::v5(
                l.g.d.id("greenwood", cells[0]),
                format!("{kind:?}").as_bytes(),
            );
            out.landscapes.push(Landscape {
                id,
                source: id,
                carrier: id,
                kind,
                geometry,
                strength: mean.clamp(0.05, 1.),
                reach_m: REACH_M,
            });
        }
    }
    Ok(())
}
/// Rivers running through living ground keep root-bound banks.
fn banks(
    l: &Lattice<'_, '_>,
    water: &WaterNetwork,
    vitality: &[f64],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let field = l.field(vitality);
    for r in &water.reaches {
        let living = crate::spatial::trace_paths(&r.geometry)
            .into_iter()
            .flatten()
            .any(|p| field.at(crate::spatial::xy(p)) > LIVING);
        if living {
            out.changes.push(WorldChange::RootedBanks {
                cause: Id::v5(r.id, b"greenwood banks"),
                reach: r.id,
                geometry: r.geometry.clone(),
            });
        }
    }
    Ok(())
}
impl Living {
    /// Where Greenwood's living ground meets ground another craft holds: Fire speeds growth
    /// until it rots and boils springs, Aurora freezes the forest front, Pressure salts the
    /// coastal springs, Salt kills the trees from below. `least` is what the other craft must
    /// hold there to make it happen.
    fn meets(
        &self,
        l: &Lattice<'_, '_>,
        other: &CraftProduct,
        reaction: Reaction,
        least: f64,
        out: &mut CraftProduct,
    ) -> Result<(), String> {
        let (ground, vitality) = (&self.ground, &self.vitality);
        let Some(field) = &other.field else {
            return Ok(());
        };
        let coastal = |n: usize| l.neighbors(n).any(|(j, _)| l.sea(j));
        let strain: Vec<f64> = (0..l.len())
            .map(|n| {
                if !l.land(n) || vitality[n] <= 0. {
                    return -1.;
                }
                let held = match reaction {
                    // Pressure's force lies on the water off the coast, where it upwells.
                    Reaction::SaltedSpring if coastal(n) => l
                        .neighbors(n)
                        .filter(|&(j, _)| l.sea(j))
                        .map(|(j, _)| field.at(l.g.m.points[j]))
                        .fold(0., f64::max),
                    Reaction::SaltedSpring => 0.,
                    _ => field.at(l.g.m.points[n]),
                };
                (held / least).min(vitality[n] / LIVING) - 1.
            })
            .collect();
        let fronts = meet(l, &strain, &other.landscapes, reaction, out)?;
        // Fire boils the springs in its halo, fracturing the ground with steam.
        if reaction == Reaction::RotHalo {
            let scalded: Vec<f64> = (0..l.len())
                .map(|n| if ground.springs[n] { strain[n] } else { -1. })
                .collect();
            meet(l, &scalded, &other.landscapes, Reaction::ScaldedSpring, out)?;
            for (cause, geometry) in fronts {
                out.changes.push(WorldChange::Rock {
                    cause,
                    geometry,
                    alteration: GroundAlteration::SteamFractures,
                });
            }
        }
        Ok(())
    }
}
