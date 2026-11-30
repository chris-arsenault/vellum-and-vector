//! The orchestrator's steps on a refined map and the owners' inputs they share.
use super::context;
use crate::{
    atlas::state::State,
    execution::{Command, CommandKind, ExecutionResult},
    field::{
        poi::{carry::Outcomes, publication::Publication},
        refinement::causes::Registry,
        schema::NumericBand,
    },
    processes::runner::PhysicalContext,
    reconstruction::Grid,
};
use std::{cell::RefCell, rc::Rc};

// Arconis: docs/architecture/subsystems.arconis#item=rg_ground — holds the captured ground and relief, built once.
pub struct CapturedGround {
    pub grid: Rc<Grid>,
    pub bedrock: NumericBand,
    pub share: NumericBand,
    pub depth: NumericBand,
}
pub type Progress = Rc<dyn Fn(f64, &str)>;
pub struct Inputs {
    pub seed: i32,
    pub captured: CapturedGround,
    pub causes: Registry<State>,
    pub publication: Rc<RefCell<Publication>>,
    pub outcomes: RefCell<Outcomes>,
}
/// Which round and turn of a refined map a step belongs to.
pub struct Occurrence {
    pub physical: PhysicalContext,
    pub round: usize,
    pub turn: usize,
}
pub type Operation = Command<State, Occurrence>;
pub struct Work {
    pub clear: Operation,
    pub context: Operation,
    pub round: Operation,
    /// Opens a City map's settlement turn: later steps read which turn is under way.
    pub turn: Operation,
    /// Sites a City's major works, once.
    pub city_works: Operation,
    pub identity: Operation,
}
pub(super) fn command(
    name: &str,
    kind: CommandKind,
    apply: impl Fn(&mut State, &Occurrence) -> ExecutionResult<()> + 'static,
) -> Operation {
    Command::with_inputs(
        format!("refinement.{name}"),
        kind,
        vec![],
        move |scope, input| apply(scope.state_mut(), input),
    )
}
impl Work {
    pub fn new(input: Rc<Inputs>) -> Self {
        let clear = command("clear-products", CommandKind::Publish, |state, _| {
            state.clear_regional_products()?;
            Ok(())
        });
        let context = context::prepare(input.clone());
        let round = command("round", CommandKind::Event, |state, step| {
            Ok(state.begin_regional_round(step.round)?)
        });
        let turn = command("turn", CommandKind::Event, |state, step| {
            Ok(state.begin_city_turn(step.turn)?)
        });
        let city_works = super::city::works_step(input.clone());
        let identity = command("identity", CommandKind::Publish, move |state, _| {
            state.carry_regional_identities()?;
            state.carry_places(
                &mut input.publication.borrow_mut(),
                &mut input.outcomes.borrow_mut(),
            )?;
            Ok(())
        });
        Self {
            clear,
            context,
            round,
            turn,
            city_works,
            identity,
        }
    }
}
