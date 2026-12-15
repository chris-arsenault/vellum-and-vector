//! Bulk product operations. Python selects the owners and strategies while packed
//! products, spatial indexes and revision keys stay with this candidate.
use super::*;
use crate::{geology::LocalScale, processes::ProcessSettings};
use atlas_map::Id;
use std::collections::BTreeMap;

pub type Settings = BTreeMap<ProcessId, ProcessSettings>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inputs<'a> {
    pub seed: i32,
    pub area: Id,
    pub through: usize,
    pub district: bool,
    pub adopted_region: bool,
    pub local: Option<&'static str>,
    pub parent: Option<BTreeMap<ProcessId, Id>>,
    pub instructions: BTreeMap<ProcessId, Id>,
    pub processes: &'a Settings,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub operations: Vec<Operation>,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Operation {
    Inherit {
        owner: ProcessId,
    },
    Withdraw {
        owner: ProcessId,
    },
    Run {
        owner: ProcessId,
        origin: Box<Origin>,
        reads: Vec<ProcessId>,
        controls: Value,
        worked_ground: bool,
        load_geology: bool,
    },
}

pub type Planner = fn(Inputs<'_>) -> Result<Plan, String>;

impl Stage<'_> {
    fn process_inputs(
        &self,
        k: &dyn SpatialKernel,
        lineage: Lineage,
    ) -> Result<Inputs<'_>, String> {
        let mut keys = BTreeMap::new();
        for spec in ProcessId::after_geology() {
            let id = spec.entry.key;
            let settings = self.settings.processes.get(&id);
            let mut instructions = lineage.made(
                id.owner().as_bytes(),
                &serde_json::to_vec(&(
                    self.settings.scale,
                    self.settings.geography,
                    self.settings.local,
                    settings.and_then(|s| s.controls.as_ref()),
                ))
                .map_err(|e| e.to_string())?,
            );
            let declarations: Vec<_> = self
                .settings
                .instructions
                .declarations
                .iter()
                .filter(|d| d.outcome.owner() == id)
                .collect();
            if !declarations.is_empty() {
                let bytes = serde_json::to_vec(&declarations).map_err(|e| e.to_string())?;
                instructions = atlas_map::Id::v5(instructions, &bytes);
            }
            keys.insert(id, instructions);
        }
        let s = self.settings;
        Ok(Inputs {
            seed: s.seed,
            area: lineage.area,
            district: self.captured_district(k)?,
            through: s.through,
            adopted_region: s.instructions.adopted_region,
            processes: &s.processes,
            instructions: keys,
            local: s.local.map(|kind| match kind {
                LocalScale::City => "city",
                LocalScale::Street { .. } => "street",
                LocalScale::Ground { .. } => "ground",
            }),
            parent: self.parent.map(|parent| {
                ProcessId::ALL
                    .iter()
                    .filter_map(|&p| parent.revision_id(p).map(|id| (p, id)))
                    .collect()
            }),
        })
    }

    /// Determine which post-geology processes will execute during [`Self::generate_processes`]
    /// without faulting in existing product packs, so the host can lazily load only those
    /// processes' declared `parent_read` slices from the immediate parent.
    pub fn dirty_process_owners(
        &self,
        k: &dyn SpatialKernel,
        current: &Geology,
        planner: Planner,
    ) -> Result<Vec<ProcessId>, String> {
        let lineage = Lineage::of_world(self.settings.seed).refined(
            &serde_json::to_vec(&(self.frame, self.footprint)).map_err(|e| e.to_string())?,
        );
        let plan = planner(self.process_inputs(k, lineage)?)?;
        let mut changed = std::collections::BTreeSet::new();
        let mut dirty = Vec::new();
        for operation in plan.operations {
            match operation {
                Operation::Inherit { owner } => {
                    if self.parent.and_then(|p| p.revision_id(owner)) != current.revision_id(owner)
                    {
                        changed.insert(owner);
                    }
                }
                Operation::Withdraw { owner } => {
                    if current.has_product(owner) {
                        changed.insert(owner);
                    }
                }
                Operation::Run {
                    owner: id,
                    origin,
                    reads,
                    worked_ground,
                    ..
                } => {
                    if reads.iter().any(|r| changed.contains(r))
                        || (worked_ground
                            && crate::processes::PROCESSES
                                .iter()
                                .take_while(|p| p.entry.key < id)
                                .any(|p| p.earthworks && changed.contains(&p.entry.key)))
                    {
                        changed.insert(id);
                        dirty.push(id);
                        continue;
                    }
                    let mut expected_inputs = origin.inputs;
                    if !worked_ground {
                        expected_inputs
                            .extend(reads.iter().filter_map(|&r| current.revision_id(r)));
                    }
                    let clean = current.origin_of(id).is_some_and(|o| {
                        o.strategy == origin.strategy
                            && o.seed == origin.seed
                            && o.instructions == origin.instructions
                            && if worked_ground {
                                let elev_ok = current
                                    .revision_id(ProcessId::Elevation)
                                    .is_some_and(|eid| o.inputs.contains(&eid))
                                    || (current
                                        .origin_of(ProcessId::Elevation)
                                        .is_none_or(|eo| eo.base.is_none())
                                        && crate::processes::PROCESSES
                                            .iter()
                                            .take_while(|p| p.entry.key < id)
                                            .any(|p| {
                                                p.earthworks && current.has_product(p.entry.key)
                                            }));
                                elev_ok
                                    && o.inputs.starts_with(&expected_inputs)
                                    && reads.iter().filter(|&&r| r != ProcessId::Elevation).all(
                                        |&r| {
                                            current
                                                .revision_id(r)
                                                .is_some_and(|rid| o.inputs.contains(&rid))
                                        },
                                    )
                            } else {
                                o.inputs == expected_inputs
                            }
                    });
                    if !clean {
                        changed.insert(id);
                        dirty.push(id);
                    }
                }
            }
        }
        Ok(dirty)
    }

    pub fn generate_processes(
        &self,
        k: &dyn SpatialKernel,
        candidate: &mut Candidate<Product>,
        planner: Planner,
    ) -> Result<(), String> {
        let lineage = Lineage::of_world(self.settings.seed).refined(
            &serde_json::to_vec(&(self.frame, self.footprint)).map_err(|e| e.to_string())?,
        );
        let mut run = CandidateInputs {
            lineage,
            climate: None,
            ecology: None,
        };
        let mut effective_height = None;
        let plan = planner(self.process_inputs(k, lineage)?)?;
        let mut settings = self.settings.clone();
        for operation in plan.operations {
            let (id, mut origin, reads, controls, worked_ground, load_geology) = match operation {
                Operation::Inherit { owner } => {
                    if let Some(parent) = self.parent {
                        inherit_parent_product(parent, candidate, owner)?;
                    }
                    continue;
                }
                Operation::Withdraw { owner } => {
                    candidate.withdraw(owner);
                    continue;
                }
                Operation::Run {
                    owner,
                    origin,
                    reads,
                    controls,
                    worked_ground,
                    load_geology,
                } => (owner, *origin, reads, controls, worked_ground, load_geology),
            };
            if id.is_geology()
                || origin.owner != id.owner()
                || origin.producer != id.owner()
                || reads != id.item().reads
            {
                return Err(format!("Invalid process batch for {id}"));
            }
            if worked_ground {
                effective_height = ensure_effective_height(k, &mut candidate.checkpoint, id)?;
            }
            // Resolve each input against the newly installed upstream revisions, never
            // against a stale snapshot taken before the batch.
            origin.inputs.extend(reads.into_iter().filter_map(|owner| {
                match (owner, effective_height) {
                    (ProcessId::Elevation, Some(revision)) => Some(revision),
                    _ => candidate.checkpoint.revision_id(owner),
                }
            }));
            if candidate.checkpoint.origin_of(id).is_some_and(|o| {
                o.strategy == origin.strategy
                    && o.seed == origin.seed
                    && o.instructions == origin.instructions
                    && o.inputs == origin.inputs
            }) {
                continue;
            }
            candidate.checkpoint.ensure_reads_for(id)?;
            if load_geology {
                candidate.checkpoint.ensure_geology_loaded()?;
            }
            settings.processes.entry(id).or_default().controls = Some(controls);
            let stage = Stage {
                settings: &settings,
                ..*self
            };
            let outcome = stage
                .produce_outcome(k, &candidate.checkpoint, id, origin.seed, &mut run)
                .map_err(|e| format!("{} ({}): {e}", id.item().entry.name, origin.strategy))?;
            origin.notices = outcome_notices(&outcome);
            candidate.install(
                vec![Revision::create(
                    origin,
                    Product::Geography(Arc::new(outcome)),
                )?],
                |_| Ok(()),
            )?;
        }
        Ok(())
    }
}
