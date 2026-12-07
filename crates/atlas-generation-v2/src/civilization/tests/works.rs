use super::*;
use crate::hydrology::{Earthworks, Outlet, OutletKind, Reach, WaterNetwork};

fn straight_river() -> Reach {
    Reach {
        id: Id::from_name("valley river"),
        pinned: false,
        downstream: None,
        outlet: Outlet {
            id: Id::from_name("eastern ocean"),
            kind: OutletKind::Ocean,
            position: [7000., 5000.],
        },
        geometry: line(&[[3000., 5000.], [5000., 5000.], [7000., 5000.]]),
        contributing_area_m2: 1e7,
        runoff_m3_s: 12.,
        perennial: true,
        width_m: 14.,
        depth_m: 1.4,
        stages_m: [140., 100.],
        slope: 0.01,
        metric: true,
    }
}

#[test]
fn reservoir_follows_valley_and_routes_discharge_through_a_released_outlet() {
    let k = NativeGeos::new(0.001).unwrap();
    let env = CivilInputs {
        opportunities: &[],
        rivers: &[],
    };
    let mut d = domain(&k, &env, Bounds(0., 0., 10000., 10000.), Detail::Region);
    let mut towns = small_network();
    towns.centers[0].reach_m = 8000.;
    d.height = Box::new(|[x, y]| {
        let walls = 0.03 + 0.16 * (-((x - 5600.) / 75.).powi(2)).exp();
        Ok(140. - (x - 3000.) * 0.01 + (y - 5000.).abs() * walls)
    });
    let r = straight_river();
    let req = DamRequest {
        id: Id::from_name("reservoir work"),
        reach: r.id,
        settlement: towns.centers[0].id,
        station: 0.65,
        rise_m: 4.,
        name: None,
    };
    let mut c = PlaceControls {
        works: WorksControls {
            dams: vec![req.clone()],
            permit_dams: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let water = WaterNetwork {
        reaches: vec![r.clone()],
        ..Default::default()
    };
    let mut places = RegionalPlaces::default();
    let no_ways = RegionalWays::default();
    assert!(places
        .realize_works(&d, &water, &towns, &no_ways, &c)
        .is_err());
    c.works.permit_dams = true;
    let road = Way {
        id: Id::from_name("old road"),
        from: req.settlement,
        to: Id::from_name("other"),
        geometry: line(&[[5430., 4500.], [5430., 5500.]]),
        mode: Passage::Road,
        use_weight: 1.,
        crossings: vec![],
        causes: vec![],
    };
    let blocked = RegionalWays {
        segments: vec![road],
        ..Default::default()
    };
    assert!(places
        .realize_works(&d, &water, &towns, &blocked, &c)
        .unwrap_err()
        .contains("protected"));
    assert!(places.dams.is_empty() && places.earthworks.is_empty());
    places
        .realize_works(&d, &water, &towns, &no_ways, &c)
        .unwrap();
    check_reservoir(&k, &places, &water, &r);
    let mut pinned = water.clone();
    pinned.reaches[0].pinned = true;
    assert!(RegionalPlaces::default()
        .realize_works(&d, &pinned, &towns, &no_ways, &c)
        .is_err());
    d.height = Box::new(|_| Ok(85.));
    assert!(RegionalPlaces::default()
        .realize_works(&d, &water, &towns, &no_ways, &c)
        .is_err());
}
fn check_reservoir(
    k: &dyn SpatialKernel,
    places: &RegionalPlaces,
    water: &WaterNetwork,
    r: &Reach,
) {
    let dam = &places.dams[0];
    let sill = dam.reservoir.spill.unwrap();
    assert!(dam.reservoir.stage_m > r.stages_m[1] + 5.);
    assert!(k.area(&dam.reservoir.geometry).unwrap() > 10. * k.area(&dam.footprint).unwrap());
    let covers = |p: Point| {
        k.relation(&dam.reservoir.geometry, &point(p), Predicate::Covers)
            .unwrap()
    };
    assert!(covers([5475., 5045.]));
    assert!(!covers([5240., 5060.]));
    assert!(!covers([5800., 5000.]));
    assert!(
        Earthworks::new(k, &places.earthworks)
            .unwrap()
            .displacement(sill)
            .unwrap()
            > 3.
    );
    let effective = places.effective_water(k, water).unwrap();
    let path = effective.downstream(r.id);
    assert_eq!(path.len(), 3);
    assert!(
        path[1].slope < 0.0001
            && path[2].slope > 0.005
            && path[1].stages_m[1] > path[2].stages_m[0] + 3.
    );
    assert_eq!(path[2].outlet.id, r.outlet.id);
}
