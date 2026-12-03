//! Pressure: force from a source in the deep ocean, travelling out along rays that bend
//! over the shelves, reflect from coasts and reinforce where they cross. A coast with deep
//! water before it takes the force whole and is crushed; shelves, reefs and islands break
//! it, and the broken force drives cold water up, fogging the facing coast. Fronts leave
//! warm still wakes behind them, and storms carry the force inland.
use super::{
    lattice::{Lattice, Region},
    meeting::meet,
    *,
};
use crate::{
    chance::{Chance, Noise},
    climate::{CurrentRoute, Ocean, StormTrack, Wind},
    geography::Upstream,
    magic_foundations::{MagicSources, SourceBody},
};
#[cfg(test)]
#[path = "pressure_tests.rs"]
mod tests;

/// Metres a ray carries its force before it falls to a third.
const RAY_REACH_M: f64 = 900_000.;
/// Metres from its ray at which a beam's force falls to a third, on average: rays are
/// swathes of sea, not lines.
const SWATHE_M: f64 = 50_000.;
/// Depth of water, in metres, below which a coast stands open to the deep; shallower
/// water before it is shelf that breaks the force.
const OPEN_DEPTH_M: f64 = 600.;
/// Metres of open water across which force reaches a coast.
const ARRIVAL_REACH_M: f64 = 120_000.;
/// Force a coast must take whole to be a crush shore, and force broken into upwelling
/// that fogs the shore.
const CRUSH: f64 = 0.25;
const UPWELLING: f64 = 0.12;
/// Metres of coast worn back per unit of force beyond the crush threshold.
const WORN_M_PER_FORCE: f64 = 9_000.;
/// Metres the wind carries fog inland at most, the metres over which it thins to a third,
/// and the metres of rise that stop it.
const FOG_REACH_M: f64 = 200_000.;
const FOG_FADE_M: f64 = 60_000.;
const FOG_RISE_M: f64 = 600.;
/// Fog that makes a fog coast, the millimetres a year full fog adds, and the degrees it
/// cools the air.
const FOG: f64 = 0.08;
const FOG_MM: f64 = 350.;
const FOG_COOLING_C: f64 = 1.5;
/// Wake and storm strength that mark their ground.
const WAKE: f64 = 0.15;
const STORM: f64 = 0.15;
/// Fire's warmth and Aurora's charge that turn a pressed coast to steam or breach it.
const STEAM_WARMTH_C: f64 = 0.5;
const BREACH_CHARGE: f64 = 0.08;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let ocean = up.get::<Ocean>()?;
    let wind = up.get::<Wind>()?;
    let wind = |p: Point| wind.sample(p).map(|w| w.vector);
    press(
        g,
        &Inputs {
            sources: &up.get::<MagicSources>()?.records,
            routes: &ocean.routes,
            storms: &ocean.storms,
            wind: &wind,
            fire: up.optional::<FireCraft>()?.map(|f| &f.0),
            aurora: up.optional::<AuroraCraft>()?.map(|a| &a.0),
        },
        c,
    )
}
/// What Pressure reads of the world: its sources and their rays, the currents and storms
/// their fronts drive, the wind that carries fog, and the crafts it meets at the coast.
pub(super) struct Inputs<'a> {
    pub sources: &'a [crate::magic_foundations::Source],
    pub routes: &'a [CurrentRoute],
    pub storms: &'a [StormTrack],
    pub wind: &'a dyn Fn(Point) -> Option<Point>,
    pub fire: Option<&'a CraftProduct>,
    pub aurora: Option<&'a CraftProduct>,
}
pub(super) fn press(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let l = Lattice::new(g);
    let mut force = vec![0.; l.len()];
    let mut wake = vec![0.; l.len()];
    let mut storm = vec![0.; l.len()];
    for src in i.sources {
        let SourceBody::DeepWater { pressure, .. } = src.body else {
            continue;
        };
        let pressure = pressure * c.strength;
        for ray in crate::spatial::trace_paths(&src.geometry) {
            let course: Vec<Point> = ray.into_iter().map(crate::spatial::xy).collect();
            carry(&l, &course, pressure, c.extent, &mut force);
        }
        for route in i
            .routes
            .iter()
            .filter(|r| r.pressure_source == Some(src.id))
        {
            carry(
                &l,
                &route.points,
                route.strength * c.strength,
                1.,
                &mut wake,
            );
        }
        for track in i.storms.iter().filter(|s| s.source == src.id) {
            carry(&l, &track.points, pressure, 1., &mut storm);
        }
    }
    let grain = Noise::new(
        Chance::for_seed(g.seed, "pressure swathes"),
        l.spacing() * 2.,
        4,
    );
    force = swathe(&l, &force, &grain);
    wake = swathe(&l, &wake, &grain);
    let shore = Shore::land(&l, &force);
    let fog = fog(&l, &shore.upwelling, i.wind);
    let mut out = CraftProduct::default();
    landscapes(&l, &wake, &storm, &shore, &fog, &mut out)?;
    let excess: Vec<f64> = shore.crush.iter().map(|c| c - CRUSH).collect();
    wear(&l, &excess, 1., &mut out)?;
    if let Some(fire) = i.fire {
        meet_coast(&l, &shore, fire, Reaction::SteamShore, &mut out)?;
    }
    if let Some(aurora) = i.aurora {
        meet_coast(&l, &shore, aurora, Reaction::BreachedCoast, &mut out)?;
    }
    let cooling: Vec<f64> = fog.iter().map(|f| -FOG_COOLING_C * f.min(1.)).collect();
    let wetting: Vec<f64> = fog.iter().map(|f| FOG_MM * f.min(1.)).collect();
    out.air = Some(l.air(&cooling, &wetting));
    out.field = Some(l.field(&force));
    Ok(out)
}

/// Lay a course's force onto the open-water stations it crosses, weakening with distance.
fn carry(l: &Lattice<'_, '_>, course: &[Point], level: f64, extent: f64, into: &mut [f64]) {
    let step = l.spacing() / 3.;
    let mut travelled = 0.;
    for w in course.windows(2) {
        let length = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let n = (length / step).ceil().max(1.);
        for s in 0..n as usize {
            let t = s as f64 / n;
            let p = [
                w[0][0] + t * (w[1][0] - w[0][0]),
                w[0][1] + t * (w[1][1] - w[0][1]),
            ];
            let left = level * (-(travelled + t * length) / (RAY_REACH_M * extent)).exp();
            if let Some(i) = l.station(p).filter(|&i| l.sea(i)) {
                into[i] += left * (length / n) / l.spacing();
            }
        }
        travelled += length;
    }
}

/// How the force lands on each coastal station: whole where deep water lies before it,
/// broken into upwelling where a shelf does.
struct Shore {
    crush: Vec<f64>,
    upwelling: Vec<f64>,
}
impl Shore {
    fn land(l: &Lattice<'_, '_>, force: &[f64]) -> Self {
        let n = l.len();
        let (mut crush, mut upwelling) = (vec![0.; n], vec![0.; n]);
        for i in (0..n).filter(|&i| l.land(i)) {
            // The water right off the coast decides whether it stands open to the deep.
            let deepest = l
                .neighbors(i)
                .filter(|&(j, _)| l.sea(j))
                .map(|(j, _)| -l.g.m.sites[j].height)
                .fold(0f64, f64::max);
            if deepest <= 0. {
                continue;
            }
            let arriving = arriving(l, force, i);
            let open = (deepest / OPEN_DEPTH_M).clamp(0., 1.);
            crush[i] = arriving * open;
            upwelling[i] = arriving * (1. - open);
        }
        Self { crush, upwelling }
    }
}
/// A ray's force is a beam: strongest along the ray and weaker away from it across the
/// open water, not shared out. The sea's grain makes the beam's edge uneven.
fn swathe(l: &Lattice<'_, '_>, along: &[f64], grain: &Noise) -> Vec<f64> {
    let mut out = along.to_vec();
    for start in (0..l.len()).filter(|&i| along[i] > 0.) {
        let mut seen = std::collections::BTreeSet::from([start]);
        let mut queue = std::collections::VecDeque::from([(start, 0f64)]);
        while let Some((i, d)) = queue.pop_front() {
            for (j, step) in l.neighbors(i) {
                let d = d + step;
                if !l.sea(j) || d > 2. * SWATHE_M || !seen.insert(j) {
                    continue;
                }
                let edge = SWATHE_M * (0.5 + grain.unit(l.g.m.points[j]));
                out[j] = out[j].max(along[start] * (-(d / edge).powi(2)).exp());
                queue.push_back((j, d));
            }
        }
    }
    out
}
/// The force reaching a coastal station across the water before it: the strongest force
/// on the sea within `ARRIVAL_REACH_M`, weakening with the distance it crosses. Rays turn
/// back at the shelf edge, so a coast behind a shelf takes what reaches the edge offshore.
fn arriving(l: &Lattice<'_, '_>, force: &[f64], coast: usize) -> f64 {
    let mut best = 0f64;
    let mut seen = std::collections::BTreeSet::from([coast]);
    let mut queue = std::collections::VecDeque::from([(coast, 0f64)]);
    while let Some((i, d)) = queue.pop_front() {
        for (j, step) in l.neighbors(i) {
            let d = d + step;
            if !l.sea(j) || d > ARRIVAL_REACH_M || !seen.insert(j) {
                continue;
            }
            best = best.max(force[j] * (-d / ARRIVAL_REACH_M).exp());
            queue.push_back((j, d));
        }
    }
    best
}
/// Fog off upwelling water, carried inland by the wind until rising ground stops it.
fn fog(l: &Lattice<'_, '_>, upwelling: &[f64], wind: &dyn Fn(Point) -> Option<Point>) -> Vec<f64> {
    let mut fog = vec![0.; l.len()];
    for start in (0..l.len()).filter(|&i| upwelling[i] > UPWELLING) {
        let mut p = l.g.m.points[start];
        let base = l.g.m.sites[start].height;
        let mut left = upwelling[start];
        fog[start] += left;
        let kept = (-l.spacing() / FOG_FADE_M).exp();
        for _ in 0..l.rounds(FOG_REACH_M) {
            let Some(w) = wind(p) else { break };
            let speed = w[0].hypot(w[1]);
            if speed <= 0. {
                break;
            }
            p = [
                p[0] + w[0] / speed * l.spacing(),
                p[1] + w[1] / speed * l.spacing(),
            ];
            let Some(i) = l.station(p).filter(|&i| l.land(i)) else {
                break;
            };
            let rise = (l.g.m.sites[i].height - base).max(0.);
            left *= kept * (1. - rise / FOG_RISE_M).max(0.);
            fog[i] += left;
        }
    }
    fog
}

/// The ground Pressure marks: crush shores, fog coasts, wakes at sea and storm tracks.
fn landscapes(
    l: &Lattice<'_, '_>,
    wake: &[f64],
    storm: &[f64],
    shore: &Shore,
    fog: &[f64],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let d = l.g.d;
    let at_sea = |p: Point, value: f64| -> Result<f64, String> {
        Ok(if (d.sample)(p)?.coast >= 0. {
            -value.abs().max(1.)
        } else {
            value
        })
    };
    let less = |v: &[f64], least: f64| -> Vec<f64> { v.iter().map(|x| x - least).collect() };
    let kinds: [(LandscapeKind, &[f64], f64); 4] = [
        (LandscapeKind::CrushShore, &shore.crush, CRUSH),
        (LandscapeKind::FogCoast, fog, FOG),
        (LandscapeKind::ShelteredWake, wake, WAKE),
        (LandscapeKind::StormTrack, storm, STORM),
    ];
    for (kind, values, floor) in kinds {
        let regions = match kind {
            LandscapeKind::ShelteredWake => l.regions_with(&less(values, floor), Some(&at_sea))?,
            LandscapeKind::StormTrack => l.regions(&less(values, floor), false)?,
            _ => l.regions(&less(values, floor), true)?,
        };
        for Region { cells, geometry } in regions {
            let mean = cells.iter().map(|&i| values[i]).sum::<f64>() / cells.len() as f64;
            let id = Id::v5(
                l.g.d.id("pressure", cells[0]),
                format!("{kind:?}").as_bytes(),
            );
            out.landscapes.push(Landscape {
                id,
                source: id,
                carrier: id,
                kind,
                geometry,
                strength: (mean / (4. * floor)).clamp(0.05, 1.),
                reach_m: l.spacing(),
            });
        }
    }
    Ok(())
}

/// Coast worn back by `excess`, the force a shore takes beyond what it withstands: a
/// strip that reaches inland as far as the excess carries, `depth` times as far where
/// another craft weakened the coast.
fn wear(
    l: &Lattice<'_, '_>,
    excess: &[f64],
    depth: f64,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let d = l.g.d;
    let reach = WORN_M_PER_FORCE * depth;
    // The strip is narrower than the stations are apart, so a coastal station stands for
    // the force at its coast, and the sea before it for the land it faces; between them
    // the edge follows the true distance from the coast.
    let worn: Vec<f64> = (0..l.len())
        .map(|i| {
            let facing = || {
                l.neighbors(i)
                    .filter(|&(j, _)| l.land(j))
                    .map(|(j, _)| excess[j])
                    .reduce(f64::max)
            };
            if l.sea(i) {
                facing().unwrap_or(-1.)
            } else if l.neighbors(i).any(|(j, _)| l.sea(j)) {
                excess[i]
            } else {
                -1.
            }
        })
        .collect();
    let at = |p: Point, value: f64| -> Result<f64, String> {
        Ok(value - (d.sample)(p)?.coast.max(0.) / reach)
    };
    for Region { cells, geometry } in l.regions_with(&worn, Some(&at))? {
        out.changes.push(WorldChange::Coast {
            cause: Id::v5(l.g.d.id("pressure worn coast", cells[0]), b"coast"),
            geometry,
        });
    }
    Ok(())
}
/// Where a pressed coast meets ground another craft holds: Fire boils it into a steam
/// shore, Aurora's charge holds against it until it breaches. Both wear the coast deeper.
fn meet_coast(
    l: &Lattice<'_, '_>,
    shore: &Shore,
    other: &CraftProduct,
    reaction: Reaction,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let Some(field) = &other.field else {
        return Ok(());
    };
    let least = match reaction {
        Reaction::SteamShore => STEAM_WARMTH_C,
        _ => BREACH_CHARGE,
    };
    let strain: Vec<f64> = (0..l.len())
        .map(|i| {
            let landed = shore.crush[i] + shore.upwelling[i];
            if !l.land(i) || landed <= 0. {
                return -1.;
            }
            (field.at(l.g.m.points[i]) / least).min(landed / CRUSH) - 1.
        })
        .collect();
    for (cause, geometry) in meet(l, &strain, &other.landscapes, reaction, out)? {
        if reaction == Reaction::SteamShore {
            out.changes.push(WorldChange::Rock {
                cause,
                geometry,
                alteration: GroundAlteration::SteamFractures,
            });
        }
    }
    // The weakened coast gives way to all the force it takes, and further inland.
    let excess: Vec<f64> = (0..l.len())
        .map(|i| {
            if strain[i] > 0. {
                shore.crush[i] + shore.upwelling[i]
            } else {
                -1.
            }
        })
        .collect();
    wear(l, &excess, 2., out)
}
