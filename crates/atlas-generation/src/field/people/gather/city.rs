//! A City map's households move from where they stand.
//!
//! The parent map hands a City its people spread evenly over each coarse cell. In a pass,
//! the households a cell cannot hold even fully built set out together, one step at a
//! time: a crowd steps to a less crowded neighbouring cell that a ticket draws, weighted
//! by the people that ground would take, how well it suits a city this turn and how
//! easily the way is passed. People only ever step from more crowded ground to less, so a
//! crowded quarter presses outward along its ways onto the ground round it and nothing
//! piles up. In the map's first turn its people are settling in: those with room step the
//! same way, once, which wears away the square edges of the parent's cells. After that,
//! people with room stay where they are, and builders build where the people now stand
//! (`building`).
//!
//! Chance enters twice. The ticket sends a whole crowd one way, so a spill runs in
//! tongues, and a tongue that reaches open ground is followed by the crowds behind it.
//! The ground's favour swells and falls from place to place and drifts from turn to turn,
//! so one side of a city fills before another.
use crate::{
    chance::{best, order, Chance, Noise},
    field::{
        people::{
            building::buildable,
            dwelling::WALK,
            growth::Guidance,
            work::{habitable, km2, Work},
        },
        shared::Scalar,
        Field,
    },
    human::operations::HouseholdTransfers,
    storage::{Band, ReadBand},
};
use smallvec::SmallVec;
use std::io;

/// The share of the people a cell cannot hold who set out at each step.
const SETTING_OUT: f64 = 0.5;
/// The share of people with room who step toward emptier ground beside them while a map's
/// people are settling in: enough over the first turn to carry them about half a coarse
/// cell, so the squares of the parent's cells do not stand in the city.
const SETTLING_IN: f64 = 0.5;
/// How far the ground's favour rises above and falls below ordinary ground.
const FAVOUR: f64 = 0.5;
/// The breadth of a swell of favour, in metres.
const FAVOUR_SWELL: f64 = 1_500.;
/// How much a prominent place or major work adds to how well its ground suits settlers.
const PLACE: f64 = 0.6;
/// How much standing on a principal road adds to how well ground suits settlers.
const ROAD: f64 = 1.;
/// The fewest people worth a step.
const FEW: f64 = 1e-6;

/// One cell as a crowd finds it.
pub(super) struct Cell {
    /// The people living on the cell.
    pub people: f64,
    /// The people its ground holds once built on, with the households its fields feed.
    pub room: f64,
    /// How well the ground suits settlers this turn; nought turns them away.
    pub suits: f64,
    /// Each neighbouring cell and the share of a journey the step to it passes on.
    pub ways: SmallVec<[(usize, f64); 4]>,
}

/// The draws of one step. `wildness` scales chance's part: at nought every crowd takes the
/// way that weighs most.
#[derive(Clone, Copy)]
pub(super) struct Rolls {
    pub chance: Chance,
    pub wildness: f64,
    /// The map's people are settling in: in its first turn the parent's even spread is
    /// placed once, so people with room step too.
    pub settling_in: bool,
}
impl Rolls {
    fn draw(&self, from: usize, to: usize) -> f64 {
        0.5 + (self.chance.unit([from as f64, to as f64]) - 0.5) * self.wildness
    }
    fn at_step(self, step: usize) -> Self {
        Self {
            chance: self.chance.nth(step as i32),
            ..self
        }
    }
}

/// How crowded a cell is: its people over its room.
fn crowding(cell: &Cell) -> f64 {
    cell.people / cell.room.max(FEW)
}

/// The people who would leave two cells equally crowded if they went from `from` to `to`:
/// none where `to` is the more crowded or has no room.
fn levelling(from: &Cell, to: &Cell) -> f64 {
    let gap = crowding(from) - crowding(to);
    if gap <= 0. || to.room <= 0. {
        return 0.;
    }
    let room = from.room.max(FEW);
    gap * room * to.room / (room + to.room)
}

/// What a step from `from` weighs for a crowd: the people the ground at its end would
/// take, how well that ground suits, and how easily the way is passed.
fn weighs(cells: &[Cell], from: usize, (to, passed): (usize, f64)) -> f64 {
    passed.max(0.) * cells[to].suits.max(0.) * levelling(&cells[from], &cells[to])
}

/// The neighbour a crowd leaving `from` steps to, if any is less crowded and suits.
fn heading(cells: &[Cell], from: usize, rolls: &Rolls) -> Option<usize> {
    best(
        cells[from]
            .ways
            .iter()
            .copied()
            .filter(|&way| weighs(cells, from, way) > 0.),
        |&way| order(weighs(cells, from, way), rolls.draw(from, way.0)),
    )
    .map(|(to, _)| to)
}

/// The people of a cell who would go at a step, and the share of them who do: the people
/// it cannot hold; or, while the map's people are settling in, everyone on it.
fn willing(cell: &Cell, settling_in: bool) -> (f64, f64) {
    let beyond = cell.people - cell.room;
    if beyond > FEW {
        (beyond, SETTING_OUT)
    } else if settling_in {
        (cell.people, SETTLING_IN)
    } else {
        (0., 0.)
    }
}

/// One step of every crowd, as the moves made: from, to and the people who went. A crowd
/// is the share going of the people willing, and no more than that share of what would
/// leave its cell as crowded as the ground it steps onto. Every crowd steps from where
/// things stood when the step began.
pub(super) fn step(cells: &mut [Cell], rolls: &Rolls) -> Vec<(usize, usize, f64)> {
    let mut crowds = Vec::new();
    for from in 0..cells.len() {
        let (willing, share) = willing(&cells[from], rolls.settling_in);
        if willing <= FEW {
            continue;
        }
        if let Some(to) = heading(cells, from, rolls) {
            let crowd = share * willing.min(levelling(&cells[from], &cells[to]));
            crowds.push((from, to, crowd));
        }
    }
    crowds.retain(|&(_, _, crowd)| crowd > FEW);
    for &(from, to, crowd) in &crowds {
        cells[from].people -= crowd;
        cells[to].people += crowd;
    }
    crowds
}

/// The steps of one pass, as the transfers that carry them out in order. Each transfer
/// names the share of the people then standing on its source.
pub(super) fn settle(cells: &mut [Cell], rolls: Rolls, steps: usize) -> Vec<HouseholdTransfers> {
    let mut transfers = Vec::new();
    for at in 0..steps {
        let before: Vec<f64> = cells.iter().map(|cell| cell.people).collect();
        let moves = step(cells, &rolls.at_step(at));
        if moves.is_empty() {
            break;
        }
        transfers.extend(
            moves
                .into_iter()
                .map(|(from, to, moved)| HouseholdTransfers {
                    sources: vec![(from, (moved / before[from]).min(1.))],
                    receivers: vec![(to, 1.)],
                }),
        );
    }
    transfers
}

/// How well ground suits settlers: the template's weight, more on a principal road and
/// beside a prominent place, and in or out of favour as the turn finds it (`favour` runs
/// from minus one to one). Ground the template reserves suits no one.
// owner-direction(2026-11-25): household placement responds to the major roads laid in earlier city rounds.
fn suit(weight: f64, road: f64, place: f64, favour: f64) -> f64 {
    weight.max(0.)
        * (1. + ROAD * road.clamp(0., 1.))
        * (1. + PLACE * place.clamp(0., 1.))
        * (1. + FAVOUR * favour)
}

/// How well each cell's ground suits settlers this turn.
fn suits(field: &Field, city: &Guidance, favour: &Noise, cell: usize) -> f64 {
    let mesh = field.mesh();
    let [ox, oy] = mesh.origin();
    let [x, y] = mesh.position(cell);
    let at = |values: &[f64]| values.get(cell).copied().unwrap_or(0.);
    suit(
        city.weight[cell],
        at(&city.road_access),
        at(&city.places),
        favour.drifting([ox + x, oy + y], city.turn as f64),
    )
}

/// The steps out of a cell: its neighbours and the share of a journey each step passes.
fn ways(field: &Field, work: &Work, cell: usize) -> io::Result<SmallVec<[(usize, f64); 4]>> {
    let mut ways = SmallVec::new();
    for edge in 0..3 {
        if let Some(next) = field.mesh().neighbor(cell, edge) {
            ways.push((next, super::step_passed(work, cell, edge)?));
        }
    }
    Ok(ways)
}

/// The map's cells as a crowd finds them. A cell's room is what its buildable ground holds
/// as its neighbours live, with the households its own land feeds.
fn cells(
    field: &Field,
    work: &Work,
    city: &Guidance,
    residents: &ReadBand<f64>,
    ground: (&Band<f64>, &ReadBand<f64>),
) -> io::Result<Vec<Cell>> {
    let (held, fed) = ground;
    let slope = field.shared().scalar(Scalar::Slope);
    let favour = Chance::named(city.seed, "city.households.favour").noise(FAVOUR_SWELL, 3);
    let mut cells = Vec::with_capacity(field.mesh().len());
    for cell in 0..field.mesh().len() {
        let dry = f64::from(u8::from(habitable(field, cell)?));
        let area = km2(field, cell);
        let holds = held.get(cell)? * buildable(slope.get(cell)?) + fed.get(cell)?.max(0.);
        cells.push(Cell {
            people: residents.get(cell)?.max(0.) * area,
            room: dry * holds * area,
            suits: dry * suits(field, city, &favour, cell),
            ways: ways(field, work, cell)?,
        });
    }
    for link in &work.going.linked {
        cells[link.a].ways.push((link.b, link.into_b));
        cells[link.b].ways.push((link.a, link.into_a));
    }
    Ok(cells)
}

// owner-direction(2026-11-25): distribute census households across overlapping catchments according to usable ground and access to livelihoods.
/// One pass of a City's households: every crowd steps as far as a short walk.
pub(super) fn households(
    field: &Field,
    work: &Work,
    city: &Guidance,
    residents: &ReadBand<f64>,
    ground: (&Band<f64>, &ReadBand<f64>),
) -> io::Result<Vec<HouseholdTransfers>> {
    let mut cells = cells(field, work, city, residents, ground)?;
    let span = (field.mesh().area(0).max(1.)).sqrt();
    let steps = (WALK / span).ceil().max(1.) as usize;
    let rolls = Rolls {
        chance: Chance::named(city.seed, "city.households")
            .nth(city.turn as i32)
            .nth(work.gathered),
        wildness: 1.,
        settling_in: city.turn <= 1,
    };
    Ok(settle(&mut cells, rolls, steps))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: f64 = 100.;

    /// Level open ground `wide` cells across and `deep` down, each cell joined to the four
    /// beside it, with room for a hundred people.
    fn ground(wide: usize, deep: usize) -> Vec<Cell> {
        (0..wide * deep)
            .map(|cell| {
                let (x, y) = (cell % wide, cell / wide);
                let mut ways = SmallVec::new();
                for (near, to) in [
                    (x > 0, cell.wrapping_sub(1)),
                    (x + 1 < wide, cell + 1),
                    (y > 0, cell.wrapping_sub(wide)),
                    (y + 1 < deep, cell + wide),
                ] {
                    if near {
                        ways.push((to, 1.));
                    }
                }
                Cell {
                    people: 0.,
                    room: ROOM,
                    suits: 1.,
                    ways,
                }
            })
            .collect()
    }

    fn rolls(seed: i32, wildness: f64) -> Rolls {
        Rolls {
            chance: Chance::named(seed, "test.households"),
            wildness,
            settling_in: false,
        }
    }

    /// A town of `people` crowded onto the middle cell of ground 21 by 21, after `passes`
    /// passes of twelve steps under one roll.
    fn spilt(seed: i32, wildness: f64, people: f64, passes: usize) -> Vec<Cell> {
        let mut cells = ground(21, 21);
        cells[10 * 21 + 10].people = people;
        for pass in 0..passes {
            let rolls = rolls(seed, wildness);
            settle(
                &mut cells,
                Rolls {
                    chance: rolls.chance.nth(pass as i32),
                    ..rolls
                },
                12,
            );
        }
        cells
    }

    fn living(cells: &[Cell]) -> f64 {
        cells.iter().map(|cell| cell.people).sum()
    }

    fn settled(cells: &[Cell]) -> Vec<bool> {
        cells.iter().map(|cell| cell.people > 1.).collect()
    }

    /// The share of cells settled in one town or the other that both settle.
    fn alike(a: &[Cell], b: &[Cell]) -> f64 {
        let (a, b) = (settled(a), settled(b));
        let both = a.iter().zip(&b).filter(|(a, b)| **a && **b).count();
        let either = a.iter().zip(&b).filter(|(a, b)| **a || **b).count();
        both as f64 / either.max(1) as f64
    }

    #[test]
    fn a_crowd_spills_onto_the_ground_round_it_until_everyone_has_room() {
        // In: 6,000 people on one cell of open ground that holds 100 to the cell.
        // Out: nobody is lost, no cell is left holding more than its room, and the town
        // covers the sixty cells its people need and a thin fringe beyond.
        let cells = spilt(7, 1., 6_000., 40);
        assert!((living(&cells) - 6_000.).abs() < 1e-6);
        let fullest = cells.iter().map(|cell| cell.people).fold(0., f64::max);
        assert!(fullest <= ROOM * 1.001, "{fullest}");
        let covered = settled(&cells).iter().filter(|settled| **settled).count();
        assert!((60..=110).contains(&covered), "{covered}");
    }

    #[test]
    fn people_with_room_stay_where_they_are_once_the_map_has_settled_in() {
        // In: eighty people, well within their room, beside empty ground.
        // Out: after the first turn no one goes, however many steps are offered.
        let mut cells = ground(2, 1);
        cells[0].people = 80.;
        assert!(settle(&mut cells, rolls(3, 1.), 50).is_empty());
        // While the map is settling in, forty going would leave the two alike, and half
        // of those go at the first step.
        let settling = Rolls {
            settling_in: true,
            ..rolls(3, 1.)
        };
        let moves = step(&mut cells, &settling);
        assert_eq!(moves.len(), 1);
        assert!((moves[0].2 - 20.).abs() < 1e-9, "{}", moves[0].2);
    }

    #[test]
    fn settling_in_wears_the_parents_square_edges_away() {
        // In: a row of twenty cells, the left ten holding eighty people and the right ten
        // twenty, as two of the parent's cells hand them down; three passes of settling in.
        // Out: nobody is lost, and the step of sixty between the two halves has become a
        // slope: no two neighbours differ by more than fifteen.
        let mut cells = ground(20, 1);
        for (at, cell) in cells.iter_mut().enumerate() {
            cell.people = if at < 10 { 80. } else { 20. };
        }
        for pass in 0..3 {
            let rolls = rolls(4, 1.);
            let settling = Rolls {
                chance: rolls.chance.nth(pass),
                settling_in: true,
                ..rolls
            };
            settle(&mut cells, settling, 12);
        }
        assert!((living(&cells) - 1_000.).abs() < 1e-6);
        let steepest = cells
            .windows(2)
            .map(|pair| (pair[0].people - pair[1].people).abs())
            .fold(0., f64::max);
        assert!(steepest < 15., "{steepest}");
    }

    #[test]
    fn a_crowd_steps_only_onto_less_crowded_ground_and_reserved_ground_takes_none() {
        // In: a crowd of 300 beyond its room in the middle of a row; the cell to its left
        // is more crowded still, the cell to its right is empty.
        // Out: the one move goes right, and leaves the middle no less crowded than the
        // ground it stepped onto.
        let mut cells = ground(3, 1);
        cells[0].people = ROOM + 500.;
        cells[1].people = ROOM + 300.;
        let moves = step(&mut cells, &rolls(5, 1.));
        assert_eq!(moves.iter().filter(|m| m.0 == 1).count(), 1);
        assert!(moves.iter().all(|&(from, to, _)| to > from));
        assert!(cells[1].people >= cells[2].people);
        // Reserved ground beside a crowd stays empty.
        let mut cells = ground(3, 1);
        cells[1].people = ROOM + 300.;
        cells[0].suits = 0.;
        settle(&mut cells, rolls(5, 1.), 20);
        assert_eq!(cells[0].people, 0.);
        assert!(cells[2].people > 0.);
    }

    #[test]
    fn a_spill_runs_further_along_the_way_that_is_easier_passed() {
        // In: the same crowd on ground where steps along the middle row pass four times
        // as much of a journey as steps off it, under forty rolls.
        // Out: more people end along the row than the same distance across it.
        let (mut along, mut across) = (0., 0.);
        for seed in 0..40 {
            let mut cells = ground(21, 21);
            for (at, cell) in cells.iter_mut().enumerate() {
                for way in &mut cell.ways {
                    if !(at / 21 == 10 && way.0 / 21 == 10) {
                        way.1 = 0.25;
                    }
                }
            }
            cells[10 * 21 + 10].people = 3_000.;
            settle(&mut cells, rolls(seed, 1.), 60);
            for far in 3..=10 {
                along += cells[10 * 21 + 10 + far].people + cells[10 * 21 + 10 - far].people;
                across += cells[(10 + far) * 21 + 10].people + cells[(10 - far) * 21 + 10].people;
            }
        }
        assert!(along > 1.5 * across, "{along} along, {across} across");
    }

    #[test]
    fn different_rolls_spill_a_town_differently_and_without_chance_every_roll_spills_alike() {
        // In: one crowd spilt under two rolls, with chance playing its part and without.
        // Out: with chance the two towns share under nine tenths of their ground; with
        // chance taken away they are the same town.
        let unlike = alike(&spilt(1, 1., 6_000., 6), &spilt(2, 1., 6_000., 6));
        assert!(unlike < 0.9, "{unlike}");
        assert_eq!(
            alike(&spilt(1, 0., 6_000., 6), &spilt(2, 0., 6_000., 6)),
            1.
        );
    }

    #[test]
    fn roads_and_prominent_places_suit_settlers_and_reserved_ground_suits_no_one() {
        // In: ordinary ground, the same on a principal road, beside a prominent place, in
        // and out of favour, and reserved by the template.
        // Out: a road doubles how well it suits, a place adds six tenths, favour moves it
        // by half either way, and reserved ground suits no one whatever stands on it.
        assert_eq!(suit(1., 0., 0., 0.), 1.);
        assert_eq!(suit(1., 1., 0., 0.), 2.);
        assert!((suit(1., 0., 1., 0.) - 1.6).abs() < 1e-12);
        assert_eq!(suit(1., 0., 0., 1.), 1.5);
        assert_eq!(suit(1., 0., 0., -1.), 0.5);
        assert_eq!(suit(0., 1., 1., 1.), 0.);
    }

    #[test]
    fn a_transfer_names_the_share_of_the_people_then_standing() {
        // In: 300 people on a cell with room for 100 and open ground beside it.
        // Out: 150 people going would leave the two alike, so half of them set out: the
        // first transfer carries 75, a quarter of the people standing there.
        let mut cells = ground(2, 1);
        cells[0].people = 300.;
        let transfers = settle(&mut cells, rolls(9, 1.), 1);
        assert_eq!(transfers.len(), 1);
        assert_eq!(transfers[0].receivers, vec![(1, 1.)]);
        let (from, share) = transfers[0].sources[0];
        assert_eq!(from, 0);
        assert!((share - 0.25).abs() < 1e-9, "{share}");
    }
}
