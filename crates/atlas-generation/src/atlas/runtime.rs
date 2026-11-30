//! One map execution scope for numerical owners and queries over current map records.
use super::state::State;
use crate::{
    answers::QuestionBook,
    execution::{ExecutionResult, Executor, Projection, Query},
    field::{poi::water_influences, Field},
};

pub struct Runtime {
    pub executor: Executor<State>,
    field: Projection<State, Field>,
    town_signals: Projection<State, Field>,
}
impl Runtime {
    pub fn new(state: State) -> Self {
        let field = Projection::new(
            |state: &State| &state.physical.executor,
            |state: &mut State| {
                state
                    .field_writes
                    .set(state.field_writes.get().wrapping_add(1));
                &mut state.physical.executor
            },
        )
        .state();
        // Town pressure and clearance write only the town signals, which no field query
        // reads, so their writes leave the field's version alone. A command that writes
        // anything else must use the field projection.
        let town_signals = Projection::new(
            |state: &State| &state.physical.executor,
            |state: &mut State| &mut state.physical.executor,
        )
        .state();
        Self {
            executor: Executor::new(state),
            field,
            town_signals,
        }
    }
    pub fn field_projection(&self) -> &Projection<State, Field> {
        &self.field
    }
    pub fn town_signal_projection(&self) -> &Projection<State, Field> {
        &self.town_signals
    }
    pub fn place_water_responders(
        &mut self,
        book: &mut QuestionBook<Field, &'static str>,
    ) -> ExecutionResult<()> {
        let records = Query::new("places.water-records", vec![], |state: &State, _| {
            state.refresh_place_influences()?;
            Ok(())
        });
        self.executor.select(&records);
        let refresh = Query::new(
            "places.water-influences",
            vec![],
            move |_: &Field, reader| {
                reader.root_query(&records)?;
                Ok(())
            },
        );
        self.executor.selection_in(&self.field).select(&refresh);
        water_influences::respond(book, self.executor.state().place_water(), refresh)
    }
}
