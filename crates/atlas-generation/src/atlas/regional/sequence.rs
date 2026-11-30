//! The sequence of a refined map: carry the parent in, settle it round by round, publish.
//! Which steps sit in a stage, and in what order, is each step's own declaration; a
//! process group joins the rounds when it registers.
use crate::{
    atlas::{dispatch::Registry, features::Context, sequence::peopled},
    field::refinement::people::{city_turn, CITY_TURNS, DEVELOPMENT_EXPOSURE, PLACEMENT_PASSES},
    parameters::Values,
    processes::strategies::stage,
    recipe::Sequence,
};

/// What a refined map is, which decides the loops its rounds hold.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Region,
    City,
    /// A Street map takes the regional body without a settling of people: its town's own
    /// rounds follow.
    Street,
}

/// The creator's choices for a settlement, which the steps that found or order one read.
pub(crate) fn settlement_choices(context: &Context<'_>) -> Values {
    context
        .selection
        .get("built.layout")
        .and_then(|selected| selected.configuration.clone())
        .unwrap_or_default()
}

// Arconis: docs/architecture/subsystems.arconis#item=rg_publish — composes the regional sequence ending in an independent child map.
pub fn sequence(steps: &Registry, context: &Context<'_>) -> Sequence {
    rounds(steps, context, Kind::Region)
}
/// A City map settles in turns inside each round. The city's claims, walls and roads read
/// where the turn's households stand, and the next turn's households read theirs.
pub fn city(steps: &Registry, context: &Context<'_>) -> Sequence {
    rounds(steps, context, Kind::City)
}
// Arconis: docs/architecture/subsystems.arconis#item=rg_people — compose the present-ground society owners in each regional development round.
fn rounds(steps: &Registry, context: &Context<'_>, kind: Kind) -> Sequence {
    let none = Values::new();
    let city = kind == Kind::City;
    let society = peopled(context) && kind != Kind::Street;
    let mut body = steps.stage(stage::CHILD_OPEN, "", &none);
    if city {
        body.extend(steps.stage(
            stage::CITY_OPEN,
            "city-policy",
            &settlement_choices(context),
        ));
    }
    for round in 1..=DEVELOPMENT_EXPOSURE.len() {
        let occurrence = format!("round-{round}");
        body.extend(steps.stage(
            stage::ROUND_OPEN,
            &occurrence,
            &Values::from_iter([("round".into(), round.into())]),
        ));
        let turns = if city { CITY_TURNS } else { 1 };
        for turn in 1..=turns {
            settle(steps, city, society, &mut body, [round, turn]);
        }
    }
    if city {
        body.extend(steps.stage(stage::CITY_FINAL, "final", &none));
    }
    body.extend(steps.stage(stage::PUBLISH, "", &none));
    if peopled(context) {
        body.extend(steps.stage(stage::PEOPLE_PUBLISH, "", &none));
    }
    body.extend(steps.stage(stage::NAMES, "", &none));
    if city {
        body.extend(steps.stage(stage::CITY_PUBLISH, "final", &none));
    }
    body
}

/// What a settlement turn is called among the recipe's occurrences. A Region round
/// settles once, under the round's name; every turn of a City round is named alike.
fn turn_occurrence(city: bool, round: usize, turn: usize) -> String {
    if city {
        format!("round-{round}/turn-{turn}")
    } else {
        format!("round-{round}")
    }
}

/// One settlement turn of a round. The people's pass runs several times, each on what the
/// pass before left; on a City map the city's own steps then answer where the households
/// stand. A turn is the same steps run again on what the last turn left, and the map's
/// first turn also runs what a City does once.
fn settle(
    steps: &Registry,
    city: bool,
    society: bool,
    body: &mut Sequence,
    [round, turn]: [usize; 2],
) {
    let none = Values::new();
    let occurrence = turn_occurrence(city, round, turn);
    let counts = Values::from_iter([
        ("round".into(), round.into()),
        ("turn".into(), city_turn(round, turn).into()),
    ]);
    if city {
        body.extend(steps.stage(stage::TURN_OPEN, &occurrence, &counts));
    }
    if society {
        for pass in 1..=PLACEMENT_PASSES {
            body.extend(steps.stage(stage::SOCIETY, &format!("{occurrence}/pass-{pass}"), &none));
        }
    }
    if city {
        if city_turn(round, turn) == 1 {
            body.extend(steps.stage(stage::CITY_ONCE, &occurrence, &counts));
        }
        body.extend(steps.stage(stage::CITY_TURN, &occurrence, &none));
    }
}
/// A real-scale map (ADR 0016) takes the regional body, then its town's rounds, then the
/// routes that join what the town left.
pub fn real_scale(steps: &Registry, context: &Context<'_>, town: Sequence) -> Sequence {
    let mut body = rounds(steps, context, Kind::Street);
    body.extend(town);
    body.extend(steps.stage(stage::STREET_ROUTES, "", &Values::new()));
    body
}
