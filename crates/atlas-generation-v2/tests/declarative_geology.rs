use atlas_generation_v2::{
    geology::{Geology, Settings, Stage},
    intent::{GeographicIntent, GeographicOutcome as Outcome, Placement},
};
use atlas_map::{Bounds, Id, MapRef};
use atlas_spatial::geometry::NativeGeos;

fn request(name: &str, outcome: Outcome, placement: Placement, reach: f64) -> GeographicIntent {
    GeographicIntent {
        id: Id::from_name(name),
        name: name.into(),
        outcome,
        placement,
        required: true,
        prefer_location: false,
        reach,
        height: None,
        placement_roll: 0,
    }
}
const FRAME: Bounds = Bounds(0., 0., 600_000., 300_000.);
fn generate(s: &Settings, base: &Geology) -> Result<Geology, String> {
    let k = NativeGeos::new(0.01).unwrap();
    Stage {
        frame: FRAME,
        settings: s,
        parent: None,
        footprint: None,
    }
    .generate(&k, base, None, plans::fixture)
    .map(|c| c.checkpoint)
}
fn blank() -> Settings {
    let mut s = Settings::default();
    s.scale.quality = atlas_generation_v2::scale::Quality::Draft;
    s.instructions.adopted_coasts = Some(MapRef {
        map_id: Id::from_name("blank"),
        revision: Id::from_name("initial"),
    });
    s
}
#[test]
fn declared_geography_supports_other_owners_and_varies_around_fixed_facts() {
    let k = NativeGeos::new(0.01).unwrap();
    let island = request(
        "West isle",
        Outcome::Island,
        Placement::At {
            point: [230_000., 150_000.],
        },
        70_000.,
    );
    let province = request(
        "old rock",
        Outcome::Shield,
        Placement::Inside { feature: island.id },
        11_000.,
    );
    let mut range = request(
        "North spine",
        Outcome::Range,
        Placement::Inside {
            feature: province.id,
        },
        3_000.,
    );
    range.height = Some(1850.);
    let mut s = blank();
    s.instructions.declarations = vec![range.clone(), province.clone(), island.clone()];
    let world = generate(&s, &Geology::default()).unwrap();
    let formation = |g: &Geology| {
        g.forms()
            .unwrap()
            .forms
            .iter()
            .find(|f| f.id == range.id)
            .unwrap()
            .clone()
    };
    let old = formation(&world);
    let rock = world
        .rock()
        .unwrap()
        .provinces
        .iter()
        .find(|p| p.id == province.id)
        .unwrap();
    use atlas_map::spatial::SpatialKernel;
    assert!(
        k.covers_points(&rock.geometry, &[atlas_map::Position::XY(old.center)])
            .unwrap()[0]
    );
    s.rolls[2] += 1;
    let next = generate(&s, &world).unwrap();
    let new = formation(&next);
    assert_eq!(new.height, 1850.);
    assert_eq!(old.center, new.center);
    assert_ne!(old.ridges, new.ridges);
    assert!(std::sync::Arc::ptr_eq(
        world.land().unwrap(),
        next.land().unwrap()
    ));
    let region_settings = Settings {
        instructions: atlas_generation_v2::geology::Instructions {
            inherited: s.instructions.declarations.clone(),
            ..Default::default()
        },
        ..Settings::default()
    };
    let region = Stage {
        frame: Bounds(190_000., 95_000., 285_000., 205_000.),
        footprint: None,
        parent: Some(&next),
        settings: &region_settings,
    }
    .generate(&k, &Geology::default(), None, plans::fixture)
    .unwrap()
    .checkpoint;
    let refined = formation(&region);
    let province_shape = region
        .revision(province.outcome.owner())
        .unwrap()
        .value
        .feature_geometry(province.id)
        .unwrap();
    assert_eq!(refined.height, 1850.);
    assert!(k
        .relation(
            &province_shape,
            &refined.geometry(),
            atlas_map::spatial::Predicate::Covers
        )
        .unwrap());
}
#[test]
fn a_valley_between_requested_ranges_and_high_country_in_a_marked_area() {
    let island = request(
        "land",
        Outcome::Island,
        Placement::At {
            point: [300_000., 150_000.],
        },
        100_000.,
    );
    let ridge = |name, x| {
        request(
            name,
            Outcome::Range,
            Placement::Along {
                course: vec![[x, 137_000.], [x, 163_000.]],
            },
            3_000.,
        )
    };
    let left = ridge("west", 288_000.);
    let right = ridge("east", 312_000.);
    let valley = request(
        "pass",
        Outcome::Valley,
        Placement::Between {
            first: left.id,
            second: right.id,
        },
        2_000.,
    );
    let mut height = request(
        "high country",
        Outcome::Highland,
        Placement::Within {
            outline: vec![
                [285_000., 135_000.],
                [315_000., 135_000.],
                [315_000., 165_000.],
                [285_000., 165_000.],
            ],
        },
        3_000.,
    );
    height.height = Some(2800.);
    let mut s = blank();
    s.instructions.declarations = vec![valley.clone(), right, left, island, height];
    let g = generate(&s, &Geology::default()).unwrap();
    let center = g
        .forms()
        .unwrap()
        .forms
        .iter()
        .find(|f| f.id == valley.id)
        .unwrap()
        .center;
    assert!((288_000. ..312_000.).contains(&center[0]));
    let k = NativeGeos::new(0.01).unwrap();
    let terrain = g.terrain().unwrap().evaluator(&k).unwrap();
    for p in [[291_000., 142_000.], [309_000., 158_000.]] {
        assert!((terrain.height(p, 100.).unwrap() - 2800.).abs() < 130.);
    }
}
#[test]
fn an_unavailable_site_distinguishes_a_requirement_preference_and_pending_reference() {
    let impossible = request(
        "summit",
        Outcome::Range,
        Placement::At {
            point: [100., 100.],
        },
        10.,
    );
    let mut s = blank();
    s.instructions.declarations.push(impossible.clone());
    assert!(generate(&s, &Geology::default())
        .unwrap_err()
        .contains("summit"));
    s.instructions.declarations[0].required = false;
    let g = generate(&s, &Geology::default()).unwrap();
    let origin = &g.revision(impossible.outcome.owner()).unwrap().origin;
    assert!(origin.notices[&impossible.id].contains("land"));
    s.instructions.declarations[0].placement = Placement::Inside {
        feature: Id::from_name("future island"),
    };
    let pending = generate(&s, &g).unwrap();
    assert!(pending
        .revision(impossible.outcome.owner())
        .unwrap()
        .origin
        .notices[&impossible.id]
        .contains("Waiting"));
    let mut preferred = impossible.clone();
    preferred.prefer_location = true;
    let island = request(
        "supporting land",
        Outcome::Island,
        Placement::At {
            point: [300_000., 150_000.],
        },
        100_000.,
    );
    s.instructions.declarations = vec![preferred.clone(), island];
    let placed = generate(&s, &pending).unwrap();
    let result = placed.revision(preferred.outcome.owner()).unwrap();
    assert!(result.value.feature_geometry(preferred.id).is_some());
    assert!(result.origin.notices[&preferred.id].contains("preferred location unavailable"));
}

#[test]
fn a_region_can_supply_the_island_named_by_an_unresolved_parent_instruction() {
    let k = NativeGeos::new(0.01).unwrap();
    let island = request(
        "future island",
        Outcome::Island,
        Placement::At {
            point: [300_000., 150_000.],
        },
        32_000.,
    );
    let range = request(
        "future spine",
        Outcome::Range,
        Placement::Inside { feature: island.id },
        4_000.,
    );
    let mut parent = blank();
    parent.instructions.declarations = vec![range.clone()];
    let world = generate(&parent, &Geology::default()).unwrap();
    assert!(world
        .revision(range.outcome.owner())
        .unwrap()
        .origin
        .notices
        .contains_key(&range.id));
    let mut child = Settings::default();
    child.instructions.inherited = parent.instructions.declarations;
    child.instructions.declarations.push(island.clone());
    let region = Stage {
        frame: Bounds(220_000., 75_000., 380_000., 225_000.),
        parent: Some(&world),
        footprint: None,
        settings: &child,
    }
    .generate(&k, &Geology::default(), None, plans::fixture)
    .unwrap()
    .checkpoint;
    let mountains = region.revision(range.outcome.owner()).unwrap();
    let shape = mountains.value.feature_geometry(range.id).unwrap();
    let shore = region
        .revision(island.outcome.owner())
        .unwrap()
        .value
        .feature_geometry(island.id)
        .unwrap();
    use atlas_map::spatial::{Predicate, SpatialKernel};
    assert!(k.relation(&shore, &shape, Predicate::Covers).unwrap());
    assert!(!mountains.origin.notices.contains_key(&range.id));
    assert!(world.land().unwrap().land.is_empty());
}

#[path = "support/plans.rs"]
mod plans;
