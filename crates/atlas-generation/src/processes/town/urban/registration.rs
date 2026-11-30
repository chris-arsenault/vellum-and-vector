use super::{circulation, city, claims, defenses, landscape, places, programs, values};
use crate::town::{ground::Ground, influence::SiteConditions};
use crate::{
    atlas::{
        dispatch::{Process, Registry, Schedule, SemanticRegistration, Specification},
        state::State,
        town::development::Operations,
    },
    execution::{Command, CommandKind},
    features::Feature,
    processes::strategies::{
        Absent, Condition, Contract, Definition, EffectTime, Product, Scope, Source, Strategy,
        Timing,
    },
};
use atlas_map::Geometry;
use std::io;
use std::rc::Rc;

#[derive(Clone, Copy)]
enum Task {
    Primary,
    Claims,
    Sponsors,
    Defense(f64),
    Pending,
    Programs(super::character::Settings),
    Districts(f64),
    Landscape,
    Circulation,
    Livelihood,
    Premises,
    Parcels,
    Commons,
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
const fn local(name: &'static str, task: Task) -> UrbanStrategy {
    UrbanStrategy {
        name,
        time: EffectTime::Present,
        slot: "town development",
        algorithm: task,
        initial: LocalInputs::TOWN.initial,
        boundary: LocalInputs::TOWN.boundary,
    }
}
const fn strategy(
    name: &'static str,
    task: Task,
    initial: Origin,
    boundary: Boundary,
) -> UrbanStrategy {
    Strategy {
        name,
        time: EffectTime::Present,
        slot: "urban development",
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
const MOVEMENT: &[UrbanStrategy] = &[
    strategy(
        "principal-routes",
        Task::Primary,
        Origin::Frame,
        Boundary::Approaches,
    ),
    local("local-circulation", Task::Circulation),
];
const DISTRICTS: &[UrbanStrategy] = &[
    strategy(
        "district-programs",
        Task::Programs(super::character::Settings::DEFAULT),
        Origin::Frame,
        Boundary::Sponsors,
    ),
    strategy(
        "district-partition",
        Task::Districts(super::partition::CATCHMENT_BOUNDARY.default),
        Origin::Partition,
        Boundary::Districts,
    ),
];
const BUILD: &[UrbanStrategy] = &[
    strategy(
        "district-ground",
        Task::Landscape,
        Origin::Frame,
        Boundary::Land,
    ),
    local("premises", Task::Premises),
];
type Registration = SemanticRegistration<Task, Origin, Boundary>;
const CARRIED: UrbanStrategy = local("pending-unassigned", Task::Pending);
const LIVELIHOOD: &[UrbanStrategy] = &[CARRIED, local("premise-viability", Task::Livelihood)];
const CLAIMS: &[UrbanStrategy] = &[
    CARRIED,
    strategy(
        "city-area-claims",
        Task::Claims,
        Origin::Frame,
        Boundary::Land,
    ),
    local("parcel-claims", Task::Parcels),
];
const INVEST: &[UrbanStrategy] = &[
    CARRIED,
    strategy(
        "sponsor-destinations",
        Task::Sponsors,
        Origin::Frame,
        Boundary::Sponsors,
    ),
    strategy(
        "defensive-enclosures",
        Task::Defense(defenses::READINESS.default),
        Origin::Frame,
        Boundary::Defenses,
    ),
    local("local-commons-and-works", Task::Commons),
];
/// What each town process does at each type of map. A process the City and Street maps
/// both run has one strategy for each; `pending-unassigned` marks the map types no design
/// covers yet.
const fn city(name: &'static str) -> Definition {
    Definition::algorithm(name, Timing::Present, &[Scope::CITY])
}
const fn street(name: &'static str) -> Definition {
    Definition::algorithm(name, Timing::Present, &[Scope::STREET])
}
const LIVELIHOOD_SCOPES: &[Definition] = &[
    Definition::unspecified("pending-unassigned", Scope::COARSER_THAN_STREET),
    street("premise-viability"),
];
const CLAIM_SCOPES: &[Definition] = &[
    Definition::unspecified("pending-unassigned", Scope::COARSER_THAN_CITY),
    city("city-area-claims"),
    street("parcel-claims"),
];
const INVEST_SCOPES: &[Definition] = &[
    Definition::unspecified("pending-unassigned", Scope::COARSER_THAN_CITY),
    city("sponsor-destinations").ordered(1),
    city("defensive-enclosures").ordered(2),
    street("local-commons-and-works"),
];
const MOVEMENT_SCOPES: &[Definition] = &[
    Definition::noop(
        "noop",
        &[
            Scope::WORLD
                .because("Travel between settlements belongs to the people's trade and ways."),
            Scope::REGION.because(
                "A Region's access is the people's travel, trade and ways; it has no city roads.",
            ),
        ],
    ),
    city("principal-routes"),
    street("local-circulation"),
];
pub(crate) const DISTRICT_SCOPES: &[Definition] = &[
    Definition::noop(
        "noop",
        &[
            Scope::WORLD
                .because("A World map holds settlements as shares of ground, without districts."),
            Scope::REGION.because(
                "A Region resolves where a city stands; its districts belong to the City map.",
            ),
        ],
    ),
    city("district-programs").ordered(1),
    city("district-partition").ordered(2),
    Definition::inherited("inherit-districts", &[Scope::STREET]),
];
const BUILD_SCOPES: &[Definition] = &[
    Definition::noop(
        "noop",
        &[
            Scope::WORLD.because("World built ground is the people's building and upkeep."),
            Scope::REGION.because(
                "A Region's built ground is shaped by the people's processes, not laid out.",
            ),
        ],
    ),
    city("district-ground"),
    street("premises"),
];
pub(crate) fn owns(id: &str) -> bool {
    matches!(
        id,
        "town.movement"
            | "town.construction"
            | "town.livelihood"
            | "town.land-competition"
            | "town.collective-investment"
    )
}
fn owners() -> [Registration; 6] {
    let make = |id, effect, reads, writes, strategies, definitions| Registration {
        owner: Contract {
            id,
            catalog_id: id,
            effect,
            reads,
            writes,
            strategies,
            definitions,
        },
        module: "town",
        schedule: Schedule::default(),
        requires: "atlas:workspace",
        produces: "",
    };
    [
        make(
            "town.livelihood",
            "Resolve viable occupants, customers and suppliers through local access",
            &[
                Product::Premises,
                Product::Travel,
                Product::OccupiedFrontage,
            ],
            &[Product::Question("town operating ties")],
            LIVELIHOOD,
            LIVELIHOOD_SCOPES,
        ),
        make(
            "town.land-competition",
            "Resolve competing area claims",
            &[
                Product::DistrictPrograms,
                Product::SettledOutline,
                Product::CityAccess,
                Product::OccupiedFrontage,
                Product::CivicPrecincts,
            ],
            &[Product::LandClaims],
            CLAIMS,
            CLAIM_SCOPES,
        ),
        make(
            "town.collective-investment",
            "Commit supported public and defensive works",
            &[
                Product::DistrictPrograms,
                Product::LandClaims,
                Product::SettlementRecords,
                Product::CityAccess,
            ],
            &[Product::CivicPrecincts, Product::DefenseWorks],
            INVEST,
            INVEST_SCOPES,
        ),
        make(
            "town.movement",
            "Connect urban approaches and occupied frontages",
            &[
                Product::Travel,
                Product::LandClaims,
                Product::CivicPrecincts,
                Product::DefenseWorks,
                Product::CityBlocks,
                Product::DistrictPrograms,
                Product::SettledOutline,
                Product::OccupiedFrontage,
            ],
            &[Product::Roads, Product::CityAccess],
            MOVEMENT,
            MOVEMENT_SCOPES,
        ),
        make(
            "town.districts",
            "Form district programs, then partition developed urban ground around them",
            &[
                Product::Roads,
                Product::CityAccess,
                Product::OccupiedFrontage,
                Product::SettlementRecords,
                Product::Layer(crate::human::catalogue::LayerId::Population),
                Product::Layer(crate::human::catalogue::LayerId::BuiltUp),
            ],
            &[Product::Districts, Product::DistrictPrograms],
            DISTRICTS,
            DISTRICT_SCOPES,
        ),
        make(
            "town.construction",
            "Develop occupied ground and realize commissioned works or street premises",
            &[
                Product::Roads,
                Product::DistrictPrograms,
                Product::SettledOutline,
                Product::LandClaims,
                Product::CivicPrecincts,
                Product::DefenseWorks,
                Product::CityAccess,
                Product::Layer(crate::human::catalogue::LayerId::BuiltUp),
                Product::Layer(crate::human::catalogue::LayerId::Standing),
            ],
            &[
                Product::UrbanGround,
                Product::Premises,
                Product::OpenSpace,
                Product::OccupiedFrontage,
            ],
            BUILD,
            BUILD_SCOPES,
        ),
    ]
}
const PUBLICATION: &str = "town.urban-geography";
pub fn publication_specification() -> Specification {
    Specification::new(PUBLICATION, "atlas:workspace", "", true).publication()
}
pub fn specifications() -> Vec<Specification> {
    owners()
        .iter()
        .map(|o| o.specification().numeric(controls(o.owner.id)))
        .collect()
}
fn controls(id: &str) -> &'static [crate::parameters::NumericParameter] {
    match id {
        "town.districts" => super::character::CONTROLS,
        "town.collective-investment" => &[defenses::READINESS],
        _ => &[],
    }
}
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
pub fn register(registry: &mut Registry, operations: Option<&Operations>) -> io::Result<()> {
    for owner in owners() {
        let id = owner.owner.id;
        let standalone = operations
            .and_then(|o| o.steps.iter().find(|(name, _)| *name == id))
            .map(|(_, command)| command.clone());
        let command = Command::with_inputs(
            id,
            CommandKind::Work,
            vec![],
            move |scope, input: &UrbanStrategy| {
                if matches!(
                    input.algorithm,
                    Task::Pending
                        | Task::Circulation
                        | Task::Livelihood
                        | Task::Premises
                        | Task::Parcels
                        | Task::Commons
                ) {
                    if let Some(op) = &standalone {
                        scope.run(
                            op,
                            &LocalInputs {
                                initial: input.initial,
                                boundary: input.boundary,
                            },
                        )?;
                    } else if !matches!(input.algorithm, Task::Pending) {
                        return Err(
                            io::Error::other(format!("Missing Street operation for {id}")).into(),
                        );
                    }
                    return Ok(());
                }
                let state: &mut State = scope.state_mut();
                let Some(region) = state.regional.as_mut() else {
                    return Ok(());
                };
                let mut urban = std::mem::take(&mut region.city.urban);
                let turn = region.city.turn;
                let result = (|| -> io::Result<()> {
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
                                return Err(io::Error::other(
                                    "Street walking ground in City process",
                                ))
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
                                return Err(io::Error::other(
                                    "Street site conditions in City process",
                                ))
                            }
                        })))
                    })?
                    else {
                        return Ok(());
                    };
                    match input.algorithm {
                        Task::Pending
                        | Task::Circulation
                        | Task::Livelihood
                        | Task::Premises
                        | Task::Parcels
                        | Task::Commons => unreachable!(),
                        Task::Claims => claims::resolve(state, &mut urban, &domain, &boundary),
                        Task::Sponsors => places::sponsors(state, &mut urban, &domain, boundary),
                        Task::Defense(readiness) => {
                            defenses::defense(state, &mut urban, &domain, boundary, readiness)
                        }
                        // A turn's first routes step lays the roads; its second opens
                        // gates where they cross the walls the turn has raised.
                        Task::Primary if urban.layout_turn == Some(turn) => {
                            circulation::crossings(state, &urban)
                        }
                        Task::Primary => {
                            circulation::routes(state, &mut urban, &domain, boundary)?;
                            urban.layout_turn = Some(turn);
                            Ok(())
                        }
                        Task::Programs(settings) => programs::compete(
                            state,
                            &mut urban,
                            boundary,
                            settings.catchment,
                            settings,
                        ),
                        Task::Districts(weight) => {
                            city::districts(state, &mut urban, boundary, weight)
                        }
                        Task::Landscape => {
                            landscape::develop(state, &mut urban, &domain, &boundary)
                        }
                    }
                })();
                state.regional.as_mut().unwrap().city.urban = urban;
                result?;
                Ok(())
            },
        );
        registry.register(
            Process::semantic_command(&owner, command, |input, mut strategy| {
                strategy.algorithm = set(strategy.algorithm, input)?;
                Ok(strategy)
            })
            .numeric(controls(id)),
        )?;
    }
    if operations.is_some() {
        registry.register(Process::publication(
            publication_specification(),
            crate::publication::urban::publish,
        ))?;
    }
    Ok(())
}
