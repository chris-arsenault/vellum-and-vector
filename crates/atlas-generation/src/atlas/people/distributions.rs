use super::Occurrence;
use crate::{
    answers::AnswerBand,
    atlas::state::State,
    execution::{Command, CommandKind, Projection, Query},
    field::Field,
};
use std::rc::Rc;

/// Publish the people a map holds and the people its food supports.
pub(super) fn population(
    support: Query<Field, AnswerBand>,
    projection: &Projection<State, Field>,
) -> Command<State, Occurrence> {
    let support = support.projected(projection);
    Command::with_inputs(
        "human.population-present",
        CommandKind::Publish,
        vec![],
        move |scope, era: &Occurrence| {
            let fed = scope.with_context(Rc::new(era.physical), |scope| scope.query(&support))?;
            let physical = &mut scope.state_mut().physical;
            let field = physical.executor.state();
            physical.surface.project_people(field)?;
            physical.surface.sample_channel(
                "populationDensity",
                "people/square-kilometre",
                |cell| field.people().people(cell),
            )?;
            physical.surface.sample_channel(
                "populationCapacity",
                "people/square-kilometre",
                |cell| fed.values().get(cell),
            )?;
            Ok(())
        },
    )
}
