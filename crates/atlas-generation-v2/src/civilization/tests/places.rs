use super::*;
use crate::{
    civilization::{
        catalogues::places::{BATTLEFIELD_BRINE, CATASTROPHE_RUIN_BRINE},
        chronicle::{
            ActivatedPlace, ChronicleEvent, Era, EventKind, PlaceRole, PlaceStatus, WorldChronicle,
        },
    },
    crafts::{Magic, PracticeKind},
    ecology::{Commodity, CoverKind, ResourceKind, ResourceSite, Resources},
    hydrology::WaterNetwork,
};
use atlas_map::{regions::rectangle, spatial::Predicate, Bounds, Id};

fn make_town(name: &str, center: Point, order: Order, census: u64) -> Settlement {
    Settlement {
        name: Some(name.into()),
        order,
        census: Some(census),
        reach_m: 12_000.,
        development: 0.8,
        ..Settlement::new(
            Id::from_name(name),
            center,
            rectangle(Bounds(
                center[0] - 500.,
                center[1] - 500.,
                center[0] + 500.,
                center[1] + 500.,
            )),
        )
    }
}

#[derive(Default)]
struct TestFixture {
    water: WaterNetwork,
    resources: Resources,
    cultures: Cultures,
    chronicle: Option<WorldChronicle>,
    settlements: Settlements,
    economy: Economy,
    realms: Realms,
    ways: RegionalWays,
}

impl TestFixture {
    fn inputs<'a>(&'a self, magic: &'a Magic<'a>) -> PlacesInputs<'a> {
        PlacesInputs {
            water: &self.water,
            resources: &self.resources,
            magic,
            cultures: &self.cultures,
            chronicle: self.chronicle.as_ref(),
            settlements: &self.settlements,
            economy: &self.economy,
            realms: &self.realms,
            ways: &self.ways,
        }
    }
}

/// Landmarks near the coastline clip to dry land (`d.dry`), never spilling into sea.
#[test]
fn landmarks_clip_to_dry_land_not_outline() {
    let k = NativeGeos::new(0.01).unwrap();
    let env = CivilInputs {
        rivers: &[],
        opportunities: &[],
    };
    let frame = Bounds(0., 0., 200_000., 200_000.);
    let dry_land = rectangle(Bounds(0., 0., 100_000., 200_000.));
    let mut d = domain(&k, &env, frame, Detail::World);
    d.land = Some(k.prepare_area(&dry_land).unwrap());

    let mut port = make_town("Saltport", [99_500., 100_000.], Order::City, 80_000);
    port.functions.push(SettlementRole::Port);
    let fx = TestFixture {
        settlements: Settlements::of(vec![port]),
        ..Default::default()
    };
    let magic = Magic::from_products(vec![]);
    let inputs = fx.inputs(&magic);
    let places = RegionalPlaces::generate(&d, &inputs, 7, &PlaceControls::default(), None).unwrap();
    let harbor = places
        .sites
        .iter()
        .find(|s| s.kind == PlaceKind::Harbor)
        .expect("major port gets a harbour");
    assert!(
        k.relation(&dry_land, &harbor.geometry, Predicate::Covers)
            .unwrap(),
        "harbour geometry must stay within dry land"
    );
}

/// A long Region highway produces multiple distinct waystations (no ID collision), while
/// World scale omits routine waystations via `WorldScope::RegionOnly`.
#[test]
fn region_highway_emits_multiple_waystations_and_world_omits_them() {
    let k = NativeGeos::new(0.01).unwrap();
    let env = CivilInputs {
        rivers: &[],
        opportunities: &[],
    };
    let frame = Bounds(0., 0., 300_000., 100_000.);
    let west = make_town("Westgate", [20_000., 50_000.], Order::City, 60_000);
    let east = make_town("Eastgate", [280_000., 50_000.], Order::City, 60_000);
    let highway = Way {
        id: Id::from_name("kings-road"),
        from: west.id,
        to: east.id,
        geometry: line(&[
            [20_000., 50_000.],
            [80_000., 50_000.],
            [140_000., 50_000.],
            [200_000., 50_000.],
            [280_000., 50_000.],
        ]),
        mode: Passage::Highway,
        use_weight: 3.5,
        crossings: vec![],
        causes: vec![],
    };
    let fx = TestFixture {
        settlements: Settlements::of(vec![west, east]),
        ways: RegionalWays {
            segments: vec![highway],
            passes: vec![Pass {
                id: Id::from_name("col-pass"),
                way: Id::from_name("kings-road"),
                point: [150_000., 50_000.],
                height_m: 1_800.,
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let magic = Magic::from_products(vec![]);
    let inputs = fx.inputs(&magic);

    let d_world = domain(&k, &env, frame, Detail::World);
    let world =
        RegionalPlaces::generate(&d_world, &inputs, 11, &PlaceControls::default(), None).unwrap();
    assert_eq!(
        world
            .sites
            .iter()
            .filter(|s| s.kind == PlaceKind::Waystation)
            .count(),
        0,
        "World scale omits routine waystations"
    );
    assert!(
        world
            .sites
            .iter()
            .any(|s| s.kind == PlaceKind::Fortress && dist(s.center, [150_000., 50_000.]) < 2_000.),
        "RegionalWays::passes spawns a pass fortress"
    );

    let d_region = domain(&k, &env, frame, Detail::Region);
    let region =
        RegionalPlaces::generate(&d_region, &inputs, 11, &PlaceControls::default(), None).unwrap();
    let ws_count = region
        .sites
        .iter()
        .filter(|s| s.kind == PlaceKind::Waystation)
        .count();
    assert!(
        ws_count >= 3,
        "expected >= 3 distinct waystations along 260 km highway, got {ws_count}"
    );
}

/// WorldChronicle ruined seats produce PlaceKind::Ruin (condition 0.0) and feed DeathSite
/// practices into magic-barrows; rival battlefields also feed DeathSite practices; ruined
/// settlements never spawn active academies or halls.
#[test]
fn chronicle_ruins_and_rival_battlefields_feed_barrows_and_skip_active_halls() {
    let k = NativeGeos::new(0.01).unwrap();
    let env = CivilInputs {
        rivers: &[],
        opportunities: &[],
    };
    let frame = Bounds(0., 0., 300_000., 200_000.);
    let d = domain(&k, &env, frame, Detail::World);

    let cap_a = make_town("Aurelia", [60_000., 100_000.], Order::City, 90_000);
    let cap_b = make_town("Boreas", [240_000., 100_000.], Order::City, 85_000);
    let mut fallen = make_town("Old Ash", [150_000., 160_000.], Order::City, 70_000);
    fallen.status = PlaceStatus::Ruined;
    fallen.functions.push(SettlementRole::Archive);

    let realm_a = Id::from_name("realm-a");
    let realm_b = Id::from_name("realm-b");
    let realms = Realms {
        polities: vec![
            Polity {
                id: realm_a,
                capital: cap_a.id,
                center: cap_a.center,
                form: Form::Kingdom,
                people: Some(Id::from_name("folk-a")),
                territory: rectangle(Bounds(0., 0., 145_000., 200_000.)),
                claim: rectangle(Bounds(0., 0., 170_000., 200_000.)),
                seats: vec![cap_a.id],
                controlled: vec![cap_a.id],
                contested: vec![cap_b.id],
                relations: vec![(realm_b, Relation::Rival)],
                causes: vec![],
                authority: None,
                levy: None,
                predecessor: None,
                hold_points: Default::default(),
                bounds: Some(Bounds(0., 0., 145_000., 200_000.)),
            },
            Polity {
                id: realm_b,
                capital: cap_b.id,
                center: cap_b.center,
                form: Form::Kingdom,
                people: Some(Id::from_name("folk-b")),
                territory: rectangle(Bounds(155_000., 0., 300_000., 200_000.)),
                claim: rectangle(Bounds(130_000., 0., 300_000., 200_000.)),
                seats: vec![cap_b.id],
                controlled: vec![cap_b.id],
                contested: vec![cap_a.id],
                relations: vec![(realm_a, Relation::Rival)],
                causes: vec![],
                authority: None,
                levy: None,
                predecessor: None,
                hold_points: Default::default(),
                bounds: Some(Bounds(155_000., 0., 300_000., 200_000.)),
            },
        ],
        ..Default::default()
    };
    let war_road = Way {
        id: Id::from_name("border-road"),
        from: cap_a.id,
        to: cap_b.id,
        geometry: line(&[
            [60_000., 100_000.],
            [150_000., 100_000.],
            [240_000., 100_000.],
        ]),
        mode: Passage::Highway,
        use_weight: 3.0,
        crossings: vec![],
        causes: vec![],
    };
    let chronicle = WorldChronicle {
        places: vec![ActivatedPlace {
            id: fallen.id,
            locus_id: Id::from_name("locus-ash"),
            at: fallen.center,
            primary_role: PlaceRole::HomelandSeat,
            roles: vec![PlaceRole::HomelandSeat],
            status: PlaceStatus::Ruined,
            founded_era: Era::Homelands,
            primary_people: Some(Id::from_name("folk-old")),
            peoples: vec![Id::from_name("folk-old")],
            presence: vec![],
            substrate_language: None,
            realm: None,
            rivals: vec![],
            pinned: false,
            name: Some("Old Ash".into()),
            requested_census: None,
            requested_envelope: None,
            site_qualities: vec![],
            causes: vec![],
            events: vec![ChronicleEvent {
                era: Era::ContactAndEmpires,
                years_ago: 900,
                place: fallen.id,
                kind: EventKind::Ruined {
                    cause: "plague and fire".into(),
                    threat_id: None,
                },
                summary: "Fell to plague and fire".into(),
            }],
            centrality: 2,
        }],
        ..Default::default()
    };

    let fx = TestFixture {
        settlements: Settlements::of(vec![cap_a, cap_b, fallen.clone()]),
        chronicle: Some(chronicle),
        realms,
        ways: RegionalWays {
            segments: vec![war_road],
            ..Default::default()
        },
        ..Default::default()
    };
    let magic = Magic::from_products(vec![]);
    let inputs = fx.inputs(&magic);

    let places =
        RegionalPlaces::generate(&d, &inputs, 42, &PlaceControls::default(), None).unwrap();
    // Ruined city must NOT receive an active academy.
    assert!(
        !places
            .sites
            .iter()
            .any(|s| s.settlement == fallen.id && s.kind == PlaceKind::Academy),
        "ruined settlement must not spawn an active academy"
    );
    // Ruined chronicle seat produces PlaceKind::Ruin with condition == 0.
    let ruin = places
        .sites
        .iter()
        .find(|s| s.kind == PlaceKind::Ruin && s.name.as_deref() == Some("Old Ash"))
        .expect("chronicle ruin emitted");
    assert_eq!(ruin.condition, 0.);
    assert!(ruin.purpose.contains("plague and fire"));

    // Rival battlefield sits near the border road midpoint [150_000, 100_000].
    let battle = places
        .sites
        .iter()
        .find(|s| s.kind == PlaceKind::Battlefield)
        .expect("rival battlefield emitted");
    assert!(
        dist(battle.center, [150_000., 100_000.]) < 5_000.,
        "battlefield should anchor on the road seam between rivals, got {:?}",
        battle.center
    );

    // Both battlefield and catastrophe ruin emit DeathSite practices into magic-barrows.
    let practices = places.practices(&k, &fx.settlements, &fx.cultures).unwrap();
    let deaths: Vec<f64> = practices
        .iter()
        .filter(|p| p.kind == PracticeKind::DeathSite)
        .map(|p| p.strength)
        .collect();
    assert!(
        deaths.iter().any(|&s| (s - BATTLEFIELD_BRINE).abs() < 1e-6),
        "battlefield must emit DeathSite practice: {deaths:?}"
    );
    assert!(
        deaths
            .iter()
            .any(|&s| (s - CATASTROPHE_RUIN_BRINE).abs() < 1e-6),
        "catastrophe ruin must emit DeathSite practice: {deaths:?}"
    );
}

/// Surface placer mines and quarries both cut ground (`QuarryExcavation`) and emit
/// `CoverChange` clearings, whereas underground vein mines leave ground and cover intact.
#[test]
fn placer_and_quarry_excavate_and_clear_cover_while_vein_mine_stays_underground() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 100_000., 100_000.);

    let town = make_town("Oretown", [50_000., 50_000.], Order::City, 50_000);
    let quarry_id = Id::from_name("stone-face");
    let placer_id = Id::from_name("gold-placer");
    let vein_id = Id::from_name("deep-iron");
    let box_at = |p: Point| {
        rectangle(Bounds(
            p[0] - 2_000.,
            p[1] - 2_000.,
            p[0] + 2_000.,
            p[1] + 2_000.,
        ))
    };

    let quarry_geom = box_at([56_000., 50_000.]);
    let placer_geom = box_at([44_000., 50_000.]);
    let vein_geom = box_at([50_000., 56_000.]);

    let opps = vec![
        Opportunity {
            id: quarry_id,
            geometry: quarry_geom.clone(),
            kind: OpportunityKind::Mineral,
            strength: 0.9,
        },
        Opportunity {
            id: placer_id,
            geometry: placer_geom.clone(),
            kind: OpportunityKind::Mineral,
            strength: 0.9,
        },
        Opportunity {
            id: vein_id,
            geometry: vein_geom.clone(),
            kind: OpportunityKind::Mineral,
            strength: 0.9,
        },
    ];
    let env = CivilInputs {
        rivers: &[],
        opportunities: &opps,
    };
    let d = domain(&k, &env, frame, Detail::Region);

    let site =
        |id: Id, kind: ResourceKind, commodity: Commodity, geometry: Geometry| ResourceSite {
            id,
            source: Id::NIL,
            kind,
            geometry,
            grade: 0.9,
            access: 0.9,
            burial_m: 0.,
            severity: 0.,
            pinned: false,
            commodity: Some(commodity),
            species: None,
            episodic: false,
            drawn: false,
            setting: None,
        };
    let resources = Resources {
        sites: vec![
            site(
                quarry_id,
                ResourceKind::Quarry,
                Commodity::BuildingStone,
                quarry_geom,
            ),
            site(
                placer_id,
                ResourceKind::Placer,
                Commodity::PreciousMetal,
                placer_geom,
            ),
            site(
                vein_id,
                ResourceKind::MineralVein,
                Commodity::Iron,
                vein_geom,
            ),
        ],
        ..Default::default()
    };
    let fx = TestFixture {
        resources,
        settlements: Settlements::of(vec![town]),
        ..Default::default()
    };
    let magic = Magic::from_products(vec![]);
    let inputs = fx.inputs(&magic);
    let controls = PlaceControls {
        density: 1.0,
        ..Default::default()
    };
    let mut places = RegionalPlaces::generate(&d, &inputs, 9, &controls, None).unwrap();
    places
        .realize_works(&d, &fx.water, &fx.settlements, &fx.ways, &controls)
        .unwrap();

    let site_for = |dep: Id| {
        places
            .sites
            .iter()
            .find(|s| s.evidence.contains(&dep))
            .expect("deposit site placed")
    };
    let q = site_for(quarry_id);
    let pl = site_for(placer_id);
    let vn = site_for(vein_id);

    assert!(places.earthworks.iter().any(|e| e.cause == q.id));
    assert!(places.earthworks.iter().any(|e| e.cause == pl.id));
    assert!(
        !places.earthworks.iter().any(|e| e.cause == vn.id),
        "underground mineral vein stays underground"
    );
    assert!(places
        .clearings
        .iter()
        .any(|c| c.cause == q.id && c.kind == CoverKind::Clearing));
    assert!(places
        .clearings
        .iter()
        .any(|c| c.cause == pl.id && c.kind == CoverKind::Clearing));
    assert!(!places.clearings.iter().any(|c| c.cause == vn.id));
}
