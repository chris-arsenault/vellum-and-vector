//! A City map's households move from where they stand.
//!
//! The parent map hands a City its people spread evenly over each coarse cell. In a pass
//! they move one step at a time, a crowd from each cell together, on one of two errands.
//!
//! - **Spilling.** The people a cell cannot hold even fully built step to a less crowded
//!   neighbouring cell. People only ever spill from more crowded ground to less, so a
//!   crowded quarter presses outward along its ways and nothing piles up.
//! - **Gathering.** Townspeople on thin ground step toward the town: to a neighbouring
//!   cell with more of the map's people within reach and room to take them. They stop
//!   where they touch ground that is already full, and a cell takes arrivals only up to
//!   its room, so the town grows at its edge where its people arrive and the thin
//!   settlement round it drains into it. The households a cell's own land feeds stay
//!   on it.
//!
//! Which neighbour a crowd steps to is drawn by ticket, weighted by what the ground there
//! would take, how well it suits a city this turn and how easily the way is passed.
//! Builders build where the people now stand (`building`).
//!
//! Gathering is the loop that amplifies: people make a place pull, and its pull brings
//! people. Chance enters twice. The ticket sends a whole crowd one way, so a town spills
//! and gathers in tongues, and the tongue that reaches good ground first is followed. The
//! ground's favour swells and falls from place to place and drifts from turn to turn, so
//! one side of a city fills before another.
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
/// The share of a cell's townspeople who step toward the town at each step.
const GATHERING: f64 = 0.5;
/// The share of its room a cell holds when it counts as town.
const FULL: f64 = 0.95;
/// How many cells that take no settlers a crowd crosses in one step.
const CROSSING: usize = 3;
/// How far the ground's favour rises above and falls below ordinary ground.
const FAVOUR: f64 = 0.5;
/// The breadth of a swell of favour, in metres.
const FAVOUR_SWELL: f64 = 1_500.;
/// How much a prominent place or major work adds to how well its ground suits settlers.
const PLACE: f64 = 0.6;
/// How much standing on a principal road adds to how well ground suits settlers.
const ROAD: f64 = 1.;
/// The distance at which a quarter's people pull half as hard as at its door, in metres.
const PULL_REACH: f64 = 2_000.;
/// The breadth of the quarters whose people are counted together for the town's pull.
const QUARTER: f64 = 500.;
/// The fewest people worth a step.
const FEW: f64 = 1e-6;

/// One cell as a crowd finds it.
pub(super) struct Cell {
    /// The people living on the cell.
    pub people: f64,
    /// Of those, the households its own land feeds, who stay on it.
    pub farm: f64,
    /// The people its ground holds once built on, with the households its fields feed.
    pub room: f64,
    /// How well the ground suits settlers this turn; nought turns them away.
    pub suits: f64,
    /// The pull of the town here: the map's people, counted less the farther off they
    /// stand.
    pub pull: f64,
    /// Each neighbouring cell and the share of a journey the step to it passes on.
    pub ways: SmallVec<[(usize, f64); 4]>,
}

/// The draws of one step. `wildness` scales chance's part: at nought every crowd takes the
/// way that weighs most.
#[derive(Clone, Copy)]
pub(super) struct Rolls {
    pub chance: Chance,
    pub wildness: f64,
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

/// The people a cell could still take.
fn spare(cell: &Cell) -> f64 {
    (cell.room - cell.people).max(0.)
}

/// Whether a cell is town: it holds nearly all the people it has room for.
fn full(cell: &Cell) -> bool {
    cell.room > 0. && cell.people >= FULL * cell.room
}

/// Whether a cell's people have joined the town: the cell is town, or touches ground
/// that is. They go no further, so the town grows where its people arrive.
fn joined(cells: &[Cell], at: usize) -> bool {
    full(&cells[at]) || cells[at].ways.iter().any(|&(to, _)| full(&cells[to]))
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

/// What a step weighs for a crowd spilling from `from`: the people the ground at its end
/// would take, how well that ground suits, and how easily the way is passed.
fn spills(cells: &[Cell], from: usize, (to, passed): (usize, f64)) -> f64 {
    passed.max(0.) * cells[to].suits.max(0.) * levelling(&cells[from], &cells[to])
}

/// What a step weighs for townspeople gathering from `from`: how much more of the town
/// stands within reach at its end, the room there, how well that ground suits, and how
/// easily the way is passed. A step away from the town weighs nothing.
fn gathers(cells: &[Cell], from: usize, (to, passed): (usize, f64)) -> f64 {
    let nearer = (cells[to].pull - cells[from].pull).max(0.);
    passed.max(0.) * cells[to].suits.max(0.) * spare(&cells[to]) * nearer
}

/// What a step from a cell along one of its ways weighs for a crowd on an errand.
type Weighs = fn(&[Cell], usize, (usize, f64)) -> f64;

/// The neighbour a crowd leaving `from` steps to, if any way weighs anything for it.
fn heading(cells: &[Cell], from: usize, rolls: &Rolls, weighs: Weighs) -> Option<usize> {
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

/// The people stepping from one cell to another at a step.
struct Crowd {
    from: usize,
    to: usize,
    people: f64,
    gathering: bool,
}

/// The crowd that sets out from a cell at a step, if any: the share setting out of the
/// people it cannot hold, and no more than would leave it as crowded as the ground it
/// steps onto; or, where it holds its people, the share gathering of its townspeople.
fn crowd(cells: &[Cell], from: usize, rolls: &Rolls) -> Option<Crowd> {
    let cell = &cells[from];
    let beyond = cell.people - cell.room;
    if beyond > FEW {
        let to = heading(cells, from, rolls, spills)?;
        let people = SETTING_OUT * beyond.min(levelling(cell, &cells[to]));
        return Some(Crowd {
            from,
            to,
            people,
            gathering: false,
        });
    }
    let townspeople = cell.people - cell.farm;
    if townspeople <= FEW || joined(cells, from) {
        return None;
    }
    let to = heading(cells, from, rolls, gathers)?;
    Some(Crowd {
        from,
        to,
        people: GATHERING * townspeople,
        gathering: true,
    })
}

/// The share of the townspeople gathering onto each cell that it takes: all of them where
/// it has the room, and its spare room shared among them where it has not.
fn admitted(cells: &[Cell], crowds: &[Crowd]) -> Vec<f64> {
    let mut arriving = vec![0.; cells.len()];
    for crowd in crowds.iter().filter(|crowd| crowd.gathering) {
        arriving[crowd.to] += crowd.people;
    }
    arriving
        .iter()
        .zip(cells)
        .map(|(&arriving, cell)| (spare(cell) / arriving.max(FEW)).min(1.))
        .collect()
}

/// One step of every crowd, as the moves made: from, to and the people who went. Every
/// crowd steps from where things stood when the step began.
pub(super) fn step(cells: &mut [Cell], rolls: &Rolls) -> Vec<(usize, usize, f64)> {
    let mut crowds: Vec<Crowd> = (0..cells.len())
        .filter_map(|from| crowd(cells, from, rolls))
        .collect();
    let admitted = admitted(cells, &crowds);
    for crowd in crowds.iter_mut().filter(|crowd| crowd.gathering) {
        crowd.people *= admitted[crowd.to];
    }
    crowds.retain(|crowd| crowd.people > FEW);
    for crowd in &crowds {
        cells[crowd.from].people -= crowd.people;
        cells[crowd.to].people += crowd.people;
    }
    crowds
        .iter()
        .map(|crowd| (crowd.from, crowd.to, crowd.people))
        .collect()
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

/// The cells beside a cell and the share of a journey the step to each passes on.
fn beside(field: &Field, work: &Work, cell: usize) -> io::Result<SmallVec<[(usize, f64); 3]>> {
    let mut beside = SmallVec::new();
    for edge in 0..3 {
        if let Some(next) = field.mesh().neighbor(cell, edge) {
            beside.push((next, super::step_passed(work, cell, edge)?));
        }
    }
    Ok(beside)
}

/// The steps out of a cell: to each cell beside it that takes settlers, and across cells
/// that take none to the cells beyond them that do, each with the share of a journey it
/// passes on. A lane the template reserves, a scarp or a stream a few cells wide is
/// crossed in a step where the going passes it; anything wider is not.
fn ways(
    beside: impl Fn(usize) -> io::Result<SmallVec<[(usize, f64); 3]>>,
    roomy: &[bool],
    from: usize,
) -> io::Result<SmallVec<[(usize, f64); 4]>> {
    let mut ways = SmallVec::new();
    let mut crossing: SmallVec<[(usize, f64, usize); 8]> = SmallVec::new();
    crossing.push((from, 1., 0));
    while let Some((at, passed, crossed)) = crossing.pop() {
        let onward = beside(at)?
            .into_iter()
            .map(|(next, step)| (next, passed * step))
            .filter(|&(next, through)| next != from && through > 0.);
        for (next, through) in onward {
            if roomy[next] {
                ways.push((next, through));
            } else if crossed < CROSSING {
                crossing.push((next, through, crossed + 1));
            }
        }
    }
    Ok(ways)
}

/// The people of the map gathered by quarter: each quarter's people and where, on
/// average, they stand.
pub(super) fn quarters(at: &[[f64; 2]], people: &[f64]) -> Vec<([f64; 2], f64)> {
    let low = |axis: usize| at.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
    let (west, south) = (low(0), low(1));
    let across = |p: &[f64; 2]| ((p[0] - west) / QUARTER) as usize;
    let down = |p: &[f64; 2]| ((p[1] - south) / QUARTER) as usize;
    let wide = at.iter().map(across).max().map_or(0, |most| most + 1);
    let deep = at.iter().map(down).max().map_or(0, |most| most + 1);
    let mut gathered = vec![([0.; 2], 0.); wide * deep];
    for (p, &living) in at.iter().zip(people) {
        let (sum, mass) = &mut gathered[down(p) * wide + across(p)];
        sum[0] += living * p[0];
        sum[1] += living * p[1];
        *mass += living;
    }
    gathered
        .into_iter()
        .filter(|(_, mass)| *mass > 0.)
        .map(|(sum, mass)| ([sum[0] / mass, sum[1] / mass], mass))
        .collect()
}

/// The pull of the town at a point: every quarter's people, counted less the farther
/// off they stand.
pub(super) fn pull(point: [f64; 2], quarters: &[([f64; 2], f64)]) -> f64 {
    quarters
        .iter()
        .map(|&([x, y], people)| {
            let away = (x - point[0]).hypot(y - point[1]) / PULL_REACH;
            people / (1. + away * away)
        })
        .sum()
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
    let mesh = field.mesh();
    let slope = field.shared().scalar(Scalar::Slope);
    let favour = Chance::named(city.seed, "city.households.favour").noise(FAVOUR_SWELL, 3);
    let at: Vec<_> = (0..mesh.len()).map(|cell| mesh.position(cell)).collect();
    let mut cells = Vec::with_capacity(mesh.len());
    for cell in 0..mesh.len() {
        let dry = f64::from(u8::from(habitable(field, cell)?));
        let area = km2(field, cell);
        let people = residents.get(cell)?.max(0.) * area;
        let farm = fed.get(cell)?.max(0.) * area;
        cells.push(Cell {
            people,
            farm: farm.min(people),
            room: dry * (held.get(cell)? * buildable(slope.get(cell)?) * area + farm),
            suits: dry * suits(field, city, &favour, cell),
            pull: 0.,
            ways: SmallVec::new(),
        });
    }
    // Ground with no room, and ground the template reserves, takes no settlers.
    let roomy: Vec<_> = cells
        .iter()
        .map(|cell| cell.room > 0. && cell.suits > 0.)
        .collect();
    for (at, cell) in cells.iter_mut().enumerate() {
        cell.ways = ways(|at| beside(field, work, at), &roomy, at)?;
    }
    let living: Vec<_> = cells.iter().map(|cell| cell.people).collect();
    let quarters = quarters(&at, &living);
    for (cell, point) in cells.iter_mut().zip(&at) {
        cell.pull = pull(*point, &quarters);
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
    };
    Ok(settle(&mut cells, rolls, steps))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: f64 = 100.;

    /// Level open ground `wide` cells across and `deep` down, each cell joined to the four
    /// beside it, with room for a hundred people and no pull anywhere.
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
                    farm: 0.,
                    room: ROOM,
                    suits: 1.,
                    pull: 0.,
                    ways,
                }
            })
            .collect()
    }

    fn rolls(seed: i32, wildness: f64) -> Rolls {
        Rolls {
            chance: Chance::named(seed, "test.households"),
            wildness,
        }
    }

    /// `passes` passes of twelve steps under one roll.
    fn passed(mut cells: Vec<Cell>, (seed, wildness): (i32, f64), passes: usize) -> Vec<Cell> {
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

    /// A town of `people` crowded onto the middle cell of ground 21 by 21, after `passes`
    /// passes under one roll.
    fn spilt(seed: i32, wildness: f64, people: f64, passes: usize) -> Vec<Cell> {
        let mut cells = ground(21, 21);
        cells[10 * 21 + 10].people = people;
        passed(cells, (seed, wildness), passes)
    }

    /// Thirty townspeople on every cell of ground 21 by 21, each cell pulled toward the
    /// middle, after `passes` passes under one roll.
    fn gathered(seed: i32, wildness: f64, passes: usize) -> Vec<Cell> {
        let mut cells = ground(21, 21);
        for (at, cell) in cells.iter_mut().enumerate() {
            let (x, y) = ((at % 21) as f64 - 10., (at / 21) as f64 - 10.);
            cell.people = 30.;
            cell.pull = 100. - x.hypot(y);
        }
        passed(cells, (seed, wildness), passes)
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
    fn people_with_room_and_no_town_to_go_to_stay_where_they_are() {
        // In: eighty people, well within their room, beside empty ground, and no pull.
        // Out: no one goes, however many steps are offered.
        let mut cells = ground(2, 1);
        cells[0].people = 80.;
        assert!(settle(&mut cells, rolls(3, 1.), 50).is_empty());
    }

    #[test]
    fn thin_settlement_gathers_into_one_full_town_and_farm_households_stay() {
        // In: thirty people on every cell of ground 21 by 21, five of them fed by the
        // cell's own land, every cell pulled toward the middle.
        // Out: nobody is lost; no cell holds more than its room; the middle is full; the
        // far corners keep only their farm households; and every townsman left stands
        // in or beside full ground.
        let mut cells = ground(21, 21);
        for (at, cell) in cells.iter_mut().enumerate() {
            let (x, y) = ((at % 21) as f64 - 10., (at / 21) as f64 - 10.);
            (cell.people, cell.farm) = (30., 5.);
            cell.pull = 100. - x.hypot(y);
        }
        let cells = passed(cells, (11, 1.), 40);
        assert!((living(&cells) - 441. * 30.).abs() < 1e-6);
        assert!(cells.iter().all(|cell| cell.people <= ROOM + 1e-6));
        assert!(full(&cells[10 * 21 + 10]));
        for corner in [0, 20, 420, 440] {
            assert!((cells[corner].people - 5.).abs() < 1e-3);
        }
        let astray = (0..cells.len())
            .filter(|&at| cells[at].people - cells[at].farm > 1. && !joined(&cells, at))
            .count();
        assert_eq!(astray, 0);
        // 11,025 townspeople would fill 116 cells beside the five each keeps; the last to
        // arrive stand on part-filled ground at the town's edge.
        let town = cells.iter().filter(|cell| full(cell)).count();
        assert!((75..=116).contains(&town), "{town}");
    }

    #[test]
    fn townspeople_step_toward_the_town_and_stop_where_they_touch_it() {
        // In: a row whose pull falls from left to right; its first two cells are full.
        // Out: the third cell's townspeople touch the town and stay; the fourth's step
        // toward it, half of them at a step, and never away.
        let mut cells = ground(4, 1);
        for (at, cell) in cells.iter_mut().enumerate() {
            cell.pull = 10. - at as f64;
        }
        cells[0].people = ROOM;
        cells[1].people = ROOM;
        cells[2].people = 40.;
        assert!(step(&mut cells, &rolls(2, 1.)).is_empty());
        cells[2].people = 0.;
        cells[3].people = 40.;
        let moves = step(&mut cells, &rolls(2, 1.));
        assert_eq!(moves.len(), 1);
        assert_eq!((moves[0].0, moves[0].1), (3, 2));
        assert!((moves[0].2 - 20.).abs() < 1e-9);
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
    fn different_rolls_make_different_towns_and_without_chance_every_roll_makes_the_same() {
        // In: one crowd spilt, and one thin settlement gathered, each under two rolls,
        // with chance playing its part and without.
        // Out: with chance the two spilt towns share under nine tenths of their ground,
        // and the two gathered on level ground with an even pull differ along their
        // edges; with chance taken away each pair is the same town.
        let unlike = alike(&spilt(1, 1., 6_000., 6), &spilt(2, 1., 6_000., 6));
        assert!(unlike < 0.9, "{unlike}");
        assert_eq!(
            alike(&spilt(1, 0., 6_000., 6), &spilt(2, 0., 6_000., 6)),
            1.
        );
        let unlike = alike(&gathered(1, 1., 40), &gathered(2, 1., 40));
        assert!(unlike < 0.98, "{unlike}");
        assert_eq!(alike(&gathered(1, 0., 40), &gathered(2, 0., 40)), 1.);
    }

    #[test]
    fn the_town_pulls_hardest_where_most_of_its_people_stand_near() {
        // In: 9,000 people in one quarter and 1,000 in another four kilometres east.
        // Out: the pull is strongest at the large quarter, counts its people at half two
        // kilometres off, and is weaker still at the small quarter, whose own people add
        // little.
        let at = [[0., 0.], [100., 0.], [4_000., 0.]];
        let quarters = quarters(&at, &[4_000., 5_000., 1_000.]);
        assert_eq!(quarters.len(), 2);
        let near = pull([50., 0.], &quarters);
        let between = pull([2_050., 0.], &quarters);
        let far = pull([4_000., 0.], &quarters);
        assert!(near > between && near > far, "{near} {between} {far}");
        assert!((between - (4_500. + 1_000. / (1. + 0.975_f64.powi(2)))).abs() < 30.);
    }

    #[test]
    fn a_step_crosses_a_few_cells_without_room_and_no_more() {
        // In: a row of cells, each step passing half a journey; two cells without room
        // lie after the first cell, and five after the fourth.
        // Out: the first cell steps across the two to the fourth, passing an eighth of a
        // journey; the fourth steps back the same way and not across the five.
        let mut roomy = vec![true; 10];
        for at in [1, 2, 4, 5, 6, 7, 8] {
            roomy[at] = false;
        }
        let row = |passes: f64| {
            move |at: usize| {
                let mut beside = SmallVec::new();
                if at > 0 {
                    beside.push((at - 1, passes));
                }
                if at + 1 < 10 {
                    beside.push((at + 1, passes));
                }
                Ok(beside)
            }
        };
        let from_first = ways(row(0.5), &roomy, 0).unwrap();
        assert_eq!(from_first.as_slice(), [(3, 0.125)]);
        let from_fourth = ways(row(0.5), &roomy, 3).unwrap();
        assert_eq!(from_fourth.as_slice(), [(0, 0.125)]);
        // Where the going passes nothing, nothing is crossed.
        assert!(ways(row(0.), &roomy, 0).unwrap().is_empty());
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
