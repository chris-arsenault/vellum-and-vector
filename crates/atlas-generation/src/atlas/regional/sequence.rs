//! Regional policy supplies local exposure; feature owners supply each process occurrence.
use crate::{
    atlas::features::{invoke, work_span, Catalogue, Context, Policy},
    field::refinement::people::{city_turn, CITY_TURNS, DEVELOPMENT_EXPOSURE},
    parameters::Values,
    recipe::Sequence,
    sequence::SequenceNode,
};
use std::io;

// Arconis: docs/architecture/subsystems.arconis#item=rg_develop — lists the material development steps: erosion, ice, sediment, coast.
const DEVELOPMENT: &[&str] = &[
    "material.relaxation",
    "material.hillslopes",
    "material.margins",
    "ice.model",
    "epoch.sculpting",
    "ice.meltwater",
    "water.routing",
    "water.groundwater",
    "epoch.incision",
    "epoch.after-incision.hillslopes",
    "water.routing",
    "epoch.sediment",
    "epoch.coasts",
    "epoch.ice-load",
];
fn invocation(
    process: &str,
    occurrence: &str,
    parameters: Values,
) -> crate::sequence::SequenceNode<crate::recipe::Invocation, Values> {
    let mut node = invoke(process, parameters);
    if !occurrence.is_empty() {
        if let SequenceNode::Process { id, .. } = &mut node {
            *id = format!("{occurrence}/{id}");
        }
    }
    node
}
// Arconis: docs/architecture/subsystems.arconis#item=rg_refresh — refreshes climate, water and media reads for the child map.
fn refresh(catalogue: &Catalogue, context: &Context<'_>, occurrence: &str) -> io::Result<Sequence> {
    let mut body = Vec::new();
    for slot in ["climate.ocean", "climate.circulation"] {
        body.extend(catalogue.compose(slot, occurrence, context, &work_span(0.0))?);
    }
    body.push(invocation("refinement.media", occurrence, Values::new()));
    for slot in [
        "present.climate-forcing",
        "climate.atmosphere",
        "water.current",
    ] {
        body.extend(catalogue.compose(slot, occurrence, context, &work_span(0.0))?);
    }
    Ok(body)
}
// Arconis: docs/architecture/subsystems.arconis#item=rg_publish — composes the regional sequence ending in an independent child map.
pub fn sequence(catalogue: &Catalogue, context: &Context<'_>) -> io::Result<Sequence> {
    rounds(catalogue, context, false)
}
/// City guidance contributes to household placement during the society group. The
/// city's claims, walls and roads read its result in the same settlement turn, and the
/// next turn's households read theirs.
pub fn city(catalogue: &Catalogue, context: &Context<'_>) -> io::Result<Sequence> {
    rounds(catalogue, context, true)
}
// Arconis: docs/architecture/subsystems.arconis#item=rg_people — compose the present-ground society owners in each regional development round.
fn rounds(catalogue: &Catalogue, context: &Context<'_>, city: bool) -> io::Result<Sequence> {
    let context = Context {
        policy: Policy::Regional,
        ..context.clone()
    };
    let society = ["built.layout", "human.cultures", "human.politics"]
        .iter()
        .any(|id| context.enabled(id));
    let group = |slot, occurrence: &str, span| {
        catalogue.compose(slot, occurrence, &context, &work_span(span))
    };
    let span = 1.0 / DEVELOPMENT_EXPOSURE.len() as f64;
    let mut body = [
        "atlas.initialize",
        "refinement.begin",
        "refinement.clear-products",
        "refinement.context",
        "refinement.relief",
    ]
    .iter()
    .map(|id| invoke(id, Values::new()))
    .collect::<Sequence>();
    body.extend(group("terrain.refinement", "detail", span)?);
    body.extend(group("initialize.ecology", "detail", span)?);
    if city {
        body.extend(group("town.initialize", "city-policy", 0.)?);
    }
    for round in 1..=DEVELOPMENT_EXPOSURE.len() {
        let occurrence = format!("round-{round}");
        body.push(invocation(
            "refinement.round",
            &occurrence,
            Values::from_iter([("round".into(), round.into())]),
        ));
        body.extend(refresh(
            catalogue,
            &context,
            &format!("{occurrence}/before"),
        )?);
        water_round(&mut body, group, &occurrence, span, round)?;
        for (position, slot) in DEVELOPMENT.iter().enumerate() {
            body.extend(group(slot, &format!("{occurrence}/{position}"), span)?);
        }
        body.extend(refresh(
            catalogue,
            &context,
            &format!("{occurrence}/after"),
        )?);
        if round == 1 {
            body.extend(group("ice.flow", &format!("{occurrence}/carriers"), 0.0)?);
            body.extend(group("epoch.post-glacial-forcing", &occurrence, span)?);
        }
        body.extend(group("epoch.ecology-evolve", &occurrence, span)?);
        body.extend(group("epoch.ecology-burial", &occurrence, span)?);
        develop_settlement(city, society, group, span, &mut body, round)?;
    }
    if city {
        // owner-direction(2026-11-24): City districts partition the developed main settlement after competing processes; ordinary streets and blocks belong to district maps
        body.extend(group("city.partition", "final", 0.)?);
    }
    body.extend(refresh(catalogue, &context, "final")?);
    for slot in [
        "ice.flow",
        "present.glacial-landforms",
        "present.river-geometry",
        "present.floodplains",
        "present.deltas",
        "present.landforms",
        "present.ecology",
    ] {
        body.extend(group(slot, "final", 0.0)?);
    }
    body.push(invoke("refinement.refresh", Values::new()));
    body.extend(group("present.classify", "final", span)?);
    body.extend(
        [
            "atlas.project",
            "atlas.features",
            "atlas.magic-places",
            "refinement.identity",
        ]
        .iter()
        .map(|id| invoke(id, Values::new())),
    );
    if society {
        body.push(invoke("refinement.places", Values::new()));
        body.push(invoke("human.population-present", Values::new()));
    }
    body.push(invoke("atlas.names", Values::new()));
    if city {
        body.extend(group("city.publish", "final", 0.)?);
    }
    Ok(body)
}

fn water_round(
    body: &mut Sequence,
    group: impl Fn(&'static str, &str, f64) -> io::Result<Sequence>,
    occurrence: &str,
    span: f64,
    round: usize,
) -> io::Result<()> {
    body.extend(group(
        "water.runoff",
        &format!("{occurrence}/supply"),
        span,
    )?);
    body.extend(group(
        if round == 1 {
            "water.initialize"
        } else {
            "water.routing"
        },
        &format!("{occurrence}/courses"),
        span,
    )?);
    if round == 1 {
        body.extend(group("epoch.material-forcing", occurrence, span)?);
    }
    Ok(())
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

/// The settlement of one round, on the land the round has just developed. A City map
/// settles in turns, and a turn is the same steps run again on what the last turn left:
/// the people settle, and the city's claims, walls, roads and built ground answer where
/// the people now stand. What cannot be done twice is done once, in the map's first turn.
fn develop_settlement(
    city: bool,
    society: bool,
    group: impl Fn(&'static str, &str, f64) -> io::Result<Sequence>,
    span: f64,
    body: &mut Sequence,
    round: usize,
) -> io::Result<()> {
    let occurrence = format!("round-{round}");
    body.push(invocation(
        "refinement.place-effects",
        &occurrence,
        Values::from_iter([("people".into(), society.into())]),
    ));
    // owner-direction(2026-11-28): city development repeats as turns inside each City refinement round; two turns per round is a starting value to judge by its results
    // owner-direction(2026-11-28): extra turns follow the same methodology as all other interactions, where mostly the same processes are run and feed forward and back, with a one-time initialization for processes that cannot repeat; nothing is custom for turns
    let turns = if city { CITY_TURNS } else { 1 };
    for turn in 1..=turns {
        settle(city, society, &group, body, [round, turn])?;
    }
    body.extend(group(
        "water.routing",
        &format!("{occurrence}/final-courses"),
        span,
    )?);
    Ok(())
}

/// One settlement turn of a round: the people's steps, then on a City map the city's.
/// The map's first turn also sites the city's major works, which are sited once.
fn settle(
    city: bool,
    society: bool,
    group: &impl Fn(&'static str, &str, f64) -> io::Result<Sequence>,
    body: &mut Sequence,
    [round, turn]: [usize; 2],
) -> io::Result<()> {
    let occurrence = turn_occurrence(city, round, turn);
    if city {
        body.push(invocation(
            "refinement.turn",
            &occurrence,
            Values::from_iter([("turn".into(), city_turn(round, turn).into())]),
        ));
    }
    if society {
        settle_people(body, &occurrence);
    }
    if city {
        if city_turn(round, turn) == 1 {
            body.push(invocation(
                "refinement.city-works",
                &occurrence,
                Values::new(),
            ));
        }
        settle_city(group, body, &occurrence)?;
    }
    Ok(())
}

/// The people's part of a settlement turn.
fn settle_people(body: &mut Sequence, occurrence: &str) {
    for id in [
        "human.land.trade",
        "human.land.feed",
        "human.land.gather",
        "human.land.harden",
        "settlement.built-maintenance",
    ] {
        body.push(invocation(id, occurrence, Values::new()));
    }
}

/// The city's part of a settlement turn: the same steps in every turn.
fn settle_city(
    group: &impl Fn(&'static str, &str, f64) -> io::Result<Sequence>,
    body: &mut Sequence,
    occurrence: &str,
) -> io::Result<()> {
    // owner-direction(2026-11-24): district programs shape City geography before permanent district boundaries are drawn
    for slot in [
        "city.programs",
        "city.claims",
        "city.invest",
        "city.routes",
        "city.landscape",
    ] {
        body.extend(group(slot, occurrence, 0.)?);
    }
    body.extend(group(
        "city.routes",
        &format!("{occurrence}/crossings"),
        0.,
    )?);
    Ok(())
}
/// A real-scale map (ADR 0016) develops its land with the same processes as a region: the
/// development rounds cut its valleys and streams at the fine span from the captured
/// surface. Real-scale steps (settlement layout and the like) follow the regional body.
pub fn real_scale(
    catalogue: &Catalogue,
    context: &Context<'_>,
    town: Sequence,
) -> io::Result<Sequence> {
    let mut body = sequence(catalogue, context)?;
    // Once the map's rivers are drawn at their real width, pools form on them and bare rock
    // shows.
    let drawn = body
        .iter()
        .position(|node| matches!(node, SequenceNode::Process { id, .. } if id == "atlas.features"))
        .ok_or_else(|| io::Error::other("The regional sequence draws the map's features"))?;
    for (at, id) in ["real-scale.pools", "real-scale.rock"].iter().enumerate() {
        body.insert(drawn + 1 + at, invoke(id, Values::new()));
    }
    // Caves open in the map's own rock before the closing names step, so they are named.
    let names = body.len() - 1;
    body.insert(names, invoke("refinement.caves", Values::new()));
    body.extend(town);
    // Trails join the places no way reaches to the ways, streets included; every way then
    // crosses water at a ford or bridge; plants and stones stand clear of all of it.
    for id in [
        "real-scale.trails",
        "real-scale.crossings",
        "real-scale.cover",
    ] {
        body.push(invoke(id, Values::new()));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::features::{Selected, Selection};

    /// Every step of a City map's recipe, or a Region map's, with settlement on: its
    /// name among the recipe's occurrences and the turn number it carries, if any.
    fn steps(of_city: bool) -> Vec<(String, Option<u64>)> {
        let catalogue = Catalogue::default();
        let selection: Selection = catalogue
            .features
            .iter()
            .map(|feature| {
                (
                    feature.id.into(),
                    Selected {
                        enabled: true,
                        ..Default::default()
                    },
                )
            })
            .collect();
        let context = Context {
            selection: &selection,
            policy: Policy::Regional,
            refinement: true,
            landmarks_apply: false,
            standalone_magic: false,
            initial: false,
            material: false,
            process: None,
        };
        let recipe = if of_city {
            city(&catalogue, &context)
        } else {
            sequence(&catalogue, &context)
        };
        recipe
            .unwrap()
            .iter()
            .filter_map(|node| match node {
                SequenceNode::Process { id, operation } => Some((
                    id.clone(),
                    operation.parameters.get("turn").and_then(|v| v.as_u64()),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_city_round_settles_in_turns_each_answering_the_last() {
        // In: the recipe of a City map.
        // Out: every round holds CITY_TURNS turns. Each opens by telling the steps which
        // turn of the whole map it is, then the people gather, then the city's claims,
        // walls, roads and built ground answer; the next turn's people gather on that
        // answer; and the round's water is routed once, after its last turn.
        let steps = steps(true);
        let at = |id: String| {
            steps
                .iter()
                .position(|(step, _)| *step == id)
                .unwrap_or_else(|| panic!("the City recipe has no step {id}"))
        };
        let mut opened = Vec::new();
        let mut last = 0;
        for round in 1..=DEVELOPMENT_EXPOSURE.len() {
            for turn in 1..=CITY_TURNS {
                let name = turn_occurrence(true, round, turn);
                let opens = at(format!("{name}/refinement.turn"));
                let gathers = at(format!("{name}/human.land.gather"));
                let walls = at(format!(
                    "{name}/built.layout/city.invest/town.collective-investment"
                ));
                let built = at(format!(
                    "{name}/built.layout/city.landscape/town.construction"
                ));
                assert!(last < opens && opens < gathers && gathers < walls && walls < built);
                opened.push(steps[opens].1);
                last = built;
            }
            let routed = steps
                .iter()
                .position(|(step, _)| step.starts_with(&format!("round-{round}/final-courses/")))
                .unwrap();
            assert!(last < routed);
            last = routed;
        }
        let numbered: Vec<_> = (1..=(DEVELOPMENT_EXPOSURE.len() * CITY_TURNS) as u64)
            .map(Some)
            .collect();
        assert_eq!(opened, numbered);
    }

    #[test]
    fn every_city_turn_runs_the_same_steps_after_one_initialization() {
        // In: the recipe of a City map.
        // Out: every turn of every round runs the same steps in the same order. The one
        // exception is what cannot be done twice: the city's major works are sited once,
        // in the map's first turn. A turn is not a special kind of step.
        let steps = steps(true);
        let turn = |round: usize, turn: usize| -> Vec<String> {
            let name = format!("{}/", turn_occurrence(true, round, turn));
            steps
                .iter()
                .filter_map(|(step, _)| step.strip_prefix(&name))
                .filter(|step| *step != "refinement.city-works")
                .map(str::to_owned)
                .collect()
        };
        let first = turn(1, 1);
        assert!(first.len() > 10, "{first:?}");
        for round in 1..=DEVELOPMENT_EXPOSURE.len() {
            for at in 1..=CITY_TURNS {
                assert_eq!(turn(round, at), first, "round {round}, turn {at}");
            }
        }
        let sited: Vec<_> = steps
            .iter()
            .filter(|(step, _)| step.ends_with("/refinement.city-works"))
            .collect();
        assert_eq!(sited.len(), 1);
        assert!(sited[0].0.starts_with(&turn_occurrence(true, 1, 1)));
    }

    #[test]
    fn a_region_round_settles_once_under_its_own_name() {
        // In: the recipe of a Region map with settlement on.
        // Out: no turns: the people gather once a round, under the round's name.
        let steps = steps(false);
        assert!(steps.iter().all(|(step, _)| !step.contains("turn")));
        for round in 1..=DEVELOPMENT_EXPOSURE.len() {
            let gathers = steps
                .iter()
                .filter(|(step, _)| step.ends_with("/human.land.gather"))
                .filter(|(step, _)| step.starts_with(&format!("round-{round}/")))
                .count();
            assert_eq!(gathers, 1);
        }
    }

    #[test]
    fn city_resolves_ground_and_crossings_each_round_before_the_final_partition() {
        let ids: Vec<String> = steps(true).into_iter().map(|(id, _)| id).collect();
        let at = |id: &str| ids.iter().position(|i| i == id).unwrap();
        for round in 1..=DEVELOPMENT_EXPOSURE.len() {
            for turn in 1..=CITY_TURNS {
                let r = turn_occurrence(true, round, turn);
                let growth = at(&format!("{r}/human.land.gather"));
                // The city's works are sited once, after the first turn's people settle.
                let works = if city_turn(round, turn) == 1 {
                    at(&format!("{r}/refinement.city-works"))
                } else {
                    growth
                };
                assert!(growth <= works);
                let order = [
                    "city.programs/town.districts",
                    "city.claims/town.land-competition",
                    "city.invest/town.collective-investment",
                    "city.routes/town.movement",
                    "city.landscape/town.construction",
                ]
                .map(|operation| at(&format!("{r}/built.layout/{operation}")));
                assert!(works < order[0] && order.windows(2).all(|p| p[0] < p[1]));
                assert!(
                    order[3]
                        < at(&format!(
                            "{r}/crossings/built.layout/city.routes/town.movement"
                        ))
                );
            }
        }
        let order = [
            format!(
                "{}/built.layout/city.landscape/town.construction",
                turn_occurrence(true, DEVELOPMENT_EXPOSURE.len(), CITY_TURNS)
            ),
            "final/built.layout/city.partition/town.districts".into(),
            "final/built.layout/city.publish/town.urban-geography".into(),
        ];
        assert!(order.windows(2).all(|pair| at(&pair[0]) < at(&pair[1])));
        assert_eq!(
            ids.iter()
                .filter(|id| id.ends_with("city.partition/town.districts"))
                .count(),
            1
        );
        assert!(ids.iter().all(|id| !id.contains("hot-spot-town")));
    }
}
