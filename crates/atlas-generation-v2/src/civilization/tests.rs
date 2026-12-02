use super::*;
use crate::geography::Owned;
use atlas_gis::geometry::NativeGeos;
mod works;

fn run_land(
    d: &Domain<'_>,
    s: &Settlements,
    seed: u64,
    c: &LandUseControls,
    parent: Option<&WorkingLand>,
) -> Result<WorkingLand, String> {
    WorkingLand::generate(d, &Upstream::of(WorkingLand::ID).with(s), seed, c, parent)
}
fn run_economy(
    d: &Domain<'_>,
    s: &Settlements,
    land: &WorkingLand,
    seed: u64,
    c: &EconomyControls,
    parent: Option<&Economy>,
) -> Result<Economy, String> {
    let up = Upstream::of(Economy::ID).with(s).with(land);
    Economy::generate(d, &up, seed, c, parent)
}
fn run_cultures(
    d: &Domain<'_>,
    s: &Settlements,
    e: &Economy,
    seed: u64,
    c: &CultureControls,
    parent: Option<&Cultures>,
) -> Result<Cultures, String> {
    let up = Upstream::of(Cultures::ID).with(s).with(e);
    Cultures::generate(d, &up, seed, c, parent)
}

fn domain<'a>(
    k: &'a dyn SpatialKernel,
    inputs: &'a CivilInputs<'a>,
    frame: Bounds,
    detail: Detail,
) -> Domain<'a> {
    let outline = rectangle(frame);
    Domain {
        kernel: k,
        frame,
        detail,
        lineage: Lineage::of_world(42),
        inputs,
        land: Some(k.prepare_area(&outline).unwrap()),
        outline,
        water: k
            .index(
                &inputs
                    .rivers
                    .iter()
                    .map(|r| r.geometry.clone())
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
        evidence: k
            .index(
                &inputs
                    .opportunities
                    .iter()
                    .map(|r| r.geometry.clone())
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
        height: Box::new(|_| Ok(100.)),
        shore: Box::new(|p| Ok(p[1] + 3000.)),
        wrap: None,
    }
}
fn farm(_: Point) -> Result<Ground, String> {
    Ok(Ground {
        fertility: 0.91,
        woodland: 0.13,
        hazard: 0.,
    })
}
fn fixed(name: &str, p: Point) -> SettlementRequest {
    SettlementRequest {
        id: Id::from_name(name),
        name: name.into(),
        center: p,
        radius_m: 0.,
        role: None,
        census: None,
        envelope: None,
        siting: Siting::Anywhere,
    }
}
fn small_network(d: &Domain<'_>) -> Settlements {
    Settlements::generate(
        d,
        1,
        &SettlementControls {
            abundance: 0.,
            requests: vec![
                fixed("Estuary", [2000., 4200.]),
                fixed("Mines", [7600., 3800.]),
                fixed("Fields", [4500., 8000.]),
                fixed("Landing", [8500., 8500.]),
            ],
            ..Default::default()
        },
        None,
    )
    .unwrap()
}

#[test]
fn lake_shores_leave_open_water_outside_inhabited_and_working_ground() {
    let k = NativeGeos::new(0.001).unwrap();
    let lake = rectangle(Bounds(5000., 3500., 5900., 6000.));
    let waters = [Waterway {
        id: Id::from_name("lake"),
        geometry: lake.clone(),
        outlet: None,
        discharge: 0.,
    }];
    let env = CivilInputs {
        rivers: &waters,
        opportunities: &[],
        sample: &farm,
    };
    let d = domain(&k, &env, Bounds(0., 0., 10000., 10000.), Detail::Region);
    let controls = SettlementControls {
        abundance: 0.,
        requests: vec![fixed("Lakeside", [4980., 4500.])],
        ..Default::default()
    };
    let town = Settlements::generate(&d, 4, &controls, None).unwrap();
    assert!(k.area(&town.centers[0].envelope).unwrap() > 10000.);
    assert!(
        k.intersection_areas(&lake, &[town.centers[0].envelope.clone()])
            .unwrap()[0]
            < 1.
    );
    let farms = run_land(
        &d,
        &town,
        30,
        &LandUseControls {
            extent: 1.,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let shapes = farms
        .tracts
        .iter()
        .map(|t| t.geometry.clone())
        .collect::<Vec<_>>();
    assert!(shapes.len() >= 2);
    assert!(k
        .intersection_areas(&lake, &shapes)
        .unwrap()
        .iter()
        .all(|area| *area < 1.));
    let on_water = SettlementControls {
        requests: vec![fixed("Submerged centre", [5400., 4500.])],
        ..Default::default()
    };
    assert!(Settlements::generate(&d, 4, &on_water, None).is_err());
}

#[test]
fn occupation_retains_rural_support_and_places_required_city_between_two_actual_reaches() {
    let k = NativeGeos::new(0.001).unwrap();
    let rivers = [3400., 6600.].map(|x| Waterway {
        id: Id::from_name(&format!("{x}")),
        geometry: line(&[[x, 0.], [x, 10000.]]),
        outlet: None,
        discharge: 35.,
    });
    let env = CivilInputs {
        rivers: &rivers,
        opportunities: &[],
        sample: &farm,
    };
    let d = domain(&k, &env, Bounds(0., 0., 10000., 10000.), Detail::World);
    let requirement = Siting::BetweenRivers {
        first: rivers[0].id,
        second: rivers[1].id,
        radius_m: 1800.,
    };
    let mut site = fixed("Between Waters", [5000., 4500.]);
    site.siting = requirement;
    site.census = Some(5000);
    let c = SettlementControls {
        requests: vec![site.clone()],
        ..Default::default()
    };
    let inhabited = Settlements::generate(&d, 7, &c, None).unwrap();
    let sparse = Settlements::generate(
        &d,
        7,
        &SettlementControls {
            abundance: 0.08,
            ..c.clone()
        },
        None,
    )
    .unwrap();
    assert!(inhabited.centers.len() > sparse.centers.len() * 2);
    let city = inhabited.centers.iter().find(|s| s.id == site.id).unwrap();
    assert_eq!(city.census, Some(5000));
    assert!(inhabited.intensity(city.center) > 0.5);
    let child = domain(&k, &env, Bounds(4000., 3500., 6000., 5500.), Detail::City);
    let child = Settlements::generate(&child, 29, &Default::default(), Some(&inhabited)).unwrap();
    assert!(child
        .centers
        .iter()
        .any(|s| s.id == site.id && s.census == Some(5000)));
    site.center = [1000., 4400.];
    assert!(Settlements::generate(
        &d,
        7,
        &SettlementControls {
            requests: vec![site],
            ..Default::default()
        },
        None
    )
    .is_err());
}

#[test]
fn farms_respect_open_land_and_trade_uses_local_opportunities_and_real_partners() {
    let k = NativeGeos::new(0.001).unwrap();
    let ore = Opportunity {
        id: Id::from_name("iron seam"),
        geometry: point([7500., 3790.]),
        kind: OpportunityKind::Mineral,
        strength: 1.,
    };
    let forest = Opportunity {
        id: Id::from_name("silvan spring"),
        geometry: point([7540., 3800.]),
        kind: OpportunityKind::Greenwood,
        strength: 1.,
    };
    let sources = [ore, forest];
    let env = CivilInputs {
        rivers: &[],
        opportunities: &sources,
        sample: &farm,
    };
    let d = domain(&k, &env, Bounds(0., 0., 10000., 10000.), Detail::Region);
    let sites = small_network(&d);
    let protected = rectangle(Bounds(4550., 0., 5240., 10000.));
    let c = LandUseControls {
        extent: 1.,
        protected: vec![protected.clone()],
        ..Default::default()
    };
    let farms = run_land(&d, &sites, 19, &c, None).unwrap();
    assert!(farms.tracts.len() > sites.centers.len());
    let shapes = farms
        .tracts
        .iter()
        .map(|t| t.geometry.clone())
        .collect::<Vec<_>>();
    assert!(k
        .intersection_areas(&protected, &shapes)
        .unwrap()
        .iter()
        .all(|area| *area < 1.));
    assert!(
        run_land(&d, &sites, 19, &LandUseControls { extent: 0., ..c }, None)
            .unwrap()
            .tracts
            .is_empty()
    );
    let mines = Id::from_name("Mines");
    let fields = Id::from_name("Fields");
    let e = run_economy(
        &d,
        &sites,
        &farms,
        311,
        &EconomyControls {
            roles: BTreeMap::from([(mines, Trade::Ore), (fields, Trade::Grain)]),
            partners: vec![(mines, fields)],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(e
        .exchanges
        .iter()
        .any(|x| x.from == mines && x.to == fields && x.cargo == Trade::Ore));
    let mine = e
        .livelihoods
        .iter()
        .find(|m| m.settlement == mines)
        .unwrap();
    assert!(mine
        .practices
        .contains(&(OpportunityKind::Greenwood, sources[1].id)));
    assert!(e
        .livelihoods
        .iter()
        .find(|m| m.settlement == fields)
        .unwrap()
        .practices
        .is_empty());
}

#[test]
fn communities_cross_jurisdictions_and_a_required_journey_serves_an_evidenced_quarry() {
    let k = NativeGeos::new(0.001).unwrap();
    let ore = Opportunity {
        id: Id::from_name("granite face"),
        geometry: point([7610., 3800.]),
        kind: OpportunityKind::Mineral,
        strength: 0.9,
    };
    let sources = [ore];
    let env = CivilInputs {
        opportunities: &sources,
        rivers: &[],
        sample: &farm,
    };
    let d = domain(&k, &env, Bounds(0., 0., 10000., 10000.), Detail::World);
    let s = small_network(&d);
    let mines = Id::from_name("Mines");
    let fields = Id::from_name("Fields");
    let e = run_economy(
        &d,
        &s,
        &Default::default(),
        44,
        &EconomyControls {
            partners: vec![(mines, fields)],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let tongue = Id::from_name("river speech");
    let cultures = run_cultures(
        &d,
        &s,
        &e,
        4,
        &CultureControls {
            homelands: vec![Homeland {
                id: tongue,
                kind: Affiliation::Language,
                name: "River speech".into(),
                seat: mines,
                family: None,
            }],
            enclaves: BTreeMap::from([(fields, vec![tongue])]),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(cultures.communities.iter().any(|c| c.settlement == fields
        && c.members
            .iter()
            .any(|(id, share)| *id == tongue && *share > 0.15)));
    let realms = Realms::generate(
        &d,
        &Upstream::of(Realms::ID).with(&s).with(&e).with(&cultures),
        7,
        &RealmControls {
            independent: vec![mines, fields],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(realms
        .polities
        .iter()
        .filter(|r| r.capital == mines || r.capital == fields)
        .all(|r| r.controlled.contains(&r.capital)));
    let barrier = rectangle(Bounds(5480., 4000., 6620., 7150.));
    let ways = RegionalWays::generate(
        &d,
        &Upstream::of(RegionalWays::ID)
            .with(&s)
            .with(&e)
            .with(&realms),
        13,
        &WayControls {
            required: vec![(mines, fields)],
            protected: vec![barrier.clone()],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let route = ways
        .journeys
        .iter()
        .find(|j| (j.from == mines && j.to == fields) || (j.to == mines && j.from == fields))
        .unwrap();
    assert!(route.segments.len() >= 2);
    assert!(ways.segments.iter().all(|w| !k
        .relation(&w.geometry, &barrier, Predicate::Intersects)
        .unwrap()));
    let request = PlaceRequest {
        settlement: mines,
        kind: PlaceKind::Quarry,
        name: "North face".into(),
        near: Some([7610., 3800.]),
        within_m: 50.,
    };
    let places = RegionalPlaces::generate(
        &d,
        &Upstream::of(RegionalPlaces::ID)
            .with(&s)
            .with(&e)
            .with(&cultures)
            .with(&realms)
            .with(&ways),
        42,
        &PlaceControls {
            requests: vec![request],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let face = places
        .sites
        .iter()
        .find(|p| p.name.as_deref() == Some("North face"))
        .unwrap();
    assert!(face.evidence.contains(&sources[0].id) && face.access.is_some());
}
