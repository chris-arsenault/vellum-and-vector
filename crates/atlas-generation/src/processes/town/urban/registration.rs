//! The town's processes: what each does on a City map and on a Street map, and where each
//! sits in a City's settlement turn and a Street's development round.
use super::{circulation, city, claims, defenses, landscape, places, programs, values};
use crate::town::{ground::Ground, influence::SiteConditions};
use crate::{
    atlas::{
        dispatch::{registration::Owners, Entry, Executable, Input, Specification},
        state::State,
    },
    execution::{Command, CommandKind},
    features::Feature,
    processes::{
        strategies::{
            stage, Absent, Condition, Contract, EffectTime, Place, Scope, Source, Strategy,
        },
        town::{competition, construction, economy, investment, movement, Mechanism},
    },
};
use atlas_map::Geometry;
use std::io;
use std::rc::Rc;

/// The feature whose settings a map may set for the town's steps.
pub(crate) const FEATURE: &str = "built.layout";
/// The ledger key of a settlement's order, which `town.initialize` gives it.
pub(crate) const ORDER: &str = "town:order";
/// What a step that develops an ordered settlement requires.
pub(crate) const ORDERED: &str = "atlas:workspace town:order";

#[derive(Clone, Copy)]
enum Task {
    Primary,
    Gates,
    Claims,
    Sponsors,
    Defense(f64),
    Programs(super::character::Settings),
    Districts(f64),
    Landscape,
    /// A Street map's algorithm: one mechanism of the town's development round.
    Street(Mechanism),
}
#[derive(Clone, Copy)]
enum Origin {
    Partition,
    Frame,
    OccupiedGround,
}
impl Source for Origin {
    type Value = Evidence<Geometry, Rc<Ground>>;
}
#[derive(Clone, Copy)]
enum Boundary {
    Sponsors,
    Defenses,
    Approaches,
    Districts,
    Land,
    LocalConditions,
}
impl Source for Boundary {
    type Value = Evidence<Vec<Feature>, Rc<SiteConditions>>;
}
enum Evidence<C, S> {
    City(C),
    Street(S),
}
/// The town operations use their cached walking ground and the sampled conditions at
/// each holding and proposed frontage. City operations request their own GIS inputs.
#[derive(Clone, Copy)]
pub(crate) struct LocalInputs {
    initial: Condition<Origin>,
    boundary: Condition<Boundary>,
}
impl LocalInputs {
    pub(crate) const TOWN: Self = Self {
        initial: Condition::From {
            source: Origin::OccupiedGround,
            absent: Absent::Error("Town development needs walking ground"),
        },
        boundary: Condition::From {
            source: Boundary::LocalConditions,
            absent: Absent::Error("Town development needs site conditions"),
        },
    };
    pub(crate) fn ground(
        self,
        read: impl FnOnce() -> io::Result<Rc<Ground>>,
    ) -> io::Result<Rc<Ground>> {
        match self.initial.bind(|source| match source {
            Origin::OccupiedGround => Ok(Some(Evidence::Street(read()?))),
            _ => Err(io::Error::other(
                "City geometry supplied to Street development",
            )),
        })? {
            Some(Evidence::Street(ground)) => Ok(ground),
            _ => Err(io::Error::other("Missing town ground")),
        }
    }
    pub(crate) fn conditions(
        self,
        read: impl FnOnce() -> crate::execution::ExecutionResult<Rc<SiteConditions>>,
    ) -> io::Result<Rc<SiteConditions>> {
        match self.boundary.bind(|source| match source {
            Boundary::LocalConditions => Ok(Some(Evidence::Street(
                read().map_err(|e| io::Error::other(format!("{e:?}")))?,
            ))),
            _ => Err(io::Error::other(
                "City boundary records supplied to Street development",
            )),
        })? {
            Some(Evidence::Street(conditions)) => Ok(conditions),
            _ => Err(io::Error::other("Missing town site conditions")),
        }
    }
}
type UrbanStrategy = Strategy<Task, Origin, Boundary>;
/// An algorithm of a Street map's development round.
const fn street(name: &'static str, run: Mechanism, places: &'static [Place]) -> UrbanStrategy {
    UrbanStrategy {
        name,
        runs: &[Scope::STREET],
        time: EffectTime::Present,
        places,
        algorithm: Task::Street(run),
        initial: LocalInputs::TOWN.initial,
        boundary: LocalInputs::TOWN.boundary,
    }
}
pub(crate) const fn round(order: i32) -> Place {
    Place::at(stage::STREET_ROUND, order)
}
/// An algorithm of a City map, which reads the city's ground and one kind of its records.
const fn city_task(
    name: &'static str,
    task: Task,
    places: &'static [Place],
    initial: Origin,
    boundary: Boundary,
) -> UrbanStrategy {
    Strategy {
        name,
        runs: &[Scope::CITY],
        time: EffectTime::Present,
        places,
        algorithm: task,
        initial: Condition::From {
            source: initial,
            absent: Absent::Empty,
        },
        boundary: Condition::From {
            source: boundary,
            absent: Absent::Empty,
        },
    }
}
const fn turn(order: i32) -> Place {
    Place::at(stage::CITY_TURN, order)
}
/// A City's settlement turn: districts found their centres, claims settle, sponsors and
/// walls are placed, the principal roads are laid, the districts' ground is found, and the
/// roads sit again to open gates on the walls the turn raised. After the last turn the
/// districts are partitioned. A Street's development round runs circulation, livelihood,
/// claims, common works and premises on what the round before left.
const MOVEMENT: Contract<Task, Origin, Boundary> = Contract {
    id: "town.movement",
    strategies: &[
        city_task(
            "principal-routes",
            Task::Primary,
            &[turn(4)],
            Origin::Frame,
            Boundary::Approaches,
        ),
        city_task(
            "gate-openings",
            Task::Gates,
            &[turn(6)],
            Origin::Frame,
            Boundary::Approaches,
        ),
        street(
            "local-circulation",
            Mechanism::Movement(movement::advance),
            &[round(1)],
        ),
    ],
};
const DISTRICTS: Contract<Task, Origin, Boundary> = Contract {
    id: "town.districts",
    strategies: &[
        city_task(
            "district-programs",
            Task::Programs(super::character::Settings::DEFAULT),
            &[turn(0)],
            Origin::Frame,
            Boundary::Sponsors,
        ),
        city_task(
            "district-partition",
            Task::Districts(super::partition::CATCHMENT_BOUNDARY.default),
            &[Place::at(stage::CITY_FINAL, 0)],
            Origin::Partition,
            Boundary::Districts,
        ),
    ],
};
const CLAIMS: Contract<Task, Origin, Boundary> = Contract {
    id: "town.land-competition",
    strategies: &[
        city_task(
            "city-area-claims",
            Task::Claims,
            &[turn(1)],
            Origin::Frame,
            Boundary::Land,
        ),
        street(
            "parcel-claims",
            Mechanism::Exposure(competition::advance),
            &[round(4)],
        ),
    ],
};
const INVEST: Contract<Task, Origin, Boundary> = Contract {
    id: "town.collective-investment",
    strategies: &[
        city_task(
            "sponsor-destinations",
            Task::Sponsors,
            &[turn(2)],
            Origin::Frame,
            Boundary::Sponsors,
        ),
        city_task(
            "defensive-enclosures",
            Task::Defense(defenses::READINESS.default),
            &[turn(3)],
            Origin::Frame,
            Boundary::Defenses,
        ),
        street(
            "local-commons-and-works",
            Mechanism::Exposure(investment::advance),
            &[round(5)],
        ),
    ],
};
const BUILD: Contract<Task, Origin, Boundary> = Contract {
    id: "town.construction",
    strategies: &[
        city_task(
            "district-ground",
            Task::Landscape,
            &[turn(5)],
            Origin::Frame,
            Boundary::Land,
        ),
        street(
            "premises",
            Mechanism::Frontage(construction::advance),
            &[round(6)],
        ),
    ],
};
const LIVELIHOOD: Contract<Task, Origin, Boundary> = Contract {
    id: "town.livelihood",
    strategies: &[street(
        "premise-viability",
        Mechanism::Livelihood(economy::advance),
        &[round(3)],
    )],
};
/// Settle how well each holding is kept and how firmly it holds its land. Upkeep is the
/// last step of a Street's round and ends it.
const UPKEEP: Contract<Task, Origin, Boundary> = Contract {
    id: "town.premises-upkeep",
    strategies: &[street(
        "holding-upkeep",
        Mechanism::Upkeep(construction::maintain),
        &[round(7)],
    )],
};
type Owner = (
    Contract<Task, Origin, Boundary>,
    &'static [crate::parameters::NumericParameter],
);
/// The town's processes, each with the settings a map may set for it.
const OWNERS: [Owner; 7] = [
    (MOVEMENT, &[]),
    (DISTRICTS, super::character::CONTROLS),
    (CLAIMS, &[]),
    (INVEST, &[defenses::READINESS]),
    (BUILD, &[]),
    (LIVELIHOOD, &[]),
    (UPKEEP, &[]),
];
/// The mechanisms of a Street's development round, in the order their places give: what
/// a test of the round runs without a map.
#[cfg(test)]
pub(crate) fn street_round() -> Vec<Mechanism> {
    let mut round: Vec<_> = OWNERS
        .iter()
        .flat_map(|(owner, _)| owner.strategies)
        .filter_map(|strategy| match strategy.algorithm {
            Task::Street(run) => strategy
                .places
                .iter()
                .find(|place| place.stage == stage::STREET_ROUND)
                .map(|place| (place.order, run)),
            _ => None,
        })
        .collect();
    // hpc-exempt: a round's handful of steps, ordered once.
    round.sort_by_key(|(order, _)| *order);
    round.into_iter().map(|(_, run)| run).collect()
}

const PUBLICATION: &str = "town.urban-geography";
/// A task with the settings this run's controls give it.
fn set(task: Task, input: &crate::atlas::dispatch::Input) -> io::Result<Task> {
    Ok(match task {
        Task::Programs(_) => Task::Programs(super::character::Settings::from_input(input)?),
        Task::Districts(_) => {
            Task::Districts(input.number(super::partition::CATCHMENT_BOUNDARY.name)?)
        }
        Task::Defense(_) => Task::Defense(input.number(defenses::READINESS.name)?),
        other => other,
    })
}
/// The town's processes and the publication of a City's geography.
pub fn steps<'o>() -> io::Result<Vec<Entry<Owners<'o>>>> {
    let mut steps = Vec::new();
    for (owner, controls) in OWNERS {
        steps.push(
            Entry::process(owner, ORDERED, "", move |owners: &Owners<'_>| {
                // The Street algorithm of a process is one mechanism of the town's round.
                let street = owner
                    .strategies
                    .iter()
                    .find_map(|strategy| match strategy.algorithm {
                        Task::Street(run) => Some(run),
                        _ => None,
                    })
                    .map(|run| owners.town().map(|town| town.street(owner.id, run)))
                    .transpose()?;
                Ok((
                    command(owner.id, street),
                    |_: &State, input: &Input, mut strategy: UrbanStrategy| {
                        strategy.algorithm = set(strategy.algorithm, input)?;
                        Ok(strategy)
                    },
                ))
            })?
            .with(|step| step.numeric(controls).feature(FEATURE)),
        );
    }
    steps.push(Entry::new(
        Specification::publication(PUBLICATION, "atlas:workspace", "", true)
            .at(stage::CITY_PUBLISH, 0)
            .at(stage::STREET_FINAL, 1)
            .feature(FEATURE),
        |_| {
            Ok(Executable::publication(
                PUBLICATION,
                crate::publication::urban::publish,
            ))
        },
    ));
    Ok(steps)
}
/// One town process: on a Street map its algorithm is the town's own step of that name; on
/// a City map it reads the city's ground and records and runs the City algorithm.
fn command(
    id: &'static str,
    street: Option<Command<State, LocalInputs>>,
) -> Command<State, UrbanStrategy> {
    Command::with_inputs(
        id,
        CommandKind::Work,
        vec![],
        move |scope, input: &UrbanStrategy| {
            if let (Task::Street(_), Some(street)) = (input.algorithm, &street) {
                return scope.run(
                    street,
                    &LocalInputs {
                        initial: input.initial,
                        boundary: input.boundary,
                    },
                );
            }
            let state: &mut State = scope.state_mut();
            let region = state
                .regional
                .as_mut()
                .ok_or_else(|| io::Error::other(format!("{id} runs on a refined map")))?;
            let mut urban = std::mem::take(&mut region.city.urban);
            let result = city_algorithm(state, &mut urban, input);
            state.regional.as_mut().unwrap().city.urban = urban;
            Ok(result?)
        },
    )
}
fn city_algorithm(
    state: &mut State,
    urban: &mut super::Urban,
    input: &UrbanStrategy,
) -> io::Result<()> {
    let Some(Evidence::City(domain)) = input.initial.bind(|source| {
        Ok(match source {
            Origin::Partition => urban
                .domain
                .clone()
                .or_else(|| state.scope.outline.clone())
                .or_else(|| Some(state.scope.footprint.clone())),
            Origin::Frame => Some(
                state
                    .scope
                    .outline
                    .as_ref()
                    .unwrap_or(&state.scope.footprint)
                    .clone(),
            ),
            Origin::OccupiedGround => {
                return Err(io::Error::other("Street walking ground in City process"))
            }
        }
        .map(Evidence::City))
    })?
    else {
        urban.fields = Default::default();
        return Ok(());
    };
    let Some(Evidence::City(boundary)) = input.boundary.bind(|source| {
        Ok(Some(Evidence::City(match source {
            Boundary::Approaches => {
                let mut roads = super::ground_routes(state)?;
                if roads.is_empty() {
                    roads.extend(values(state, "road")?);
                }
                roads.extend(values(state, "thoroughfare")?);
                roads
            }
            Boundary::Sponsors => {
                let mut sponsors = values(state, "institution")?;
                sponsors.extend(values(state, "majorWork")?);
                sponsors
            }
            Boundary::Defenses => {
                let mut works = values(state, "cityWall")?;
                works.extend(values(state, "cityGate")?);
                works
            }
            Boundary::Districts => values(state, "district")?,
            Boundary::Land => super::reservations(state)?,
            Boundary::LocalConditions => {
                return Err(io::Error::other("Street site conditions in City process"))
            }
        })))
    })?
    else {
        return Ok(());
    };
    match input.algorithm {
        Task::Street(_) => Err(io::Error::other("Street algorithm in City process")),
        Task::Claims => claims::resolve(state, urban, &domain, &boundary),
        Task::Sponsors => places::sponsors(state, urban, &domain, boundary),
        Task::Defense(readiness) => defenses::defense(state, urban, &domain, boundary, readiness),
        Task::Primary => circulation::routes(state, urban, &domain, boundary),
        // Gates open where the roads cross the walls the turn has raised.
        Task::Gates => circulation::crossings(state, urban),
        Task::Programs(settings) => {
            programs::compete(state, urban, boundary, settings.catchment, settings)
        }
        Task::Districts(weight) => city::districts(state, urban, boundary, weight),
        Task::Landscape => landscape::develop(state, urban, &domain, &boundary),
    }
}
