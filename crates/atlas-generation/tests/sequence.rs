use atlas_generation::atlas::dispatch::registration::sittings;
use atlas_generation::atlas::features::{Catalogue, Context, Selected, Selection};
use atlas_generation::{bindings::DurationBinding, sequence::*};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn epoch(id: &str, parent: Option<&str>) -> Epoch<bool> {
    Epoch {
        id: id.into(),
        duration: 20.0,
        parent_epoch: parent.map(str::to_owned),
        variables: true,
    }
}

#[test]
fn creator_configuration_binds_owned_settings_before_building_the_sequence() {
    use atlas_generation::atlas::{
        configuration::{self, Frame, Input, Settings},
        resolution::Profile,
    };
    use serde_json::json;
    let settings: Settings = serde_json::from_value(json!({
        "epochs": [{"id": "Present", "tectonics": 1, "hydrology": 1, "ice": 0,
            "coasts": 1, "temperature": 15, "seaLevel": 0}],
        "humanEras": [], "magicSystems": [], "confluences": []
    }))
    .unwrap();
    let mut input: Input = serde_json::from_value(json!({
        "areaId": atlas_map::Id::from_name("world"), "domains": ["physical"], "quality": "draft", "seed": 4,
        "features": {
            "built.layout": {"settings": {"districtCatchmentScale": 2.8}},
            "physical.foundation": {"settings": {"continents": 7}, "configuration": {"profile": {"ContinentalWarpStrength": 0.8}}},
            "physical.lifecycle": {"configuration": {"history": {"plateTravel": [0.9, 0.5, 0.1]}}},
            "ecology.living": {"configuration": {"landscape": {"rainfall": 0.5}}}
        }
    })).unwrap();
    let resolved = configuration::resolve(&input, &settings).unwrap();
    assert_eq!(resolved.parameters.continents, 7.0);
    assert_eq!(resolved.parameters.district_catchment_scale, 2.8);
    assert_eq!(resolved.overrides["ContinentalWarpStrength"], 0.8);
    assert_eq!(resolved.settings.epochs[0].plate_travel, Some(0.1));
    assert_eq!(
        resolved.settings.epochs[0]
            .ecology
            .as_ref()
            .unwrap()
            .rainfall,
        0.5
    );
    assert!(settings.epochs[0].plate_travel.is_none());
    assert!(!resolved.selection["human.cultures"].enabled);
    let recipe = resolved
        .recipe(
            &input,
            &Frame {
                profile: Profile::World,
                regional: false,
                city: false,
                inherited: false,
            },
        )
        .unwrap();
    assert_world_sequence(&recipe);
    input
        .features
        .get_mut("physical.foundation")
        .unwrap()
        .settings
        .insert("rainfall".into(), json!(2));
    assert!(configuration::resolve(&input, &settings)
        .err()
        .unwrap()
        .to_string()
        .contains("does not own rainfall"));
}

fn assert_world_sequence(recipe: &atlas_generation::recipe::Configuration) {
    let processes = recipe
        .stages()
        .unwrap()
        .into_iter()
        .filter_map(|stage| match stage.kind {
            StageKind::Process(operation) => Some(operation.process.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(processes.first(), Some(&"atlas.prepare"));
    assert_eq!(processes.last(), Some(&"atlas.names"));
}

fn selected_catalogue(catalogue: &Catalogue) -> Selection {
    catalogue
        .features
        .iter()
        .map(|feature| {
            (
                feature.id.to_owned(),
                Selected {
                    enabled: true,
                    ..Default::default()
                },
            )
        })
        .collect()
}
fn context(selection: &Selection) -> Context<'_> {
    Context { selection }
}
/// The calls of a sequence in order: each step, the algorithm it names if it names one,
/// and its name among the sequence's occurrences.
fn calls(body: &atlas_generation::recipe::Sequence) -> Vec<(String, Option<String>, String)> {
    stages(body)
        .unwrap()
        .iter()
        .filter_map(|stage| match stage.kind {
            StageKind::Process(call) => Some((
                call.process.clone(),
                call.parameters
                    .get("strategy")
                    .and_then(|value| value.as_str())
                    .map(str::to_owned),
                stage.context.path.join("/"),
            )),
            _ => None,
        })
        .collect()
}
fn steps_of(calls: &[(String, Option<String>, String)], under: &str) -> Vec<String> {
    calls
        .iter()
        .filter(|(_, _, path)| path.starts_with(under))
        .map(|(step, strategy, _)| match strategy {
            Some(strategy) => format!("{step}/{strategy}"),
            None => step.clone(),
        })
        .collect()
}

#[test]
fn a_maps_choice_of_wall_readiness_reaches_the_citys_wall_step() {
    use atlas_generation::recipe::Configuration;
    // In: a City sequence, and a map that sets the settlement feature's wall readiness.
    // Out: the wall step's settings carry the map's choice, and its own default without one.
    let catalogue = Catalogue::default();
    let selected = selected_catalogue(&catalogue);
    let registry = sittings(true).unwrap();
    let sequence =
        atlas_generation::atlas::regional::sequence::city(&registry, &context(&selected));
    let recipe = |settings: serde_json::Value| Configuration {
        id: "city".into(),
        version: 1,
        parameters: Default::default(),
        sequence: sequence.clone(),
        inputs:
            serde_json::json!({"features": {"selection": {"built.layout": {"settings": settings}}}})
                .as_object()
                .unwrap()
                .clone(),
    };
    let readiness = |recipe: &Configuration| {
        let stages = recipe.stages().unwrap();
        let (stage, call) = stages
            .iter()
            .find_map(|stage| match stage.kind {
                StageKind::Process(call)
                    if call.parameters.get("strategy").and_then(|v| v.as_str())
                        == Some("defensive-enclosures") =>
                {
                    Some((stage, call))
                }
                _ => None,
            })
            .expect("the city raises walls");
        let specification = registry.specification(call).unwrap();
        recipe
            .invocation_parameters(&specification.parameters, call, &stage.context)
            .unwrap()["wallReadiness"]
            .clone()
    };
    let default = readiness(&recipe(serde_json::json!({})));
    assert_ne!(default, serde_json::json!(0.25));
    assert_eq!(
        readiness(&recipe(serde_json::json!({"wallReadiness": 0.25}))),
        serde_json::json!(0.25)
    );
}
#[test]
fn a_refined_map_carries_its_parent_in_once_before_its_rounds() {
    let catalogue = Catalogue::default();
    let selected = selected_catalogue(&catalogue);
    let registry = sittings(true).unwrap();
    let body =
        atlas_generation::atlas::regional::sequence::sequence(&registry, &context(&selected));
    let calls = calls(&body);
    let ids: Vec<_> = calls.iter().map(|(step, ..)| step.as_str()).collect();
    // The opening only carries the parent in; nothing in it forms relief or drainage.
    assert_eq!(
        &ids[..5],
        [
            "atlas.initialize",
            "refinement.begin",
            "refinement.clear-products",
            "refinement.context",
            "refinement.round"
        ]
    );
    assert_eq!(
        ids.iter().filter(|id| **id == "refinement.context").count(),
        1
    );
    assert_eq!(
        ids.iter().filter(|id| **id == "refinement.round").count(),
        3
    );
    // No step of a World map's opening runs on a child.
    assert!(!ids.contains(&"atlas.prepare"));
    assert!(!ids.contains(&"atlas.absent-physical"));
}
#[test]
fn the_peoples_pass_opens_runs_its_steps_in_order_and_closes() {
    let catalogue = Catalogue::default();
    let selected = selected_catalogue(&catalogue);
    let registry = sittings(true).unwrap();
    let body =
        atlas_generation::atlas::regional::sequence::sequence(&registry, &context(&selected));
    let calls = calls(&body);
    let pass = [
        "human.land.open",
        "human.land.trade",
        "human.land.feed",
        "human.land.grow",
        "human.land.gather",
        "human.land.harden",
        "settlement.built-maintenance",
        "human.land.close",
    ];
    // A Region settles once in each round, and each settling runs the pass three times.
    for round in 1..=3 {
        for turn in 1..=3 {
            assert_eq!(
                steps_of(&calls, &format!("round-{round}/pass-{turn}/")),
                pass
            );
        }
        assert!(steps_of(&calls, &format!("round-{round}/pass-4/")).is_empty());
    }
}
#[test]
fn a_city_turn_runs_the_citys_steps_in_their_declared_order() {
    let catalogue = Catalogue::default();
    let selected = selected_catalogue(&catalogue);
    let registry = sittings(true).unwrap();
    let body = atlas_generation::atlas::regional::sequence::city(&registry, &context(&selected));
    let calls = calls(&body);
    let city: Vec<_> = steps_of(&calls, "round-2/turn-1/")
        .into_iter()
        .filter(|step| step.starts_with("town.") || step.starts_with("refinement."))
        .collect();
    assert_eq!(
        city,
        [
            "refinement.turn",
            "town.districts/district-programs",
            "town.land-competition/city-area-claims",
            "town.collective-investment/sponsor-destinations",
            "town.collective-investment/defensive-enclosures",
            "town.movement/principal-routes",
            "town.construction/district-ground",
            "town.movement/gate-openings",
        ]
    );
    // The City's major works are sited once, in the map's first turn.
    let works: Vec<_> = calls
        .iter()
        .filter(|(step, ..)| step == "refinement.city-works")
        .map(|(_, _, path)| path.as_str())
        .collect();
    assert_eq!(works, ["round-1/turn-1/refinement.city-works"]);
    // The districts are partitioned after the last turn and the City's geography is
    // written after the map's names.
    let at = |step: &str, strategy: Option<&str>| {
        calls
            .iter()
            .position(|(s, named, _)| s == step && named.as_deref() == strategy)
            .unwrap()
    };
    assert!(
        calls
            .iter()
            .rposition(
                |(s, named, _)| s == "town.movement" && named.as_deref() == Some("gate-openings")
            )
            .unwrap()
            < at("town.districts", Some("district-partition"))
    );
    assert!(at("atlas.names", None) < at("town.urban-geography", None));
}
#[test]
fn a_street_map_founds_its_town_develops_it_in_rounds_and_then_lays_routes() {
    let catalogue = Catalogue::default();
    let selected = selected_catalogue(&catalogue);
    let registry = sittings(true).unwrap();
    let context = context(&selected);
    let town = atlas_generation::atlas::town::sequence(&registry, &context);
    let body = atlas_generation::atlas::regional::sequence::real_scale(&registry, &context, town);
    let calls = calls(&body);
    assert_eq!(
        steps_of(&calls, "town/round-7/"),
        [
            "town.cultivation",
            "town.movement/local-circulation",
            "town.signals",
            "town.livelihood",
            "town.land-competition/parcel-claims",
            "town.collective-investment/local-commons-and-works",
            "town.construction/premises",
            "town.premises-upkeep",
        ]
    );
    assert_eq!(
        steps_of(&calls, "town/final/"),
        [
            "town.cultivation",
            "town.urban-geography",
            "real-scale.settlement"
        ]
    );
    let ids: Vec<_> = calls.iter().map(|(step, ..)| step.as_str()).collect();
    let at = |name: &str| ids.iter().position(|id| *id == name).unwrap();
    assert!(at("atlas.names") < at("town.initialize"));
    assert!(at("town.initialize") < at("town.construction"));
    assert!(at("real-scale.settlement") < at("real-scale.trails"));
    assert!(at("real-scale.trails") < at("real-scale.crossings"));
    // A Street map takes its people as its parent left them.
    assert!(!ids.contains(&"human.land.open"));
}
#[test]
fn configured_world_runs_bound_human_history_before_the_next_physical_epoch() {
    use atlas_generation::atlas::{configuration::defaults, sequence::configured};
    let settings = defaults::settings().unwrap();
    let catalogue = Catalogue::default();
    let selected = selected_catalogue(&catalogue);
    let context = context(&selected);
    let sequence = configured(
        &sittings(false).unwrap(),
        &context,
        &settings.epochs,
        &settings.human_eras,
    )
    .unwrap();
    let stages = stages(&sequence).unwrap();
    let mut events = Vec::new();
    for stage in &stages {
        if matches!(stage.kind, StageKind::EpochStart(_)) {
            events.push(
                stage
                    .context
                    .epochs
                    .iter()
                    .map(|e| e.id.as_str())
                    .collect::<Vec<_>>(),
            );
        }
    }
    assert_eq!(
        events,
        [
            vec!["Formation"],
            vec!["Cold age"],
            vec!["Cold age", "Ice age"],
            vec!["Present"],
            vec!["Hearthfall"],
            vec!["Age of Crowns"],
            vec!["Lantern Age"]
        ]
    );
}
/// Preflight of a map's sequence against what it inherits: the ledger keys it reports missing.
fn missing(
    refined: bool,
    inherited: &[&str],
    body: atlas_generation::recipe::Sequence,
) -> Vec<String> {
    use atlas_generation::atlas::dispatch::{preflight, registration};
    use atlas_generation::processes::strategies::{MapType, Site};
    use atlas_generation::products::ProductLedger;
    use std::collections::BTreeSet;
    let catalogue = Catalogue::default();
    let selected = selected_catalogue(&catalogue);
    let inherited: BTreeSet<String> = inherited.iter().map(|name| (*name).to_owned()).collect();
    let registry =
        registration::reviewed(&selected, &inherited, &BTreeSet::new(), refined).unwrap();
    let recipe = atlas_generation::recipe::Configuration {
        id: "preflight".into(),
        version: 1,
        parameters: Default::default(),
        sequence: body,
        inputs: Default::default(),
    };
    let site = Site {
        map_type: if refined {
            MapType::City
        } else {
            MapType::World
        },
        cell_metres: if refined { 50. } else { 10_000. },
    };
    let ledger = ProductLedger::new(inherited.iter().cloned(), Vec::new()).unwrap();
    let (_, diagnostics) = preflight::inspect(&recipe, &registry, ledger, site);
    diagnostics
        .into_iter()
        .filter_map(|diagnostic| diagnostic.resource)
        .collect()
}
#[test]
fn a_map_with_no_land_is_refused_and_a_map_that_inherits_land_is_not() {
    use atlas_generation::atlas::{configuration::defaults, sequence::configured};
    // In: a World sequence, where no registered process forms land. Out: preflight names
    // the missing ground.
    let settings = defaults::settings().unwrap();
    let catalogue = Catalogue::default();
    let selected = selected_catalogue(&catalogue);
    let world = context(&selected);
    let body = configured(
        &sittings(false).unwrap(),
        &world,
        &settings.epochs,
        &settings.human_eras,
    )
    .unwrap();
    assert!(missing(false, &[], body).contains(&"field:Elevation".to_owned()));
    // In: a City sequence on a map that inherits its parent's elevation. Out: nothing
    // is missing.
    let registry = sittings(true).unwrap();
    let body = atlas_generation::atlas::regional::sequence::city(&registry, &context(&selected));
    assert_eq!(missing(true, &["Elevation"], body), Vec::<String>::new());
}
#[test]
fn regional_population_is_published_after_the_last_settlement_changes() {
    let catalogue = Catalogue::default();
    let mut selected = selected_catalogue(&catalogue);
    let registry = sittings(true).unwrap();
    for society in [true, false] {
        for id in ["human.cultures", "human.politics", "built.layout"] {
            selected.get_mut(id).unwrap().enabled = society;
        }
        let body =
            atlas_generation::atlas::regional::sequence::sequence(&registry, &context(&selected));
        let calls = calls(&body);
        let settled = calls
            .iter()
            .rposition(|(step, ..)| step == "human.land.close");
        let population = calls
            .iter()
            .position(|(step, ..)| step == "human.population-present");
        assert_eq!(settled.is_some(), society);
        assert_eq!(population.is_some(), society);
        if let Some(settled) = settled {
            assert!(settled < population.unwrap());
        }
    }
}
fn supplied_sequence() -> Vec<SequenceNode<i32, bool>> {
    vec![SequenceNode::Epochs {
        id: "history".into(),
        epochs: vec![epoch("first", Some("Cold")), epoch("second", None)],
        reset_facts: vec!["response".into()],
        body: vec![SequenceNode::Epochs {
            id: "rounds".into(),
            epochs: vec![epoch("round", None)],
            reset_facts: vec![],
            body: vec![SequenceNode::Process {
                id: "consume".into(),
                operation: 73,
            }],
        }],
    }]
}
#[test]
fn nested_loops_preserve_named_paths_ordinals_and_selected_references() {
    let sequence = supplied_sequence();
    let expanded = stages(&sequence).unwrap();
    let process: Vec<_> = expanded
        .iter()
        .filter(|stage| matches!(stage.kind, StageKind::Process(_)))
        .collect();
    assert_eq!(process.len(), 2);
    assert_eq!(process[0].context.path, ["history", "rounds", "consume"]);
    assert_eq!(process[0].context.epoch_indices, [0, 0]);
    assert_eq!(process[1].context.epoch_indices, [1, 0]);
    assert!(matches!(process[0].kind, StageKind::Process(73)));
}
#[test]
fn explicit_ancestry_binds_physical_clocks_independently_of_loop_ordinals() {
    let sequence = supplied_sequence();
    let expanded = stages(&sequence).unwrap();
    let process: Vec<_> = expanded
        .iter()
        .filter(|stage| matches!(stage.kind, StageKind::Process(_)))
        .collect();
    assert_eq!(
        process[0]
            .context
            .physical_epoch_index(&["Formation".into(), "Cold".into()])
            .unwrap(),
        Some(1)
    );
    assert_eq!(
        process[1]
            .context
            .physical_epoch_index(&["Formation".into(), "Cold".into()])
            .unwrap(),
        None
    );
    assert_eq!(
        DurationBinding::EpochFraction(0.5)
            .years(process[0].context.duration())
            .unwrap(),
        10.0
    );
    assert!(process[0]
        .context
        .physical_epoch_index(&["Formation".into()])
        .is_err());
}
#[test]
fn recipe_validation_rejects_ambiguous_invocations_and_invalid_epoch_inputs() {
    let duplicate: Vec<SequenceNode<(), ()>> = vec![
        SequenceNode::Process {
            id: "same".into(),
            operation: (),
        },
        SequenceNode::Process {
            id: "same".into(),
            operation: (),
        },
    ];
    assert!(matches!(
        stages(&duplicate),
        Err(SequenceError::DuplicateInvocation(_))
    ));
    let empty: Vec<SequenceNode<(), bool>> = vec![SequenceNode::Epochs {
        id: "empty".into(),
        epochs: vec![],
        reset_facts: vec![],
        body: vec![],
    }];
    assert!(matches!(
        stages(&empty),
        Err(SequenceError::InvalidEpochSchedule(_))
    ));
    let mut invalid = epoch("invalid", None);
    invalid.duration = f64::NAN;
    let invalid: Vec<SequenceNode<(), bool>> = vec![SequenceNode::Epochs {
        id: "invalid".into(),
        epochs: vec![invalid],
        reset_facts: vec![],
        body: vec![],
    }];
    assert!(matches!(
        stages(&invalid),
        Err(SequenceError::InvalidEpochDuration(_))
    ));
}

#[test]
fn current_recipe_preserves_feature_epoch_and_explicit_parameter_precedence() {
    use atlas_generation::{parameters::Definitions, recipe::Configuration};
    use serde_json::json;
    let recipe: Configuration = serde_json::from_value(json!({
        "id":"supplied", "version":1, "parameters":{"amount":1,"unrelated":true},
        "inputs":{"features":{"selection":{"physical.supplied":{"settings":{"amount":2}}}}},
        "sequence":[{"kind":"epochs","id":"history","resetFacts":[],
            "epochs":[{"id":"present","duration":20,"parentEpoch":null,
                "variables":{"amount":3,"enabled":true}}],
            "body":[{"kind":"process","id":"apply","process":"supplied","version":"1",
                "feature":"physical.supplied","parameters":{"amount":4},
                "when":{"variable":"enabled","equals":true}}]}]
    }))
    .unwrap();
    let definitions: Definitions = serde_json::from_value(json!({
        "amount":{"type":"number","unit":null,"required":true},
        "optional":{"type":"text","unit":null,"required":true,"nullable":true,"default":null}
    }))
    .unwrap();
    let stages = recipe.stages().unwrap();
    let stage = &stages[1];
    let StageKind::Process(invocation) = stage.kind else {
        panic!("Expected supplied process")
    };
    assert!(invocation.enabled(&stage.context));
    assert_eq!(stage.context.path, ["history", "apply"]);
    let values = recipe
        .invocation_parameters(&definitions, invocation, &stage.context)
        .unwrap();
    assert_eq!(values["amount"], 4);
    assert!(values["optional"].is_null());
    let mut inherited = invocation.clone();
    inherited.parameters.clear();
    assert_eq!(
        recipe
            .invocation_parameters(&definitions, &inherited, &stage.context)
            .unwrap()["amount"],
        3
    );
    inherited.parameters.insert("undeclared".into(), json!(0));
    assert!(recipe
        .invocation_parameters(&definitions, &inherited, &stage.context)
        .is_err());
}
