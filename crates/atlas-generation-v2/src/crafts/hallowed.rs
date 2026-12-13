//! Hallowed: made by communities. It gathers where people have held a place over
//! generations, at old centres of settlement and at sanctuaries, holds along the
//! boundaries they keep, and travels along the routes they walk. Within its ground the
//! other crafts weaken; what is held back gathers along the outer edge, so the land just
//! outside a great sanctuary is the more dangerous for it. Doors within it seal.
//!
//! A ward is a halo about each sanctuary and old centre as far as its sanctity holds, a
//! corridor along each walked route out from a centre — the busier the route the further
//! it carries — and a corridor along each kept border. Its rim is the shore outside it
//! where the sanctity falls away.
use super::*;
use crate::{
    civilization::{Cultures, Realms, RegionalPlaces, RegionalWays, Settlements},
    forming::{corridor, halo, shore},
    geography::Upstream,
};
use atlas_map::spatial::{Overlay, Predicate};
#[cfg(test)]
#[path = "hallowed_tests.rs"]
mod tests;

/// Sanctity a sanctuary gives its ground at full strength, an old centre at full
/// development, and a vowed `TempleDomain`'s maintained border.
///
/// `BORDER` sits cleanly above `WARD` (`0.50` vs `0.35`) so border wards respond smoothly
/// when `CraftControls::strength` is lowered below `1.0` instead of vanishing at `0.99`.
const SANCTUARY: f64 = 1.;
const OLD_CENTRE: f64 = 1.;
const BORDER: f64 = 0.50;
/// Maximum multiplier sanctity travels along a walked highway compared to open country
/// (`1 + WALKED = 6x`), reached at `WALKED_REF_WEIGHT` (a major highway's `use_weight`
/// from `RegionalWays`, independent of whatever other roads exist on the map).
const WALKED: f64 = 5.;
const WALKED_REF_WEIGHT: f64 = 3.5;
/// Metres sanctity carries across open country before e-folding (~one day's walk, 30 km).
const REACH_M: f64 = 30_000.;
/// Sanctity threshold that holds a ward (`WARD`), and the outer fraction (`RIM_END`) where
/// displaced rival crafts pile up before returning to baseline.
const WARD: f64 = 0.35;
const RIM_END: f64 = 0.3;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
    parent: Option<&CraftProduct>,
) -> Result<CraftProduct, String> {
    let k = g.k();
    let places = up.get::<RegionalPlaces>()?;
    let cultures = up.get::<Cultures>()?;
    let settlements = up.get::<Settlements>()?;
    let practices: Vec<Practice> = places
        .practices(k, settlements, cultures)?
        .into_iter()
        .filter(|p| p.kind == PracticeKind::MaintainedBoundary)
        .collect();
    let magic = Magic::read(up)?;
    let earlier: Vec<&CraftProduct> = magic.crafts().map(|(_, c)| c).collect();
    let ways = up.get::<RegionalWays>()?;
    // Only the faithful of a vowed faith walk ground holy: their towns, and the bounds
    // of a domain ruled from their temple — including when the temple capital lies off-map.
    let vowed = |s: &crate::civilization::Settlement| {
        s.community
            .faiths
            .first()
            .and_then(|f| cultures.get_faith(f.0))
            .is_some_and(|f| f.vow)
    };
    let keepers: Vec<crate::civilization::Settlement> = settlements
        .centers
        .iter()
        .filter(|s| vowed(s))
        .cloned()
        .collect();
    let in_frame_settlements: std::collections::BTreeSet<Id> =
        settlements.centers.iter().map(|s| s.id).collect();
    let parent_wards: Vec<&Landscape> = parent
        .into_iter()
        .flat_map(|p| p.landscapes.iter())
        .filter(|l| l.kind == LandscapeKind::WardInterior)
        .collect();
    let borders: Vec<(Id, Geometry)> = up
        .get::<Realms>()?
        .polities
        .iter()
        .filter(|p| {
            if p.form != crate::civilization::Form::TempleDomain {
                return false;
            }
            if keepers
                .iter()
                .any(|s| s.id == p.capital || p.seats.contains(&s.id))
            {
                return true;
            }
            // If the temple capital sits off-map, retain its maintained border when a parent
            // ward already held this polity's border or any vowed faith exists in the world.
            !in_frame_settlements.contains(&p.capital)
                && (parent_wards
                    .iter()
                    .any(|w| w.source == Id::v5(p.id, b"kept border") || w.carrier == p.id)
                    || cultures.faiths.iter().any(|f| f.vow))
        })
        .filter_map(|p| {
            k.boundary(&p.territory)
                .ok()
                .flatten()
                .map(|b| (Id::v5(p.id, b"kept border"), b))
        })
        .collect();
    keep_with_parent(
        g,
        &Inputs {
            practices: &practices,
            settlements: &keepers,
            ways: &ways.segments,
            borders: &borders,
            earlier: &earlier,
        },
        c,
        parent,
    )
}
/// What Hallowed grows from: sanctuaries, settlements, the routes walked between them and
/// the borders kept, and the crafts it holds back.
pub(super) struct Inputs<'a> {
    pub practices: &'a [Practice],
    pub settlements: &'a [crate::civilization::Settlement],
    pub ways: &'a [crate::civilization::Way],
    pub borders: &'a [(Id, Geometry)],
    pub earlier: &'a [&'a CraftProduct],
}
#[cfg(test)]
pub(super) fn keep(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    keep_with_parent(g, i, c, None)
}
pub(super) fn keep_with_parent(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
    parent: Option<&CraftProduct>,
) -> Result<CraftProduct, String> {
    let mut out = CraftProduct::default();
    let mut all_wards = wards(g, i, c, &mut out)?;
    // Retain off-map vowed-city wards that cross into this region so they still weaken
    // refined child crafts and seal regional Doors inside them.
    if let Some(parent) = parent {
        let own_ids: std::collections::BTreeSet<Id> = all_wards.iter().map(|w| w.id).collect();
        for old in parent
            .landscapes
            .iter()
            .filter(|l| l.kind == LandscapeKind::WardInterior && !own_ids.contains(&l.id))
        {
            if let Some(ground) = g.d.clip(&old.geometry)? {
                let rim_id = Id::v5(old.id, b"rim");
                let rim = parent
                    .landscapes
                    .iter()
                    .find(|l| l.id == rim_id)
                    .and_then(|l| g.d.clip(&l.geometry).ok().flatten());
                all_wards.push(Ward {
                    id: old.id,
                    ground,
                    rim,
                });
            }
        }
    }
    hold_back(g, i.earlier, &all_wards, &mut out)?;
    for p in i.practices {
        out.bindings.push(crate::magic_foundations::Source {
            id: p.id,
            evidence: p.evidence,
            origin: crate::spatial::xy(g.k().interior_position(&p.geometry)?),
            geometry: p.geometry.clone(),
            radius_m: p.reach_m,
            body: crate::magic_foundations::SourceBody::Maintained {
                community: p.evidence,
            },
            pinned: true,
        });
    }
    Ok(out)
}

/// Metres from where it is kept at `level` that sanctity carries before falling to the
/// ward mark, `pace` times as far as across open country.
fn holds(level: f64, pace: f64) -> f64 {
    if level <= WARD {
        0.
    } else {
        REACH_M * pace * (level / WARD).ln()
    }
}
/// A centre of sanctity: its cause, where it stands, and its level.
struct Centre {
    cause: Id,
    at: Point,
    ground: Option<Geometry>,
    level: f64,
}
/// Ground held above the ward mark: what keeps it, at what level, and the ground.
struct Held {
    cause: Id,
    level: f64,
    ground: Geometry,
}
/// A ward: its identity, its ground, and the rim outside it where sanctity falls away.
struct Ward {
    id: Id,
    ground: Geometry,
    rim: Option<Geometry>,
}
/// The ground each centre and kept border holds above the ward mark.
fn hallowed(g: &Ground<'_>, i: &Inputs<'_>, c: &CraftControls) -> Result<Vec<Held>, String> {
    let mut out = vec![];
    for centre in centres(g, i, c)? {
        if let Some(ground) = centre_ground(g, i, c, &centre)? {
            out.push(Held {
                cause: centre.cause,
                level: centre.level,
                ground,
            });
        }
    }
    out.extend(borders(g, i, c)?);
    Ok(out)
}
/// The sanctuaries and old centres sanctity gathers at.
fn centres(g: &Ground<'_>, i: &Inputs<'_>, c: &CraftControls) -> Result<Vec<Centre>, String> {
    let k = g.k();
    let mut centres = vec![];
    for p in i.practices {
        centres.push(Centre {
            cause: p.id,
            at: crate::spatial::xy(k.interior_position(&p.geometry)?),
            ground: Some(p.geometry.clone()),
            level: SANCTUARY * p.strength.clamp(0., 1.) * c.strength,
        });
    }
    for s in i.settlements {
        centres.push(Centre {
            cause: s.id,
            at: s.center,
            ground: None,
            level: OLD_CENTRE * s.development.clamp(0., 1.) * c.strength,
        });
    }
    Ok(centres)
}
/// The land a centre holds: about it across open country, and out along each route walked
/// from it, further the busier the route, spreading from the route across the country
/// beside.
fn centre_ground(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
    centre: &Centre,
) -> Result<Option<Geometry>, String> {
    let k = g.k();
    let edge = g.edge("hallowed ground");
    let across = holds(centre.level, c.extent);
    if across <= 0. {
        return Ok(None);
    }
    let mut shapes: Vec<Geometry> = centre.ground.iter().cloned().collect();
    shapes.extend(halo(k, centre.at, &|_| across, &edge)?);
    let here = Geometry::Point {
        coordinates: atlas_map::Position::XY(centre.at),
    };
    for w in i.ways {
        if k.distance(&w.geometry, &here)? > across {
            continue;
        }
        let share = (w.use_weight / WALKED_REF_WEIGHT).clamp(0., 1.);
        let pace = c.extent * (1. + WALKED * share);
        let length = k.length(&w.geometry)?;
        let from = k.line_fraction(&w.geometry, atlas_map::Position::XY(centre.at))? * length;
        let width = |_: Point, along: f64| {
            let left = centre.level * (-(along - from).abs() / (REACH_M * pace)).exp();
            holds(left, c.extent)
        };
        shapes.extend(corridor(k, &w.geometry, &width, &edge)?);
    }
    Ok(union(k, &shapes)?
        .map(|s| g.ashore(&s))
        .transpose()?
        .flatten())
}
/// A kept border holds as thin as the map reads it, wider where it is kept above the ward
/// mark.
fn borders(g: &Ground<'_>, i: &Inputs<'_>, c: &CraftControls) -> Result<Vec<Held>, String> {
    let level = BORDER * c.strength;
    if level < WARD {
        return Ok(vec![]);
    }
    let width = holds(level, c.extent).max(g.mesh_m()).max(1_500.);
    let mut out = vec![];
    for (cause, b) in i.borders {
        let kept = corridor(g.k(), b, &|_, _| width, &g.edge("hallowed ground"))?;
        if let Some(ground) = kept.map(|s| g.ashore(&s)).transpose()?.flatten() {
            out.push(Held {
                cause: *cause,
                level,
                ground,
            });
        }
    }
    Ok(out)
}
/// The wards where sanctity holds, each with the rim outside it where it falls away.
fn wards(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
    out: &mut CraftProduct,
) -> Result<Vec<Ward>, String> {
    let k = g.k();
    let held = hallowed(g, i, c)?;
    let Some(all) = union(
        k,
        &held.iter().map(|h| h.ground.clone()).collect::<Vec<_>>(),
    )?
    else {
        return Ok(vec![]);
    };
    let mut wards = vec![];
    for ward in pieces(all) {
        let mut strongest: Option<(Id, f64)> = None;
        for h in &held {
            if k.relation(&h.ground, &ward, Predicate::Intersects)?
                && strongest.is_none_or(|s| h.level > s.1)
            {
                strongest = Some((h.cause, h.level));
            }
        }
        let Some((cause, level)) = strongest else {
            continue;
        };
        let heart = crate::spatial::xy(k.interior_position(&ward)?);
        let id = Id::v5(
            cause,
            format!(
                "ward {} {}",
                (heart[0] / 5_000.).round() as i64,
                (heart[1] / 5_000.).round() as i64
            )
            .as_bytes(),
        );
        out.landscapes.push(Landscape {
            id,
            source: cause,
            carrier: cause,
            kind: LandscapeKind::WardInterior,
            geometry: ward.clone(),
            strength: level.clamp(0.05, 1.),
            reach_m: REACH_M,
        });
        // Outside the ward sanctity falls from the ward mark to the rim's end.
        let fall_m = REACH_M * c.extent * (1. / RIM_END).ln();
        let beside = shore(k, &ward, &|_, _| fall_m, false, &g.edge("ward rims"))?;
        let rim = beside.map(|r| g.ashore(&r)).transpose()?.flatten();
        if let Some(rim) = &rim {
            out.landscapes.push(Landscape {
                id: Id::v5(id, b"rim"),
                source: cause,
                carrier: cause,
                kind: LandscapeKind::WardRim,
                geometry: rim.clone(),
                strength: level.clamp(0.05, 1.),
                reach_m: fall_m,
            });
        }
        wards.push(Ward {
            id,
            ground: ward,
            rim,
        });
    }
    Ok(wards)
}
/// Each earlier craft's ground inside a ward is held weaker there, and the force held
/// back gathers on the same craft's ground at the rim; a door inside a ward is sealed.
/// Nothing is taken away: each is a meeting on the ground where it happens.
fn hold_back(
    g: &Ground<'_>,
    earlier: &[&CraftProduct],
    wards: &[Ward],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let k = g.k();
    let mut meetings = vec![];
    for ward in wards {
        let ward_id = &ward.id;
        for other in earlier.iter().flat_map(|c| &c.landscapes) {
            let door = matches!(other.kind, LandscapeKind::Door);
            let inside = if door {
                Reaction::SealedDoor
            } else {
                Reaction::Warded
            };
            let mut areas = vec![(&ward.ground, inside)];
            if let (Some(rim), false) = (&ward.rim, door) {
                areas.push((rim, Reaction::WardEdge));
            }
            for (area, reaction) in areas {
                let Some(shared) = areal_overlay(k, &other.geometry, area, Overlay::Intersection)?
                else {
                    continue;
                };
                meetings.push(Meeting {
                    id: Id::v5(other.id, format!("{reaction:?} {ward_id}").as_bytes()),
                    first: other.id,
                    second: *ward_id,
                    reaction,
                    geometry: shared,
                    strength: other.strength,
                });
            }
        }
    }
    out.meetings.extend(meetings);
    Ok(())
}
