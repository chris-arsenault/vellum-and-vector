//! The land's shared questions as the registered steps ask them. No model of an
//! unregistered group is selected, so every answer reads the field as it is stored.
use super::{
    environment::{Environment, Questions},
    features::Context,
    questions,
    runtime::Runtime,
    terrain::{Terrain, TerrainContext},
};
use crate::{
    execution::{ExecutionResult, Query},
    field::{glaciers, people, Field},
    scale_settings::ResolvedSettings,
    storage::ReadBand,
};
use std::{io, rc::Rc};

pub struct Options {
    pub passes: f64,
    pub refined: bool,
    pub open_boundary: bool,
    pub inherited_landforms: bool,
}
pub struct Physical {
    /// The bound question book; the questions answer only while it is held.
    _questions: Questions,
    environment: Environment,
    terrain: Terrain,
    pub people: Rc<people::questions::Questions>,
    pub rivers: Query<Field, ReadBand<u32>>,
    pub validation: Query<Field, ()>,
}
impl Physical {
    pub fn new(
        runtime: &mut Runtime,
        profile: &ResolvedSettings,
        context: &Context<'_>,
        options: Options,
    ) -> ExecutionResult<Self> {
        let spatial = runtime.executor.state().spatial.clone();
        let questions = Questions::default();
        let environment = Environment::new(profile, &questions, options.open_boundary, None)?;
        let terrain = Terrain::new(
            profile,
            &questions,
            &environment,
            spatial,
            TerrainContext {
                passes: options.passes,
                refined: options.refined,
                open_boundary: options.open_boundary,
            },
        )?;
        // River orders and the structural check read the water the field holds.
        let rivers = people::travel::river_orders(vec![]);
        let people = Rc::new(people::questions::Questions::bound(&questions));
        let mut book = questions::base(profile, &environment, &terrain, rivers.clone())?;
        runtime.place_water_responders(&mut book)?;
        questions.bind(book)?;
        let landforms = options.inherited_landforms || context.enabled("physical.landforms");
        let validation = Field::structural_validation(
            Rc::new(glaciers::Settings::from_resolved(profile).map_err(io::Error::other)?),
            options.open_boundary,
            move || landforms,
            vec![],
        );
        Ok(Self {
            _questions: questions,
            environment,
            terrain,
            people,
            rivers,
            validation,
        })
    }
    /// Select the shared questions and nothing that refreshes a field.
    pub fn initialize(&self, runtime: &mut Runtime) {
        let field = runtime.field_projection().clone();
        let mut selection = runtime.executor.selection_in(&field);
        self.environment.select_in(&mut selection);
        self.terrain.select_in(&mut selection);
        selection.select(&self.rivers);
        selection.select(&self.validation);
        self.people.select_in(&mut selection);
    }
}
