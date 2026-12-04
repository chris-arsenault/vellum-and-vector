//! Hallowed: made by communities. It gathers where people have held a place over
//! generations, at old centres of settlement and at sanctuaries, holds along the
//! boundaries they keep, and travels along the routes they walk. Within its ground the
//! other crafts weaken; what is held back gathers along the outer edge, so the land just
//! outside a great sanctuary is the more dangerous for it. Doors within it seal.
use super::{
    lattice::{Lattice, Region},
    *,
};
use crate::{
    chance::{Chance, Front},
    civilization::{Cultures, Realms, RegionalPlaces, RegionalWays, Settlements},
    geography::Upstream,
};
use atlas_map::spatial::Overlay;
#[cfg(test)]
#[path = "hallowed_tests.rs"]
mod tests;

/// Sanctity a sanctuary gives its ground at full strength, an old centre at full
/// development, and a maintained border.
const SANCTUARY: f64 = 1.;
const OLD_CENTRE: f64 = 1.;
const BORDER: f64 = 0.35;
/// How much faster sanctity travels along a walked route than across open country, at
/// the busiest route's use.
const WALKED: f64 = 5.;
/// Metres sanctity carries across open country before falling to a third, and how
/// unevenly its front advances.
const REACH_M: f64 = 30_000.;
const ROUGHNESS: f64 = 0.45;
/// Sanctity that holds a ward, and the share of it at which the rim outside ends.
const WARD: f64 = 0.35;
const RIM_END: f64 = 0.3;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let k = g.d.kernel;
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
    // of a domain ruled from their temple.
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
    let borders: Vec<Geometry> = up
        .get::<Realms>()?
        .polities
        .iter()
        .filter(|p| {
            p.form == crate::civilization::Form::TempleDomain
                && keepers.iter().any(|s| s.id == p.capital)
        })
        .filter_map(|p| k.boundary(&p.territory).ok().flatten())
        .collect();
    keep(
        g,
        &Inputs {
            practices: &practices,
            settlements: &keepers,
            ways: &ways.segments,
            borders: &borders,
            earlier: &earlier,
        },
        c,
    )
}
/// What Hallowed grows from: sanctuaries, settlements, the routes walked between them and
/// the borders kept, and the crafts it holds back.
pub(super) struct Inputs<'a> {
    pub practices: &'a [Practice],
    pub settlements: &'a [crate::civilization::Settlement],
    pub ways: &'a [crate::civilization::Way],
    pub borders: &'a [Geometry],
    pub earlier: &'a [&'a CraftProduct],
}
pub(super) fn keep(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let l = Lattice::new(g);
    let sanctity = spread(&l, &gather(&l, i)?, c);
    let mut out = CraftProduct::default();
    let wards = wards(&l, &sanctity, &mut out)?;
    hold_back(&l, i.earlier, &wards, &mut out)?;
    for p in i.practices {
        out.bindings.push(crate::magic_foundations::Source {
            id: p.id,
            evidence: p.evidence,
            origin: crate::spatial::xy(g.d.kernel.interior_position(&p.geometry)?),
            geometry: p.geometry.clone(),
            radius_m: p.reach_m,
            body: crate::magic_foundations::SourceBody::Maintained {
                community: p.evidence,
            },
            pinned: true,
        });
    }
    out.field = Some(l.field(&sanctity));
    Ok(out)
}

/// The practice sanctity grows from: the stations it gathers at with their levels, and
/// how much walking each station's routes see, from nought to the busiest route's.
struct Practised {
    sources: Vec<(usize, f64)>,
    walked: Vec<f64>,
}
/// Where sanctity gathers, at what level, and how much walking each station's routes see.
fn gather(l: &Lattice<'_, '_>, i: &Inputs<'_>) -> Result<Practised, String> {
    let k = l.g.d.kernel;
    let mut sources = vec![];
    for p in i.practices {
        if let Some(n) = l.station(crate::spatial::xy(k.interior_position(&p.geometry)?)) {
            sources.push((n, SANCTUARY * p.strength.clamp(0., 1.)));
        }
    }
    for s in i.settlements {
        if let Some(n) = l.station(s.center) {
            sources.push((n, OLD_CENTRE * s.development.clamp(0., 1.)));
        }
    }
    let mut on_border = vec![false; l.len()];
    for b in i.borders {
        for n in l.along(b) {
            if !on_border[n] {
                on_border[n] = true;
                sources.push((n, BORDER));
            }
        }
    }
    let busiest = i
        .ways
        .iter()
        .map(|w| w.use_weight)
        .fold(0., f64::max)
        .max(1e-9);
    let mut walked = vec![0f64; l.len()];
    for w in i.ways {
        for n in l.along(&w.geometry) {
            walked[n] = walked[n].max(w.use_weight / busiest);
        }
    }
    Ok(Practised { sources, walked })
}
/// Sanctity from each source on a rough front that runs along the walked routes and
/// creeps across open country, falling with the time it takes.
fn spread(l: &Lattice<'_, '_>, practised: &Practised, c: &CraftControls) -> Vec<f64> {
    let walked = &practised.walked;
    let reach = REACH_M * c.extent;
    let mut sanctity = vec![0f64; l.len()];
    for (n, &(at, level)) in practised.sources.iter().enumerate() {
        if level <= 0. {
            continue;
        }
        let front = Front {
            chance: Chance::for_seed(l.g.seed, "hallowed front").nth(n as i32),
            roughness: ROUGHNESS,
        };
        let arrival = front.arrivals(l, &[at], reach * 6., |_, j| {
            l.land(j).then(|| 1. + WALKED * walked[j])
        });
        for (s, t) in sanctity.iter_mut().zip(arrival) {
            if t.is_finite() {
                *s = s.max(level * c.strength * (-t / reach).exp());
            }
        }
    }
    sanctity
}
/// The wards where sanctity holds, and the rim outside each where it falls away.
fn wards(
    l: &Lattice<'_, '_>,
    sanctity: &[f64],
    out: &mut CraftProduct,
) -> Result<Vec<(Geometry, Geometry)>, String> {
    let inside: Vec<f64> = (0..l.len())
        .map(|n| if l.land(n) { sanctity[n] - WARD } else { -1. })
        .collect();
    let held = |n: usize| sanctity[n] >= WARD;
    let rim: Vec<f64> = (0..l.len())
        .map(|n| {
            if l.land(n) && !held(n) && l.neighbors(n).any(|(j, _)| held(j)) {
                sanctity[n] - WARD * RIM_END
            } else {
                -1.
            }
        })
        .collect();
    let rims = l.regions(&rim, true)?;
    let k = l.g.d.kernel;
    let mut wards = vec![];
    for Region { cells, geometry } in l.regions(&inside, true)? {
        let mean = cells.iter().map(|&n| sanctity[n]).sum::<f64>() / cells.len() as f64;
        let id = Id::v5(l.g.d.id("hallowed", cells[0]), b"ward");
        // The rim of this ward is the rim ground beside it.
        let edge = rims
            .iter()
            .filter(|r| {
                r.cells
                    .iter()
                    .any(|&n| l.neighbors(n).any(|(j, _)| cells.contains(&j)))
            })
            .map(|r| r.geometry.clone())
            .collect::<Vec<_>>();
        // A ward that fills its ground to the coast has no rim.
        let edge = if edge.is_empty() {
            None
        } else {
            k.union_all(&edge)?
        };
        out.landscapes.push(Landscape {
            id,
            source: id,
            carrier: id,
            kind: LandscapeKind::WardInterior,
            geometry: geometry.clone(),
            strength: mean.clamp(0.05, 1.),
            reach_m: REACH_M,
        });
        if let Some(edge) = edge {
            out.landscapes.push(Landscape {
                id: Id::v5(id, b"rim"),
                source: id,
                carrier: id,
                kind: LandscapeKind::WardRim,
                geometry: edge.clone(),
                strength: mean.clamp(0.05, 1.),
                reach_m: REACH_M,
            });
            wards.push((geometry, edge));
        }
    }
    Ok(wards)
}
/// Each earlier craft's ground inside a ward is held weaker there, and the force held
/// back gathers on the same craft's ground at the rim; a door inside a ward is sealed.
/// Nothing is taken away: each is a meeting on the ground where it happens.
fn hold_back(
    l: &Lattice<'_, '_>,
    earlier: &[&CraftProduct],
    wards: &[(Geometry, Geometry)],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let k = l.g.d.kernel;
    let mut meetings = vec![];
    for (ward, rim) in wards {
        let ward_id = out
            .landscapes
            .iter()
            .find(|s| s.kind == LandscapeKind::WardInterior && &s.geometry == ward)
            .map_or(Id::NIL, |s| s.id);
        for other in earlier.iter().flat_map(|c| &c.landscapes) {
            let door = matches!(other.kind, LandscapeKind::Door);
            for (area, reaction) in [
                (
                    ward,
                    if door {
                        Reaction::SealedDoor
                    } else {
                        Reaction::Warded
                    },
                ),
                (rim, Reaction::WardEdge),
            ] {
                if door && reaction == Reaction::WardEdge {
                    continue;
                }
                let Some(g) = k
                    .overlay(&other.geometry, area, Overlay::Intersection)?
                    .and_then(atlas_map::regions::polygon)
                else {
                    continue;
                };
                meetings.push(Meeting {
                    id: Id::v5(other.id, format!("{reaction:?} {ward_id}").as_bytes()),
                    first: other.id,
                    second: ward_id,
                    reaction,
                    geometry: g,
                    strength: other.strength,
                });
            }
        }
    }
    out.meetings.extend(meetings);
    Ok(())
}
