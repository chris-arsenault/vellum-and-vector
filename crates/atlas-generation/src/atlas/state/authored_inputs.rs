use super::State;
use crate::execution::ExecutionResult;

impl State {
    pub fn compose_authored_surface(&mut self) -> ExecutionResult<()> {
        self.physical.surface.compose_authored(
            &self.physical.protection.inputs,
            self.scope.space,
            self.spatial.as_ref(),
        )?;
        Ok(())
    }
    pub fn restore_authored(&mut self, grounding: bool) -> ExecutionResult<()> {
        let physical = &mut self.physical;
        physical.executor.run_with(
            &crate::field::protection::restore(),
            &crate::field::protection::Restore {
                protection: &physical.protection,
                grounding: grounding.then_some(&physical.settings.glaciers),
            },
        )
    }
}
