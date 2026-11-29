//! How tightly households live: the people a built square kilometre holds where its
//! households take the ground they can afford.
//!
//! Ground is dear where many people live within a short walk, as a farmstead's plot is
//! many times a townsman's. A household's purse is what its quarter's trade gives it beside
//! the settlement's ordinary means. Where ground is dear for the purse, households take
//! less of it and built ground holds more people; where it is cheap for the purse they
//! spread. A district's character adds how its own households live. Settling reads the
//! result as the room built ground offers, and building as the ground people lack.
use super::work::{habitable, km2, working, Work};
use crate::{
    field::Field,
    storage::{Band, ReadBand},
    town::settings::DAILY_REACH,
};
use std::io;

/// The farthest neighbours whose number makes ground dear: half the daily walk, about ten
/// minutes on foot.
pub(super) const WALK: f64 = DAILY_REACH / 2.;
/// The neighbours within that walk for whom the `room` question is answered: a large
/// village.
const NEIGHBOURS: f64 = 300.;

/// The people a built square kilometre holds. `room` is what it holds for households of
/// ordinary means with a village's neighbours. `neighbours` are the people living within a
/// short walk, `purse` what the households here can pay beside ordinary means, and
/// `character` how the district's households live beside ordinary ones. `thrift` is how
/// strongly neighbours thin, and a full purse widens, the ground a household takes.
pub(super) fn held(room: f64, neighbours: f64, purse: f64, character: f64, thrift: f64) -> f64 {
    // A first household has itself for a neighbour.
    let dearness = (neighbours.max(1.) / NEIGHBOURS).powf(thrift);
    let means = if purse > 0. { purse.powf(thrift) } else { 1. };
    room * dearness / means * character
}

/// The people living within a short walk of a point where `density` people per square
/// kilometre live round it.
pub(super) fn neighbours(density: f64) -> f64 {
    density.max(0.) * std::f64::consts::PI * (WALK / 1000.).powi(2)
}

/// How households live: how strongly neighbours thin, and a full purse widens, the ground a
/// household takes, and how much closer households live for each wall standing round them.
#[derive(Clone, Copy)]
pub struct Living {
    pub ground_thrift: f64,
    pub wall_premium: f64,
}

/// The people per square kilometre living within a short walk of each cell: its own, and
/// its neighbours' where the cells are finer than the walk.
fn crowd(field: &Field, residents: &ReadBand<f64>) -> io::Result<Vec<f64>> {
    let mesh = &field.mesh;
    let mut living = Vec::with_capacity(mesh.len());
    for cell in 0..mesh.len() {
        living.push(residents.get(cell)?.max(0.) * km2(field, cell));
    }
    let mut crowd = Vec::with_capacity(mesh.len());
    for cell in 0..mesh.len() {
        let (mut people, mut land) = (living[cell], km2(field, cell));
        for neighbour in mesh.cells_within(mesh.position(cell), WALK) {
            if neighbour == cell {
                continue;
            }
            let near = (1. - (mesh.physical_distance(cell, neighbour) / WALK).powi(2)).max(0.);
            people += near * living[neighbour];
            land += near * km2(field, neighbour);
        }
        crowd.push(if land > 0. { people / land } else { 0. });
    }
    Ok(crowd)
}

/// The people a built square kilometre holds at each cell: by the people living within a
/// walk of it, what its households can pay beside the ordinary means of everyone on the
/// map, its district's character and the walls standing round it. On a map whose cells are
/// wider than a walk a cell's neighbours are its own people, so open country spreads and a
/// crowded cell lives closer.
pub(super) fn settled(
    field: &Field,
    work: &Work,
    residents: &ReadBand<f64>,
    (room, wealth): (&ReadBand<f64>, &ReadBand<f64>),
    living: Living,
) -> io::Result<Band<f64>> {
    let mut held_at = working(field);
    let crowd = crowd(field, residents)?;
    // Ordinary means: what the map's people can pay, one with another.
    let (mut people, mut means) = (0., 0.);
    for cell in 0..field.mesh.len() {
        let living = residents.get(cell)?.max(0.) * km2(field, cell);
        people += living;
        means += living * wealth.get(cell)?.max(0.);
    }
    let ordinary = if people > 0. && means > 0. {
        means / people
    } else {
        1.
    };
    for (cell, &density) in crowd.iter().enumerate() {
        if !habitable(field, cell)? {
            continue;
        }
        held_at.set(
            cell,
            held(
                room.get(cell)?,
                neighbours(density),
                wealth.get(cell)? / ordinary,
                walled(work.enclosed(cell), living.wall_premium),
                living.ground_thrift,
            ),
        )?;
    }
    Ok(held_at)
}

/// How many times the people of open ground built ground holds inside walls: each circuit
/// standing round it adds the premium, by the share of the circuit that stands.
pub(super) fn walled(enclosed: f64, premium: f64) -> f64 {
    1. + premium.max(0.) * enclosed.max(0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_neighbours_put_more_people_on_built_ground_and_a_full_purse_fewer() {
        let village = held(8_000., NEIGHBOURS, 1., 1., 0.5);
        assert_eq!(village, 8_000.);
        // Four times the neighbours hold twice the people; a purse four times fuller, half.
        assert_eq!(held(8_000., 4. * NEIGHBOURS, 1., 1., 0.5), 16_000.);
        assert_eq!(held(8_000., NEIGHBOURS, 4., 1., 0.5), 4_000.);
        // A full purse among many neighbours lives as a villager does.
        assert_eq!(held(8_000., 4. * NEIGHBOURS, 4., 1., 0.5), village);
        // A lone farmstead spreads; character acts on top; without thrift nothing changes.
        assert!(held(8_000., 5., 1., 1., 0.5) < 0.2 * village);
        assert_eq!(held(8_000., NEIGHBOURS, 1., 2.5, 0.5), 20_000.);
        assert_eq!(held(8_000., 4. * NEIGHBOURS, 4., 1., 0.), village);
        assert!(held(8_000., 0., 1., 1., 0.5) > 0.);
    }

    #[test]
    fn ground_inside_a_wall_holds_more_by_the_share_of_the_wall_that_stands() {
        // One whole wall adds the premium; a wall a third built, a third of it; no wall or
        // no premium, nothing.
        assert_eq!(walled(1., 0.2), 1.2);
        assert!((walled(1. / 3., 0.3) - 1.1).abs() < 1e-12);
        assert_eq!(walled(0., 0.2), 1.);
        assert_eq!(walled(1., 0.), 1.);
    }

    #[test]
    fn a_walk_reaches_about_two_square_kilometres() {
        assert!((neighbours(1_000.) - 2_010.6).abs() < 1.);
        assert_eq!(neighbours(-5.), 0.);
    }
}
