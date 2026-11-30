//! Bind captured map inputs to the existing owner graph on either local execution host.
mod publication;
mod region;
use super::{
    assembly,
    context::Epoch,
    dispatch::run::Settings,
    features::{Context, Selection},
    initial, people, physical, regional,
    state::{PeopleRecords, Records, Services, State},
    validation::SurfaceRules,
    workflow::{Generation, Prepared},
    workspace, world,
};
use crate::{
    execution::ExecutionResult, field::landmarks::magic::Source,
    magic::workspace::Configuration as MagicConfiguration, recipe::Configuration,
    storage::SharedCache,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    rc::Rc,
};

/// Canonical records and naming stay host/application capabilities; no numerical callbacks.
pub struct Domain {
    pub records: Records,
    pub people: PeopleRecords,
    pub services: Services,
    pub original: world::Sources,
    // hpc-exempt: located area identities, not cell storage.
    pub area_spaces: BTreeMap<atlas_map::Id, atlas_map::Id>,
    pub magic_sources: Vec<Source>,
    pub drainage: Option<crate::water::captured::DrainageNetwork>,
}
/// Active publication declarations already resolved by the shared domain application.
pub struct Products {
    // hpc-exempt: published channel and layer identities.
    pub fields: BTreeSet<String>,
    pub crossed_features: BTreeSet<atlas_map::Id>,
}
pub struct Run {
    pub configuration: Configuration,
    pub experiment: Option<super::dispatch::experiment::Experiment>,
    pub settings: Settings,
    pub selection: Selection,
    pub domains: Vec<String>,
    pub naming_era: String,
    pub magic: MagicConfiguration,
    pub products: Products,
    pub surface_rules: SurfaceRules,
    pub interfaces: super::validation::interfaces::Rules,
    pub progress: regional::work::Progress,
}
/// Regional captured geometry remains pinned; the run creates its own ground and coast.
pub struct Region {
    pub parent_span: f64,
    pub rivers: Option<Rc<crate::water::captured::DrainageNetwork>>,
    pub last_era: Option<String>,
}
struct Binding {
    inherited: bool,
    captured: initial::Captured,
    cache: SharedCache,
}
/// The same construction is used for native and WASM. Host I/O has already opened local
/// captured resources, and the returned generator owns everything required for this run.
pub fn prepare(
    construction: workspace::Construction<'_, initial::Source<'_>>,
    domain: Domain,
    run: Run,
    region: Option<Region>,
) -> ExecutionResult<Generation> {
    let scope = construction.frame.scope.clone();
    scope.validate_ancestry()?;
    construction
        .parameters
        .validate()
        .map_err(io::Error::other)?;
    let cache = construction.cache.clone();
    let prepared = workspace::prepare(construction)?;
    let binding = Binding {
        cache,
        inherited: prepared.workspace.inherited,
        captured: prepared.captured,
    };
    let mut state = State::new(
        scope,
        prepared.workspace.physical,
        domain.records,
        domain.people,
        domain.services,
    )?;
    state.drainage = domain.drainage;
    let context = Context {
        selection: &run.selection,
    };
    let publication = Rc::new(publication::create(
        &state,
        &context,
        run.products,
        region.as_ref(),
    )?);
    let operations = owners(
        &state,
        &binding,
        OwnerInputs {
            seed: run.settings.physical_seed,
            epochs: &run.settings.epochs,
            domain_sources: domain.original,
            domains: run.domains,
            naming_era: run.naming_era,
            progress: run.progress,
            publication,
            context: &context,
            region,
        },
    )?;
    Generation::new(
        Prepared {
            state,
            operations,
            configuration: run.configuration,
            settings: run.settings,
            facts: binding.captured.facts,
            surface_rules: run.surface_rules,
            interfaces: run.interfaces,
        },
        &context,
        run.experiment,
    )
}
struct OwnerInputs<'a, 'c> {
    seed: i32,
    epochs: &'a [Epoch],
    domain_sources: world::Sources,
    domains: Vec<String>,
    naming_era: String,
    progress: regional::work::Progress,
    publication: Rc<people::Publication>,
    context: &'a Context<'c>,
    region: Option<Region>,
}
fn owners(
    state: &State,
    binding: &Binding,
    input: OwnerInputs<'_, '_>,
) -> ExecutionResult<assembly::Inputs> {
    let inherited_channels = binding
        .captured
        .inputs
        .surface
        .channels
        .keys()
        .chain(binding.captured.inputs.parent.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    let region = input
        .region
        .as_ref()
        .map(|region| region::create(state, binding, &input, region))
        .transpose()?;
    Ok(assembly::Inputs {
        physical: physical::Options {
            passes: 1.0,
            refined: region.is_some(),
            open_boundary: binding.inherited || state.field().mesh().open_boundary(),
            inherited_landforms: inherited_channels.contains("LandformCodes"),
        },
        world: Rc::new(world::Inputs {
            domains: input.domains,
            naming_era: input.naming_era,
            selection: input.context.selection.clone(),
            inherited_channels,
            publication: input.publication,
            original: input.domain_sources,
            progress: input.progress,
        }),
        captured: binding.captured.inputs.clone(),
        cache: binding.cache.clone(),
        regional: region,
    })
}
