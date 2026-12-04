//! Salt: a preserving residue carried in brine. It forms where a lake dried in a basin
//! with no outlet, and where many lives ended. It seeps downslope with the groundwater
//! through permeable ground and lasts where the ground stays dry; rain flushes it out.
//! In the basins it crusts, and the wind carries the crust on as dust. The driest flats
//! turn to glass. Behind a still Pressure shore a closed lagoon dries to a sabkha.
use super::{
    lattice::{Lattice, Region},
    meeting::meet,
    *,
};
use crate::{
    chance::{seep, Chance},
    climate::Wind,
    geography::Upstream,
    hydrology::{OutletKind, WaterNetwork},
};
use atlas_map::Position;
#[cfg(test)]
#[path = "salt_tests.rs"]
mod tests;

/// Brine a dry pan, the margin of a closed saline lake and the dry end of a river that
/// withered start with.
const PAN_BRINE: f64 = 1.;
const SALINE_SHORE_BRINE: f64 = 0.8;
const DRY_END_BRINE: f64 = 0.6;
/// Metres the brine can seep, a station a round, the share of what permeable ground
/// passes downslope in a round, and the rain in millimetres a year that flushes away all
/// the brine that seeps `FLUSH_REACH_M` metres.
const SEEP_REACH_M: f64 = 150_000.;
const SEEP_DOWNSLOPE: f64 = 0.35;
const FLUSHING_RAIN_MM: f64 = 2_500.;
const FLUSH_REACH_M: f64 = 10_000.;
/// Brine that makes a salt pan, glass at the driest core, and seeped ground.
const PAN: f64 = 0.5;
const GLASS: f64 = 0.7;
const GLASS_RAIN_MM: f64 = 250.;
const SEEP: f64 = 0.12;
/// Dust grains thrown from each pan station, the metres the wind carries them at most
/// and over which their load thins to a third, and the dust that marks a dust field.
const DUST_GRAINS: usize = 12;
const DUST_REACH_M: f64 = 300_000.;
const DUST_FADE_M: f64 = 90_000.;
const DUST: f64 = 0.25;
/// A dry coast low enough to be a sabkha behind still water, in metres, and the rain
/// below which it dries.
const SABKHA_HEIGHT_M: f64 = 40.;
const SABKHA_RAIN_MM: f64 = 350.;
/// Fire warmth that burns salt ground clean, fog that turns a brine shore to sabkha, and
/// Aurora charge that keeps a barrow heath's dead from decaying.
const BURN_WARMTH_C: f64 = 0.8;
const FOGGED: f64 = 0.15;
const PRESERVING_CHARGE: f64 = 0.08;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let wind = up.get::<Wind>()?;
    let wind = |p: Point| wind.sample(p).map(|w| w.vector);
    crust(
        g,
        &Inputs {
            water: up.get()?,
            wind: &wind,
            fire: up.optional::<FireCraft>()?.map(|f| &f.0),
            pressure: up.optional::<PressureCraft>()?.map(|p| &p.0),
        },
        c,
    )
}
/// What Salt reads of the world: the basins the water left dry, the wind that carries
/// the crust, and the crafts it meets.
pub(super) struct Inputs<'a> {
    pub water: &'a WaterNetwork,
    pub wind: &'a dyn Fn(Point) -> Option<Point>,
    pub fire: Option<&'a CraftProduct>,
    pub pressure: Option<&'a CraftProduct>,
}
pub(super) fn crust(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let l = Lattice::new(g);
    let mut brine = sources(&l, i.water, c)?;
    let pans: Vec<bool> = brine.iter().map(|&b| b >= PAN).collect();
    flow(&l, &mut brine, c);
    if let Some(fire) = i.fire.and_then(|f| f.field.as_ref()) {
        // Fire burns salt ground clean.
        for (n, b) in brine.iter_mut().enumerate() {
            if fire.at(l.g.m.points[n]) > BURN_WARMTH_C {
                *b *= 0.2;
            }
        }
    }
    let dust = dust(&l, &brine, &pans, i.wind);
    let mut out = CraftProduct::default();
    landscapes(&l, &brine, &dust, &mut out)?;
    sabkha(&l, i.pressure, &mut out)?;
    if let Some(fire) = i.fire {
        let strain = against(&l, &brine, fire, BURN_WARMTH_C);
        meet(
            &l,
            &strain,
            &fire.landscapes,
            Reaction::BurntClean,
            &mut out,
        )?;
    }
    if let Some(pressure) = i.pressure {
        let strain = against(&l, &brine, pressure, FOGGED);
        meet(
            &l,
            &strain,
            &pressure.landscapes,
            Reaction::FogSabkha,
            &mut out,
        )?;
    }
    out.field = Some(l.field(&brine));
    Ok(out)
}

/// Salt of the dead: where many lives ended, brine seeps out of the ground and down the
/// slopes below, and the old killing ground and what lies downstream of it become barrow
/// heath. Where Aurora's charge holds a heath, the dead it preserves do not rest.
pub(super) fn barrows(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let places = up.get::<crate::civilization::RegionalPlaces>()?;
    let settlements = up.get::<crate::civilization::Settlements>()?;
    let deaths: Vec<Practice> = places
        .practices(g.d.kernel, settlements, up.get()?)?
        .into_iter()
        .filter(|p| p.kind == PracticeKind::DeathSite)
        .collect();
    let aurora = up.optional::<AuroraCraft>()?.map(|a| &a.0);
    heath(g, &deaths, aurora, c)
}
/// Barrow heath from `deaths`, met by `aurora` where it holds the same ground.
pub(super) fn heath(
    g: &Ground<'_>,
    deaths: &[Practice],
    aurora: Option<&CraftProduct>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let l = Lattice::new(g);
    let k = g.d.kernel;
    let mut brine = vec![0f64; l.len()];
    let mut out = CraftProduct::default();
    for death in deaths {
        lay(&l, &death.geometry, death.strength * c.strength, &mut brine)?;
        out.bindings.push(crate::magic_foundations::Source {
            id: death.id,
            evidence: death.evidence,
            origin: crate::spatial::xy(k.interior_position(&death.geometry)?),
            geometry: death.geometry.clone(),
            radius_m: death.reach_m,
            body: crate::magic_foundations::SourceBody::BrineDeposit {
                basin_or_burial: death.evidence,
            },
            pinned: true,
        });
    }
    flow(&l, &mut brine, c);
    let values: Vec<f64> = (0..l.len())
        .map(|i| if l.land(i) { brine[i] - SEEP } else { -1. })
        .collect();
    for Region { cells, geometry } in l.regions(&values, true)? {
        let mean = cells.iter().map(|&i| brine[i]).sum::<f64>() / cells.len() as f64;
        let id = Id::v5(l.g.d.id("barrow heath", cells[0]), b"heath");
        out.landscapes.push(Landscape {
            id,
            source: id,
            carrier: id,
            kind: LandscapeKind::BarrowHeath,
            geometry,
            strength: (mean / (2. * SEEP)).clamp(0.05, 1.),
            reach_m: l.spacing(),
        });
    }
    if let Some(aurora) = aurora {
        let strain = against(&l, &brine, aurora, PRESERVING_CHARGE);
        meet(
            &l,
            &strain,
            &aurora.landscapes,
            Reaction::PreservedDead,
            &mut out,
        )?;
    }
    out.field = Some(l.field(&brine));
    Ok(out)
}
/// Brine where the water left a basin dry: the pans, the margins of closed saline
/// lakes, and the ends of rivers that withered on the way.
fn sources(
    l: &Lattice<'_, '_>,
    water: &WaterNetwork,
    c: &CraftControls,
) -> Result<Vec<f64>, String> {
    let mut brine = vec![0f64; l.len()];
    for f in water.landforms.iter().filter(|f| f.kind == "salt-pan") {
        lay(l, &f.geometry, PAN_BRINE * c.strength, &mut brine)?;
    }
    for lake in water
        .lakes
        .iter()
        .filter(|w| w.saline && w.outlet.kind == OutletKind::ClosedBasin)
    {
        lay(
            l,
            &lake.geometry,
            SALINE_SHORE_BRINE * c.strength,
            &mut brine,
        )?;
    }
    let lakes: std::collections::BTreeSet<Id> = water.lakes.iter().map(|w| w.outlet.id).collect();
    for r in water
        .reaches
        .iter()
        .filter(|r| r.outlet.kind == OutletKind::ClosedBasin && !lakes.contains(&r.outlet.id))
    {
        if let Some(n) = l.station(r.outlet.position) {
            brine[n] = brine[n].max(DRY_END_BRINE * c.strength);
        }
    }
    Ok(brine)
}
/// Salt the stations of `area` to `level`; an area smaller than a station still salts
/// the station that holds it.
fn lay(l: &Lattice<'_, '_>, area: &Geometry, level: f64, brine: &mut [f64]) -> Result<(), String> {
    let k = l.g.d.kernel;
    let shape = match area {
        Geometry::Point { .. } | Geometry::MultiPoint { .. } => None,
        _ => k.buffer(area, 0.)?.and_then(atlas_map::regions::polygon),
    };
    let mut any = false;
    if let Some(shape) = &shape {
        let points: Vec<_> = l.g.m.points.iter().copied().map(Position::XY).collect();
        for (n, inside) in k.covers_points(shape, &points)?.into_iter().enumerate() {
            if inside && l.g.m.active.has(n) {
                brine[n] = brine[n].max(level);
                any = true;
            }
        }
    }
    if !any {
        if let Some(n) = l.station(crate::spatial::xy(k.interior_position(area)?)) {
            brine[n] = brine[n].max(level);
        }
    }
    Ok(())
}
/// Brine seeps round by round: down to the lowest neighbour through permeable ground,
/// evening out through dry ground, and flushed away where rain falls.
fn flow(l: &Lattice<'_, '_>, brine: &mut Vec<f64>, c: &CraftControls) {
    let sites = &l.g.m.sites;
    let lower: Vec<Option<usize>> = (0..l.len())
        .map(|i| {
            l.neighbors(i)
                .filter(|&(j, _)| l.land(j) && sites[j].height < sites[i].height)
                .min_by(|a, b| sites[a.0].height.total_cmp(&sites[b.0].height))
                .map(|(j, _)| j)
        })
        .collect();
    let dry = |i: usize| (1. - sites[i].climate.rainfall_mm_year / 1_000.).clamp(0., 1.);
    // A dried basin's crust holds far more salt than seeps from it in a round: the
    // basins stay salted at their own level while their brine runs out from them.
    let reservoir = brine.clone();
    // A round carries the brine a station's spacing, and the rain flushes it accordingly.
    let flushed_per_round = l.spacing() / FLUSH_REACH_M;
    for _ in 0..l.rounds(SEEP_REACH_M) {
        let mut next = brine.clone();
        for i in (0..l.len()).filter(|&i| l.land(i)) {
            let flush = sites[i].climate.rainfall_mm_year / FLUSHING_RAIN_MM * flushed_per_round;
            next[i] -= brine[i] * flush.min(1.);
            if let Some(j) = lower[i] {
                let moving = brine[i] * SEEP_DOWNSLOPE * sites[i].permeability;
                next[i] -= moving;
                next[j] += moving;
            }
        }
        *brine = next;
        seep(l, brine, 0.3 * c.extent.min(2.), |i| {
            if l.land(i) {
                sites[i].permeability * dry(i)
            } else {
                0.
            }
        });
        for (i, b) in brine.iter_mut().enumerate() {
            *b = b.max(reservoir[i] * dry(i));
        }
    }
    for b in brine.iter_mut() {
        *b = b.max(0.);
    }
}
/// Crust dust lifted from the pans and carried downwind, each grain wandering off the
/// wind as it goes, so the dust lies in lobes rather than a band.
fn dust(
    l: &Lattice<'_, '_>,
    brine: &[f64],
    pans: &[bool],
    wind: &dyn Fn(Point) -> Option<Point>,
) -> Vec<f64> {
    let draw = Chance::for_seed(l.g.seed, "salt dust");
    let sites = &l.g.m.sites;
    let mut dust = vec![0.; l.len()];
    for start in (0..l.len()).filter(|&i| pans[i]) {
        let dry = (1. - sites[start].climate.rainfall_mm_year / 600.).clamp(0., 1.);
        for grain in 0..DUST_GRAINS {
            let key = |s: usize| [start as f64 + grain as f64 * 0.37, s as f64];
            let mut p = l.g.m.points[start];
            let mut veer = 0.;
            let mut load = brine[start] * dry / DUST_GRAINS as f64 * 4.;
            let mut travelled = 0.;
            let mut s = 0;
            while travelled < DUST_REACH_M {
                let Some(w) = wind(p) else { break };
                veer += draw.signed(key(s)) * 0.4;
                let heading = w[1].atan2(w[0]) + veer.clamp(-1.1, 1.1);
                let step = l.spacing() * draw.between(key(s), [0.5, 1.2]);
                p = [p[0] + heading.cos() * step, p[1] + heading.sin() * step];
                travelled += step;
                s += 1;
                let Some(i) = l.station(p).filter(|&i| l.land(i)) else {
                    break;
                };
                dust[i] += load;
                load *= (-step / DUST_FADE_M).exp();
            }
        }
    }
    dust
}

fn landscapes(
    l: &Lattice<'_, '_>,
    brine: &[f64],
    dust: &[f64],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let sites = &l.g.m.sites;
    let glass: Vec<f64> = (0..l.len())
        .map(|i| {
            if l.land(i) && sites[i].climate.rainfall_mm_year < GLASS_RAIN_MM {
                brine[i] - GLASS
            } else {
                -1.
            }
        })
        .collect();
    let less = |v: &[f64], least: f64| -> Vec<f64> {
        (0..l.len())
            .map(|i| if l.land(i) { v[i] - least } else { -1. })
            .collect()
    };
    // Seeped ground is brine beyond the pans: below the pan level, above the seep level.
    let seeped: Vec<f64> = (0..l.len())
        .map(|i| {
            if l.land(i) && brine[i] < PAN {
                brine[i] - SEEP
            } else {
                -1.
            }
        })
        .collect();
    let kinds: [(LandscapeKind, Vec<f64>, f64); 4] = [
        (LandscapeKind::SaltPan, less(brine, PAN), PAN),
        (LandscapeKind::GlassFlat, glass, GLASS),
        (LandscapeKind::BrineSeep, seeped, SEEP),
        (LandscapeKind::BrineDust, less(dust, DUST), DUST),
    ];
    for (kind, values, floor) in kinds {
        for Region { cells, geometry } in l.regions(&values, true)? {
            let mean = cells.iter().map(|&i| values[i] + floor).sum::<f64>() / cells.len() as f64;
            let id = Id::v5(l.g.d.id("salt", cells[0]), format!("{kind:?}").as_bytes());
            if matches!(kind, LandscapeKind::SaltPan | LandscapeKind::GlassFlat) {
                out.changes.push(WorldChange::Rock {
                    cause: id,
                    geometry: geometry.clone(),
                    alteration: GroundAlteration::BrineCrust,
                });
            }
            out.landscapes.push(Landscape {
                id,
                source: id,
                carrier: id,
                kind,
                geometry,
                strength: (mean / (2. * floor)).clamp(0.05, 1.),
                reach_m: l.spacing(),
            });
        }
    }
    Ok(())
}
/// Low dry coast behind Pressure's still water dries to a sabkha: a dead lagoon, and so a
/// pan of its own.
fn sabkha(
    l: &Lattice<'_, '_>,
    pressure: Option<&CraftProduct>,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let Some(pressure) = pressure else {
        return Ok(());
    };
    let k = l.g.d.kernel;
    let still: Vec<&Geometry> = pressure
        .landscapes
        .iter()
        .filter(|s| s.kind == LandscapeKind::ShelteredWake)
        .map(|s| &s.geometry)
        .collect();
    if still.is_empty() {
        return Ok(());
    }
    let sites = &l.g.m.sites;
    let mut values = vec![-1.; l.len()];
    for i in (0..l.len()).filter(|&i| l.land(i) && l.neighbors(i).any(|(j, _)| l.sea(j))) {
        let s = sites[i];
        if s.height > SABKHA_HEIGHT_M || s.climate.rainfall_mm_year > SABKHA_RAIN_MM {
            continue;
        }
        let here = Geometry::Point {
            coordinates: Position::XY(l.g.m.points[i]),
        };
        for w in &still {
            if k.distance(w, &here)? < 2. * l.spacing() {
                values[i] = 1. - s.climate.rainfall_mm_year / SABKHA_RAIN_MM;
                break;
            }
        }
    }
    for Region { cells, geometry } in l.regions(&values, true)? {
        let id = Id::v5(l.g.d.id("salt", cells[0]), b"sabkha");
        out.landscapes.push(Landscape {
            id,
            source: id,
            carrier: id,
            kind: LandscapeKind::Sabkha,
            geometry,
            strength: 0.6,
            reach_m: l.spacing(),
        });
    }
    Ok(())
}
/// Where brine and another craft's stock both hold ground.
fn against(l: &Lattice<'_, '_>, brine: &[f64], other: &CraftProduct, least: f64) -> Vec<f64> {
    let Some(field) = &other.field else {
        return vec![-1.; l.len()];
    };
    (0..l.len())
        .map(|i| {
            if !l.land(i) {
                return -1.;
            }
            (field.at(l.g.m.points[i]) / least).min(brine[i] / SEEP) - 1.
        })
        .collect()
}
