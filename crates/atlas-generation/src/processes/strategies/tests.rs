use super::*;
use crate::field::people::feed::PROVISION;

fn leaked<T>(items: Vec<T>) -> &'static [T] {
    Box::leak(items.into_boxed_slice())
}

fn metres(map: MapType, above_metres: f64, through_metres: f64) -> Scope {
    Scope::within(
        map,
        ScaleBand::Metric(Resolution {
            above_metres,
            through_metres,
        }),
    )
}

fn example(id: &'static str, order: Option<u16>, scope: Scope) -> Definition {
    Definition {
        order,
        ..Definition::algorithm(id, Timing::Present, leaked(vec![scope]))
    }
}

#[test]
fn ordered_composition_and_adjacent_intervals() {
    let range = |lo, hi| metres(MapType::City, lo, hi);
    let policies = [
        example("detail", Some(2), range(0., 50.)),
        example("prepare", Some(1), range(0., 50.)),
        example("coarser", None, range(50., 100.)),
    ];
    let site = Site {
        map_type: MapType::City,
        cell_metres: 50.0,
    };
    let names = |cell_metres| {
        at(
            "example",
            &policies,
            Site {
                cell_metres,
                ..site
            },
            Timing::Present,
        )
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect::<Vec<_>>()
    };
    assert_eq!(names(50.0), ["prepare", "detail"]);
    assert_eq!(names(50.0_f64.next_up()), ["coarser"]);
    assert!(at(
        "example",
        &policies,
        Site {
            cell_metres: 101.0,
            ..site
        },
        Timing::Present
    )
    .is_err());
    let overlap = [
        example("a", None, range(0., 50.)),
        example("b", Some(1), range(0., 100.)),
    ];
    assert!(at("example", &overlap, site, Timing::Present).is_err());
    let tied = [
        example("a", Some(1), range(0., 50.)),
        example("b", Some(1), range(0., 100.)),
    ];
    assert!(at("example", &tied, site, Timing::Present).is_err());
}

#[test]
fn historical_and_present_algorithms_can_share_world_ground() {
    let policies = [
        Definition::algorithm("history", Timing::Elapsed, &[Scope::WORLD]),
        Definition::algorithm("present", Timing::Present, &[Scope::WORLD]),
    ];
    for definition in &policies {
        definition.validate("example").unwrap();
    }
    let site = Site {
        map_type: MapType::World,
        cell_metres: 10_000.0,
    };
    assert_eq!(
        at("example", &policies, site, Timing::Elapsed).unwrap()[0].id,
        "history"
    );
    assert_eq!(
        at("example", &policies, site, Timing::Present).unwrap()[0].id,
        "present"
    );
}

#[test]
fn preflight_finds_an_interior_gap_and_invalid_child_clock() {
    let everywhere = |maps: &[MapType]| {
        Definition::algorithm(
            "current",
            Timing::Present,
            leaked(
                maps.iter()
                    .map(|&map| Scope::within(map, ScaleBand::Metric(Resolution::POSITIVE)))
                    .collect(),
            ),
        )
    };
    check("example", &[everywhere(MapType::ALL)]).unwrap();
    let fine = example("fine", None, metres(MapType::City, 0., 49.));
    let coarse = example("coarse", None, metres(MapType::City, 50., 10_000.));
    let elsewhere = everywhere(&[MapType::World, MapType::Region, MapType::Street]);
    assert!(check("example", &[elsewhere, fine, coarse]).is_err());
    let child = Definition::algorithm("event", Timing::Elapsed, &[Scope::CITY]);
    assert!(child.validate("example").is_err());
}

#[test]
fn noop_requires_a_reason_for_each_map() {
    for missing in [None, Some(" "), Some("N/A")] {
        let region = Scope {
            reason: missing,
            ..Scope::REGION
        };
        let noop = Definition::noop(
            "noop",
            leaked(vec![
                Scope::WORLD.because("Settlements at this scale have numerical extent."),
                region,
            ]),
        );
        assert!(noop.validate("town.districts").is_err());
    }
    let coarse = crate::processes::town::urban::registration::DISTRICT_SCOPES
        .iter()
        .find(|s| s.kind == Kind::NoOp)
        .unwrap();
    assert_eq!(coarse.scopes.len(), 2);
    assert_ne!(coarse.scopes[0].reason, coarse.scopes[1].reason);
    coarse.validate("town.districts").unwrap();
}

#[test]
fn the_registry_requires_each_declared_algorithm_on_its_clock() {
    PROVISION.validate().unwrap();
    let algorithms = PROVISION.strategies;
    let mut owner = PROVISION;
    owner.strategies = &[];
    assert!(owner
        .validate()
        .unwrap_err()
        .to_string()
        .contains("no algorithm binding"));
    // The present strategy is declared on the present clock; bind it to elapsed history.
    owner.strategies = leaked(vec![
        algorithms[0],
        Strategy {
            time: EffectTime::Elapsed,
            ..algorithms[1]
        },
    ]);
    assert!(owner
        .validate()
        .unwrap_err()
        .to_string()
        .contains("Invalid clock"));
}
