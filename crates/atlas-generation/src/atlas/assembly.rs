//! Compose a map's owners once and bind the one list of steps to them. The configured
//! sequence is the schedule.
use super::{
    dispatch::{
        registration::{self, Listing, Owners, Refined},
        Registry,
    },
    features::Context,
    people, physical, regional,
    runtime::Runtime,
    state::State,
    world,
};
use crate::{
    execution::{Command, ExecutionResult},
    field::{
        inheritance::Inputs as CapturedInputs, poi::carry::Outcomes, refinement::causes,
        refinement::people::Parent,
    },
    storage::SharedCache,
};
use std::{cell::RefCell, io, rc::Rc};

pub struct Inputs {
    pub physical: physical::Options,
    pub world: Rc<world::Inputs>,
    pub captured: Rc<CapturedInputs>,
    pub cache: SharedCache,
    pub regional: Option<Region>,
}
pub struct Operations {
    pub registry: Registry,
    physical: Rc<physical::Physical>,
    publication: Rc<people::Publication>,
    /// On a refined map, what carries the parent in again when a checkpoint resumes.
    recovery_initialize: Option<Command<State>>,
    regional_input: Option<Rc<regional::work::Inputs>>,
}
impl Operations {
    /// Regional settings must be bound before constructing the shared physical operations.
    pub fn new(
        runtime: &mut Runtime,
        features: &Context<'_>,
        mut input: Inputs,
    ) -> ExecutionResult<Self> {
        let state = runtime.executor.state();
        let base = &state.physical.settings.profile;
        let profile = match &input.regional {
            Some(region) => base
                .regional_profile(region.capture.parent_span, state.field().scale())
                .map_err(io::Error::other)?,
            None => base.clone(),
        };
        input.physical.refined = input.regional.is_some();
        let physical = Rc::new(physical::Physical::new(
            runtime,
            &profile,
            features,
            input.physical,
        )?);
        let field = runtime.field_projection().clone();
        let publication = input.world.publication.clone();
        let people = people::Operations::new(&physical, &field);
        let world = world::Operations::new(input.world, &field);
        let inherited = input.captured.surface.channels.contains_key("Elevation");
        let carried = if inherited {
            input.captured.products()
        } else {
            Vec::new()
        };
        let mut operations = Self {
            registry: Registry::default(),
            physical: physical.clone(),
            publication: publication.clone(),
            recovery_initialize: None,
            regional_input: None,
        };
        let mut parent = Parent::default();
        let mut seed = 0;
        let mut refined = None;
        if let Some(region) = input.regional {
            parent = region.parent_people.clone();
            seed = region.seed;
            let regional_input = Rc::new(regional::work::Inputs {
                seed: region.seed,
                captured: region.ground,
                causes: region.causes,
                publication: publication.places.clone(),
                outcomes: RefCell::new(region.outcomes),
            });
            operations.regional_input = Some(regional_input.clone());
            let work = regional::work::Work::new(regional_input);
            operations.recovery_initialize =
                Some(regional::begin::operation(region.capture.clone()));
            let town = super::town::development::Operations::new(
                &physical,
                runtime.field_projection(),
                runtime.town_signal_projection(),
            );
            town.select(&mut runtime.executor);
            refined = Some((region.capture, work, town));
        }
        let listing = Listing {
            carried,
            physical: &publication.physical,
            derived: &publication.derived,
            refined: refined.is_some(),
        };
        let owners = Owners {
            physical: &physical,
            world: &world,
            people: &people,
            field: &field,
            parent,
            seed,
            refined: refined.as_ref().map(|(capture, work, town)| Refined {
                capture: capture.clone(),
                work,
                town,
            }),
        };
        operations.registry = Registry::bound(registration::steps(&listing)?, &owners)?;
        Ok(operations)
    }

    pub(crate) fn restore_bindings(&self, runtime: &mut Runtime) -> ExecutionResult<()> {
        self.physical.initialize(runtime);
        if let Some(initialize) = &self.recovery_initialize {
            runtime.executor.run(initialize)?;
        }
        Ok(())
    }

    pub(crate) fn checkpoint(
        &self,
        archive: &mut crate::checkpoint::Archive<'_>,
    ) -> io::Result<()> {
        archive.value(
            "published-places",
            &mut *self.publication.places.borrow_mut(),
        )?;
        if let Some(input) = &self.regional_input {
            archive.value("regional-outcomes", &mut *input.outcomes.borrow_mut())?;
        }
        Ok(())
    }
}
pub struct Region {
    pub capture: regional::begin::Capture,
    pub seed: i32,
    pub ground: regional::work::CapturedGround,
    pub causes: causes::Registry<State>,
    pub outcomes: Outcomes,
    pub parent_people: Parent,
}
