//! Where two crafts meet: the ground where both hold enough to strain against each other,
//! outlined from the strain itself, and named by the landscape of each craft nearest it.
use super::{
    lattice::{Lattice, Region},
    *,
};
use atlas_map::Position;

/// The fronts where `strain` is positive, each recorded as a meeting of the earlier
/// craft's landscape and this craft's nearest it. Returns each front's outline so the
/// meeting's own changes to the world can follow it.
pub(super) fn meet(
    l: &Lattice<'_, '_>,
    strain: &[f64],
    earlier: &[Landscape],
    reaction: Reaction,
    out: &mut CraftProduct,
) -> Result<Vec<(Id, Geometry)>, String> {
    let k = l.g.d.kernel;
    let mut fronts = vec![];
    for Region { cells, geometry } in l.regions(strain, true)? {
        let at = Geometry::Point {
            coordinates: Position::XY(l.g.m.points[cells[0]]),
        };
        let nearest = |of: &[Landscape]| -> Result<Option<Id>, String> {
            let mut best: Option<(f64, Id)> = None;
            for s in of {
                let d = k.distance(&s.geometry, &at)?;
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, s.id));
                }
            }
            Ok(best.map(|(_, id)| id))
        };
        let (Some(first), Some(second)) = (nearest(earlier)?, nearest(&out.landscapes)?) else {
            continue;
        };
        let mean = cells.iter().map(|&i| strain[i] + 1.).sum::<f64>() / cells.len() as f64;
        // Two fronts can lie between the same pair of landscapes; each is its own meeting.
        let id = Id::v5(
            first,
            format!("{reaction:?} {second} {}", cells[0]).as_bytes(),
        );
        out.meetings.push(Meeting {
            id,
            first,
            second,
            reaction,
            geometry: geometry.clone(),
            strength: (mean / 3.).clamp(0.05, 1.),
        });
        fronts.push((id, geometry));
    }
    Ok(fronts)
}
