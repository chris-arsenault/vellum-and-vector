//! The orchestrator's own steps on a refined map: carry the parent in, open rounds and
//! turns and carry identities across. The City's major works, sited once, register here
//! beside the round they belong to.
use super::{unit, Owners};
use crate::{
    atlas::{
        dispatch::{Entry, Executable, Input, Specification},
        regional::{
            begin, city,
            work::{Occurrence, Operation, Work},
        },
        state::State,
    },
    execution::ExecutionResult,
    parameters::Definitions,
    processes::strategies::stage,
};
use std::io;

const WORKSPACE: &str = "atlas:workspace";

/// A round or turn number as the recipe gives it: a whole count from nought.
fn count(input: &Input, name: &str) -> ExecutionResult<usize> {
    let count = input.number(name)?;
    if !count.is_finite() || count < 0.0 || count.fract() != 0.0 || count > usize::MAX as f64 {
        return Err(
            io::Error::other(format!("Regional {name} must be a nonnegative integer")).into(),
        );
    }
    Ok(count as usize)
}
fn occurrence(_: &State, input: &Input) -> ExecutionResult<Occurrence> {
    Ok(Occurrence {
        physical: input.physical.context,
        round: count(input, "round")?,
        turn: count(input, "turn")?,
    })
}
/// The settings of a step that reads which round and turn it belongs to.
fn counts() -> io::Result<Definitions> {
    Ok(serde_json::from_value(serde_json::json!({
        "round":{"type":"number","unit":null,"required":false,"default":0},
        "turn":{"type":"number","unit":null,"required":false,"default":0}
    }))?)
}
fn counted(mut specification: Specification, counts: &Definitions) -> Specification {
    specification.parameters.extend(counts.clone());
    specification
}
/// An orchestration step of the refined map's own, which reads its round and turn.
fn step<'o>(
    name: &str,
    stage: &'static str,
    order: i32,
    counts: &Definitions,
    select: fn(&Work) -> &Operation,
) -> Entry<Owners<'o>> {
    Entry::new(
        counted(
            Specification::orchestration(name, WORKSPACE, "", true).at(stage, order),
            counts,
        ),
        move |owners: &Owners<'_>| {
            Ok(Executable::command(
                select(owners.refined()?.work).clone(),
                occurrence,
            ))
        },
    )
}

pub fn steps<'o>() -> io::Result<Vec<Entry<Owners<'o>>>> {
    let counts = counts()?;
    Ok(vec![
        // Sample the parent's fields and records onto this map's lattice.
        Entry::new(
            Specification::orchestration("refinement.begin", WORKSPACE, "", true)
                .at(stage::CHILD_OPEN, 1),
            |owners: &Owners<'_>| Ok(unit(&begin::operation(owners.refined()?.capture.clone()))),
        ),
        // Drop the parent's records this map draws again at its own scale.
        step(
            "refinement.clear-products",
            stage::CHILD_OPEN,
            2,
            &counts,
            |work| &work.clear,
        ),
        // Read the parent's evidence of seats and works, and its rock columns.
        step(
            "refinement.context",
            stage::CHILD_OPEN,
            3,
            &counts,
            |work| &work.context,
        ),
        step("refinement.round", stage::ROUND_OPEN, 0, &counts, |work| {
            &work.round
        }),
        step("refinement.turn", stage::TURN_OPEN, 0, &counts, |work| {
            &work.turn
        }),
        // The works are sited by the template the City's settlement was given.
        Entry::process(
            city::WORKS,
            crate::processes::town::urban::registration::ORDERED,
            "",
            |owners: &Owners<'_>| {
                Ok((
                    owners.refined()?.work.city_works.clone(),
                    |state: &State, input: &Input, _| occurrence(state, input),
                ))
            },
        )?
        .with(|step| counted(step, &counts)),
        // Give this map's records the identities the parent's records carry.
        Entry::new(
            counted(
                Specification::publication("refinement.identity", WORKSPACE, "", false)
                    .at(stage::PUBLISH, 2),
                &counts,
            ),
            |owners: &Owners<'_>| {
                Ok(Executable::command(
                    owners.refined()?.work.identity.clone(),
                    occurrence,
                ))
            },
        ),
    ])
}
