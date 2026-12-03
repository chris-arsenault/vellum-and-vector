use super::*;
use crate::{
    crafts::PracticeKind,
    ecology::{Cover, CoverKind, CoverObject, ObjectKind, Patch, StandSample},
    hydrology::{Earthworks, Outlet, OutletKind, Reach, WaterNetwork},
};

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
        sample: &farm,
    };
    let mut d = domain(&k, &env, Bounds(0., 0., 10000., 10000.), Detail::Region);
    let mut towns = small_network(&d);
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
    assert!(k
        .relation(
            &dam.reservoir.geometry,
            &point([5475., 5045.]),
            Predicate::Covers
        )
        .unwrap());
    assert!(!k
        .relation(
            &dam.reservoir.geometry,
            &point([5240., 5060.]),
            Predicate::Covers
        )
        .unwrap());
    assert!(!k
        .relation(
            &dam.reservoir.geometry,
            &point([5800., 5000.]),
            Predicate::Covers
        )
        .unwrap());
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

#[test]
fn local_game_peat_and_springs_support_distinct_trades() {
    let k = NativeGeos::new(0.001).unwrap();
    for (kind, trade) in [
        (OpportunityKind::Game, Trade::Hunting),
        (OpportunityKind::Peat, Trade::Peat),
        (OpportunityKind::Spring, Trade::Water),
    ] {
        let inputs = [Opportunity {
            id: Id::from_name("local natural resource"),
            kind,
            geometry: point([7600., 3800.]),
            strength: 1.,
        }];
        let env = CivilInputs {
            opportunities: &inputs,
            rivers: &[],
            sample: &farm,
        };
        let d = domain(&k, &env, Bounds(0., 0., 10000., 10000.), Detail::Region);
        let towns = small_network(&d);
        let economy = run_economy(
            &d,
            &towns,
            &Default::default(),
            9,
            &EconomyControls {
                specialization: 1.,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        let mine = economy
            .livelihoods
            .iter()
            .find(|l| l.settlement == Id::from_name("Mines"))
            .unwrap();
        assert_eq!(mine.trade, trade);
        assert!(mine.practices.is_empty());
    }
}

#[test]
fn cultivating_a_wooded_tract_preserves_the_pinned_grove_and_tree() {
    let k = NativeGeos::new(0.001).unwrap();
    let woods = Patch {
        id: Id::from_name("woods"),
        source: None,
        geometry: rectangle(Bounds(0., 0., 100., 100.)),
        value: StandSample {
            kind: CoverKind::Woodland,
            abundance: 0.9,
            woodland: 1.,
            maturity: 0.6,
            disturbance: 0.,
            fungal: 0.,
            canopy: None,
            ground: None,
            fungus: None,
        },
        scale_m: 100.,
        seed: 3,
        pinned: false,
    };
    let grove = Patch {
        id: Id::from_name("kept grove"),
        geometry: rectangle(Bounds(40., 40., 60., 60.)),
        pinned: true,
        ..woods.clone()
    };
    let kept = CoverObject {
        id: Id::from_name("old oak"),
        stand: woods.id,
        kind: ObjectKind::Tree,
        point: [20., 20.],
        crown_m: 4.,
        height_m: 12.,
        pinned: true,
    };
    let other = CoverObject {
        id: Id::from_name("tree"),
        point: [30., 30.],
        pinned: false,
        ..kept.clone()
    };
    let cover = Cover::of_stands(vec![woods, grove], vec![kept.clone(), other]);
    let t = Tract {
        id: Id::from_name("working field"),
        settlement: Id::from_name("town"),
        geometry: rectangle(Bounds(10., 10., 70., 80.)),
        use_kind: LandUse::Arable,
        intensity: 0.9,
        access: [70., 70.],
    };
    let mut land = WorkingLand {
        tracts: vec![t.clone()],
        ..Default::default()
    };
    land.realize_clearing(&k, &cover, &Default::default())
        .unwrap();
    assert!(land.clearings.is_empty());
    land.realize_clearing(
        &k,
        &cover,
        &LandUseControls {
            permit_clearing: true,
            ..Default::default()
        },
    )
    .unwrap();
    let mut effective = cover;
    for change in &land.clearings {
        assert_eq!(change.cause, t.id);
        effective = effective.amended(&k, change).unwrap();
    }
    assert!(effective.objects.iter().any(|o| o.id == kept.id));
    assert_eq!(effective.objects.len(), 1);
    let query = effective.query(&k).unwrap();
    assert_eq!(
        query.at([30., 30.]).unwrap().unwrap().kind,
        CoverKind::Clearing
    );
    assert_eq!(
        query.at([45., 45.]).unwrap().unwrap().kind,
        CoverKind::Woodland
    );
    assert_eq!(
        query.at([90., 90.]).unwrap().unwrap().kind,
        CoverKind::Woodland
    );
}

#[test]
fn burial_and_maintained_boundaries_bind_to_practices_and_quarries_excavate_dry_ground() {
    let k = NativeGeos::new(0.001).unwrap();
    let mineral = Opportunity {
        id: Id::from_name("rock face"),
        geometry: point([7400., 3800.]),
        kind: OpportunityKind::Mineral,
        strength: 1.,
    };
    let env = CivilInputs {
        opportunities: std::slice::from_ref(&mineral),
        rivers: &[],
        sample: &farm,
    };
    let d = domain(&k, &env, Bounds(0., 0., 10000., 10000.), Detail::Region);
    let mut towns = small_network(&d);
    let town = towns
        .centers
        .iter_mut()
        .find(|t| t.id == Id::from_name("Mines"))
        .unwrap();
    town.reach_m = 5000.;
    town.envelope = rectangle(Bounds(7570., 3770., 7630., 3830.));
    let req = |kind, name: &str| PlaceRequest {
        settlement: town.id,
        kind,
        name: name.into(),
        near: None,
        within_m: 0.,
    };
    let burial = Id::from_name("documented burial deposit");
    let c = PlaceControls {
        density: 0.,
        mass_burials: vec![MassBurial {
            id: burial,
            settlement: town.id,
            name: None,
            geometry: rectangle(Bounds(7000., 4000., 7050., 4020.)),
            strength: 0.8,
        }],
        requests: vec![
            req(PlaceKind::BurialGround, "Barrows"),
            req(PlaceKind::Sanctuary, "Sanctuary"),
            req(PlaceKind::Quarry, "North face"),
        ],
        works: WorksControls {
            permit_excavation: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let faith = Id::from_name("local faith");
    let cultures = Cultures {
        communities: vec![Community {
            settlement: town.id,
            center: town.center,
            affiliation: Affiliation::Faith,
            members: vec![(faith, 1.)],
            secondary_languages: vec![],
        }],
        identities: vec![],
    };
    let ways = RegionalWays::default();
    let (economy, realms) = (Economy::default(), Realms::default());
    let up = Upstream::of(RegionalPlaces::ID)
        .with(&towns)
        .with(&economy)
        .with(&cultures)
        .with(&realms)
        .with(&ways);
    let mut places = RegionalPlaces::generate(&d, &up, 5, &c, None).unwrap();
    let practices = places.practices(&k, &cultures).unwrap();
    assert!(practices
        .iter()
        .any(|p| p.kind == PracticeKind::MaintainedBoundary && p.evidence == faith));
    assert!(practices
        .iter()
        .any(|p| p.kind == PracticeKind::DeathSite && p.evidence == burial));
    assert!(practices
        .iter()
        .filter(|p| p.kind == PracticeKind::DeathSite)
        .all(|p| p.evidence == burial));
    for site in &mut places.sites {
        site.condition = 0.;
    }
    assert!(places
        .practices(&k, &cultures)
        .unwrap()
        .iter()
        .all(|p| p.kind == PracticeKind::DeathSite));
    let water = WaterNetwork::default();
    places.realize_works(&d, &water, &towns, &ways, &c).unwrap();
    let quarry = places
        .sites
        .iter()
        .find(|s| s.kind == PlaceKind::Quarry)
        .unwrap();
    let change = places
        .earthworks
        .iter()
        .find(|a| a.cause == quarry.id)
        .unwrap();
    let center = xy(k.interior_position(&change.axis).unwrap());
    let terrain = Earthworks::new(&k, &places.earthworks).unwrap();
    assert!(terrain.displacement(center).unwrap() < -2.);
    assert!(terrain.displacement([8000., 4000.]).unwrap().abs() < 0.01);
}
