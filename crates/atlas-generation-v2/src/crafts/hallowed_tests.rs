use super::*;
use crate::{
    civilization::{Passage, Settlement, SettlementRole, Way},
    crafts::testing::{domain, site},
    hydrology::{HydroClimate, Mesh},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Position};

const TOWN: Point = [200_000., 200_000.];
fn town() -> Settlement {
    Settlement {
        id: Id::v5(Id::NIL, b"town"),
        name: None,
        center: TOWN,
        envelope: rectangle(Bounds(190_000., 190_000., 210_000., 210_000.)),
        role: SettlementRole::Market,
        reach_m: 20_000.,
        development: 1.,
        census: Some(40_000),
        satellite_of: None,
        evidence: vec![],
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
    let m = Mesh::sample(&d, 3).unwrap();
    let g = Ground {
        d: &d,
        m: &m,
        seed: 3,
    };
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
