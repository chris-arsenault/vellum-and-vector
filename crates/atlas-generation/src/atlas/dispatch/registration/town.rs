//! A settlement's own steps: the order it is given, the Street map's rounds, and the
//! publication of its fabric. The town's processes list themselves beside their algorithms.
use super::{unit, Owners};
use crate::{
    atlas::{
        dispatch::{Entry, Input, Specification},
        state::State,
        town::{
            self,
            development::{INITIALIZE, SIGNALS},
            story::Layout,
            Settings,
        },
    },
    execution::ExecutionResult,
    processes::{
        strategies::stage,
        town::urban::registration::{FEATURE, ORDER, ORDERED},
    },
    town::{
        major_works::WorkFamily,
        templates::{civic::Civic, Template},
    },
};
use std::io;

const WORKSPACE: &str = "atlas:workspace";

fn settings(input: &Input) -> ExecutionResult<Settings> {
    Ok(Settings {
        seed: (input.random.borrow_mut().sample(true) * f64::from(i32::MAX)) as i32,
        layout: input
            .parameters
            .get("layout")
            .and_then(serde_json::Value::as_str)
            .and_then(Layout::parse),
        template: input
            .parameters
            .get(town::TEMPLATE)
            .and_then(serde_json::Value::as_str)
            .and_then(Template::from_name),
        major_work: input
            .parameters
            .get(town::MAJOR_WORK)
            .and_then(serde_json::Value::as_str)
            .and_then(WorkFamily::from_key),
        order: crate::town::order::Order::from_input(input)?,
        civic: input
            .parameters
            .get(town::CIVIC_ORDER)
            .and_then(serde_json::Value::as_str)
            .and_then(Civic::from_name),
        craft: input
            .parameters
            .get(town::CITY_CRAFT)
            .and_then(serde_json::Value::as_str)
            .and_then(town::craft_named),
    })
}
/// The creator's choices for a settlement: its layout, founding template, major work,
/// civic order and craft. The layout controls are declared in `atlas/town/settings.rs`.
fn choices() -> io::Result<crate::parameters::Definitions> {
    Ok(serde_json::from_value(serde_json::json!({
        "layout": {"type":"enum","unit":null,"required":false,"default":"story","choices":town::LAYOUTS},
        (town::TEMPLATE): {"type":"enum","required":false,"choices":Template::ALL.map(Template::name)},
        (town::MAJOR_WORK): {"type":"enum","required":false,"choices":WorkFamily::ALL.iter().map(|family| family.key()).collect::<Vec<_>>()},
        (town::CIVIC_ORDER): {"type":"enum","required":false,"choices":Civic::ALL.map(Civic::name)},
        (town::CITY_CRAFT): {"type":"enum","required":false,"choices":crate::field::people::crafts::CRAFTS.map(|craft| craft.system)}
    }))?)
}
pub fn steps<'o>() -> io::Result<Vec<Entry<Owners<'o>>>> {
    let choices = choices()?;
    let settlement = Specification::publication("real-scale.settlement", WORKSPACE, "", false)
        .at(stage::STREET_FINAL, 2)
        .feature(FEATURE);
    let mut steps = vec![
        Entry::process(INITIALIZE, WORKSPACE, ORDER, |owners: &Owners<'_>| {
            Ok((
                owners.town()?.initialize.clone(),
                |_: &State, input: &Input, founding| Ok((settings(input)?, founding)),
            ))
        })?
        .with(|mut step| {
            step.parameters.extend(choices);
            step.numeric(crate::town::order::CONTROLS).feature(FEATURE)
        }),
        crate::processes::town::cultivation::step()?,
        Entry::process(SIGNALS, ORDERED, "", |owners: &Owners<'_>| {
            Ok((
                owners.town()?.pressure.clone(),
                |_: &State, _: &Input, _| Ok(()),
            ))
        })?
        .with(|step| step.feature(FEATURE)),
        Entry::new(settlement, |_| {
            Ok(unit(&crate::atlas::dispatch::publication::settlement()))
        }),
    ];
    steps.extend(crate::processes::town::urban::registration::steps()?);
    Ok(steps)
}
