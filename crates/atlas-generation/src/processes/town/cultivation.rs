use crate::{
    atlas::{
        dispatch::{registration::Owners, Entry, Input},
        state::State,
        town::site,
    },
    execution::{Command, CommandKind},
    processes::strategies::{
        stage, Absent, Condition, Contract, EffectTime, Place, Scope, Source, Strategy,
    },
    town::{geometry::Point, ground::Ground, land},
};
use std::io;

#[derive(Clone, Copy)]
pub(crate) struct WorkedGround;
impl Source for WorkedGround {
    type Value = ([f64; 4], Ground);
}

#[derive(Clone, Copy)]
pub(crate) struct AccessWays;
impl Source for AccessWays {
    type Value = Vec<(Vec<Point>, f64)>;
}

type Cultivation = Strategy<(), WorkedGround, AccessWays>;

/// Fit worked fields and pastures to available land and reachable farms. Cultivation opens
/// every development round of a Street map's town and sits once more after the last.
const CULTIVATION: Contract<(), WorkedGround, AccessWays> = Contract {
    id: "town.cultivation",
    strategies: &[Strategy {
        name: "local-holdings",
        runs: &[Scope::STREET],
        time: EffectTime::Present,
        places: &[
            super::urban::registration::round(0),
            Place::at(stage::STREET_FINAL, 0),
        ],
        algorithm: (),
        initial: Condition::From {
            source: WorkedGround,
            absent: Absent::Error("Cultivation needs working ground"),
        },
        boundary: Condition::From {
            source: AccessWays,
            absent: Absent::Empty,
        },
    }],
};

pub(crate) fn step<'o>() -> io::Result<Entry<Owners<'o>>> {
    Ok(Entry::process(
        CULTIVATION,
        super::urban::registration::ORDERED,
        "",
        |_: &Owners<'_>| Ok((command(), |_: &State, _: &Input, selected| Ok(selected))),
    )?
    .with(|step| step.feature(super::urban::registration::FEATURE)))
}

fn command() -> Command<State, Cultivation> {
    Command::with_inputs(
        CULTIVATION.id,
        CommandKind::Work,
        vec![],
        |scope, strategy: &Cultivation| {
            let state: &mut State = scope.state_mut();
            let Some((bounds, ground)) = strategy.initial.bind(|WorkedGround| {
                let bounds = site::bounds(state)?;
                Ok(Some((bounds, site::terrain(state, bounds)?)))
            })?
            else {
                return Ok(());
            };
            let ways = strategy
                .boundary
                .bind(|AccessWays| {
                    site::ways(
                        state.records.features.as_ref(),
                        Some(state.scope.area),
                        state.town.scale(),
                    )
                    .map(Some)
                })?
                .unwrap_or_default();
            if state.town.fields.is_empty() && state.town.fallow.is_empty() {
                let traces = ways
                    .iter()
                    .map(|(points, _)| crate::town::edits::line(points))
                    .chain(state.town.towns.iter().flat_map(|town| {
                        town.streets()
                            .iter()
                            .map(|street| crate::town::edits::line(&street.points))
                    }))
                    .collect::<Vec<_>>();
                state.town.fields = land::establish(
                    bounds,
                    &traces,
                    &state.scope.lineage().area.to_string(),
                    |p| site::shares(state.field(), p),
                    state.spatial.as_ref(),
                    state.town.scale(),
                )?;
            }
            land::develop(&mut state.town, &ways, &ground, state.spatial.as_ref())?;
            Ok(())
        },
    )
}
