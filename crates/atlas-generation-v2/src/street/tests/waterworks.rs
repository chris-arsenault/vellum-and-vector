use super::*;
use crate::hydrology::{Outlet, OutletKind, Reach};

fn mill_town() -> Town {
    let mut town = Town::new();
    town.ways.segments[0].geometry = line([38., 0.], [38., 180.]);
    town.water.reaches.push(Reach {
        id: Id::from_name("brook"),
        pinned: false,
        downstream: None,
        outlet: Outlet {
            id: Id::from_name("coast outlet"),
            kind: OutletKind::Ocean,
            position: [72., 10.],
        },
        geometry: line([72., 140.], [72., 10.]),
        contributing_area_m2: 150e3,
        runoff_m3_s: 2.7,
        perennial: true,
        width_m: 4.,
        depth_m: 1.2,
        stages_m: [20., 12.],
        slope: 8. / 130.,
        metric: true,
    });
    town
}
fn works_inputs(
    t: &Town,
    i: &StreetInputs<'_>,
    use_kind: HoldingUse,
) -> (AccessNetwork, Holdings, Premises) {
    let source = t.ways.segments[0].id;
    let route = Link {
        id: Id::from_name("approach link"),
        from: [38., 20.],
        to: [38., 120.],
        path: vec![[38., 20.], [38., 120.]],
        from_node: Id::from_name("south junction"),
        to_node: Id::from_name("north junction"),
        width_m: 3.,
        kind: StreetKind::Principal,
        source: Some(source),
        inherited: true,
        stairs: false,
        locally_refined: false,
    };
    let area = i
        .neighborhoods(0)
        .unwrap()
        .into_iter()
        .find(|a| a.farm.is_none())
        .unwrap();
    let lot = Holding {
        id: Id::from_name("works plot"),
        area: area.id,
        district: None,
        settlement: area.settlement,
        geometry: rectangle(Bounds(40., 50., 65., 85.)),
        use_kind,
        street: route.id,
        published_way: source,
        entry: [40., 67.],
        bearing: [0., 1.],
        inward: [1., 0.],
        depth_m: 25.,
        frontage_m: 35.,
        corner: false,
        square_facing: false,
        standing: 0.5,
        court_access: false,
    };
    let house = Building {
        id: Id::from_name("house"),
        lot: Id::from_name("home lot"),
        area: area.id,
        street: route.id,
        published_way: source,
        geometry: rectangle(Bounds(24., 43., 32., 56.)),
        entrance: [32., 50.],
        approach: line([36.5, 50.], [32., 50.]),
        use_kind: Occupation::Home,
        form: Form::Tenement,
        premises_kind: Some(PremisesKind::RowTenement),
        trade: None,
        tier: 1,
        standing: 0.35,
        address_number: 1,
        floors: 3,
        capacity: 25,
        households: vec![5, 4, 3, 5, 5],
        condition: 0.8,
        culture: None,
    };
    (
        AccessNetwork {
            links: vec![route],
            areas: vec![area],
            ..Default::default()
        },
        Holdings { lots: vec![lot] },
        Premises {
            buildings: vec![house],
            ..Default::default()
        },
    )
}
fn request_mill() -> ServiceControls {
    ServiceControls {
        permit_water_works: true,
        requests: vec![FacilityRequest {
            id: Id::from_name("flour mill"),
            kind: ServiceKind::Mill,
            near: [40., 67.],
            radius_m: 2.,
            race: Some(MillraceRequest {
                reach: Id::from_name("brook"),
                intake: [72., 93.],
                return_to: [72., 43.],
            }),
        }],
        ..Default::default()
    }
}
#[test]
fn a_requested_mill_diverts_and_returns_part_of_a_real_stream_under_gravity() {
    let t = mill_town();
    let mut urban = t.urban();
    urban.height = &|p| Ok(12. + p[1] * 0.06);
    let i = t.street(&urban, None);
    let (access, h, p) = works_inputs(&t, &i, HoldingUse::WorkYard);
    let works = run_works(&i, &access, &h, &p, 6, &request_mill()).unwrap();
    let race = &works.millraces[0];
    assert!(
        race.stages_m[0] > race.stages_m[1] + 0.6
            && race.flow_m3_s < t.water.reaches[0].runoff_m3_s
    );
    assert!(t
        .k
        .relation(&race.support, &race.channel, Predicate::Covers)
        .unwrap());
    let amended = works.effective_water(&t.k, &t.water).unwrap();
    let operations = works.grade_operations();
    let grade = LocalGrading::new(&t.k, &operations).unwrap();
    assert!(grade.height(race.wheel, 25.).unwrap() < race.stages_m[0]);
    assert_eq!(grade.height([20., 95.], 25.).unwrap(), 25.);
    let channel = amended
        .reaches
        .iter()
        .find(|r| r.id == child(race.mill, "millrace"))
        .unwrap();
    assert_eq!(
        channel.downstream,
        Some(child(race.mill, "tailwater reach"))
    );
    let path = amended.downstream(race.reach);
    assert!(path[1].runoff_m3_s < path[0].runoff_m3_s && path[2].runoff_m3_s > path[1].runoff_m3_s);
    assert!(amended
        .landforms
        .iter()
        .any(|f| f.kind == "mill-intake" && f.cause == race.mill));
    assert!(t.water.landforms.is_empty() && t.water.reaches[0].downstream.is_none());
}
#[test]
fn a_millrace_requires_permission_fall_and_an_unobstructed_right_to_water() {
    let mut t = mill_town();
    let c = request_mill();
    {
        let mut u = t.urban();
        u.height = &|p| Ok(12. + p[1] * 0.06);
        let i = t.street(&u, None);
        let (mut a, h, p) = works_inputs(&t, &i, HoldingUse::WorkYard);
        assert!(run_works(
            &i,
            &a,
            &h,
            &p,
            6,
            &ServiceControls {
                permit_water_works: false,
                ..c.clone()
            }
        )
        .is_err());
        let mut uphill = c.clone();
        let race = uphill.requests[0].race.as_mut().unwrap();
        std::mem::swap(&mut race.intake, &mut race.return_to);
        assert!(run_works(&i, &a, &h, &p, 6, &uphill).is_err());
        a.reserved.push(rectangle(Bounds(59., 40., 62., 105.)));
        assert!(run_works(&i, &a, &h, &p, 6, &c).is_err());
    }
    t.water.reaches[0].pinned = true;
    let mut u = t.urban();
    u.height = &|p| Ok(12. + p[1] * 0.06);
    let i = t.street(&u, None);
    let (a, h, p) = works_inputs(&t, &i, HoldingUse::WorkYard);
    assert!(run_works(&i, &a, &h, &p, 6, &c).is_err());
}
#[test]
fn the_race_does_not_consume_a_neighbors_holding() {
    let town = mill_town();
    let mut u = town.urban();
    u.height = &|p| Ok(12. + p[1] * 0.06);
    let i = town.street(&u, None);
    let (a, mut h, p) = works_inputs(&town, &i, HoldingUse::WorkYard);
    let c = request_mill();
    h.lots.push(Holding {
        id: Id::from_name("neighbor"),
        geometry: rectangle(Bounds(66., 35., 68., 102.)),
        entry: [67., 87.],
        use_kind: HoldingUse::Garden,
        ..h.lots[0].clone()
    });
    assert!(run_works(&i, &a, &h, &p, 6, &c).is_err());
}
#[test]
fn a_watchhouse_serves_an_inhabited_external_approach_and_keeps_the_road_clear() {
    let t = mill_town();
    let u = t.urban();
    let i = t.street(&u, None);
    let (mut access, h, p) = works_inputs(&t, &i, HoldingUse::Civic);
    let c = ServiceControls {
        defenses: 0.9,
        requests: vec![FacilityRequest {
            id: Id::from_name("west watch"),
            kind: ServiceKind::Watchpost,
            near: [40., 67.],
            radius_m: 2.,
            race: None,
        }],
        ..Default::default()
    };
    let works = run_works(&i, &access, &h, &p, 6, &c).unwrap();
    let watch = &works.sites[0];
    assert!(
        watch.kind == ServiceKind::Watchpost
            && watch.evidence == Some(t.ways.segments[0].id)
            && !watch.service_users.is_empty()
    );
    assert!(
        t.k.distance(&watch.geometry, &access.links[0].axis())
            .unwrap()
            > access.links[0].width_m * 0.5
    );
    assert!(run_works(
        &i,
        &access,
        &h,
        &p,
        6,
        &ServiceControls {
            defenses: 0.,
            ..c.clone()
        }
    )
    .is_err());
    access.links[0].inherited = false;
    assert!(run_works(&i, &access, &h, &p, 6, &c).is_err());
}
#[test]
fn a_facility_on_its_existing_frontage_can_use_a_point_approach() {
    let t = mill_town();
    let u = t.urban();
    let i = t.street(&u, None);
    let (a, mut h, p) = works_inputs(&t, &i, HoldingUse::Civic);
    h.lots[0].entry = [52.5, 67.5];
    let c = ServiceControls {
        requests: vec![FacilityRequest {
            id: Id::from_name("meeting place"),
            kind: ServiceKind::Common,
            near: h.lots[0].entry,
            radius_m: 1.,
            race: None,
        }],
        ..Default::default()
    };
    let works = run_works(&i, &a, &h, &p, 7, &c).unwrap();
    let work = &works.sites[0];
    assert!(matches!(
        passage(h.lots[0].entry, work.entry),
        Geometry::Point { .. }
    ));
}
