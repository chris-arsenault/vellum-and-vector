//! The people's processes on the land, the pass that carries them, and the publication of
//! the people a map holds.
use super::{as_declared, unit, Owners};
use crate::{
    atlas::{
        dispatch::{Entry, Executable, Input, Specification},
        people::Occurrence,
        regional::city,
        state::State,
    },
    execution::ExecutionResult,
    field::people::{
        building,
        contract::{PASS_CLOSES, PASS_OPENS},
        facts::{passes_for, Facts},
        feed, gather, goods,
        history::MEET_GROUND,
        land,
        pass::Opening,
    },
    processes::strategies::stage,
};
use std::{cell::RefCell, io, rc::Rc};

const WORKSPACE: &str = "atlas:workspace";

/// How the people of the enclosing era live, and the years one pass of it spends.
fn facts(input: &Input) -> Facts {
    match input.epochs.last() {
        Some(era) if era.variables.contains_key("mobility") => Facts::settled(
            era.duration / passes_for(era.duration) as f64,
            era.variables["mobility"].as_f64().unwrap_or(1.0),
        ),
        Some(era) => Facts::loose(era.duration),
        None => Facts::settled(0.0, 1.0),
    }
}

fn occurrence(_: &State, input: &Input) -> ExecutionResult<Occurrence> {
    let last = input.epochs.last();
    let random = input.random.clone();
    let variable = |name| {
        last.and_then(|epoch| epoch.variables.get(name))
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(1.0)
    };
    Ok(Occurrence {
        physical: input.physical.context,
        era: last.map_or("present", |epoch| epoch.id.as_str()).to_owned(),
        years: last.map_or(0.0, |epoch| epoch.duration),
        outer_years: input.epochs.first().map_or(0.0, |epoch| epoch.duration),
        mobility: variable("mobility"),
        political_capacity: variable("politicalCapacity"),
        random: Rc::new(RefCell::new(move || random.borrow_mut().sample(false))),
    })
}

pub fn steps<'o>() -> io::Result<Vec<Entry<Owners<'o>>>> {
    Ok(vec![
        Entry::process(MEET_GROUND, WORKSPACE, "", |owners: &Owners<'_>| {
            Ok((owners.people.meet.projected(owners.field), as_declared))
        })?,
        // Opening the pass reads what a City's own steps last left, where there is a City.
        Entry::new(
            Specification::orchestration("human.land.open", WORKSPACE, "", true)
                .at(stage::SOCIETY, PASS_OPENS),
            |owners: &Owners<'_>| {
                let (parent, seed) = (owners.parent.clone(), owners.seed);
                Ok(Executable::command(
                    owners.people.pass.open.projected(owners.field),
                    move |state, input| {
                        Ok(Opening {
                            facts: facts(input),
                            parent: parent.clone(),
                            city: city::guidance(state, seed)?,
                        })
                    },
                ))
            },
        ),
        Entry::process(goods::TRADE, WORKSPACE, "", |owners: &Owners<'_>| {
            Ok((
                owners.people.pass.trade.projected(owners.field),
                as_declared,
            ))
        })?,
        Entry::process(feed::PROVISION, WORKSPACE, "", |owners: &Owners<'_>| {
            Ok((owners.people.pass.feed.projected(owners.field), as_declared))
        })?,
        Entry::process(land::DEMOGRAPHY, WORKSPACE, "", |owners: &Owners<'_>| {
            Ok((owners.people.pass.grow.projected(owners.field), as_declared))
        })?,
        Entry::process(gather::MOVEMENT, WORKSPACE, "", |owners: &Owners<'_>| {
            Ok((
                owners.people.pass.gather.projected(owners.field),
                |_: &State, input: &Input, strategy| Ok(gather::tune(strategy, input)?),
            ))
        })?
        .with(|step| step.numeric(gather::CONTROLS)),
        Entry::process(land::BUILT_GROUND, WORKSPACE, "", |owners: &Owners<'_>| {
            Ok((
                owners.people.pass.harden.projected(owners.field),
                |_: &State, input: &Input, strategy| Ok(building::tune(strategy, input)?),
            ))
        })?
        .with(|step| step.numeric(building::CONTROLS)),
        Entry::process(land::MAINTENANCE, WORKSPACE, "", |owners: &Owners<'_>| {
            Ok((
                owners.people.pass.maintenance.projected(owners.field),
                as_declared,
            ))
        })?,
        Entry::new(
            Specification::orchestration("human.land.close", WORKSPACE, "", true)
                .at(stage::SOCIETY, PASS_CLOSES),
            |owners: &Owners<'_>| Ok(unit(&owners.people.pass.close.projected(owners.field))),
        ),
        Entry::new(
            Specification::publication("human.population-present", WORKSPACE, "population", false)
                .at(stage::PEOPLE_PUBLISH, 0),
            |owners: &Owners<'_>| {
                Ok(Executable::command(
                    owners.people.population.clone(),
                    occurrence,
                ))
            },
        ),
    ])
}
