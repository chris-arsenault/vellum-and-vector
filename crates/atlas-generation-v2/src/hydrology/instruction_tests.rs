use super::*;
use crate::geography::{Owned, Upstream};
use atlas_spatial::geometry::NativeGeos;

fn run_water(
    d: &Domain<'_>,
    seed: u64,
    c: &WaterControls,
    ice: &IceGeography,
    parent: Option<&WaterNetwork>,
    declarations: water::RiverDeclarations<'_>,
) -> Result<WaterNetwork, String> {
    let up = Upstream::of(WaterNetwork::ID).with(ice);
    WaterNetwork::generate_with_intents(d, &up, seed, c, parent, declarations)
}

fn domain(k: &NativeGeos) -> Domain<'_> {
    let bounds = Bounds(0., 0., 1000., 800.);
    Domain {
        kernel: k,
        bounds,
        outline: rectangle(bounds),
        spacing: 80.,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(bounds, 80., 1, false, false),
        lineage: Lineage::of_world(12),
        detail: Detail::World,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(|[x, y]| {
            Ok(Site {
                height: (1000. - x) * 0.02 + (y - 300.).abs() * 0.01 * (1. - x / 1000.),
                coast: 1000. - x,
                inland_sea: false,
                permeability: 0.5,
                hardness: 0.5,
                crater: false,
                climate: Default::default(),
                ..Site::default()
            })
        }),
    }
}
fn intent(name: &str, placement: Placement) -> GeographicIntent {
    GeographicIntent {
        id: Id::from_name(name),
        name: name.into(),
        outcome: GeographicOutcome::River,
        placement,
        required: true,
        prefer_location: false,
        reach: 350.,
        height: None,
        placement_roll: 0,
    }
}
fn pins() -> WaterControls {
    WaterControls {
        courses: vec![
            RiverPin {
                id: Id::from_name("trunk reach"),
                course: vec![[50., 300.], [500., 300.], [1000., 300.]],
                exact: true,
                joins: None,
                tolerance_m: 0.,
            },
            RiverPin {
                id: Id::from_name("upstream reach"),
                course: vec![[200., 600.], [500., 300.]],
                exact: true,
                joins: Some(Id::from_name("trunk reach")),
                tolerance_m: 0.,
            },
        ],
        ..Default::default()
    }
}
#[test]
fn names_bind_native_reaches_keep_confluences_and_survive_only_where_captured() {
    let k = NativeGeos::new(0.001).unwrap();
    let d = domain(&k);
    let trunk = intent(
        "Solway",
        Placement::At {
            point: [745., 300.],
        },
    );
    let upstream = intent(
        "Fell Burn",
        Placement::Near {
            point: [250., 575.],
            radius: 40.,
        },
    );
    let confluence = WaterRequirement::Confluence {
        first: upstream.id,
        second: trunk.id,
        near: [500., 300.],
        tolerance_m: 0.01,
    };
    let c = WaterControls {
        requirements: vec![confluence],
        ..pins()
    };
    let water = run_water(
        &d,
        33,
        &c,
        &IceGeography::default(),
        None,
        (&[upstream.clone(), trunk.clone()], &|_| None),
    )
    .unwrap();
    let native = Id::from_name("trunk reach");
    let tributary = Id::from_name("upstream reach");
    assert_eq!(
        water
            .downstream(upstream.id)
            .iter()
            .map(|r| r.id)
            .collect::<Vec<_>>(),
        vec![tributary, native]
    );
    assert!(water
        .satisfies(
            &k,
            &WaterRequirement::SameRiver {
                first: tributary,
                second: trunk.id
            }
        )
        .unwrap());
    assert_eq!(
        water.feature_geometry(trunk.id),
        water.feature_geometry(native)
    );
    let rows = water.features();
    let row = rows.iter().find(|f| f.id == native).unwrap();
    assert_eq!(row.attributes["name"], "Solway");
    assert_eq!(row.attributes["instructionId"], serde_json::json!(trunk.id));
    let bounds = Bounds(680., 200., 880., 400.);
    let child = Domain {
        detail: Detail::Metric,
        bounds,
        outline: rectangle(bounds),
        ..d
    };
    let refined = run_water(
        &child,
        38,
        &WaterControls::default(),
        &IceGeography::default(),
        Some(&water),
        (&[], &|_| None),
    )
    .unwrap();
    assert_eq!(refined.bindings[&trunk.id].reach, native);
    assert!(!refined.bindings.contains_key(&upstream.id));
}
#[test]
fn drawn_tributary_joins_a_real_reach_and_an_uphill_sketch_reports_its_pin_conflict() {
    let k = NativeGeos::new(0.001).unwrap();
    let d = domain(&k);
    let drawn = intent(
        "Blue Beck",
        Placement::Along {
            course: vec![[130., 45.], [650., 300.]],
        },
    );
    let water = run_water(
        &d,
        9,
        &pins(),
        &IceGeography::default(),
        None,
        (std::slice::from_ref(&drawn), &|_| None),
    )
    .unwrap();
    let r = water.reaches.iter().find(|r| r.id == drawn.id).unwrap();
    assert!(r.pinned);
    assert_eq!(r.downstream, Some(Id::from_name("trunk reach")));
    let reversed = intent(
        "trunk reach",
        Placement::Along {
            course: vec![[1000., 300.], [500., 300.], [50., 300.]],
        },
    );
    let conflict = run_water(
        &d,
        9,
        &pins(),
        &IceGeography::default(),
        None,
        (&[reversed], &|_| None),
    );
    assert!(conflict
        .unwrap_err()
        .contains("conflicts with an existing reach"));
    let mut uphill = intent(
        "Climbing Beck",
        Placement::Along {
            course: vec![[850., 50.], [130., 200.]],
        },
    );
    let required = run_water(
        &d,
        9,
        &pins(),
        &IceGeography::default(),
        None,
        (std::slice::from_ref(&uphill), &|_| None),
    );
    assert!(required.unwrap_err().contains("upstream stage"));
    uphill.required = false;
    let preferred = run_water(
        &d,
        9,
        &pins(),
        &IceGeography::default(),
        None,
        (std::slice::from_ref(&uphill), &|_| None),
    )
    .unwrap();
    assert!(
        preferred.notices[&uphill.id].contains("upstream stage")
            && !preferred.bindings.contains_key(&uphill.id)
    );
}
#[test]
fn area_and_reference_placements_use_actual_reaches_and_competing_names_are_reported() {
    let k = NativeGeos::new(0.001).unwrap();
    let d = domain(&k);
    let west = Id::from_name("west rock");
    let east = Id::from_name("east rock");
    let area = Id::from_name("coastal valley");
    let lookup = |id| {
        if id == west {
            Some(point([320., 410.]))
        } else if id == east {
            Some(point([360., 550.]))
        } else if id == area {
            Some(rectangle(Bounds(20., 250., 1000., 350.)))
        } else {
            None
        }
    };
    let between = intent(
        "Fork",
        Placement::Between {
            first: west,
            second: east,
        },
    );
    let inside = intent("Valley Water", Placement::Inside { feature: area });
    let mut duplicate = intent(
        "Other valley water",
        Placement::Within {
            outline: vec![[600., 280.], [800., 280.], [700., 320.]],
        },
    );
    duplicate.required = false;
    let intents = [between.clone(), inside.clone(), duplicate.clone()];
    let water = run_water(
        &d,
        7,
        &pins(),
        &IceGeography::default(),
        None,
        (&intents, &lookup),
    )
    .unwrap();
    assert_eq!(
        water.bindings[&between.id].reach,
        Id::from_name("upstream reach")
    );
    assert_eq!(
        water.bindings[&inside.id].reach,
        Id::from_name("trunk reach")
    );
    assert!(
        water.notices.contains_key(&duplicate.id) && !water.bindings.contains_key(&duplicate.id)
    );
    let mut elsewhere = intent("Roaming Brook", Placement::At { point: [10., 792.] });
    elsewhere.prefer_location = true;
    let moved = run_water(
        &d,
        7,
        &pins(),
        &IceGeography::default(),
        None,
        (std::slice::from_ref(&elsewhere), &lookup),
    )
    .unwrap();
    assert!(
        moved.bindings.contains_key(&elsewhere.id)
            && moved.notices[&elsewhere.id].contains("elsewhere")
    );
}
