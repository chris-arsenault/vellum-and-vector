//! Veil: tears in space where other crafts strain against each other. Where Fire meets
//! Aurora, Pressure meets an Aurora coast, or Greenwood meets Salt, the front between
//! their landscapes strains as hard as the two are strong; where two such meetings hold
//! the same ground it tears worst. A small or shifting tear is a wild zone whose ground
//! differs from survey to survey. A large, stable tear pairs with another far off: a door.
//! Living Greenwood ground relaxes the strain over the ages; Salt ground, where nothing
//! changes, holds it.
//!
//! A strained front is the ground within `FRONT_M` of both landscapes; a tear opens at
//! its heart and holds the front's ground about it, as far as a door's trace or a wild
//! zone reaches.
use super::{meeting::of_kinds, *};
use crate::{
    chance::Chance,
    forming::{around, halo},
    geography::Upstream,
    magic_foundations::{Source, SourceBody},
};
use atlas_map::spatial::{Overlay, Predicate};
#[cfg(test)]
#[path = "veil_tests.rs"]
mod tests;

/// Metres from both of two crafts' landscapes within which their front strains.
const FRONT_M: f64 = 10_000.;
/// The strain two crafts at full strength put on their front.
const FULL_STRAIN: f64 = 2.;
/// Strain that opens a tear, and strain that holds one open as a door.
const TEAR: f64 = 0.5;
const STABLE: f64 = 1.2;
/// How much living ground relaxes strain at most, and how much Salt ground adds.
const RELAXING: f64 = 0.6;
const HOLDING: f64 = 0.8;
/// How differently another survey finds a wild zone's reach.
const SHIFTING: f64 = 0.6;
/// Metres from its heart a door's trace and a wild zone reach at most.
const DOOR_REACH_M: f64 = 15_000.;
const WILD_REACH_M: f64 = 60_000.;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
    parent: Option<&CraftProduct>,
) -> Result<CraftProduct, String> {
    tear_with_parent(
        g,
        &Inputs {
            fire: up.optional::<FireCraft>()?.map(|x| &x.0),
            aurora: up.optional::<AuroraCraft>()?.map(|x| &x.0),
            pressure: up.optional::<PressureCraft>()?.map(|x| &x.0),
            salt: up.optional::<SaltCraft>()?.map(|x| &x.0),
            greenwood: up.optional::<GreenwoodCraft>()?.map(|x| &x.0),
        },
        c,
        parent,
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
/// The landscapes of a craft that hold enough of it to strain against another.
fn holding<'a>(p: Option<&'a CraftProduct>, kinds: &[LandscapeKind]) -> Vec<&'a Landscape> {
    p.map_or(vec![], |p| of_kinds(&p.landscapes, kinds))
}
/// A strained front: its ground, how hard it strains, and the two landscapes it lies
/// between.
struct Front {
    ground: Geometry,
    strain: f64,
    first: Id,
    second: Id,
}
#[cfg(test)]
pub(super) fn tear(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    tear_with_parent(g, i, c, None)
}
pub(super) fn tear_with_parent(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
    parent: Option<&CraftProduct>,
) -> Result<CraftProduct, String> {
    use LandscapeKind::*;
    let k = g.k();
    let fire = holding(i.fire, &[ActiveVein, EmberGround]);
    let aurora = holding(i.aurora, &[ChargedIce, RimeGround, RelictColdValley]);
    let pressure = holding(
        i.pressure,
        &[CrushShore, FogCoast, ShelteredWake, StormTrack],
    );
    let salt = holding(i.salt, &[SaltPan, GlassFlat, BrineSeep, BarrowHeath]);
    let greenwood = holding(i.greenwood, &[Deepwood, WendingFen, WellMeadow, OasisChain]);
    let mut fronts = vec![];
    for (a, b) in [(&fire, &aurora), (&pressure, &aurora), (&greenwood, &salt)] {
        fronts.extend(strained(g, a, b)?);
    }
    let mut out = CraftProduct::default();
    let Some(all) = union(
        k,
        &fronts.iter().map(|f| f.ground.clone()).collect::<Vec<_>>(),
    )?
    else {
        return Ok(out);
    };
    let draw = Chance::for_seed(g.seed, "veil survey");
    let mut doors = vec![];
    for piece in pieces(all) {
        let mut on = vec![];
        for f in &fronts {
            if k.relation(&f.ground, &piece, Predicate::Intersects)? {
                on.push(f);
            }
        }
        // Meetings holding the same ground add their strain; living ground relaxes it and
        // salt ground holds it.
        let living = strongest(k, &greenwood, &piece)?;
        let still = strongest(k, &salt, &piece)?;
        let strain = on.iter().map(|f| f.strain).sum::<f64>()
            * c.strength
            * (1. - RELAXING * living)
            * (1. + HOLDING * still);
        if strain < TEAR {
            continue;
        }
        let (Some(first), Some(heart)) = (on.first(), Some(k.interior_position(&piece)?)) else {
            continue;
        };
        let heart = crate::spatial::xy(heart);
        let stable = strain >= STABLE;
        let reach_m = if stable { DOOR_REACH_M } else { WILD_REACH_M };
        // Quantized-position + cause-stable ID prevents regional duplication and preserves
        // cross-border parent Door identity even when piece ordering shifts.
        let inherited_door = parent.and_then(|p| {
            p.tears.iter().find(|t| {
                t.partner.is_some()
                    && (t.point[0] - heart[0]).hypot(t.point[1] - heart[1]) <= DOOR_REACH_M * 1.5
            })
        });
        let id = inherited_door.map_or_else(
            || {
                Id::v5(
                    first.first,
                    format!(
                        "tear {} {} {}",
                        first.second,
                        (heart[0] / 5_000.).round() as i64,
                        (heart[1] / 5_000.).round() as i64
                    )
                    .as_bytes(),
                )
            },
            |t| t.id,
        );
        let Some(geometry) = torn(g, &piece, heart, reach_m, "veil tears")? else {
            continue;
        };
        let inherited_partner = inherited_door.and_then(|t| t.partner);
        // Another survey finds a wild zone's reach shifted, and its ground with it.
        let shift = 1. - SHIFTING + 2. * SHIFTING * draw.about(&id.to_bytes()).unit([0., 0.]);
        let alternate = if inherited_partner.is_some() {
            None
        } else {
            torn(g, &piece, heart, reach_m * shift, "veil survey")?
        };
        out.tears.push(Tear {
            id,
            point: heart,
            partner: inherited_partner,
            alternate,
        });
        if stable && inherited_partner.is_none() {
            doors.push(out.tears.len() - 1);
        }
        out.bindings.push(Source {
            id: Id::v5(id, b"veil opening"),
            evidence: id,
            origin: heart,
            geometry: geometry.clone(),
            radius_m: reach_m,
            body: SourceBody::Tear {
                first: first.first,
                second: first.second,
            },
            pinned: false,
        });
        out.landscapes.push(Landscape {
            id,
            source: Id::v5(id, b"veil opening"),
            carrier: id,
            kind: if inherited_partner.is_some() {
                LandscapeKind::Door
            } else {
                LandscapeKind::WildZone
            },
            geometry,
            strength: (strain / (2. * STABLE)).clamp(0.05, 1.),
            reach_m,
        });
    }
    pair(&mut out, &doors, g.seed);
    Ok(out)
}
/// The fronts between each of `a`'s landscapes and each of `b`'s: the ground within
/// `FRONT_M` of both, straining as hard as the two are strong.
fn strained(g: &Ground<'_>, a: &[&Landscape], b: &[&Landscape]) -> Result<Vec<Front>, String> {
    let k = g.k();
    let edge = g.edge("veil fronts");
    let mut out = vec![];
    for x in a {
        let Some(near_x) = around(k, &x.geometry, &|_, _| FRONT_M, &edge)? else {
            continue;
        };
        for y in b {
            if k.distance(&x.geometry, &y.geometry)? > 2. * FRONT_M {
                continue;
            }
            let Some(near_y) = around(k, &y.geometry, &|_, _| FRONT_M, &edge)? else {
                continue;
            };
            if let Some(ground) = areal_overlay(k, &near_x, &near_y, Overlay::Intersection)? {
                out.push(Front {
                    ground,
                    strain: FULL_STRAIN * (x.strength * y.strength).sqrt(),
                    first: x.id,
                    second: y.id,
                });
            }
        }
    }
    Ok(out)
}
/// The strongest of `of` over any of `ground`.
fn strongest(
    k: &dyn atlas_map::spatial::SpatialKernel,
    of: &[&Landscape],
    ground: &Geometry,
) -> Result<f64, String> {
    let mut best: f64 = 0.;
    for s in of {
        if k.relation(&s.geometry, ground, Predicate::Intersects)? {
            best = best.max(s.strength.min(1.));
        }
    }
    Ok(best)
}
/// The ground a tear holds: the strained front's surroundings within `reach_m` of the
/// tear's heart.
fn torn(
    g: &Ground<'_>,
    front: &Geometry,
    heart: Point,
    reach_m: f64,
    purpose: &'static str,
) -> Result<Option<Geometry>, String> {
    let k = g.k();
    let edge = g.edge(purpose);
    let Some(about) = halo(k, heart, &|_| reach_m, &edge)? else {
        return Ok(None);
    };
    let Some(near) = around(k, front, &|_, _| reach_m / 3., &edge)? else {
        return Ok(None);
    };
    areal_overlay(k, &about, &near, Overlay::Intersection)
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
