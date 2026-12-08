//! Where two crafts meet: the ground one craft's landscape shares with another's, each
//! such ground a meeting of the two landscapes. Which landscapes meet is the meeting
//! craft's to say: the ones that hold enough of each craft to strain against the other.
use super::*;

/// The ground each of `earlier`'s landscapes shares with each of `own`, recorded as a
/// meeting of the two and returned with its ground so the meeting's changes to the world
/// can follow it.
pub(super) fn meet(
    g: &Ground<'_>,
    earlier: &[&Landscape],
    own: &[&Landscape],
    reaction: Reaction,
    out: &mut CraftProduct,
) -> Result<Vec<(Id, Geometry)>, String> {
    let k = g.k();
    let mut fronts = vec![];
    for a in earlier {
        for b in own {
            if !k.relation(
                &a.geometry,
                &b.geometry,
                atlas_map::spatial::Predicate::Intersects,
            )? {
                continue;
            }
            let shared = areal_overlay(
                k,
                &a.geometry,
                &b.geometry,
                atlas_map::spatial::Overlay::Intersection,
            )?;
            let Some(geometry) = shared else { continue };
            let id = Id::v5(a.id, format!("{reaction:?} {}", b.id).as_bytes());
            out.meetings.push(Meeting {
                id,
                first: a.id,
                second: b.id,
                reaction,
                geometry: geometry.clone(),
                strength: a.strength.min(b.strength),
            });
            fronts.push((id, geometry));
        }
    }
    Ok(fronts)
}
/// The landscapes of `of` whose kind is one of `kinds`.
pub(super) fn of_kinds<'a>(of: &'a [Landscape], kinds: &[LandscapeKind]) -> Vec<&'a Landscape> {
    of.iter().filter(|s| kinds.contains(&s.kind)).collect()
}
