use super::{
    stage, Condition, Contract, EffectTime, MapType, Place, Resolution, ScaleBand, Scope, Site,
    Strategy, Timing,
};

const PLACES: &[Place] = &[Place::at(stage::SOCIETY, 0)];
const fn strategy(name: &'static str, runs: &'static [Scope], time: EffectTime) -> Strategy<u8> {
    Strategy {
        name,
        runs,
        time,
        places: PLACES,
        initial: Condition::None,
        boundary: Condition::None,
        algorithm: 0,
    }
}

fn site(map_type: MapType, cell_metres: f64) -> Site {
    Site {
        map_type,
        cell_metres,
    }
}

const HISTORY_AND_PRESENT: Contract<u8> = Contract {
    id: "test.process",
    strategies: &[
        strategy("history", &[Scope::WORLD], EffectTime::Elapsed),
        strategy("placement", Scope::REGIONAL, EffectTime::SpatialIteration),
    ],
};

#[test]
fn an_algorithm_runs_only_at_its_maps_on_its_clock() {
    HISTORY_AND_PRESENT.validate().unwrap();
    let (world, _, _) = ScaleBand::World.endpoints();
    let names = |site, timing| {
        HISTORY_AND_PRESENT
            .select(site, timing)
            .iter()
            .map(|s| s.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(site(MapType::World, world), Timing::Elapsed),
        ["history"]
    );
    assert!(names(site(MapType::World, world), Timing::Present).is_empty());
    assert_eq!(
        names(site(MapType::City, 50.), Timing::Present),
        ["placement"]
    );
    assert!(names(site(MapType::Street, 5.), Timing::Present).is_empty());
}

#[test]
fn a_cell_size_outside_the_band_runs_nothing() {
    const NARROW: Contract<u8> = Contract {
        id: "test.narrow",
        strategies: &[strategy(
            "fine",
            &[Scope::within(
                MapType::Region,
                ScaleBand::Metric(Resolution {
                    above_metres: 10.,
                    through_metres: 100.,
                }),
            )],
            EffectTime::Present,
        )],
    };
    assert_eq!(
        NARROW
            .select(site(MapType::Region, 100.), Timing::Present)
            .len(),
        1
    );
    assert!(NARROW
        .select(site(MapType::Region, 10.), Timing::Present)
        .is_empty());
    assert!(NARROW
        .select(site(MapType::Region, 101.), Timing::Present)
        .is_empty());
}

#[test]
fn a_refined_map_cannot_spend_the_years_of_history() {
    const REPLAY: Contract<u8> = Contract {
        id: "test.replay",
        strategies: &[strategy("era", Scope::REGIONAL, EffectTime::Elapsed)],
    };
    assert!(REPLAY.validate().is_err());
}

#[test]
fn a_repeated_name_or_an_algorithm_with_nowhere_to_run_is_refused() {
    const REPEATED: Contract<u8> = Contract {
        id: "test.repeated",
        strategies: &[
            strategy("same", &[Scope::WORLD], EffectTime::Elapsed),
            strategy("same", &[Scope::CITY], EffectTime::Present),
        ],
    };
    const NOWHERE: Contract<u8> = Contract {
        id: "test.nowhere",
        strategies: &[strategy("idle", &[], EffectTime::Present)],
    };
    assert!(REPEATED.validate().is_err());
    assert!(NOWHERE.validate().is_err());
}
