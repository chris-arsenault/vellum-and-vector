//! The registry of a map's steps. A step is a process, a publication or a step of the
//! orchestrator's own; its specification says what it is and where it sits in a sequence,
//! and a sequence names stages and loops.
pub mod experiment;
mod metadata;
pub mod preflight;
mod publication;
pub mod registration;
pub mod run;
use super::{
    context::BoundPhysicalContext, history::GenerationEpoch, runtime::Runtime, state::State,
};
use crate::{
    execution::{Command, CommandKind, ExecutionError, ExecutionResult},
    parameters::{Definitions, Values},
    processes::strategies::{Contract, EffectTime, Site, Source, Strategy, Timing},
    products::ProductContract,
    recipe::{self, random::Streams, Sequence},
    sequence::SequenceNode,
};
pub use metadata::{Applicability, Category, Selected, Sitting};
pub use publication::{Publication, Publish};
use std::{cell::RefCell, collections::BTreeMap, io, rc::Rc};

pub struct Input {
    pub parameters: Values,
    pub physical: BoundPhysicalContext,
    pub epochs: Vec<GenerationEpoch>,
    pub epoch_indices: Vec<usize>,
    pub random: Rc<RefCell<Streams>>,
    pub site: Site,
}
impl Input {
    pub fn number(&self, key: &str) -> io::Result<f64> {
        self.parameters
            .get(key)
            .and_then(serde_json::Value::as_f64)
            .ok_or_else(|| io::Error::other(format!("Process requires numeric parameter {key}")))
    }
    pub fn flag(&self, key: &str) -> io::Result<bool> {
        self.parameters
            .get(key)
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(|| io::Error::other(format!("Process requires boolean parameter {key}")))
    }
    /// The clock the enclosing loop runs on.
    fn timing(&self) -> Timing {
        Timing::of(self.epochs.last().map(|epoch| epoch.duration))
    }
    /// The algorithm the call names, when it names one.
    fn named(&self) -> Option<&str> {
        self.parameters.get("strategy").and_then(|v| v.as_str())
    }
}

/// What a registered step is: its ledger keys, its settings, its kind and where it sits.
#[derive(Clone)]
pub struct Specification {
    pub contract: ProductContract,
    pub parameters: Definitions,
    pub numeric: &'static [crate::parameters::NumericParameter],
    pub workspace_only: bool,
    pub category: Category,
    pub sittings: Vec<Sitting>,
    /// The feature whose settings a map may set for this step.
    pub feature: Option<&'static str>,
}
impl Specification {
    fn new(
        id: &str,
        requires: &str,
        produces: &str,
        workspace_only: bool,
        category: Category,
    ) -> Self {
        Self {
            contract: ProductContract {
                id: id.into(),
                version: "1".into(),
                requires: requires.split_whitespace().map(str::to_owned).collect(),
                produces: produces.split_whitespace().map(str::to_owned).collect(),
                invalidates: Vec::new(),
            },
            parameters: Definitions::new(),
            numeric: &[],
            workspace_only,
            category,
            sittings: Vec::new(),
            feature: None,
        }
    }
    /// A phenomenon of the world, as its owner's contract declares it.
    fn process<A: Copy + 'static, I: Source + Copy + 'static, B: Source + Copy + 'static>(
        owner: Contract<A, I, B>,
        requires: &str,
        produces: &str,
    ) -> io::Result<Self> {
        owner.validate()?;
        let mut spec = Self::new(
            owner.id,
            requires,
            produces,
            true,
            Category::Process(Applicability::of(owner)),
        );
        spec.sittings = metadata::sittings(&owner)?;
        if owner.strategies.len() > 1 {
            let choices: Vec<_> = owner.strategies.iter().map(|s| s.name).collect();
            spec.parameters.insert(
                "strategy".into(),
                serde_json::from_value(
                    serde_json::json!({"type":"enum","required":false,"choices":choices}),
                )?,
            );
        }
        Ok(spec)
    }
    /// A step that writes the map from finished state.
    pub fn publication(id: &str, requires: &str, produces: &str, workspace_only: bool) -> Self {
        Self::new(
            id,
            requires,
            produces,
            workspace_only,
            Category::Publication,
        )
    }
    /// A step the orchestrator takes on the map itself. It computes no phenomenon.
    pub fn orchestration(id: &str, requires: &str, produces: &str, workspace_only: bool) -> Self {
        Self::new(
            id,
            requires,
            produces,
            workspace_only,
            Category::Orchestration,
        )
    }
    /// Sit in a stage of a map's sequence, at an order among the steps that sit there.
    pub fn at(mut self, stage: &'static str, order: i32) -> Self {
        self.sittings.push(Sitting {
            stage,
            order,
            strategy: None,
        });
        self
    }
    pub fn numeric(mut self, controls: &'static [crate::parameters::NumericParameter]) -> Self {
        self.numeric = controls;
        self.parameters.extend(
            controls
                .iter()
                .map(|control| (control.name.into(), control.definition())),
        );
        self
    }
    pub fn feature(mut self, feature: &'static str) -> Self {
        self.feature = Some(feature);
        self
    }
    /// The algorithms a process runs for one call of a sequence: those that apply at the
    /// site on the call's clock, or the one the call names.
    fn strategy(&self, site: Site, stage: &recipe::Stage<'_>) -> io::Result<Vec<Selected>> {
        let Category::Process(process) = &self.category else {
            return Ok(Vec::new());
        };
        let named = match &stage.kind {
            crate::sequence::StageKind::Process(call) => {
                call.parameters.get("strategy").and_then(|v| v.as_str())
            }
            _ => None,
        };
        let selected = process.chosen(site, Timing::of(stage.context.duration()), named);
        if selected
            .iter()
            .any(|strategy| strategy.time == EffectTime::SpatialIteration)
            && stage
                .context
                .epochs
                .iter()
                .any(|epoch| epoch.duration > 0.0)
        {
            return Err(io::Error::other(format!(
                "{} cannot run a spatial strategy in elapsed history",
                self.contract.id
            )));
        }
        Ok(selected)
    }
    /// Whether a call does anything on this map: a process with no algorithm here does not.
    pub(super) fn active(&self, site: Site, stage: &recipe::Stage<'_>) -> io::Result<bool> {
        Ok(!matches!(self.category, Category::Process(_))
            || !self.strategy(site, stage)?.is_empty())
    }
}

type Run = dyn Fn(&mut Runtime, &Input) -> ExecutionResult<()>;
/// What runs when a sequence calls a step.
pub struct Executable {
    run: Box<Run>,
    command: String,
}
impl Executable {
    /// A process: for each of the owner's algorithms that the call chooses, read its input
    /// from the map and the call and run the owner's command.
    fn process<
        P: 'static,
        A: Copy + 'static,
        I: Source + Copy + 'static,
        B: Source + Copy + 'static,
    >(
        owner: Contract<A, I, B>,
        command: Command<State, P>,
        bind: impl Fn(&State, &Input, Strategy<A, I, B>) -> ExecutionResult<P> + 'static,
    ) -> Self {
        Self {
            command: command.name().into(),
            run: Box::new(move |runtime, input| {
                for strategy in owner.chosen(input.site, input.timing(), input.named()) {
                    let value = bind(runtime.executor.state(), input, strategy)?;
                    runtime.executor.run_with_context(
                        &command,
                        &value,
                        Rc::new(input.physical.context),
                    )?;
                }
                Ok(())
            }),
        }
    }
    /// A publication or a step of the orchestrator's own: one command, with its input read
    /// from the map and the call.
    pub fn command<P: 'static>(
        command: Command<State, P>,
        bind: impl Fn(&State, &Input) -> ExecutionResult<P> + 'static,
    ) -> Self {
        Self {
            command: command.name().into(),
            run: Box::new(move |runtime, input| {
                let value = bind(runtime.executor.state(), input)?;
                runtime
                    .executor
                    .run_with_context(&command, &value, Rc::new(input.physical.context))
            }),
        }
    }
    /// A publication that reads the numerical field and writes geographic records only.
    pub fn publication(id: &str, publish: Publish) -> Self {
        let command = publication::command(id, publish);
        Self {
            command: id.into(),
            run: Box::new(move |runtime, input| runtime.executor.run_with(&command, input)),
        }
    }
    /// Making the map's workspace, which binds the owners' questions to the executor.
    pub fn setup(run: impl Fn(&mut Runtime, &Input) -> ExecutionResult<()> + 'static) -> Self {
        Self {
            command: "setup".into(),
            run: Box::new(run),
        }
    }
}
type Bind<C> = dyn Fn(&C) -> io::Result<Executable>;

/// One step of the one list: what it is, and how its executable is bound once the map's
/// owners exist. Preflight reads the first; execution binds the second.
pub struct Entry<C> {
    pub specification: Specification,
    bind: Box<Bind<C>>,
}
impl<C> Entry<C> {
    /// A publication or an orchestration step.
    pub fn new(
        specification: Specification,
        bind: impl Fn(&C) -> io::Result<Executable> + 'static,
    ) -> Self {
        Self {
            specification,
            bind: Box::new(bind),
        }
    }
    /// A process, named once by its owner's contract. `bind` gives the owner's command
    /// and how one call's input is read from the map and the call.
    pub fn process<P, A, I, B, F>(
        owner: Contract<A, I, B>,
        requires: &str,
        produces: &str,
        bind: impl Fn(&C) -> io::Result<(Command<State, P>, F)> + 'static,
    ) -> io::Result<Self>
    where
        P: 'static,
        A: Copy + 'static,
        I: Source + Copy + 'static,
        B: Source + Copy + 'static,
        F: Fn(&State, &Input, Strategy<A, I, B>) -> ExecutionResult<P> + 'static,
    {
        Ok(Self {
            specification: Specification::process(owner, requires, produces)?,
            bind: Box::new(move |owners| {
                let (command, input) = bind(owners)?;
                Ok(Executable::process(owner, command, input))
            }),
        })
    }
    /// The same step with its specification changed: its settings, feature or sittings.
    pub fn with(mut self, change: impl FnOnce(Specification) -> Specification) -> Self {
        self.specification = change(self.specification);
        self
    }
}

struct Step {
    specification: Specification,
    executable: Option<Executable>,
}
#[derive(Default)]
pub struct Registry {
    steps: BTreeMap<(String, String), Step>,
}
impl Registry {
    /// The steps as declared, before any map exists: what preflight and composition read.
    pub fn declared<C>(entries: Vec<Entry<C>>) -> io::Result<Self> {
        let mut registry = Self::default();
        for entry in entries {
            registry.insert(entry.specification, None)?;
        }
        Ok(registry)
    }
    /// The steps with their executables bound to a map's owners.
    pub fn bound<C>(entries: Vec<Entry<C>>, owners: &C) -> io::Result<Self> {
        let mut registry = Self::default();
        for entry in entries {
            let executable = (entry.bind)(owners)?;
            registry.insert(entry.specification, Some(executable))?;
        }
        Ok(registry)
    }
    fn insert(
        &mut self,
        specification: Specification,
        executable: Option<Executable>,
    ) -> io::Result<()> {
        let contract = &specification.contract;
        let key = (contract.id.clone(), contract.version.clone());
        if self.steps.contains_key(&key) {
            return Err(io::Error::other(format!(
                "Step {}@{} is already registered",
                key.0, key.1
            )));
        }
        self.steps.insert(
            key,
            Step {
                specification,
                executable,
            },
        );
        Ok(())
    }
    fn step(&self, call: &recipe::Invocation) -> ExecutionResult<&Step> {
        self.steps
            .get(&(call.process.clone(), call.version.clone()))
            .ok_or_else(|| {
                ExecutionError::Failed(format!("Unknown step {}@{}", call.process, call.version))
            })
    }
    pub fn specification(&self, call: &recipe::Invocation) -> ExecutionResult<&Specification> {
        Ok(&self.step(call)?.specification)
    }
    pub fn specifications(&self) -> impl Iterator<Item = &Specification> {
        self.steps.values().map(|step| &step.specification)
    }
    /// Every step that sits in `stage`, in order, as calls named under `occurrence`. A
    /// sequence is made of these and of loops.
    pub fn stage(&self, stage: &str, occurrence: &str, parameters: &Values) -> Sequence {
        let mut sitting: Vec<_> = self
            .specifications()
            .flat_map(|spec| {
                spec.sittings
                    .iter()
                    .filter(|sitting| sitting.stage == stage)
                    .map(move |sitting| (sitting.order, spec, sitting.strategy))
            })
            .collect();
        // hpc-exempt: a stage's handful of steps, ordered once when a recipe is composed.
        sitting.sort_by(|a, b| (a.0, &a.1.contract.id).cmp(&(b.0, &b.1.contract.id)));
        sitting
            .into_iter()
            .map(|(_, spec, strategy)| {
                let process = &spec.contract.id;
                let mut parameters: Values = parameters
                    .iter()
                    .filter(|(key, _)| spec.parameters.contains_key(*key))
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect();
                let mut id = format!("{occurrence}/{process}");
                if let Some(strategy) = strategy {
                    parameters.insert("strategy".into(), strategy.into());
                    id = format!("{id}/{strategy}");
                }
                SequenceNode::Process {
                    id: id.trim_start_matches('/').into(),
                    operation: recipe::Invocation {
                        process: process.clone(),
                        version: spec.contract.version.clone(),
                        feature: spec.feature.map(str::to_owned),
                        parameters,
                        when: None,
                    },
                }
            })
            .collect()
    }
    fn execute(
        &self,
        call: &recipe::Invocation,
        runtime: &mut Runtime,
        input: &Input,
    ) -> ExecutionResult<()> {
        let step = self.step(call)?;
        let Some(executable) = &step.executable else {
            return Err(ExecutionError::Failed(format!(
                "{} is declared and has no executable bound",
                call.process
            )));
        };
        runtime.executor.state().clear_queries();
        let field_start = runtime.executor.state().field().begin_process();
        let surface_start = runtime.executor.state().physical.surface.begin_process();
        let result = (executable.run)(runtime, input);
        runtime.executor.state().clear_queries();
        runtime
            .executor
            .state()
            .field()
            .release_process(field_start);
        runtime.executor.run(&Command::new(
            "atlas.release-process-scratch",
            CommandKind::Event,
            vec![],
            move |state: &mut State, _| {
                state.physical.surface.release_process(surface_start);
                Ok(())
            },
        ))?;
        result
    }
    fn trace_inventory(&self) {
        for step in self.steps.values() {
            let specification = &step.specification;
            eprintln!(
                "{}",
                serde_json::json!({
                    "event": "generation.registry.entry", "id": specification.contract.id,
                    "version": specification.contract.version,
                    "category": specification.category.name(),
                    "command": step.executable.as_ref().map(|e| e.command.as_str()),
                    "sittings": specification.sittings.iter()
                        .map(|s| serde_json::json!({"stage": s.stage, "order": s.order, "strategy": s.strategy}))
                        .collect::<Vec<_>>(),
                })
            );
        }
    }
}
