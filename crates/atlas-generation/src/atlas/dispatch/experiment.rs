//! Native callers can narrow or tune the prepared recipe through the same registry.
use super::{Category, Registry, Specification};
use crate::{
    execution::{ExecutionError, ExecutionResult},
    processes::strategies::Site,
    recipe::{Configuration, Sequence, Stage},
    sequence::{SequenceNode, StageKind},
};
use serde::{Deserialize, Serialize};
// hpc-exempt: recipe occurrences and selectors, not numerical state.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub process: String,
    pub invocation: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub target: Target,
    pub parameter: String,
    pub value: f64,
}

#[derive(Default)]
pub struct Experiment {
    /// None runs the whole recipe. Some restricts it to explicit targets and setup.
    pub only: Option<Vec<Target>>,
    pub changes: Vec<Change>,
}

impl Target {
    fn matches(&self, process: &str, path: &str) -> bool {
        self.process == process && self.invocation.as_deref().is_none_or(|id| id == path)
    }

    pub fn observes(&self, process: &str, path: &[String]) -> bool {
        self.matches(process, &path.join("/"))
    }
}

pub fn supported(specification: &Specification) -> bool {
    matches!(
        specification.category,
        Category::Process(_) | Category::Publication
    )
}

fn eligible(
    specification: &Specification,
    site: Site,
    stage: &Stage<'_>,
    change: &Change,
) -> ExecutionResult<bool> {
    let Some(control) = specification
        .numeric
        .iter()
        .find(|c| c.name == change.parameter)
    else {
        return Err(ExecutionError::Failed(format!(
            "{} has no numeric control {}",
            change.target.process, change.parameter
        )));
    };
    if !control.map_types.is_empty() && !control.map_types.contains(&site.map_type) {
        return Ok(false);
    }
    let strategies = specification.strategy(site, stage)?;
    Ok(control
        .strategy
        .is_none_or(|name| strategies.iter().any(|s| s.name == name)))
}

/// A call that does something on this map: its path, the call, what it is and its stage.
type Active<'a> = (
    String,
    &'a crate::recipe::Invocation,
    &'a Specification,
    &'a Stage<'a>,
);

/// The calls a restricted run keeps: the orchestrator's own steps, the targets, and
/// whatever produces a key a kept step declares it requires.
fn kept(active: &[Active<'_>], targets: &[Target], used: &mut BTreeSet<usize>) -> BTreeSet<String> {
    let mut selected = BTreeSet::new();
    for (path, call, specification, _) in active {
        if matches!(specification.category, Category::Orchestration) {
            selected.insert(path.clone());
        }
        if !supported(specification) {
            continue;
        }
        for (index, _) in targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.matches(&call.process, path))
        {
            used.insert(index);
            selected.insert(path.clone());
        }
    }
    loop {
        let needed: BTreeSet<&String> = active
            .iter()
            .filter(|(path, ..)| selected.contains(path))
            .flat_map(|(_, _, specification, _)| &specification.contract.requires)
            .collect();
        let before = selected.len();
        selected.extend(
            active
                .iter()
                .filter(|(_, _, specification, _)| {
                    specification
                        .contract
                        .produces
                        .iter()
                        .any(|key| needed.contains(key))
                })
                .map(|(path, ..)| path.clone()),
        );
        if selected.len() == before {
            return selected;
        }
    }
}

impl Experiment {
    pub(crate) fn apply(
        &self,
        configuration: &mut Configuration,
        registry: &Registry,
        site: Site,
    ) -> ExecutionResult<()> {
        if self.only.is_none() && self.changes.is_empty() {
            return Ok(());
        }
        let targets = self.only.as_deref().unwrap_or_default();
        if self.only.is_some() && targets.is_empty() {
            return Err(ExecutionError::Failed("Select at least one process".into()));
        }
        let mut used_targets = BTreeSet::new();
        let mut used_changes = BTreeSet::new();
        let mut changes = BTreeMap::<String, BTreeSet<usize>>::new(); // hpc-exempt: recipe overrides by invocation.
        let stages = configuration
            .stages()
            .map_err(|error| ExecutionError::Failed(format!("{error:?}")))?;
        // The calls that do something on this map, with what each is.
        let mut active = Vec::new();
        for stage in &stages {
            let StageKind::Process(call) = stage.kind else {
                continue;
            };
            let specification = registry.specification(call)?;
            if call.enabled(&stage.context) && specification.active(site, stage)? {
                active.push((stage.context.path.join("/"), call, specification, stage));
            }
        }
        let selected = kept(&active, targets, &mut used_targets);
        for (path, call, specification, stage) in &active {
            if self.only.is_some() && !selected.contains(path) {
                continue;
            }
            for (index, change) in self
                .changes
                .iter()
                .enumerate()
                .filter(|(_, c)| c.target.matches(&call.process, path))
            {
                if eligible(specification, site, stage, change)? {
                    used_changes.insert(index);
                    changes.entry(path.clone()).or_default().insert(index);
                }
            }
        }
        drop(active);
        drop(stages);
        if let Some((_, target)) = targets
            .iter()
            .enumerate()
            .find(|(index, _)| !used_targets.contains(index))
        {
            return Err(unavailable("process", target, ""));
        }
        if let Some((_, change)) = self
            .changes
            .iter()
            .enumerate()
            .find(|(index, _)| !used_changes.contains(index))
        {
            return Err(unavailable(
                "numeric control",
                &change.target,
                &change.parameter,
            ));
        }
        self.edit(&mut configuration.sequence, "", &selected, &changes);
        Ok(())
    }

    fn edit(
        &self,
        sequence: &mut Sequence,
        prefix: &str,
        selected: &BTreeSet<String>,
        changes: &BTreeMap<String, BTreeSet<usize>>,
    ) {
        sequence.retain_mut(|node| match node {
            SequenceNode::Process { id, operation } => {
                let path = format!("{prefix}{id}");
                if self.only.is_some() && !selected.contains(&path) {
                    return false;
                }
                for &index in changes.get(&path).into_iter().flatten() {
                    let change = &self.changes[index];
                    operation
                        .parameters
                        .insert(change.parameter.clone(), change.value.into());
                }
                true
            }
            SequenceNode::Epochs { id, body, .. } => {
                self.edit(body, &format!("{prefix}{id}/"), selected, changes);
                self.only.is_none() || !body.is_empty()
            }
        });
    }
}

fn unavailable(kind: &str, target: &Target, parameter: &str) -> ExecutionError {
    ExecutionError::Failed(
        format!(
            "No applicable registered {kind} for {} {} {}",
            target.process,
            target.invocation.as_deref().unwrap_or_default(),
            parameter
        )
        .trim_end()
        .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parameters::Values, processes::strategies::MapType, recipe::Invocation};

    fn recipe(process: &str) -> Configuration {
        Configuration {
            id: "example".into(),
            version: 1,
            parameters: Values::new(),
            inputs: Values::new(),
            sequence: vec![SequenceNode::Process {
                id: format!("round-1/{process}"),
                operation: Invocation {
                    process: process.into(),
                    version: "1".into(),
                    feature: None,
                    parameters: Values::new(),
                    when: None,
                },
            }],
        }
    }

    fn catalogue() -> Registry {
        super::super::registration::sittings(true).unwrap()
    }

    fn site(map_type: MapType) -> Site {
        Site {
            map_type,
            cell_metres: 100.,
        }
    }

    #[test]
    fn street_recipe_selects_the_local_algorithms_and_a_publication_reader() {
        let catalogue = catalogue();
        for (id, expected) in [
            ("town.movement", "local-circulation"),
            ("town.land-competition", "parcel-claims"),
            ("town.construction", "premises"),
            ("town.cultivation", "local-holdings"),
            ("town.livelihood", "premise-viability"),
            ("town.collective-investment", "local-commons-and-works"),
            ("real-scale.crossings", "crossing-realization"),
            ("real-scale.trails", "local-footpaths"),
            ("real-scale.settlement", ""),
        ] {
            let configuration = recipe(id);
            let stage = configuration.stages().unwrap().remove(0);
            let StageKind::Process(call) = stage.kind else {
                unreachable!()
            };
            let spec = catalogue.specification(call).unwrap();
            if id == "real-scale.settlement" {
                assert!(matches!(spec.category, Category::Publication));
            } else {
                let strategies = spec.strategy(site(MapType::Street), &stage).unwrap();
                assert!(matches!(spec.category, Category::Process(_)));
                assert_eq!(
                    strategies.iter().map(|row| row.name).collect::<Vec<_>>(),
                    [expected]
                );
            }
            if id.starts_with("real-scale.") {
                assert!(!spec.workspace_only, "{id} writes map geography");
            }
        }
    }

    #[test]
    fn control_defaults_and_overrides_use_the_normal_resolver() {
        let mut configuration = recipe("human.land.gather");
        let catalogue = catalogue();
        let resolved = |configuration: &Configuration| {
            let stage = configuration.stages().unwrap().remove(0);
            let StageKind::Process(call) = stage.kind else {
                panic!("expected process")
            };
            configuration
                .invocation_parameters(
                    &catalogue.specification(call).unwrap().parameters,
                    call,
                    &stage.context,
                )
                .unwrap()
        };
        assert_eq!(resolved(&configuration)["wallPremium"], 0.2);
        let experiment = Experiment {
            only: None,
            changes: vec![Change {
                target: Target {
                    process: "human.land.gather".into(),
                    invocation: Some("round-1/human.land.gather".into()),
                },
                parameter: "wallPremium".into(),
                value: 4.,
            }],
        };
        assert!(experiment
            .apply(&mut configuration, &catalogue, site(MapType::Region))
            .is_err());
        experiment
            .apply(&mut configuration, &catalogue, site(MapType::City))
            .unwrap();
        let values = resolved(&configuration);
        assert_eq!(values["wallPremium"], 4.);
        assert_eq!(values["groundThrift"], 0.1);
    }

    #[test]
    fn the_orchestrators_own_steps_cannot_be_selected_as_experiment_targets() {
        let target = Target {
            process: "refinement.round".into(),
            invocation: None,
        };
        let mut configuration = recipe(&target.process);
        let experiment = Experiment {
            only: Some(vec![target]),
            changes: Vec::new(),
        };
        assert!(experiment
            .apply(&mut configuration, &catalogue(), site(MapType::Region))
            .is_err());
    }

    #[test]
    fn a_restricted_run_keeps_the_orchestrators_steps_and_what_its_target_requires() {
        use crate::atlas::features::{Catalogue, Context, Selected, Selection};
        let selection: Selection = Catalogue::default()
            .features
            .iter()
            .map(|feature| {
                let chosen = Selected {
                    enabled: true,
                    ..Default::default()
                };
                (feature.id.to_owned(), chosen)
            })
            .collect();
        let registry = catalogue();
        // In: a City's whole sequence, and one step of the town asked for.
        let mut configuration = Configuration {
            sequence: crate::atlas::regional::sequence::city(
                &registry,
                &Context {
                    selection: &selection,
                },
            ),
            ..recipe("unused")
        };
        Experiment {
            only: Some(vec![Target {
                process: "town.districts".into(),
                invocation: None,
            }]),
            changes: Vec::new(),
        }
        .apply(&mut configuration, &registry, site(MapType::City))
        .unwrap();
        let kept: BTreeSet<String> = configuration
            .stages()
            .unwrap()
            .iter()
            .filter_map(|stage| match stage.kind {
                StageKind::Process(call) => Some(call.process.clone()),
                _ => None,
            })
            .collect();
        // Out: that step, the step that gives the settlement the order it requires, and
        // the orchestrator's own steps; no other process and no publication.
        for step in [
            "town.districts",
            "town.initialize",
            "atlas.initialize",
            "refinement.begin",
            "refinement.turn",
            "human.land.open",
            "human.land.close",
        ] {
            assert!(kept.contains(step), "{step} is kept");
        }
        for step in ["human.land.feed", "town.movement", "atlas.features"] {
            assert!(!kept.contains(step), "{step} is dropped");
        }
    }

    #[test]
    fn observation_matches_the_selected_invocation_and_no_other_pass() {
        let target = Target {
            process: "human.land.gather".into(),
            invocation: Some("round-1/pass-2/human.land.gather".into()),
        };
        assert!(target.observes(
            "human.land.gather",
            &["round-1/pass-2/human.land.gather".into()],
        ));
        assert!(!target.observes(
            "human.land.gather",
            &["round-1/pass-3/human.land.gather".into()],
        ));
    }
}
