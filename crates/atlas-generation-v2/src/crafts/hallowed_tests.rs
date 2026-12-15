use super::*;
use crate::{
    civilization::{Passage, Settlement, Way},
    crafts::testing::{domain, site},
    hydrology::HydroClimate,
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Position};
use atlas_spatial::geometry::NativeGeos;

const TOWN: Point = [200_000., 200_000.];
fn town() -> Settlement {
    Settlement {
        reach_m: 20_000.,
        development: 1.,
        census: Some(40_000),
        ..Settlement::new(
            Id::v5(Id::NIL, b"town"),
            TOWN,
            rectangle(Bounds(190_000., 190_000., 210_000., 210_000.)),
        )
    }
}
fn sanctuary() -> Practice {
    Practice {
        id: Id::v5(Id::NIL, b"shrine"),
        evidence: Id::v5(Id::NIL, b"faithful"),
        kind: PracticeKind::MaintainedBoundary,
        geometry: rectangle(Bounds(195_000., 195_000., 205_000., 205_000.)),
        reach_m: 10_000.,
        strength: 1.,
    }
}
/// A busy road running east from the town.
fn road() -> Way {
    Way {
        id: Id::v5(Id::NIL, b"road"),
        from: Id::NIL,
        to: Id::NIL,
        geometry: Geometry::LineString {
            coordinates: vec![Position::XY(TOWN), Position::XY([520_000., 200_000.])],
        },
        mode: Passage::Road,
        use_weight: 1.,
        crossings: vec![],
        causes: vec![],
    }
}
/// Fire's ground across the town and well beyond, and a Veil door beside the town.
fn earlier() -> CraftProduct {
    let ground = |kind, b| Landscape {
        id: Id::v5(Id::NIL, format!("{kind:?}").as_bytes()),
        source: Id::NIL,
        carrier: Id::NIL,
        kind,
        geometry: rectangle(b),
        strength: 0.8,
        reach_m: 20_000.,
    };
    CraftProduct {
        landscapes: vec![
            ground(
                LandscapeKind::ActiveVein,
                Bounds(120_000., 140_000., 280_000., 260_000.),
            ),
            ground(
                LandscapeKind::Door,
                Bounds(205_000., 195_000., 215_000., 205_000.),
            ),
        ],
        ..Default::default()
    }
}
fn kept(k: &NativeGeos) -> CraftProduct {
    let d = domain(k, |p| {
        site(
            p,
            200.,
            HydroClimate {
                temperature_c: 12.,
                rainfall_mm_year: 700.,
                ..Default::default()
            },
        )
    });
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let earlier = earlier();
    let inputs = Inputs {
        practices: &[sanctuary()],
        settlements: &[town()],
        ways: &[road()],
        borders: &[],
        earlier: &[&earlier],
    };
    keep(&g, &inputs, &CraftControls::default()).unwrap()
}

/// A ward gathers about an old town's sanctuary and runs out along the road people walk,
/// further than across open country.
#[test]
fn a_ward_gathers_at_a_sanctuary_and_runs_along_the_walked_road() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = kept(&k);
    let ward = out
        .landscapes
        .iter()
        .find(|s| s.kind == LandscapeKind::WardInterior)
        .expect("the sanctuary holds a ward");
    let Bounds(_, s, e, n) = k.bounds(&ward.geometry).unwrap();
    let (along, across) = (e - TOWN[0], (n - TOWN[1]).max(TOWN[1] - s));
    assert!(
        along > 1.5 * across,
        "ward reaches {:.0} km along the road and {:.0} km across country",
        along / 1e3,
        across / 1e3
    );
    assert!(out
        .landscapes
        .iter()
        .any(|s| s.kind == LandscapeKind::WardRim));
}

/// Fire's ground inside the ward is held back, the same force gathers at the rim, and a
/// door inside is sealed.
#[test]
fn a_ward_holds_other_crafts_back_to_its_rim_and_seals_doors() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = kept(&k);
    let has = |r| out.meetings.iter().any(|m| m.reaction == r);
    assert!(has(Reaction::Warded), "nothing held back inside");
    assert!(has(Reaction::WardEdge), "nothing gathered at the rim");
    assert!(has(Reaction::SealedDoor), "the door stays open");
}

/// Walked-route sanctity uses an absolute reference load: an unrelated highway elsewhere on
/// the map must not shrink the ward along a local road.
#[test]
fn road_ward_reach_is_invariant_to_unrelated_busy_highways() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| {
        site(
            p,
            200.,
            HydroClimate {
                temperature_c: 12.,
                rainfall_mm_year: 700.,
                ..Default::default()
            },
        )
    });
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let local_road = road();
    let distant_highway = Way {
        id: Id::v5(Id::NIL, b"distant-highway"),
        from: Id::NIL,
        to: Id::NIL,
        geometry: Geometry::LineString {
            coordinates: vec![
                Position::XY([40_000., 40_000.]),
                Position::XY([120_000., 40_000.]),
            ],
        },
        mode: Passage::Highway,
        use_weight: 18.,
        crossings: vec![],
        causes: vec![],
    };
    let base = keep(
        &g,
        &Inputs {
            practices: &[sanctuary()],
            settlements: &[town()],
            ways: std::slice::from_ref(&local_road),
            borders: &[],
            earlier: &[],
        },
        &CraftControls::default(),
    )
    .unwrap();
    let with_distant = keep(
        &g,
        &Inputs {
            practices: &[sanctuary()],
            settlements: &[town()],
            ways: &[local_road, distant_highway],
            borders: &[],
            earlier: &[],
        },
        &CraftControls::default(),
    )
    .unwrap();
    let east_of = |p: &CraftProduct| {
        let w = p
            .landscapes
            .iter()
            .find(|s| s.kind == LandscapeKind::WardInterior)
            .unwrap();
        k.bounds(&w.geometry).unwrap().2
    };
    assert!(
        (east_of(&base) - east_of(&with_distant)).abs() < 1.,
        "unrelated distant highway must not change local road ward reach"
    );
}

/// TempleDomain border wards respond smoothly to `CraftControls::strength` instead of
/// snapping off below `1.0`.
#[test]
fn temple_domain_border_wards_scale_smoothly_with_strength() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| {
        site(
            p,
            200.,
            HydroClimate {
                temperature_c: 12.,
                rainfall_mm_year: 700.,
                ..Default::default()
            },
        )
    });
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let border = (
        Id::from_name("temple-border"),
        Geometry::LineString {
            coordinates: vec![
                Position::XY([120_000., 160_000.]),
                Position::XY([280_000., 160_000.]),
            ],
        },
    );
    let run = |strength: f64| {
        keep(
            &g,
            &Inputs {
                practices: &[],
                settlements: &[],
                ways: &[],
                borders: std::slice::from_ref(&border),
                earlier: &[],
            },
            &CraftControls {
                strength,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let area = |p: &CraftProduct| -> f64 {
        p.landscapes
            .iter()
            .filter(|s| s.kind == LandscapeKind::WardInterior)
            .map(|s| k.area(&s.geometry).unwrap())
            .sum()
    };
    let low = run(0.5);
    let mid = run(0.85);
    let high = run(1.2);
    assert_eq!(area(&low), 0., "below WARD/BORDER border ward extinguishes");
    assert!(
        area(&mid) > 0.,
        "border ward must persist at strength 0.85 (< 1.0)"
    );
    assert!(
        area(&high) > area(&mid) * 1.15,
        "higher strength must widen border ward: high={:.0} vs mid={:.0}",
        area(&high),
        area(&mid)
    );
}

#[test]
fn off_map_parent_ward_still_weakens_refined_child_crafts() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| {
        site(
            p,
            200.,
            HydroClimate {
                temperature_c: 12.,
                rainfall_mm_year: 700.,
                ..Default::default()
            },
        )
    });
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let ward_id = Id::from_name("off-map-vowed-city-ward");
    let parent_ward = CraftProduct {
        landscapes: vec![Landscape {
            id: ward_id,
            source: Id::from_name("off-map-city"),
            carrier: Id::from_name("off-map-city"),
            kind: LandscapeKind::WardInterior,
            geometry: rectangle(Bounds(80_000., 120_000., 220_000., 220_000.)),
            strength: 0.9,
            reach_m: 30_000.,
        }],
        ..Default::default()
    };
    let rival_fire = CraftProduct {
        landscapes: vec![Landscape {
            id: Id::from_name("child-fire"),
            source: Id::from_name("fire-src"),
            carrier: Id::from_name("fire-src"),
            kind: LandscapeKind::ActiveVein,
            geometry: rectangle(Bounds(140_000., 140_000., 200_000., 200_000.)),
            strength: 0.8,
            reach_m: 15_000.,
        }],
        ..Default::default()
    };
    let out = keep_with_parent(
        &g,
        &Inputs {
            practices: &[],
            settlements: &[],
            ways: &[],
            borders: &[],
            earlier: &[&rival_fire],
        },
        &CraftControls::default(),
        Some(&parent_ward),
    )
    .unwrap();
    assert!(
        out.meetings
            .iter()
            .any(|m| m.reaction == Reaction::Warded && m.second == ward_id),
        "inherited off-map vowed-city ward must still produce Warded meetings on child crafts"
    );
}
