//! Veil: tears in space where other crafts strain against each other. Where Fire meets
//! Aurora, Pressure meets an Aurora coast, or Greenwood meets Salt, and their stocks change
//! sharply across the ground they share, space tears; where two such meetings hold the
//! same ground it tears worst. A small or shifting tear is a wild zone whose ground differs
//! from survey to survey. A large, stable tear pairs with another far off: a door. Living
//! Greenwood ground relaxes the strain over the ages; Salt ground, where nothing changes,
//! holds it.
use super::{
    lattice::{Lattice, Region},
    *,
};
use crate::{
    chance::{Chance, Noise},
    geography::Upstream,
    magic_foundations::{Source, SourceBody},
};
#[cfg(test)]
#[path = "veil_tests.rs"]
mod tests;

/// The stock of each craft that counts as holding ground, for strain.
const FIRE_HOLDS_C: f64 = 0.5;
const AURORA_HOLDS: f64 = 0.08;
const PRESSURE_HOLDS: f64 = 0.1;
const SALT_HOLDS: f64 = 0.12;
const GREENWOOD_HOLDS: f64 = 0.2;
/// Strain that opens a tear, and strain that holds one open as a door.
const TEAR: f64 = 0.5;
const STABLE: f64 = 1.2;
/// How much living ground relaxes strain at most, and how much Salt ground adds.
const RELAXING: f64 = 0.6;
const HOLDING: f64 = 0.8;
/// How differently another survey finds a wild zone's strain.
const SHIFTING: f64 = 0.6;
/// Metres from its peak a door's trace and a wild zone reach at most.
const DOOR_REACH_M: f64 = 15_000.;
const WILD_REACH_M: f64 = 60_000.;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    tear(
        g,
        &Inputs {
            fire: up.optional::<FireCraft>()?.map(|x| &x.0),
            aurora: up.optional::<AuroraCraft>()?.map(|x| &x.0),
            pressure: up.optional::<PressureCraft>()?.map(|x| &x.0),
            salt: up.optional::<SaltCraft>()?.map(|x| &x.0),
            greenwood: up.optional::<GreenwoodCraft>()?.map(|x| &x.0),
        },
        c,
    )
}
/// The crafts whose meetings can tear space.
pub(super) struct Inputs<'a> {
    pub fire: Option<&'a CraftProduct>,
    pub aurora: Option<&'a CraftProduct>,
    pub pressure: Option<&'a CraftProduct>,
    pub salt: Option<&'a CraftProduct>,
    pub greenwood: Option<&'a CraftProduct>,
}
pub(super) fn tear(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let l = Lattice::new(g);
    let strain = strain(&l, i, c);
    let mut out = CraftProduct::default();
    let mut doors = vec![];
    let survey = Noise::new(
        Chance::for_seed(g.seed, "veil survey"),
        l.spacing() * 1.5,
        4,
    );
    let reach = |v: &[f64]| -> Vec<f64> { v.iter().map(|s| s - TEAR * 0.5).collect() };
    for Region { cells, .. } in l.regions(&reach(&strain), true)? {
        // A tear opens where the strain peaks.
        let Some(&peak) = cells
            .iter()
            .max_by(|a, b| strain[**a].total_cmp(&strain[**b]))
        else {
            continue;
        };
        if strain[peak] < TEAR {
            continue;
        }
        let id = Id::v5(l.g.d.id("veil", peak), b"tear");
        let stable = strain[peak] >= STABLE;
        // The tear holds the ground about its peak where space still tears: a small trace
        // for a door, a wider wild zone for a shifting tear.
        let reach_m = if stable { DOOR_REACH_M } else { WILD_REACH_M };
        let near = |n: &usize| l.distance(peak, *n) <= reach_m.max(l.spacing() * 0.5);
        let held: Vec<usize> = cells.iter().copied().filter(near).collect();
        let torn = |scale: &dyn Fn(usize) -> f64| -> Vec<f64> {
            (0..l.len())
                .map(|n| {
                    if held.contains(&n) {
                        strain[n] * scale(n) - TEAR * 0.5
                    } else {
                        -1.
                    }
                })
                .collect()
        };
        let Some(geometry) = l
            .regions(&torn(&|_| 1.), true)?
            .into_iter()
            .find(|r| r.cells.contains(&peak))
            .map(|r| r.geometry)
        else {
            continue;
        };
        // Another survey finds the zone's strain shifted, and its ground with it.
        let shifted = torn(&|n| 1. - SHIFTING + 2. * SHIFTING * survey.unit(l.g.m.points[n]));
        let alternate = l
            .regions(&shifted, true)?
            .into_iter()
            .map(|r| r.geometry)
            .next();
        out.tears.push(Tear {
            id,
            point: l.g.m.points[peak],
            partner: None,
            alternate,
        });
        if stable {
            doors.push(out.tears.len() - 1);
        }
        out.bindings.push(Source {
            id: Id::v5(id, b"veil opening"),
            evidence: id,
            origin: l.g.m.points[peak],
            geometry: geometry.clone(),
            radius_m: l.spacing(),
            body: SourceBody::Tear {
                first: strained(i).0,
                second: strained(i).1,
            },
            pinned: false,
        });
        out.landscapes.push(Landscape {
            id,
            source: Id::v5(id, b"veil opening"),
            carrier: id,
            kind: LandscapeKind::WildZone,
            geometry,
            strength: (strain[peak] / (2. * STABLE)).clamp(0.05, 1.),
            reach_m: l.spacing(),
        });
    }
    pair(&mut out, &doors, g.seed);
    Ok(out)
}

/// How hard the crafts strain against each other at each station: for each pair whose
/// meeting tears space, where both hold ground, how sharply both change across it.
fn strain(l: &Lattice<'_, '_>, i: &Inputs<'_>, c: &CraftControls) -> Vec<f64> {
    let read = |p: Option<&CraftProduct>, least: f64| -> Option<Vec<f64>> {
        let field = p?.field.as_ref()?;
        Some(
            (0..l.len())
                .map(|n| field.at(l.g.m.points[n]) / least)
                .collect(),
        )
    };
    let fire = read(i.fire, FIRE_HOLDS_C);
    let aurora = read(i.aurora, AURORA_HOLDS);
    let pressure = read(i.pressure, PRESSURE_HOLDS);
    let salt = read(i.salt, SALT_HOLDS);
    let greenwood = read(i.greenwood, GREENWOOD_HOLDS);
    let pairs = [(&fire, &aurora), (&pressure, &aurora), (&greenwood, &salt)];
    let mut strain = vec![0.; l.len()];
    for (a, b) in pairs {
        let (Some(a), Some(b)) = (a, b) else { continue };
        for n in (0..l.len()).filter(|&n| l.land(n) || l.sea(n)) {
            if a[n].min(b[n]) < 0.5 {
                continue;
            }
            strain[n] += (sharpness(l, a, n) * sharpness(l, b, n)).sqrt();
        }
    }
    for n in 0..l.len() {
        let living = greenwood.as_ref().map_or(0., |v| v[n].min(1.));
        let still = salt.as_ref().map_or(0., |v| v[n].min(1.));
        strain[n] *= c.strength * (1. - RELAXING * living) * (1. + HOLDING * still);
    }
    strain
}
/// How sharply a stock changes about a station: the steepest fall to a neighbour, over a
/// station's spacing.
fn sharpness(l: &Lattice<'_, '_>, v: &[f64], n: usize) -> f64 {
    l.neighbors(n)
        .map(|(j, d)| (v[n] - v[j]).abs() * l.spacing() / d)
        .fold(0., f64::max)
}
/// The landscapes of the strained crafts that the tears join, for the source record.
fn strained(i: &Inputs<'_>) -> (Id, Id) {
    let first = |p: Option<&CraftProduct>| p.and_then(|p| p.landscapes.first()).map(|s| s.id);
    let a = first(i.fire).or(first(i.pressure)).or(first(i.greenwood));
    let b = first(i.aurora).or(first(i.salt));
    (a.unwrap_or(Id::NIL), b.unwrap_or(Id::NIL))
}
/// Stable tears pair into doors in an order chance gives them; a stable tear left
/// without a partner stays a wild zone.
fn pair(out: &mut CraftProduct, stable: &[usize], seed: u64) {
    let draw = Chance::for_seed(seed, "veil doors");
    let mut order: Vec<(f64, usize)> = stable
        .iter()
        .map(|&t| (draw.about(&out.tears[t].id.to_bytes()).unit([0., 0.]), t))
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    for [(_, a), (_, b)] in order.as_chunks::<2>().0.iter().copied() {
        let (ia, ib) = (out.tears[a].id, out.tears[b].id);
        for (t, partner) in [(a, ib), (b, ia)] {
            out.tears[t].partner = Some(partner);
            out.tears[t].alternate = None;
            let id = out.tears[t].id;
            if let Some(s) = out.landscapes.iter_mut().find(|s| s.id == id) {
                s.kind = LandscapeKind::Door;
            }
        }
    }
}
