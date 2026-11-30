//! Routes on real-scale ground (ADR 0016). The two processes declare themselves in
//! `processes/ground/routes.rs`; the map's state runs them on its own records.
use super::{as_declared, Owners};
use crate::{
    atlas::{dispatch::Entry, state::State},
    execution::{Command, CommandKind},
    processes::{
        ground::routes::{ExistingWays, RouteStrategy, CROSSINGS, TRAILS},
        strategies::{Contract, Source},
    },
};
use std::io;

fn step<'o, S: Copy + Source + 'static>(
    owner: Contract<(), S, ExistingWays>,
    run: fn(&mut State, &RouteStrategy<S>) -> io::Result<()>,
) -> io::Result<Entry<Owners<'o>>> {
    Ok(
        Entry::process(owner, "atlas:workspace", "", move |_: &Owners<'_>| {
            Ok((
                Command::with_inputs(
                    owner.id,
                    CommandKind::Work,
                    vec![],
                    move |scope, strategy: &RouteStrategy<S>| Ok(run(scope.state_mut(), strategy)?),
                ),
                as_declared,
            ))
        })?
        .with(|mut step| {
            // Routes are records of the finished map, kept past the workspace.
            step.workspace_only = false;
            step
        }),
    )
}

pub fn steps<'o>() -> io::Result<Vec<Entry<Owners<'o>>>> {
    Ok(vec![
        step(TRAILS, State::lay_trails)?,
        step(CROSSINGS, State::publish_crossings)?,
    ])
}
