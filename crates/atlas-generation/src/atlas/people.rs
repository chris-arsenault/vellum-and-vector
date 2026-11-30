//! The people's owners on a map: what history did to settled ground, the pass of the
//! people's steps, and the publication of the people a map holds.
mod distributions;
mod water;
use super::{parameters::AtlasParameters, physical::Physical, state::State};
use crate::{
    execution::{Command, Projection},
    field::{
        people::{history, pass},
        Field,
    },
    processes::runner::PhysicalContext,
};
use std::{cell::RefCell, rc::Rc};
pub use water::Publication;

pub type Random = Rc<RefCell<dyn FnMut() -> f64>>;
pub struct Occurrence {
    pub physical: PhysicalContext,
    pub era: String,
    pub years: f64,
    pub outer_years: f64,
    pub mobility: f64,
    pub political_capacity: f64,
    pub random: Random,
}
pub struct Inputs {
    pub parameters: AtlasParameters,
    pub progress: super::regional::work::Progress,
}
pub struct Operations {
    pub meet: Command<Field, history::HazardEvent>,
    pub pass: pass::Operations,
    pub population: Command<State, Occurrence>,
}
impl Operations {
    pub fn new(physical: &Physical, projection: &Projection<State, Field>) -> Self {
        let owner = Rc::new(Field::human_operations());
        let questions = physical.people.clone();
        Self {
            meet: history::meet(owner.clone()),
            pass: pass::Operations::new(questions, owner, physical.rivers.clone()),
            population: distributions::population(physical.people.support.clone(), projection),
        }
    }
}
