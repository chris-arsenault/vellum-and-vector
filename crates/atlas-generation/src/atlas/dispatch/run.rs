//! Sequence traversal with recovery only at explicitly supported completed boundaries.
mod checkpoint;
use super::{Input, Registry};
use crate::{
    atlas::{
        context::{ContextSource, Epoch},
        history::{Cause, Diagnostic, EpochHistory, GenerationEpoch, Outcome, Severity},
        runtime::Runtime,
        state::State,
    },
    bindings::Invocation,
    execution::{Command, CommandKind, ExecutionError, ExecutionResult},
    products::ProductLedger,
    recipe::{random::Streams, Configuration, Stage},
    sequence::StageKind,
};
use std::{cell::RefCell, io, rc::Rc};

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub seed: String,
    pub seed_scope: String,
    pub physical_seed: i32,
    pub epochs: Vec<Epoch>,
}
pub trait Observer {
    fn validate(&mut self, state: &State) -> ExecutionResult<()>;
    fn process(
        &mut self,
        _state: &State,
        _id: &str,
        _path: &[String],
        _parameters: &crate::parameters::Values,
    ) -> ExecutionResult<()> {
        Ok(())
    }
    fn cancelled(&self) -> ExecutionResult<bool> {
        Ok(false)
    }
    fn progress(
        &mut self,
        _path: &[String],
        _fraction: f64,
        _message: &str,
    ) -> ExecutionResult<()> {
        Ok(())
    }
    fn diagnostic(&mut self, _diagnostic: &Diagnostic) -> ExecutionResult<()> {
        Ok(())
    }
}
pub enum Event {
    Process,
    Skipped,
    Epoch { ancestry: Vec<GenerationEpoch> },
    Finished,
}
pub struct Run<'a> {
    configuration: &'a Configuration,
    registry: &'a Registry,
    stages: Vec<Stage<'a>>,
    settings: Settings,
    next: usize,
    trace_registry: bool,
    pub products: ProductLedger,
    parents: Rc<RefCell<Vec<Vec<Cause>>>>,
}
impl<'a> Run<'a> {
    pub(crate) fn town_preview(&self) -> Option<crate::atlas::preview::town::Stage> {
        let previous = self
            .stages
            .get(self.next.checked_sub(1)?)?
            .context
            .path
            .last()?;
        let next = self.stages.get(self.next)?.context.path.last()?;
        crate::atlas::preview::town::between(previous, next)
    }
    pub fn new(
        configuration: &'a Configuration,
        registry: &'a Registry,
        settings: Settings,
        products: ProductLedger,
    ) -> ExecutionResult<Self> {
        // The recipe is the schedule: its calls run in the order it holds them.
        let stages = configuration
            .stages()
            .map_err(|error| ExecutionError::Failed(format!("{error:?}")))?;
        for stage in &stages {
            if let StageKind::Process(call) = stage.kind {
                registry.specification(call)?;
            }
        }
        let trace_registry = std::env::var_os("ATLAS_TRACE_PROCESS_REGISTRY").is_some();
        if trace_registry {
            registry.trace_inventory();
        }
        Ok(Self {
            configuration,
            registry,
            stages,
            settings,
            next: 0,
            trace_registry,
            products,
            parents: Rc::default(),
        })
    }
    /// Hosts yield and serialize an epoch observation before calling again.
    pub fn advance(
        &mut self,
        runtime: &mut Runtime,
        observer: &mut impl Observer,
    ) -> ExecutionResult<Event> {
        if observer.cancelled()? {
            return Err(ExecutionError::Failed(
                "generation_cancelled: Generation was cancelled".into(),
            ));
        }
        let Some(stage) = self.stages.get(self.next) else {
            observer.progress(&["finalize".into()], 0.99, "Validating completed geography")?;
            observer.validate(runtime.executor.state())?;
            return Ok(Event::Finished);
        };
        let stage = Stage {
            kind: match stage.kind {
                StageKind::Process(call) => StageKind::Process(call),
                StageKind::EpochStart(reset) => StageKind::EpochStart(reset),
                StageKind::EpochEnd => StageKind::EpochEnd,
            },
            context: stage.context.clone(),
        };
        let event = match &stage.kind {
            StageKind::EpochStart(reset) => {
                let parents = self.parents.clone();
                runtime.executor.run(&Command::new(
                    "history.begin-epoch",
                    CommandKind::Event,
                    vec![],
                    move |state: &mut State, _| {
                        parents.borrow_mut().push(std::mem::take(&mut state.causes));
                        Ok(())
                    },
                ))?;
                self.products.enter_epoch(&stage.context.path.join("/"));
                for fact in *reset {
                    self.products.invalidate(fact, "epoch reset");
                }
                Event::Process
            }
            StageKind::EpochEnd => {
                let ancestry = ancestry(&stage);
                let history = EpochHistory {
                    path: stage.context.path.clone(),
                    ancestry: ancestry.clone(),
                    causes: Vec::new(),
                };
                let parents = self.parents.clone();
                runtime.executor.run(&Command::new(
                    "history.complete-epoch",
                    CommandKind::Event,
                    vec![],
                    move |state: &mut State, _| {
                        let mut history = history.clone();
                        history.causes = std::mem::take(&mut state.causes);
                        state.history.push(history);
                        state.causes = parents
                            .borrow_mut()
                            .pop()
                            .ok_or_else(|| io::Error::other("Epoch ancestry is unbalanced"))?;
                        Ok(())
                    },
                ))?;
                self.products.enter_epoch(&stage.context.path.join("/"));
                observer.validate(runtime.executor.state())?;
                Event::Epoch { ancestry }
            }
            StageKind::Process(call) => self.process(runtime, observer, &stage, call)?,
        };
        self.next += 1;
        if observer.cancelled()? {
            return Err(ExecutionError::Failed(
                "generation_cancelled: Generation was cancelled".into(),
            ));
        }
        Ok(event)
    }
    fn process(
        &mut self,
        runtime: &mut Runtime,
        observer: &mut impl Observer,
        stage: &Stage<'_>,
        call: &crate::recipe::Invocation,
    ) -> ExecutionResult<Event> {
        let specification = self.registry.specification(call)?;
        let site = runtime.executor.state().field().process_site();
        if !call.enabled(&stage.context) || !specification.active(site, stage)? {
            observer.progress(
                &stage.context.path,
                (self.next + 1) as f64 / self.stages.len() as f64 * 0.98,
                &format!("Skipped {}", call.process),
            )?;
            return Ok(Event::Skipped);
        }
        let contract = &specification.contract;
        let missing = self.products.missing(contract);
        if !missing.is_empty() {
            for resource in missing {
                record(
                    runtime,
                    observer,
                    Diagnostic {
                        code: "stale_fact".into(),
                        message: format!(
                            "Skipped {}: requires {resource}, which no selected step has written.",
                            contract.id
                        ),
                        severity: Severity::Warning,
                        invocation: stage.context.path.join("/"),
                        resource: Some(resource.into()),
                        process: contract.id.clone(),
                        epochs: ancestry(stage),
                        outcome: Outcome::Skipped,
                    },
                )?;
            }
            observer.progress(
                &stage.context.path,
                (self.next + 1) as f64 / self.stages.len() as f64 * 0.98,
                &format!("Skipped {}", contract.id),
            )?;
            return Ok(Event::Skipped);
        }
        let parameters = self.configuration.invocation_parameters(
            &specification.parameters,
            call,
            &stage.context,
        )?;
        self.products
            .check_providers(contract)
            .map_err(|error| ExecutionError::Failed(format!("{error:?}")))?;
        let state = runtime.executor.state();
        let physical = ContextSource {
            epochs: &self.settings.epochs,
            scale: state.field().scale(),
            initialized: state.field().ground().support_initialized(),
        }
        .bind(
            self.settings.physical_seed,
            0,
            &state.physical.settings.profile,
            &stage.context,
        )
        .map_err(|error| ExecutionError::Failed(format!("{error:?}")))?;
        runtime.executor.set_invocation(Invocation {
            world_seed: self.settings.physical_seed,
            epoch_index: physical.epoch.map_or(-1, |epoch| epoch as i32),
            step_salt: 0,
            epoch_duration: stage.context.duration(),
            exposure: physical.context.span,
        });
        let input = Input {
            parameters,
            physical,
            epochs: ancestry(stage),
            epoch_indices: stage.context.epoch_indices.clone(),
            site,
            random: Rc::new(RefCell::new(Streams::new(
                &self.settings.seed,
                &self.settings.seed_scope,
                &stage.context,
            ))),
        };
        let fraction = self.next as f64 / self.stages.len() as f64 * 0.98;
        observer.progress(
            &stage.context.path,
            fraction,
            &format!("Starting {}", contract.id),
        )?;
        let applied = (|| -> ExecutionResult<()> {
            self.registry.execute(call, runtime, &input)?;
            if !specification.workspace_only {
                // A step that writes the finished map may have written over what the map's
                // author supplied; the authored surface is laid back on it.
                runtime.executor.run(&Command::new(
                    "atlas.compose-authored-surface",
                    CommandKind::Event,
                    vec![],
                    |state: &mut State, _| state.compose_authored_surface(),
                ))?;
                observer.validate(runtime.executor.state())?;
            }
            self.products
                .commit(contract, &stage.context.path.join("/"))
                .map_err(|error| ExecutionError::Failed(format!("{error:?}")))
        })();
        if let Err(error) = applied {
            if observer.cancelled()? {
                return Err(ExecutionError::Failed(
                    "generation_cancelled: Generation was cancelled".into(),
                ));
            }
            record(
                runtime,
                observer,
                Diagnostic {
                    code: "process_failed".into(),
                    message: match &error {
                        ExecutionError::Failed(message) => message.clone(),
                        _ => format!("{error:?}"),
                    },
                    severity: Severity::Error,
                    invocation: stage.context.path.join("/"),
                    resource: None,
                    process: contract.id.clone(),
                    epochs: ancestry(stage),
                    outcome: Outcome::Failed,
                },
            )?;
            return Err(error);
        }
        observer.process(
            runtime.executor.state(),
            &contract.id,
            &stage.context.path,
            &input.parameters,
        )?;
        // Where the people stand after the step, when the environment asks for it.
        crate::atlas::regional::city::trace_footprint(runtime.executor.state(), &contract.id)?;
        crate::atlas::regional::city::trace_people(runtime.executor.state(), &contract.id)?;
        if self.trace_registry {
            let selected = specification.strategy(site, stage)?;
            let trace = |strategy: Option<super::Selected>| {
                eprintln!(
                    "{}",
                    serde_json::json!({
                        "event": "generation.registry.invoked", "id": contract.id,
                        "category": specification.category.name(),
                        "path": stage.context.path, "mapType": format!("{:?}", site.map_type),
                        "cellMetres": site.cell_metres, "duration": stage.context.duration(),
                        "strategy": strategy.map(|s| s.name),
                        "effectTime": strategy.map(|s| format!("{:?}", s.time)),
                    })
                )
            };
            if selected.is_empty() {
                trace(None);
            }
            for strategy in selected {
                trace(Some(strategy));
            }
        }
        observer.progress(
            &stage.context.path,
            (self.next + 1) as f64 / self.stages.len() as f64 * 0.98,
            &format!("Completed {}", contract.id),
        )?;
        Ok(Event::Process)
    }
}
fn record(
    runtime: &mut Runtime,
    observer: &mut impl Observer,
    diagnostic: Diagnostic,
) -> ExecutionResult<()> {
    let entry = diagnostic.clone();
    runtime.executor.run(&Command::new(
        "history.process-diagnostic",
        CommandKind::Event,
        vec![],
        move |state: &mut State, _| {
            state.diagnostics.push(entry.clone());
            Ok(())
        },
    ))?;
    observer.diagnostic(&diagnostic)
}
fn ancestry(stage: &Stage<'_>) -> Vec<GenerationEpoch> {
    stage
        .context
        .epochs
        .iter()
        .map(|epoch| GenerationEpoch {
            id: epoch.id.clone(),
            duration: epoch.duration,
            parent_epoch: epoch.parent_epoch.clone(),
            variables: epoch.variables.clone(),
        })
        .collect()
}
